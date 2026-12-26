//! Public types, traits, enums, and domain UI state structs for `AppState`.

use anyhow::Result;
use qzyrium_core::{
    ConnectionItem, MihomoApiClient, ProfileItem, ProfileManager, ProxyGroup, ProxyIpInfo,
    ProxyNode, ServiceCheckResult, ServiceCheckTarget, SettingService,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use tokio::runtime::Handle as TokioHandle;

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NavTab {
    Dashboard,
    Proxies,
    Profiles,
    Connections,
    Rules,
    Logs,
    SysProxy,
    Tun,
    Dns,
    Sniffer,
    Resources,
    Mihomo,
    Settings,
}

impl NavTab {
    pub fn id(self) -> &'static str {
        match self {
            Self::Dashboard => "dashboard",
            Self::Proxies => "proxies",
            Self::Profiles => "profiles",
            Self::Connections => "connections",
            Self::Rules => "rules",
            Self::Logs => "logs",
            Self::SysProxy => "sysproxy",
            Self::Tun => "tun",
            Self::Dns => "dns",
            Self::Sniffer => "sniffer",
            Self::Resources => "resources",
            Self::Mihomo => "mihomo",
            Self::Settings => "settings",
        }
    }

    pub fn is_network_subtab(self) -> bool {
        matches!(
            self,
            Self::SysProxy | Self::Tun | Self::Dns | Self::Sniffer | Self::Resources | Self::Mihomo
        )
    }

    pub fn is_profile_config_tab(self) -> bool {
        matches!(self, Self::Dns | Self::Sniffer | Self::Resources)
    }

    pub fn is_settings_family(self) -> bool {
        matches!(
            self,
            Self::Settings | Self::SysProxy | Self::Tun | Self::Mihomo
        )
    }

    pub fn sidebar_workspace_tabs() -> &'static [NavTab] {
        &[
            NavTab::Dashboard,
            NavTab::Proxies,
            NavTab::Profiles,
            NavTab::Connections,
            NavTab::Rules,
            NavTab::Logs,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreState {
    Stopped,
    Starting,
    Running,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarPosition {
    Left,
    Right,
    Top,
    Bottom,
}

impl SidebarPosition {
    pub fn from_setting(s: &str) -> Self {
        match s {
            "right" => Self::Right,
            "top" => Self::Top,
            "bottom" => Self::Bottom,
            _ => Self::Left,
        }
    }

    pub fn is_horizontal(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }
}

/// Compatibility alias kept for `qzyrium-desktop`; prefer `qzyrium_core::VpnMode`.
pub type TunnelMode = qzyrium_core::VpnMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct ToastMessage {
    pub id: u64,
    pub title: Option<String>,
    pub message: String,
    pub details: Option<String>,
    pub details_expanded: bool,
    pub show_admin_restart: bool,
    pub kind: ToastKind,
    pub duration_ms: u64,
    pub remaining_ms: u64,
    pub started_at: std::time::Instant,
    pub anim_epoch: u64,
    pub hovered: bool,
}

/// Platform hooks implemented by `qzyrium-desktop`.
pub trait DesktopHooks: Send + Sync {
    fn start_core(&self) -> BoxFuture<Result<()>>;
    fn stop_core(&self) -> BoxFuture<Result<()>>;
    fn restart_core(&self) -> BoxFuture<Result<()>>;
    fn reload_core(&self) -> BoxFuture<Result<()>> {
        self.restart_core()
    }
    fn set_sys_proxy(&self, enabled: bool) -> BoxFuture<Result<()>>;
    fn is_core_running(&self) -> BoxFuture<bool>;
    /// Authenticated loopback HTTP proxy (`proxy: DIRECT`) hosted by the running Mihomo core
    /// while TUN is enabled, allowing direct origin geolocation to bypass TUN & Global mode.
    fn direct_probe_proxy_url(&self) -> Option<String> {
        None
    }
    fn is_elevated(&self) -> bool {
        false
    }
    /// Returns true if TUN mode can be used (either elevated process or Windows TUN Service).
    fn can_use_tun(&self) -> bool {
        self.is_elevated()
    }
    fn restart_as_admin(&self) -> Result<()> {
        Ok(())
    }
    fn set_auto_start(&self, _enabled: bool, _as_admin: bool, _silent: bool) -> Result<()> {
        Ok(())
    }
    fn get_core_binary_version(&self) -> BoxFuture<String> {
        Box::pin(async { "unknown".to_string() })
    }
    fn get_core_binary_path(&self) -> PathBuf {
        PathBuf::new()
    }
    fn install_core_binary(&self, _download_url: String) -> BoxFuture<Result<String>> {
        Box::pin(async { Err(anyhow::anyhow!("Core installation unavailable")) })
    }
    fn install_core_binary_for_channel(
        &self,
        download_url: String,
        _channel: String,
    ) -> BoxFuture<Result<String>> {
        self.install_core_binary(download_url)
    }
    fn switch_core_channel(&self, _channel: String) -> BoxFuture<Result<String>> {
        Box::pin(async { Ok(String::new()) })
    }
    fn import_local_core_binary(&self, _source_path: PathBuf) -> BoxFuture<Result<String>> {
        Box::pin(async { Err(anyhow::anyhow!("Local core import unavailable")) })
    }
    fn run_isolated_service_check(
        &self,
        _node: String,
        _targets: Vec<ServiceCheckTarget>,
    ) -> BoxFuture<Option<(Option<ProxyIpInfo>, Vec<ServiceCheckResult>)>> {
        Box::pin(async { None })
    }
    /// Validate custom rule overrides against Mihomo (`mihomo -t` quarantine loop) or locally,
    /// returning the updated rules with `validation_error` assigned to any invalid user rule.
    fn validate_profile_rules(
        &self,
        _profile_yaml: String,
        rules: Vec<qzyrium_core::CustomRuleItem>,
    ) -> BoxFuture<Result<Vec<qzyrium_core::CustomRuleItem>>> {
        Box::pin(async move {
            Ok(qzyrium_core::rule_editor::quarantine_invalid_rules_local(
                rules,
            ))
        })
    }
    /// Validate raw profile YAML + custom rules before writing to disk.
    fn validate_profile_yaml(
        &self,
        _profile_yaml: String,
        _custom_rules: Vec<qzyrium_core::CustomRuleItem>,
    ) -> BoxFuture<Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn enter_core_only(&self) {}
    /// Sync downloaded GeoDB files into an already-installed privileged TUN service on Windows.
    fn sync_geodata_to_service(&self) -> BoxFuture<Result<()>> {
        Box::pin(async { Ok(()) })
    }
    /// Stop core, restore system proxy, stop watchdogs, and mark the app as shutting down
    /// before spawning a self-update installer so no file locks or open windows conflict.
    fn prepare_app_update_exit(&self) -> BoxFuture<Result<()>> {
        Box::pin(async { Ok(()) })
    }
    /// Clear the shutting-down flag if spawning the self-update installer fails after
    /// `prepare_app_update_exit` was invoked, so core operations remain usable.
    fn cancel_app_update_exit(&self) {}
    fn open_path(&self, path: PathBuf) -> Result<()> {
        if !path.exists() {
            anyhow::bail!("Path does not exist: {}", path.display());
        }
        // Never invoke ShellExecuteW synchronously on the GPUI UI thread: Win32 shell calls
        // can pump nested window messages and re-enter GPUI while App RefCell is mutably borrowed.
        std::thread::spawn(move || {
            if let Err(e) = open::that(&path) {
                tracing::warn!("Failed to open path {:?}: {}", path, e);
            }
        });
        Ok(())
    }
    fn open_external_url(&self, url: String) -> Result<()> {
        let target = qzyrium_core::net::validate_external_open_url(&url)?;
        std::thread::spawn(move || {
            if let Err(e) = open::that(&target) {
                tracing::warn!("Failed to open external URL {}: {}", target, e);
            }
        });
        Ok(())
    }
}

pub struct NoopDesktopHooks;

impl DesktopHooks for NoopDesktopHooks {
    fn start_core(&self) -> BoxFuture<Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn stop_core(&self) -> BoxFuture<Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn restart_core(&self) -> BoxFuture<Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn set_sys_proxy(&self, _enabled: bool) -> BoxFuture<Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn is_core_running(&self) -> BoxFuture<bool> {
        Box::pin(async { false })
    }
}

pub struct CoreServices {
    pub app_version: String,
    pub tokio: TokioHandle,
    pub data_dir: PathBuf,
    pub settings: Arc<SettingService>,
    pub profiles: Arc<ProfileManager>,
    pub api_client: Arc<MihomoApiClient>,
    pub hooks: Arc<dyn DesktopHooks>,
}

pub struct StateChanged;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxySortMode {
    Default,
    Latency,
    Name,
}

impl ProxySortMode {
    pub fn next(self) -> Self {
        match self {
            Self::Default => Self::Latency,
            Self::Latency => Self::Name,
            Self::Name => Self::Default,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceCheckTab {
    GeoCheck,
    Custom,
}

#[derive(Debug, Clone)]
pub struct ProviderItem {
    pub name: String,
    pub vehicle_type: String,
    pub count: usize,
    pub updated_at: String,
    pub is_proxy: bool,
}

#[derive(Debug, Clone)]
pub struct ProxiesUiState {
    pub groups: Arc<Vec<ProxyGroup>>,
    pub nodes: Arc<HashMap<String, ProxyNode>>,
    pub delays: HashMap<String, i64>,
    pub expanded_groups: HashSet<String>,
    pub testing_groups: HashSet<String>,
    pub testing_nodes: HashSet<String>,
    pub testing_all: bool,
    pub testing_group_progress: HashMap<String, (usize, usize)>,
    pub search_query: String,
    pub sort_mode: ProxySortMode,
    pub only_available: bool,
    pub only_pinned: bool,
    pub pinned_nodes: HashSet<String>,
    pub providers_open: bool,
    pub providers_is_proxy: bool,
    pub providers_list: Vec<ProviderItem>,
    pub providers_fetch_gen: u64,
    pub providers_loading: bool,
    pub providers_error: Option<String>,
    pub updating_providers: HashSet<(bool, String)>,
    pub service_check_node: Option<String>,
    pub service_check_tab: ServiceCheckTab,
    pub service_check_running: bool,
    pub service_check_gen: u64,
    pub service_check_ip_info: Option<ProxyIpInfo>,
    pub service_check_results: Vec<ServiceCheckResult>,
    pub service_check_geo_cache: Option<(String, Vec<ServiceCheckResult>)>,
    pub service_check_custom_cache: Option<(String, Vec<ServiceCheckResult>)>,
}

impl Default for ProxiesUiState {
    fn default() -> Self {
        Self {
            groups: Arc::new(Vec::new()),
            nodes: Arc::new(HashMap::new()),
            delays: HashMap::new(),
            expanded_groups: HashSet::new(),
            testing_groups: HashSet::new(),
            testing_nodes: HashSet::new(),
            testing_all: false,
            testing_group_progress: HashMap::new(),
            search_query: String::new(),
            sort_mode: ProxySortMode::Default,
            only_available: false,
            only_pinned: false,
            pinned_nodes: HashSet::new(),
            providers_open: false,
            providers_is_proxy: true,
            providers_list: Vec::new(),
            providers_fetch_gen: 0,
            providers_loading: false,
            providers_error: None,
            updating_providers: HashSet::new(),
            service_check_node: None,
            service_check_tab: ServiceCheckTab::GeoCheck,
            service_check_running: false,
            service_check_gen: 0,
            service_check_ip_info: None,
            service_check_results: Vec::new(),
            service_check_geo_cache: None,
            service_check_custom_cache: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ProfilesUiState {
    pub items: Vec<ProfileItem>,
    pub active_id: Option<String>,
    pub activating_id: Option<String>,
    pub view_mode: String, // "list" | "cards"
    pub updating_ids: HashSet<String>,
    pub recently_updated_ids: HashMap<String, u64>,
    pub updating_all: bool,
    pub add_dialog_open: bool,
    pub add_submitting: bool,
    pub add_error: Option<String>,
    pub add_prefill_url: Option<String>,
    pub add_prefill_name: Option<String>,
    pub delete_confirm_id: Option<String>,
    pub editor_dialog_id: Option<String>,
    pub editor_original: String,
    pub editor_show_diff: bool,
    pub editor_side_by_side: bool,
    pub editor_saving: bool,
    pub info_dialog_id: Option<String>,
    pub info_saving: bool,
    pub qr_dialog_id: Option<String>,
    pub rule_editor_profile_id: Option<String>,
    pub diff_dialog_id: Option<String>,
    pub diff_raw: String,
    pub diff_rendered: String,
    pub logo_paths: HashMap<String, PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionSortMode {
    Traffic,
    Time,
    Process,
}

impl ConnectionSortMode {
    pub fn next(self) -> Self {
        match self {
            Self::Traffic => Self::Time,
            Self::Time => Self::Process,
            Self::Process => Self::Traffic,
        }
    }
}

#[derive(Debug, Clone)]
pub struct QuickRuleTarget {
    pub host: String,
    pub process: String,
    pub process_path: String,
    pub dest_ip: String,
}

impl QuickRuleTarget {
    pub fn from_connection(conn: &ConnectionItem) -> Self {
        Self {
            host: if !conn.host.is_empty() {
                conn.host.clone()
            } else {
                conn.sniff_host.clone()
            },
            process: conn.process.clone(),
            process_path: conn.process_path.clone(),
            dest_ip: conn.destination_ip.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConnectionsUiState {
    pub items: Arc<Vec<ConnectionItem>>,
    pub download_total: u64,
    pub upload_total: u64,
    pub paused: bool,
    pub search_query: String,
    pub protocol_filter: String, // "all" | "tcp" | "udp"
    pub sort_mode: ConnectionSortMode,
    pub selected_id: Option<String>,
    pub selected_snapshot: Option<ConnectionItem>,
    pub group_by_process: bool,
    pub selected_process: Option<String>,
    pub quick_rule_target: Option<QuickRuleTarget>,
}

impl Default for ConnectionsUiState {
    fn default() -> Self {
        Self {
            items: Arc::default(),
            download_total: 0,
            upload_total: 0,
            paused: false,
            search_query: String::new(),
            protocol_filter: "all".to_string(),
            sort_mode: ConnectionSortMode::Traffic,
            selected_id: None,
            selected_snapshot: None,
            group_by_process: true,
            selected_process: None,
            quick_rule_target: None,
        }
    }
}
