//! DNS section loading, patch serialization, and rendering for ProfileConfigPageView.

use super::ProfileConfigPageView;
use crate::components::form::{
    accent_chip, field_block, join_json_string_list, multiline_field, parse_string_list,
};
use crate::components::render_switch_visual;
use crate::i18n::ActiveI18n;
use crate::theme::QzyriumPalette;
use gpui::{
    Context, Div, InteractiveElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::input::Textarea;
use serde_json::{Value, json};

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
        self.dns_cache_algorithm = dns["cache-algorithm"]
            .as_str()
            .unwrap_or("lru")
            .to_string();
        self.dns_default_ns_input.update(cx, |i, cx| {
            i.set_value(join_json_string_list(&dns["default-nameserver"]), window, cx);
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

    pub(super) fn build_dns_patch(&self, cx: &Context<Self>) -> Value {
        let dns_val = if self.dns_override {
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
            let r6 = self.dns_fakeip_range6_input.read(cx).value().trim().to_string();
            if !r6.is_empty() {
                obj["fake-ip-range6"] = json!(r6);
            }
            if let Ok(t) = self.dns_ipv6_timeout_input.read(cx).value().trim().parse::<u64>() {
                obj["ipv6-timeout"] = json!(t);
            }
            let def_ns = parse_string_list(&self.dns_default_ns_input.read(cx).value());
            if !def_ns.is_empty() {
                obj["default-nameserver"] = json!(def_ns);
            }
            let ns = parse_string_list(&self.dns_nameserver_input.read(cx).value());
            if !ns.is_empty() {
                obj["nameserver"] = json!(ns);
            }
            let ps_ns = parse_string_list(&self.dns_proxy_server_ns_input.read(cx).value());
            if !ps_ns.is_empty() {
                obj["proxy-server-nameserver"] = json!(ps_ns);
            }
            let dir_ns = parse_string_list(&self.dns_direct_ns_input.read(cx).value());
            if !dir_ns.is_empty() {
                obj["direct-nameserver"] = json!(dir_ns);
            }
            let fb = parse_string_list(&self.dns_fallback_input.read(cx).value());
            if !fb.is_empty() {
                obj["fallback"] = json!(fb);
            }
            let fip = parse_string_list(&self.dns_fakeip_filter_input.read(cx).value());
            if !fip.is_empty() {
                obj["fake-ip-filter"] = json!(fip);
            }
            obj
        } else {
            Value::Null
        };
        let fb_dns = parse_string_list(&self.fallback_dns_input.read(cx).value());
        json!({
            "kernel": {
                "dns": dns_val,
                "tun": {
                    "resilientDns": self.resilient_dns,
                    "fallbackDns": fb_dns
                }
            }
        })
    }

    pub(super) fn append_dns_section(
        &self,
        col: Stateful<Div>,
        p: &QzyriumPalette,
        override_on: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = p.clone();
        let doh_presets: &[(&str, &str, &str)] = &[
            ("Cloudflare", "https://dns.cloudflare.com/dns-query", "1.1.1.1"),
            ("Google", "https://dns.google/dns-query", "8.8.8.8"),
            ("AdGuard", "https://dns.adguard-dns.com/dns-query", "94.140.14.14"),
            ("Quad9", "https://dns.quad9.net/dns-query", "9.9.9.9"),
        ];
        let em = self.dns_enhanced_mode.clone();
        let res_dns = self.resilient_dns;

        col
            // DoH Presets Card
            .when(override_on, |col| {
                col.child(
                    div()
                        .flex_shrink_0()
                        .p(px(16.0))
                        .rounded(px(12.0))
                        .bg(p.card.opacity(0.88))
                        .border_1()
                        .border_color(p.border.opacity(0.7))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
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
                                    let selected = parse_string_list(
                                        &self.dns_nameserver_input.read(cx).value(),
                                    )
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
                                        .bg(p.background.opacity(0.6))
                                        .border_1()
                                        .border_color(p.border.opacity(0.7))
                                        .text_xs()
                                        .text_color(p.foreground)
                                        .cursor_pointer()
                                        .hover(move |st| st.border_color(p_h.border))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.dns_override = true;
                                            this.dns_enable = true;
                                            let mut cur_ns = parse_string_list(
                                                &this.dns_nameserver_input.read(cx).value(),
                                            );
                                            if cur_ns.contains(&u) {
                                                cur_ns.retain(|entry| entry != &u);
                                            } else {
                                                cur_ns.push(u.clone());
                                            }
                                            this.dns_nameserver_input.update(cx, |i, cx| {
                                                i.set_value(cur_ns.join("\n"), window, cx);
                                            });
                                            let mut cur_boot = parse_string_list(
                                                &this.dns_default_ns_input.read(cx).value(),
                                            );
                                            if cur_ns.contains(&u) && !cur_boot.contains(&b) {
                                                cur_boot.push(b.clone());
                                            }
                                            this.dns_default_ns_input.update(cx, |i, cx| {
                                                i.set_value(cur_boot.join("\n"), window, cx);
                                            });
                                            this.dirty = true;
                                            cx.notify();
                                        }))
                                        .child(render_switch_visual(selected, &p))
                                        .font_medium()
                                        .child(*name)
                                })),
                        ),
                )
            })
            // Resilient DNS Fallback Card
            .child(
                div()
                    .flex_shrink_0()
                    .p(px(16.0))
                    .rounded(px(12.0))
                    .bg(p.card.opacity(0.88))
                    .border_1()
                    .border_color(p.border.opacity(0.7))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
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
                                            .child(cx.t(
                                                "networksettings",
                                                "resilientDnsFallbackDescription",
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .id("pc-resilient-dns")
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.resilient_dns = !this.resilient_dns;
                                        this.dirty = true;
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
                                        .font_family("Consolas")
                                        .text_xs()
                                        .child(Textarea::new(&self.fallback_dns_input).h(px(48.))),
                                ),
                        )
                    }),
            )
            // DNS Override Fields
            .when(self.dns_override, |col| {
                let d_en = self.dns_enable;
                let d_v6 = self.dns_ipv6;
                let d_h3 = self.dns_prefer_h3;
                let d_hosts = self.dns_use_hosts;
                let d_syshosts = self.dns_use_system_hosts;
                let d_rules = self.dns_respect_rules;

                col.child(
                    div()
                        .flex_shrink_0()
                        .p(px(16.0))
                        .rounded(px(12.0))
                        .bg(p.card)
                        .border_1()
                        .border_color(p.border)
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(8.0))
                                .child(accent_chip(
                                    &p,
                                    "dns-en",
                                    cx.t("profileconfig", "dnsEnable"),
                                    d_en,
                                    cx.listener(|this, _, _, cx| {
                                        this.dns_enable = !this.dns_enable;
                                        this.dirty = true;
                                        cx.notify();
                                    }),
                                ))
                                .child(accent_chip(
                                    &p,
                                    "dns-v6",
                                    cx.t("profileconfig", "dnsIpv6"),
                                    d_v6,
                                    cx.listener(|this, _, _, cx| {
                                        this.dns_ipv6 = !this.dns_ipv6;
                                        this.dirty = true;
                                        cx.notify();
                                    }),
                                ))
                                .child(accent_chip(
                                    &p,
                                    "dns-h3",
                                    cx.t("profileconfig", "dnsPreferH3"),
                                    d_h3,
                                    cx.listener(|this, _, _, cx| {
                                        this.dns_prefer_h3 = !this.dns_prefer_h3;
                                        this.dirty = true;
                                        cx.notify();
                                    }),
                                ))
                                .child(accent_chip(
                                    &p,
                                    "dns-hosts",
                                    cx.t("profileconfig", "dnsUseHosts"),
                                    d_hosts,
                                    cx.listener(|this, _, _, cx| {
                                        this.dns_use_hosts = !this.dns_use_hosts;
                                        this.dirty = true;
                                        cx.notify();
                                    }),
                                ))
                                .child(accent_chip(
                                    &p,
                                    "dns-syshosts",
                                    cx.t("profileconfig", "dnsUseSystemHosts"),
                                    d_syshosts,
                                    cx.listener(|this, _, _, cx| {
                                        this.dns_use_system_hosts = !this.dns_use_system_hosts;
                                        this.dirty = true;
                                        cx.notify();
                                    }),
                                ))
                                .child(accent_chip(
                                    &p,
                                    "dns-rules",
                                    cx.t("profileconfig", "dnsRespectRules"),
                                    d_rules,
                                    cx.listener(|this, _, _, cx| {
                                        this.dns_respect_rules = !this.dns_respect_rules;
                                        this.dirty = true;
                                        cx.notify();
                                    }),
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(format!(
                                            "{}:",
                                            cx.t("profileconfig", "dnsEnhancedMode")
                                        )),
                                )
                                .children(["fake-ip", "redir-host"].iter().map(|m| {
                                    let active = em == *m;
                                    let m_s = (*m).to_string();
                                    div()
                                        .id(SharedString::from(format!("dns-em-{}", *m)))
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(if active { p.primary } else { p.muted })
                                        .text_xs()
                                        .text_color(if active {
                                            p.primary_foreground
                                        } else {
                                            p.foreground
                                        })
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.dns_enhanced_mode = m_s.clone();
                                            this.dirty = true;
                                            cx.notify();
                                        }))
                                        .child(*m)
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(14.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.muted_foreground)
                                                .child(format!(
                                                    "{}:",
                                                    cx.t("profileconfig", "dnsFakeIpFilterMode")
                                                )),
                                        )
                                        .children(["blacklist", "whitelist"].iter().map(|m| {
                                            let active = self.dns_fakeip_filter_mode == *m;
                                            let m_s = (*m).to_string();
                                            let lbl = if *m == "blacklist" {
                                                cx.t("networksettings", "optionBlacklist")
                                            } else {
                                                cx.t("networksettings", "optionWhitelist")
                                            };
                                            div()
                                                .id(SharedString::from(format!("dns-ffm-{}", *m)))
                                                .px(px(10.0))
                                                .py(px(5.0))
                                                .rounded(px(6.0))
                                                .bg(if active { p.primary } else { p.muted })
                                                .text_xs()
                                                .text_color(if active {
                                                    p.primary_foreground
                                                } else {
                                                    p.foreground
                                                })
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.dns_fakeip_filter_mode = m_s.clone();
                                                    this.dirty = true;
                                                    cx.notify();
                                                }))
                                                .child(lbl)
                                        })),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.muted_foreground)
                                                .child(format!(
                                                    "{}:",
                                                    cx.t("profileconfig", "dnsCacheAlgorithm")
                                                )),
                                        )
                                        .children(["lru", "arc"].iter().map(|a| {
                                            let active = self.dns_cache_algorithm == *a;
                                            let a_s = (*a).to_string();
                                            div()
                                                .id(SharedString::from(format!("dns-ca-{}", *a)))
                                                .px(px(10.0))
                                                .py(px(5.0))
                                                .rounded(px(6.0))
                                                .bg(if active { p.primary } else { p.muted })
                                                .text_xs()
                                                .text_color(if active {
                                                    p.primary_foreground
                                                } else {
                                                    p.foreground
                                                })
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.dns_cache_algorithm = a_s.clone();
                                                    this.dirty = true;
                                                    cx.notify();
                                                }))
                                                .child(a.to_ascii_uppercase())
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(10.0))
                                .child(div().flex_1().min_w(px(180.0)).child(field_block(
                                    &p,
                                    cx.t("profileconfig", "dnsListen"),
                                    &self.dns_listen_input,
                                )))
                                .child(div().w(px(150.0)).child(field_block(
                                    &p,
                                    cx.t("profileconfig", "dnsIpv6Timeout"),
                                    &self.dns_ipv6_timeout_input,
                                ))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(10.0))
                                .child(div().flex_1().min_w(px(180.0)).child(field_block(
                                    &p,
                                    cx.t("profileconfig", "dnsFakeIpRange"),
                                    &self.dns_fakeip_range_input,
                                )))
                                .child(div().flex_1().min_w(px(180.0)).child(field_block(
                                    &p,
                                    cx.t("profileconfig", "dnsFakeIpRange6"),
                                    &self.dns_fakeip_range6_input,
                                ))),
                        )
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
                        )),
                )
            })
    }
}
