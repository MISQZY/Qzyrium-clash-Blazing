#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayLabels {
    pub open: String,
    pub connect: String,
    pub disconnect: String,
    pub restart: String,
    pub core_only: String,
    pub routing_type: String,
    pub route_off: String,
    pub route_proxy: String,
    pub routing_mode: String,
    pub mode_rule: String,
    pub mode_global: String,
    pub mode_direct: String,
    pub profiles: String,
    pub proxies: String,
    pub quit: String,
}

impl TrayLabels {
    pub fn for_locale(is_ru: bool) -> Self {
        if is_ru {
            Self {
                open: "Открыть Qzyrium".into(),
                connect: "Подключить VPN".into(),
                disconnect: "Отключить VPN".into(),
                restart: "Перезапустить ядро".into(),
                core_only: "Только ядро (скрыть окно)".into(),
                routing_type: "Тип маршрутизации".into(),
                route_off: "Выкл".into(),
                route_proxy: "Системный прокси".into(),
                routing_mode: "Режим маршрутизации".into(),
                mode_rule: "Правила".into(),
                mode_global: "Глобальный".into(),
                mode_direct: "Напрямую".into(),
                profiles: "Профили".into(),
                proxies: "Прокси".into(),
                quit: "Выход".into(),
            }
        } else {
            Self {
                open: "Open Qzyrium".into(),
                connect: "Connect VPN".into(),
                disconnect: "Disconnect VPN".into(),
                restart: "Restart Core".into(),
                core_only: "Core-only mode".into(),
                routing_type: "Routing Type".into(),
                route_off: "Off".into(),
                route_proxy: "System Proxy".into(),
                routing_mode: "Routing Mode".into(),
                mode_rule: "Rule".into(),
                mode_global: "Global".into(),
                mode_direct: "Direct".into(),
                profiles: "Profiles".into(),
                proxies: "Proxies".into(),
                quit: "Quit".into(),
            }
        }
    }

    pub(super) fn proxies_header(&self, group: &str) -> String {
        if group.is_empty() {
            self.proxies.clone()
        } else {
            format!("{}: {}", self.proxies, group)
        }
    }
}
