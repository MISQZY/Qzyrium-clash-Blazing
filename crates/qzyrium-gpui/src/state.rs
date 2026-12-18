//! Central application state and Tokio-to-GPUI async bridge.

use crate::i18n::{ActiveI18n, I18n};
use crate::theme::{CustomThemePack, QzyriumPalette};
use anyhow::Result;
use gpui::{BorrowAppContext, Context, EventEmitter, Window};
use qzyrium_core::background::{
    BackgroundCropRect, MAX_BACKGROUND_BLUR, PreparedBackgroundCrop, background_url_cache_path,
    clear_background_memory_cache, download_and_sanitize_background,
    import_local_background_file_cropped, prepare_local_background_crop, render_background_bgra,
    validate_background_url,
};
use qzyrium_core::backup::{export_backup_json, export_diagnostics_zip, import_backup_json};
use qzyrium_core::converter::{
    download_emoji_svg, download_profile_logo, emoji_cache_path, is_probable_subscription_url,
    logo_cache_path, parse_clash_deep_link, parse_offline_proxies, split_emoji_segments,
};
use qzyrium_core::geo::{
    CachedProfileHeader, LocalGeoIp, fetch_direct_origin, parse_profile_header_fast,
    resolve_globe_chains,
};
use qzyrium_core::rule_editor::{
    collect_proxy_groups_from_yaml, merge_rule_overrides, parse_base_rules_from_yaml,
    to_custom_rules, VisualRuleItem,
};
use qzyrium_core::service_check::{
    default_service_check_targets, remnawave_geocheck_targets, run_service_checks_for_node,
};
use qzyrium_core::updater::{
    AppReleaseTarget, check_app_update_with_proxy, check_core_release,
    download_app_installer_with_progress, download_geo_file, fetch_whats_new_releases,
    fetch_whats_new_releases_since,
};
use qzyrium_core::{
    ActiveConfigBuilder, AddProfileDto, ConnectionItem, CoreVersionInfo, CustomLocalizationPack,
    CustomLocalizationStore, EffectiveCoreSummary, GlobeLocations, GlobePoint, LogMessage,
    LogSource, MihomoApiClient, ProfileFetchOptions, ProfileItem, ProfileManager, ProxyGroup,
    ProxyIpInfo, ProxyNode, RuleItem, ServiceCheckResult, ServiceCheckTarget, SettingService,
    ThemeStore, TrafficAccounting, TrafficSample, VpnStatusKind, WhatsNewRelease,
    resolve_vpn_status,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use tokio::runtime::Handle as TokioHandle;

/// Spawn the downloaded platform installer off the UI thread.
/// Returns `Ok(true)` when the current app should exit cleanly so the installer can
/// overwrite the running binary (Windows NSIS setup upgrade).
async fn launch_downloaded_installer(path: PathBuf) -> Result<bool> {
    tokio::task::spawn_blocking(move || -> Result<bool> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let name_lower = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let is_setup = name_lower.ends_with(".exe") && name_lower.contains("setup");
            if is_setup {
                let mut cmd = std::process::Command::new(&path);
                cmd.arg("/UPDATE");
                if let Ok(exe) = std::env::current_exe() {
                    if let Some(dir) = exe.parent() {
                        let dir_str = dir.to_string_lossy();
                        let is_temp_dir = dir_str.to_ascii_lowercase().contains("\\temp\\");
                        if !dir_str.is_empty()
                            && !is_temp_dir
                            && !dir_str.contains('"')
                            && !dir_str.contains('\r')
                            && !dir_str.contains('\n')
                        {
                            // NSIS requires /D= to be the final unquoted parameter.
                            cmd.raw_arg(format!("/D={dir_str}"));
                        }
                    }
                }
                cmd.spawn()?;
                return Ok(true);
            }
            if name_lower.ends_with(".exe") {
                // Portable build: reveal the downloaded executable in Explorer so the user can
                // replace their portable copy instead of running from `%APPDATA%/updates`.
                let mut select_arg = std::ffi::OsString::from("/select,");
                select_arg.push(&path);
                if std::process::Command::new("explorer.exe")
                    .arg(select_arg)
                    .spawn()
                    .is_ok()
                {
                    return Ok(false);
                }
            }
            open::that(&path)?;
            Ok(false)
        }
        #[cfg(not(windows))]
        {
            open::that(&path)?;
            Ok(false)
        }
    })
    .await
    .map_err(|e| anyhow::anyhow!("Installer launch task panicked: {e}"))?
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelMode {
    Rule,
    Global,
    Direct,
}

