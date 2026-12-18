//! Dedicated ProfileConfigPage ported 1-to-1 from `QzyriumVPN/src/renderer/src/pages/ProfileConfigPage.tsx`.
//! Handles `NavTab::Dns`, `NavTab::Sniffer`, and `NavTab::Resources` with:
//! - Back to Settings header + per-section override switch (`null` = inherit vs object = override)
//! - DNS: DoH Presets (Cloudflare, Google, AdGuard, Quad9), Resilient DNS Fallback, and full Mihomo DNS fields
//! - Sniffer: full Mihomo Sniffer fields
//! - Resources: geodata-mode/loader/auto-update + manual Country.mmdb & geosite.dat updates
//! - Floating SaveBar (Discard + Save & Reload Core).

use crate::components::{lucide_icon, render_switch_visual};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, NavTab};
use crate::components::page_spacing;
use crate::components::form::multiline_field;
use super::settings::subpage_header;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::scroll::ScrollableElement as _;
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SaveStatus { Idle, Saving, Saved, Failed }

pub struct ProfileConfigPageView {
    status: SaveStatus,
    save_generation: u64,
    state: Entity<AppState>,
    loaded_tab: Option<NavTab>,
    dirty: bool,
    // DNS draft
    dns_override: bool,
    dns_enable: bool,
    dns_enhanced_mode: String,
    dns_ipv6: bool,
    dns_prefer_h3: bool,
    dns_use_hosts: bool,
    dns_use_system_hosts: bool,
    dns_respect_rules: bool,
    dns_listen_input: Entity<InputState>,
    dns_fakeip_range_input: Entity<InputState>,
    dns_fakeip_range6_input: Entity<InputState>,
    dns_ipv6_timeout_input: Entity<InputState>,
    dns_fakeip_filter_mode: String,
    dns_cache_algorithm: String,
    dns_default_ns_input: Entity<TextareaState>,
    dns_nameserver_input: Entity<TextareaState>,
    dns_proxy_server_ns_input: Entity<TextareaState>,
    dns_direct_ns_input: Entity<TextareaState>,
    dns_fallback_input: Entity<TextareaState>,
    dns_fakeip_filter_input: Entity<TextareaState>,
    resilient_dns: bool,
    fallback_dns_input: Entity<TextareaState>,
    // Sniffer draft
    sniffer_override: bool,
    sniffer_enable: bool,
    sniffer_parse_pure_ip: bool,
    sniffer_override_dest: bool,
    sniffer_force_dns_mapping: bool,
    sniffer_force_domain_input: Entity<TextareaState>,
    sniffer_skip_domain_input: Entity<TextareaState>,
    sniffer_skip_src_input: Entity<TextareaState>,
    sniffer_skip_dst_input: Entity<TextareaState>,
    // Resources draft
    res_override: bool,
    res_geodata_mode: bool,
    res_geodata_loader: String,
    res_geo_auto_update: bool,
    res_geo_interval_input: Entity<InputState>,
    res_store_selected: bool,
    res_store_fake_ip: bool,
    res_geox_mmdb_input: Entity<InputState>,
    res_geox_geoip_input: Entity<InputState>,
    res_geox_geosite_input: Entity<InputState>,
    _subs: Vec<Subscription>,
    initial_text: Vec<String>,
}

