//! NetworkSettingsPageView with sub-tabs (General, SysProxy, TUN, DNS, Sniffer, Resources, Mihomo, Backup & Diagnostics) and ConfigPreviewDialog.

use crate::components::lucide_icon;
use crate::i18n::ActiveI18n;
use crate::state::{AppState, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::input::{Editor, EditorState, Input, InputState};
use gpui_component::switch::Switch;
use serde_json::json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSubTab {
    General,
    SysProxy,
    Tun,
    Dns,
    Sniffer,
    Resources,
    Mihomo,
    Shortcuts,
    Localization,
    Backup,
}

impl SettingsSubTab {
    pub fn all() -> &'static [(Self, &'static str)] {
        &[
            (Self::General, "General"),
            (Self::SysProxy, "System Proxy"),
            (Self::Tun, "TUN"),
            (Self::Dns, "DNS"),
            (Self::Sniffer, "Sniffer"),
            (Self::Resources, "Resources"),
            (Self::Mihomo, "Mihomo Core"),
            (Self::Shortcuts, "Shortcuts"),
            (Self::Localization, "Localization"),
            (Self::Backup, "Backup & Diagnostics"),
        ]
    }
}

pub struct SettingsPageView {
    pub state: Entity<AppState>,
    pub sub_tab: SettingsSubTab,
    pub mixed_port_input: Entity<InputState>,
    pub controller_port_input: Entity<InputState>,
    pub tun_mtu_input: Entity<InputState>,
    pub dns_ns_input: Entity<InputState>,
    pub preview_open: bool,
    pub preview_editor: Entity<EditorState>,
    initialized_ports: bool,
}