impl TunnelMode {
    pub fn from_setting(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "global" => Self::Global,
            "direct" => Self::Direct,
            _ => Self::Rule,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rule => "rule",
            Self::Global => "global",
            Self::Direct => "direct",
        }
    }

    pub fn to_vpn_mode(self) -> qzyrium_core::VpnMode {
        match self {
            Self::Rule => qzyrium_core::VpnMode::Rule,
            Self::Global => qzyrium_core::VpnMode::Global,
            Self::Direct => qzyrium_core::VpnMode::Direct,
        }
    }
}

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
    fn is_elevated(&self) -> bool {
        false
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
            Ok(qzyrium_core::rule_editor::quarantine_invalid_rules_local(rules))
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
    /// Stop core, restore system proxy, stop watchdogs, and mark the app as shutting down
    /// before spawning a self-update installer so no file locks or open windows conflict.
    fn prepare_app_update_exit(&self) -> BoxFuture<Result<()>> {
        Box::pin(async { Ok(()) })
    }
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
        let trimmed = url.trim();
        if trimmed.is_empty() {
            anyhow::bail!("Empty URL");
        }
        let target = trimmed.to_string();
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
    pub groups: Vec<ProxyGroup>,
    pub nodes: HashMap<String, ProxyNode>,
    pub delays: HashMap<String, i64>,
    pub expanded_groups: HashSet<String>,
    pub testing_groups: HashSet<String>,
    pub testing_nodes: HashSet<String>,
    pub testing_all: bool,
    pub search_query: String,
    pub sort_mode: ProxySortMode,
    pub only_available: bool,
    pub providers_open: bool,
    pub providers_is_proxy: bool,
    pub providers_list: Vec<ProviderItem>,
    pub updating_providers: HashSet<String>,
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
            groups: Vec::new(),
            nodes: HashMap::new(),
            delays: HashMap::new(),
            expanded_groups: HashSet::new(),
            testing_groups: HashSet::new(),
            testing_nodes: HashSet::new(),
            testing_all: false,
            search_query: String::new(),
            sort_mode: ProxySortMode::Default,
            only_available: false,
            providers_open: false,
            providers_is_proxy: true,
            providers_list: Vec::new(),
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
    pub info_dialog_id: Option<String>,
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

pub struct AppState {
    pub services: Arc<CoreServices>,

    // Navigation & shell
    pub active_tab: NavTab,
    pub sidebar_open: bool,
    pub sidebar_position: SidebarPosition,
    pub lite_dashboard: bool,
    pub only_vpn_traffic: bool,

    // Core / network / mode state
    pub core_status: CoreState,
    pub busy: bool,
    pending_reload: bool,
    pending_reload_confirm: bool,
    pub mode: TunnelMode,
    pub tun_enabled: bool,
    pub sys_proxy_enabled: bool,
    pub is_elevated: bool,
    pub restarting_as_admin: bool,
    pub core_version: String,
    pub core_update_info: Option<CoreVersionInfo>,
    pub core_checking: bool,
    pub core_installing: bool,
    pub core_restart_attempts: u32,
    pub app_update_version: Option<String>,
    pub app_update_url: Option<String>,
    pub app_update_installer_url: Option<String>,
    pub app_update_installer_sha256: Option<String>,
    pub app_checking_update: bool,
    pub app_downloading_update: bool,
    pub app_update_progress: Option<u8>,
    pub app_update_check_succeeded: bool,
    app_update_periodic_started: bool,
    pub error: Option<String>,
    pub warning: Option<String>,

    pub custom_background_path: Option<PathBuf>,
    pub background_enabled: bool,
    pub background_blur: u32,
    pub profile_background_paths: HashMap<String, PathBuf>,
    pub active_background_image: Option<Arc<gpui::RenderImage>>,
    active_background_key: Option<(PathBuf, u32)>,
    pub bg_blur_gen: u64,
    pub background_loading: bool,
    pub bg_crop_session: Option<PreparedBackgroundCrop>,

    // Live metrics
    pub traffic: TrafficSample,
    pub traffic_accounting: TrafficAccounting,
    pub session_upload: u64,
    pub session_download: u64,
    pub session_started_at: Option<std::time::Instant>,
    pub memory_inuse: u64,

    // Globe
    pub globe_origin: Option<GlobePoint>,
    pub globe_locations: Arc<GlobeLocations>,
    pub globe_version: u64,
    globe_chains: HashMap<Vec<String>, usize>,
    pub globe_hovered_route: Option<String>,
    pub globe_pinned_route: Option<String>,
    pub active_profile_yaml_cache: String,
    pub cached_profile_header: CachedProfileHeader,
    pub cached_service_check_targets: Vec<ServiceCheckTarget>,

    // Domain states
    pub settings: Value,
    pub effective_core: EffectiveCoreSummary,
    pub proxies_ui: ProxiesUiState,
    pub proxies_version: u64,
    pub profiles_ui: ProfilesUiState,
    pub connections_ui: ConnectionsUiState,
    pub connections_version: u64,
    connections_pending: bool,
    pub view_suspended: bool,
    pub rules: Arc<Vec<RuleItem>>,
    rules_request: u64,
    pub rules_version: u64,
    pub rule_search: String,
    pub log_search: String,
    pub rule_type_filter: String,
    pub visual_rules: Vec<VisualRuleItem>,
    pub visual_base_rules: Vec<VisualRuleItem>,
    pub visual_rules_initial_fingerprint: u64,
    pub rule_editor_targets: Vec<String>,
    pub rule_editor_dirty: bool,
    pub rule_editor_error: Option<String>,

    // Logs (dual source, O(1) ring buffer)
    pub logs: VecDeque<Arc<LogMessage>>,
    pub app_logs: VecDeque<Arc<LogMessage>>,
    pub logs_version: u64,
    pub log_source: LogSource,
    pub log_level_filter: String,
    pub log_auto_scroll: bool,
    pub logs_paused: bool,

    // Config preview & split tunneling modal state
    pub config_preview_open: bool,
    pub config_preview_yaml: gpui::SharedString,
    pub config_preview_raw: String,
    pub config_preview_diff: bool,
    pub config_preview_side_by_side: bool,
    pub split_tunnel_open: bool,

    // Overlays, themes & localizations
    pub toasts: Vec<ToastMessage>,
    next_toast_id: u64,
    pub tour_open: bool,
    pub tour_step: usize,
    pub whats_new_open: bool,
    pub(crate) closing_dialog: Option<&'static str>,
    pub whats_new_loading: bool,
    pub whats_new_releases: Vec<WhatsNewRelease>,
    pub clipboard_url: Option<String>,
    pub clipboard_name: Option<String>,
    pub clipboard_dismissed: HashSet<String>,
    pub custom_themes: Vec<CustomThemePack>,
    pub custom_localizations: Vec<CustomLocalizationPack>,
    pub emoji_paths: HashMap<String, PathBuf>,
    // Async safety / generation / re-entry guards
    modal_open_gen: u64,
    settings_save_gen: u64,
    session_gen: u64,
    file_dialog_open: bool,
    geodata_downloading: HashSet<String>,
}

impl EventEmitter<StateChanged> for AppState {}

impl AppState {
    pub fn new(services: Arc<CoreServices>, _cx: &mut Context<Self>) -> Self {
        let is_elevated = services.hooks.is_elevated();
        let custom_themes: Vec<CustomThemePack> = ThemeStore::new(&services.data_dir)
            .load_all()
            .into_iter()
            .map(CustomThemePack::from)
            .collect();
        let custom_localizations = CustomLocalizationStore::new(&services.data_dir).load_all();

        Self {
            services,
            active_tab: NavTab::Dashboard,
            sidebar_open: true,
            sidebar_position: SidebarPosition::Left,
            lite_dashboard: false,
            only_vpn_traffic: true,
            core_status: CoreState::Stopped,
            busy: false,
            pending_reload: false,
            pending_reload_confirm: false,
            mode: TunnelMode::Rule,
            tun_enabled: false,
            sys_proxy_enabled: false,
            is_elevated,
            restarting_as_admin: false,
            core_version: String::new(),
            core_update_info: None,
            core_checking: false,
            core_installing: false,
            core_restart_attempts: 0,
            app_update_version: None,
            app_update_url: None,
            app_update_installer_url: None,
            app_update_installer_sha256: None,
            app_checking_update: false,
            app_downloading_update: false,
            app_update_progress: None,
            app_update_check_succeeded: false,
            app_update_periodic_started: false,
            custom_background_path: None,
            background_enabled: true,
            background_blur: 0,
            profile_background_paths: HashMap::new(),
            active_background_image: None,
            active_background_key: None,
            bg_blur_gen: 0,
            background_loading: false,
            bg_crop_session: None,
            error: None,
            warning: None,
            traffic: TrafficSample::default(),
            traffic_accounting: TrafficAccounting::default(),
            session_upload: 0,
            session_download: 0,
            session_started_at: None,
            memory_inuse: 0,
            globe_origin: None,
            globe_locations: Arc::new(GlobeLocations::default()),
            globe_version: 0,
            globe_chains: HashMap::new(),
            globe_hovered_route: None,
            globe_pinned_route: None,
            active_profile_yaml_cache: String::new(),
            cached_profile_header: CachedProfileHeader::default(),
            cached_service_check_targets: default_service_check_targets(),
            settings: Value::Object(Default::default()),
            effective_core: EffectiveCoreSummary::default(),
            proxies_ui: ProxiesUiState::default(),
            proxies_version: 0,
            profiles_ui: ProfilesUiState {
                view_mode: "list".to_string(),
                ..Default::default()
            },
            connections_ui: ConnectionsUiState::default(),
            connections_version: 0,
            connections_pending: false,
            view_suspended: false,
            rules: Arc::default(),
            rules_request: 0,
            rules_version: 0,
            rule_search: String::new(),
            log_search: String::new(),
            rule_type_filter: "all".to_string(),
            visual_rules: Vec::new(),
            visual_base_rules: Vec::new(),
            visual_rules_initial_fingerprint: 0,
            rule_editor_targets: vec![
                "DIRECT".into(),
                "REJECT".into(),
                "PROXY".into(),
            ],
            rule_editor_dirty: false,
            rule_editor_error: None,
            logs: VecDeque::with_capacity(512),
            app_logs: VecDeque::with_capacity(256),
            logs_version: 0,
            log_source: LogSource::Mihomo,
            log_level_filter: "all".to_string(),
            log_auto_scroll: true,
            logs_paused: false,
            config_preview_open: false,
            config_preview_yaml: Default::default(),
            config_preview_raw: String::new(),
            config_preview_diff: false,
            config_preview_side_by_side: false,
            split_tunnel_open: false,
            toasts: Vec::new(),
            next_toast_id: 1,
            tour_open: false,
            tour_step: 0,
            whats_new_open: false,
            closing_dialog: None,
            whats_new_loading: false,
            whats_new_releases: Vec::new(),
            clipboard_url: None,
            clipboard_name: None,
            clipboard_dismissed: HashSet::new(),
            custom_themes,
            custom_localizations,
            emoji_paths: HashMap::new(),
            modal_open_gen: 0,
            settings_save_gen: 0,
            session_gen: 0,
            file_dialog_open: false,
            geodata_downloading: HashSet::new(),
        }
    }

    pub fn vpn_status_kind(&self) -> VpnStatusKind {
        resolve_vpn_status(
            self.core_status == CoreState::Running,
            self.busy || self.core_status == CoreState::Starting,
            self.core_status == CoreState::Error || self.error.is_some(),
            self.tun_enabled,
            self.sys_proxy_enabled,
        )
    }

    pub fn active_profile(&self) -> Option<&ProfileItem> {
        if let Some(ref id) = self.profiles_ui.active_id {
            self.profiles_ui.items.iter().find(|p| p.id == *id)
        } else {
            self.profiles_ui.items.first()
        }
    }

    pub fn reload_custom_themes(&mut self) {
        self.custom_themes = ThemeStore::new(&self.services.data_dir)
            .load_all()
            .into_iter()
            .map(CustomThemePack::from)
            .collect();
    }

    pub fn reload_custom_localizations(&mut self) {
        self.custom_localizations = CustomLocalizationStore::new(&self.services.data_dir).load_all();
    }

    pub fn load_initial(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.load_initial_with_appearance(window.appearance(), cx);
    }

    pub fn load_initial_with_appearance(
        &mut self,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) {
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let (settings, profiles, running, bin_ver, active_yaml) = services.tokio.clone().spawn(async move {
                    let s = services.settings.get_value().await;
                    // Sync activeProfileId from persisted settings into ProfileManager
                    if let Some(aid) = s["activeProfileId"].as_str() {
                        if !aid.is_empty() {
                            services
                                .profiles
                                .set_active_profile_id(Some(aid.to_string()))
                                .await;
                        }
                    }
                    let profs = services.profiles.get_profiles().await;
                    let mut active = services.profiles.get_active_profile_id().await;
                    if active.is_none() {
                        if let Some(first) = profs.first() {
                            active = Some(first.id.clone());
                            services.profiles.set_active_profile_id(active.clone()).await;
                        }
                    }
                    let yaml = services
                        .profiles
                        .get_active_profile_content()
                        .await
                        .unwrap_or_default();
                    let run = services.hooks.is_core_running().await;
                    let ver = services.hooks.get_core_binary_version().await;
                    (s, (profs, active), run, ver, yaml)
                })
                .await
                .unwrap_or_else(|_| (Value::Null, (vec![], None), false, String::new(), String::new()));

            let _ = this.update(cx, |state, cx| {
                state.reload_custom_themes();
                state.reload_custom_localizations();
                state.apply_settings_snapshot(&settings, appearance, cx);
                state.profiles_ui.items = profiles.0;
                state.profiles_ui.active_id = profiles.1;
                state.set_active_profile_yaml(&active_yaml);
                state.core_version = bin_ver;
                state.core_status = if running {
                    CoreState::Running
                } else {
                    CoreState::Stopped
                };
                if running {
                    state.session_started_at = Some(std::time::Instant::now());
                    state.fetch_proxies(cx);
                    if !state.view_suspended {
                        state.fetch_rules(cx);
                        state.fetch_connections(cx);
                    }
                } else {
                    state.load_offline_proxies_from_yaml(&active_yaml);
                }
                state.ensure_profile_logos_cached(cx);
                state.ensure_backgrounds_cached(cx);
                state.ensure_proxy_icons_and_emojis_cached(cx);

                // Auto-start interactive tour on very first launch
                let tour_done = settings["general"]["tourCompleted"].as_bool().unwrap_or(false);
                if !tour_done && state.profiles_ui.items.is_empty() {
                    state.tour_open = true;
                    state.tour_step = 0;
                } else {
                    let last_seen = settings["general"]["lastWhatsNewVersion"]
                        .as_str()
                        .unwrap_or("")
                        .to_string();
                    let current = state.services.app_version.clone();
                    if last_seen != current {
                        state.save_settings_patch(
                            json!({ "general": { "lastWhatsNewVersion": current } }),
                            cx,
                        );
                        // Auto-open What's New dialog on real version upgrades (matching classic)
                        if !last_seen.is_empty() {
                            let services = state.services.clone();
                            cx.spawn(async move |this, cx| {
                                let releases = services
                                    .tokio
                                    .clone()
                                    .spawn(async move {
                                        fetch_whats_new_releases_since(
                                            AppReleaseTarget::Desktop,
                                            &services.app_version,
                                            Some(&last_seen),
                                        )
                                        .await
                                    })
                                    .await
                                    .ok()
                                    .and_then(|r| r.ok())
                                    .unwrap_or_default();
                                if !releases.is_empty() {
                                    let _ = this.update(cx, |s, cx| {
                                        s.whats_new_releases = releases;
                                        s.whats_new_loading = false;
                                        s.whats_new_open = true;
                                        cx.notify();
                                    });
                                }
                            })
                            .detach();
                        }
                    }
                }

                // Auto-connect if configured
                if !running && settings["general"]["autoConnect"].as_bool().unwrap_or(false) {
                    state.toggle_kernel(cx);
                }

                // Auto-check updates if configured
                if settings["general"]["autoCheckUpdates"].as_bool().unwrap_or(true) {
                    state.check_for_app_updates(false, cx);
                }
                state.ensure_periodic_app_update_check(cx);

                // Fetch direct origin for 3D Globe
                state.refresh_globe_origin(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_globe_origin(&mut self, cx: &mut Context<Self>) {
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let origin = services.tokio.clone().spawn(async move { fetch_direct_origin().await })
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |s, cx| {
                s.globe_origin = origin;
                s.recompute_globe_locations();
                cx.notify();
            });
        })
        .detach();
    }

    pub fn load_offline_proxies_from_active_yaml(&mut self) {
        let yaml = self
            .profiles_ui
            .active_id
            .as_deref()
            .and_then(|id| std::fs::read_to_string(self.services.profiles.profile_yaml_path(id)).ok())
            .unwrap_or_default();
        self.load_offline_proxies_from_yaml(&yaml);
    }

    pub fn load_offline_proxies_from_yaml(&mut self, yaml: &str) {
        let selected: HashMap<String, String> = self.settings["selectedGroupProxies"]
            .as_object()
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        let run_dir = self.services.data_dir.join("run");
        let (groups, nodes) = parse_offline_proxies(yaml, &run_dir, &selected);
        if self.proxies_ui.expanded_groups.is_empty() {
            if let Some(first) = groups
                .iter()
                .find(|g| !g.hidden && !g.name.eq_ignore_ascii_case("GLOBAL"))
            {
                self.proxies_ui.expanded_groups.insert(first.name.clone());
            }
        }
        self.proxies_ui.nodes = nodes.into_iter().map(|n| (n.name.clone(), n)).collect();
        self.proxies_ui.groups = groups;
        self.proxies_version = self.proxies_version.wrapping_add(1);
    }

    /// Resolve the active base (unblurred) page background PNG path when display is enabled.
    /// Custom user background ALWAYS overrides any subscription header background.
    fn effective_base_background(&self) -> Option<PathBuf> {
        if !self.background_enabled {
            return None;
        }
        if let Some(ref path) = self.custom_background_path {
            if path.is_file() {
                return Some(path.clone());
            }
        }
        if let Some(url) = self
            .active_profile()
            .and_then(|p| p.background.as_deref())
            .map(str::trim)
            .filter(|u| !u.is_empty())
        {
            if let Some(path) = self.profile_background_paths.get(url) {
                if path.is_file() {
                    return Some(path.clone());
                }
            }
        }
        None
    }

    /// Decode/blur the active page background into an in-memory `Arc<gpui::RenderImage>` so
    /// `img(render_image)` swaps GPU textures in a single frame with ZERO async disk re-decode
    /// blank flashes on startup or during blur slider drags.
    pub fn ensure_background_blur_ready(&mut self, debounce_ms: u64, cx: &mut Context<Self>) {
        self.refresh_background_render_image(debounce_ms, true, cx);
    }

    fn refresh_background_render_image(
        &mut self,
        debounce_ms: u64,
        write_disk_cache: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(base) = self.effective_base_background() else {
            self.bg_blur_gen = self.bg_blur_gen.wrapping_add(1);
            if self.active_background_image.is_some() || self.active_background_key.is_some() {
                self.active_background_image = None;
                self.active_background_key = None;
                clear_background_memory_cache();
                cx.notify();
            }
            return;
        };
        let blur = self.background_blur.min(MAX_BACKGROUND_BLUR);
        let key = (base.clone(), blur);
        if self.active_background_key.as_ref() == Some(&key)
            && self.active_background_image.is_some()
            && !write_disk_cache
        {
            return;
        }
        if self.active_background_key.as_ref() == Some(&key)
            && self.active_background_image.is_some()
            && blur == 0
        {
            return;
        }

        self.bg_blur_gen = self.bg_blur_gen.wrapping_add(1);
        let my_gen = self.bg_blur_gen;
        let bg_dir = self.services.data_dir.join("backgrounds");
        let tokio = self.services.tokio.clone();
        cx.spawn(async move |this, cx| {
            if debounce_ms > 0 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(debounce_ms))
                    .await;
                let still_current = this
                    .update(cx, |s, _| s.bg_blur_gen == my_gen)
                    .unwrap_or(false);
                if !still_current {
                    return;
                }
            }
            let src_for_task = base.clone();
            let res = tokio
                .spawn_blocking(move || {
                    let (w, h, bgra) =
                        render_background_bgra(&src_for_task, blur, &bg_dir, write_disk_cache)?;
                    let img = image::RgbaImage::from_raw(w, h, bgra)
                        .ok_or_else(|| anyhow::anyhow!("Invalid background BGRA buffer"))?;
                    Ok::<Arc<gpui::RenderImage>, anyhow::Error>(Arc::new(gpui::RenderImage::new(
                        vec![image::Frame::new(img)],
                    )))
                })
                .await
                .ok()
                .and_then(|r| r.ok());
            if let Some(render_img) = res {
                let _ = this.update(cx, |s, cx| {
                    if s.bg_blur_gen != my_gen || s.effective_base_background().as_ref() != Some(&base)
                    {
                        return;
                    }
                    s.active_background_image = Some(render_img);
                    s.active_background_key = Some((base, blur));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn set_background_blur(&mut self, blur: u32, persist: bool, cx: &mut Context<Self>) {
        let clamped = blur.min(MAX_BACKGROUND_BLUR);
        let changed = self.background_blur != clamped;
        self.background_blur = clamped;
        if persist {
            self.save_settings_patch(
                json!({ "general": { "backgroundBlur": clamped } }),
                cx,
            );
            self.refresh_background_render_image(0, true, cx);
            cx.notify();
        } else if changed {
            // Pure in-memory blur (~2-4ms, zero disk I/O / PNG encode) for silky 60fps slider drag
            self.refresh_background_render_image(16, false, cx);
            cx.notify();
        }
    }

    /// Resolve a sanitized filename stored in settings strictly inside `<data_dir>/backgrounds/`.
    fn resolve_stored_background_file(&self, filename: &str) -> Option<PathBuf> {
        let trimmed = filename.trim();
        if trimmed.is_empty()
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains("..")
            || !trimmed.ends_with(".png")
        {
            return None;
        }
        let dir = self.services.data_dir.join("backgrounds");
        let candidate = dir.join(trimmed);
        if candidate.is_file() {
            Some(candidate)
        } else {
            None
        }
    }

    /// Download, validate, and sanitize the active subscription header background URL.
    pub fn ensure_backgrounds_cached(&mut self, cx: &mut Context<Self>) {
        if !self.background_enabled {
            return;
        }
        let Some(hdr_url) = self
            .active_profile()
            .and_then(|p| p.background.as_deref())
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .map(String::from)
        else {
            return;
        };
        if self.profile_background_paths.contains_key(&hdr_url)
            || validate_background_url(&hdr_url).is_err()
        {
            return;
        }
        let bg_dir = self.services.data_dir.join("backgrounds");
        let cached = background_url_cache_path(&hdr_url, &bg_dir);
        if cached.is_file() {
            self.profile_background_paths.insert(hdr_url, cached);
            self.ensure_background_blur_ready(0, cx);
            return;
        }

        let fallback_proxy = self.local_proxy_url();
        let tokio = self.services.tokio.clone();
        cx.spawn(async move |this, cx| {
            let url_dl = hdr_url.clone();
            let res = tokio
                .spawn(async move {
                    download_and_sanitize_background(&url_dl, &bg_dir, fallback_proxy.as_deref())
                        .await
                })
                .await
                .ok()
                .and_then(|r| r.ok());
            if let Some(path) = res {
                let _ = this.update(cx, |s, cx| {
                    s.profile_background_paths.insert(hdr_url, path);
                    s.ensure_background_blur_ready(0, cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn pick_custom_background_file(&mut self, cx: &mut Context<Self>) {
        if self.file_dialog_open || self.background_loading {
            return;
        }
        self.file_dialog_open = true;
        self.background_loading = true;
        cx.notify();
        let bg_dir = self.services.data_dir.join("backgrounds");
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn_blocking(move || -> Result<Option<PreparedBackgroundCrop>> {
                    let Some(path) = rfd::FileDialog::new()
                        .add_filter("Images (PNG, JPEG, WebP)", &["png", "jpg", "jpeg", "webp"])
                        .pick_file()
                    else {
                        return Ok(None);
                    };
                    let prepared = prepare_local_background_crop(&path, &bg_dir)?;
                    Ok(Some(prepared))
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.file_dialog_open = false;
                s.background_loading = false;
                match res {
                    Ok(Some(prepared)) => {
                        if let Some(old) = s.bg_crop_session.replace(prepared) {
                            let _ = std::fs::remove_file(old.preview_path);
                        }
                    }
                    Ok(None) => {}
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cancel_background_crop(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.bg_crop_session.take() {
            let _ = std::fs::remove_file(session.preview_path);
            cx.notify();
        }
    }

    pub fn apply_cropped_background(
        &mut self,
        crop: Option<BackgroundCropRect>,
        cx: &mut Context<Self>,
    ) {
        if self.background_loading {
            return;
        }
        let Some(session) = self.bg_crop_session.take() else {
            return;
        };
        self.background_loading = true;
        cx.notify();
        let bg_dir = self.services.data_dir.join("backgrounds");
        let services = self.services.clone();
        let source_path = session.source_path;
        let preview_path = session.preview_path;
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn_blocking(move || -> Result<PathBuf> {
                    let _ = std::fs::remove_file(&preview_path);
                    import_local_background_file_cropped(&source_path, crop, &bg_dir)
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.background_loading = false;
                match res {
                    Ok(path) => {
                        let fname = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("")
                            .to_string();
                        s.custom_background_path = Some(path);
                        s.ensure_background_blur_ready(0, cx);
                        s.save_settings_patch(
                            json!({
                                "general": {
                                    "customBackgroundPath": fname
                                }
                            }),
                            cx,
                        );
                        s.push_toast(
                            cx.t("networksettings", "backgroundUpdated"),
                            ToastKind::Success,
                            cx,
                        );
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn clear_custom_background(&mut self, cx: &mut Context<Self>) {
        self.custom_background_path = None;
        self.save_settings_patch(
            json!({
                "general": {
                    "customBackgroundPath": ""
                }
            }),
            cx,
        );
        self.ensure_backgrounds_cached(cx);
        self.ensure_background_blur_ready(0, cx);
        cx.notify();
    }

    pub fn set_background_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.background_enabled = enabled;
        self.save_settings_patch(
            json!({ "general": { "backgroundEnabled": enabled } }),
            cx,
        );
        if enabled {
            self.ensure_backgrounds_cached(cx);
            self.ensure_background_blur_ready(0, cx);
        } else {
            self.bg_blur_gen = self.bg_blur_gen.wrapping_add(1);
            self.active_background_image = None;
            self.active_background_key = None;
            clear_background_memory_cache();
        }
        cx.notify();
    }

    pub fn ensure_profile_logos_cached(&mut self, cx: &mut Context<Self>) {
        let logos_dir = self.services.data_dir.join("logos");
        let mut to_download: Vec<String> = Vec::new();
        for prof in &self.profiles_ui.items {
            let Some(url) = prof.logo.as_deref().map(str::trim).filter(|u| !u.is_empty()) else {
                continue;
            };
            if self.profiles_ui.logo_paths.contains_key(url) {
                continue;
            }
            let cached = logo_cache_path(url, &logos_dir);
            if cached.exists()
                && std::fs::metadata(&cached)
                    .map(|m| m.len() > 0)
                    .unwrap_or(false)
            {
                self.profiles_ui.logo_paths.insert(url.to_string(), cached);
            } else if !to_download.iter().any(|x| x == url) {
                to_download.push(url.to_string());
            }
        }
        if to_download.is_empty() {
            return;
        }
        let tokio = self.services.tokio.clone();
        cx.spawn(async move |this, cx| {
            let downloaded: Vec<(String, PathBuf)> = tokio
                .spawn(async move {
                    let mut out = Vec::new();
                    for url in to_download {
                        if let Ok(path) = download_profile_logo(&url, &logos_dir).await {
                            out.push((url, path));
                        }
                    }
                    out
                })
                .await
                .unwrap_or_default();
            if downloaded.is_empty() {
                return;
            }
            let _ = this.update(cx, |s, cx| {
                for (url, path) in downloaded {
                    s.profiles_ui.logo_paths.insert(url, path);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn ensure_proxy_icons_and_emojis_cached(&mut self, cx: &mut Context<Self>) {
        let logos_dir = self.services.data_dir.join("logos");
        let emoji_dir = self.services.data_dir.join("emoji");
        let mut icons_to_dl: Vec<String> = Vec::new();
        let mut emojis_to_dl: Vec<String> = Vec::new();

        let mut collect_icon = |url_opt: Option<&str>| {
            let Some(url) = url_opt.map(str::trim).filter(|u| !u.is_empty()) else {
                return;
            };
            if self.profiles_ui.logo_paths.contains_key(url) {
                return;
            }
            let cached = logo_cache_path(url, &logos_dir);
            if cached.exists()
                && std::fs::metadata(&cached)
                    .map(|m| m.len() > 0)
                    .unwrap_or(false)
            {
                self.profiles_ui.logo_paths.insert(url.to_string(), cached);
            } else if !icons_to_dl.iter().any(|x| x == url) {
                icons_to_dl.push(url.to_string());
            }
        };

        let mut collect_emojis = |text: &str| {
            for (is_emoji, seg) in split_emoji_segments(text) {
                if !is_emoji || crate::assets::bundled_flag(&seg).is_some() || self.emoji_paths.contains_key(&seg) {
                    continue;
                }
                let cached = emoji_cache_path(&seg, &emoji_dir);
                if cached.exists()
                    && std::fs::metadata(&cached)
                        .map(|m| m.len() > 0)
                        .unwrap_or(false)
                {
                    self.emoji_paths.insert(seg, cached);
                } else if !emojis_to_dl.iter().any(|x| x == &seg) {
                    emojis_to_dl.push(seg);
                }
            }
        };

        for g in &self.proxies_ui.groups {
            collect_icon(g.icon.as_deref());
            collect_emojis(&g.name);
            collect_emojis(&g.now);
            for m in &g.all {
                collect_emojis(m);
            }
        }
        for n in self.proxies_ui.nodes.values() {
            collect_icon(n.icon.as_deref());
            collect_emojis(&n.name);
        }
        for prof in &self.profiles_ui.items {
            collect_emojis(&prof.name);
        }
        for r in self.rules.iter() {
            collect_emojis(&r.proxy);
        }
        for c in self.connections_ui.items.iter() {
            for ch in &c.chains {
                collect_emojis(ch);
            }
        }

        if icons_to_dl.is_empty() && emojis_to_dl.is_empty() {
            return;
        }
        let tokio = self.services.tokio.clone();
        cx.spawn(async move |this, cx| {
            let (dl_icons, dl_emojis) = tokio
                .spawn(async move {
                    let mut out_i = Vec::new();
                    for url in icons_to_dl {
                        if let Ok(path) = download_profile_logo(&url, &logos_dir).await {
                            out_i.push((url, path));
                        }
                    }
                    let mut out_e = Vec::new();
                    for em in emojis_to_dl {
                        if let Ok(path) = download_emoji_svg(&em, &emoji_dir).await {
                            out_e.push((em, path));
                        }
                    }
                    (out_i, out_e)
                })
                .await
                .unwrap_or_default();
            if dl_icons.is_empty() && dl_emojis.is_empty() {
                return;
            }
            let _ = this.update(cx, |s, cx| {
                for (url, path) in dl_icons {
                    s.profiles_ui.logo_paths.insert(url, path);
                }
                for (em, path) in dl_emojis {
                    s.emoji_paths.insert(em, path);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_active_profile_yaml(&mut self, yaml: &str) {
        self.cached_profile_header = parse_profile_header_fast(yaml);
        self.active_profile_yaml_cache.clear();
        self.active_profile_yaml_cache.shrink_to_fit();
        self.effective_core = ActiveConfigBuilder::from_settings(self.settings.clone())
            .resolve_effective_core_from_header(
                self.cached_profile_header.mixed_port,
                self.cached_profile_header.log_level.as_deref(),
            );
    }

    fn refresh_service_check_targets(&mut self) {
        self.cached_service_check_targets =
            serde_json::from_value(self.settings["general"]["serviceCheckTargets"].clone())
                .ok()
                .filter(|v: &Vec<ServiceCheckTarget>| !v.is_empty())
                .unwrap_or_else(default_service_check_targets);
    }

    pub fn recompute_globe_locations(&mut self) {
        if self.view_suspended || self.active_tab != NavTab::Dashboard || self.lite_dashboard {
            return;
        }
        let mmdb_path = {
            let p1 = self.services.data_dir.join("run").join("Country.mmdb");
            let p2 = self.services.data_dir.join("run").join("country.mmdb");
            if p1.exists() {
                Some(p1)
            } else if p2.exists() {
                Some(p2)
            } else {
                None
            }
        };
        let geoip = mmdb_path.as_deref().map(LocalGeoIp::open_cached);
        let next = resolve_globe_chains(
            self.globe_origin.clone(),
            geoip.as_deref(),
            &self.cached_profile_header.server_map,
            &self.proxies_ui.groups,
            &self.proxies_ui.nodes,
            self.globe_chains.iter().map(|(path, count)| (path.as_slice(), *count)),
            (self.core_status == CoreState::Running).then_some(self.mode.to_vpn_mode()),
        );
        if *self.globe_locations == next {
            return;
        }
        self.globe_locations = Arc::new(next);
        self.globe_version = self.globe_version.wrapping_add(1);
    }

    pub fn check_clipboard(&mut self, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_from_clipboard() {
            if let Some(text) = item.text() {
                let trimmed = text.trim();
                if !is_probable_subscription_url(trimmed) {
                    return;
                }
                let (url, name) = parse_clash_deep_link(trimmed)
                    .unwrap_or_else(|| (trimmed.to_string(), None));

                if self.clipboard_dismissed.contains(&url) {
                    return;
                }
                // Skip if already imported in profiles
                if self
                    .profiles_ui
                    .items
                    .iter()
                    .any(|p| p.url.as_deref() == Some(url.as_str()))
                {
                    return;
                }
                if self.clipboard_url.as_deref() != Some(url.as_str()) {
                    self.clipboard_url = Some(url);
                    self.clipboard_name = name;
                    cx.notify();
                }
            }
        }
    }

    pub fn dismiss_clipboard(&mut self, cx: &mut Context<Self>) {
        if let Some(url) = self.clipboard_url.take() {
            self.clipboard_dismissed.insert(url);
        }
        self.clipboard_name = None;
        cx.notify();
    }

    pub fn import_from_clipboard_banner(&mut self, cx: &mut Context<Self>) {
        let url = self.clipboard_url.take();
        let name = self.clipboard_name.take();
        if let Some(u) = url {
            self.clipboard_dismissed.insert(u.clone());
            self.set_tab(NavTab::Profiles, cx);
            self.profiles_ui.add_prefill_url = Some(u);
            self.profiles_ui.add_prefill_name = name;
            self.profiles_ui.add_dialog_open = true;
            cx.notify();
        }
    }

    pub fn apply_settings_snapshot(
        &mut self,
        settings: &Value,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) {
        self.settings_save_gen = self.settings_save_gen.wrapping_add(1);
        self.settings = settings.clone();
        self.mode = TunnelMode::from_setting(settings["kernel"]["mode"].as_str().unwrap_or("rule"));
        self.tun_enabled = settings["kernel"]["tun"]["enable"].as_bool().unwrap_or(false);
        self.sys_proxy_enabled = settings["sysProxy"]["enable"].as_bool().unwrap_or(false);
        self.sidebar_position = SidebarPosition::from_setting(
            settings["general"]["sidebarPosition"]
                .as_str()
                .unwrap_or("left"),
        );
        self.sidebar_open = !settings["general"]["sidebarCollapsed"]
            .as_bool()
            .unwrap_or(false);
        self.lite_dashboard = settings["general"]["liteDashboard"]
            .as_bool()
            .unwrap_or(false);
        self.only_vpn_traffic = settings["general"]["onlyVpnTraffic"]
            .as_bool()
            .unwrap_or(true);
        self.background_enabled = settings["general"]["backgroundEnabled"]
            .as_bool()
            .unwrap_or(true);
        self.background_blur = (settings["general"]["backgroundBlur"]
            .as_u64()
            .unwrap_or(0) as u32)
            .min(MAX_BACKGROUND_BLUR);
        self.custom_background_path = settings["general"]["customBackgroundPath"]
            .as_str()
            .and_then(|f| self.resolve_stored_background_file(f));
        self.ensure_backgrounds_cached(cx);
        self.ensure_background_blur_ready(0, cx);
        self.profiles_ui.view_mode = settings["general"]["profilesViewMode"]
            .as_str()
            .unwrap_or("list")
            .to_string();
        self.log_source = if settings["general"]["logsSource"].as_str() == Some("app") {
            LogSource::App
        } else {
            LogSource::Mihomo
        };
        self.log_level_filter = settings["general"]["logsLevel"]
            .as_str()
            .unwrap_or("all")
            .to_string();
        self.log_auto_scroll = settings["general"]["logsAutoScroll"]
            .as_bool()
            .unwrap_or(true);

        // Update effective core summary & cached service check targets without re-parsing YAML
        self.effective_core = ActiveConfigBuilder::from_settings(settings.clone())
            .resolve_effective_core_from_header(
                self.cached_profile_header.mixed_port,
                self.cached_profile_header.log_level.as_deref(),
            );
        self.refresh_service_check_targets();

        // Apply language + custom localization overrides
        let lang = settings["general"]["language"].as_str().unwrap_or("ru");
        let custom_loc_id = settings["general"]["customLocalization"].as_str();
        let custom_overrides = custom_loc_id
            .and_then(|id| {
                self.custom_localizations
                    .iter()
                    .find(|pack| pack.id == id)
                    .map(|pack| pack.overrides.clone())
            })
            .unwrap_or_default();

        cx.update_global::<I18n, _>(|i18n, _| {
            i18n.set_locale(lang);
            i18n.set_custom_overrides(custom_overrides);
        });

        let theme_pref = settings["general"]["theme"].as_str().unwrap_or("dark");
        let palette = QzyriumPalette::resolve(theme_pref, appearance, &self.custom_themes);
        palette.apply(cx);
    }

    pub fn on_system_appearance_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        let theme_pref = self.settings["general"]["theme"]
            .as_str()
            .unwrap_or("dark");
        if theme_pref == "system" {
            let palette = QzyriumPalette::resolve("system", window.appearance(), &self.custom_themes);
            palette.apply(cx);
            cx.notify();
        }
    }

    fn clear_page_modals_for_tab(&mut self, target_tab: NavTab) {
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
        self.config_preview_open = false;
        self.config_preview_raw = Default::default();
        self.config_preview_yaml = Default::default();
        self.split_tunnel_open = false;
        self.proxies_ui.providers_open = false;
        self.proxies_ui.providers_list = Default::default();
        if self.proxies_ui.service_check_node.is_some() || self.proxies_ui.service_check_running {
            self.proxies_ui.service_check_node = None;
            self.proxies_ui.service_check_running = false;
            self.proxies_ui.service_check_gen = self.proxies_ui.service_check_gen.wrapping_add(1);
        }
        self.connections_ui.quick_rule_target = None;
        self.connections_ui.selected_id = None;
        self.connections_ui.selected_snapshot = None;
        self.profiles_ui.rule_editor_profile_id = None;
        self.visual_base_rules = Default::default();
        self.visual_rules = Default::default();
        self.rule_editor_targets = Default::default();
        self.rule_editor_dirty = false;
        self.rule_editor_error = None;
        self.profiles_ui.editor_dialog_id = None;
        self.profiles_ui.editor_original = Default::default();
        self.profiles_ui.info_dialog_id = None;
        self.profiles_ui.diff_dialog_id = None;
        self.profiles_ui.diff_raw = Default::default();
        self.profiles_ui.diff_rendered = Default::default();
        self.profiles_ui.delete_confirm_id = None;
        let preserve_deep_link_add =
            target_tab == NavTab::Profiles && self.profiles_ui.add_prefill_url.is_some();
        if !preserve_deep_link_add {
            self.profiles_ui.add_dialog_open = false;
            self.profiles_ui.add_prefill_url = None;
            self.profiles_ui.add_prefill_name = None;
            self.profiles_ui.add_error = None;
        }
        if !self.whats_new_open {
            self.closing_dialog = None;
        }
    }

    pub fn set_tab(&mut self, tab: NavTab, cx: &mut Context<Self>) {
        if self.active_tab != tab {
            self.clear_page_modals_for_tab(tab);
            if self.active_tab == NavTab::Rules {
                self.release_rules();
            }
            self.active_tab = tab;
            if tab != NavTab::Dashboard {
                self.globe_chains = HashMap::new();
                LocalGeoIp::clear_cache();
            }
            if !self.needs_connection_rows() && !self.connections_ui.paused {
                self.connections_ui.items = Arc::default();
                self.connections_version = self.connections_version.wrapping_add(1);
            }
            if tab == NavTab::Dashboard {
                self.recompute_globe_locations();
                if self.core_status == CoreState::Running {
                    self.fetch_connections(cx);
                }
            } else if tab == NavTab::Proxies && self.core_status == CoreState::Running {
                self.fetch_proxies(cx);
            } else if tab == NavTab::Rules && self.core_status == CoreState::Running {
                self.fetch_rules(cx);
            } else if tab == NavTab::Connections && self.core_status == CoreState::Running {
                self.fetch_connections(cx);
            }
            cx.notify();
        }
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_open = !self.sidebar_open;
        let collapsed = !self.sidebar_open;
        self.save_settings_patch(
            json!({ "general": { "sidebarCollapsed": collapsed } }),
            cx,
        );
        cx.notify();
    }

    pub fn push_toast(&mut self, message: impl Into<String>, kind: ToastKind, cx: &mut Context<Self>) {
        self.push_rich_toast(None, message.into(), None, false, kind, cx);
    }

    pub fn push_rich_toast(
        &mut self,
        title: Option<String>,
        message: String,
        details: Option<String>,
        show_admin_restart: bool,
        kind: ToastKind,
        cx: &mut Context<Self>,
    ) {
        let message = crate::error_i18n::localize_error_message(&message, cx.i18n());
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        self.toasts.push(ToastMessage {
            id,
            title,
            message,
            details,
            details_expanded: false,
            show_admin_restart,
            kind,
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
        cx.notify();

        let duration_secs = if kind == ToastKind::Error || show_admin_restart {
            10
        } else {
            4
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(duration_secs))
                .await;
            let _ = this.update(cx, |s, cx| {
                // Keep toast alive if user expanded details
                if s.toasts.iter().any(|t| t.id == id && t.details_expanded) {
                    return;
                }
                s.toasts.retain(|t| t.id != id);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn toggle_toast_details(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(t) = self.toasts.iter_mut().find(|t| t.id == id) {
            t.details_expanded = !t.details_expanded;
            cx.notify();
        }
    }

    pub fn dismiss_toast(&mut self, id: u64, cx: &mut Context<Self>) {
        self.toasts.retain(|t| t.id != id);
        cx.notify();
    }

    pub fn restart_as_admin(&mut self, cx: &mut Context<Self>) {
        if self.restarting_as_admin || self.is_elevated {
            return;
        }
        self.restarting_as_admin = true;
        cx.notify();
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn_blocking(move || services.hooks.restart_as_admin())
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.restarting_as_admin = false;
                match res {
                    Ok(()) => cx.quit(),
                    Err(e) => {
                        let title = cx.t("app", "adminPrivilegesRequired");
                        let body = cx.t("app", "adminRestartFailed");
                        let detail =
                            crate::error_i18n::localize_error_message(&e.to_string(), cx.i18n());
                        s.push_rich_toast(
                            Some(title),
                            body,
                            if detail.is_empty() { None } else { Some(detail) },
                            false,
                            ToastKind::Error,
                            cx,
                        );
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn clear_session(&mut self) {
        self.session_gen = self.session_gen.wrapping_add(1);
        self.globe_chains = HashMap::new();
        self.globe_hovered_route = None;
        self.globe_pinned_route = None;
        self.proxies_ui.delays.clear();
        self.proxies_ui.testing_nodes.clear();
        self.proxies_ui.testing_groups.clear();
        self.proxies_ui.testing_all = false;
        self.proxies_ui.updating_providers.clear();
        self.release_rules();
        self.connections_ui.paused = false;
        self.connections_ui.selected_id = None;
        self.connections_ui.selected_snapshot = None;
        self.connections_ui.selected_process = None;
        self.connections_ui.download_total = 0;
        self.connections_ui.upload_total = 0;
        self.connections_version = self.connections_version.wrapping_add(1);
        self.session_started_at = None;
        self.session_upload = 0;
        self.session_download = 0;
        self.traffic = TrafficSample::default();
        self.traffic_accounting.reset();
        self.connections_ui.items = Arc::default();
        self.load_offline_proxies_from_active_yaml();
        self.recompute_globe_locations();
    }

    fn schedule_auto_restart(&mut self, cx: &mut Context<Self>) {
        let auto_restart = self.settings["general"]["autoRestartCore"]
            .as_bool()
            .unwrap_or(false);
        let max_attempts = self.settings["general"]["coreRestartMaxAttempts"]
            .as_u64()
            .unwrap_or(3)
            .clamp(1, 10) as u32;
        if auto_restart && self.core_restart_attempts < max_attempts {
            self.core_restart_attempts += 1;
            let delay_secs = self.settings["general"]["coreRestartDelaySeconds"]
                .as_u64()
                .unwrap_or(5)
                .clamp(1, 60);
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(delay_secs))
                    .await;
                let _ = this.update(cx, |s, cx| {
                    if s.core_status == CoreState::Error && !s.busy {
                        s.restart_kernel(cx);
                    }
                });
            })
            .detach();
        }
    }

    fn schedule_restart_counter_reset(&self, cx: &mut Context<Self>) {
        if self.core_restart_attempts == 0 {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(60))
                .await;
            let _ = this.update(cx, |s, _| {
                if s.core_status == CoreState::Running {
                    s.core_restart_attempts = 0;
                }
            });
        })
        .detach();
    }

    pub fn core_exited(&mut self, cx: &mut Context<Self>) {
        if self.core_status != CoreState::Running {
            return;
        }
        self.core_status = CoreState::Error;
        self.clear_session();
        let message = cx.t("app", "coreUnexpectedError");
        self.error = Some(message.clone());
        self.push_toast(message, ToastKind::Error, cx);
        self.schedule_auto_restart(cx);
        cx.notify();
    }

    pub fn start_kernel(&mut self, cx: &mut Context<Self>) {
        if self.core_status != CoreState::Running {
            self.toggle_kernel(cx);
        }
    }

    pub fn toggle_kernel(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.core_restart_attempts = 0;
        let starting = self.core_status != CoreState::Running;
        if starting && self.tun_enabled && !self.is_elevated {
            let title = cx.t("app", "adminPrivilegesRequired");
            let body = cx.t("app", "tunStartRequiresAdmin");
            self.push_rich_toast(Some(title), body, None, true, ToastKind::Warning, cx);
            return;
        }

        // Match classic Electron `PageContent.tsx`: auto-enable SysProxy when connecting with neither TUN nor SysProxy
        let auto_enable_proxy = starting && !self.tun_enabled && !self.sys_proxy_enabled;
        self.busy = true;
        self.error = None;
        if starting {
            self.core_status = CoreState::Starting;
        }
        cx.notify();

        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move {
                    if auto_enable_proxy {
                        let _ = services
                            .settings
                            .update_value(json!({ "sysProxy": { "enable": true } }))
                            .await;
                    }
                    if starting {
                        let start_res = services.hooks.start_core().await;
                        if start_res.is_err() && auto_enable_proxy {
                            let _ = services
                                .settings
                                .update_value(json!({ "sysProxy": { "enable": false } }))
                                .await;
                        }
                        start_res
                    } else {
                        services.hooks.stop_core().await
                    }
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));

            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                match res {
                    Ok(()) => {
                        if starting {
                            if auto_enable_proxy {
                                s.sys_proxy_enabled = true;
                                s.settings["sysProxy"]["enable"] = json!(true);
                            }
                            s.core_status = CoreState::Running;
                            s.session_started_at = Some(std::time::Instant::now());
                            s.session_upload = 0;
                            s.session_download = 0;
                            s.traffic_accounting.reset();
                            s.fetch_proxies(cx);
                            s.fetch_rules(cx);
                            s.fetch_connections(cx);
                            s.recompute_globe_locations();
                            if !s.app_update_check_succeeded
                                && s.settings["general"]["autoCheckUpdates"]
                                    .as_bool()
                                    .unwrap_or(true)
                            {
                                cx.spawn(async move |this, cx| {
                                    cx.background_executor()
                                        .timer(std::time::Duration::from_secs(3))
                                        .await;
                                    let _ = this.update(cx, |s, cx| {
                                        if !s.app_update_check_succeeded && !s.app_checking_update {
                                            s.check_for_app_updates(false, cx);
                                        }
                                    });
                                })
                                .detach();
                            }
                        } else {
                            s.core_status = CoreState::Stopped;
                            s.clear_session();
                        }
                    }
                    Err(err) => {
                        let msg = err.to_string();
                        let needs_admin = crate::error_i18n::is_admin_required_error(&msg);
                        let localized_msg =
                            crate::error_i18n::localize_error_message(&msg, cx.i18n());
                        s.core_status = CoreState::Error;
                        s.clear_session();
                        s.error = Some(localized_msg.clone());
                        let err_title = cx.t("app", "coreErrorTitle");
                        let fallback_msg = cx.t("app", "coreStartupFailed");
                        let first_line = localized_msg
                            .lines()
                            .next()
                            .unwrap_or(&fallback_msg)
                            .to_string();
                        let details = if msg.contains('\n') || msg.len() > 80 {
                            Some(msg)
                        } else {
                            None
                        };
                        s.push_rich_toast(
                            Some(err_title),
                            first_line,
                            details,
                            needs_admin,
                            ToastKind::Error,
                            cx,
                        );
                    }
                }
                s.drain_pending_reload(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn restart_kernel(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.core_status = CoreState::Starting;
        cx.notify();
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move { services.hooks.restart_core().await })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                match res {
                    Ok(()) => {
                        s.core_status = CoreState::Running;
                        s.session_started_at = Some(std::time::Instant::now());
                        s.error = None;
                        s.schedule_restart_counter_reset(cx);
                        s.fetch_proxies(cx);
                        s.fetch_rules(cx);
                        s.fetch_connections(cx);
                        s.recompute_globe_locations();
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        let needs_admin = crate::error_i18n::is_admin_required_error(&msg);
                        let localized_msg =
                            crate::error_i18n::localize_error_message(&msg, cx.i18n());
                        s.core_status = CoreState::Error;
                        s.clear_session();
                        s.error = Some(localized_msg.clone());
                        let err_title = cx.t("app", "coreErrorTitle");
                        let fallback_msg = cx.t("app", "coreStartupFailed");
                        let first_line = localized_msg
                            .lines()
                            .next()
                            .unwrap_or(&fallback_msg)
                            .to_string();
                        let details = if msg.contains('\n') || msg.len() > 80 {
                            Some(msg)
                        } else {
                            None
                        };
                        s.push_rich_toast(
                            Some(err_title),
                            first_line,
                            details,
                            needs_admin,
                            ToastKind::Error,
                            cx,
                        );
                        if s.core_restart_attempts > 0 {
                            s.schedule_auto_restart(cx);
                        }
                    }
                }
                s.drain_pending_reload(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn save_and_reload(&mut self, patch: Value, cx: &mut Context<Self>) {
        self.save_settings_patch_then(patch, cx, |saved, state, cx| {
            if saved { state.reload_after_save(true, cx); }
        });
    }

    fn drain_pending_reload(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.core_installing || !self.pending_reload {
            return;
        }
        self.pending_reload = false;
        let confirm = std::mem::take(&mut self.pending_reload_confirm);
        if self.core_status == CoreState::Running {
            self.reload_after_save(confirm, cx);
        }
    }

    pub fn reload_core_if_running(&mut self, cx: &mut Context<Self>) {
        self.reload_after_save(false, cx);
    }

    fn reload_after_save(&mut self, confirm: bool, cx: &mut Context<Self>) {
        if self.core_status != CoreState::Running {
            if confirm { self.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx); }
            return;
        }
        if self.busy || self.core_installing {
            self.pending_reload = true;
            self.pending_reload_confirm |= confirm;
            return;
        }
        self.busy = true;
        cx.notify();
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move { services.hooks.reload_core().await })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                match res {
                    Ok(()) => {
                        if confirm { s.push_toast(cx.t("networksettings", "changesSaved"), ToastKind::Success, cx); }
                        s.fetch_proxies(cx);
                        s.fetch_rules(cx);
                        s.recompute_globe_locations();
                    }
                    Err(e) => {
                        let msg = cx.t_args("app", "reloadFailed", &[("error", &e.to_string())]);
                        s.push_toast(msg, ToastKind::Error, cx);
                    }
                }
                s.drain_pending_reload(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Re-apply System Proxy / PAC settings immediately when SysProxy is already active
    /// (fixes Critical bug where editing Host/Mode/Bypass/PAC while enabled had no effect).
    pub fn reapply_sys_proxy_if_active(&mut self, cx: &mut Context<Self>) {
        if !self.sys_proxy_enabled || self.tun_enabled || self.core_status != CoreState::Running {
            return;
        }
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move { services.hooks.set_sys_proxy(true).await })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            if let Err(e) = res {
                let _ = this.update(cx, |s, cx| {
                    s.push_toast(e.to_string(), ToastKind::Error, cx);
                });
            }
        })
        .detach();
    }

    /// Mutually exclusive 3-way routing mode switcher: "off" | "sysproxy" | "tun".
    pub fn set_connection_routing(&mut self, routing: &str, cx: &mut Context<Self>) {
        let (tun, proxy) = match routing {
            "tun" => {
                if !self.is_elevated {
                    let title = cx.t("app", "adminPrivilegesRequired");
                    let body = cx.t("networksettings", "tunRequiresAdmin");
                    self.push_rich_toast(Some(title), body, None, true, ToastKind::Warning, cx);
                    return;
                }
                (true, false)
            }
            "sysproxy" => (false, true),
            _ => (false, false),
        };

        let old = (self.tun_enabled, self.sys_proxy_enabled);
        if self.busy || old == (tun, proxy) { return; }
        self.busy = true;
        cx.notify();

        let services = self.services.clone();
        let running = self.core_status == CoreState::Running;
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move {
                let patch = |tun: bool, proxy: bool| json!({
                    "kernel": { "tun": { "enable": tun } }, "sysProxy": { "enable": proxy }
                });
                let updated = services.settings.update_value(patch(tun, proxy)).await?;
                if running {
                    let apply = |enabled| if old.0 != tun {
                        services.hooks.reload_core()
                    } else { services.hooks.set_sys_proxy(enabled) };
                    if let Err(err) = apply(proxy).await {
                        services.settings.update_value(patch(old.0, old.1)).await
                            .map_err(|rollback| anyhow::anyhow!("{err}. Settings rollback: {rollback}"))?;
                        apply(old.1).await.map_err(|rollback| anyhow::anyhow!("{err}. Routing rollback: {rollback}"))?;
                        return Err(err);
                    }
                }
                Ok::<Value, anyhow::Error>(updated)
            }).await.unwrap_or_else(|e| Err(anyhow::anyhow!(e)));

            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                match res {
                    Ok(v) => {
                        s.settings_save_gen = s.settings_save_gen.wrapping_add(1);
                        s.settings = v;
                        s.tun_enabled = tun;
                        s.sys_proxy_enabled = proxy;
                    },
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                s.drain_pending_reload(cx);
                cx.notify();
            });
        }).detach();
    }

    pub fn update_mode(&mut self, mode: TunnelMode, cx: &mut Context<Self>) {
        if self.mode == mode || self.busy {
            return;
        }
        let old = self.mode;
        self.busy = true;
        cx.notify();

        let services = self.services.clone();
        let running = self.core_status == CoreState::Running;
        let auto_close = self.settings["general"]["autoCloseConnection"]
            .as_bool()
            .unwrap_or(false);
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move {
                    let updated = services
                        .settings
                        .update_value(json!({ "kernel": { "mode": mode.as_str() } }))
                        .await?;
                    if running {
                        if let Err(err) = services
                            .api_client
                            .patch_configs(json!({ "mode": mode.as_str() }))
                            .await {
                            services.settings.update_value(json!({"kernel":{"mode":old.as_str()}})).await?;
                            return Err(err);
                        }
                        if auto_close {
                            let _ = services.api_client.close_all_connections().await;
                        }
                    }
                    Ok::<Value, anyhow::Error>(updated)
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));

            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                match res {
                    Ok(v) => {
                        s.settings_save_gen = s.settings_save_gen.wrapping_add(1);
                        s.settings = v;
                        s.mode = mode;
                        s.recompute_globe_locations();
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                s.drain_pending_reload(cx);
                cx.notify();
            });
        })
        .detach();
    }

    // ─── Proxies ───────────────────────────────────────────────────────────────

    pub fn fetch_proxies(&mut self, cx: &mut Context<Self>) {
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move { services.api_client.get_proxies().await })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                if let Ok((groups, nodes)) = res {
                    if s.proxies_ui.expanded_groups.is_empty() {
                        if let Some(first) = groups
                            .iter()
                            .find(|g| !g.hidden && !g.name.eq_ignore_ascii_case("GLOBAL"))
                        {
                            s.proxies_ui.expanded_groups.insert(first.name.clone());
                        }
                    }
                    for node in &nodes {
                        if let Some(d) = node.delay {
                            s.proxies_ui.delays.insert(node.name.clone(), d as i64);
                        }
                    }
                    s.proxies_ui.nodes = nodes.into_iter().map(|n| (n.name.clone(), n)).collect();
                    s.proxies_ui.groups = groups;
                    s.proxies_version = s.proxies_version.wrapping_add(1);
                    s.ensure_proxy_icons_and_emojis_cached(cx);
                    s.recompute_globe_locations();
                    cx.notify();
                } else if s.core_status != CoreState::Running {
                    s.load_offline_proxies_from_active_yaml();
                    s.ensure_proxy_icons_and_emojis_cached(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn select_proxy(&mut self, group: String, proxy: String, cx: &mut Context<Self>) {
        let prev_now = self
            .proxies_ui
            .groups
            .iter()
            .find(|g| g.name == group)
            .map(|g| g.now.clone());
        let prev_setting = self.settings["selectedGroupProxies"].get(&group).cloned();
        if let Some(g) = self.proxies_ui.groups.iter_mut().find(|g| g.name == group) {
            g.now = proxy.clone();
        }
        if let Some(map) = self.settings["selectedGroupProxies"].as_object_mut() {
            map.insert(group.clone(), json!(proxy));
        } else {
            self.settings["selectedGroupProxies"] = json!({ group.clone(): proxy });
        }
        cx.notify();

        let services = self.services.clone();
        let auto_close = self.settings["general"]["autoCloseConnection"]
            .as_bool()
            .unwrap_or(false);
        let running = self.core_status == CoreState::Running;
        let group_c = group.clone();
        let proxy_c = proxy.clone();
        let group_rb = group.clone();
        let proxy_rb = proxy.clone();
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move {
                    if running {
                        services.api_client.select_proxy(&group, &proxy).await?;
                        if auto_close {
                            let _ = services.api_client.close_all_connections().await;
                        }
                    }
                    // Persist selection in selectedGroupProxies
                    let current = services.settings.get_value().await;
                    let mut map = current["selectedGroupProxies"]
                        .as_object()
                        .cloned()
                        .unwrap_or_default();
                    map.insert(group_c, json!(proxy_c));
                    let _ = services
                        .settings
                        .update_value(json!({ "selectedGroupProxies": map }))
                        .await;
                    Ok::<(), anyhow::Error>(())
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                if let Err(e) = res {
                    if let Some(prev) = prev_now {
                        if let Some(g) = s
                            .proxies_ui
                            .groups
                            .iter_mut()
                            .find(|g| g.name == group_rb && g.now == proxy_rb)
                        {
                            g.now = prev;
                        }
                    }
                    if let Some(map) = s.settings["selectedGroupProxies"].as_object_mut() {
                        if map.get(&group_rb).and_then(|v| v.as_str()) == Some(proxy_rb.as_str()) {
                            match prev_setting {
                                Some(v) => {
                                    map.insert(group_rb.clone(), v);
                                }
                                None => {
                                    map.remove(&group_rb);
                                }
                            }
                        }
                    }
                    s.push_toast(e.to_string(), ToastKind::Error, cx);
                }
                s.recompute_globe_locations();
                cx.notify();
            });
        })
        .detach();
    }

    pub fn test_node_delay(&mut self, node: String, cx: &mut Context<Self>) {
        let session_gen = self.session_gen;
        self.proxies_ui.testing_nodes.insert(node.clone());
        cx.notify();

        let services = self.services.clone();
        let test_url = self.settings["general"]["delayTestUrl"]
            .as_str()
            .unwrap_or("https://www.gstatic.com/generate_204")
            .to_string();
        let timeout = self.settings["general"]["delayTestTimeout"]
            .as_u64()
            .unwrap_or(5000);

        cx.spawn(async move |this, cx| {
            let n = node.clone();
            let res = services.tokio.clone().spawn(async move {
                    services
                        .api_client
                        .test_delay(&n, Some(&test_url), Some(timeout))
                        .await
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));

            let _ = this.update(cx, |s, cx| {
                if s.session_gen != session_gen {
                    return;
                }
                s.proxies_ui.testing_nodes.remove(&node);
                let val = match res {
                    Ok(ms) if ms > 0 => ms as i64,
                    _ => -1,
                };
                s.proxies_ui.delays.insert(node, val);
                s.recompute_globe_locations();
                cx.notify();
            });
        })
        .detach();
    }

    pub fn test_group_delay(&mut self, group_name: String, cx: &mut Context<Self>) {
        let Some(group) = self.proxies_ui.groups.iter().find(|g| g.name == group_name) else {
            return;
        };
        let session_gen = self.session_gen;
        let nodes: Vec<String> = group.all.clone();
        let requested_nodes = nodes.clone();
        self.proxies_ui.testing_groups.insert(group_name.clone());
        for n in &nodes {
            self.proxies_ui.testing_nodes.insert(n.clone());
        }
        cx.notify();

        let services = self.services.clone();
        let test_url = self.settings["general"]["delayTestUrl"]
            .as_str()
            .unwrap_or("https://www.gstatic.com/generate_204")
            .to_string();
        let timeout = self.settings["general"]["delayTestTimeout"]
            .as_u64()
            .unwrap_or(5000);
        let concurrency = self.settings["general"]["delayTestConcurrency"]
            .as_u64()
            .unwrap_or(6) as usize;

        cx.spawn(async move |this, cx| {
            let results = services.tokio.clone().spawn(async move {
                    services
                        .api_client
                        .test_delays_concurrent(nodes, Some(test_url), Some(timeout), concurrency)
                        .await
                })
                .await
                .unwrap_or_default();

            let _ = this.update(cx, |s, cx| {
                if s.session_gen != session_gen {
                    return;
                }
                s.proxies_ui.testing_groups.remove(&group_name);
                for n in &requested_nodes {
                    s.proxies_ui.testing_nodes.remove(n);
                }
                for (name, delay) in results {
                    s.proxies_ui
                        .delays
                        .insert(name, if delay > 0 { delay as i64 } else { -1 });
                }
                s.recompute_globe_locations();
                cx.notify();
            });
        })
        .detach();
    }

    pub fn test_all_proxies_delay(&mut self, cx: &mut Context<Self>) {
        if self.proxies_ui.testing_all
            || !self.proxies_ui.testing_groups.is_empty()
            || self.core_status != CoreState::Running
        {
            return;
        }
        let mut unique = HashSet::new();
        let mut nodes = Vec::new();
        for g in &self.proxies_ui.groups {
            if g.hidden || g.name.eq_ignore_ascii_case("GLOBAL") {
                continue;
            }
            for n in &g.all {
                let up = n.to_ascii_uppercase();
                if !matches!(up.as_str(), "DIRECT" | "REJECT" | "REJECT-DROP" | "PASS" | "COMPATIBLE")
                    && unique.insert(n.clone())
                {
                    nodes.push(n.clone());
                }
            }
        }
        if nodes.is_empty() {
            return;
        }
        let session_gen = self.session_gen;
        let requested_nodes = nodes.clone();
        self.proxies_ui.testing_all = true;
        for n in &nodes {
            self.proxies_ui.testing_nodes.insert(n.clone());
        }
        cx.notify();

        let services = self.services.clone();
        let test_url = self.settings["general"]["delayTestUrl"]
            .as_str()
            .unwrap_or("https://www.gstatic.com/generate_204")
            .to_string();
        let timeout = self.settings["general"]["delayTestTimeout"]
            .as_u64()
            .unwrap_or(5000);
        let concurrency = self.settings["general"]["delayTestConcurrency"]
            .as_u64()
            .unwrap_or(6) as usize;

        cx.spawn(async move |this, cx| {
            let results = services.tokio.clone().spawn(async move {
                    services
                        .api_client
                        .test_delays_concurrent(nodes, Some(test_url), Some(timeout), concurrency)
                        .await
                })
                .await
                .unwrap_or_default();

            let _ = this.update(cx, |s, cx| {
                if s.session_gen != session_gen {
                    return;
                }
                s.proxies_ui.testing_all = false;
                for n in &requested_nodes {
                    s.proxies_ui.testing_nodes.remove(n);
                }
                for (name, delay) in results {
                    s.proxies_ui
                        .delays
                        .insert(name, if delay > 0 { delay as i64 } else { -1 });
                }
                s.recompute_globe_locations();
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_providers_dialog(&mut self, is_proxy: bool, cx: &mut Context<Self>) {
        self.proxies_ui.providers_open = true;
        self.proxies_ui.providers_is_proxy = is_proxy;
        self.fetch_providers(cx);
        cx.notify();
    }

    pub fn fetch_providers(&mut self, cx: &mut Context<Self>) {
        let services = self.services.clone();
        let want_proxy = self.proxies_ui.providers_is_proxy;
        cx.spawn(async move |this, cx| {
            let items = services.tokio.clone().spawn(async move {
                    let mut list = Vec::new();
                    if want_proxy {
                        if let Ok(val) = services.api_client.get_proxy_providers().await {
                            if let Some(map) = val.get("providers").and_then(|v| v.as_object()) {
                                for (name, data) in map {
                                    let vtype = data["vehicleType"].as_str().unwrap_or("Compatible").to_string();
                                    if vtype.eq_ignore_ascii_case("Compatible") {
                                        continue;
                                    }
                                    let count = data["proxies"].as_array().map(|a| a.len()).unwrap_or(0);
                                    let updated = data["updatedAt"].as_str().unwrap_or("").to_string();
                                    list.push(ProviderItem {
                                        name: name.clone(),
                                        vehicle_type: vtype,
                                        count,
                                        updated_at: updated,
                                        is_proxy: true,
                                    });
                                }
                            }
                        }
                    } else if let Ok(val) = services.api_client.get_rule_providers().await {
                        if let Some(map) = val.get("providers").and_then(|v| v.as_object()) {
                            for (name, data) in map {
                                let vtype = data["vehicleType"].as_str().unwrap_or("File").to_string();
                                let count = data["ruleCount"].as_u64().unwrap_or(0) as usize;
                                let updated = data["updatedAt"].as_str().unwrap_or("").to_string();
                                list.push(ProviderItem {
                                    name: name.clone(),
                                    vehicle_type: vtype,
                                    count,
                                    updated_at: updated,
                                    is_proxy: false,
                                });
                            }
                        }
                    }
                    list.sort_by(|a, b| a.name.cmp(&b.name));
                    list
                })
                .await
                .unwrap_or_default();

            let _ = this.update(cx, |s, cx| {
                s.proxies_ui.providers_list = items;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn update_provider(&mut self, name: String, is_proxy: bool, cx: &mut Context<Self>) {
        let session_gen = self.session_gen;
        self.proxies_ui.updating_providers.insert(name.clone());
        cx.notify();
        let services = self.services.clone();
        let n = name.clone();
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move {
                    if is_proxy {
                        services.api_client.update_proxy_provider(&n).await
                    } else {
                        services.api_client.update_rule_provider(&n).await
                    }
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.proxies_ui.updating_providers.remove(&name);
                if s.session_gen != session_gen {
                    cx.notify();
                    return;
                }
                match res {
                    Ok(()) => {
                        let msg = cx.t_args("profiles", "profileUpdated", &[("name", &name)]);
                        s.push_toast(msg, ToastKind::Success, cx);
                        s.fetch_providers(cx);
                        if is_proxy {
                            s.fetch_proxies(cx);
                        } else {
                            s.fetch_rules(cx);
                        }
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn run_service_check(&mut self, node: String, tab: ServiceCheckTab, cx: &mut Context<Self>) {
        self.run_service_check_opts(node, tab, false, cx);
    }

    pub fn run_service_check_opts(
        &mut self,
        node: String,
        tab: ServiceCheckTab,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        let same_node = self.proxies_ui.service_check_node.as_deref() == Some(node.as_str());
        if !same_node {
            self.proxies_ui.service_check_geo_cache = None;
            self.proxies_ui.service_check_custom_cache = None;
            self.proxies_ui.service_check_ip_info = None;
        }
        self.proxies_ui.service_check_node = Some(node.clone());
        self.proxies_ui.service_check_tab = tab;

        if !force {
            let cached = match tab {
                ServiceCheckTab::GeoCheck => self
                    .proxies_ui
                    .service_check_geo_cache
                    .as_ref()
                    .filter(|(n, _)| n == &node)
                    .map(|(_, r)| r.clone()),
                ServiceCheckTab::Custom => self
                    .proxies_ui
                    .service_check_custom_cache
                    .as_ref()
                    .filter(|(n, _)| n == &node)
                    .map(|(_, r)| r.clone()),
            };
            if let Some(results) = cached {
                self.proxies_ui.service_check_running = false;
                self.proxies_ui.service_check_results = results;
                cx.notify();
                return;
            }
        }

        self.proxies_ui.service_check_gen = self.proxies_ui.service_check_gen.wrapping_add(1);
        let gen = self.proxies_ui.service_check_gen;
        self.proxies_ui.service_check_running = true;
        self.proxies_ui.service_check_results.clear();
        if force || !same_node {
            self.proxies_ui.service_check_ip_info = None;
        }
        cx.notify();

        let targets: Vec<ServiceCheckTarget> = match tab {
            ServiceCheckTab::GeoCheck => remnawave_geocheck_targets(),
            ServiceCheckTab::Custom => self.cached_service_check_targets.clone(),
        };

        let mixed_port = self.effective_core.mixed_port.max(1);
        let services = self.services.clone();
        let node_c = node.clone();
        cx.spawn(async move |this, cx| {
            let (ip_info, results) = services
                .tokio
                .clone()
                .spawn(async move {
                    if let Some(isolated) = services
                        .hooks
                        .run_isolated_service_check(node_c.clone(), targets.clone())
                        .await
                    {
                        return isolated;
                    }
                    run_service_checks_for_node(&services.api_client, mixed_port, &node_c, &targets)
                        .await
                })
                .await
                .unwrap_or((None, Vec::new()));

            let _ = this.update(cx, |s, cx| {
                // Ignore stale results if user closed modal or started a newer check
                if s.proxies_ui.service_check_gen != gen
                    || s.proxies_ui.service_check_node.as_deref() != Some(node.as_str())
                {
                    return;
                }
                s.proxies_ui.service_check_running = false;
                if ip_info.is_some() {
                    s.proxies_ui.service_check_ip_info = ip_info;
                }
                match tab {
                    ServiceCheckTab::GeoCheck => {
                        s.proxies_ui.service_check_geo_cache = Some((node.clone(), results.clone()));
                    }
                    ServiceCheckTab::Custom => {
                        s.proxies_ui.service_check_custom_cache =
                            Some((node.clone(), results.clone()));
                    }
                }
                if s.proxies_ui.service_check_tab == tab {
                    s.proxies_ui.service_check_results = results;
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ─── Connections ───────────────────────────────────────────────────────────

    /// The core-only tray mode has no page to display rule or connection rows.
    pub fn set_view_suspended(&mut self, suspended: bool, cx: &mut Context<Self>) {
        if self.view_suspended == suspended {
            return;
        }
        self.view_suspended = suspended;
        if suspended {
            self.release_rules();
            LocalGeoIp::clear_cache();
            crate::assets::clear_dynamic_assets();
            self.globe_chains = HashMap::new();
            self.globe_locations = Arc::default();
            self.proxies_ui.service_check_geo_cache = None;
            self.proxies_ui.service_check_custom_cache = None;
            self.proxies_ui.service_check_results.clear();
            self.proxies_ui.service_check_results.shrink_to_fit();
            self.whats_new_releases.clear();
            self.whats_new_releases.shrink_to_fit();
            self.logs.shrink_to_fit();
            self.app_logs.shrink_to_fit();
            if !self.connections_ui.paused {
                self.connections_ui.items = Arc::default();
                self.connections_version = self.connections_version.wrapping_add(1);
            }
        } else {
            if self.active_tab == NavTab::Dashboard {
                self.recompute_globe_locations();
            }
            if self.core_status == CoreState::Running {
                match self.active_tab {
                    NavTab::Rules => self.fetch_rules(cx),
                    NavTab::Dashboard | NavTab::Connections => self.fetch_connections(cx),
                    _ => {}
                }
            }
        }
        cx.notify();
    }

    fn needs_connection_rows(&self) -> bool {
        !self.view_suspended
            && (self.active_tab == NavTab::Connections
                || (self.active_tab == NavTab::Rules && self.split_tunnel_open))
    }

    pub fn fetch_connections(&mut self, cx: &mut Context<Self>) {
        if (self.connections_ui.paused && self.needs_connection_rows()) || self.connections_pending {
            return;
        }
        enum Snapshot {
            Usage(qzyrium_core::UsageSnapshot),
            Details(qzyrium_core::ConnectionsSnapshot),
        }
        self.connections_pending = true;
        let details = self.needs_connection_rows();
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move {
                if details {
                    services.api_client.get_connections_snapshot().await.map(Snapshot::Details)
                } else {
                    services.api_client.get_connection_usage().await.map(Snapshot::Usage)
                }
            }).await.unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.connections_pending = false;
                if s.core_status != CoreState::Running || (s.connections_ui.paused && s.needs_connection_rows()) { return; }
                if details != s.needs_connection_rows() {
                    s.fetch_connections(cx);
                    return;
                }
                if let Ok(Snapshot::Usage(snap)) = res {
                    s.traffic_accounting.update_from_usage_snapshot(&snap);
                    let rows = snap.connections.unwrap_or_default();
                    s.connections_ui.download_total = snap.download_total;
                    s.connections_ui.upload_total = snap.upload_total;
                    if !s.view_suspended && s.active_tab == NavTab::Dashboard {
                        s.globe_chains.clear();
                        if !s.lite_dashboard {
                            for row in rows {
                                *s.globe_chains.entry(row.chains.unwrap_or_default()).or_default() += 1;
                            }
                            s.recompute_globe_locations();
                        }
                        cx.notify();
                    }
                } else if let Ok(Snapshot::Details(snap)) = res {
                    s.traffic_accounting.update_from_snapshot(&snap);
                    s.connections_ui.download_total = snap.download_total;
                    s.connections_ui.upload_total = snap.upload_total;
                    // Keep ConnectionDetailsDialog snapshot alive even after connection closes (matches classic)
                    if let Some(ref sel_id) = s.connections_ui.selected_id {
                        if let Some(live) = snap.connections.iter().find(|c| &c.id == sel_id) {
                            s.connections_ui.selected_snapshot = Some(live.clone());
                        }
                    }
                    s.connections_ui.items = Arc::new(snap.connections);
                    s.connections_version = s.connections_version.wrapping_add(1);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn close_connection(&mut self, id: String, cx: &mut Context<Self>) {
        let services = self.services.clone();
        let id_c = id.clone();
        cx.spawn(async move |this, cx| {
            let _ = services.tokio.clone().spawn(async move { services.api_client.close_connection(&id_c).await })
                .await;
            let _ = this.update(cx, |s, cx| {
                Arc::make_mut(&mut s.connections_ui.items).retain(|c| c.id != id);
                s.connections_version = s.connections_version.wrapping_add(1);
                if s.connections_ui.selected_id.as_deref() == Some(&id) {
                    s.connections_ui.selected_id = None;
                    s.connections_ui.selected_snapshot = None;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn close_process_connections(&mut self, process: String, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .connections_ui
            .items
            .iter()
            .filter(|c| c.display_process() == process)
            .map(|c| c.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let _ = services.tokio.clone().spawn(async move {
                    for id in ids {
                        let _ = services.api_client.close_connection(&id).await;
                    }
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                Arc::make_mut(&mut s.connections_ui.items)
                    .retain(|c| c.display_process() != process);
                s.connections_version = s.connections_version.wrapping_add(1);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn close_all_connections(&mut self, cx: &mut Context<Self>) {
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let _ = services.tokio.clone().spawn(async move { services.api_client.close_all_connections().await })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.connections_ui.items = Arc::default();
                s.connections_ui.selected_id = None;
                s.connections_ui.selected_snapshot = None;
                s.connections_version = s.connections_version.wrapping_add(1);
                cx.notify();
            });
        })
        .detach();
    }

    // ─── Rules & Profile Rule Editor ───────────────────────────────────────────

    fn release_rules(&mut self) {
        // Invalidate pending responses even if the user immediately reopens Rules.
        self.rules_request = self.rules_request.wrapping_add(1);
        self.rules = Arc::default();
        self.rules_version = self.rules_version.wrapping_add(1);
    }

    pub fn fetch_rules(&mut self, cx: &mut Context<Self>) {
        if self.view_suspended || self.active_tab != NavTab::Rules || self.core_status != CoreState::Running {
            return;
        }
        self.rules_request = self.rules_request.wrapping_add(1);
        let request = self.rules_request;
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move { services.api_client.get_rules().await })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                if request != s.rules_request || s.core_status != CoreState::Running {
                    return;
                }
                if let Ok(rules) = res {
                    if s.rule_type_filter != "all"
                        && !rules.iter().any(|r| r.rule_type == s.rule_type_filter)
                    {
                        s.rule_type_filter = "all".into();
                    }
                    s.rules = Arc::new(rules);
                    s.rules_version = s.rules_version.wrapping_add(1);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Deterministic semantic fingerprint of the visual rule list so dirty detection
    /// accurately reflects real changes (and clears automatically if a user reverts an edit).
    pub fn visual_rules_fingerprint(rules: &[VisualRuleItem]) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        rules.len().hash(&mut h);
        for r in rules {
            r.rule_type.hash(&mut h);
            r.payload.hash(&mut h);
            r.proxy.hash(&mut h);
            r.additional_params.hash(&mut h);
            r.is_deleted.hash(&mut h);
            r.enabled.hash(&mut h);
            r.validation_error.hash(&mut h);
        }
        h.finish()
    }

    pub fn sync_rule_editor_dirty(&mut self) {
        self.rule_editor_dirty =
            Self::visual_rules_fingerprint(&self.visual_rules) != self.visual_rules_initial_fingerprint;
    }

    pub fn open_profile_rule_editor(&mut self, profile_id: String, cx: &mut Context<Self>) {
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
        let gen = self.modal_open_gen;
        let services = self.services.clone();
        let pid = profile_id.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move {
                    let profile = services
                        .profiles
                        .get_profile_by_id(&pid)
                        .await
                        .ok_or_else(|| anyhow::anyhow!("Profile not found"))?;
                    let yaml = services.profiles.get_profile_content(&pid).await?;
                    Ok::<(ProfileItem, String), anyhow::Error>((profile, yaml))
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                if s.modal_open_gen != gen
                    || s.active_tab != NavTab::Profiles
                    || !s.profiles_ui.items.iter().any(|p| p.id == profile_id)
                {
                    return;
                }
                match res {
                    Ok((profile, yaml)) => {
                        let base = parse_base_rules_from_yaml(&yaml);
                        let merged = merge_rule_overrides(&base, &profile.custom_rules);
                        let targets = collect_proxy_groups_from_yaml(&yaml);
                        s.closing_dialog = None;
                        s.visual_base_rules = base;
                        s.visual_rules_initial_fingerprint = Self::visual_rules_fingerprint(&merged);
                        s.visual_rules = merged;
                        s.rule_editor_targets = targets;
                        s.rule_editor_dirty = false;
                        s.rule_editor_error = None;
                        s.profiles_ui.rule_editor_profile_id = Some(profile_id);
                        cx.notify();
                    }
                    Err(e) => {
                        s.push_toast(e.to_string(), ToastKind::Error, cx);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn save_profile_visual_rules(&mut self, cx: &mut Context<Self>) {
        let Some(profile_id) = self.profiles_ui.rule_editor_profile_id.clone() else {
            return;
        };
        let overrides = to_custom_rules(&self.visual_rules);
        let services = self.services.clone();
        let is_active = self.profiles_ui.active_id.as_deref() == Some(profile_id.as_str());
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move {
                    let profile_yaml = services.profiles.get_profile_content(&profile_id).await?;
                    let validated = services
                        .hooks
                        .validate_profile_rules(profile_yaml, overrides)
                        .await?;
                    let quarantined_count = validated
                        .iter()
                        .filter(|r| !r.is_deleted && r.validation_error.is_some())
                        .count();
                    let updated = services
                        .profiles
                        .save_custom_rules(&profile_id, validated)
                        .await?;
                    Ok::<(ProfileItem, usize), anyhow::Error>((updated, quarantined_count))
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok((updated, quarantined_count)) => {
                        let merged = merge_rule_overrides(&s.visual_base_rules, &updated.custom_rules);
                        s.visual_rules_initial_fingerprint = Self::visual_rules_fingerprint(&merged);
                        s.visual_rules = merged;
                        if let Some(p) = s.profiles_ui.items.iter_mut().find(|p| p.id == updated.id) {
                            *p = updated;
                        }
                        s.rule_editor_dirty = false;
                        s.rule_editor_error = None;
                        s.finish_close("prof-rule-ed-backdrop");
                        if quarantined_count > 0 {
                            let count_s = quarantined_count.to_string();
                            let msg = cx.t_args(
                                "profiles",
                                "rulesSavedWithQuarantined",
                                &[("count", &count_s)],
                            );
                            s.push_toast(msg, ToastKind::Warning, cx);
                        } else {
                            let msg = cx.t("profiles", "rulesSaved");
                            s.push_toast(msg, ToastKind::Success, cx);
                        }
                        if is_active {
                            s.reload_core_if_running(cx);
                        }
                    }
                    Err(e) => {
                        let localized =
                            crate::error_i18n::localize_error_message(&e.to_string(), cx.i18n());
                        s.rule_editor_error = Some(localized.clone());
                        s.push_toast(localized, ToastKind::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Add a quick custom rule to the active profile (non-destructively via `custom_rules`) and reload core!
    pub fn add_quick_custom_rule(
        &mut self,
        rule_type: String,
        payload: String,
        proxy: String,
        position: String,
        cx: &mut Context<Self>,
    ) {
        let Some(active_id) = self.profiles_ui.active_id.clone() else {
            let msg = cx.t("connections", "noActiveProfile");
            self.push_toast(msg, ToastKind::Warning, cx);
            return;
        };
        if let Err(err) = qzyrium_core::rule_editor::validate_rule_payload(&rule_type, &payload) {
            self.push_toast(err, ToastKind::Error, cx);
            return;
        }
        if let Err(err) = qzyrium_core::rule_editor::validate_rule_proxy(&proxy) {
            self.push_toast(err, ToastKind::Error, cx);
            return;
        }
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move {
                    let is_bottom = position == "bottom";
                    let item = qzyrium_core::CustomRuleItem {
                        id: uuid::Uuid::new_v4().to_string(),
                        rule_type: rule_type.trim().to_ascii_uppercase(),
                        payload: payload.trim().to_string(),
                        proxy: proxy.trim().to_string(),
                        additional_params: Vec::new(),
                        position: Some(position),
                        offset: if is_bottom { None } else { Some(0) },
                        source_rule: None,
                        source_occurrence: None,
                        replacement_rule: None,
                        is_deleted: false,
                        enabled: true,
                        validation_error: None,
                    };
                    services
                        .profiles
                        .mutate_custom_rules(&active_id, move |rules| {
                            if is_bottom {
                                rules.push(item);
                            } else {
                                for existing in rules.iter_mut() {
                                    if existing.position.as_deref() != Some("bottom") {
                                        if let Some(off) = existing.offset {
                                            existing.offset = Some(off + 1);
                                        }
                                    }
                                }
                                rules.insert(0, item);
                            }
                        })
                        .await
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));

            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(updated) => {
                        if let Some(p) = s.profiles_ui.items.iter_mut().find(|p| p.id == updated.id) {
                            *p = updated;
                        }
                        let msg = cx.t("connections", "ruleCreated");
                        s.push_toast(msg, ToastKind::Success, cx);
                        s.reload_core_if_running(cx);
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Save split-tunneling process rules into active profile's `custom_rules` non-destructively!
    pub fn save_split_tunneling_rules(
        &mut self,
        entries: Vec<(String, String, String)>, // (rule_type: PROCESS-NAME|PROCESS-PATH, payload, proxy)
        cx: &mut Context<Self>,
    ) {
        let Some(active_id) = self.profiles_ui.active_id.clone() else {
            let msg = cx.t("connections", "noActiveProfile");
            self.push_toast(msg, ToastKind::Warning, cx);
            return;
        };
        for (rt, payload, proxy) in &entries {
            if let Err(err) = qzyrium_core::rule_editor::validate_rule_payload(rt, payload) {
                self.push_toast(err, ToastKind::Error, cx);
                return;
            }
            if let Err(err) = qzyrium_core::rule_editor::validate_rule_proxy(proxy) {
                self.push_toast(err, ToastKind::Error, cx);
                return;
            }
        }
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move {
                    services
                        .profiles
                        .mutate_custom_rules(&active_id, move |rules| {
                            let is_managed_split = |r: &qzyrium_core::CustomRuleItem| {
                                r.source_rule.is_none()
                                    && !r.is_deleted
                                    && r.enabled
                                    && r.position.as_deref() != Some("bottom")
                                    && matches!(
                                        r.rule_type.as_str(),
                                        "PROCESS-NAME" | "PROCESS-PATH"
                                    )
                            };
                            let removed_offsets: Vec<Option<usize>> = rules
                                .iter()
                                .filter(|r| is_managed_split(r))
                                .map(|r| r.offset)
                                .collect();
                            rules.retain(|r| !is_managed_split(r));

                            let new_count = entries.len();
                            for existing in rules.iter_mut() {
                                if existing.position.as_deref() != Some("bottom") {
                                    if let Some(off) = existing.offset {
                                        let removed_before = removed_offsets
                                            .iter()
                                            .filter(|ro| ro.is_none_or(|v| v < off))
                                            .count();
                                        existing.offset =
                                            Some(off.saturating_sub(removed_before) + new_count);
                                    }
                                }
                            }

                            for (idx, (rt, payload, proxy)) in entries.into_iter().enumerate() {
                                rules.insert(
                                    idx,
                                    qzyrium_core::CustomRuleItem {
                                        id: uuid::Uuid::new_v4().to_string(),
                                        rule_type: rt,
                                        payload: payload.trim().to_string(),
                                        proxy: proxy.trim().to_string(),
                                        additional_params: Vec::new(),
                                        position: Some("top".into()),
                                        offset: Some(idx),
                                        source_rule: None,
                                        source_occurrence: None,
                                        replacement_rule: None,
                                        is_deleted: false,
                                        enabled: true,
                                        validation_error: None,
                                    },
                                );
                            }
                        })
                        .await
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));

            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(updated) => {
                        if let Some(p) = s.profiles_ui.items.iter_mut().find(|p| p.id == updated.id) {
                            *p = updated;
                        }
                        let msg = cx.t("rules", "splitTunnelingSaved");
                        s.push_toast(msg, ToastKind::Success, cx);
                        s.reload_core_if_running(cx);
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ─── Profiles ──────────────────────────────────────────────────────────────

    fn build_fetch_options(&self) -> ProfileFetchOptions {
        ProfileFetchOptions {
            custom_ua: None,
            default_ua: self.settings["general"]["userAgent"]
                .as_str()
                .map(String::from),
            send_hwid: false,
            update_via_proxy: false,
            proxy_port: if self.core_status == CoreState::Running {
                Some(self.effective_core.mixed_port)
            } else {
                None
            },
            timeout_secs: self.settings["kernel"]["subscriptionTimeoutSeconds"].as_u64(),
        }
    }

    pub fn refresh_profiles(&mut self, cx: &mut Context<Self>) {
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let (profs, active) = services.tokio.clone().spawn(async move {
                    let p = services.profiles.get_profiles().await;
                    let a = services.profiles.get_active_profile_id().await;
                    (p, a)
                })
                .await
                .unwrap_or_default();
            let _ = this.update(cx, |s, cx| {
                s.profiles_ui.items = profs;
                s.profiles_ui.active_id = active;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn update_all_profiles(&mut self, cx: &mut Context<Self>) {
        if self.profiles_ui.updating_all {
            return;
        }
        self.profiles_ui.updating_all = true;
        let opts = self.build_fetch_options();
        let services = self.services.clone();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let (results, active_yaml) = services
                .tokio
                .clone()
                .spawn(async move {
                    let res = services.profiles.update_all_remote_profiles(opts).await;
                    let yaml = services
                        .profiles
                        .get_active_profile_content()
                        .await
                        .unwrap_or_default();
                    (res, yaml)
                })
                .await
                .unwrap_or_default();

            let _ = this.update(cx, |s, cx| {
                s.profiles_ui.updating_all = false;
                let mut ok_count = 0usize;
                let mut err_count = 0usize;
                let mut active_updated = false;
                for (id, res) in results {
                    match res {
                        Ok(updated) => {
                            ok_count += 1;
                            if s.profiles_ui.active_id.as_deref() == Some(id.as_str()) {
                                active_updated = true;
                            }
                            if let Some(p) = s.profiles_ui.items.iter_mut().find(|p| p.id == id) {
                                *p = updated;
                            }
                        }
                        Err(_) => err_count += 1,
                    }
                }
                if err_count == 0 {
                    let msg = cx.t_args(
                        "profiles",
                        "updatedSubscriptionsCount",
                        &[("count", &ok_count.to_string())],
                    );
                    s.push_toast(msg, ToastKind::Success, cx);
                } else {
                    let msg = cx.t_args(
                        "profiles",
                        "updatedSubscriptionsPartial",
                        &[
                            ("ok", &ok_count.to_string()),
                            ("failed", &err_count.to_string()),
                        ],
                    );
                    s.push_toast(msg, ToastKind::Warning, cx);
                }
                s.ensure_profile_logos_cached(cx);
                s.ensure_proxy_icons_and_emojis_cached(cx);
                if active_updated {
                    s.set_active_profile_yaml(&active_yaml);
                    if s.core_status == CoreState::Running {
                        s.reload_core_if_running(cx);
                    } else {
                        s.load_offline_proxies_from_yaml(&active_yaml);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn add_profile(&mut self, dto: AddProfileDto, cx: &mut Context<Self>) {
        if self.profiles_ui.add_submitting {
            return;
        }
        self.profiles_ui.add_submitting = true;
        self.profiles_ui.add_error = None;
        cx.notify();

        let opts = self.build_fetch_options();
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move {
                    let item = services.profiles.add_profile_with_options(dto, opts).await?;
                    let active = services.profiles.get_active_profile_id().await;
                    if let Some(ref aid) = active {
                        let _ = services
                            .settings
                            .update_value(json!({ "activeProfileId": aid }))
                            .await;
                    }
                    let active_yaml = services
                        .profiles
                        .get_active_profile_content()
                        .await
                        .unwrap_or_default();
                    Ok::<(ProfileItem, Option<String>, String), anyhow::Error>((item, active, active_yaml))
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));

            let _ = this.update(cx, |s, cx| {
                s.profiles_ui.add_submitting = false;
                match res {
                    Ok((item, active, active_yaml)) => {
                        s.profiles_ui.items.push(item.clone());
                        s.profiles_ui.active_id = active;
                        s.profiles_ui.add_dialog_open = false;
                        s.profiles_ui.add_prefill_url = None;
                        s.profiles_ui.add_prefill_name = None;
                        s.set_active_profile_yaml(&active_yaml);
                        if s.core_status != CoreState::Running {
                            s.load_offline_proxies_from_yaml(&active_yaml);
                        }
                        s.ensure_profile_logos_cached(cx);
                        s.ensure_backgrounds_cached(cx);
                        s.ensure_proxy_icons_and_emojis_cached(cx);
                        let msg = cx.t_args("profiles", "profileAdded", &[("name", &item.name)]);
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Err(e) => {
                        let localized =
                            crate::error_i18n::localize_error_message(&e.to_string(), cx.i18n());
                        s.profiles_ui.add_error = Some(localized.clone());
                        s.push_toast(localized, ToastKind::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn activate_profile(&mut self, id: String, cx: &mut Context<Self>) {
        if self.busy || self.profiles_ui.activating_id.is_some() {
            return;
        }
        self.busy = true;
        self.profiles_ui.activating_id = Some(id.clone());
        cx.notify();

        let services = self.services.clone();
        let running = self.core_status == CoreState::Running;
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move {
                    let yaml = services.profiles.get_profile_content(&id).await?;
                    let previous = services.profiles.get_active_profile_id().await;
                    let old_setting = services.settings.get_value().await["activeProfileId"].clone();
                    services.settings.update_value(json!({ "activeProfileId": id })).await?;
                    services.profiles.set_active_profile_id(Some(id.clone())).await;
                    if running {
                        if let Err(err) = services.hooks.reload_core().await {
                            services.profiles.set_active_profile_id(previous).await;
                            services.settings.update_value(json!({ "activeProfileId": old_setting })).await
                                .map_err(|rollback| anyhow::anyhow!("{err}. Profile rollback: {rollback}"))?;
                            services.hooks.reload_core().await
                                .map_err(|rollback| anyhow::anyhow!("{err}. Core rollback: {rollback}"))?;
                            return Err(err);
                        }
                    }
                    Ok::<(String, String), anyhow::Error>((id, yaml))
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));

            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                s.profiles_ui.activating_id = None;
                match res {
                    Ok((aid, yaml)) => {
                        s.settings["activeProfileId"] = json!(aid);
                        s.profiles_ui.active_id = Some(aid);
                        s.set_active_profile_yaml(&yaml);
                        s.proxies_ui.expanded_groups.clear();
                        s.load_offline_proxies_from_yaml(&yaml);
                        s.ensure_backgrounds_cached(cx);
                        s.ensure_proxy_icons_and_emojis_cached(cx);
                        if s.core_status == CoreState::Running {
                            s.fetch_proxies(cx);
                            s.fetch_rules(cx);
                            s.recompute_globe_locations();
                        }
                    }
                    Err(e) => {
                        s.push_toast(e.to_string(), ToastKind::Error, cx);
                    }
                }
                s.drain_pending_reload(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn update_profile(&mut self, id: String, cx: &mut Context<Self>) {
        self.profiles_ui.updating_ids.insert(id.clone());
        cx.notify();

        let opts = self.build_fetch_options();
        let services = self.services.clone();
        let id_c = id.clone();
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move {
                    let updated = services
                        .profiles
                        .update_profile_with_options(&id_c, opts)
                        .await?;
                    let yaml = services
                        .profiles
                        .get_profile_content(&id_c)
                        .await
                        .unwrap_or_default();
                    Ok::<(ProfileItem, String), anyhow::Error>((updated, yaml))
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));

            let _ = this.update(cx, |s, cx| {
                s.profiles_ui.updating_ids.remove(&id);
                match res {
                    Ok((updated, yaml)) => {
                        let is_active = s.profiles_ui.active_id.as_deref() == Some(id.as_str());
                        if let Some(p) = s.profiles_ui.items.iter_mut().find(|p| p.id == id) {
                            *p = updated.clone();
                        }
                        s.ensure_profile_logos_cached(cx);
                        s.ensure_backgrounds_cached(cx);
                        let msg = cx.t_args("profiles", "profileUpdated", &[("name", &updated.name)]);
                        s.push_toast(msg, ToastKind::Success, cx);
                        if is_active {
                            s.set_active_profile_yaml(&yaml);
                            if s.core_status == CoreState::Running {
                                s.reload_core_if_running(cx);
                            } else {
                                s.load_offline_proxies_from_yaml(&yaml);
                            }
                        }
                        s.ensure_proxy_icons_and_emojis_cached(cx);
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn delete_profile(&mut self, id: String, cx: &mut Context<Self>) {
        let was_active = self.profiles_ui.active_id.as_deref() == Some(id.as_str());
        let services = self.services.clone();
        let id_c = id.clone();
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move {
                    services.profiles.delete_profile(&id_c).await?;
                    let active = services.profiles.get_active_profile_id().await;
                    let _ = services
                        .settings
                        .update_value(json!({ "activeProfileId": active }))
                        .await;
                    let active_yaml = services
                        .profiles
                        .get_active_profile_content()
                        .await
                        .unwrap_or_default();
                    Ok::<(Option<String>, String), anyhow::Error>((active, active_yaml))
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));

            let _ = this.update(cx, |s, cx| {
                s.profiles_ui.delete_confirm_id = None;
                match res {
                    Ok((active, active_yaml)) => {
                        s.profiles_ui.items.retain(|p| p.id != id);
                        s.profiles_ui.active_id = active;
                        s.modal_open_gen = s.modal_open_gen.wrapping_add(1);
                        if s.profiles_ui.info_dialog_id.as_deref() == Some(id.as_str()) {
                            s.profiles_ui.info_dialog_id = None;
                        }
                        if s.profiles_ui.editor_dialog_id.as_deref() == Some(id.as_str()) {
                            s.finish_close("file-editor-backdrop");
                        }
                        if s.profiles_ui.rule_editor_profile_id.as_deref() == Some(id.as_str()) {
                            s.finish_close("prof-rule-ed-backdrop");
                        }
                        if s.profiles_ui.diff_dialog_id.as_deref() == Some(id.as_str()) {
                            s.finish_close("diff-backdrop");
                        }
                        if was_active {
                            s.set_active_profile_yaml(&active_yaml);
                            if s.core_status == CoreState::Running {
                                if s.profiles_ui.active_id.is_some() {
                                    s.reload_core_if_running(cx);
                                } else {
                                    s.toggle_kernel(cx);
                                }
                            } else {
                                s.load_offline_proxies_from_yaml(&active_yaml);
                            }
                        }
                        let msg = cx.t("profiles", "profileDeleted");
                        s.push_toast(msg, ToastKind::Info, cx);
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn save_profile_item(&mut self, updated: ProfileItem, cx: &mut Context<Self>) {
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move { services.profiles.update_profile_item(updated).await })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(item) => {
                        if let Some(p) = s.profiles_ui.items.iter_mut().find(|p| p.id == item.id) {
                            *p = item;
                        }
                        s.profiles_ui.info_dialog_id = None;
                        let msg = cx.t("profiles", "profileSettingsSaved");
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_profile_editor(&mut self, id: String, cx: &mut Context<Self>) {
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
        let gen = self.modal_open_gen;
        let services = self.services.clone();
        let id_c = id.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move { services.profiles.get_profile_content(&id_c).await })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                if s.modal_open_gen != gen
                    || s.active_tab != NavTab::Profiles
                    || !s.profiles_ui.items.iter().any(|p| p.id == id)
                {
                    return;
                }
                match res {
                    Ok(content) => {
                        s.closing_dialog = None;
                        s.profiles_ui.editor_original = content;
                        s.profiles_ui.editor_show_diff = false;
                        s.profiles_ui.editor_side_by_side = false;
                        s.profiles_ui.editor_dialog_id = Some(id);
                    }
                    Err(e) => {
                        s.push_toast(e.to_string(), ToastKind::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn save_profile_editor(&mut self, id: String, content: String, cx: &mut Context<Self>) {
        let is_active = self.profiles_ui.active_id.as_deref() == Some(id.as_str());
        let services = self.services.clone();
        let content_c = content.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move {
                    let custom_rules = services
                        .profiles
                        .get_profile_by_id(&id)
                        .await
                        .map(|p| p.custom_rules)
                        .unwrap_or_default();
                    services
                        .hooks
                        .validate_profile_yaml(content_c.clone(), custom_rules)
                        .await?;
                    services.profiles.save_profile_content(&id, &content_c).await
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(()) => {
                        s.finish_close("file-editor-backdrop");
                        if is_active {
                            s.set_active_profile_yaml(&content);
                            if s.core_status == CoreState::Running {
                                s.reload_core_if_running(cx);
                            } else {
                                s.load_offline_proxies_from_yaml(&content);
                            }
                        }
                        let msg = cx.t("profiles", "profileYamlSaved");
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_profile_diff(&mut self, id: String, cx: &mut Context<Self>) {
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
        let gen = self.modal_open_gen;
        let services = self.services.clone();
        let id_c = id.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move {
                    let raw = services.profiles.get_profile_content(&id_c).await?;
                    let custom_rules = services
                        .profiles
                        .get_profile_by_id(&id_c)
                        .await
                        .map(|p| p.custom_rules)
                        .unwrap_or_default();
                    let settings = services.settings.get_value().await;
                    let builder = ActiveConfigBuilder::from_settings(settings);
                    let rendered = builder
                        .render_with_rules(&raw, &custom_rules)
                        .unwrap_or_else(|e| format!("# Render error: {}", e));
                    Ok::<(String, String), anyhow::Error>((raw, rendered))
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                if s.modal_open_gen != gen
                    || s.active_tab != NavTab::Profiles
                    || !s.profiles_ui.items.iter().any(|p| p.id == id)
                {
                    return;
                }
                match res {
                    Ok((raw, rendered)) => {
                        s.closing_dialog = None;
                        s.profiles_ui.diff_raw = raw;
                        s.profiles_ui.diff_rendered = rendered;
                        s.profiles_ui.diff_dialog_id = Some(id);
                    }
                    Err(e) => {
                        s.push_toast(e.to_string(), ToastKind::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ─── Settings, Preview, Backup, Diagnostics, Updates ───────────────────────

    pub fn save_settings_patch(&mut self, patch: Value, cx: &mut Context<Self>) {
        self.save_settings_patch_then(patch, cx, |_, _, _| {});
    }

    pub(crate) fn save_settings_patch_then(
        &mut self,
        patch: Value,
        cx: &mut Context<Self>,
        done: impl FnOnce(bool, &mut Self, &mut Context<Self>) + 'static,
    ) {
        self.settings_save_gen = self.settings_save_gen.wrapping_add(1);
        let gen = self.settings_save_gen;
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move { services.settings.update_value(patch).await })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                let saved = res.is_ok();
                match res {
                    Ok(v) => {
                        if s.settings_save_gen == gen {
                            s.settings = v.clone();
                            s.effective_core = ActiveConfigBuilder::from_settings(v)
                                .resolve_effective_core_from_header(
                                    s.cached_profile_header.mixed_port,
                                    s.cached_profile_header.log_level.as_deref(),
                                );
                            s.refresh_service_check_targets();
                        }
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                done(saved, s, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_config_preview(&mut self, cx: &mut Context<Self>) {
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
        let gen = self.modal_open_gen;
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move {
                    let s = services.settings.get_value().await;
                    let (profile, raw) = services.profiles.get_active_profile_with_content().await?;
                    let rendered = ActiveConfigBuilder::from_settings(s)
                        .render_with_rules(&raw, &profile.custom_rules)
                        .unwrap_or_else(|e| format!("# Config synthesis error: {}", e));
                    Ok::<(String, String), anyhow::Error>((raw, rendered))
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                if s.modal_open_gen != gen
                    || !matches!(
                        s.active_tab,
                        NavTab::Settings | NavTab::SysProxy | NavTab::Tun | NavTab::Mihomo
                    )
                {
                    return;
                }
                match res {
                    Ok((raw, rendered)) => {
                        s.closing_dialog = None;
                        s.config_preview_raw = raw;
                        s.config_preview_yaml = rendered.into();
                        s.config_preview_diff = false;
                        s.config_preview_open = true;
                    }
                    Err(e) => {
                        s.push_toast(e.to_string(), ToastKind::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn download_geodata(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        if !self.geodata_downloading.insert(kind.to_string()) {
            return;
        }
        let (url, filename) = match kind {
            "geoip" => (
                "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb",
                "Country.mmdb",
            ),
            "geoip-dat" => (
                "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geoip.dat",
                "geoip.dat",
            ),
            _ => (
                "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geosite.dat",
                "geosite.dat",
            ),
        };
        let mirror = self.settings["kernel"]["coreDownloadMirror"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let dest = self.services.data_dir.join("run").join(filename);
        let dl_msg = cx.t_args("networksettings", "geoDownloading", &[("file", filename)]);
        self.push_toast(dl_msg, ToastKind::Info, cx);

        let services = self.services.clone();
        LocalGeoIp::clear_cache();
        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move { download_geo_file(url, &mirror, &dest).await })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.geodata_downloading.remove(kind);
                match res {
                    Ok(bytes) => {
                        LocalGeoIp::clear_cache();
                        s.recompute_globe_locations();
                        let msg = cx.t_args(
                            "networksettings",
                            "geoUpdatedFile",
                            &[("file", filename), ("kb", &(bytes / 1024).to_string())],
                        );
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Err(e) => {
                        let msg = format!("{} ({})", cx.t("networksettings", "geoUpdateFailed"), e);
                        s.push_toast(msg, ToastKind::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn export_backup(&mut self, cx: &mut Context<Self>) {
        if self.file_dialog_open {
            return;
        }
        self.file_dialog_open = true;
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move {
                    let json = export_backup_json(
                        &services.settings,
                        &services.profiles,
                        &services.data_dir,
                        &services.app_version,
                    )
                    .await?;
                    tokio::task::spawn_blocking(move || {
                        let chosen = rfd::FileDialog::new()
                            .set_file_name("qzyrium-backup.json")
                            .add_filter("Qzyrium Backup", &["json"])
                            .save_file();
                        if let Some(path) = chosen {
                            qzyrium_core::atomic::write_atomic(&path, json.as_bytes(), false)?;
                            Ok::<Option<PathBuf>, anyhow::Error>(Some(path))
                        } else {
                            Ok(None)
                        }
                    })
                    .await?
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.file_dialog_open = false;
                match res {
                    Ok(Some(_p)) => {
                        let msg = cx.t("networksettings", "backupSaved");
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Ok(None) => {}
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn import_backup(&mut self, appearance: gpui::WindowAppearance, cx: &mut Context<Self>) {
        if self.file_dialog_open {
            return;
        }
        self.file_dialog_open = true;
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move {
                    let picked = tokio::task::spawn_blocking(|| {
                        const MAX_BACKUP_BYTES: u64 = 100 * 1024 * 1024;
                        let Some(path) = rfd::FileDialog::new()
                            .add_filter("Qzyrium Backup", &["json"])
                            .pick_file()
                        else {
                            return Ok::<Option<String>, anyhow::Error>(None);
                        };
                        let len = std::fs::metadata(&path)?.len();
                        if len > MAX_BACKUP_BYTES {
                            anyhow::bail!("Backup file exceeds maximum allowed size (100 MiB)");
                        }
                        Ok(Some(std::fs::read_to_string(&path)?))
                    })
                    .await??;
                    let Some(raw) = picked else {
                        return Ok(None);
                    };
                    let archive = import_backup_json(
                        &raw,
                        &services.settings,
                        &services.profiles,
                        &services.data_dir,
                    )
                    .await?;
                    let active = services.profiles.get_active_profile_id().await;
                    let active_yaml = services
                        .profiles
                        .get_active_profile_content()
                        .await
                        .unwrap_or_default();
                    Ok::<Option<(Value, Vec<ProfileItem>, Option<String>, String)>, anyhow::Error>(
                        Some((archive.settings, archive.profiles, active, active_yaml)),
                    )
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.file_dialog_open = false;
                match res {
                    Ok(Some((settings, profs, active, active_yaml))) => {
                        s.modal_open_gen = s.modal_open_gen.wrapping_add(1);
                        s.profiles_ui.info_dialog_id = None;
                        s.finish_close("file-editor-backdrop");
                        s.finish_close("prof-rule-ed-backdrop");
                        s.finish_close("diff-backdrop");
                        s.profiles_ui.delete_confirm_id = None;
                        s.connections_ui.selected_id = None;
                        s.connections_ui.selected_snapshot = None;
                        s.connections_ui.quick_rule_target = None;
                        s.reload_custom_themes();
                        s.reload_custom_localizations();
                        s.apply_settings_snapshot(&settings, appearance, cx);
                        s.profiles_ui.items = profs;
                        s.profiles_ui.active_id = active;
                        s.set_active_profile_yaml(&active_yaml);
                        if s.core_status != CoreState::Running {
                            s.load_offline_proxies_from_yaml(&active_yaml);
                        }
                        s.ensure_profile_logos_cached(cx);
                        s.ensure_backgrounds_cached(cx);
                        s.ensure_proxy_icons_and_emojis_cached(cx);
                        let msg = cx.t("networksettings", "backupRestored");
                        s.push_toast(msg, ToastKind::Success, cx);
                        s.reload_core_if_running(cx);
                    }
                    Ok(None) => {}
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn export_diagnostics(&mut self, cx: &mut Context<Self>) {
        if self.file_dialog_open {
            return;
        }
        self.file_dialog_open = true;
        let settings = self.settings.clone();
        let core_ver = self.core_version.clone();
        let elevated = self.is_elevated;
        let mihomo_logs: Vec<LogMessage> = self.logs.iter().map(|msg| (**msg).clone()).collect();
        let app_logs: Vec<LogMessage> = self.app_logs.iter().map(|msg| (**msg).clone()).collect();
        let services = self.services.clone();

        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn_blocking(move || {
                    let chosen = rfd::FileDialog::new()
                        .set_file_name("qzyrium-diagnostics.zip")
                        .add_filter("ZIP Archive", &["zip"])
                        .save_file();
                    let Some(path) = chosen else {
                        return Ok(None);
                    };
                    export_diagnostics_zip(
                        &path,
                        &settings,
                        &services.app_version,
                        &core_ver,
                        elevated,
                        &mihomo_logs,
                        &app_logs,
                    )?;
                    Ok::<Option<PathBuf>, anyhow::Error>(Some(path))
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.file_dialog_open = false;
                match res {
                    Ok(Some(_p)) => {
                        let msg = cx.t("networksettings", "diagnosticsSaved");
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Ok(None) => {}
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn check_for_core_updates(&mut self, cx: &mut Context<Self>) {
        if self.core_checking {
            return;
        }
        self.core_checking = true;
        cx.notify();

        let installed = self.core_version.clone();
        let channel = self.settings["kernel"]["channel"]
            .as_str()
            .unwrap_or("stable")
            .to_string();
        let mirror = self.settings["kernel"]["coreDownloadMirror"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let services = self.services.clone();

        cx.spawn(async move |this, cx| {
            let res = services.tokio.clone().spawn(async move { check_core_release(&installed, &channel, &mirror).await })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.core_checking = false;
                match res {
                    Ok(info) => {
                        let avail = info.update_available;
                        let latest = info.latest_version.clone().unwrap_or_default();
                        s.core_update_info = Some(info);
                        if avail {
                            let msg = format!("{}: {}", cx.t("networksettings", "coreUpdateAvailable"), latest);
                            s.push_toast(msg, ToastKind::Info, cx);
                        } else {
                            let msg = cx.t("networksettings", "coreIsUpToDate");
                            s.push_toast(msg, ToastKind::Success, cx);
                        }
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn install_core_update(&mut self, cx: &mut Context<Self>) {
        let Some(url) = self
            .core_update_info
            .as_ref()
            .and_then(|i| i.download_url.clone())
        else {
            return;
        };
        if self.busy || self.core_installing {
            return;
        }
        self.busy = true;
        self.core_installing = true;
        cx.notify();
        let channel = self.settings["kernel"]["channel"]
            .as_str()
            .unwrap_or("stable")
            .to_string();
        let services = self.services.clone();

        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move {
                    services
                        .hooks
                        .install_core_binary_for_channel(url, channel)
                        .await
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                s.core_installing = false;
                match res {
                    Ok(new_ver) => {
                        s.core_version = new_ver.clone();
                        s.core_update_info = None;
                        let msg = cx.t_args("networksettings", "coreUpdated", &[("version", &new_ver)]);
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                s.drain_pending_reload(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn switch_core_channel(&mut self, channel: String, cx: &mut Context<Self>) {
        if self.busy || self.core_installing {
            return;
        }
        let normalized = if channel == "alpha" { "alpha" } else { "stable" }.to_string();
        self.busy = true;
        self.core_installing = true;
        self.save_settings_patch(json!({ "kernel": { "channel": normalized } }), cx);
        self.core_update_info = None;
        cx.notify();
        let services = self.services.clone();
        let ch = normalized.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move { services.hooks.switch_core_channel(ch).await })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                s.core_installing = false;
                match res {
                    Ok(ver) if !ver.is_empty() => {
                        s.core_version = ver;
                    }
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Warning, cx),
                    _ => {}
                }
                s.drain_pending_reload(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn enter_core_only(&mut self, _cx: &mut Context<Self>) {
        self.services.hooks.enter_core_only();
    }

    fn local_proxy_url(&self) -> Option<String> {
        (self.core_status == CoreState::Running && self.effective_core.mixed_port > 0)
            .then(|| format!("http://127.0.0.1:{}", self.effective_core.mixed_port))
    }

    fn ensure_periodic_app_update_check(&mut self, cx: &mut Context<Self>) {
        if self.app_update_periodic_started {
            return;
        }
        self.app_update_periodic_started = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(6 * 60 * 60))
                .await;
            let keep_going = this
                .update(cx, |s, cx| {
                    if s.settings["general"]["autoCheckUpdates"]
                        .as_bool()
                        .unwrap_or(true)
                        && !s.app_checking_update
                    {
                        s.check_for_app_updates(false, cx);
                    }
                })
                .is_ok();
            if !keep_going {
                break;
            }
        })
        .detach();
    }

    pub fn download_and_launch_app_update(&mut self, cx: &mut Context<Self>) {
        if self.app_downloading_update {
            return;
        }
        let initial_installer_url = self.app_update_installer_url.clone();
        let initial_expected_sha = self.app_update_installer_sha256.clone();
        let fallback_proxy = self.local_proxy_url();
        self.app_downloading_update = true;
        self.app_update_progress = Some(0);
        cx.notify();
        let services = self.services.clone();
        let dest_dir = services.data_dir.join("updates");
        let (prog_tx, mut prog_rx) = tokio::sync::watch::channel::<u8>(0);

        // Live progress listener for sidebar & settings update buttons
        cx.spawn(async move |this, cx| {
            while prog_rx.changed().await.is_ok() {
                let pct = *prog_rx.borrow();
                if this
                    .update(cx, |s, cx| {
                        if s.app_downloading_update {
                            s.app_update_progress = Some(pct);
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move {
                    // Always resolve a real installer URL + SHA-256 instead of opening the browser releases page.
                    let (installer_url, expected_sha) =
                        if let (Some(u), Some(sha)) = (initial_installer_url, initial_expected_sha)
                        {
                            (u, Some(sha))
                        } else {
                            let fresh = check_app_update_with_proxy(
                                AppReleaseTarget::Desktop,
                                &services.app_version,
                                fallback_proxy.as_deref(),
                            )
                            .await?;
                            let url = fresh.installer_url.ok_or_else(|| {
                                anyhow::anyhow!(
                                    "No downloadable installer asset found for this platform in v{}",
                                    fresh.latest_version
                                )
                            })?;
                            (url, fresh.installer_sha256)
                        };

                    let progress_cb: Arc<dyn Fn(u8) + Send + Sync> = Arc::new(move |pct| {
                        let _ = prog_tx.send(pct);
                    });
                    let path = download_app_installer_with_progress(
                        AppReleaseTarget::Desktop,
                        &installer_url,
                        expected_sha.as_deref(),
                        &dest_dir,
                        fallback_proxy.as_deref(),
                        Some(progress_cb),
                    )
                    .await?;

                    // On Windows setup upgrades, stop Mihomo/proxy/watchdog BEFORE spawning the installer
                    // so the executable and sidecar files unlock cleanly without conflicts.
                    let is_win_setup = cfg!(windows)
                        && path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .map(|n| {
                                let l = n.to_ascii_lowercase();
                                l.ends_with(".exe") && l.contains("setup")
                            })
                            .unwrap_or(false);
                    if is_win_setup {
                        let _ = services.hooks.prepare_app_update_exit().await;
                    }

                    let should_quit = launch_downloaded_installer(path).await?;
                    Ok::<bool, anyhow::Error>(should_quit)
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.app_downloading_update = false;
                s.app_update_progress = None;
                match res {
                    Ok(true) => {
                        cx.notify();
                        // Close every open GPUI window immediately so the app exits cleanly
                        // without requiring the user to close the window manually.
                        let windows = cx.windows();
                        for handle in windows {
                            let _ = handle.update(cx, |_, window, _| {
                                window.remove_window();
                            });
                        }
                        cx.quit();
                        return;
                    }
                    Ok(false) => {}
                    Err(e) => {
                        s.push_toast(e.to_string(), ToastKind::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn check_for_app_updates(&mut self, notify_up_to_date: bool, cx: &mut Context<Self>) {
        if self.app_checking_update {
            return;
        }
        self.app_checking_update = true;
        cx.notify();
        let services = self.services.clone();
        let fallback_proxy = self.local_proxy_url();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move {
                    check_app_update_with_proxy(
                        AppReleaseTarget::Desktop,
                        &services.app_version,
                        fallback_proxy.as_deref(),
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.app_checking_update = false;
                match res {
                    Ok(status) => {
                        s.app_update_check_succeeded = true;
                        if status.update_available {
                            let is_new_notice = s.app_update_version.as_deref()
                                != Some(status.latest_version.as_str());
                            s.app_update_version = Some(status.latest_version.clone());
                            s.app_update_url = status.release_url;
                            s.app_update_installer_url = status.installer_url;
                            s.app_update_installer_sha256 = status.installer_sha256;
                            if is_new_notice || notify_up_to_date {
                                let msg = cx.t_args(
                                    "networksettings",
                                    "updateAvailable",
                                    &[("version", &status.latest_version)],
                                );
                                s.push_toast(msg, ToastKind::Info, cx);
                            }
                        } else {
                            s.app_update_version = None;
                            s.app_update_url = None;
                            s.app_update_installer_url = None;
                            s.app_update_installer_sha256 = None;
                            if notify_up_to_date {
                                let msg = cx.t("networksettings", "latestVersionInstalled");
                                s.push_toast(msg, ToastKind::Success, cx);
                            }
                        }
                    }
                    Err(e) => {
                        tracing::warn!("App update check failed: {e}");
                        if notify_up_to_date {
                            s.push_toast(e.to_string(), ToastKind::Error, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_whats_new(&mut self, cx: &mut Context<Self>) {
        self.whats_new_open = true;
        if self.whats_new_loading || !self.whats_new_releases.is_empty() {
            cx.notify();
            return;
        }
        self.whats_new_loading = true;
        cx.notify();
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn(async move {
                    fetch_whats_new_releases(AppReleaseTarget::Desktop, &services.app_version).await
                })
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or_default();
            let _ = this.update(cx, |s, cx| {
                s.whats_new_loading = false;
                s.whats_new_releases = res;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn import_custom_theme(&mut self, appearance: gpui::WindowAppearance, cx: &mut Context<Self>) {
        if self.file_dialog_open {
            return;
        }
        self.file_dialog_open = true;
        let data_dir = self.services.data_dir.clone();
        let title = cx.t("networksettings", "themeImportConflictTitle");
        let description = cx.t("networksettings", "themeImportConflictDescription");
        let replace = cx.t("networksettings", "themeImportReplace");
        let copy = cx.t("networksettings", "themeImportCopy");
        let copy_name = cx.t("networksettings", "themeCopyName");
        let cancel = cx.t("networksettings", "cancel");
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn_blocking(move || {
                    const MAX_THEME_BYTES: u64 = 256 * 1024;
                    let Some(path) = rfd::FileDialog::new()
                        .add_filter("Theme JSON", &["json"])
                        .pick_file()
                    else {
                        return Ok(None);
                    };
                    let len = std::fs::metadata(&path)?.len();
                    if len > MAX_THEME_BYTES {
                        anyhow::bail!("Theme file exceeds maximum allowed size (256 KiB)");
                    }
                    let raw = std::fs::read_to_string(&path)?;
                    let store = ThemeStore::new(&data_dir);
                    let mut pack: qzyrium_core::CustomThemePack = serde_json::from_str(&raw)?;
                    ThemeStore::validate(&pack)?;
                    if let Some(existing) = store.load_all().iter().find(|t| t.id.eq_ignore_ascii_case(&pack.id)) {
                        use rfd::{MessageButtons, MessageDialog, MessageDialogResult};
                        let choice = MessageDialog::new()
                            .set_title(title)
                            .set_description(description.replace("{name}", &existing.name))
                            .set_buttons(MessageButtons::YesNoCancelCustom(replace.clone(), copy.clone(), cancel))
                            .show();
                        if choice == MessageDialogResult::Custom(copy) || choice == MessageDialogResult::No {
                            pack.id = uuid::Uuid::new_v4().to_string();
                            pack.name = copy_name.replace("{name}", &pack.name.chars().take(64).collect::<String>());
                        } else if choice == MessageDialogResult::Custom(replace) || choice == MessageDialogResult::Yes {
                            pack.id = existing.id.clone();
                        } else {
                            return Ok(None);
                        }
                    }
                    store.save(&pack)?;
                    Ok::<Option<qzyrium_core::CustomThemePack>, anyhow::Error>(Some(pack))
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.file_dialog_open = false;
                match res {
                    Ok(Some(pack)) => {
                        s.reload_custom_themes();
                        if s.settings["general"]["theme"].as_str() == Some(&pack.id) {
                            QzyriumPalette::resolve(&pack.id, appearance, &s.custom_themes).apply(cx);
                        }
                        let msg = cx.t_args("networksettings", "themeImported", &[("name", &pack.name)]);
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Ok(None) => {}
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn delete_custom_theme(&mut self, id: String, appearance: gpui::WindowAppearance, cx: &mut Context<Self>) {
        if let Err(e) = ThemeStore::new(&self.services.data_dir).delete(&id) {
            self.push_toast(e.to_string(), ToastKind::Error, cx);
            return;
        }
        self.reload_custom_themes();
        if self.settings["general"]["theme"].as_str() == Some(id.as_str()) {
            let palette = QzyriumPalette::resolve("dark", appearance, &self.custom_themes);
            palette.apply(cx);
            self.save_settings_patch(json!({ "general": { "theme": "dark" } }), cx);
        }
        let msg = cx.t("networksettings", "themeDeleted");
        self.push_toast(msg, ToastKind::Info, cx);
        cx.notify();
    }

    pub fn download_theme_example(&mut self, cx: &mut Context<Self>) {
        if self.file_dialog_open {
            return;
        }
        self.file_dialog_open = true;
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn_blocking(move || {
                    let Some(path) = rfd::FileDialog::new()
                        .set_file_name("qzyrium-theme-example.json")
                        .add_filter("Theme JSON", &["json"])
                        .save_file()
                    else {
                        return Ok(None);
                    };
                    let sample = ThemeStore::sample_template_json();
                    qzyrium_core::atomic::write_atomic(&path, sample.as_bytes(), false)?;
                    Ok::<Option<PathBuf>, anyhow::Error>(Some(path))
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.file_dialog_open = false;
                match res {
                    Ok(Some(p)) => {
                        let path_s = p.display().to_string();
                        let msg = cx.t_args("networksettings", "exampleSaved", &[("path", &path_s)]);
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Ok(None) => {}
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn import_custom_localization(&mut self, appearance: gpui::WindowAppearance, cx: &mut Context<Self>) {
        if self.file_dialog_open {
            return;
        }
        self.file_dialog_open = true;
        let data_dir = self.services.data_dir.clone();
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn_blocking(move || {
                    const MAX_LOCALIZATION_BYTES: u64 = 2 * 1024 * 1024;
                    let Some(path) = rfd::FileDialog::new()
                        .add_filter("Localization JSON", &["json"])
                        .pick_file()
                    else {
                        return Ok(None);
                    };
                    let len = std::fs::metadata(&path)?.len();
                    if len > MAX_LOCALIZATION_BYTES {
                        anyhow::bail!("Localization file exceeds maximum allowed size (2 MiB)");
                    }
                    let raw = std::fs::read_to_string(&path)?;
                    let pack = CustomLocalizationStore::new(&data_dir).import_from_json(&raw)?;
                    Ok::<Option<CustomLocalizationPack>, anyhow::Error>(Some(pack))
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.file_dialog_open = false;
                match res {
                    Ok(Some(pack)) => {
                        s.reload_custom_localizations();
                        if s.settings["general"]["customLocalization"].as_str() == Some(&pack.id) {
                            let mut next = s.settings.clone();
                            next["general"]["language"] = json!(pack.base_language);
                            s.apply_settings_snapshot(&next, appearance, cx);
                            s.save_settings_patch(json!({"general":{"language":pack.base_language}}), cx);
                        }
                        let msg = cx.t_args("networksettings", "localizationLoaded", &[("name", &pack.name)]);
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Ok(None) => {}
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn delete_custom_localization(&mut self, id: String, appearance: gpui::WindowAppearance, cx: &mut Context<Self>) {
        if let Err(e) = CustomLocalizationStore::new(&self.services.data_dir).delete(&id) {
            self.push_toast(e.to_string(), ToastKind::Error, cx);
            return;
        }
        self.reload_custom_localizations();
        if self.settings["general"]["customLocalization"].as_str() == Some(id.as_str()) {
            let mut next = self.settings.clone();
            next["general"]["customLocalization"] = Value::Null;
            self.apply_settings_snapshot(&next, appearance, cx);
            self.save_settings_patch(json!({ "general": { "customLocalization": null } }), cx);
        }
        let msg = cx.t("networksettings", "localizationRemoved");
        self.push_toast(msg, ToastKind::Info, cx);
        cx.notify();
    }

    pub fn download_localization_example(&mut self, cx: &mut Context<Self>) {
        if self.file_dialog_open {
            return;
        }
        self.file_dialog_open = true;
        let language = self.settings["general"]["language"].as_str().unwrap_or("en").to_owned();
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn_blocking(move || {
                    let Some(path) = rfd::FileDialog::new()
                        .set_file_name("qzyrium-localization-example.json")
                        .add_filter("Localization JSON", &["json"])
                        .save_file()
                    else {
                        return Ok(None);
                    };
                    let sample = crate::i18n::localization_example(&language);
                    qzyrium_core::atomic::write_atomic(&path, sample.as_bytes(), false)?;
                    Ok::<Option<PathBuf>, anyhow::Error>(Some(path))
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| {
                s.file_dialog_open = false;
                match res {
                    Ok(Some(p)) => {
                        let path_s = p.display().to_string();
                        let msg = cx.t_args("networksettings", "exampleSaved", &[("path", &path_s)]);
                        s.push_toast(msg, ToastKind::Success, cx);
                    }
                    Ok(None) => {}
                    Err(e) => s.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ─── Logs ──────────────────────────────────────────────────────────────────

    pub fn push_log(&mut self, msg: LogMessage, cx: &mut Context<Self>) {
        self.push_log_batch(vec![msg], cx);
    }

    pub fn push_log_batch(&mut self, batch: Vec<LogMessage>, cx: &mut Context<Self>) {
        if batch.is_empty() {
            return;
        }
        let max_logs = self.settings["general"]["maxLogs"]
            .as_u64()
            .unwrap_or(500)
            .clamp(100, 5000) as usize;
        for msg in batch {
            let target = match msg.source {
                LogSource::Mihomo => &mut self.logs,
                LogSource::App => &mut self.app_logs,
            };
            target.push_back(Arc::new(msg));
            while target.len() > max_logs {
                target.pop_front();
            }
        }
        self.logs_version = self.logs_version.wrapping_add(1);
        if self.active_tab == NavTab::Logs && !self.logs_paused {
            cx.notify();
        }
    }

    pub fn clear_logs(&mut self, cx: &mut Context<Self>) {
        match self.log_source {
            LogSource::Mihomo => self.logs.clear(),
            LogSource::App => self.app_logs.clear(),
        }
        self.logs_version = self.logs_version.wrapping_add(1);
        cx.notify();
    }

    /// Returns true if any page-level modal is currently open (used to dim & block sidebar/header).
    pub fn has_page_modal_open(&self) -> bool {
        self.page_dialog().is_some()
    }

    fn page_dialog(&self) -> Option<&'static str> {
        if self.config_preview_open { return Some("cfg-prev-backdrop"); }
        if self.split_tunnel_open { return Some("split-tunnel-backdrop"); }
        if self.proxies_ui.providers_open { return Some("providers-dialog-backdrop"); }
        if self.proxies_ui.service_check_node.is_some() { return Some("service-check-backdrop"); }
        if self.connections_ui.quick_rule_target.is_some() { return Some("quick-rule-backdrop"); }
        if self.connections_ui.selected_id.is_some() { return Some("conn-details-backdrop"); }
        if self.profiles_ui.rule_editor_profile_id.is_some() { return Some("prof-rule-ed-backdrop"); }
        if self.profiles_ui.editor_dialog_id.is_some() { return Some("file-editor-backdrop"); }
        if self.profiles_ui.info_dialog_id.is_some() { return Some("prof-settings-backdrop"); }
        if self.profiles_ui.diff_dialog_id.is_some() { return Some("diff-backdrop"); }
        if self.profiles_ui.delete_confirm_id.is_some() { return Some("del-prof-backdrop"); }
        if self.profiles_ui.add_dialog_open { return Some("add-prof-backdrop"); }
        None
    }

    fn active_dialog(&self) -> Option<&'static str> {
        if self.whats_new_open { Some("whats-new-backdrop") } else { self.page_dialog() }
    }

    pub fn close_active_modal(&mut self, cx: &mut Context<Self>) {
        self.modal_open_gen = self.modal_open_gen.wrapping_add(1);
        if self.tour_open {
            self.tour_open = false;
            self.save_settings_patch(json!({ "general": { "tourCompleted": true } }), cx);
            cx.notify();
            return;
        }
        let Some(id) = self.active_dialog() else { return };
        if self.closing_dialog.is_some() { return; }
        if crate::components::reduced_motion() {
            self.finish_close(id);
        } else {
            self.closing_dialog = Some(id);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(crate::components::DIALOG_DURATION).await;
                let _ = this.update(cx, |s, cx| {
                    s.closing_dialog = None;
                    // A different dialog may have been opened by an asynchronous action.
                    if s.active_dialog() == Some(id) { s.finish_close(id); }
                    cx.notify();
                });
            }).detach();
        }
        cx.notify();
    }

    fn finish_close(&mut self, id: &str) {
        match id {
            "whats-new-backdrop" => self.whats_new_open = false,
            "cfg-prev-backdrop" => {
                self.config_preview_open = false;
                self.config_preview_raw = Default::default();
                self.config_preview_yaml = Default::default();
            }
            "split-tunnel-backdrop" => self.split_tunnel_open = false,
            "providers-dialog-backdrop" => {
                self.proxies_ui.providers_open = false;
                self.proxies_ui.providers_list = Default::default();
            }
            "service-check-backdrop" => self.proxies_ui.service_check_node = None,
            "quick-rule-backdrop" => self.connections_ui.quick_rule_target = None,
            "conn-details-backdrop" => self.connections_ui.selected_id = None,
            "prof-rule-ed-backdrop" => {
                self.profiles_ui.rule_editor_profile_id = None;
                self.visual_base_rules = Default::default();
                self.visual_rules = Default::default();
                self.visual_rules_initial_fingerprint = 0;
                self.rule_editor_targets = Default::default();
                self.rule_editor_dirty = false;
                self.rule_editor_error = None;
            }
            "file-editor-backdrop" => {
                self.profiles_ui.editor_dialog_id = None;
                self.profiles_ui.editor_original = Default::default();
            }
            "prof-settings-backdrop" => self.profiles_ui.info_dialog_id = None,
            "diff-backdrop" => {
                self.profiles_ui.diff_dialog_id = None;
                self.profiles_ui.diff_raw = Default::default();
                self.profiles_ui.diff_rendered = Default::default();
            }
            "del-prof-backdrop" => self.profiles_ui.delete_confirm_id = None,
            "add-prof-backdrop" => self.profiles_ui.add_dialog_open = false,
            _ => {}
        }
    }
}

#[cfg(test)]
mod rule_editor_dirty_tests {
    use super::AppState;
    use qzyrium_core::rule_editor::{parse_base_rules_from_yaml, parse_yaml_to_visual_rules, serialize_rules_to_yaml};

    #[test]
    fn fingerprint_stays_clean_for_no_op_and_reverted_edits() {
        let yaml = "rules:\n  - DOMAIN-SUFFIX,google.com,DIRECT\n  - RULE-SET,private,DIRECT,no-resolve\n  - MATCH,PROXY\n";
        let base = parse_base_rules_from_yaml(yaml);
        let initial = AppState::visual_rules_fingerprint(&base);

        // Untouched YAML round-trip keeps the exact same fingerprint.
        let mut rules = base.clone();
        let serialized = serialize_rules_to_yaml(&rules);
        let reparsed = parse_yaml_to_visual_rules(&serialized, &base).expect("valid yaml");
        assert_eq!(AppState::visual_rules_fingerprint(&reparsed), initial);

        // Toggle off -> dirty, toggle back on -> clean.
        rules[0].enabled = false;
        assert_ne!(AppState::visual_rules_fingerprint(&rules), initial);
        rules[0].enabled = true;
        assert_eq!(AppState::visual_rules_fingerprint(&rules), initial);

        // Swap -> dirty, swap back -> clean (even if `is_moved` was flipped).
        rules.swap(0, 1);
        rules[0].is_moved = true;
        assert_ne!(AppState::visual_rules_fingerprint(&rules), initial);
        rules.swap(0, 1);
        rules[0].is_moved = true;
        assert_eq!(AppState::visual_rules_fingerprint(&rules), initial);

        // Soft-delete -> dirty, restore -> clean.
        rules[1].is_deleted = true;
        assert_ne!(AppState::visual_rules_fingerprint(&rules), initial);
        rules[1].is_deleted = false;
        assert_eq!(AppState::visual_rules_fingerprint(&rules), initial);
    }
}
