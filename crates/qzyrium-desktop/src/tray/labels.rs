pub(super) struct TrayLabels {
    pub(super) open: &'static str,
    pub(super) connect: &'static str,
    pub(super) disconnect: &'static str,
    pub(super) restart: &'static str,
    pub(super) core_only: &'static str,
    pub(super) routing_type: &'static str,
    pub(super) route_off: &'static str,
    pub(super) route_proxy: &'static str,
    pub(super) routing_mode: &'static str,
    pub(super) mode_rule: &'static str,
    pub(super) mode_global: &'static str,
    pub(super) mode_direct: &'static str,
    pub(super) profiles: &'static str,
    pub(super) proxies: &'static str,
    pub(super) quit: &'static str,
}

impl TrayLabels {
    pub(super) fn for_locale(is_ru: bool) -> Self {
        if is_ru {
            Self {
                open: "Открыть Qzyrium",
                connect: "Подключить VPN",
                disconnect: "Отключить VPN",
                restart: "Перезапустить ядро",
                core_only: "Только ядро (скрыть окно)",
                routing_type: "Тип маршрутизации",
                route_off: "Выкл",
                route_proxy: "Системный прокси",
                routing_mode: "Режим маршрутизации",
                mode_rule: "Правила",
                mode_global: "Глобальный",
                mode_direct: "Напрямую",
                profiles: "Профили",
                proxies: "Прокси",
                quit: "Выход",
            }
        } else {
            Self {
                open: "Open Qzyrium",
                connect: "Connect VPN",
                disconnect: "Disconnect VPN",
                restart: "Restart Core",
                core_only: "Core-only mode",
                routing_type: "Routing Type",
                route_off: "Off",
                route_proxy: "System Proxy",
                routing_mode: "Routing Mode",
                mode_rule: "Rule",
                mode_global: "Global",
                mode_direct: "Direct",
                profiles: "Profiles",
                proxies: "Proxies",
                quit: "Quit",
            }
        }
    }

    pub(super) fn proxies_header(&self, group: &str) -> String {
        if group.is_empty() {
            self.proxies.to_string()
        } else {
            format!("{}: {}", self.proxies, group)
        }
    }
}
