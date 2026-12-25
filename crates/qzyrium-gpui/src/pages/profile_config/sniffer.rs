//! Sniffer section loading, patch serialization, and rendering for ProfileConfigPageView.

use super::{insert_non_empty_list, ProfileConfigPageView};
use crate::components::form::{
    checkbox_chip, join_json_string_list, multiline_field, parse_string_list,
};
use crate::i18n::ActiveI18n;
use crate::theme::QzyriumPalette;
use gpui::{div, px, App, Context, Div, ParentElement, Stateful, Styled, Window};
use serde_json::{json, Value};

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

    pub(super) fn is_sniffer_dirty(&self, k: &Value, cx: &App) -> bool {
        let sn = &k["sniffer"];
        if self.sniffer_override != sn.is_object() {
            return true;
        }
        if !self.sniffer_override {
            return false;
        }
        self.sniffer_enable != sn["enable"].as_bool().unwrap_or(true)
            || self.sniffer_parse_pure_ip != sn["parse-pure-ip"].as_bool().unwrap_or(true)
            || self.sniffer_override_dest != sn["override-destination"].as_bool().unwrap_or(true)
            || self.sniffer_force_dns_mapping != sn["force-dns-mapping"].as_bool().unwrap_or(true)
            || parse_string_list(&self.sniffer_force_domain_input.read(cx).value())
                != parse_string_list(&join_json_string_list(&sn["force-domain"]))
            || parse_string_list(&self.sniffer_skip_domain_input.read(cx).value())
                != parse_string_list(&join_json_string_list(&sn["skip-domain"]))
            || parse_string_list(&self.sniffer_skip_src_input.read(cx).value())
                != parse_string_list(&join_json_string_list(&sn["skip-src-address"]))
            || parse_string_list(&self.sniffer_skip_dst_input.read(cx).value())
                != parse_string_list(&join_json_string_list(&sn["skip-dst-address"]))
    }

    pub(super) fn build_sniffer_patch(&self, cx: &Context<Self>) -> Value {
        let sn_val = if self.sniffer_override {
            let mut obj = json!({
                "enable": self.sniffer_enable,
                "parse-pure-ip": self.sniffer_parse_pure_ip,
                "override-destination": self.sniffer_override_dest,
                "force-dns-mapping": self.sniffer_force_dns_mapping,
            });
            insert_non_empty_list(
                &mut obj,
                "force-domain",
                &self.sniffer_force_domain_input,
                cx,
            );
            insert_non_empty_list(&mut obj, "skip-domain", &self.sniffer_skip_domain_input, cx);
            insert_non_empty_list(
                &mut obj,
                "skip-src-address",
                &self.sniffer_skip_src_input,
                cx,
            );
            insert_non_empty_list(
                &mut obj,
                "skip-dst-address",
                &self.sniffer_skip_dst_input,
                cx,
            );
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
            crate::components::surface_card(p, 16.0, 12.0)
                .w_full()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(checkbox_chip(
                            p,
                            "sn-en",
                            cx.t("profileconfig", "snifferEnable"),
                            self.sniffer_enable,
                            cx.listener(|this, _, _, cx| {
                                this.sniffer_enable = !this.sniffer_enable;
                                cx.notify();
                            }),
                        ))
                        .child(checkbox_chip(
                            p,
                            "sn-pure",
                            cx.t("profileconfig", "snifferParsePureIp"),
                            self.sniffer_parse_pure_ip,
                            cx.listener(|this, _, _, cx| {
                                this.sniffer_parse_pure_ip = !this.sniffer_parse_pure_ip;
                                cx.notify();
                            }),
                        ))
                        .child(checkbox_chip(
                            p,
                            "sn-od",
                            cx.t("profileconfig", "snifferOverrideDestination"),
                            self.sniffer_override_dest,
                            cx.listener(|this, _, _, cx| {
                                this.sniffer_override_dest = !this.sniffer_override_dest;
                                cx.notify();
                            }),
                        ))
                        .child(checkbox_chip(
                            p,
                            "sn-fdm",
                            cx.t("profileconfig", "snifferForceDnsMapping"),
                            self.sniffer_force_dns_mapping,
                            cx.listener(|this, _, _, cx| {
                                this.sniffer_force_dns_mapping = !this.sniffer_force_dns_mapping;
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
