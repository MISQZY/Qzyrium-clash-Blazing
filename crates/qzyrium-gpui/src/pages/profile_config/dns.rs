//! DNS section loading, patch serialization, and rendering for ProfileConfigPageView.

use super::{insert_non_empty_list, ProfileConfigPageView};
use crate::components::form::{
    checkbox_chip, join_json_string_list, multiline_field, parse_optional_u64_field,
    parse_string_list, pill_choice_row, setting_input_row,
};
use crate::components::{render_checkbox_visual, render_switch_visual, surface_card};
use crate::i18n::ActiveI18n;
use crate::theme::QzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, App, Context, Div, InteractiveElement, ParentElement,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::Textarea;
use gpui_component::StyledExt;
use serde_json::{json, Value};

impl ProfileConfigPageView {
    pub(super) fn load_dns_from_kernel(
        &mut self,
        k: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dns = &k["dns"];
        self.dns_override = dns.is_object();
        self.dns_enable = dns["enable"].as_bool().unwrap_or(true);
        self.dns_enhanced_mode = dns["enhanced-mode"]
            .as_str()
            .or_else(|| dns["enhancedMode"].as_str())
            .unwrap_or("fake-ip")
            .to_string();
        self.dns_ipv6 = dns["ipv6"].as_bool().unwrap_or(false);
        self.dns_prefer_h3 = dns["prefer-h3"].as_bool().unwrap_or(false);
        self.dns_use_hosts = dns["use-hosts"].as_bool().unwrap_or(true);
        self.dns_use_system_hosts = dns["use-system-hosts"].as_bool().unwrap_or(true);
        self.dns_respect_rules = dns["respect-rules"].as_bool().unwrap_or(false);
        self.dns_listen_input.update(cx, |i, cx| {
            i.set_value(dns["listen"].as_str().unwrap_or("0.0.0.0:1053"), window, cx);
        });
        self.dns_fakeip_range_input.update(cx, |i, cx| {
            i.set_value(
                dns["fake-ip-range"].as_str().unwrap_or("198.18.0.1/16"),
                window,
                cx,
            );
        });
        self.dns_fakeip_range6_input.update(cx, |i, cx| {
            i.set_value(dns["fake-ip-range6"].as_str().unwrap_or(""), window, cx);
        });
        self.dns_ipv6_timeout_input.update(cx, |i, cx| {
            i.set_value(
                dns["ipv6-timeout"]
                    .as_u64()
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                window,
                cx,
            );
        });
        self.dns_fakeip_filter_mode = dns["fake-ip-filter-mode"]
            .as_str()
            .unwrap_or("blacklist")
            .to_string();
        self.dns_cache_algorithm = dns["cache-algorithm"].as_str().unwrap_or("lru").to_string();
        self.dns_default_ns_input.update(cx, |i, cx| {
            i.set_value(
                join_json_string_list(&dns["default-nameserver"]),
                window,
                cx,
            );
        });
        self.dns_nameserver_input.update(cx, |i, cx| {
            i.set_value(join_json_string_list(&dns["nameserver"]), window, cx);
        });
        self.dns_proxy_server_ns_input.update(cx, |i, cx| {
            i.set_value(
                join_json_string_list(&dns["proxy-server-nameserver"]),
                window,
                cx,
            );
        });
        self.dns_direct_ns_input.update(cx, |i, cx| {
            i.set_value(join_json_string_list(&dns["direct-nameserver"]), window, cx);
        });
        self.dns_fallback_input.update(cx, |i, cx| {
            i.set_value(join_json_string_list(&dns["fallback"]), window, cx);
        });
        self.dns_fakeip_filter_input.update(cx, |i, cx| {
            i.set_value(join_json_string_list(&dns["fake-ip-filter"]), window, cx);
        });
        self.resilient_dns = k["tun"]["resilientDns"].as_bool().unwrap_or(false);
        self.fallback_dns_input.update(cx, |i, cx| {
            i.set_value(join_json_string_list(&k["tun"]["fallbackDns"]), window, cx);
        });
    }

