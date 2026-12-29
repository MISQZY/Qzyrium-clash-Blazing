//! Central application state and Tokio-to-GPUI async bridge.

mod async_ops;
mod background;
mod connections;
mod core;
mod modals;
mod profiles;
mod proxies;
pub mod rules;
mod settings;
mod types;
mod updates;

pub use types::*;
pub use updates::normalized_core_channel;

use crate::theme::CustomThemePack;
use gpui::{Context, EventEmitter};
use qzyrium_core::background::PreparedBackgroundCrop;
use qzyrium_core::geo::CachedProfileHeader;
use qzyrium_core::rule_editor::VisualRuleItem;
use qzyrium_core::service_check::default_service_check_targets;
use qzyrium_core::{
    CoreVersionInfo, CustomLocalizationPack, CustomLocalizationStore, EffectiveCoreSummary,
    GlobeLocations, GlobePoint, LogMessage, LogSource, RuleItem, ServiceCheckTarget, ThemeStore,
    TrafficAccounting, TrafficSample, VpnMode, WhatsNewRelease,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

pub(super) enum SettingsWriteCmd {
    Patch {
        patch: Value,
        reply: tokio::sync::oneshot::Sender<anyhow::Result<(u64, Value)>>,
    },
    Exclusive(std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>),
}

pub(super) type SettingsWriteTx = tokio::sync::mpsc::UnboundedSender<SettingsWriteCmd>;

pub const TRAFFIC_HISTORY_CAPACITY: usize = 60;

pub(crate) enum ProxySelectIntent {
    Select(String),
    ClearFixed,
}

pub(crate) struct ProxySelectFlight {
    pub(crate) confirmed_now: String,
    pub(crate) confirmed_fixed: Option<String>,
    pub(crate) confirmed_setting: Option<Value>,
    pub(crate) pending_intent: Option<ProxySelectIntent>,
}

pub struct AppState {
    pub services: Arc<CoreServices>,

    // Navigation & shell
    pub active_tab: NavTab,
    pub sidebar_open: bool,
    pub sidebar_position: SidebarPosition,
    pub lite_dashboard: bool,
    pub globe_twinkle: bool,
    pub seasonal_themes: bool,
    pub dismissed_seasonal_greetings: HashSet<String>,
    pub only_vpn_traffic: bool,

    // Core / network / mode state
    pub core_status: CoreState,
    pub busy: bool,
    pending_reload: bool,
    pending_reload_confirm: bool,
    pending_stop: bool,
    pub mode: VpnMode,
    pub tun_enabled: bool,
    pub sys_proxy_enabled: bool,
    pub is_elevated: bool,
    pub can_use_tun: bool,
    pub restarting_as_admin: bool,
    pub core_version: String,
    pub(crate) core_version_gen: u64,
    pub core_update_info: Option<CoreVersionInfo>,
    pub core_checking: bool,
    pub core_installing: bool,
    core_check_gen: u64,
    pub core_restart_attempts: u32,
    pub app_update_version: Option<String>,
    pub app_update_url: Option<String>,
    pub app_update_installer_url: Option<String>,
    pub app_update_installer_sha256: Option<String>,
    pub app_update_ready_path: Option<PathBuf>,
    pub app_update_ready_version: Option<String>,
    pub app_update_ready_exists: bool,
    pub app_checking_update: bool,
    pub app_downloading_update: bool,
    pub app_update_progress: Option<u8>,
    pub app_update_check_succeeded: bool,
    app_update_periodic_started: bool,
    pub error: Option<String>,

    pub custom_background_path: Option<PathBuf>,
    pub background_enabled: bool,
    pub background_blur: u32,
    pub profile_background_paths: HashMap<String, PathBuf>,
    profile_background_paths_order: std::collections::VecDeque<String>,
    pub(crate) background_cache_inflight: HashSet<String>,
    pub active_background_image: Option<Arc<gpui::RenderImage>>,
    active_background_key: Option<(PathBuf, u32)>,
    pub bg_blur_gen: u64,
    pub background_loading: bool,
    pub bg_crop_session: Option<PreparedBackgroundCrop>,

    // Live metrics
    pub traffic: TrafficSample,
    pub traffic_history: VecDeque<TrafficSample>,
    pub traffic_accounting: TrafficAccounting,
    pub session_upload: u64,
    pub session_download: u64,
    pub session_started_at: Option<std::time::Instant>,

    // Globe
    pub globe_origin: Option<GlobePoint>,
    globe_origin_stale: bool,
    globe_origin_direct_gen: u64,
    globe_origin_inflight: bool,
    globe_origin_last_attempt: Option<std::time::Instant>,
    pub globe_locations: Arc<GlobeLocations>,
    pub globe_version: u64,
    pub(crate) globe_compute_gen: u64,
    globe_chains: HashMap<Vec<String>, usize>,
    pub globe_hovered_route: Option<String>,
    pub globe_pinned_route: Option<String>,
    pub cached_profile_header: Arc<CachedProfileHeader>,
    pub(crate) profile_yaml_gen: u64,
    pub cached_service_check_targets: Vec<ServiceCheckTarget>,

    // Domain states
    pub settings: Value,
    pub effective_core: EffectiveCoreSummary,
    pub proxies_ui: ProxiesUiState,
    pub proxies_version: u64,
    pub delays_version: u64,
    ping_limiter: Option<(usize, Arc<tokio::sync::Semaphore>)>,
    proxies_request: u64,
    pub(crate) proxy_select_inflight: HashMap<String, ProxySelectFlight>,
    pub profiles_ui: ProfilesUiState,
    pub profiles_version: u64,
    pub initial_profiles_loaded: bool,
    pub connections_ui: ConnectionsUiState,
    pub connections_version: u64,
    connections_request: u64,
    connections_pending: bool,
    connections_consecutive_errors: u32,
    pub view_suspended: bool,
    pub window_minimized: bool,
    pub rules: Arc<Vec<RuleItem>>,
    rules_request: u64,
    pub rules_version: u64,
    pub rule_search: String,
    pub log_search: String,
    pub rule_type_filter: String,
    pub visual_rules: Arc<Vec<VisualRuleItem>>,
    pub visual_rules_version: u64,
    pub visual_base_rules: Vec<VisualRuleItem>,
    pub visual_rules_initial_fingerprint: u64,
    pub rule_editor_targets: Arc<Vec<String>>,
    pub rule_editor_dirty: bool,
    pub rule_editor_saving: bool,
    pub(crate) rule_editor_session_gen: u64,
    pub rule_editor_error: Option<String>,

    // Logs (dual source, O(1) ring buffer)
    pub logs: VecDeque<Arc<LogMessage>>,
    pub app_logs: VecDeque<Arc<LogMessage>>,
    pub logs_version: u64,
    pub logs_seq: u64,
    pub app_logs_seq: u64,
    pub logs_clear_gen: u64,
    pub app_logs_clear_gen: u64,
    pub log_source: LogSource,
    pub log_level_filter: String,
    pub log_auto_scroll: bool,

    // Config preview & split tunneling modal state
    pub config_preview_open: bool,
    pub config_preview_yaml: gpui::SharedString,
    pub config_preview_raw: String,
    pub config_preview_diff: bool,
    pub config_preview_side_by_side: bool,
    pub split_tunnel_open: bool,
    pub split_tunnel_saving: bool,
    pub quick_rule_saving: bool,
    pub rule_matcher_open: bool,

    // Overlays, themes & localizations
    pub toasts: Vec<ToastMessage>,
    next_toast_id: u64,
    pub copied_feedback_key: Option<String>,
    copied_feedback_gen: u64,
    profile_updated_gen: u64,
    pub tour_open: bool,
    pub tour_step: usize,
    pub whats_new_open: bool,
    pub sysproxy_tun_warning_open: bool,
    pub sysproxy_tun_warning_dont_show: bool,
    pub pending_delete_pack: Option<(bool, String, String)>,
    pub(crate) closing_dialog: Option<&'static str>,
    pub whats_new_loading: bool,
    pub whats_new_releases: Vec<WhatsNewRelease>,
    pub clipboard_url: Option<String>,
    pub clipboard_name: Option<String>,
    pub clipboard_dismissed: HashSet<String>,
    clipboard_dismissed_order: std::collections::VecDeque<String>,
    pub custom_themes: Vec<CustomThemePack>,
    pub custom_localizations: Vec<CustomLocalizationPack>,
    pub localization_gen: u64,
    pub emoji_paths: Arc<HashMap<String, PathBuf>>,
    emoji_paths_order: std::collections::VecDeque<String>,
    logo_paths_order: std::collections::VecDeque<String>,
    logo_cache_inflight: HashSet<String>,
    emoji_cache_inflight: HashSet<String>,
    // Async safety / generation / re-entry guards
    modal_open_gen: u64,
    settings_write_seq: Arc<std::sync::atomic::AtomicU64>,
    settings_applied_gen: u64,
    pub(crate) settings_mutation_gen: u64,
    pub settings_snapshot_gen: u64,
    settings_write_tx: SettingsWriteTx,
    session_gen: u64,
    file_dialog_open: bool,
    pub(crate) geodata_downloading: HashSet<String>,
    pub(crate) geodata_version: u64,
    pub(crate) providers_version: u64,
}

impl EventEmitter<StateChanged> for AppState {}

impl AppState {
    /// Returns `true` when the main window is hidden in tray/headless mode or minimized to taskbar.
    pub fn is_view_inactive(&self) -> bool {
        self.view_suspended || self.window_minimized
    }

    pub fn new(services: Arc<CoreServices>, _cx: &mut Context<Self>) -> Self {
        let is_elevated = services.hooks.is_elevated();
        let can_use_tun = services.hooks.can_use_tun();
        let settings_write_seq = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let (settings_write_tx, mut settings_write_rx) =
            tokio::sync::mpsc::unbounded_channel::<SettingsWriteCmd>();
        let settings_svc = services.settings.clone();
        let writer_seq = settings_write_seq.clone();
        services.tokio.spawn(async move {
            while let Some(cmd) = settings_write_rx.recv().await {
                match cmd {
                    SettingsWriteCmd::Patch { patch, reply } => {
                        let res = settings_svc.update_value(patch).await.map(|val| {
                            let seq =
                                writer_seq.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                            (seq, val)
                        });
                        let _ = reply.send(res);
                    }
                    SettingsWriteCmd::Exclusive(fut) => {
                        fut.await;
                    }
                }
            }
        });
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
            globe_twinkle: true,
            seasonal_themes: true,
            dismissed_seasonal_greetings: HashSet::new(),
            only_vpn_traffic: true,
            core_status: CoreState::Stopped,
            busy: false,
            pending_reload: false,
            pending_reload_confirm: false,
            pending_stop: false,
            mode: VpnMode::Rule,
            tun_enabled: false,
            sys_proxy_enabled: false,
            is_elevated,
            can_use_tun,
            restarting_as_admin: false,
            core_version: String::new(),
            core_version_gen: 0,
            core_update_info: None,
            core_checking: false,
            core_installing: false,
            core_check_gen: 0,
            core_restart_attempts: 0,
            app_update_version: None,
            app_update_url: None,
            app_update_installer_url: None,
            app_update_installer_sha256: None,
            app_update_ready_path: None,
            app_update_ready_version: None,
            app_update_ready_exists: false,
            app_checking_update: false,
            app_downloading_update: false,
            app_update_progress: None,
            app_update_check_succeeded: false,
            app_update_periodic_started: false,
            custom_background_path: None,
            background_enabled: true,
            background_blur: 0,
            profile_background_paths: HashMap::new(),
            profile_background_paths_order: std::collections::VecDeque::new(),
            background_cache_inflight: HashSet::new(),
            active_background_image: None,
            active_background_key: None,
            bg_blur_gen: 0,
            background_loading: false,
            bg_crop_session: None,
            error: None,
            traffic: TrafficSample::default(),
            traffic_history: VecDeque::new(),
            traffic_accounting: TrafficAccounting::default(),
            session_upload: 0,
            session_download: 0,
            session_started_at: None,
            globe_origin: None,
            globe_origin_stale: true,
            globe_origin_direct_gen: 0,
            globe_origin_inflight: false,
            globe_origin_last_attempt: None,
            globe_locations: Arc::new(GlobeLocations::default()),
            globe_version: 0,
            globe_compute_gen: 0,
            globe_chains: HashMap::new(),
            globe_hovered_route: None,
            globe_pinned_route: None,
            cached_profile_header: Arc::new(CachedProfileHeader::default()),
            profile_yaml_gen: 0,
            cached_service_check_targets: default_service_check_targets(),
            settings: Value::Object(Default::default()),
            effective_core: EffectiveCoreSummary::default(),
            proxies_ui: ProxiesUiState::default(),
            proxies_version: 0,
            delays_version: 0,
            ping_limiter: None,
            proxies_request: 0,
            proxy_select_inflight: HashMap::new(),
            profiles_ui: ProfilesUiState {
                view_mode: "list".to_string(),
                ..Default::default()
            },
            profiles_version: 0,
            initial_profiles_loaded: false,
            connections_ui: ConnectionsUiState::default(),
            connections_version: 0,
            connections_request: 0,
            connections_pending: false,
            connections_consecutive_errors: 0,
            view_suspended: false,
            window_minimized: false,
            rules: Arc::default(),
            rules_request: 0,
            rules_version: 0,
            rule_search: String::new(),
            log_search: String::new(),
            rule_type_filter: "all".to_string(),
            visual_rules: Arc::default(),
            visual_rules_version: 0,
            visual_base_rules: Vec::new(),
            visual_rules_initial_fingerprint: 0,
            rule_editor_targets: Arc::new(vec!["DIRECT".into(), "REJECT".into(), "PROXY".into()]),
            rule_editor_dirty: false,
            rule_editor_saving: false,
            rule_editor_session_gen: 0,
            rule_editor_error: None,
            logs: VecDeque::with_capacity(512),
            app_logs: VecDeque::with_capacity(256),
            logs_version: 0,
            logs_seq: 0,
            app_logs_seq: 0,
            logs_clear_gen: 0,
            app_logs_clear_gen: 0,
            log_source: LogSource::Mihomo,
            log_level_filter: "all".to_string(),
            log_auto_scroll: true,
            config_preview_open: false,
            config_preview_yaml: Default::default(),
            config_preview_raw: String::new(),
            config_preview_diff: false,
            config_preview_side_by_side: true,
            split_tunnel_open: false,
            split_tunnel_saving: false,
            quick_rule_saving: false,
            rule_matcher_open: false,
            toasts: Vec::new(),
            next_toast_id: 1,
            copied_feedback_key: None,
            copied_feedback_gen: 0,
            profile_updated_gen: 0,
            tour_open: false,
            tour_step: 0,
            whats_new_open: false,
            sysproxy_tun_warning_open: false,
            sysproxy_tun_warning_dont_show: false,
            pending_delete_pack: None,
            closing_dialog: None,
            whats_new_loading: false,
            whats_new_releases: Vec::new(),
            clipboard_url: None,
            clipboard_name: None,
            clipboard_dismissed: HashSet::new(),
            clipboard_dismissed_order: std::collections::VecDeque::new(),
            custom_themes,
            custom_localizations,
            localization_gen: 0,
            emoji_paths: Arc::new(HashMap::new()),
            emoji_paths_order: std::collections::VecDeque::new(),
            logo_paths_order: std::collections::VecDeque::new(),
            logo_cache_inflight: HashSet::new(),
            emoji_cache_inflight: HashSet::new(),
            modal_open_gen: 0,
            settings_write_seq,
            settings_applied_gen: 0,
            settings_mutation_gen: 0,
            settings_snapshot_gen: 0,
            settings_write_tx,
            session_gen: 0,
            file_dialog_open: false,
            geodata_downloading: HashSet::new(),
            geodata_version: 0,
            providers_version: 0,
        }
    }

    /// Monotonic generation pair that advances whenever `settings` is loaded, persisted, or rolled back.
    pub fn settings_version(&self) -> (u64, u64) {
        (self.settings_applied_gen, self.settings_snapshot_gen)
    }

    /// Monotonic core session generation that advances whenever the core starts or stops.
    pub fn session_gen(&self) -> u64 {
        self.session_gen
    }
}
