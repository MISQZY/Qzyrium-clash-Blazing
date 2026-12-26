//! Dedicated ProfileConfigPage ported 1-to-1 from `QzyriumVPN/src/renderer/src/pages/ProfileConfigPage.tsx`.
//! Handles `NavTab::Dns`, `NavTab::Sniffer`, and `NavTab::Resources` with:
//! - Back to Settings header + per-section override switch (`null` = inherit vs object = override)
//! - DNS: DoH Presets (Cloudflare, Google, AdGuard, Quad9), Resilient DNS Fallback, and full Mihomo DNS fields
//! - Sniffer: full Mihomo Sniffer fields
//! - Resources: geodata-mode/loader/auto-update + manual Country.mmdb & geosite.dat updates
//! - Floating SaveBar (Discard + Save & Reload Core).

mod dns;
mod resources;
mod sniffer;

use crate::components::{render_switch_visual, spinning_icon, stable_label};
use crate::i18n::ActiveI18n;
use crate::pages::settings::subpage_header;
use crate::state::{AppState, NavTab};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, App, AppContext, Context, Entity, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::StyledExt;
use qzyrium_core::updater::{
    DEFAULT_GEO_COUNTRY_URL, DEFAULT_GEO_GEOIP_URL, DEFAULT_GEO_GEOSITE_URL,
};

