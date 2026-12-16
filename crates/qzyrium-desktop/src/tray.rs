use anyhow::Result;
use qzyrium_core::{is_vpn_actively_routed, VpnMode, VpnStatusKind};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, PartialEq)]
pub enum TrayAction {
    Open,
    HoverEnter {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    HidePopup,
    ToggleVpn,
    RestartCore,
    EnterCoreOnly,
    SetRoutingOff,
    SetRoutingProxy,
    SetRoutingTun,
    SetMode(VpnMode),
    SelectProfile(String),
    SelectProxy(String, String),
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrayVisualState {
    Active,
    Inactive,
    Starting,
    Error,
}

impl TrayVisualState {
    fn resolve(status: VpnStatusKind, mode: VpnMode) -> Self {
        match status {
            VpnStatusKind::Starting => Self::Starting,
            VpnStatusKind::Error => Self::Error,
            _ if is_vpn_actively_routed(status, mode) => Self::Active,
            _ => Self::Inactive,
        }
    }
}

pub struct TrayController {
    tray: TrayIcon,
    open_id: String,
    toggle_id: String,
    restart_id: String,
    core_only_id: String,
    route_off_id: String,
    route_proxy_id: String,
    route_tun_id: String,
    mode_rule_id: String,
    mode_global_id: String,
    mode_direct_id: String,
    quit_id: String,
    open_item: MenuItem,
    toggle_item: MenuItem,
    restart_item: MenuItem,
    core_only_item: MenuItem,
    routing_sub: Submenu,
    mode_sub: Submenu,
    profiles_sub: Submenu,
    proxies_sub: Submenu,
    route_off_item: CheckMenuItem,
    route_proxy_item: CheckMenuItem,
    route_tun_item: CheckMenuItem,
    mode_rule_item: CheckMenuItem,
    mode_global_item: CheckMenuItem,
    mode_direct_item: CheckMenuItem,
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
    last_is_ru: bool,
    last_tooltip: String,
}

impl TrayController {
    pub fn new(locale: &str) -> Result<Self> {
        let is_ru = locale.starts_with("ru");
        let menu = Menu::new();

        let open_item = MenuItem::new(
            if is_ru { "Открыть Qzyrium" } else { "Open Qzyrium" },
            true,
            None,
        );
        let toggle_item = MenuItem::new(
            if is_ru { "Подключить VPN" } else { "Connect VPN" },
            true,
            None,
        );
        let restart_item = MenuItem::new(
            if is_ru { "Перезапустить ядро" } else { "Restart Core" },
            true,
            None,
        );
        let core_only_item = MenuItem::new(
            if is_ru { "Только ядро (скрыть окно)" } else { "Core-only mode" },
            true,
            None,
        );

        let routing_sub = Submenu::new(
            if is_ru { "Тип маршрутизации" } else { "Routing Type" },
            true,
        );
        let route_off_item =
            CheckMenuItem::new(if is_ru { "Выкл" } else { "Off" }, true, true, None);
        let route_proxy_item = CheckMenuItem::new(
            if is_ru { "Системный прокси" } else { "System Proxy" },
            true,
            false,
            None,
        );
        let route_tun_item = CheckMenuItem::new("TUN", true, false, None);
        routing_sub.append(&route_off_item)?;
        routing_sub.append(&route_proxy_item)?;
        routing_sub.append(&route_tun_item)?;

        let mode_sub = Submenu::new(
            if is_ru { "Режим маршрутизации" } else { "Routing Mode" },
            true,
        );
        let mode_rule_item =
            CheckMenuItem::new(if is_ru { "Правила" } else { "Rule" }, true, true, None);
        let mode_global_item = CheckMenuItem::new(
            if is_ru { "Глобальный" } else { "Global" },
            true,
            false,
            None,
        );
        let mode_direct_item =
            CheckMenuItem::new(if is_ru { "Напрямую" } else { "Direct" }, true, false, None);
        mode_sub.append(&mode_rule_item)?;
        mode_sub.append(&mode_global_item)?;
        mode_sub.append(&mode_direct_item)?;

        let profiles_sub = Submenu::new(if is_ru { "Профили" } else { "Profiles" }, true);
        let proxies_sub = Submenu::new(if is_ru { "Прокси" } else { "Proxies" }, true);

        let quit_item = MenuItem::new(if is_ru { "Выход" } else { "Quit" }, true, None);

        let open_id = open_item.id().0.clone();
        let toggle_id = toggle_item.id().0.clone();
        let restart_id = restart_item.id().0.clone();
        let core_only_id = core_only_item.id().0.clone();
        let route_off_id = route_off_item.id().0.clone();
        let route_proxy_id = route_proxy_item.id().0.clone();
        let route_tun_id = route_tun_item.id().0.clone();
        let mode_rule_id = mode_rule_item.id().0.clone();
        let mode_global_id = mode_global_item.id().0.clone();
        let mode_direct_id = mode_direct_item.id().0.clone();
        let quit_id = quit_item.id().0.clone();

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

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(crate::PRODUCT_NAME)
            .with_icon(icon)
            .build()?;

        Ok(Self {
            tray,
            open_id,
            toggle_id,
            restart_id,
            core_only_id,
            route_off_id,
            route_proxy_id,
            route_tun_id,
            mode_rule_id,
            mode_global_id,
            mode_direct_id,
            quit_id,
            open_item,
            toggle_item,
            restart_item,
            core_only_item,
            routing_sub,
            mode_sub,
            profiles_sub,
            proxies_sub,
            route_off_item,
            route_proxy_item,
            route_tun_item,
            mode_rule_item,
            mode_global_item,
            mode_direct_item,
            quit_item,
            dynamic_actions: Arc::new(RwLock::new(HashMap::new())),
            popup_on_left_click: Arc::new(AtomicBool::new(false)),
            profile_items: Vec::new(),
            proxy_items: Vec::new(),
            last_profiles_sig: Vec::new(),
            last_proxies_sig: (String::new(), Vec::new()),
            last_visual: Some(TrayVisualState::Inactive),
            last_running: None,
            last_tun: None,
            last_sys_proxy: None,
            last_mode: None,
            last_is_ru: is_ru,
            last_tooltip: crate::PRODUCT_NAME.to_string(),
        })
    }

    /// Spawn dedicated blocking OS listener threads (zero CPU polling!) that emit `TrayAction`s over an async channel.
    pub fn start_event_channel(&self) -> tokio::sync::mpsc::UnboundedReceiver<TrayAction> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();

        // Thread 1: Tray icon hover & click events (matches Electron TrayService.ts 1-to-1)
        let tx_click = tx.clone();
        let hover_flag = self.popup_on_left_click.clone();
        std::thread::spawn(move || {
            let receiver = TrayIconEvent::receiver();
            while let Ok(ev) = receiver.recv() {
                match ev {
                    // Hover enter over tray icon -> open compact control window when trayHoverMode == "window"
                    TrayIconEvent::Enter { position, rect, .. } => {
                        if hover_flag.load(Ordering::Relaxed) {
                            let (x, y, w, h) = if rect.size.width > 0 && rect.size.height > 0 {
                                (
                                    rect.position.x,
                                    rect.position.y,
                                    rect.size.width as f64,
                                    rect.size.height as f64,
                                )
                            } else {
                                (position.x, position.y, 1.0, 1.0)
                            };
                            if tx_click
                                .send(TrayAction::HoverEnter {
                                    x,
                                    y,
                                    width: w,
                                    height: h,
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
                    // Right-click -> immediately dismiss hover popup so Windows context menu never collides!
                    TrayIconEvent::Click {
                        button: MouseButton::Right,
                        ..
                    } => {
                        if tx_click.send(TrayAction::HidePopup).is_err() {
                            break;
                        }
                    }
                    // Left-click / Double-click -> always dismiss popup and open Main Window
                    TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    }
                    | TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } if tx_click.send(TrayAction::Open).is_err() => break,
                    _ => {}
                }
            }
        });

        // Thread 2: Context menu events
        let open_id = self.open_id.clone();
        let toggle_id = self.toggle_id.clone();
        let restart_id = self.restart_id.clone();
        let core_only_id = self.core_only_id.clone();
        let route_off_id = self.route_off_id.clone();
        let route_proxy_id = self.route_proxy_id.clone();
        let route_tun_id = self.route_tun_id.clone();
        let mode_rule_id = self.mode_rule_id.clone();
        let mode_global_id = self.mode_global_id.clone();
        let mode_direct_id = self.mode_direct_id.clone();
        let quit_id = self.quit_id.clone();
        let dynamic_actions = self.dynamic_actions.clone();

        std::thread::spawn(move || {
            let receiver = MenuEvent::receiver();
            while let Ok(event) = receiver.recv() {
                let id = &event.id.0;
                let action = if id == &open_id {
                    Some(TrayAction::Open)
                } else if id == &toggle_id {
                    Some(TrayAction::ToggleVpn)
                } else if id == &restart_id {
                    Some(TrayAction::RestartCore)
                } else if id == &core_only_id {
                    Some(TrayAction::EnterCoreOnly)
                } else if id == &route_off_id {
                    Some(TrayAction::SetRoutingOff)
                } else if id == &route_proxy_id {
                    Some(TrayAction::SetRoutingProxy)
                } else if id == &route_tun_id {
                    Some(TrayAction::SetRoutingTun)
                } else if id == &mode_rule_id {
                    Some(TrayAction::SetMode(VpnMode::Rule))
                } else if id == &mode_global_id {
                    Some(TrayAction::SetMode(VpnMode::Global))
                } else if id == &mode_direct_id {
                    Some(TrayAction::SetMode(VpnMode::Direct))
                } else if id == &quit_id {
                    Some(TrayAction::Quit)
                } else {
                    dynamic_actions
                        .read()
                        .ok()
                        .and_then(|map| map.get(id).cloned())
                };
                if let Some(a) = action {
                    if tx.send(a).is_err() {
                        break;
                    }
                }
            }
        });

        rx
    }

    pub fn set_hover_window_enabled(&self, enabled: bool) {
        self.popup_on_left_click.store(enabled, Ordering::Relaxed);
    }

    /// Update dynamic Profiles & primary Selector Proxy Group submenus only when changed.
    pub fn sync_dynamic_submenus(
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
            for item in self.profile_items.drain(..) {
                let _ = self.profiles_sub.remove(&item);
            }
            if let Ok(mut map) = self.dynamic_actions.write() {
                map.retain(|_, v| !matches!(v, TrayAction::SelectProfile(_)));
                for (id, name, active) in profiles.iter().take(24) {
                    let item = CheckMenuItem::new(name, true, *active, None);
                    map.insert(item.id().0.clone(), TrayAction::SelectProfile(id.clone()));
                    let _ = self.profiles_sub.append(&item);
                    self.profile_items.push(item);
                }
            }
            self.last_profiles_sig = profiles.to_vec();
        }

        if proxies_changed {
            for item in self.proxy_items.drain(..) {
                let _ = self.proxies_sub.remove(&item);
            }
            if let Ok(mut map) = self.dynamic_actions.write() {
                map.retain(|_, v| !matches!(v, TrayAction::SelectProxy(_, _)));
                let (ref group, ref nodes) = new_proxies_sig;
                if !group.is_empty() {
                    self.proxies_sub.set_text(format!(
                        "{}: {}",
                        if self.last_is_ru { "Прокси" } else { "Proxies" },
                        group
                    ));
                    for (node, active) in nodes.iter().take(28) {
                        let item = CheckMenuItem::new(node, true, *active, None);
                        map.insert(
                            item.id().0.clone(),
                            TrayAction::SelectProxy(group.clone(), node.clone()),
                        );
                        let _ = self.proxies_sub.append(&item);
                        self.proxy_items.push(item);
                    }
                } else {
                    self.proxies_sub
                        .set_text(if self.last_is_ru { "Прокси" } else { "Proxies" });
                }
            }
            self.last_proxies_sig = new_proxies_sig;
        }
    }

    /// Only invokes Win32 `Shell_NotifyIconW` / menu updates when state actually changed!
    pub fn sync_state(
        &mut self,
        status: VpnStatusKind,
        tun_enabled: bool,
        sys_proxy_enabled: bool,
        mode: VpnMode,
        locale: &str,
        tooltip: &str,
    ) {
        let is_ru = locale.starts_with("ru");
        let is_running = matches!(
            status,
            VpnStatusKind::Tun | VpnStatusKind::SysProxy | VpnStatusKind::CoreOnly
        );

        if self.last_is_ru != is_ru {
            self.open_item
                .set_text(if is_ru { "Открыть Qzyrium" } else { "Open Qzyrium" });
            self.core_only_item.set_text(if is_ru {
                "Только ядро (скрыть окно)"
            } else {
                "Core-only mode"
            });
            self.restart_item
                .set_text(if is_ru { "Перезапустить ядро" } else { "Restart Core" });
            self.routing_sub
                .set_text(if is_ru { "Тип маршрутизации" } else { "Routing Type" });
            self.route_off_item
                .set_text(if is_ru { "Выкл" } else { "Off" });
            self.route_proxy_item
                .set_text(if is_ru { "Системный прокси" } else { "System Proxy" });
            self.mode_sub
                .set_text(if is_ru { "Режим маршрутизации" } else { "Routing Mode" });
            self.mode_rule_item
                .set_text(if is_ru { "Правила" } else { "Rule" });
            self.mode_global_item
                .set_text(if is_ru { "Глобальный" } else { "Global" });
            self.mode_direct_item
                .set_text(if is_ru { "Напрямую" } else { "Direct" });
            self.profiles_sub
                .set_text(if is_ru { "Профили" } else { "Profiles" });
            if self.last_proxies_sig.0.is_empty() {
                self.proxies_sub
                    .set_text(if is_ru { "Прокси" } else { "Proxies" });
            } else {
                self.proxies_sub.set_text(format!(
                    "{}: {}",
                    if is_ru { "Прокси" } else { "Proxies" },
                    self.last_proxies_sig.0
                ));
            }
            self.quit_item
                .set_text(if is_ru { "Выход" } else { "Quit" });
            self.last_is_ru = is_ru;
            self.last_running = None;
        }

        if self.last_running != Some(is_running) {
            self.toggle_item.set_text(if is_running {
                if is_ru { "Отключить VPN" } else { "Disconnect VPN" }
            } else if is_ru {
                "Подключить VPN"
            } else {
                "Connect VPN"
            });
            self.last_running = Some(is_running);
        }

        if self.last_tun != Some(tun_enabled) || self.last_sys_proxy != Some(sys_proxy_enabled) {
            self.route_off_item
                .set_checked(!tun_enabled && !sys_proxy_enabled);
            self.route_proxy_item
                .set_checked(sys_proxy_enabled && !tun_enabled);
            self.route_tun_item.set_checked(tun_enabled);
            self.last_tun = Some(tun_enabled);
            self.last_sys_proxy = Some(sys_proxy_enabled);
        }

        if self.last_mode != Some(mode) {
            self.mode_rule_item.set_checked(mode == VpnMode::Rule);
            self.mode_global_item.set_checked(mode == VpnMode::Global);
            self.mode_direct_item.set_checked(mode == VpnMode::Direct);
            self.last_mode = Some(mode);
        }

        let effective_tooltip = if self.popup_on_left_click.load(Ordering::Relaxed) {
            ""
        } else {
            tooltip
        };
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

fn cached_status_icon(visual: TrayVisualState) -> Result<Icon> {
    static ACTIVE: OnceLock<Vec<u8>> = OnceLock::new();
    static INACTIVE: OnceLock<Vec<u8>> = OnceLock::new();
    static STARTING: OnceLock<Vec<u8>> = OnceLock::new();
    static ERROR: OnceLock<Vec<u8>> = OnceLock::new();

    let cell = match visual {
        TrayVisualState::Active => &ACTIVE,
        TrayVisualState::Inactive => &INACTIVE,
        TrayVisualState::Starting => &STARTING,
        TrayVisualState::Error => &ERROR,
    };
    let rgba = cell.get_or_init(|| render_status_icon_rgba(visual));
    Ok(Icon::from_rgba(rgba.clone(), 32, 32)?)
}

fn render_status_icon_rgba(visual: TrayVisualState) -> Vec<u8> {
    const ICON_PNG: &[u8] = include_bytes!("../../../resources/icon.png");
    static BASE_LOGO: OnceLock<Option<Vec<u8>>> = OnceLock::new();

    let size = 64u32;
    let radius = 16.0f32;
    let inset = 8u32;
    let logo_size = size - inset * 2;
    let mut canvas = vec![0u8; (size * size * 4) as usize];

    let bg: [u8; 3] = match visual {
        TrayVisualState::Active => [22, 101, 52],
        TrayVisualState::Inactive => [75, 85, 99],
        TrayVisualState::Starting => [146, 90, 14],
        TrayVisualState::Error => [153, 27, 27],
    };

    for y in 0..size {
        for x in 0..size {
            let dx = (radius - x as f32 - 0.5)
                .max(x as f32 + 0.5 - (size as f32 - radius))
                .max(0.0);
            let dy = (radius - y as f32 - 0.5)
                .max(y as f32 + 0.5 - (size as f32 - radius))
                .max(0.0);
            if dx * dx + dy * dy > radius * radius {
                continue;
            }
            let idx = ((y * size + x) * 4) as usize;
            canvas[idx] = bg[0];
            canvas[idx + 1] = bg[1];
            canvas[idx + 2] = bg[2];
            canvas[idx + 3] = 255;
        }
    }

    let logo_raw = BASE_LOGO.get_or_init(|| {
        image::load_from_memory(ICON_PNG).ok().map(|img| {
            img.resize_exact(logo_size, logo_size, image::imageops::FilterType::Lanczos3)
                .to_rgba8()
                .into_raw()
        })
    });

    if let Some(src) = logo_raw.as_deref() {
        let grayscale = visual == TrayVisualState::Inactive;
        for y in 0..logo_size {
            for x in 0..logo_size {
                let s_idx = ((y * logo_size + x) * 4) as usize;
                let d_idx = (((y + inset) * size + (x + inset)) * 4) as usize;
                let alpha = src[s_idx + 3] as f32 / 255.0;
                if alpha <= 0.0 {
                    continue;
                }
                let gray = (src[s_idx] as f32 * 0.2126
                    + src[s_idx + 1] as f32 * 0.7152
                    + src[s_idx + 2] as f32 * 0.0722)
                    .round();
                for ch in 0..3 {
                    let fg = if grayscale { gray } else { src[s_idx + ch] as f32 };
                    let blended = (fg * alpha + canvas[d_idx + ch] as f32 * (1.0 - alpha)).round();
                    canvas[d_idx + ch] = blended.clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    let rgba_img = image::RgbaImage::from_raw(size, size, canvas)
        .expect("Invalid tray icon buffer");
    image::imageops::resize(&rgba_img, 32, 32, image::imageops::FilterType::Lanczos3).into_raw()
}
