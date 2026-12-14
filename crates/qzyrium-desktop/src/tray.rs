use anyhow::Result;
use qzyrium_core::{VpnMode, VpnStatusKind};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayAction {
    Open,
    ToggleVpn,
    RestartCore,
    SetRoutingOff,
    SetRoutingProxy,
    SetRoutingTun,
    SetMode(VpnMode),
    Quit,
}

pub struct TrayController {
    tray: TrayIcon,
    open_id: String,
    toggle_id: String,
    restart_id: String,
    route_off_id: String,
    route_proxy_id: String,
    route_tun_id: String,
    mode_rule_id: String,
    mode_global_id: String,
    mode_direct_id: String,
    quit_id: String,
    route_off_item: CheckMenuItem,
    route_proxy_item: CheckMenuItem,
    route_tun_item: CheckMenuItem,
    mode_rule_item: CheckMenuItem,
    mode_global_item: CheckMenuItem,
    mode_direct_item: CheckMenuItem,
    last_status: Option<VpnStatusKind>,
    last_tun: Option<bool>,
    last_sys_proxy: Option<bool>,
    last_mode: Option<VpnMode>,
    last_tooltip: String,
}

impl TrayController {
    pub fn new(locale: &str) -> Result<Self> {
        let is_ru = locale.starts_with("ru");
        let menu = Menu::new();

        let open_item = MenuItem::new(
            if is_ru {
                "Открыть Qzyrium"
            } else {
                "Open Qzyrium"
            },
            true,
            None,
        );
        let toggle_item = MenuItem::new(
            if is_ru {
                "Подключить / Отключить VPN"
            } else {
                "Connect / Disconnect VPN"
            },
            true,
            None,
        );
        let restart_item = MenuItem::new(
            if is_ru {
                "Перезапустить ядро"
            } else {
                "Restart Core"
            },
            true,
            None,
        );

        let routing_sub = Submenu::new(
            if is_ru {
                "Тип маршрутизации"
            } else {
                "Routing Type"
            },
            true,
        );
        let route_off_item =
            CheckMenuItem::new(if is_ru { "Выкл" } else { "Off" }, true, true, None);
        let route_proxy_item = CheckMenuItem::new(
            if is_ru {
                "Системный прокси"
            } else {
                "System Proxy"
            },
            true,
            false,
            None,
        );
        let route_tun_item = CheckMenuItem::new("TUN", true, false, None);
        routing_sub.append(&route_off_item)?;
        routing_sub.append(&route_proxy_item)?;
        routing_sub.append(&route_tun_item)?;

        let mode_sub = Submenu::new(
            if is_ru {
                "Режим маршрутизации"
            } else {
                "Routing Mode"
            },
            true,
        );
        let mode_rule_item =
            CheckMenuItem::new(if is_ru { "Правила" } else { "Rule" }, true, true, None);
        let mode_global_item = CheckMenuItem::new(
            if is_ru {
                "Глобальный"
            } else {
                "Global"
            },
            true,
            false,
            None,
        );
        let mode_direct_item =
            CheckMenuItem::new(if is_ru { "Напрямую" } else { "Direct" }, true, false, None);
        mode_sub.append(&mode_rule_item)?;
        mode_sub.append(&mode_global_item)?;
        mode_sub.append(&mode_direct_item)?;

        let quit_item = MenuItem::new(if is_ru { "Выход" } else { "Quit" }, true, None);

        let open_id = open_item.id().0.clone();
        let toggle_id = toggle_item.id().0.clone();
        let restart_id = restart_item.id().0.clone();
        let route_off_id = route_off_item.id().0.clone();
        let route_proxy_id = route_proxy_item.id().0.clone();
        let route_tun_id = route_tun_item.id().0.clone();
        let mode_rule_id = mode_rule_item.id().0.clone();
        let mode_global_id = mode_global_item.id().0.clone();
        let mode_direct_id = mode_direct_item.id().0.clone();
        let quit_id = quit_item.id().0.clone();

        menu.append(&open_item)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&toggle_item)?;
        menu.append(&restart_item)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&routing_sub)?;
        menu.append(&mode_sub)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&quit_item)?;

        let icon = build_status_icon(VpnStatusKind::Disconnected)?;

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Qzyrium-clash")
            .with_icon(icon)
            .build()?;

        Ok(Self {
            tray,
            open_id,
            toggle_id,
            restart_id,
            route_off_id,
            route_proxy_id,
            route_tun_id,
            mode_rule_id,
            mode_global_id,
            mode_direct_id,
            quit_id,
            route_off_item,
            route_proxy_item,
            route_tun_item,
            mode_rule_item,
            mode_global_item,
            mode_direct_item,
            last_status: Some(VpnStatusKind::Disconnected),
            last_tun: None,
            last_sys_proxy: None,
            last_mode: None,
            last_tooltip: "Qzyrium-clash".to_string(),
        })
    }

    /// Spawn dedicated blocking OS listener threads (zero CPU polling!) that emit `TrayAction`s over an async channel.
    pub fn start_event_channel(&self) -> tokio::sync::mpsc::UnboundedReceiver<TrayAction> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();

        // Thread 1: Tray icon click events
        let tx_click = tx.clone();
        std::thread::spawn(move || {
            let receiver = TrayIconEvent::receiver();
            while let Ok(ev) = receiver.recv() {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = ev
                {
                    if tx_click.send(TrayAction::Open).is_err() {
                        break;
                    }
                }
            }
        });

        // Thread 2: Context menu events
        let open_id = self.open_id.clone();
        let toggle_id = self.toggle_id.clone();
        let restart_id = self.restart_id.clone();
        let route_off_id = self.route_off_id.clone();
        let route_proxy_id = self.route_proxy_id.clone();
        let route_tun_id = self.route_tun_id.clone();
        let mode_rule_id = self.mode_rule_id.clone();
        let mode_global_id = self.mode_global_id.clone();
        let mode_direct_id = self.mode_direct_id.clone();
        let quit_id = self.quit_id.clone();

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
                    None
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

    /// Only invokes Win32 `Shell_NotifyIconW` / menu checkmark updates when state actually changed!
    pub fn sync_state(
        &mut self,
        status: VpnStatusKind,
        tun_enabled: bool,
        sys_proxy_enabled: bool,
        mode: VpnMode,
        tooltip: &str,
    ) {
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

        if self.last_tooltip != tooltip {
            let _ = self.tray.set_tooltip(Some(tooltip));
            self.last_tooltip = tooltip.to_string();
        }

        if self.last_status != Some(status) {
            if let Ok(icon) = build_status_icon(status) {
                let _ = self.tray.set_icon(Some(icon));
                self.last_status = Some(status);
            }
        }
    }
}