    pub(super) fn is_dns_dirty(&self, k: &Value, cx: &App) -> bool {
        let saved_resilient = k["tun"]["resilientDns"].as_bool().unwrap_or(false);
        if self.resilient_dns != saved_resilient
            || parse_string_list(&self.fallback_dns_input.read(cx).value())
                != parse_string_list(&join_json_string_list(&k["tun"]["fallbackDns"]))
        {
            return true;
        }
        let dns = &k["dns"];
        let saved_override = dns.is_object();
        if self.dns_override != saved_override {
            return true;
        }
        if !self.dns_override {
            return false;
        }
        let saved_enhanced = dns["enhanced-mode"]
            .as_str()
            .or_else(|| dns["enhancedMode"].as_str())
            .unwrap_or("fake-ip");
        let saved_timeout = dns["ipv6-timeout"]
            .as_u64()
            .map(|v| v.to_string())
            .unwrap_or_default();
        self.dns_enable != dns["enable"].as_bool().unwrap_or(true)
            || self.dns_enhanced_mode != saved_enhanced
            || self.dns_ipv6 != dns["ipv6"].as_bool().unwrap_or(false)
            || self.dns_prefer_h3 != dns["prefer-h3"].as_bool().unwrap_or(false)
            || self.dns_use_hosts != dns["use-hosts"].as_bool().unwrap_or(true)
            || self.dns_use_system_hosts != dns["use-system-hosts"].as_bool().unwrap_or(true)
            || self.dns_respect_rules != dns["respect-rules"].as_bool().unwrap_or(false)
            || self.dns_listen_input.read(cx).value().trim()
                != dns["listen"].as_str().unwrap_or("0.0.0.0:1053")
            || self.dns_fakeip_range_input.read(cx).value().trim()
                != dns["fake-ip-range"].as_str().unwrap_or("198.18.0.1/16")
            || self.dns_fakeip_range6_input.read(cx).value().trim()
                != dns["fake-ip-range6"].as_str().unwrap_or("")
            || self.dns_ipv6_timeout_input.read(cx).value().trim() != saved_timeout
            || self.dns_fakeip_filter_mode
                != dns["fake-ip-filter-mode"].as_str().unwrap_or("blacklist")
            || self.dns_cache_algorithm != dns["cache-algorithm"].as_str().unwrap_or("lru")
            || parse_string_list(&self.dns_default_ns_input.read(cx).value())
                != parse_string_list(&join_json_string_list(&dns["default-nameserver"]))
            || parse_string_list(&self.dns_nameserver_input.read(cx).value())
                != parse_string_list(&join_json_string_list(&dns["nameserver"]))
            || parse_string_list(&self.dns_proxy_server_ns_input.read(cx).value())
                != parse_string_list(&join_json_string_list(&dns["proxy-server-nameserver"]))
            || parse_string_list(&self.dns_direct_ns_input.read(cx).value())
                != parse_string_list(&join_json_string_list(&dns["direct-nameserver"]))
            || parse_string_list(&self.dns_fallback_input.read(cx).value())
                != parse_string_list(&join_json_string_list(&dns["fallback"]))
            || parse_string_list(&self.dns_fakeip_filter_input.read(cx).value())
                != parse_string_list(&join_json_string_list(&dns["fake-ip-filter"]))
    }

