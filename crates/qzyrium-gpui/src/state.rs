//! Central application state and Tokio-to-GPUI async bridge.

use crate::i18n::I18n;
use crate::theme::{CustomThemePack, QzyriumPalette};
use anyhow::Result;
use gpui::{BorrowAppContext, Context, EventEmitter, Window};
use qzyrium_core::{
    AddProfileDto, ConnectionItem, LogMessage, MihomoApiClient, ProfileItem, ProfileManager,
    ProxyGroup, ProxyNode, RuleItem, SettingService, TrafficSample,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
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
    pub fn from_str(s: &str) -> Self {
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
}

impl TunnelMode {
    pub fn from_str(s: &str) -> Self {
        if s.eq_ignore_ascii_case("global") {
            Self::Global
        } else {
            Self::Rule
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rule => "rule",
            Self::Global => "global",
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
    pub message: String,
    pub kind: ToastKind,
}

/// Platform hooks implemented by `qzyrium-desktop` (process supervisor, system proxy).
pub trait DesktopHooks: Send + Sync {
    fn start_core(&self) -> BoxFuture<Result<()>>;
    fn stop_core(&self) -> BoxFuture<Result<()>>;
    fn restart_core(&self) -> BoxFuture<Result<()>>;
    fn set_sys_proxy(&self, enabled: bool) -> BoxFuture<Result<()>>;
    fn is_core_running(&self) -> BoxFuture<bool>;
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
    pub search_query: String,
    pub sort_mode: ProxySortMode,
    pub only_available: bool,
    pub providers_open: bool,
    pub providers_list: Vec<ProviderItem>,
    pub updating_providers: HashSet<String>,
    pub service_check_node: Option<String>,
    pub service_check_running: bool,
    pub service_check_results: HashMap<String, Result<u64, String>>,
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
            search_query: String::new(),
            sort_mode: ProxySortMode::Default,
            only_available: false,
            providers_open: false,
            providers_list: Vec::new(),
            updating_providers: HashSet::new(),
            service_check_node: None,
            service_check_running: false,
            service_check_results: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ProfilesUiState {
    pub add_dialog_open: bool,
    pub add_is_remote: bool,
    pub delete_target_id: Option<String>,
    pub info_target_id: Option<String>,
    pub edit_meta_target_id: Option<String>,
    pub editing_profile_id: Option<String>,
    pub editing_content: String,
    pub diff_profile_id: Option<String>,
    pub diff_original: String,
    pub diff_rendered: String,
    pub updating_ids: HashSet<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ConnectionsUiState {
    pub items: Vec<ConnectionItem>,
    pub search_query: String,
    pub paused: bool,
    pub group_by_process: bool,
    pub selected_id: Option<String>,
    pub quick_rule_host: Option<String>,
    pub quick_rule_type: String,
    pub quick_rule_target: String,
}

#[derive(Debug, Clone)]
pub struct LogsUiState {
    pub level_filter: String,
    pub search_query: String,
    pub paused: bool,
}

impl Default for LogsUiState {
    fn default() -> Self {
        Self {
            level_filter: "all".into(),
            search_query: String::new(),
            paused: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct RulesUiState {
    pub yaml_mode: bool,
    pub split_tunneling_open: bool,
    pub new_rule_type: String,
    pub new_rule_target: String,
    pub editing_rule_idx: Option<usize>,
    pub editing_rule_target: String,
}

pub struct AppState {
    pub services: Arc<CoreServices>,
    pub active_tab: NavTab,
    pub sidebar_open: bool,
    pub sidebar_position: SidebarPosition,
    pub core_status: CoreState,
    pub busy: bool,
    pub session_started_at: Option<u64>,
    pub error: Option<String>,
    pub warning: Option<String>,
    pub mode: TunnelMode,
    pub tun_enabled: bool,
    pub sys_proxy_enabled: bool,
    pub lite_dashboard: bool,
    pub settings: Value,
    pub profiles: Vec<ProfileItem>,
    pub active_profile_id: Option<String>,
    pub profiles_ui: ProfilesUiState,
    pub traffic: TrafficSample,
    pub session_upload: u64,
    pub session_download: u64,
    pub memory_inuse: u64,
    pub proxies_raw: Value,
    pub proxies_ui: ProxiesUiState,
    pub proxy_providers: Value,
    pub rule_providers: Value,
    pub connections_raw: Value,
    pub connections_ui: ConnectionsUiState,
    pub logs: Vec<LogMessage>,
    pub logs_ui: LogsUiState,
    pub rules: Vec<RuleItem>,
    pub rules_ui: RulesUiState,
    pub toasts: Vec<ToastMessage>,
    next_toast_id: u64,
    pub custom_themes: Vec<CustomThemePack>,
    pub tour_open: bool,
    pub tour_step: usize,
    pub whats_new_open: bool,
    pub clipboard_import_url: Option<String>,
    pub last_clipboard_seen: Option<String>,
    pub updating_profile: bool,
}

impl EventEmitter<StateChanged> for AppState {}

impl AppState {
    pub fn new(services: Arc<CoreServices>, _cx: &mut Context<Self>) -> Self {
        Self {
            services,
            active_tab: NavTab::Dashboard,
            sidebar_open: true,
            sidebar_position: SidebarPosition::Left,
            core_status: CoreState::Stopped,
            busy: false,
            session_started_at: None,
            error: None,
            warning: None,
            mode: TunnelMode::Rule,
            tun_enabled: false,
            sys_proxy_enabled: false,
            lite_dashboard: false,
            settings: json!({}),
            profiles: Vec::new(),
            active_profile_id: None,
            profiles_ui: ProfilesUiState {
                add_is_remote: true,
                ..Default::default()
            },
            traffic: TrafficSample::default(),
            session_upload: 0,
            session_download: 0,
            memory_inuse: 0,
            proxies_raw: json!({ "proxies": {} }),
            proxies_ui: ProxiesUiState::default(),
            proxy_providers: json!({ "providers": {} }),
            rule_providers: json!({ "providers": {} }),
            connections_raw: json!({ "connections": [], "uploadTotal": 0, "downloadTotal": 0 }),
            connections_ui: ConnectionsUiState {
                quick_rule_type: "DOMAIN-SUFFIX".into(),
                quick_rule_target: "DIRECT".into(),
                ..Default::default()
            },
            logs: Vec::with_capacity(1024),
            logs_ui: LogsUiState::default(),
            rules: Vec::new(),
            rules_ui: RulesUiState {
                new_rule_type: "DOMAIN-SUFFIX".into(),
                new_rule_target: "DIRECT".into(),
                ..Default::default()
            },
            toasts: Vec::new(),
            next_toast_id: 1,
            custom_themes: Vec::new(),
            tour_open: false,
            tour_step: 0,
            whats_new_open: false,
            clipboard_import_url: None,
            last_clipboard_seen: None,
            updating_profile: false,
        }
    }

    pub fn active_profile(&self) -> Option<&ProfileItem> {
        let id = self.active_profile_id.as_deref()?;
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn push_toast(&mut self, message: impl Into<String>, kind: ToastKind, cx: &mut Context<Self>) {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        self.toasts.push(ToastMessage {
            id,
            message: message.into(),
            kind,
        });
        if self.toasts.len() > 5 {
            self.toasts.remove(0);
        }
        cx.notify();

        let weak = cx.entity().downgrade();
        let timer = cx.background_executor().timer(std::time::Duration::from_secs(4));
        cx.spawn(async move |_, cx| {
            timer.await;
            let _ = weak.update(cx, |state, cx| {
                state.toasts.retain(|t| t.id != id);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn dismiss_toast(&mut self, id: u64, cx: &mut Context<Self>) {
        self.toasts.retain(|t| t.id != id);
        cx.notify();
    }

    pub fn set_tab(&mut self, tab: NavTab, cx: &mut Context<Self>) {
        self.active_tab = tab;
        if tab == NavTab::Proxies && self.core_status == CoreState::Running {
            self.fetch_proxies(cx);
        } else if tab == NavTab::Connections && self.core_status == CoreState::Running {
            self.fetch_connections(cx);
        } else if tab == NavTab::Rules && self.core_status == CoreState::Running {
            self.fetch_rules(cx);
        }
        cx.notify();
    }

    pub fn fetch_rules(&mut self, cx: &mut Context<Self>) {
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move { services.api_client.get_rules().await });
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(rules)) = fut.await {
                let _ = weak.update(cx, |state, cx| {
                    state.rules = rules;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn fetch_connections(&mut self, cx: &mut Context<Self>) {
        if self.connections_ui.paused {
            return;
        }
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move { services.api_client.get_connections().await });
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(items)) = fut.await {
                let _ = weak.update(cx, |state, cx| {
                    state.connections_ui.items = items;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn close_connection(&mut self, id: String, cx: &mut Context<Self>) {
        self.connections_ui.items.retain(|c| c.id != id);
        if self.connections_ui.selected_id.as_deref() == Some(&id) {
            self.connections_ui.selected_id = None;
        }
        cx.notify();
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let _ = tokio.spawn(async move {
            let _ = services.api_client.close_connection(&id).await;
        });
    }

    pub fn close_all_connections(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .connections_ui
            .items
            .iter()
            .map(|c| c.id.clone())
            .collect();
        self.connections_ui.items.clear();
        self.connections_ui.selected_id = None;
        cx.notify();
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let _ = tokio.spawn(async move {
            for id in ids {
                let _ = services.api_client.close_connection(&id).await;
            }
        });
    }

    pub fn fetch_proxies(&mut self, cx: &mut Context<Self>) {
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move { services.api_client.get_proxies().await });
        cx.spawn(async move |_, cx| {
            if let Ok(Ok((groups, nodes))) = fut.await {
                let _ = weak.update(cx, |state, cx| {
                    if state.proxies_ui.expanded_groups.is_empty() {
                        if let Some(first) = groups.first() {
                            state.proxies_ui.expanded_groups.insert(first.name.clone());
                        }
                    }
                    state.proxies_ui.groups = groups;
                    state.proxies_ui.nodes.clear();
                    for n in nodes {
                        if let Some(d) = n.delay {
                            state.proxies_ui.delays.insert(n.name.clone(), d as i64);
                        }
                        state.proxies_ui.nodes.insert(n.name.clone(), n);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn select_proxy_node(&mut self, group: String, node: String, cx: &mut Context<Self>) {
        if let Some(g) = self.proxies_ui.groups.iter_mut().find(|g| g.name == group) {
            g.now = node.clone();
        }
        cx.notify();
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move { services.api_client.select_proxy(&group, &node).await });
        cx.spawn(async move |_, cx| {
            if let Ok(Err(e)) = fut.await {
                let _ = weak.update(cx, |state, cx| {
                    state.push_toast(e.to_string(), ToastKind::Error, cx);
                });
            }
        })
        .detach();
    }

    pub fn test_proxy_node(&mut self, node: String, cx: &mut Context<Self>) {
        self.proxies_ui.testing_nodes.insert(node.clone());
        cx.notify();
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let node_c = node.clone();
        let fut = tokio.spawn(async move {
            services
                .api_client
                .test_delay(&node_c, Some("https://www.gstatic.com/generate_204"), Some(5000))
                .await
        });
        cx.spawn(async move |_, cx| {
            let res = fut.await;
            let _ = weak.update(cx, |state, cx| {
                state.proxies_ui.testing_nodes.remove(&node);
                match res {
                    Ok(Ok(ms)) => {
                        state.proxies_ui.delays.insert(node, ms as i64);
                    }
                    _ => {
                        state.proxies_ui.delays.insert(node, -1);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn fetch_providers(&mut self, cx: &mut Context<Self>) {
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move {
            let p_res = services.api_client.get_proxy_providers().await.ok();
            let r_res = services.api_client.get_rule_providers().await.ok();
            (p_res, r_res)
        });
        cx.spawn(async move |_, cx| {
            if let Ok((p_res, r_res)) = fut.await {
                let _ = weak.update(cx, |state, cx| {
                    let mut items = Vec::new();
                    if let Some(obj) = p_res.as_ref().and_then(|v| v["providers"].as_object()) {
                        for (name, val) in obj {
                            let vehicle = val["vehicleType"].as_str().unwrap_or("HTTP").to_string();
                            if vehicle == "Compatible" {
                                continue;
                            }
                            let count = val["proxies"].as_array().map(|a| a.len()).unwrap_or(0);
                            let updated = val["updatedAt"].as_str().unwrap_or("").to_string();
                            items.push(ProviderItem {
                                name: name.clone(),
                                vehicle_type: vehicle,
                                count,
                                updated_at: updated,
                                is_proxy: true,
                            });
                        }
                    }
                    if let Some(obj) = r_res.as_ref().and_then(|v| v["providers"].as_object()) {
                        for (name, val) in obj {
                            let vehicle = val["vehicleType"].as_str().unwrap_or("HTTP").to_string();
                            let count = val["ruleCount"].as_u64().unwrap_or(0) as usize;
                            let updated = val["updatedAt"].as_str().unwrap_or("").to_string();
                            items.push(ProviderItem {
                                name: name.clone(),
                                vehicle_type: vehicle,
                                count,
                                updated_at: updated,
                                is_proxy: false,
                            });
                        }
                    }
                    state.proxies_ui.providers_list = items;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn update_provider(&mut self, is_proxy: bool, name: String, cx: &mut Context<Self>) {
        self.proxies_ui.updating_providers.insert(name.clone());
        cx.notify();
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let name_c = name.clone();
        let fut = tokio.spawn(async move {
            if is_proxy {
                services.api_client.update_proxy_provider(&name_c).await
            } else {
                services.api_client.update_rule_provider(&name_c).await
            }
        });
        cx.spawn(async move |_, cx| {
            let res = fut.await;
            let _ = weak.update(cx, |state, cx| {
                state.proxies_ui.updating_providers.remove(&name);
                match res {
                    Ok(Ok(())) => {
                        state.push_toast(format!("Updated provider: {}", name), ToastKind::Success, cx);
                        state.fetch_providers(cx);
                    }
                    Ok(Err(e)) => state.push_toast(e.to_string(), ToastKind::Error, cx),
                    Err(e) => state.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn run_service_check(&mut self, node: String, cx: &mut Context<Self>) {
        self.proxies_ui.service_check_node = Some(node);
        self.proxies_ui.service_check_running = true;
        self.proxies_ui.service_check_results.clear();
        cx.notify();

        let mixed_port = self.settings["kernel"]["mixedPort"].as_u64().unwrap_or(7895) as u16;
        let tokio = self.services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move {
            let targets = [
                ("YouTube", "https://www.youtube.com/generate_204"),
                ("ChatGPT", "https://chatgpt.com"),
                ("Netflix", "https://www.netflix.com"),
                ("Google", "https://www.google.com/generate_204"),
                ("GitHub", "https://github.com"),
            ];
            let proxy_url = format!("http://127.0.0.1:{}", mixed_port);
            let client = reqwest::Client::builder()
                .proxy(reqwest::Proxy::all(&proxy_url).unwrap())
                .timeout(std::time::Duration::from_secs(6))
                .build();
            let mut out = HashMap::new();
            match client {
                Ok(c) => {
                    for (label, url) in targets {
                        let start = std::time::Instant::now();
                        match c.get(url).send().await {
                            Ok(resp) if resp.status().as_u16() < 500 => {
                                out.insert(label.to_string(), Ok(start.elapsed().as_millis() as u64));
                            }
                            Ok(resp) => {
                                out.insert(label.to_string(), Err(format!("HTTP {}", resp.status())));
                            }
                            Err(e) => {
                                out.insert(label.to_string(), Err(e.to_string()));
                            }
                        }
                    }
                }
                Err(e) => {
                    for (label, _) in targets {
                        out.insert(label.to_string(), Err(e.to_string()));
                    }
                }
            }
            out
        });

        cx.spawn(async move |_, cx| {
            if let Ok(results) = fut.await {
                let _ = weak.update(cx, |state, cx| {
                    state.proxies_ui.service_check_running = false;
                    state.proxies_ui.service_check_results = results;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn test_proxy_group(&mut self, group: String, cx: &mut Context<Self>) {
        let members = self
            .proxies_ui
            .groups
            .iter()
            .find(|g| g.name == group)
            .map(|g| g.all.clone())
            .unwrap_or_default();
        if members.is_empty() {
            return;
        }
        self.proxies_ui.testing_groups.insert(group.clone());
        for m in &members {
            self.proxies_ui.testing_nodes.insert(m.clone());
        }
        cx.notify();

        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move {
            let mut results = Vec::with_capacity(members.len());
            for m in members {
                let delay = services
                    .api_client
                    .test_delay(&m, Some("https://www.gstatic.com/generate_204"), Some(5000))
                    .await
                    .map(|d| d as i64)
                    .unwrap_or(-1);
                results.push((m, delay));
            }
            results
        });
        cx.spawn(async move |_, cx| {
            if let Ok(results) = fut.await {
                let _ = weak.update(cx, |state, cx| {
                    state.proxies_ui.testing_groups.remove(&group);
                    for (m, d) in results {
                        state.proxies_ui.testing_nodes.remove(&m);
                        state.proxies_ui.delays.insert(m, d);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        if !self.sidebar_position.is_horizontal() {
            self.sidebar_open = !self.sidebar_open;
            cx.notify();
        }
    }

    pub fn load_initial(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let appearance = window.appearance();
        let weak = cx.entity().downgrade();

        let fut = tokio.spawn(async move {
            let settings = services.settings.get_value().await;
            let profiles = services.profiles.get_profiles().await;
            let active_id = services.profiles.get_active_profile_id().await;
            let running = services.hooks.is_core_running().await;
            let themes_dir = services.data_dir.join("themes");
            let mut custom_themes = Vec::new();
            if let Ok(entries) = std::fs::read_dir(&themes_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) == Some("json") {
                        if let Ok(raw) = std::fs::read_to_string(&path) {
                            if let Ok(pack) = serde_json::from_str::<CustomThemePack>(&raw) {
                                custom_themes.push(pack);
                            }
                        }
                    }
                }
            }
            (settings, profiles, active_id, running, custom_themes)
        });

        cx.spawn_in(window, async move |_, cx| {
            if let Ok((settings, profiles, active_id, running, custom_themes)) = fut.await {
                let _ = weak.update(cx, |state, cx| {
                    state.custom_themes = custom_themes;
                    state.apply_settings_snapshot(settings, appearance, cx);
                    state.profiles = profiles;
                    state.active_profile_id = active_id;
                    state.core_status = if running {
                        CoreState::Running
                    } else {
                        CoreState::Stopped
                    };
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn check_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let Some(text) = item.text() else {
            return;
        };
        let trimmed = text.trim();
        let is_sub = trimmed.starts_with("https://")
            || trimmed.starts_with("http://")
            || trimmed.starts_with("clash://")
            || trimmed.starts_with("vless://")
            || trimmed.starts_with("vmess://")
            || trimmed.starts_with("trojan://")
            || trimmed.starts_with("ss://");
        if is_sub && self.last_clipboard_seen.as_deref() != Some(trimmed) {
            self.last_clipboard_seen = Some(trimmed.to_string());
            self.clipboard_import_url = Some(trimmed.to_string());
            cx.notify();
        }
    }

    pub fn apply_settings_snapshot(
        &mut self,
        settings: Value,
        appearance: gpui::WindowAppearance,
        cx: &mut Context<Self>,
    ) {
        if let Some(pos) = settings["general"]["sidebarPosition"].as_str() {
            self.sidebar_position = SidebarPosition::from_str(pos);
        }
        self.lite_dashboard = settings["general"]["liteDashboard"]
            .as_bool()
            .unwrap_or(false);
        self.tun_enabled = settings["kernel"]["tun"]["enable"]
            .as_bool()
            .unwrap_or(false);
        self.sys_proxy_enabled = settings["sysProxy"]["enable"]
            .as_bool()
            .unwrap_or(false);
        if let Some(m) = settings["kernel"]["mode"].as_str() {
            self.mode = TunnelMode::from_str(m);
        }

        if let Some(lang) = settings["general"]["language"].as_str() {
            cx.update_global::<I18n, _>(|i18n, _| i18n.set_locale(lang));
        }

        let theme_pref = settings["general"]["theme"].as_str().unwrap_or("dark");
        let palette = QzyriumPalette::resolve(theme_pref, appearance, &self.custom_themes);
        palette.apply(cx);

        self.settings = settings;
    }

    pub fn toggle_kernel(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.core_status == CoreState::Starting {
            return;
        }
        let currently_running = self.core_status == CoreState::Running;
        self.busy = true;
        if !currently_running {
            self.core_status = CoreState::Starting;
        }
        self.error = None;
        cx.notify();

        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move {
            if currently_running {
                services.hooks.stop_core().await
            } else {
                services.hooks.start_core().await
            }
        });

        cx.spawn(async move |_, cx| {
            let res = fut.await;
            let _ = weak.update(cx, |state, cx| {
                state.busy = false;
                match res {
                    Ok(Ok(())) => {
                        if currently_running {
                            state.core_status = CoreState::Stopped;
                            state.session_started_at = None;
                            state.traffic = TrafficSample::default();
                            state.session_upload = 0;
                            state.session_download = 0;
                        } else {
                            state.core_status = CoreState::Running;
                            state.session_started_at = Some(
                                std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|d| d.as_millis() as u64)
                                    .unwrap_or(0),
                            );
                        }
                    }
                    Ok(Err(e)) => {
                        state.core_status = CoreState::Error;
                        state.error = Some(e.to_string());
                    }
                    Err(e) => {
                        state.core_status = CoreState::Error;
                        state.error = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn update_mode(&mut self, mode: TunnelMode, cx: &mut Context<Self>) {
        if self.busy || self.mode == mode {
            return;
        }
        self.mode = mode;
        cx.notify();
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let mode_str = mode.as_str().to_string();
        let _ = tokio.spawn(async move {
            let _ = services
                .settings
                .update_value(json!({ "kernel": { "mode": mode_str } }))
                .await;
            let _ = services
                .api_client
                .patch_configs(json!({ "mode": mode_str }))
                .await;
        });
    }

    pub fn toggle_sys_proxy(&mut self, cx: &mut Context<Self>) {
        let next = !self.sys_proxy_enabled;
        self.sys_proxy_enabled = next;
        cx.notify();
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move {
            let _ = services
                .settings
                .update_value(json!({ "sysProxy": { "enable": next } }))
                .await;
            services.hooks.set_sys_proxy(next).await
        });
        cx.spawn(async move |_, cx| {
            if let Ok(Err(e)) = fut.await {
                let _ = weak.update(cx, |state, cx| {
                    state.push_toast(e.to_string(), ToastKind::Error, cx);
                });
            }
        })
        .detach();
    }

    pub fn save_settings_patch(
        &mut self,
        patch: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let appearance = window.appearance();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move { services.settings.update_value(patch).await });
        cx.spawn_in(window, async move |_, cx| {
            if let Ok(Ok(updated)) = fut.await {
                let _ = weak.update(cx, |state, cx| {
                    state.apply_settings_snapshot(updated, appearance, cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn refresh_profiles(&mut self, cx: &mut Context<Self>) {
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move {
            let list = services.profiles.get_profiles().await;
            let active = services.profiles.get_active_profile_id().await;
            (list, active)
        });
        cx.spawn(async move |_, cx| {
            if let Ok((list, active)) = fut.await {
                let _ = weak.update(cx, |state, cx| {
                    state.profiles = list;
                    state.active_profile_id = active;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn add_profile(&mut self, dto: AddProfileDto, cx: &mut Context<Self>) {
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move {
            let item = services.profiles.add_profile(dto).await?;
            let list = services.profiles.get_profiles().await;
            let active = services.profiles.get_active_profile_id().await;
            Ok::<_, anyhow::Error>((item, list, active))
        });
        cx.spawn(async move |_, cx| match fut.await {
            Ok(Ok((item, list, active))) => {
                let _ = weak.update(cx, |state, cx| {
                    state.profiles = list;
                    state.active_profile_id = active;
                    state.push_toast(
                        format!("Added profile: {}", item.name),
                        ToastKind::Success,
                        cx,
                    );
                });
            }
            Ok(Err(e)) => {
                let _ = weak.update(cx, |state, cx| {
                    state.push_toast(e.to_string(), ToastKind::Error, cx);
                });
            }
            Err(e) => {
                let _ = weak.update(cx, |state, cx| {
                    state.push_toast(e.to_string(), ToastKind::Error, cx);
                });
            }
        })
        .detach();
    }

    pub fn activate_profile(&mut self, id: String, cx: &mut Context<Self>) {
        self.active_profile_id = Some(id.clone());
        cx.notify();
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let _ = tokio.spawn(async move {
            services.profiles.set_active_profile_id(Some(id)).await;
        });
    }

    pub fn update_profile_by_id(&mut self, id: String, cx: &mut Context<Self>) {
        self.profiles_ui.updating_ids.insert(id.clone());
        cx.notify();
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let id_c = id.clone();
        let fut = tokio.spawn(async move {
            let updated = services.profiles.update_profile(&id_c).await?;
            let list = services.profiles.get_profiles().await;
            Ok::<_, anyhow::Error>((updated, list))
        });
        cx.spawn(async move |_, cx| {
            let res = fut.await;
            let _ = weak.update(cx, |state, cx| {
                state.profiles_ui.updating_ids.remove(&id);
                match res {
                    Ok(Ok((item, list))) => {
                        state.profiles = list;
                        state.push_toast(
                            format!("Updated: {}", item.name),
                            ToastKind::Success,
                            cx,
                        );
                    }
                    Ok(Err(e)) => state.push_toast(e.to_string(), ToastKind::Error, cx),
                    Err(e) => state.push_toast(e.to_string(), ToastKind::Error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn delete_profile_by_id(&mut self, id: String, cx: &mut Context<Self>) {
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move {
            services.profiles.delete_profile(&id).await?;
            let list = services.profiles.get_profiles().await;
            let active = services.profiles.get_active_profile_id().await;
            Ok::<_, anyhow::Error>((list, active))
        });
        cx.spawn(async move |_, cx| match fut.await {
            Ok(Ok((list, active))) => {
                let _ = weak.update(cx, |state, cx| {
                    state.profiles = list;
                    state.active_profile_id = active;
                    state.profiles_ui.delete_target_id = None;
                    cx.notify();
                });
            }
            Ok(Err(e)) => {
                let _ = weak.update(cx, |state, cx| {
                    state.push_toast(e.to_string(), ToastKind::Error, cx);
                });
            }
            Err(e) => {
                let _ = weak.update(cx, |state, cx| {
                    state.push_toast(e.to_string(), ToastKind::Error, cx);
                });
            }
        })
        .detach();
    }

    pub fn open_profile_editor(&mut self, id: String, cx: &mut Context<Self>) {
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let id_c = id.clone();
        let fut = tokio.spawn(async move { services.profiles.get_profile_content(&id_c).await });
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(content)) = fut.await {
                let _ = weak.update(cx, |state, cx| {
                    state.profiles_ui.editing_profile_id = Some(id);
                    state.profiles_ui.editing_content = content;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn save_profile_metadata(&mut self, updated: ProfileItem, cx: &mut Context<Self>) {
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move {
            let item = services.profiles.update_profile_item(updated).await?;
            let list = services.profiles.get_profiles().await;
            Ok::<_, anyhow::Error>((item, list))
        });
        cx.spawn(async move |_, cx| match fut.await {
            Ok(Ok((item, list))) => {
                let _ = weak.update(cx, |state, cx| {
                    state.profiles = list;
                    state.profiles_ui.edit_meta_target_id = None;
                    state.push_toast(format!("Saved: {}", item.name), ToastKind::Success, cx);
                    cx.notify();
                });
            }
            Ok(Err(e)) => {
                let _ = weak.update(cx, |state, cx| {
                    state.push_toast(e.to_string(), ToastKind::Error, cx);
                });
            }
            Err(e) => {
                let _ = weak.update(cx, |state, cx| {
                    state.push_toast(e.to_string(), ToastKind::Error, cx);
                });
            }
        })
        .detach();
    }

    pub fn open_profile_diff(&mut self, id: String, cx: &mut Context<Self>) {
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let id_c = id.clone();
        let s_val = self.settings.clone();
        let fut = tokio.spawn(async move {
            let original = services.profiles.get_profile_content(&id_c).await?;
            let mixed_port = s_val["kernel"]["mixedPort"].as_u64().unwrap_or(7895) as u16;
            let controller_port = s_val["kernel"]["controllerPort"].as_u64().unwrap_or(9095) as u16;
            let secret = s_val["kernel"]["controllerSecret"].as_str().map(String::from);
            let tun = s_val["kernel"]["tun"]["enable"].as_bool().unwrap_or(false);
            let builder = qzyrium_core::ActiveConfigBuilder::new(
                mixed_port,
                controller_port,
                secret,
                tun,
            );
            let rendered = builder.render(&original).unwrap_or_else(|_| original.clone());
            Ok::<_, anyhow::Error>((original, rendered))
        });
        cx.spawn(async move |_, cx| {
            if let Ok(Ok((original, rendered))) = fut.await {
                let _ = weak.update(cx, |state, cx| {
                    state.profiles_ui.diff_profile_id = Some(id);
                    state.profiles_ui.diff_original = original;
                    state.profiles_ui.diff_rendered = rendered;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn save_profile_editor(&mut self, id: String, content: String, cx: &mut Context<Self>) {
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move {
            services.profiles.save_profile_content(&id, &content).await
        });
        cx.spawn(async move |_, cx| match fut.await {
            Ok(Ok(())) => {
                let _ = weak.update(cx, |state, cx| {
                    state.profiles_ui.editing_profile_id = None;
                    state.push_toast("Profile saved", ToastKind::Success, cx);
                    cx.notify();
                });
            }
            Ok(Err(e)) => {
                let _ = weak.update(cx, |state, cx| {
                    state.push_toast(e.to_string(), ToastKind::Error, cx);
                });
            }
            Err(e) => {
                let _ = weak.update(cx, |state, cx| {
                    state.push_toast(e.to_string(), ToastKind::Error, cx);
                });
            }
        })
        .detach();
    }

    pub fn push_log(&mut self, msg: LogMessage, cx: &mut Context<Self>) {
        if self.logs_ui.paused {
            return;
        }
        self.logs.push(msg);
        if self.logs.len() > 1000 {
            let overflow = self.logs.len() - 1000;
            self.logs.drain(0..overflow);
        }
        cx.notify();
    }

    pub fn clear_logs(&mut self, cx: &mut Context<Self>) {
        self.logs.clear();
        cx.notify();
    }

    pub fn add_rule_and_persist(
        &mut self,
        rule_type: String,
        payload: String,
        proxy: String,
        cx: &mut Context<Self>,
    ) {
        self.rules.insert(
            0,
            RuleItem {
                rule_type: rule_type.clone(),
                payload: payload.clone(),
                proxy: proxy.clone(),
            },
        );
        self.persist_rules_to_active_profile(cx);
        self.push_toast(
            format!("Rule added: {},{},{}", rule_type, payload, proxy),
            ToastKind::Success,
            cx,
        );
    }

    pub fn delete_rule_and_persist(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.rules.len() {
            self.rules.remove(idx);
            self.persist_rules_to_active_profile(cx);
            cx.notify();
        }
    }

    pub fn update_rule_and_persist(
        &mut self,
        idx: usize,
        rule_type: String,
        payload: String,
        proxy: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(r) = self.rules.get_mut(idx) {
            r.rule_type = rule_type;
            r.payload = payload;
            r.proxy = proxy;
            self.rules_ui.editing_rule_idx = None;
            self.persist_rules_to_active_profile(cx);
            self.push_toast("Rule updated", ToastKind::Success, cx);
            cx.notify();
        }
    }

    pub fn download_geo_resource(&mut self, filename: &'static str, url: &'static str, cx: &mut Context<Self>) {
        self.push_toast(format!("Downloading {}...", filename), ToastKind::Info, cx);
        let dest = self.services.data_dir.join("run").join(filename);
        let tokio = self.services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move {
            let resp = reqwest::get(url).await?.error_for_status()?;
            let bytes = resp.bytes().await?;
            if let Some(parent) = dest.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            tokio::fs::write(&dest, &bytes).await?;
            Ok::<_, anyhow::Error>(bytes.len())
        });
        cx.spawn(async move |_, cx| match fut.await {
            Ok(Ok(sz)) => {
                let _ = weak.update(cx, |state, cx| {
                    state.push_toast(
                        format!("Downloaded {} ({} KB)", filename, sz / 1024),
                        ToastKind::Success,
                        cx,
                    );
                });
            }
            Ok(Err(e)) => {
                let _ = weak.update(cx, |state, cx| {
                    state.push_toast(e.to_string(), ToastKind::Error, cx);
                });
            }
            Err(e) => {
                let _ = weak.update(cx, |state, cx| {
                    state.push_toast(e.to_string(), ToastKind::Error, cx);
                });
            }
        })
        .detach();
    }

    pub fn persist_rules_to_active_profile(&mut self, cx: &mut Context<Self>) {
        let Some(active_id) = self.active_profile_id.clone() else {
            return;
        };
        let rules_snapshot: Vec<String> = self
            .rules
            .iter()
            .map(|r| format!("{},{},{}", r.rule_type, r.payload, r.proxy))
            .collect();
        let services = self.services.clone();
        let tokio = services.tokio.clone();
        let weak = cx.entity().downgrade();
        let fut = tokio.spawn(async move {
            let content = services.profiles.get_profile_content(&active_id).await?;
            let mut doc: serde_yaml::Value =
                serde_yaml::from_str(&content).unwrap_or(serde_yaml::Value::Mapping(Default::default()));
            if let serde_yaml::Value::Mapping(ref mut map) = doc {
                let seq = rules_snapshot
                    .into_iter()
                    .map(serde_yaml::Value::String)
                    .collect();
                map.insert(
                    serde_yaml::Value::String("rules".into()),
                    serde_yaml::Value::Sequence(seq),
                );
            }
            let updated = serde_yaml::to_string(&doc)?;
            services.profiles.save_profile_content(&active_id, &updated).await?;
            Ok::<_, anyhow::Error>(())
        });
        cx.spawn(async move |_, cx| {
            if let Ok(Err(e)) = fut.await {
                let _ = weak.update(cx, |state, cx| {
                    state.push_toast(e.to_string(), ToastKind::Error, cx);
                });
            }
        })
        .detach();
    }
}