pub(super) fn insert_non_empty_list(
    obj: &mut serde_json::Value,
    key: &str,
    input: &Entity<TextareaState>,
    cx: &App,
) {
    let items = crate::components::form::parse_string_list(&input.read(cx).value());
    if !items.is_empty() {
        obj[key] = serde_json::json!(items);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SaveStatus {
    Idle,
    Saving,
    Saved,
    Failed,
}

pub struct ProfileConfigPageView {
    status: SaveStatus,
    save_generation: u64,
    state: Entity<AppState>,
    loaded_tab: Option<NavTab>,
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
    cached_geo_sizes: [Option<u64>; 3],
    last_geodata_version: u64,
    _subs: Vec<Subscription>,
}

impl ProfileConfigPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let initial_geo_ver = state.read(cx).geodata_version;
        let sub = cx.observe(&state, |this, state, cx| {
            let ver = state.read(cx).geodata_version;
            if ver != this.last_geodata_version {
                this.last_geodata_version = ver;
                this.refresh_geo_sizes(cx);
            }
            cx.notify();
        });
        let mut page = Self {
            state,
            loaded_tab: None,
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
            dns_fakeip_range_input: cx
                .new(|cx| InputState::new(window, cx).placeholder("198.18.0.1/16")),
            dns_fakeip_range6_input: cx
                .new(|cx| InputState::new(window, cx).placeholder("fc00::/18")),
            dns_ipv6_timeout_input: cx.new(|cx| InputState::new(window, cx).placeholder("300")),
            dns_fakeip_filter_mode: "blacklist".into(),
            dns_cache_algorithm: "lru".into(),
            dns_default_ns_input: cx
                .new(|cx| TextareaState::new(window, cx).placeholder("1.1.1.1\n8.8.8.8")),
            dns_nameserver_input: cx.new(|cx| {
                TextareaState::new(window, cx).placeholder(
                    "https://dns.cloudflare.com/dns-query\nhttps://dns.google/dns-query",
                )
            }),
            dns_proxy_server_ns_input: cx.new(|cx| {
                TextareaState::new(window, cx).placeholder("https://dns.cloudflare.com/dns-query")
            }),
            dns_direct_ns_input: cx.new(|cx| TextareaState::new(window, cx).placeholder("system")),
            dns_fallback_input: cx.new(|cx| {
                TextareaState::new(window, cx).placeholder("https://dns.quad9.net/dns-query")
            }),
            dns_fakeip_filter_input: cx
                .new(|cx| TextareaState::new(window, cx).placeholder("*.lan\n+.local")),
            resilient_dns: false,
            fallback_dns_input: cx
                .new(|cx| TextareaState::new(window, cx).placeholder("77.88.8.8")),
            sniffer_override: false,
            sniffer_enable: true,
            sniffer_parse_pure_ip: true,
            sniffer_override_dest: true,
            sniffer_force_dns_mapping: true,
            sniffer_force_domain_input: cx
                .new(|cx| TextareaState::new(window, cx).placeholder("+.v2ex.com")),
            sniffer_skip_domain_input: cx
                .new(|cx| TextareaState::new(window, cx).placeholder("Mijia Cloud")),
            sniffer_skip_src_input: cx
                .new(|cx| TextareaState::new(window, cx).placeholder("192.168.1.0/24")),
            sniffer_skip_dst_input: cx
                .new(|cx| TextareaState::new(window, cx).placeholder("192.168.0.0/16")),
            res_override: false,
            res_geodata_mode: true,
            res_geodata_loader: "memconservative".into(),
            res_geo_auto_update: true,
            res_geo_interval_input: cx.new(|cx| InputState::new(window, cx).placeholder("24")),
            res_store_selected: true,
            res_store_fake_ip: true,
            res_geox_mmdb_input: cx
                .new(|cx| InputState::new(window, cx).placeholder(DEFAULT_GEO_COUNTRY_URL)),
            res_geox_geoip_input: cx
                .new(|cx| InputState::new(window, cx).placeholder(DEFAULT_GEO_GEOIP_URL)),
            res_geox_geosite_input: cx
                .new(|cx| InputState::new(window, cx).placeholder(DEFAULT_GEO_GEOSITE_URL)),
            cached_geo_sizes: [None; 3],
            last_geodata_version: initial_geo_ver,
            _subs: vec![sub],
        };
        page.refresh_geo_sizes(cx);
        for input in page.inputs() {
            page._subs
                .push(cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                }));
        }
        for input in page.lists() {
            page._subs
                .push(cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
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

    fn refresh_geo_sizes(&mut self, cx: &mut Context<Self>) {
        let run_dir = self.state.read(cx).services.data_dir.join("run");
        cx.spawn(async move |this, cx| {
            let sizes = cx
                .background_executor()
                .spawn(async move {
                    let files = ["Country.mmdb", "geoip.dat", "geosite.dat"];
                    let mut out = [None; 3];
                    for (idx, file) in files.iter().enumerate() {
                        out[idx] = std::fs::metadata(run_dir.join(file))
                            .or_else(|_| std::fs::metadata(run_dir.join(file.to_ascii_lowercase())))
                            .map(|m| m.len())
                            .ok();
                    }
                    out
                })
                .await;
            let _ = this.update(cx, |page, cx| {
                if page.cached_geo_sizes != sizes {
                    page.cached_geo_sizes = sizes;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn is_tab_dirty(&self, tab: NavTab, cx: &App) -> bool {
        let k = &self.state.read(cx).settings["kernel"];
        match tab {
            NavTab::Dns => self.is_dns_dirty(k, cx),
            NavTab::Sniffer => self.is_sniffer_dirty(k, cx),
            _ => self.is_resources_dirty(k, cx),
        }
    }

    fn load_from_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.status = SaveStatus::Idle;
        self.save_generation += 1;
        let s = self.state.read(cx).settings.clone();
        let k = &s["kernel"];

        self.load_dns_from_kernel(k, window, cx);
        self.load_sniffer_from_kernel(k, window, cx);
        self.load_resources_from_kernel(k, window, cx);
        self.last_geodata_version = self.state.read(cx).geodata_version;
        self.refresh_geo_sizes(cx);
    }

    fn save_current_tab(&mut self, tab: NavTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.status == SaveStatus::Saving {
            return;
        }
        let Some(mut patch) = (match tab {
            NavTab::Dns => self.build_dns_patch(window, cx),
            NavTab::Sniffer => Some(self.build_sniffer_patch(cx)),
            _ => self.build_resources_patch(window, cx),
        }) else {
            return;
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
        self.status = SaveStatus::Saving;
        self.save_generation += 1;
        let generation = self.save_generation;
        let page = cx.weak_entity();
        self.state.update(cx, |s, cx| {
            s.save_settings_patch_then(patch, cx, move |saved, s, cx| {
                if saved {
                    s.reload_core_if_running(cx);
                }
                let _ = page.update(cx, |this, cx| {
                    if this.save_generation != generation {
                        return;
                    }
                    if saved {
                        this.status = SaveStatus::Saved;
                        cx.spawn(async move |this, cx| {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(1200))
                                .await;
                            let _ = this.update(cx, |page, cx| {
                                if page.save_generation == generation {
                                    page.status = SaveStatus::Idle;
                                    cx.notify();
                                }
                            });
                        })
                        .detach();
                    } else {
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
        let content_w = crate::components::content_viewport_size(self.state.read(cx), window).width;
        let (padding, gap) = crate::components::page_spacing_for(content_w);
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
        let dirty = self.is_tab_dirty(tab, cx);
        let st_back = self.state.clone();

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .py(padding)
            .gap(gap)
            .child(
                div()
                    .w_full()
                    .px(padding)
                    .child(
                        div()
                            .w_full()
                            .max_w(px(1120.0))
                            .mx_auto()
                            .child(subpage_header(
                                &p,
                                title.clone(),
                                cx.t("networksettings", "backToSettings"),
                                move |cx| {
                                    st_back.update(cx, |s, cx| s.set_tab(NavTab::Settings, cx));
                                },
                            )),
                    ),
            )
            // Scrollable section body with visual scrollbar
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .min_h(px(0.0))
                    .pl(padding)
                    .pr(padding + px(6.0))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(1120.0))
                            .mx_auto()
                            .flex()
                            .flex_col()
                            .gap(px(16.0))
                            .id("pc-scroll-inner")
                            // Override toggle banner (allows enabling OR disabling section override)
                            .child(
                                div()
                                    .w_full()
                                    .flex_shrink_0()
                                    .p(px(14.0))
                                    .rounded(px(10.0))
                                    .bg(p.muted.opacity(0.78))
                                    .border_1()
                                    .border_color(p.border)
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .when(!override_on, |el| {
                                        el.child(
                                            cx.t("networksettings", "subscriptionSettingsHint"),
                                        )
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
                                                    .flex_shrink_0()
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        match tab {
                                                            NavTab::Dns => {
                                                                this.dns_override =
                                                                    !this.dns_override
                                                            }
                                                            NavTab::Sniffer => {
                                                                this.sniffer_override =
                                                                    !this.sniffer_override
                                                            }
                                                            _ => {
                                                                this.res_override =
                                                                    !this.res_override
                                                            }
                                                        }
                                                        cx.notify();
                                                    }))
                                                    .child(render_switch_visual(override_on, &p)),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .text_color(p.foreground)
                                                    .font_medium()
                                                    .child(cx.t_args(
                                                        "networksettings",
                                                        "overrideSection",
                                                        &[("name", &title)],
                                                    )),
                                            ),
                                    ),
                            )
                            // DNS Section
                            .when(tab == NavTab::Dns, |col| {
                                self.append_dns_section(col, &p, override_on, cx)
                            })
                            // Sniffer Section
                            .when(tab == NavTab::Sniffer && self.sniffer_override, |col| {
                                self.append_sniffer_section(col, &p, cx)
                            })
                            // Resources Section
                            .when(tab == NavTab::Resources, |col| {
                                self.append_resources_section(col, &p, cx)
                            }),
                    )
                    .overflow_y_scrollbar()
                    .id(gpui::SharedString::from(format!("pc-scroll-{}", tab.id()))),
            )
            // Floating SaveBar
            .when(dirty || self.status != SaveStatus::Idle, |page| {
                let busy = self.status == SaveStatus::Saving;
                let (key, icon, color) = match self.status {
                    SaveStatus::Saving => ("saving", "loader-circle", p.primary),
                    SaveStatus::Failed => (
                        "changesCouldNotBeAppliedCheckTheErrorAbove",
                        "triangle-alert",
                        p.destructive,
                    ),
                    SaveStatus::Saved if !dirty => ("changesSaved", "circle-check", p.success),
                    _ => ("unsavedChangesNotice", "triangle-alert", p.warning),
                };
                let status_text = cx.t("networksettings", key);
                let bar = div()
                    .relative()
                    .w_full()
                    .max_w(px(1120.0))
                    .min_h(px(52.0))
                    .flex_shrink_0()
                    .px(px(20.))
                    .py(px(12.))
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
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(160.0))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(spinning_icon(
                                "saving",
                                icon,
                                busy,
                                px(16.),
                                color,
                                window.is_window_active(),
                            ))
                            .child(
                                div()
                                    .id("pc-status-msg")
                                    .min_w(px(0.))
                                    .flex_1()
                                    .truncate()
                                    .tooltip(crate::components::app_tooltip(status_text.clone()))
                                    .text_size(px(13.))
                                    .font_semibold()
                                    .text_color(if self.status == SaveStatus::Failed {
                                        p.destructive
                                    } else {
                                        p.foreground
                                    })
                                    .child(status_text),
                            ),
                    )
                    .child(
                        div()
                            .min_w(px(0.0))
                            .max_w_full()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_end()
                            .gap(px(8.))
                            .when(dirty && !busy, |el| {
                                el.child(
                                    div()
                                        .id("pc-discard")
                                        .flex_shrink_0()
                                        .whitespace_nowrap()
                                        .px(px(12.))
                                        .h(px(32.))
                                        .flex()
                                        .items_center()
                                        .rounded(px(8.))
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .cursor_pointer()
                                        .hover(move |el| el.bg(p.muted).text_color(p.foreground))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.load_from_settings(window, cx);
                                            cx.notify();
                                        }))
                                        .child(cx.t("networksettings", "discard")),
                                )
                            })
                            .child(
                                div()
                                    .id("pc-save")
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .px(px(16.))
                                    .h(px(32.))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .rounded(px(8.))
                                    .text_xs()
                                    .font_semibold()
                                    .when(dirty && !busy, |el| {
                                        el.bg(p.primary)
                                            .text_color(p.primary_foreground)
                                            .cursor_pointer()
                                            .hover(move |el| el.bg(p.primary.opacity(0.88)))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.save_current_tab(tab, window, cx)
                                            }))
                                    })
                                    .when(!dirty || busy, |el| {
                                        el.bg(p.secondary)
                                            .text_color(p.secondary_foreground)
                                            .opacity(0.5)
                                    })
                                    .child(spinning_icon(
                                        "saving-button",
                                        if busy { "loader-circle" } else { "save" },
                                        busy,
                                        px(14.),
                                        if busy || !dirty {
                                            p.secondary_foreground
                                        } else {
                                            p.primary_foreground
                                        },
                                        window.is_window_active(),
                                    ))
                                    .child(stable_label(
                                        cx.t(
                                            "networksettings",
                                            if busy { "saving" } else { "saveChanges" },
                                        ),
                                        [
                                            cx.t("networksettings", "saveChanges"),
                                            cx.t("networksettings", "saving"),
                                        ],
                                    )),
                            ),
                    );
                let wrapper = div()
                    .flex()
                    .justify_center()
                    .w_full()
                    .px(padding)
                    .flex_shrink_0();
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
