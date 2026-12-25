//! Resources & GeoData section loading, patch serialization, and rendering for ProfileConfigPageView.

use super::ProfileConfigPageView;
use crate::components::form::{checkbox_chip, parse_u64_field, pill_choice_row, setting_input_row};
use crate::components::{lucide_icon, surface_card};
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::QzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, App, Context, Div, Entity, InteractiveElement,
    ParentElement, Stateful, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::StyledExt;
use serde_json::{json, Value};

impl ProfileConfigPageView {
    pub(super) fn load_resources_from_kernel(
        &mut self,
        k: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
                res["geo-update-interval"]
                    .as_u64()
                    .unwrap_or(24)
                    .to_string(),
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
            i.set_value(
                res["geox-url"]["geosite"].as_str().unwrap_or(""),
                window,
                cx,
            );
        });
    }

    pub(super) fn is_resources_dirty(&self, k: &Value, cx: &App) -> bool {
        let res = &k["resources"];
        if self.res_override != res.is_object() {
            return true;
        }
        if !self.res_override {
            return false;
        }
        self.res_geodata_mode != res["geodata-mode"].as_bool().unwrap_or(true)
            || self.res_geodata_loader
                != res["geodata-loader"].as_str().unwrap_or("memconservative")
            || self.res_geo_auto_update != res["geo-auto-update"].as_bool().unwrap_or(true)
            || self.res_geo_interval_input.read(cx).value().trim()
                != res["geo-update-interval"]
                    .as_u64()
                    .unwrap_or(24)
                    .to_string()
            || self.res_store_selected != res["profile"]["store-selected"].as_bool().unwrap_or(true)
            || self.res_store_fake_ip != res["profile"]["store-fake-ip"].as_bool().unwrap_or(true)
            || self.res_geox_mmdb_input.read(cx).value().trim()
                != res["geox-url"]["mmdb"].as_str().unwrap_or("")
            || self.res_geox_geoip_input.read(cx).value().trim()
                != res["geox-url"]["geoip"].as_str().unwrap_or("")
            || self.res_geox_geosite_input.read(cx).value().trim()
                != res["geox-url"]["geosite"].as_str().unwrap_or("")
    }

    pub(super) fn build_resources_patch(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Value> {
        let res_val = if self.res_override {
            let field = cx.t("profileconfig", "resGeoUpdateInterval");
            let iv = parse_u64_field(
                &self.res_geo_interval_input,
                1,
                720,
                &field,
                &self.state,
                cx,
            )?;
            self.res_geo_interval_input
                .update(cx, |i, cx| i.set_value(iv.to_string(), window, cx));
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
            let geoip = self
                .res_geox_geoip_input
                .read(cx)
                .value()
                .trim()
                .to_string();
            let geosite = self
                .res_geox_geosite_input
                .read(cx)
                .value()
                .trim()
                .to_string();
            if !mmdb.is_empty() {
                geox.insert("mmdb".into(), json!(mmdb));
            }
            if !geoip.is_empty() {
                geox.insert("geoip".into(), json!(geoip));
            }
            if !geosite.is_empty() {
                geox.insert("geosite".into(), json!(geosite));
            }
            if !geox.is_empty() {
                obj["geox-url"] = Value::Object(geox);
            }
            obj
        } else {
            Value::Null
        };
        Some(json!({ "kernel": { "resources": res_val } }))
    }

    pub(super) fn append_resources_section(
        &self,
        col: Stateful<Div>,
        p: &QzyriumPalette,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let loader = self.res_geodata_loader.clone();
        let st_geoip = self.state.clone();
        let st_geosite = self.state.clone();
        let view_ldr = cx.entity().clone();
        col.when(self.res_override, |c| {
            c.child(
                surface_card(p, 16.0, 12.0)
                    .w_full()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(8.0))
                            .child(checkbox_chip(
                                p,
                                "res-gmode",
                                cx.t("profileconfig", "resGeodataMode"),
                                self.res_geodata_mode,
                                cx.listener(|this, _, _, cx| {
                                    this.res_geodata_mode = !this.res_geodata_mode;
                                    cx.notify();
                                }),
                            ))
                            .child(checkbox_chip(
                                p,
                                "res-auto",
                                cx.t("profileconfig", "resGeoAutoUpdate"),
                                self.res_geo_auto_update,
                                cx.listener(|this, _, _, cx| {
                                    this.res_geo_auto_update = !this.res_geo_auto_update;
                                    cx.notify();
                                }),
                            ))
                            .child(checkbox_chip(
                                p,
                                "res-store-sel",
                                cx.t("profileconfig", "resStoreSelected"),
                                self.res_store_selected,
                                cx.listener(|this, _, _, cx| {
                                    this.res_store_selected = !this.res_store_selected;
                                    cx.notify();
                                }),
                            ))
                            .child(checkbox_chip(
                                p,
                                "res-store-fip",
                                cx.t("profileconfig", "resStoreFakeIp"),
                                self.res_store_fake_ip,
                                cx.listener(|this, _, _, cx| {
                                    this.res_store_fake_ip = !this.res_store_fake_ip;
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(pill_choice_row(
                        p,
                        "res-ldr",
                        cx.t("profileconfig", "resGeodataLoader"),
                        &loader,
                        vec![
                            ("standard", cx.t("networksettings", "optionStandard")),
                            (
                                "memconservative",
                                cx.t("networksettings", "optionMemoryConservative"),
                            ),
                        ],
                        move |l, _, cx| {
                            view_ldr.update(cx, |this, cx| {
                                this.res_geodata_loader = l.to_string();
                                cx.notify();
                            });
                        },
                    ))
                    .child(setting_input_row(
                        p,
                        cx.t("profileconfig", "resGeoUpdateInterval"),
                        String::new(),
                        &self.res_geo_interval_input,
                        220.0,
                    ))
                    .child(setting_input_row(
                        p,
                        cx.t("profileconfig", "resGeoxMmdb"),
                        String::new(),
                        &self.res_geox_mmdb_input,
                        260.0,
                    ))
                    .child(setting_input_row(
                        p,
                        cx.t("profileconfig", "resGeoxGeoip"),
                        String::new(),
                        &self.res_geox_geoip_input,
                        260.0,
                    ))
                    .child(setting_input_row(
                        p,
                        cx.t("profileconfig", "resGeoxGeosite"),
                        String::new(),
                        &self.res_geox_geosite_input,
                        260.0,
                    )),
            )
        })
        // Manual GeoIP / GeoSite database update card
        .child(
            surface_card(p, 16.0, 12.0)
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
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
                    let locale = cx.locale().to_string();
                    let geo_btn = |id: &'static str,
                                   kind: &'static str,
                                   file: &'static str,
                                   cached_size: Option<u64>,
                                   st: Entity<AppState>,
                                   p: &QzyriumPalette| {
                        let size_txt = cached_size
                            .map(|len| crate::format::format_bytes_locale(len, &locale))
                            .unwrap_or_else(|| "—".to_string());
                        let is_downloading = st.read(cx).geodata_downloading.contains(kind);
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
                            .when(is_downloading, |el| el.opacity(0.6).cursor_default())
                            .when(!is_downloading, |el| {
                                el.cursor_pointer()
                                    .hover(move |s| s.bg(p_h.muted))
                                    .on_click(move |_, _, cx| {
                                        st.update(cx, |s, cx| s.download_geodata(kind, cx));
                                    })
                            })
                            .child(lucide_icon(
                                if is_downloading { "loader" } else { "download" },
                                px(13.0),
                                p.primary,
                            ))
                            .child(file)
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_normal()
                                    .font_family(crate::theme::mono_font(cx))
                                    .text_color(p.muted_foreground)
                                    .child(size_txt),
                            )
                    };
                    let st_geoip_dat = self.state.clone();
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(geo_btn(
                            "pc-dl-geoip",
                            "geoip",
                            "Country.mmdb",
                            self.cached_geo_sizes[0],
                            st_geoip,
                            p,
                        ))
                        .child(geo_btn(
                            "pc-dl-geoip-dat",
                            "geoip-dat",
                            "geoip.dat",
                            self.cached_geo_sizes[1],
                            st_geoip_dat,
                            p,
                        ))
                        .child(geo_btn(
                            "pc-dl-geosite",
                            "geosite",
                            "geosite.dat",
                            self.cached_geo_sizes[2],
                            st_geosite,
                            p,
                        ))
                }),
        )
    }
}