fn build_status_icon(status: VpnStatusKind) -> Result<Icon> {
    const ICON_PNG: &[u8] = include_bytes!("../../../resources/icon.png");
    let size = 64u32;
    let radius = 16.0f32;
    let inset = 8u32;
    let logo_size = size - inset * 2;
    let mut canvas = vec![0u8; (size * size * 4) as usize];

    // Match Electron tray-icon.ts rounded-square status colors.
    let bg: [u8; 3] = match status {
        VpnStatusKind::Tun | VpnStatusKind::SysProxy | VpnStatusKind::CoreOnly => [22, 101, 52],
        VpnStatusKind::Disconnected => [75, 85, 99],
        VpnStatusKind::Starting => [146, 90, 14],
        VpnStatusKind::Error => [153, 27, 27],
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

    if let Ok(img) = image::load_from_memory(ICON_PNG) {
        let logo = img
            .resize_exact(logo_size, logo_size, image::imageops::FilterType::Lanczos3)
            .to_rgba8();
        let src = logo.as_raw();
        let grayscale = status == VpnStatusKind::Disconnected;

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

    // Downscale 64x64 -> 32x32 for crisp anti-aliased corners in the Windows tray.
    let rgba_img = image::RgbaImage::from_raw(size, size, canvas)
        .ok_or_else(|| anyhow::anyhow!("Invalid tray icon buffer"))?;
    let resized =
        image::imageops::resize(&rgba_img, 32, 32, image::imageops::FilterType::Lanczos3);

    Ok(Icon::from_rgba(resized.into_raw(), 32, 32)?)
}