impl SettingsPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mixed_port_input = cx.new(|cx| InputState::new(window, cx).placeholder("7895"));
        let controller_port_input = cx.new(|cx| InputState::new(window, cx).placeholder("9095"));
        let tun_mtu_input = cx.new(|cx| InputState::new(window, cx).placeholder("9000"));
        let dns_ns_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("1.1.1.1, 8.8.8.8"));
        let preview_editor = cx.new(|cx| EditorState::new(window, cx).language("yaml"));
        Self {
            state,
            sub_tab: SettingsSubTab::General,
            mixed_port_input,
            controller_port_input,
            tun_mtu_input,
            dns_ns_input,
            preview_open: false,
            preview_editor,
            initialized_ports: false,
        }
    }

    pub fn render_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let (mp, cp, mtu, needs_init) = {
            let s = self.state.read(cx);
            (
                s.settings["kernel"]["mixedPort"].as_u64().unwrap_or(7895),
                s.settings["kernel"]["controllerPort"].as_u64().unwrap_or(9095),
                s.settings["kernel"]["tun"]["mtu"].as_u64().unwrap_or(9000),
                !self.initialized_ports && !s.settings.is_null(),
            )
        };

        if needs_init {
            self.mixed_port_input
                .update(cx, |i, cx| i.set_value(mp.to_string(), window, cx));
            self.controller_port_input
                .update(cx, |i, cx| i.set_value(cp.to_string(), window, cx));
            self.tun_mtu_input
                .update(cx, |i, cx| i.set_value(mtu.to_string(), window, cx));
            self.initialized_ports = true;
        }

        let s = self.state.read(cx);

        let lang = s.settings["general"]["language"]
            .as_str()
            .unwrap_or("en")
            .to_string();
        let theme_pref = s.settings["general"]["theme"]
            .as_str()
            .unwrap_or("dark")
            .to_string();
        let sidebar_pos = s.settings["general"]["sidebarPosition"]
            .as_str()
            .unwrap_or("left")
            .to_string();
        let lite_dashboard = s.lite_dashboard;
        let tun_enabled = s.tun_enabled;
        let sys_proxy_enabled = s.sys_proxy_enabled;
        let allow_lan = s.settings["kernel"]["allowLan"].as_bool().unwrap_or(false);
        let ipv6 = s.settings["kernel"]["ipv6"].as_bool().unwrap_or(false);
        let dns_enable = s.settings["kernel"]["dns"]["enable"]
            .as_bool()
            .unwrap_or(true);
        let dns_mode = s.settings["kernel"]["dns"]["enhancedMode"]
            .as_str()
            .unwrap_or("fake-ip")
            .to_string();
        let sniffer_enable = s.settings["kernel"]["sniffer"]["enable"]
            .as_bool()
            .unwrap_or(true);
        let tun_stack = s.settings["kernel"]["tun"]["stack"]
            .as_str()
            .unwrap_or("mixed")
            .to_string();
        let data_dir = s.services.data_dir.clone();

        let custom_themes = s.custom_themes.clone();
        let tour_ent = self.state.clone();
        let whats_new_ent = self.state.clone();
        let self_ent = cx.entity().clone();
        let current_sub = self.sub_tab;

        let pill_btn = |id: (&'static str, usize), label: String, active: bool| {
            div()
                .id(id)
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(if active { p.primary } else { p.border })
                .bg(if active {
                    p.primary.opacity(0.14)
                } else {
                    p.background
                })
                .text_xs()
                .font_medium()
                .text_color(if active { p.primary } else { p.foreground })
                .cursor_pointer()
                .child(label)
        };

        let body = match current_sub {
            SettingsSubTab::General => div()
                .p(px(18.0))
                .rounded(px(14.0))
                .border_1()
                .border_color(p.border)
                .bg(p.card)
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(p.foreground)
                        .child("Appearance & Interface"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().text_color(p.foreground).child(cx.t("common", "language")))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(pill_btn(("lang-en", 0), "English".into(), lang == "en").on_click({
                                    let ent = self.state.clone();
                                    move |_, window, cx| {
                                        ent.update(cx, |s, cx| {
                                            s.save_settings_patch(json!({ "general": { "language": "en" } }), window, cx);
                                        });
                                    }
                                }))
                                .child(pill_btn(("lang-ru", 1), "Русский".into(), lang == "ru").on_click({
                                    let ent = self.state.clone();
                                    move |_, window, cx| {
                                        ent.update(cx, |s, cx| {
                                            s.save_settings_patch(json!({ "general": { "language": "ru" } }), window, cx);
                                        });
                                    }
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().text_color(p.foreground).child(cx.t("common", "theme")))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(6.0))
                                .children(
                                    [
                                        ("dark".to_string(), cx.t("common", "dark")),
                                        ("light".to_string(), cx.t("common", "light")),
                                        ("system".to_string(), cx.t("common", "system")),
                                    ]
                                    .into_iter()
                                    .chain(custom_themes.into_iter().map(|ct| (ct.id, ct.name)))
                                    .enumerate()
                                    .map(|(i, (tid, label))| {
                                        let ent = self.state.clone();
                                        let active = theme_pref == tid;
                                        pill_btn(("theme-opt", i), label, active).on_click(
                                            move |_, window, cx| {
                                                ent.update(cx, |s, cx| {
                                                    s.save_settings_patch(
                                                        json!({ "general": { "theme": tid } }),
                                                        window,
                                                        cx,
                                                    );
                                                });
                                            },
                                        )
                                    }),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().text_color(p.foreground).child("Sidebar Position"))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .children(["left", "right", "top", "bottom"].into_iter().enumerate().map(|(i, pos)| {
                                    let ent = self.state.clone();
                                    let pos_str = pos.to_string();
                                    pill_btn(("sb-pos", i), pos.to_uppercase(), sidebar_pos == pos)
                                        .on_click(move |_, window, cx| {
                                            ent.update(cx, |s, cx| {
                                                s.save_settings_patch(
                                                    json!({ "general": { "sidebarPosition": pos_str } }),
                                                    window,
                                                    cx,
                                                );
                                            });
                                        })
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(div().text_xs().font_medium().text_color(p.foreground).child("Lite Dashboard"))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.muted_foreground)
                                        .child("Hide 3D Globe on Home page and center the control card"),
                                ),
                        )
                        .child(Switch::new("lite-dash-switch").checked(lite_dashboard).on_click({
                            let ent = self.state.clone();
                            move |checked, window, cx| {
                                let val = *checked;
                                ent.update(cx, |s, cx| {
                                    s.save_settings_patch(json!({ "general": { "liteDashboard": val } }), window, cx);
                                });
                            }
                        })),
                )
                .into_any_element(),

            SettingsSubTab::SysProxy => div()
                .p(px(18.0))
                .rounded(px(14.0))
                .border_1()
                .border_color(p.border)
                .bg(p.card)
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(div().text_sm().font_semibold().text_color(p.foreground).child(cx.t("common", "sysproxy")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().text_color(p.foreground).child("Enable System Proxy"))
                        .child(Switch::new("sysproxy-switch").checked(sys_proxy_enabled).on_click({
                            let ent = self.state.clone();
                            move |_, _, cx| {
                                ent.update(cx, |s, cx| s.toggle_sys_proxy(cx));
                            }
                        })),
                )
                .into_any_element(),

            SettingsSubTab::Tun => div()
                .p(px(18.0))
                .rounded(px(14.0))
                .border_1()
                .border_color(p.border)
                .bg(p.card)
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(div().text_sm().font_semibold().text_color(p.foreground).child(cx.t("common", "tun")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().text_color(p.foreground).child("Enable TUN Mode"))
                        .child(Switch::new("tun-switch").checked(tun_enabled).on_click({
                            let ent = self.state.clone();
                            move |checked, window, cx| {
                                let val = *checked;
                                ent.update(cx, |s, cx| {
                                    s.save_settings_patch(json!({ "kernel": { "tun": { "enable": val } } }), window, cx);
                                });
                            }
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().text_color(p.foreground).child("TUN Stack"))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .children(["mixed", "system", "gvisor"].into_iter().enumerate().map(|(i, st)| {
                                    let ent = self.state.clone();
                                    let st_str = st.to_string();
                                    pill_btn(("tun-stack", i), st.to_string(), tun_stack == st)
                                        .on_click(move |_, window, cx| {
                                            ent.update(cx, |s, cx| {
                                                s.save_settings_patch(
                                                    json!({ "kernel": { "tun": { "stack": st_str } } }),
                                                    window,
                                                    cx,
                                                );
                                            });
                                        })
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(div().text_xs().text_color(p.foreground).child("MTU"))
                        .child(div().w(px(120.0)).child(Input::new(&self.tun_mtu_input))),
                )
                .into_any_element(),

            SettingsSubTab::Dns => div()
                .p(px(18.0))
                .rounded(px(14.0))
                .border_1()
                .border_color(p.border)
                .bg(p.card)
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(div().text_sm().font_semibold().text_color(p.foreground).child("DNS Configuration"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().text_color(p.foreground).child("Enable DNS"))
                        .child(Switch::new("dns-switch").checked(dns_enable).on_click({
                            let ent = self.state.clone();
                            move |checked, window, cx| {
                                let val = *checked;
                                ent.update(cx, |s, cx| {
                                    s.save_settings_patch(json!({ "kernel": { "dns": { "enable": val } } }), window, cx);
                                });
                            }
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().text_color(p.foreground).child("Enhanced Mode"))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .children(["fake-ip", "redir-host"].into_iter().enumerate().map(|(i, m)| {
                                    let ent = self.state.clone();
                                    let m_str = m.to_string();
                                    pill_btn(("dns-mode", i), m.to_string(), dns_mode == m)
                                        .on_click(move |_, window, cx| {
                                            ent.update(cx, |s, cx| {
                                                s.save_settings_patch(
                                                    json!({ "kernel": { "dns": { "enhancedMode": m_str } } }),
                                                    window,
                                                    cx,
                                                );
                                            });
                                        })
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(div().text_xs().text_color(p.muted_foreground).child("Default Nameservers"))
                        .child(Input::new(&self.dns_ns_input)),
                )
                .into_any_element(),

            SettingsSubTab::Sniffer => div()
                .p(px(18.0))
                .rounded(px(14.0))
                .border_1()
                .border_color(p.border)
                .bg(p.card)
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(div().text_sm().font_semibold().text_color(p.foreground).child("Traffic Sniffer"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().text_color(p.foreground).child("Enable Sniffer (TLS / HTTP / QUIC)"))
                        .child(Switch::new("sniffer-switch").checked(sniffer_enable).on_click({
                            let ent = self.state.clone();
                            move |checked, window, cx| {
                                let val = *checked;
                                ent.update(cx, |s, cx| {
                                    s.save_settings_patch(json!({ "kernel": { "sniffer": { "enable": val } } }), window, cx);
                                });
                            }
                        })),
                )
                .into_any_element(),

            SettingsSubTab::Resources => {
                let geoip_ent = self.state.clone();
                let geosite_ent = self.state.clone();
                div()
                    .p(px(18.0))
                    .rounded(px(14.0))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.card)
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(div().text_sm().font_semibold().text_color(p.foreground).child("GeoIP & GeoSite Resources"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .child(format!("Data directory: {}", data_dir.display())),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("dl-geoip")
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        geoip_ent.update(cx, |s, cx| {
                                            s.download_geo_resource(
                                                "Country.mmdb",
                                                "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb",
                                                cx,
                                            );
                                        });
                                    })
                                    .child("Update Country.mmdb"),
                            )
                            .child(
                                div()
                                    .id("dl-geosite")
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(p.background)
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        geosite_ent.update(cx, |s, cx| {
                                            s.download_geo_resource(
                                                "geosite.dat",
                                                "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geosite.dat",
                                                cx,
                                            );
                                        });
                                    })
                                    .child("Update geosite.dat"),
                            ),
                    )
                    .into_any_element()
            }

            SettingsSubTab::Shortcuts => div()
                .p(px(18.0))
                .rounded(px(14.0))
                .border_1()
                .border_color(p.border)
                .bg(p.card)
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(div().text_sm().font_semibold().text_color(p.foreground).child("Keyboard Shortcuts"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .py(px(6.0))
                        .border_b_1()
                        .border_color(p.border)
                        .child(div().text_xs().text_color(p.foreground).child("Toggle Sidebar"))
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .bg(p.muted)
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .child("Ctrl + B"),
                        ),
                )
                .into_any_element(),

            SettingsSubTab::Localization => div()
                .p(px(18.0))
                .rounded(px(14.0))
                .border_1()
                .border_color(p.border)
                .bg(p.card)
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(div().text_sm().font_semibold().text_color(p.foreground).child("Custom Localization"))
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .child("Built-in English and Russian catalogs loaded from embedded assets (10 namespaces)."),
                )
                .into_any_element(),

            SettingsSubTab::Mihomo => {
                let mp_inp = self.mixed_port_input.clone();
                let cp_inp = self.controller_port_input.clone();
                let save_ports_ent = self.state.clone();
                div()
                    .p(px(18.0))
                    .rounded(px(14.0))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.card)
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(div().text_sm().font_semibold().text_color(p.foreground).child("Mihomo Core"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_xs().text_color(p.foreground).child("Mixed Port"))
                            .child(div().w(px(120.0)).child(Input::new(&self.mixed_port_input))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_xs().text_color(p.foreground).child("Controller Port"))
                            .child(div().w(px(120.0)).child(Input::new(&self.controller_port_input))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_xs().text_color(p.foreground).child("Allow LAN"))
                            .child(Switch::new("allow-lan-switch").checked(allow_lan).on_click({
                                let ent = self.state.clone();
                                move |checked, window, cx| {
                                    let val = *checked;
                                    ent.update(cx, |s, cx| {
                                        s.save_settings_patch(json!({ "kernel": { "allowLan": val } }), window, cx);
                                    });
                                }
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_xs().text_color(p.foreground).child("IPv6"))
                            .child(Switch::new("ipv6-switch").checked(ipv6).on_click({
                                let ent = self.state.clone();
                                move |checked, window, cx| {
                                    let val = *checked;
                                    ent.update(cx, |s, cx| {
                                        s.save_settings_patch(json!({ "kernel": { "ipv6": val } }), window, cx);
                                    });
                                }
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .child(
                                div()
                                    .id("save-ports-btn")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .on_click(move |_, window, cx| {
                                        let mp = mp_inp.read(cx).value().trim().parse::<u16>().unwrap_or(7895);
                                        let cp = cp_inp.read(cx).value().trim().parse::<u16>().unwrap_or(9095);
                                        save_ports_ent.update(cx, |s, cx| {
                                            s.save_settings_patch(
                                                json!({ "kernel": { "mixedPort": mp, "controllerPort": cp } }),
                                                window,
                                                cx,
                                            );
                                            s.push_toast("Core ports updated", ToastKind::Success, cx);
                                        });
                                    })
                                    .child(cx.t("common", "save")),
                            ),
                    )
                    .into_any_element()
            }

            SettingsSubTab::Backup => {
                let preview_ent = self_ent.clone();
                let backup_ent = self.state.clone();
                let st_for_preview = self.state.clone();
                div()
                    .p(px(18.0))
                    .rounded(px(14.0))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.card)
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(div().text_sm().font_semibold().text_color(p.foreground).child("Backup & Config Preview"))
                    .child(
                        div()
                            .flex()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .id("settings-preview-cfg")
                                    .px(px(14.0))
                                    .py(px(8.0))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(p.background)
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .on_click(move |_, window, cx| {
                                        let s = st_for_preview.read(cx);
                                        let rendered = serde_yaml::to_string(&s.settings)
                                            .unwrap_or_default();
                                        preview_ent.update(cx, |v, cx| {
                                            v.preview_editor.update(cx, |ed, cx| {
                                                ed.set_value(rendered, window, cx);
                                            });
                                            v.preview_open = true;
                                            cx.notify();
                                        });
                                    })
                                    .child("Preview Active Settings YAML"),
                            )
                            .child(
                                div()
                                    .id("settings-export-backup")
                                    .px(px(14.0))
                                    .py(px(8.0))
                                    .rounded(px(8.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        backup_ent.update(cx, |s, cx| {
                                            let backup_dir = s.services.data_dir.join("backups");
                                            let _ = std::fs::create_dir_all(&backup_dir);
                                            let file = backup_dir.join("settings-backup.json");
                                            let _ = std::fs::write(
                                                &file,
                                                serde_json::to_string_pretty(&s.settings).unwrap_or_default(),
                                            );
                                            s.push_toast(
                                                format!("Backup saved: {}", file.display()),
                                                ToastKind::Success,
                                                cx,
                                            );
                                        });
                                    })
                                    .child(cx.t("app", "exportBackup")),
                            ),
                    )
                    .into_any_element()
            }
        };

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .px(px(24.0))
            .py(px(16.0))
            // Header
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xl()
                            .font_semibold()
                            .text_color(p.foreground)
                            .child(cx.t("common", "settings")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("settings-whats-new")
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(p.card)
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        whats_new_ent.update(cx, |s, cx| {
                                            s.whats_new_open = true;
                                            cx.notify();
                                        });
                                    })
                                    .child(lucide_icon("bell", px(14.0), p.muted_foreground))
                                    .child("What's New"),
                            )
                            .child(
                                div()
                                    .id("settings-start-tour")
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(p.card)
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        tour_ent.update(cx, |s, cx| {
                                            s.tour_step = 0;
                                            s.tour_open = true;
                                            cx.notify();
                                        });
                                    })
                                    .child(lucide_icon("sparkles", px(14.0), p.primary))
                                    .child("Interactive Tour"),
                            ),
                    ),
            )
            // Sub-tab bar
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.0))
                    .children(SettingsSubTab::all().iter().enumerate().map(|(i, (tab, label))| {
                        let active = current_sub == *tab;
                        let ent = self_ent.clone();
                        let t_val = *tab;
                        div()
                            .id(("set-tab", i))
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(if active { p.primary } else { p.border })
                            .bg(if active {
                                p.primary.opacity(0.12)
                            } else {
                                p.card
                            })
                            .text_xs()
                            .font_medium()
                            .text_color(if active { p.primary } else { p.muted_foreground })
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                ent.update(cx, |v, cx| {
                                    v.sub_tab = t_val;
                                    cx.notify();
                                });
                            })
                            .child(*label)
                    })),
            )
            // Sub-tab body
            .child(
                div()
                    .id("settings-body-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .child(body),
            )
            // ConfigPreviewDialog
            .when(self.preview_open, |el| {
                let close_ent = self_ent.clone();
                el.child(
                    div()
                        .id("cfg-preview-backdrop")
                        .absolute()
                        .inset_0()
                        .bg(gpui::black().opacity(0.6))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, _, cx| {
                            close_ent.update(cx, |v, cx| {
                                v.preview_open = false;
                                cx.notify();
                            });
                        })
                        .child(
                            div()
                                .id("cfg-preview-card")
                                .w(px(680.0))
                                .h(px(500.0))
                                .p(px(20.0))
                                .rounded(px(16.0))
                                .bg(p.popover)
                                .border_1()
                                .border_color(p.border)
                                .shadow_lg()
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .on_click(|_, _, cx| cx.stop_propagation())
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_base()
                                                .font_semibold()
                                                .text_color(p.foreground)
                                                .child("Settings YAML Preview"),
                                        )
                                        .child(
                                            div()
                                                .id("cfg-preview-close")
                                                .p(px(4.0))
                                                .cursor_pointer()
                                                .on_click({
                                                    let c = self_ent.clone();
                                                    move |_, _, cx| {
                                                        c.update(cx, |v, cx| {
                                                            v.preview_open = false;
                                                            cx.notify();
                                                        });
                                                    }
                                                })
                                                .child(lucide_icon(
                                                    "x",
                                                    px(16.0),
                                                    p.muted_foreground,
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h(px(0.0))
                                        .child(Editor::new(&self.preview_editor).h_full()),
                                ),
                        ),
                )
            })
    }
}
