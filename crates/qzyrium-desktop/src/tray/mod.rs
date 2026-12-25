mod icon;
mod labels;
#[cfg(any(target_os = "linux", test))]
mod linux_worker;

use anyhow::Result;
use icon::{cached_status_icon, TrayVisualState};
pub use labels::TrayLabels;
use qzyrium_core::{VpnMode, VpnStatusKind};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, PartialEq)]
pub enum TrayAction {
    Open,
    HoverEnter {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    HoverMove {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    HoverLeave,
    HidePopup,
    ToggleVpn,
    RestartCore,
    EnterCoreOnly,
    SetRoutingProxy,
    SetRoutingTun,
    SetMode(VpnMode),
    SelectProfile(String),
    SelectProxy(String, String),
    Quit,
}

struct TrayCore {
    tray: TrayIcon,
    open_item: MenuItem,
    toggle_item: MenuItem,
    restart_item: MenuItem,
    core_only_item: MenuItem,
    routing_sub: Submenu,
    mode_sub: Submenu,
    profiles_sub: Submenu,
    proxies_sub: Submenu,
    route_proxy_item: CheckMenuItem,
    route_tun_item: CheckMenuItem,
    mode_rule_item: CheckMenuItem,
    mode_global_item: CheckMenuItem,
    quit_item: MenuItem,
    dynamic_actions: Arc<RwLock<HashMap<String, TrayAction>>>,
    popup_on_left_click: Arc<AtomicBool>,
    profile_items: Vec<CheckMenuItem>,
    proxy_items: Vec<CheckMenuItem>,
    last_profiles_sig: Vec<(String, String, bool)>,
    last_proxies_sig: (String, Vec<(String, bool)>),
    last_visual: Option<TrayVisualState>,
    last_running: Option<bool>,
    last_tun: Option<bool>,
    last_sys_proxy: Option<bool>,
    last_mode: Option<VpnMode>,
    last_labels: TrayLabels,
    last_tooltip: String,
    #[cfg(target_os = "linux")]
    last_status: Option<VpnStatusKind>,
    #[cfg(target_os = "linux")]
    last_locale: String,
    #[cfg(target_os = "linux")]
    last_tooltip_push: Option<std::time::Instant>,
}

impl TrayCore {
    fn new(
        locale: &str,
        dynamic_actions: Arc<RwLock<HashMap<String, TrayAction>>>,
        popup_on_left_click: Arc<AtomicBool>,
    ) -> Result<(Self, HashMap<String, TrayAction>)> {
        let is_ru = locale.starts_with("ru");
        let labels = TrayLabels::for_locale(is_ru);
        let menu = Menu::new();

        let open_item = MenuItem::new(labels.open.as_str(), true, None);
        let toggle_item = MenuItem::new(labels.connect.as_str(), true, None);
        let restart_item = MenuItem::new(labels.restart.as_str(), true, None);
        let core_only_item = MenuItem::new(labels.core_only.as_str(), true, None);

        let routing_sub = Submenu::new(labels.routing_type.as_str(), true);
        let route_proxy_item = CheckMenuItem::new(labels.route_proxy.as_str(), true, false, None);
        let route_tun_item = CheckMenuItem::new("TUN", true, false, None);
        routing_sub.append(&route_proxy_item)?;
        routing_sub.append(&route_tun_item)?;

        let mode_sub = Submenu::new(labels.routing_mode.as_str(), true);
        let mode_rule_item = CheckMenuItem::new(labels.mode_rule.as_str(), true, true, None);
        let mode_global_item = CheckMenuItem::new(labels.mode_global.as_str(), true, false, None);
        mode_sub.append(&mode_rule_item)?;
        mode_sub.append(&mode_global_item)?;

        let profiles_sub = Submenu::new(labels.profiles.as_str(), true);
        let proxies_sub = Submenu::new(labels.proxies.as_str(), true);

        let quit_item = MenuItem::new(labels.quit.as_str(), true, None);

        let static_actions = HashMap::from([
            (open_item.id().0.clone(), TrayAction::Open),
            (toggle_item.id().0.clone(), TrayAction::ToggleVpn),
            (restart_item.id().0.clone(), TrayAction::RestartCore),
            (core_only_item.id().0.clone(), TrayAction::EnterCoreOnly),
            (route_proxy_item.id().0.clone(), TrayAction::SetRoutingProxy),
            (route_tun_item.id().0.clone(), TrayAction::SetRoutingTun),
            (
                mode_rule_item.id().0.clone(),
                TrayAction::SetMode(VpnMode::Rule),
            ),
            (
                mode_global_item.id().0.clone(),
                TrayAction::SetMode(VpnMode::Global),
            ),
            (quit_item.id().0.clone(), TrayAction::Quit),
        ]);

        menu.append(&open_item)?;
        menu.append(&core_only_item)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&toggle_item)?;
        menu.append(&restart_item)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&routing_sub)?;
        menu.append(&mode_sub)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&profiles_sub)?;
        menu.append(&proxies_sub)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&quit_item)?;

        let icon = cached_status_icon(TrayVisualState::Inactive)?;

        let builder = TrayIconBuilder::new()
            .with_id("com.qzyrium.vpn")
            .with_autosave_name("com.qzyrium.vpn.tray")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(cfg!(target_os = "macos"))
            .with_tooltip(crate::PRODUCT_NAME)
            .with_icon(icon);
        #[cfg(target_os = "linux")]
        let builder = builder.with_title(crate::PRODUCT_NAME);
        let tray = builder.build()?;

        Ok((
            Self {
                tray,
                open_item,
                toggle_item,
                restart_item,
                core_only_item,
                routing_sub,
                mode_sub,
                profiles_sub,
                proxies_sub,
                route_proxy_item,
                route_tun_item,
                mode_rule_item,
                mode_global_item,
                quit_item,
                dynamic_actions,
                popup_on_left_click,
                profile_items: Vec::new(),
                proxy_items: Vec::new(),
                last_profiles_sig: Vec::new(),
                last_proxies_sig: (String::new(), Vec::new()),
                last_visual: Some(TrayVisualState::Inactive),
                last_running: None,
                last_tun: None,
                last_sys_proxy: None,
                last_mode: None,
                last_labels: labels,
                last_tooltip: crate::PRODUCT_NAME.to_string(),
                #[cfg(target_os = "linux")]
                last_status: None,
                #[cfg(target_os = "linux")]
                last_locale: locale.to_string(),
                #[cfg(target_os = "linux")]
                last_tooltip_push: None,
            },
            static_actions,
        ))
    }

    #[cfg(not(target_os = "linux"))]
    fn set_hover_window_enabled(&mut self, enabled: bool) {
        let effective = cfg!(windows) && enabled;
        self.popup_on_left_click.store(effective, Ordering::Relaxed);
        self.tray.set_show_menu_on_right_click(!effective);
        if effective && !self.last_tooltip.is_empty() {
            let _ = self.tray.set_tooltip(None::<&str>);
            self.last_tooltip.clear();
        }
    }

    fn sync_dynamic_submenus(
        &mut self,
        profiles: &[(String, String, bool)],
        primary_group: Option<(&str, &[(String, bool)])>,
    ) {
        let profiles_changed = self.last_profiles_sig.as_slice() != profiles;
        let new_proxies_sig = match primary_group {
            Some((g, nodes)) => (g.to_string(), nodes.to_vec()),
            None => (String::new(), Vec::new()),
        };
        let proxies_changed = self.last_proxies_sig != new_proxies_sig;
        if !profiles_changed && !proxies_changed {
            return;
        }

        if profiles_changed {
            rebuild_check_submenu(
                &self.profiles_sub,
                &mut self.profile_items,
                &self.dynamic_actions,
                |v| matches!(v, TrayAction::SelectProfile(_)),
                profiles.iter().take(24).map(|(id, name, active)| {
                    (
                        name.as_str(),
                        *active,
                        TrayAction::SelectProfile(id.clone()),
                    )
                }),
            );
            self.last_profiles_sig = profiles.to_vec();
        }

        if proxies_changed {
            let (ref group, ref nodes) = new_proxies_sig;
            self.proxies_sub
                .set_text(self.last_labels.proxies_header(group));
            let entries: Vec<(&str, bool, TrayAction)> = if group.is_empty() {
                Vec::new()
            } else {
                nodes
                    .iter()
                    .take(28)
                    .map(|(node, active)| {
                        (
                            node.as_str(),
                            *active,
                            TrayAction::SelectProxy(group.clone(), node.clone()),
                        )
                    })
                    .collect()
            };
            rebuild_check_submenu(
                &self.proxies_sub,
                &mut self.proxy_items,
                &self.dynamic_actions,
                |v| matches!(v, TrayAction::SelectProxy(_, _)),
                entries,
            );
            self.last_proxies_sig = new_proxies_sig;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn sync_state(
        &mut self,
        status: VpnStatusKind,
        tun_enabled: bool,
        sys_proxy_enabled: bool,
        mode: VpnMode,
        locale: &str,
        tooltip: &str,
        labels: &TrayLabels,
    ) {
        #[cfg(not(target_os = "linux"))]
        let _ = locale;
        #[cfg(target_os = "linux")]
        let non_speed_state_changed = self.last_status != Some(status)
            || self.last_tun != Some(tun_enabled)
            || self.last_sys_proxy != Some(sys_proxy_enabled)
            || self.last_mode != Some(mode)
            || self.last_locale != locale
            || self.last_labels != *labels;
        #[cfg(target_os = "linux")]
        {
            self.last_status = Some(status);
            if self.last_locale != locale {
                self.last_locale.clear();
                self.last_locale.push_str(locale);
            }
        }

        let is_running = matches!(
            status,
            VpnStatusKind::Tun | VpnStatusKind::SysProxy | VpnStatusKind::CoreOnly
        );

        if self.last_labels != *labels {
            self.open_item.set_text(labels.open.as_str());
            self.core_only_item.set_text(labels.core_only.as_str());
            self.restart_item.set_text(labels.restart.as_str());
            self.routing_sub.set_text(labels.routing_type.as_str());
            self.route_proxy_item.set_text(labels.route_proxy.as_str());
            self.mode_sub.set_text(labels.routing_mode.as_str());
            self.mode_rule_item.set_text(labels.mode_rule.as_str());
            self.mode_global_item.set_text(labels.mode_global.as_str());
            self.profiles_sub.set_text(labels.profiles.as_str());
            self.proxies_sub
                .set_text(labels.proxies_header(&self.last_proxies_sig.0));
            self.quit_item.set_text(labels.quit.as_str());
            self.last_labels = labels.clone();
            self.last_running = None;
        }

        if self.last_running != Some(is_running) {
            self.toggle_item.set_text(if is_running {
                self.last_labels.disconnect.as_str()
            } else {
                self.last_labels.connect.as_str()
            });
            self.last_running = Some(is_running);
        }

        if self.last_tun != Some(tun_enabled) || self.last_sys_proxy != Some(sys_proxy_enabled) {
            self.route_proxy_item
                .set_checked(sys_proxy_enabled && !tun_enabled);
            self.route_tun_item.set_checked(tun_enabled);
            self.last_tun = Some(tun_enabled);
            self.last_sys_proxy = Some(sys_proxy_enabled);
        }

        if self.last_mode != Some(mode) {
            self.mode_rule_item.set_checked(mode == VpnMode::Rule);
            self.mode_global_item.set_checked(mode == VpnMode::Global);
            self.last_mode = Some(mode);
        }

        let effective_tooltip = if self.popup_on_left_click.load(Ordering::Relaxed) {
            ""
        } else {
            tooltip
        };
        #[cfg(target_os = "linux")]
        {
            let now = std::time::Instant::now();
            if linux_worker::should_push_linux_tooltip(
                &self.last_tooltip,
                effective_tooltip,
                non_speed_state_changed,
                self.last_tooltip_push,
                now,
            ) {
                let _ = self.tray.set_tooltip(if effective_tooltip.is_empty() {
                    None
                } else {
                    Some(effective_tooltip)
                });
                self.last_tooltip = effective_tooltip.to_string();
                self.last_tooltip_push = Some(now);
            }
        }
        #[cfg(not(target_os = "linux"))]
        if self.last_tooltip != effective_tooltip {
            let _ = self.tray.set_tooltip(if effective_tooltip.is_empty() {
                None
            } else {
                Some(effective_tooltip)
            });
            self.last_tooltip = effective_tooltip.to_string();
        }

        let visual = TrayVisualState::resolve(status, mode);
        if self.last_visual != Some(visual) {
            if let Ok(icon) = cached_status_icon(visual) {
                let _ = self.tray.set_icon(Some(icon));
                self.last_visual = Some(visual);
            }
        }
    }
}

pub struct TrayController {
    static_actions: HashMap<String, TrayAction>,
    dynamic_actions: Arc<RwLock<HashMap<String, TrayAction>>>,
    popup_on_left_click: Arc<AtomicBool>,
    #[cfg(not(target_os = "linux"))]
    core: TrayCore,
    #[cfg(target_os = "linux")]
    worker: linux_worker::LinuxTrayWorker,
}

impl TrayController {
    pub fn new(locale: &str) -> Result<Self> {
        let dynamic_actions = Arc::new(RwLock::new(HashMap::new()));
        let popup_on_left_click = Arc::new(AtomicBool::new(false));

        #[cfg(not(target_os = "linux"))]
        {
            let (core, static_actions) =
                TrayCore::new(locale, dynamic_actions.clone(), popup_on_left_click.clone())?;
            Ok(Self {
                static_actions,
                dynamic_actions,
                popup_on_left_click,
                core,
            })
        }

        #[cfg(target_os = "linux")]
        {
            let (worker, static_actions) = linux_worker::LinuxTrayWorker::spawn(
                locale,
                dynamic_actions.clone(),
                popup_on_left_click.clone(),
            )?;
            Ok(Self {
                static_actions,
                dynamic_actions,
                popup_on_left_click,
                worker,
            })
        }
    }

    /// Spawn dedicated blocking OS listener threads (zero CPU polling!) that emit `TrayAction`s over an async channel.
    pub fn start_event_channel(&self) -> tokio::sync::mpsc::UnboundedReceiver<TrayAction> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();

        // Thread 1: Tray icon hover & click events (matches Electron TrayService.ts 1-to-1)
        let tx_click = tx.clone();
        let hover_flag = self.popup_on_left_click.clone();
        std::thread::spawn(move || {
            let receiver = TrayIconEvent::receiver();
            #[cfg(windows)]
            let mut last_move_sent: Option<std::time::Instant> = None;
            let event_rect = |position: tray_icon::dpi::PhysicalPosition<f64>,
                              rect: tray_icon::Rect|
             -> (f64, f64, f64, f64) {
                if rect.size.width > 0 && rect.size.height > 0 {
                    (
                        rect.position.x,
                        rect.position.y,
                        rect.size.width as f64,
                        rect.size.height as f64,
                    )
                } else {
                    (position.x, position.y, 1.0, 1.0)
                }
            };
            while let Ok(ev) = receiver.recv() {
                match ev {
                    // Hover enter over tray icon -> open compact control window when trayHoverMode == "window" (Windows only)
                    TrayIconEvent::Enter { position, rect, .. } => {
                        if cfg!(windows) && hover_flag.load(Ordering::Relaxed) {
                            #[cfg(windows)]
                            {
                                last_move_sent = Some(std::time::Instant::now());
                            }
                            let (x, y, width, height) = event_rect(position, rect);
                            if tx_click
                                .send(TrayAction::HoverEnter {
                                    x,
                                    y,
                                    width,
                                    height,
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
                    // Work around tray-icon 0.27.0 leaving `entered = true` if only one WM_MOUSEMOVE
                    // arrived before the cursor left: throttled Move events still drive hover open.
                    TrayIconEvent::Move { position, rect, .. } => {
                        #[cfg(windows)]
                        if hover_flag.load(Ordering::Relaxed) {
                            let now = std::time::Instant::now();
                            let allow = last_move_sent.is_none_or(|t| {
                                now.duration_since(t) >= std::time::Duration::from_millis(40)
                            });
                            if allow {
                                last_move_sent = Some(now);
                                let (x, y, width, height) = event_rect(position, rect);
                                if tx_click
                                    .send(TrayAction::HoverMove {
                                        x,
                                        y,
                                        width,
                                        height,
                                    })
                                    .is_err()
                                {
                                    break;
                                }
                            }
                        }
                        #[cfg(not(windows))]
                        let _ = (position, rect);
                    }
                    TrayIconEvent::Leave { .. } =>
                    {
                        #[cfg(windows)]
                        if hover_flag.load(Ordering::Relaxed) {
                            last_move_sent = None;
                            if tx_click.send(TrayAction::HoverLeave).is_err() {
                                break;
                            }
                        }
                    }
                    // Right-click -> ignored in control-window mode; otherwise dismiss hover popup
                    TrayIconEvent::Click {
                        button: MouseButton::Right,
                        ..
                    } => {
                        if cfg!(windows)
                            && !hover_flag.load(Ordering::Relaxed)
                            && tx_click.send(TrayAction::HidePopup).is_err()
                        {
                            break;
                        }
                    }
                    // Left-click / Double-click -> open Main Window on Windows & Linux
                    // (On macOS, left-click opens the native menu bar menu instead.)
                    TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    }
                    | TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } if !cfg!(target_os = "macos") && tx_click.send(TrayAction::Open).is_err() => {
                        break;
                    }
                    _ => {}
                }
            }
        });

        // Thread 2: Context menu events
        let static_actions = self.static_actions.clone();
        let dynamic_actions = self.dynamic_actions.clone();

        std::thread::spawn(move || {
            let receiver = MenuEvent::receiver();
            while let Ok(event) = receiver.recv() {
                let id = &event.id.0;
                let action = static_actions.get(id).cloned().or_else(|| {
                    dynamic_actions
                        .read()
                        .ok()
                        .and_then(|map| map.get(id).cloned())
                });
                if let Some(a) = action {
                    if tx.send(a).is_err() {
                        break;
                    }
                }
            }
        });

        rx
    }

    pub fn set_hover_window_enabled(&mut self, enabled: bool) {
        #[cfg(not(target_os = "linux"))]
        self.core.set_hover_window_enabled(enabled);
        #[cfg(target_os = "linux")]
        {
            let _ = enabled;
            self.popup_on_left_click.store(false, Ordering::Relaxed);
        }
    }

    /// Update dynamic Profiles & primary Selector Proxy Group submenus only when changed.
    pub fn sync_dynamic_submenus(
        &mut self,
        profiles: &[(String, String, bool)],
        primary_group: Option<(&str, &[(String, bool)])>,
    ) {
        #[cfg(not(target_os = "linux"))]
        self.core.sync_dynamic_submenus(profiles, primary_group);
        #[cfg(target_os = "linux")]
        self.worker
            .push_submenus(linux_worker::PendingSubmenusSync {
                profiles: profiles.to_vec(),
                primary_group: primary_group.map(|(g, nodes)| (g.to_string(), nodes.to_vec())),
            });
    }

    /// Only invokes OS tray / menu updates when state actually changed (non-blocking worker on Linux).
    #[allow(clippy::too_many_arguments)]
    pub fn sync_state(
        &mut self,
        status: VpnStatusKind,
        tun_enabled: bool,
        sys_proxy_enabled: bool,
        mode: VpnMode,
        locale: &str,
        tooltip: &str,
        labels: &TrayLabels,
    ) {
        #[cfg(not(target_os = "linux"))]
        self.core.sync_state(
            status,
            tun_enabled,
            sys_proxy_enabled,
            mode,
            locale,
            tooltip,
            labels,
        );
        #[cfg(target_os = "linux")]
        self.worker.push_state(linux_worker::PendingStateSync {
            status,
            tun_enabled,
            sys_proxy_enabled,
            mode,
            locale: locale.to_string(),
            tooltip: tooltip.to_string(),
            labels: labels.clone(),
        });
    }
}

fn rebuild_check_submenu<'a>(
    submenu: &Submenu,
    items_slot: &mut Vec<CheckMenuItem>,
    dynamic_actions: &RwLock<HashMap<String, TrayAction>>,
    should_remove_action: impl Fn(&TrayAction) -> bool,
    entries: impl IntoIterator<Item = (&'a str, bool, TrayAction)>,
) {
    for item in items_slot.drain(..) {
        let _ = submenu.remove(&item);
    }
    if let Ok(mut map) = dynamic_actions.write() {
        map.retain(|_, v| !should_remove_action(v));
        for (label, checked, action) in entries {
            let item = CheckMenuItem::new(label, true, checked, None);
            map.insert(item.id().0.clone(), action);
            let _ = submenu.append(&item);
            items_slot.push(item);
        }
    }
}