impl ProfileConfigPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sub = cx.observe(&state, |_, _, cx| cx.notify());
        let mut page = Self {
            state,
            loaded_tab: None,
            dirty: false,
            status: SaveStatus::Idle,
            save_generation: 0,
            dns_override: false,
            dns_enable: true,
            dns_enhanced_mode: "fake-ip".into(),
            dns_ipv6: false,
            dns_prefer_h3: false,
            dns_use_hosts: true,
            dns_use_system_hosts: true,
            dns_respect_rules: false,
            dns_listen_input: cx.new(|cx| InputState::new(window, cx).placeholder("0.0.0.0:1053")),
            dns_fakeip_range_input: cx.new(|cx| InputState::new(window, cx).placeholder("198.18.0.1/16")),
            dns_fakeip_range6_input: cx.new(|cx| InputState::new(window, cx).placeholder("fc00::/18")),
            dns_ipv6_timeout_input: cx.new(|cx| InputState::new(window, cx).placeholder("300")),
            dns_fakeip_filter_mode: "blacklist".into(),
            dns_cache_algorithm: "lru".into(),
            dns_default_ns_input: cx.new(|cx| TextareaState::new(window, cx).placeholder("1.1.1.1\n8.8.8.8")),
            dns_nameserver_input: cx.new(|cx| {
                TextareaState::new(window, cx).placeholder("https://dns.cloudflare.com/dns-query\nhttps://dns.google/dns-query")
            }),
            dns_proxy_server_ns_input: cx.new(|cx| TextareaState::new(window, cx).placeholder("https://dns.cloudflare.com/dns-query")),
            dns_direct_ns_input: cx.new(|cx| TextareaState::new(window, cx).placeholder("system")),
            dns_fallback_input: cx.new(|cx| TextareaState::new(window, cx).placeholder("https://dns.quad9.net/dns-query")),
            dns_fakeip_filter_input: cx.new(|cx| TextareaState::new(window, cx).placeholder("*.lan\n+.local")),
            resilient_dns: false,
            fallback_dns_input: cx.new(|cx| TextareaState::new(window, cx).placeholder("77.88.8.8")),
            sniffer_override: false,
            sniffer_enable: true,
            sniffer_parse_pure_ip: true,
            sniffer_override_dest: true,
            sniffer_force_dns_mapping: true,
            sniffer_force_domain_input: cx.new(|cx| TextareaState::new(window, cx).placeholder("+.v2ex.com")),
            sniffer_skip_domain_input: cx.new(|cx| TextareaState::new(window, cx).placeholder("Mijia Cloud")),
            sniffer_skip_src_input: cx.new(|cx| TextareaState::new(window, cx).placeholder("192.168.1.0/24")),
            sniffer_skip_dst_input: cx.new(|cx| TextareaState::new(window, cx).placeholder("192.168.0.0/16")),
            res_override: false,
            res_geodata_mode: true,
            res_geodata_loader: "memconservative".into(),
            res_geo_auto_update: true,
            res_geo_interval_input: cx.new(|cx| InputState::new(window, cx).placeholder("24")),
            res_store_selected: true,
            res_store_fake_ip: true,
            res_geox_mmdb_input: cx.new(|cx| InputState::new(window, cx).placeholder("https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb")),
            res_geox_geoip_input: cx.new(|cx| InputState::new(window, cx).placeholder("https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geoip.dat")),
            res_geox_geosite_input: cx.new(|cx| InputState::new(window, cx).placeholder("https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geosite.dat")),
            _subs: vec![sub],
            initial_text: Vec::new(),
        };
        for input in page.inputs() {
            page._subs.push(cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }));
        }
        for input in page.lists() {
            page._subs.push(cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }));
        }
        page
    }

    fn inputs(&self) -> [Entity<InputState>; 8] {
        [
            self.dns_listen_input.clone(),
            self.dns_fakeip_range_input.clone(),
            self.dns_fakeip_range6_input.clone(),
            self.dns_ipv6_timeout_input.clone(),
            self.res_geo_interval_input.clone(),
            self.res_geox_mmdb_input.clone(),
            self.res_geox_geoip_input.clone(),
            self.res_geox_geosite_input.clone(),
        ]
    }

    fn lists(&self) -> [Entity<TextareaState>; 11] {
        [
            self.dns_default_ns_input.clone(),
            self.dns_nameserver_input.clone(),
            self.dns_proxy_server_ns_input.clone(),
            self.dns_direct_ns_input.clone(),
            self.dns_fallback_input.clone(),
            self.dns_fakeip_filter_input.clone(),
            self.fallback_dns_input.clone(),
            self.sniffer_force_domain_input.clone(),
            self.sniffer_skip_domain_input.clone(),
            self.sniffer_skip_src_input.clone(),
            self.sniffer_skip_dst_input.clone(),
        ]
    }

    fn text_values(&self, cx: &App) -> Vec<String> {
        self.inputs().iter().map(|input| input.read(cx).value().to_string())
            .chain(self.lists().iter().map(|input| input.read(cx).value().to_string())).collect()
    }

    fn load_from_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.status = SaveStatus::Idle;
        self.save_generation += 1;
        let s = self.state.read(cx).settings.clone();
        let k = &s["kernel"];

        // DNS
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
            i.set_value(dns["fake-ip-range"].as_str().unwrap_or("198.18.0.1/16"), window, cx);
        });
        self.dns_fakeip_range6_input.update(cx, |i, cx| {
            i.set_value(dns["fake-ip-range6"].as_str().unwrap_or(""), window, cx);
        });
        self.dns_ipv6_timeout_input.update(cx, |i, cx| {
            i.set_value(dns["ipv6-timeout"].as_u64().map(|v| v.to_string()).unwrap_or_default(), window, cx);
        });
        self.dns_fakeip_filter_mode = dns["fake-ip-filter-mode"].as_str().unwrap_or("blacklist").to_string();
        self.dns_cache_algorithm = dns["cache-algorithm"].as_str().unwrap_or("lru").to_string();
        self.dns_default_ns_input.update(cx, |i, cx| {
            i.set_value(join_str_arr(&dns["default-nameserver"]), window, cx);
        });
        self.dns_nameserver_input.update(cx, |i, cx| {
            i.set_value(join_str_arr(&dns["nameserver"]), window, cx);
        });
        self.dns_proxy_server_ns_input.update(cx, |i, cx| {
            i.set_value(join_str_arr(&dns["proxy-server-nameserver"]), window, cx);
        });
        self.dns_direct_ns_input.update(cx, |i, cx| {
            i.set_value(join_str_arr(&dns["direct-nameserver"]), window, cx);
        });
        self.dns_fallback_input.update(cx, |i, cx| {
            i.set_value(join_str_arr(&dns["fallback"]), window, cx);
        });
        self.dns_fakeip_filter_input.update(cx, |i, cx| {
            i.set_value(join_str_arr(&dns["fake-ip-filter"]), window, cx);
        });
        self.resilient_dns = k["tun"]["resilientDns"].as_bool().unwrap_or(false);
        self.fallback_dns_input.update(cx, |i, cx| {
            i.set_value(join_str_arr(&k["tun"]["fallbackDns"]), window, cx);
        });

        // Sniffer
        let sn = &k["sniffer"];
        self.sniffer_override = sn.is_object();
        self.sniffer_enable = sn["enable"].as_bool().unwrap_or(true);
        self.sniffer_parse_pure_ip = sn["parse-pure-ip"].as_bool().unwrap_or(true);
        self.sniffer_override_dest = sn["override-destination"].as_bool().unwrap_or(true);
        self.sniffer_force_dns_mapping = sn["force-dns-mapping"].as_bool().unwrap_or(true);
        self.sniffer_force_domain_input.update(cx, |i, cx| {
            i.set_value(join_str_arr(&sn["force-domain"]), window, cx);
        });
        self.sniffer_skip_domain_input.update(cx, |i, cx| {
            i.set_value(join_str_arr(&sn["skip-domain"]), window, cx);
        });
        self.sniffer_skip_src_input.update(cx, |i, cx| {
            i.set_value(join_str_arr(&sn["skip-src-address"]), window, cx);
        });
        self.sniffer_skip_dst_input.update(cx, |i, cx| {
            i.set_value(join_str_arr(&sn["skip-dst-address"]), window, cx);
        });

        // Resources
        let res = &k["resources"];
        self.res_override = res.is_object();
        self.res_geodata_mode = res["geodata-mode"].as_bool().unwrap_or(true);
        self.res_geodata_loader = res["geodata-loader"]
            .as_str()
            .unwrap_or("memconservative")
            .to_string();
        self.res_geo_auto_update = res["geo-auto-update"].as_bool().unwrap_or(true);
        self.res_geo_interval_input.update(cx, |i, cx| {
            i.set_value(
                res["geo-update-interval"].as_u64().unwrap_or(24).to_string(),
                window,
                cx,
            );
        });
        self.res_store_selected = res["profile"]["store-selected"].as_bool().unwrap_or(true);
        self.res_store_fake_ip = res["profile"]["store-fake-ip"].as_bool().unwrap_or(true);
        self.res_geox_mmdb_input.update(cx, |i, cx| {
            i.set_value(res["geox-url"]["mmdb"].as_str().unwrap_or(""), window, cx);
        });
        self.res_geox_geoip_input.update(cx, |i, cx| {
            i.set_value(res["geox-url"]["geoip"].as_str().unwrap_or(""), window, cx);
        });
        self.res_geox_geosite_input.update(cx, |i, cx| {
            i.set_value(res["geox-url"]["geosite"].as_str().unwrap_or(""), window, cx);
        });

        self.initial_text = self.text_values(cx);
        self.dirty = false;
    }

    fn save_current_tab(&mut self, tab: NavTab, cx: &mut Context<Self>) {
        if self.status == SaveStatus::Saving { return; }
        let mut patch = match tab {
            NavTab::Dns => {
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
                    let def_ns = split_csv(&self.dns_default_ns_input.read(cx).value());
                    if !def_ns.is_empty() {
                        obj["default-nameserver"] = json!(def_ns);
                    }
                    let ns = split_csv(&self.dns_nameserver_input.read(cx).value());
                    if !ns.is_empty() {
                        obj["nameserver"] = json!(ns);
                    }
                    let ps_ns = split_csv(&self.dns_proxy_server_ns_input.read(cx).value());
                    if !ps_ns.is_empty() {
                        obj["proxy-server-nameserver"] = json!(ps_ns);
                    }
                    let dir_ns = split_csv(&self.dns_direct_ns_input.read(cx).value());
                    if !dir_ns.is_empty() {
                        obj["direct-nameserver"] = json!(dir_ns);
                    }
                    let fb = split_csv(&self.dns_fallback_input.read(cx).value());
                    if !fb.is_empty() {
                        obj["fallback"] = json!(fb);
                    }
                    let fip = split_csv(&self.dns_fakeip_filter_input.read(cx).value());
                    if !fip.is_empty() {
                        obj["fake-ip-filter"] = json!(fip);
                    }
                    obj
                } else {
                    Value::Null
                };
                let fb_dns = split_csv(&self.fallback_dns_input.read(cx).value());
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
            NavTab::Sniffer => {
                let sn_val = if self.sniffer_override {
                    let mut obj = json!({
                        "enable": self.sniffer_enable,
                        "parse-pure-ip": self.sniffer_parse_pure_ip,
                        "override-destination": self.sniffer_override_dest,
                        "force-dns-mapping": self.sniffer_force_dns_mapping,
                    });
                    let fd = split_csv(&self.sniffer_force_domain_input.read(cx).value());
                    if !fd.is_empty() {
                        obj["force-domain"] = json!(fd);
                    }
                    let sd = split_csv(&self.sniffer_skip_domain_input.read(cx).value());
                    if !sd.is_empty() {
                        obj["skip-domain"] = json!(sd);
                    }
                    let ss = split_csv(&self.sniffer_skip_src_input.read(cx).value());
                    if !ss.is_empty() {
                        obj["skip-src-address"] = json!(ss);
                    }
                    let sd2 = split_csv(&self.sniffer_skip_dst_input.read(cx).value());
                    if !sd2.is_empty() {
                        obj["skip-dst-address"] = json!(sd2);
                    }
                    obj
                } else {
                    Value::Null
                };
                json!({ "kernel": { "sniffer": sn_val } })
            }
            _ => {
                let res_val = if self.res_override {
                    let iv = self
                        .res_geo_interval_input
                        .read(cx)
                        .value()
                        .trim()
                        .parse::<u64>()
                        .unwrap_or(24)
                        .clamp(1, 720);
                    let mut obj = json!({
                        "geodata-mode": self.res_geodata_mode,
                        "geodata-loader": self.res_geodata_loader,
                        "geo-auto-update": self.res_geo_auto_update,
                        "geo-update-interval": iv,
                        "profile": {
                            "store-selected": self.res_store_selected,
                            "store-fake-ip": self.res_store_fake_ip,
                        },
                    });
                    let mut geox = serde_json::Map::new();
                    let mmdb = self.res_geox_mmdb_input.read(cx).value().trim().to_string();
                    let geoip = self.res_geox_geoip_input.read(cx).value().trim().to_string();
                    let geosite = self.res_geox_geosite_input.read(cx).value().trim().to_string();
                    if !mmdb.is_empty() { geox.insert("mmdb".into(), json!(mmdb)); }
                    if !geoip.is_empty() { geox.insert("geoip".into(), json!(geoip)); }
                    if !geosite.is_empty() { geox.insert("geosite".into(), json!(geosite)); }
                    if !geox.is_empty() {
                        obj["geox-url"] = Value::Object(geox);
                    }
                    obj
                } else {
                    Value::Null
                };
                json!({ "kernel": { "resources": res_val } })
            }
        };

        // The settings store replaces these objects wholesale. Keep keys managed by
        // other editors, but allow a user to explicitly clear a list in this form.
        let section = tab.id();
        if let Some(fields) = patch["kernel"][section].as_object_mut() {
            if let Some(existing) = self.state.read(cx).settings["kernel"][section].as_object() {
                let editable_lists: &[&str] = match tab {
                    NavTab::Dns => &[
                        "default-nameserver",
                        "nameserver",
                        "proxy-server-nameserver",
                        "direct-nameserver",
                        "fallback",
                        "fake-ip-filter",
                        "fake-ip-range6",
                        "ipv6-timeout",
                    ],
                    NavTab::Sniffer => &[
                        "force-domain",
                        "skip-domain",
                        "skip-src-address",
                        "skip-dst-address",
                    ],
                    _ => &["geox-url"],
                };
                for (key, value) in existing {
                    if !editable_lists.contains(&key.as_str()) && !fields.contains_key(key) {
                        fields.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        let submitted = self.text_values(cx);
        self.dirty = false;
        self.status = SaveStatus::Saving;
        self.save_generation += 1;
        let generation = self.save_generation;
        let page = cx.weak_entity();
        self.state.update(cx, |s, cx| {
            s.save_settings_patch_then(patch, cx, move |saved, s, cx| {
                if saved { s.reload_core_if_running(cx); }
                let _ = page.update(cx, |this, cx| {
                    if this.save_generation != generation { return; }
                    if saved {
                        // Only the submitted fields are clean. Keep edits made during the write.
                        this.initial_text = submitted;
                        this.status = SaveStatus::Saved;
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(std::time::Duration::from_millis(1200)).await;
                            let _ = this.update(cx, |page, cx| {
                                if page.save_generation == generation {
                                    page.status = SaveStatus::Idle;
                                    cx.notify();
                                }
                            });
                        }).detach();
                    } else {
                        this.dirty = true;
                        this.status = SaveStatus::Failed;
                    }
                    cx.notify();
                });
            });
        });
        cx.notify();
    }
}

impl Render for ProfileConfigPageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (padding, gap) = page_spacing(window);
        let p = cx.palette().clone();
        let tab = self.state.read(cx).active_tab;
        if self.loaded_tab != Some(tab) {
            self.loaded_tab = Some(tab);
            self.load_from_settings(window, cx);
        }

        let title = cx.t("common", tab.id());
        let override_on = match tab {
            NavTab::Dns => self.dns_override,
            NavTab::Sniffer => self.sniffer_override,
            _ => self.res_override,
        };
        let dirty = self.dirty || self.text_values(cx) != self.initial_text;
        let st_back = self.state.clone();
        let st_geoip = self.state.clone();
        let st_geosite = self.state.clone();

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .p(padding)
            .gap(gap)
            .child(subpage_header(&p, title.clone(), cx.t("networksettings", "backToSettings"), move |cx| {
                st_back.update(cx, |s, cx| s.set_tab(NavTab::Settings, cx));
            }))
            // Scrollable section body with visual scrollbar and large-screen centered max-width
            .child(
                div()
                    .id("pc-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .when_some(crate::components::page_content_max_width(window), |c, mw| {
                        c.w_full().max_w(mw).mx_auto()
                    })
                    // Override toggle banner (allows enabling OR disabling section override)
                    .child(
                        div()
                            .flex_shrink_0()
                            .p(px(14.0))
                            .rounded(px(10.0))
                            .bg(p.muted.opacity(0.78))
                            .border_1()
                            .border_color(p.border)
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .when(!override_on, |el| {
                                el.child(cx.t("networksettings", "subscriptionSettingsHint"))
                            })
                            .child(
                                div()
                                    .when(!override_on, |el| el.mt(px(8.)))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id("pc-toggle-override")
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                match tab {
                                                    NavTab::Dns => this.dns_override = !this.dns_override,
                                                    NavTab::Sniffer => this.sniffer_override = !this.sniffer_override,
                                                    _ => this.res_override = !this.res_override,
                                                }
                                                this.dirty = true;
                                                cx.notify();
                                            }))
                                            .child(render_switch_visual(override_on, &p)),
                                    )
                                    .child(
                                        div()
                                            .text_color(p.foreground)
                                            .font_medium()
                                            .child(cx.t_args("networksettings", "overrideSection", &[("name", &title)])),
                                    ),
                            ),
                    )
                    // DNS Section
                    .when(tab == NavTab::Dns, |col| {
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
                            .when(override_on, |col| col.child(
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
                                                let selected = split_csv(&self.dns_nameserver_input.read(cx).value()).contains(&u);
                                                let b = (*boot).to_string();
                                                div()
                                                    .id(SharedString::from(format!("doh-preset-{}", *name)))
                                                    .flex().items_center().gap(px(8.0)).px(px(10.0))
                                                    .py(px(6.0))
                                                    .rounded(px(8.0))
                                                    .bg(p.background.opacity(0.6))
                                                    .border_1()
                                                    .border_color(p.border.opacity(0.7))
                                                    .text_xs()
                                                    .text_color(p.foreground)
                                                    .cursor_pointer()
                                                    .hover(move |st| st.border_color(p.border))
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.dns_override = true;
                                                        this.dns_enable = true;
                                                        let mut cur_ns = split_csv(&this.dns_nameserver_input.read(cx).value());
                                                        if cur_ns.contains(&u) {
                                                            cur_ns.retain(|entry| entry != &u);
                                                        } else {
                                                            cur_ns.push(u.clone());
                                                        }
                                                        this.dns_nameserver_input.update(cx, |i, cx| {
                                                            i.set_value(cur_ns.join("\n"), window, cx);
                                                        });
                                                        let mut cur_boot = split_csv(&this.dns_default_ns_input.read(cx).value());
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
                                                    .font_medium().child(*name)
                                            })),
                                    ),
                            ))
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
                                                            .child(cx.t("networksettings", "resilientDnsFallbackDescription")),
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
                                    .when(res_dns, |card| card.child(
                                        div().flex().flex_col().gap(px(6.0)).pt(px(4.0))
                                            .child(div().text_xs().font_medium().child(cx.t("networksettings", "fallbackDnsServers")))
                                            .child(div().font_family("Consolas").text_xs().child(Textarea::new(&self.fallback_dns_input).h(px(48.))))
                                    )),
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
                                                .child(toggle_chip(&p, "dns-en", &cx.t("profileconfig", "dnsEnable"), d_en, cx.listener(|this, _, _, cx| {
                                                    this.dns_enable = !this.dns_enable;
                                                    this.dirty = true;
                                                    cx.notify();
                                                })))
                                                .child(toggle_chip(&p, "dns-v6", &cx.t("profileconfig", "dnsIpv6"), d_v6, cx.listener(|this, _, _, cx| {
                                                    this.dns_ipv6 = !this.dns_ipv6;
                                                    this.dirty = true;
                                                    cx.notify();
                                                })))
                                                .child(toggle_chip(&p, "dns-h3", &cx.t("profileconfig", "dnsPreferH3"), d_h3, cx.listener(|this, _, _, cx| {
                                                    this.dns_prefer_h3 = !this.dns_prefer_h3;
                                                    this.dirty = true;
                                                    cx.notify();
                                                })))
                                                .child(toggle_chip(&p, "dns-hosts", &cx.t("profileconfig", "dnsUseHosts"), d_hosts, cx.listener(|this, _, _, cx| {
                                                    this.dns_use_hosts = !this.dns_use_hosts;
                                                    this.dirty = true;
                                                    cx.notify();
                                                })))
                                                .child(toggle_chip(&p, "dns-syshosts", &cx.t("profileconfig", "dnsUseSystemHosts"), d_syshosts, cx.listener(|this, _, _, cx| {
                                                    this.dns_use_system_hosts = !this.dns_use_system_hosts;
                                                    this.dirty = true;
                                                    cx.notify();
                                                })))
                                                .child(toggle_chip(&p, "dns-rules", &cx.t("profileconfig", "dnsRespectRules"), d_rules, cx.listener(|this, _, _, cx| {
                                                    this.dns_respect_rules = !this.dns_respect_rules;
                                                    this.dirty = true;
                                                    cx.notify();
                                                }))),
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
                                                        .child(format!("{}:", cx.t("profileconfig", "dnsEnhancedMode"))),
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
                                                        .text_color(if active { p.primary_foreground } else { p.foreground })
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
                                                    div().flex().items_center().gap(px(6.0))
                                                        .child(div().text_xs().text_color(p.muted_foreground).child(format!("{}:", cx.t("profileconfig", "dnsFakeIpFilterMode"))))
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
                                                                .px(px(10.0)).py(px(5.0)).rounded(px(6.0))
                                                                .bg(if active { p.primary } else { p.muted })
                                                                .text_xs()
                                                                .text_color(if active { p.primary_foreground } else { p.foreground })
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
                                                    div().flex().items_center().gap(px(6.0))
                                                        .child(div().text_xs().text_color(p.muted_foreground).child(format!("{}:", cx.t("profileconfig", "dnsCacheAlgorithm"))))
                                                        .children(["lru", "arc"].iter().map(|a| {
                                                            let active = self.dns_cache_algorithm == *a;
                                                            let a_s = (*a).to_string();
                                                            div()
                                                                .id(SharedString::from(format!("dns-ca-{}", *a)))
                                                                .px(px(10.0)).py(px(5.0)).rounded(px(6.0))
                                                                .bg(if active { p.primary } else { p.muted })
                                                                .text_xs()
                                                                .text_color(if active { p.primary_foreground } else { p.foreground })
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
                                            div().flex().flex_wrap().gap(px(10.0))
                                                .child(div().flex_1().min_w(px(180.0)).child(labeled_input(&p, &cx.t("profileconfig", "dnsListen"), &self.dns_listen_input)))
                                                .child(div().w(px(150.0)).child(labeled_input(&p, &cx.t("profileconfig", "dnsIpv6Timeout"), &self.dns_ipv6_timeout_input))),
                                        )
                                        .child(
                                            div().flex().flex_wrap().gap(px(10.0))
                                                .child(div().flex_1().min_w(px(180.0)).child(labeled_input(&p, &cx.t("profileconfig", "dnsFakeIpRange"), &self.dns_fakeip_range_input)))
                                                .child(div().flex_1().min_w(px(180.0)).child(labeled_input(&p, &cx.t("profileconfig", "dnsFakeIpRange6"), &self.dns_fakeip_range6_input))),
                                        )
                                        .child(multiline_field(&p, cx.t("profileconfig", "dnsDefaultNameserver"), String::new(), &self.dns_default_ns_input, 3))
                                        .child(multiline_field(&p, cx.t("profileconfig", "dnsNameserver"), String::new(), &self.dns_nameserver_input, 3))
                                        .child(multiline_field(&p, cx.t("profileconfig", "dnsProxyServerNameserver"), String::new(), &self.dns_proxy_server_ns_input, 2))
                                        .child(multiline_field(&p, cx.t("profileconfig", "dnsDirectNameserver"), String::new(), &self.dns_direct_ns_input, 2))
                                        .child(multiline_field(&p, cx.t("profileconfig", "dnsFallback"), String::new(), &self.dns_fallback_input, 3))
                                        .child(multiline_field(&p, cx.t("profileconfig", "dnsFakeIpFilter"), String::new(), &self.dns_fakeip_filter_input, 3)),
                                )
                            })
                    })
                    // Sniffer Section
                    .when(tab == NavTab::Sniffer && self.sniffer_override, |col| {
                        col.child(
                            div()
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
                                        .child(toggle_chip(&p, "sn-en", &cx.t("profileconfig", "snifferEnable"), self.sniffer_enable, cx.listener(|this, _, _, cx| {
                                            this.sniffer_enable = !this.sniffer_enable;
                                            this.dirty = true;
                                            cx.notify();
                                        })))
                                        .child(toggle_chip(&p, "sn-pure", &cx.t("profileconfig", "snifferParsePureIp"), self.sniffer_parse_pure_ip, cx.listener(|this, _, _, cx| {
                                            this.sniffer_parse_pure_ip = !this.sniffer_parse_pure_ip;
                                            this.dirty = true;
                                            cx.notify();
                                        })))
                                        .child(toggle_chip(&p, "sn-od", &cx.t("profileconfig", "snifferOverrideDestination"), self.sniffer_override_dest, cx.listener(|this, _, _, cx| {
                                            this.sniffer_override_dest = !this.sniffer_override_dest;
                                            this.dirty = true;
                                            cx.notify();
                                        })))
                                        .child(toggle_chip(&p, "sn-fdm", &cx.t("profileconfig", "snifferForceDnsMapping"), self.sniffer_force_dns_mapping, cx.listener(|this, _, _, cx| {
                                            this.sniffer_force_dns_mapping = !this.sniffer_force_dns_mapping;
                                            this.dirty = true;
                                            cx.notify();
                                        }))),
                                )
                                .child(multiline_field(&p, cx.t("profileconfig", "snifferForceDomain"), String::new(), &self.sniffer_force_domain_input, 3))
                                .child(multiline_field(&p, cx.t("profileconfig", "snifferSkipDomain"), String::new(), &self.sniffer_skip_domain_input, 3))
                                .child(multiline_field(&p, cx.t("profileconfig", "snifferSkipSrcAddress"), String::new(), &self.sniffer_skip_src_input, 2))
                                .child(multiline_field(&p, cx.t("profileconfig", "snifferSkipDstAddress"), String::new(), &self.sniffer_skip_dst_input, 2)),
                        )
                    })
                    // Resources Section
                    .when(tab == NavTab::Resources, |col| {
                        let loader = self.res_geodata_loader.clone();
                        col.when(self.res_override, |c| {
                            c.child(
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
                                            .child(toggle_chip(&p, "res-gmode", &cx.t("profileconfig", "resGeodataMode"), self.res_geodata_mode, cx.listener(|this, _, _, cx| {
                                                this.res_geodata_mode = !this.res_geodata_mode;
                                                this.dirty = true;
                                                cx.notify();
                                            })))
                                            .child(toggle_chip(&p, "res-auto", &cx.t("profileconfig", "resGeoAutoUpdate"), self.res_geo_auto_update, cx.listener(|this, _, _, cx| {
                                                this.res_geo_auto_update = !this.res_geo_auto_update;
                                                this.dirty = true;
                                                cx.notify();
                                            })))
                                            .child(toggle_chip(&p, "res-store-sel", &cx.t("profileconfig", "resStoreSelected"), self.res_store_selected, cx.listener(|this, _, _, cx| {
                                                this.res_store_selected = !this.res_store_selected;
                                                this.dirty = true;
                                                cx.notify();
                                            })))
                                            .child(toggle_chip(&p, "res-store-fip", &cx.t("profileconfig", "resStoreFakeIp"), self.res_store_fake_ip, cx.listener(|this, _, _, cx| {
                                                this.res_store_fake_ip = !this.res_store_fake_ip;
                                                this.dirty = true;
                                                cx.notify();
                                            }))),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(div().text_xs().text_color(p.muted_foreground).child(format!("{}:", cx.t("profileconfig", "resGeodataLoader"))))
                                            .children(["standard", "memconservative"].iter().map(|l| {
                                                let active = loader == *l;
                                                let ls = (*l).to_string();
                                                let lbl = if *l == "standard" {
                                                    cx.t("networksettings", "optionStandard")
                                                } else {
                                                    cx.t("networksettings", "optionMemoryConservative")
                                                };
                                                div()
                                                    .id(SharedString::from(format!("res-ldr-{}", *l)))
                                                    .px(px(10.0))
                                                    .py(px(5.0))
                                                    .rounded(px(6.0))
                                                    .bg(if active { p.primary } else { p.muted })
                                                    .text_xs()
                                                    .text_color(if active { p.primary_foreground } else { p.foreground })
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.res_geodata_loader = ls.clone();
                                                        this.dirty = true;
                                                        cx.notify();
                                                    }))
                                                    .child(lbl)
                                            })),
                                    )
                                    .child(labeled_input(&p, &cx.t("profileconfig", "resGeoUpdateInterval"), &self.res_geo_interval_input))
                                    .child(labeled_input(&p, &cx.t("profileconfig", "resGeoxMmdb"), &self.res_geox_mmdb_input))
                                    .child(labeled_input(&p, &cx.t("profileconfig", "resGeoxGeoip"), &self.res_geox_geoip_input))
                                    .child(labeled_input(&p, &cx.t("profileconfig", "resGeoxGeosite"), &self.res_geox_geosite_input)),
                            )
                        })
                        // Manual GeoIP / GeoSite database update card
                        .child(
                            div()
                                .flex_shrink_0()
                                .p(px(16.0))
                                .rounded(px(12.0))
                                .bg(p.card)
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(240.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_semibold()
                                                .text_color(p.foreground)
                                                .child(cx.t("networksettings", "geoDatabases")),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.muted_foreground)
                                                .child(cx.t("networksettings", "geoDatabasesDescription")),
                                        ),
                                )
                                .child({
                                    let run_dir = self.state.read(cx).services.data_dir.join("run");
                                    let locale = cx.locale().to_string();
                                    let geo_btn = |id: &'static str, kind: &'static str, file: &'static str, st: Entity<AppState>, p: &crate::theme::QzyriumPalette| {
                                        let size_txt = std::fs::metadata(run_dir.join(file))
                                            .or_else(|_| std::fs::metadata(run_dir.join(file.to_ascii_lowercase())))
                                            .map(|m| crate::format::format_bytes_locale(m.len(), &locale))
                                            .unwrap_or_else(|_| "—".to_string());
                                        let p_h = p.clone();
                                        div()
                                            .id(id)
                                            .px(px(10.0))
                                            .py(px(6.0))
                                            .rounded(px(8.0))
                                            .bg(p.card.opacity(0.88))
                                            .border_1()
                                            .border_color(p.border)
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .text_xs()
                                            .font_medium()
                                            .whitespace_nowrap()
                                            .text_color(p.foreground)
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(p_h.muted))
                                            .on_click(move |_, _, cx| {
                                                st.update(cx, |s, cx| s.download_geodata(kind, cx));
                                            })
                                            .child(lucide_icon("download", px(13.0), p.primary))
                                            .child(file)
                                            .child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .font_normal()
                                                    .font_family("Consolas")
                                                    .text_color(p.muted_foreground)
                                                    .child(size_txt),
                                            )
                                    };
                                    let st_geoip_dat = self.state.clone();
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(geo_btn("pc-dl-geoip", "geoip", "Country.mmdb", st_geoip, &p))
                                        .child(geo_btn("pc-dl-geoip-dat", "geoip-dat", "geoip.dat", st_geoip_dat, &p))
                                        .child(geo_btn("pc-dl-geosite", "geosite", "geosite.dat", st_geosite, &p))
                                }),
                        )
                    })
                    .overflow_y_scrollbar(),
            )
            // Floating SaveBar
            .when(dirty || self.status != SaveStatus::Idle, |page| {
                let busy = self.status == SaveStatus::Saving;
                let (key, icon, color) = match self.status {
                    SaveStatus::Saving => ("saving", "loader-circle", p.primary),
                    SaveStatus::Failed => ("changesCouldNotBeAppliedCheckTheErrorAbove", "triangle-alert", p.destructive),
                    SaveStatus::Saved if !dirty => ("changesSaved", "circle-check", p.success),
                    _ => ("unsavedChangesNotice", "triangle-alert", p.warning),
                };
                let bar = div()
                    .relative()
                    .w_full()
                    .max_w(px(896.0))
                    .mx_auto()
                    .min_h(px(52.0))
                    .flex_shrink_0()
                    .px(px(24.))
                    .py(px(14.))
                    .rounded(px(16.))
                    .bg(p.card.opacity(0.96))
                    .border_1()
                    .border_color(if self.status == SaveStatus::Failed {
                        p.destructive.opacity(0.55)
                    } else {
                        p.border.opacity(0.75)
                    })
                    .shadow_xl()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(if busy {
                        crate::components::rotating_icon("saving", icon, px(16.), color).into_any_element()
                    } else { lucide_icon(icon, px(16.), color).into_any_element() })
                    .child(div().min_w(px(0.)).flex_1().truncate().text_size(px(13.)).font_semibold()
                        .text_color(if self.status == SaveStatus::Failed {p.destructive} else {p.foreground})
                        .child(cx.t("networksettings", key)))
                    .when(dirty && !busy, |el| el.child(
                        div().id("pc-discard").px(px(12.)).h(px(32.)).flex().items_center()
                            .rounded(px(8.)).text_xs().text_color(p.muted_foreground).cursor_pointer()
                            .hover(move |el| el.bg(p.muted).text_color(p.foreground))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.load_from_settings(window, cx);
                                cx.notify();
                            }))
                            .child(cx.t("networksettings", "discard"))))
                    .child(div().id("pc-save").px(px(16.)).h(px(32.)).flex().items_center().gap(px(6.))
                        .rounded(px(8.)).text_xs().font_semibold()
                        .when(dirty && !busy, |el| el.bg(p.primary).text_color(p.primary_foreground)
                            .cursor_pointer().hover(move |el| el.bg(p.primary.opacity(0.88)))
                            .on_click(cx.listener(move |this, _, _, cx| this.save_current_tab(tab, cx))))
                        .when(!dirty || busy, |el| el.bg(p.secondary).text_color(p.secondary_foreground).opacity(0.5))
                        .child(if busy {
                            crate::components::rotating_icon("saving-button", "loader-circle", px(14.), p.secondary_foreground).into_any_element()
                        } else { lucide_icon("save", px(14.), if dirty {p.primary_foreground} else {p.secondary_foreground}).into_any_element() })
                        .child(cx.t("networksettings", if busy { "saving" } else { "saveChanges" })));
                let wrapper = div().flex().justify_center().w_full().flex_shrink_0();
                if crate::components::reduced_motion() {
                    page.child(wrapper.child(bar))
                } else {
                    use gpui::AnimationExt;
                    page.child(wrapper.child(bar.with_animation(
                        "config-save-enter",
                        gpui::Animation::new(std::time::Duration::from_millis(200)),
                        |bar, t| bar.opacity(crate::components::cubic_bezier(t, 0., 0., 0.2, 1.)),
                    )))
                }
            })
    }
}

fn toggle_chip(
    p: &crate::theme::QzyriumPalette,
    id: &'static str,
    label: &str,
    active: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(7.0))
        .bg(if active { p.primary.opacity(0.16) } else { p.background })
        .border_1()
        .border_color(if active { p.primary } else { p.border })
        .text_xs()
        .text_color(if active { p.primary } else { p.muted_foreground })
        .cursor_pointer()
        .on_click(on_click)
        .child(label.to_string())
}

fn labeled_input(
    p: &crate::theme::QzyriumPalette,
    label: &str,
    input: &Entity<InputState>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(label.to_string()),
        )
        .child(Input::new(input))
}

fn join_str_arr(val: &Value) -> String {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

fn split_csv(raw: &str) -> Vec<String> {
    raw.split([',', '\n'])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}