    pub(super) fn build_dns_patch(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Value> {
        let dns_val = if self.dns_override {
            let field = cx.t("profileconfig", "dnsIpv6Timeout");
            let timeout_val =
                parse_optional_u64_field(&self.dns_ipv6_timeout_input, &field, &self.state, cx)?;
            self.dns_ipv6_timeout_input.update(cx, |i, cx| {
                i.set_value(
                    timeout_val.map(|v| v.to_string()).unwrap_or_default(),
                    window,
                    cx,
                );
            });
            let mut obj = json!({
                "enable": self.dns_enable,
                "enhanced-mode": self.dns_enhanced_mode,
                "listen": self.dns_listen_input.read(cx).value().trim().to_string(),
                "ipv6": self.dns_ipv6,
                "prefer-h3": self.dns_prefer_h3,
                "use-hosts": self.dns_use_hosts,
                "use-system-hosts": self.dns_use_system_hosts,
                "respect-rules": self.dns_respect_rules,
                "fake-ip-range": self.dns_fakeip_range_input.read(cx).value().trim().to_string(),
                "fake-ip-filter-mode": self.dns_fakeip_filter_mode,
                "cache-algorithm": self.dns_cache_algorithm,
            });
            let r6 = self
                .dns_fakeip_range6_input
                .read(cx)
                .value()
                .trim()
                .to_string();
            if !r6.is_empty() {
                obj["fake-ip-range6"] = json!(r6);
            }
            if let Some(t) = timeout_val {
                obj["ipv6-timeout"] = json!(t);
            }
            insert_non_empty_list(
                &mut obj,
                "default-nameserver",
                &self.dns_default_ns_input,
                cx,
            );
            insert_non_empty_list(&mut obj, "nameserver", &self.dns_nameserver_input, cx);
            insert_non_empty_list(
                &mut obj,
                "proxy-server-nameserver",
                &self.dns_proxy_server_ns_input,
                cx,
            );
            insert_non_empty_list(&mut obj, "direct-nameserver", &self.dns_direct_ns_input, cx);
            insert_non_empty_list(&mut obj, "fallback", &self.dns_fallback_input, cx);
            insert_non_empty_list(
                &mut obj,
                "fake-ip-filter",
                &self.dns_fakeip_filter_input,
                cx,
            );
            obj
        } else {
            Value::Null
        };
        let fb_dns = parse_string_list(&self.fallback_dns_input.read(cx).value());
        Some(json!({
            "kernel": {
                "dns": dns_val,
                "tun": {
                    "resilientDns": self.resilient_dns,
                    "fallbackDns": fb_dns
                }
            }
        }))
    }

    pub(super) fn append_dns_section(
        &self,
        col: Stateful<Div>,
        p: &QzyriumPalette,
        override_on: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        col.when(override_on, |col| {
            col.child(self.render_doh_presets_card(p, cx))
        })
        .child(self.render_resilient_dns_card(p, cx))
        .when(self.dns_override, |col| {
            col.child(self.render_dns_override_card(p, cx))
        })
    }

    fn render_doh_presets_card(&self, p: &QzyriumPalette, cx: &Context<Self>) -> Div {
        let p = p.clone();
        let doh_presets: &[(&str, &str, &str)] = &[
            (
                "Cloudflare",
                "https://dns.cloudflare.com/dns-query",
                "1.1.1.1",
            ),
            ("Google", "https://dns.google/dns-query", "8.8.8.8"),
            (
                "AdGuard",
                "https://dns.adguard-dns.com/dns-query",
                "94.140.14.14",
            ),
            ("Quad9", "https://dns.quad9.net/dns-query", "9.9.9.9"),
        ];

        surface_card(&p, 16.0, 10.0)
            .w_full()
            .bg(p.card.opacity(0.88))
            .border_color(p.border.opacity(0.7))
            .child(
                div()
                    .text_xs()
                    .font_semibold()
                    .text_color(p.foreground)
                    .child(cx.t("networksettings", "dohPresets")),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(p.muted_foreground)
                    .child(cx.t("networksettings", "dohPresetsHint")),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.0))
                    .children(doh_presets.iter().map(|(name, url, boot)| {
                        let u = (*url).to_string();
                        let selected =
                            parse_string_list(&self.dns_nameserver_input.read(cx).value())
                                .contains(&u);
                        let b = (*boot).to_string();
                        let p_h = p.clone();
                        div()
                            .id(SharedString::from(format!("doh-preset-{}", *name)))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(8.0))
                            .bg(if selected {
                                p.primary.opacity(0.12)
                            } else {
                                p.background.opacity(0.6)
                            })
                            .border_1()
                            .border_color(if selected {
                                p.primary.opacity(0.55)
                            } else {
                                p.border.opacity(0.7)
                            })
                            .text_xs()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .hover(move |st| {
                                st.border_color(if selected {
                                    p_h.primary.opacity(0.75)
                                } else {
                                    p_h.border
                                })
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.dns_override = true;
                                this.dns_enable = true;
                                let mut cur_ns =
                                    parse_string_list(&this.dns_nameserver_input.read(cx).value());
                                if cur_ns.contains(&u) {
                                    cur_ns.retain(|entry| entry != &u);
                                } else {
                                    cur_ns.push(u.clone());
                                }
                                this.dns_nameserver_input.update(cx, |i, cx| {
                                    i.set_value(cur_ns.join("\n"), window, cx);
                                });
                                let mut cur_boot =
                                    parse_string_list(&this.dns_default_ns_input.read(cx).value());
                                if cur_ns.contains(&u) && !cur_boot.contains(&b) {
                                    cur_boot.push(b.clone());
                                }
                                this.dns_default_ns_input.update(cx, |i, cx| {
                                    i.set_value(cur_boot.join("\n"), window, cx);
                                });
                                cx.notify();
                            }))
                            .child(render_checkbox_visual(selected, &p))
                            .font_medium()
                            .child(*name)
                    })),
            )
    }

    fn render_resilient_dns_card(&self, p: &QzyriumPalette, cx: &Context<Self>) -> Div {
        let p = p.clone();
        let res_dns = self.resilient_dns;

        surface_card(&p, 16.0, 10.0)
            .w_full()
            .bg(p.card.opacity(0.88))
            .border_color(p.border.opacity(0.7))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("networksettings", "resilientDnsFallback")),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(p.muted_foreground)
                                    .child(
                                        cx.t("networksettings", "resilientDnsFallbackDescription"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("pc-resilient-dns")
                            .flex_shrink_0()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.resilient_dns = !this.resilient_dns;
                                cx.notify();
                            }))
                            .child(render_switch_visual(res_dns, &p)),
                    ),
            )
            .when(res_dns, |card| {
                card.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .pt(px(4.0))
                        .child(
                            div()
                                .text_xs()
                                .font_medium()
                                .child(cx.t("networksettings", "fallbackDnsServers")),
                        )
                        .child(
                            div()
                                .font_family(crate::theme::mono_font(cx))
                                .text_xs()
                                .child(Textarea::new(&self.fallback_dns_input).h(px(48.))),
                        ),
                )
            })
    }

    fn render_dns_override_card(&self, p: &QzyriumPalette, cx: &Context<Self>) -> Div {
        let p = p.clone();
        let em = self.dns_enhanced_mode.clone();
        let d_en = self.dns_enable;
        let d_v6 = self.dns_ipv6;
        let d_h3 = self.dns_prefer_h3;
        let d_hosts = self.dns_use_hosts;
        let d_syshosts = self.dns_use_system_hosts;
        let d_rules = self.dns_respect_rules;

        let view_em = cx.entity().clone();
        let view_ffm = cx.entity().clone();
        let view_ca = cx.entity().clone();

        surface_card(&p, 16.0, 12.0)
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(checkbox_chip(
                        &p,
                        "dns-en",
                        cx.t("profileconfig", "dnsEnable"),
                        d_en,
                        cx.listener(|this, _, _, cx| {
                            this.dns_enable = !this.dns_enable;
                            cx.notify();
                        }),
                    ))
                    .child(checkbox_chip(
                        &p,
                        "dns-v6",
                        cx.t("profileconfig", "dnsIpv6"),
                        d_v6,
                        cx.listener(|this, _, _, cx| {
                            this.dns_ipv6 = !this.dns_ipv6;
                            cx.notify();
                        }),
                    ))
                    .child(checkbox_chip(
                        &p,
                        "dns-h3",
                        cx.t("profileconfig", "dnsPreferH3"),
                        d_h3,
                        cx.listener(|this, _, _, cx| {
                            this.dns_prefer_h3 = !this.dns_prefer_h3;
                            cx.notify();
                        }),
                    ))
                    .child(checkbox_chip(
                        &p,
                        "dns-hosts",
                        cx.t("profileconfig", "dnsUseHosts"),
                        d_hosts,
                        cx.listener(|this, _, _, cx| {
                            this.dns_use_hosts = !this.dns_use_hosts;
                            cx.notify();
                        }),
                    ))
                    .child(checkbox_chip(
                        &p,
                        "dns-syshosts",
                        cx.t("profileconfig", "dnsUseSystemHosts"),
                        d_syshosts,
                        cx.listener(|this, _, _, cx| {
                            this.dns_use_system_hosts = !this.dns_use_system_hosts;
                            cx.notify();
                        }),
                    ))
                    .child(checkbox_chip(
                        &p,
                        "dns-rules",
                        cx.t("profileconfig", "dnsRespectRules"),
                        d_rules,
                        cx.listener(|this, _, _, cx| {
                            this.dns_respect_rules = !this.dns_respect_rules;
                            cx.notify();
                        }),
                    )),
            )
            .child(pill_choice_row(
                &p,
                "dns-em",
                cx.t("profileconfig", "dnsEnhancedMode"),
                &em,
                vec![
                    ("fake-ip", "fake-ip".to_string()),
                    ("redir-host", "redir-host".to_string()),
                ],
                move |m, _, cx| {
                    view_em.update(cx, |this, cx| {
                        this.dns_enhanced_mode = m.to_string();
                        cx.notify();
                    });
                },
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        pill_choice_row(
                            &p,
                            "dns-ffm",
                            cx.t("profileconfig", "dnsFakeIpFilterMode"),
                            &self.dns_fakeip_filter_mode,
                            vec![
                                ("blacklist", cx.t("networksettings", "optionBlacklist")),
                                ("whitelist", cx.t("networksettings", "optionWhitelist")),
                            ],
                            move |m, _, cx| {
                                view_ffm.update(cx, |this, cx| {
                                    this.dns_fakeip_filter_mode = m.to_string();
                                    cx.notify();
                                });
                            },
                        )
                        .gap(px(6.0)),
                    )
                    .child(
                        pill_choice_row(
                            &p,
                            "dns-ca",
                            cx.t("profileconfig", "dnsCacheAlgorithm"),
                            &self.dns_cache_algorithm,
                            vec![("lru", "LRU".to_string()), ("arc", "ARC".to_string())],
                            move |a, _, cx| {
                                view_ca.update(cx, |this, cx| {
                                    this.dns_cache_algorithm = a.to_string();
                                    cx.notify();
                                });
                            },
                        )
                        .gap(px(6.0)),
                    ),
            )
            .child(setting_input_row(
                &p,
                cx.t("profileconfig", "dnsListen"),
                String::new(),
                &self.dns_listen_input,
                240.0,
            ))
            .child(setting_input_row(
                &p,
                cx.t("profileconfig", "dnsIpv6Timeout"),
                String::new(),
                &self.dns_ipv6_timeout_input,
                220.0,
            ))
            .child(setting_input_row(
                &p,
                cx.t("profileconfig", "dnsFakeIpRange"),
                String::new(),
                &self.dns_fakeip_range_input,
                240.0,
            ))
            .child(setting_input_row(
                &p,
                cx.t("profileconfig", "dnsFakeIpRange6"),
                String::new(),
                &self.dns_fakeip_range6_input,
                240.0,
            ))
            .child(multiline_field(
                &p,
                cx.t("profileconfig", "dnsDefaultNameserver"),
                String::new(),
                &self.dns_default_ns_input,
                3,
            ))
            .child(multiline_field(
                &p,
                cx.t("profileconfig", "dnsNameserver"),
                String::new(),
                &self.dns_nameserver_input,
                3,
            ))
            .child(multiline_field(
                &p,
                cx.t("profileconfig", "dnsProxyServerNameserver"),
                String::new(),
                &self.dns_proxy_server_ns_input,
                2,
            ))
            .child(multiline_field(
                &p,
                cx.t("profileconfig", "dnsDirectNameserver"),
                String::new(),
                &self.dns_direct_ns_input,
                2,
            ))
            .child(multiline_field(
                &p,
                cx.t("profileconfig", "dnsFallback"),
                String::new(),
                &self.dns_fallback_input,
                3,
            ))
            .child(multiline_field(
                &p,
                cx.t("profileconfig", "dnsFakeIpFilter"),
                String::new(),
                &self.dns_fakeip_filter_input,
                3,
            ))
    }
}
