//! Sniffer section loading, patch serialization, and rendering for ProfileConfigPageView.

use super::ProfileConfigPageView;
use crate::components::form::{
    accent_chip, join_json_string_list, multiline_field, parse_string_list,
};
use crate::i18n::ActiveI18n;
use crate::theme::QzyriumPalette;
use gpui::{Context, Div, ParentElement, Stateful, Styled, Window, div, px};
use serde_json::{Value, json};

impl ProfileConfigPageView {
    pub(super) fn load_sniffer_from_kernel(
        &mut self,
        k: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sn = &k["sniffer"];
        self.sniffer_override = sn.is_object();
        self.sniffer_enable = sn["enable"].as_bool().unwrap_or(true);
        self.sniffer_parse_pure_ip = sn["parse-pure-ip"].as_bool().unwrap_or(true);
        self.sniffer_override_dest = sn["override-destination"].as_bool().unwrap_or(true);
        self.sniffer_force_dns_mapping = sn["force-dns-mapping"].as_bool().unwrap_or(true);
        self.sniffer_force_domain_input.update(cx, |i, cx| {
            i.set_value(join_json_string_list(&sn["force-domain"]), window, cx);
        });
        self.sniffer_skip_domain_input.update(cx, |i, cx| {
            i.set_value(join_json_string_list(&sn["skip-domain"]), window, cx);
        });
        self.sniffer_skip_src_input.update(cx, |i, cx| {
            i.set_value(join_json_string_list(&sn["skip-src-address"]), window, cx);
        });
        self.sniffer_skip_dst_input.update(cx, |i, cx| {
            i.set_value(join_json_string_list(&sn["skip-dst-address"]), window, cx);
        });
    }

    pub(super) fn build_sniffer_patch(&self, cx: &Context<Self>) -> Value {
        let sn_val = if self.sniffer_override {
            let mut obj = json!({
                "enable": self.sniffer_enable,
                "parse-pure-ip": self.sniffer_parse_pure_ip,
                "override-destination": self.sniffer_override_dest,
                "force-dns-mapping": self.sniffer_force_dns_mapping,
            });
            let fd = parse_string_list(&self.sniffer_force_domain_input.read(cx).value());
            if !fd.is_empty() {
                obj["force-domain"] = json!(fd);
            }
            let sd = parse_string_list(&self.sniffer_skip_domain_input.read(cx).value());
            if !sd.is_empty() {
                obj["skip-domain"] = json!(sd);
            }
            let ss = parse_string_list(&self.sniffer_skip_src_input.read(cx).value());
            if !ss.is_empty() {
                obj["skip-src-address"] = json!(ss);
            }
            let sd2 = parse_string_list(&self.sniffer_skip_dst_input.read(cx).value());
            if !sd2.is_empty() {
                obj["skip-dst-address"] = json!(sd2);
            }
            obj
        } else {
            Value::Null
        };
        json!({ "kernel": { "sniffer": sn_val } })
    }

    pub(super) fn append_sniffer_section(
        &self,
        col: Stateful<Div>,
        p: &QzyriumPalette,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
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
                        .child(accent_chip(
                            p,
                            "sn-en",
                            cx.t("profileconfig", "snifferEnable"),
                            self.sniffer_enable,
                            cx.listener(|this, _, _, cx| {
                                this.sniffer_enable = !this.sniffer_enable;
                                this.dirty = true;
                                cx.notify();
                            }),
                        ))
                        .child(accent_chip(
                            p,
                            "sn-pure",
                            cx.t("profileconfig", "snifferParsePureIp"),
                            self.sniffer_parse_pure_ip,
                            cx.listener(|this, _, _, cx| {
                                this.sniffer_parse_pure_ip = !this.sniffer_parse_pure_ip;
                                this.dirty = true;
                                cx.notify();
                            }),
                        ))
                        .child(accent_chip(
                            p,
                            "sn-od",
                            cx.t("profileconfig", "snifferOverrideDestination"),
                            self.sniffer_override_dest,
                            cx.listener(|this, _, _, cx| {
                                this.sniffer_override_dest = !this.sniffer_override_dest;
                                this.dirty = true;
                                cx.notify();
                            }),
                        ))
                        .child(accent_chip(
                            p,
                            "sn-fdm",
                            cx.t("profileconfig", "snifferForceDnsMapping"),
                            self.sniffer_force_dns_mapping,
                            cx.listener(|this, _, _, cx| {
                                this.sniffer_force_dns_mapping = !this.sniffer_force_dns_mapping;
                                this.dirty = true;
                                cx.notify();
                            }),
                        )),
                )
                .child(multiline_field(
                    p,
                    cx.t("profileconfig", "snifferForceDomain"),
                    String::new(),
                    &self.sniffer_force_domain_input,
                    3,
                ))
                .child(multiline_field(
                    p,
                    cx.t("profileconfig", "snifferSkipDomain"),
                    String::new(),
                    &self.sniffer_skip_domain_input,
                    3,
                ))
                .child(multiline_field(
                    p,
                    cx.t("profileconfig", "snifferSkipSrcAddress"),
                    String::new(),
                    &self.sniffer_skip_src_input,
                    2,
                ))
                .child(multiline_field(
                    p,
                    cx.t("profileconfig", "snifferSkipDstAddress"),
                    String::new(),
                    &self.sniffer_skip_dst_input,
                    2,
                )),
        )
    }
}
