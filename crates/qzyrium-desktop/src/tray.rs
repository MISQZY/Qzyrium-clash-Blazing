use anyhow::Result;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Open,
    ToggleVpn,
    Quit,
}

pub struct TrayController {
    _tray: TrayIcon,
    open_id: String,
    toggle_id: String,
    quit_id: String,
}

impl TrayController {
    pub fn new() -> Result<Self> {
        let menu = Menu::new();
        let open_item = MenuItem::new("Open Qzyrium", true, None);
        let toggle_item = MenuItem::new("Toggle VPN", true, None);
        let quit_item = MenuItem::new("Quit", true, None);

        let open_id = open_item.id().0.clone();
        let toggle_id = toggle_item.id().0.clone();
        let quit_id = quit_item.id().0.clone();

        menu.append(&open_item)?;
        menu.append(&toggle_item)?;
        menu.append(&quit_item)?;

        // 16x16 emerald druse-colored tray icon
        let mut rgba = Vec::with_capacity(16 * 16 * 4);
        for y in 0..16 {
            for x in 0..16 {
                let dx = x as f32 - 7.5;
                let dy = y as f32 - 7.5;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist <= 6.5 {
                    rgba.extend_from_slice(&[34, 197, 94, 255]);
                } else {
                    rgba.extend_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
        let icon = Icon::from_rgba(rgba, 16, 16)?;

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Qzyrium - clash")
            .with_icon(icon)
            .build()?;

        Ok(Self {
            _tray: tray,
            open_id,
            toggle_id,
            quit_id,
        })
    }

    pub fn poll_action(&self) -> Option<TrayAction> {
        if let Ok(event) = MenuEvent::receiver().try_recv() {
            let id = &event.id.0;
            if id == &self.open_id {
                return Some(TrayAction::Open);
            } else if id == &self.toggle_id {
                return Some(TrayAction::ToggleVpn);
            } else if id == &self.quit_id {
                return Some(TrayAction::Quit);
            }
        }
        None
    }
}
