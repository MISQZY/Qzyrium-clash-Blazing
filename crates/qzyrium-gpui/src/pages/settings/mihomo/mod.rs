mod core_card;
mod options_card;

use super::{
    apply_optimistic_settings_patch, subpage_footer_bar, subpage_header_with_reset, subpage_shell,
    SettingsPageView,
};
use crate::components::form::parse_optional_u64_field;
use crate::components::{content_viewport_size, page_spacing_for};
use crate::i18n::ActiveI18n;
use crate::state::{normalized_core_channel, NavTab, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{Context, IntoElement, ParentElement, Window, WindowAppearance};
use serde_json::{json, Value};

impl SettingsPageView {
    pub(super) fn render_mihomo_subpage(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let appearance = window.appearance();
        let mihomo_dirty = self.is_mihomo_dirty(cx);
        let st_back = self.state.clone();
        let (pad, _gap) =
            page_spacing_for(content_viewport_size(self.state.read(cx), window).width);

        let footer = mihomo_dirty.then(|| {
            subpage_footer_bar(
                &p,
                pad,
                Some(cx.t(
                    "networksettings",
                    "savingCoreSettingsRestartsMihomoExistingSessionsWillReconnect",
                )),
                "core-discard-btn",
                cx.t("networksettings", "discard"),
                cx.listener(|this, _, window, cx| {
                    this.sync_inputs_from_settings(window, cx);
                    cx.notify();
                }),
                "core-save-btn",
                cx.t("networksettings", "saveChanges"),
                cx.listener(|this, _, window, cx| this.save_mihomo_settings(window, cx)),
            )
        });

        subpage_shell(
            "mihomo-sub-scroll",
            pad,
            |body| {
                body.child(subpage_header_with_reset(
                    &p,
                    cx.t("networksettings", "mihomoCore"),
                    "core-reset-btn",
                    cx.t("networksettings", "resetSection"),
                    self.subpage_reset_confirm == Some("core"),
                    cx.t("networksettings", "cancel"),
                    cx.listener(|this, _, _, cx| {
                        this.subpage_reset_confirm = Some("core");
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.subpage_reset_confirm = None;
                        cx.notify();
                    }),
                    cx.listener(move |this, _, _, cx| {
                        this.subpage_reset_confirm = None;
                        this.reset_mihomo_section(appearance, cx);
                    }),
                    cx.t("networksettings", "backToSettings"),
                    move |cx| {
                        st_back.update(cx, |s, cx| s.set_tab(NavTab::Settings, cx));
                    },
                ))
                .child(self.render_mihomo_core_source_card(&p, window.is_window_active(), cx))
                .child(self.render_mihomo_effective_card(&p, cx))
                .child(self.render_mihomo_options_card(&p, cx))
            },
            footer,
        )
    }

    fn save_mihomo_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mp_raw = self.mixed_port_input.read(cx).value().trim().to_string();
        let Some(mp) = mp_raw.parse::<u16>().ok().filter(|&p| p >= 1) else {
            self.state.update(cx, |s, cx| {
                s.push_toast(
                    cx.t("networksettings", "mixedPortInvalid"),
                    ToastKind::Error,
                    cx,
                );
            });
            return;
        };
        let cp_raw = self.ctrl_port_input.read(cx).value().trim().to_string();
        let Some(cp) = cp_raw.parse::<u16>().ok().filter(|&p| p >= 1) else {
            self.state.update(cx, |s, cx| {
                s.push_toast(
                    cx.t("networksettings", "controllerPortInvalid"),
                    ToastKind::Error,
                    cx,
                );
            });
            return;
        };
        if mp == cp {
            self.state.update(cx, |s, cx| {
                s.push_toast(
                    cx.t("networksettings", "mixedAndControllerPortsMustBeDifferent"),
                    ToastKind::Error,
                    cx,
                );
            });
            return;
        }
        let sec = self.ctrl_secret_input.read(cx).value().to_string();
        let mir = self.mirror_input.read(cx).value().trim().to_string();
        let to_raw = self.sub_timeout_input.read(cx).value().trim().to_string();
        let to = if to_raw.is_empty() {
            60
        } else if let Ok(v) = to_raw.parse::<u64>() {
            v.clamp(5, 300)
        } else {
            self.state.update(cx, |s, cx| {
                s.push_toast(
                    cx.t("networksettings", "subscriptionTimeoutInvalid"),
                    ToastKind::Error,
                    cx,
                );
            });
            return;
        };
        let mut opts = self.state.read(cx).settings["kernel"]["options"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        let set_opt_str = |map: &mut serde_json::Map<String, Value>, k: &str, v: String| {
            if v.is_empty() {
                map.remove(k);
            } else {
                map.insert(k.into(), json!(v));
            }
        };
        let http_port_raw = self
            .core_http_port_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if http_port_raw.is_empty() {
            opts.remove("port");
        } else if let Ok(p) = http_port_raw.parse::<u16>() {
            opts.insert("port".into(), json!(p));
        } else {
            self.state.update(cx, |s, cx| {
                s.push_toast(
                    cx.t("networksettings", "httpPortInvalid"),
                    ToastKind::Error,
                    cx,
                );
            });
            return;
        }
        let socks_port_raw = self
            .core_socks_port_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if socks_port_raw.is_empty() {
            opts.remove("socks-port");
        } else if let Ok(p) = socks_port_raw.parse::<u16>() {
            opts.insert("socks-port".into(), json!(p));
        } else {
            self.state.update(cx, |s, cx| {
                s.push_toast(
                    cx.t("networksettings", "socksPortInvalid"),
                    ToastKind::Error,
                    cx,
                );
            });
            return;
        }
        for (key, label_key, input) in [
            (
                "keep-alive-idle",
                "coreKeepAliveIdle",
                &self.core_ka_idle_input,
            ),
            (
                "keep-alive-interval",
                "coreKeepAliveInterval",
                &self.core_ka_interval_input,
            ),
        ] {
            let label = cx.t("networksettings", label_key);
            let Some(val) = parse_optional_u64_field(input, &label, &self.state, cx) else {
                return;
            };
            match val {
                Some(n) => {
                    opts.insert(key.into(), json!(n));
                }
                None => {
                    opts.remove(key);
                }
            }
        }
        set_opt_str(
            &mut opts,
            "interface-name",
            self.core_iface_input.read(cx).value().trim().to_string(),
        );
        set_opt_str(
            &mut opts,
            "global-client-fingerprint",
            self.core_fp_input.read(cx).value().trim().to_string(),
        );
        set_opt_str(
            &mut opts,
            "bind-address",
            self.core_bind_addr_input
                .read(cx)
                .value()
                .trim()
                .to_string(),
        );
        let custom_repo = self
            .core_custom_repo_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let custom_prefix = self
            .core_custom_prefix_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let custom_tag = self
            .core_custom_tag_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        // Write normalized/clamped numeric values back so is_mihomo_dirty() immediately clears on save.
        self.mixed_port_input
            .update(cx, |i, cx| i.set_value(mp.to_string(), window, cx));
        self.ctrl_port_input
            .update(cx, |i, cx| i.set_value(cp.to_string(), window, cx));
        self.sub_timeout_input
            .update(cx, |i, cx| i.set_value(to.to_string(), window, cx));
        let opt_num_str = |k: &str| {
            opts.get(k)
                .and_then(|v| v.as_u64())
                .map(|v| v.to_string())
                .unwrap_or_default()
        };
        self.core_http_port_input
            .update(cx, |i, cx| i.set_value(opt_num_str("port"), window, cx));
        self.core_socks_port_input.update(cx, |i, cx| {
            i.set_value(opt_num_str("socks-port"), window, cx)
        });
        self.core_ka_idle_input.update(cx, |i, cx| {
            i.set_value(opt_num_str("keep-alive-idle"), window, cx)
        });
        self.core_ka_interval_input.update(cx, |i, cx| {
            i.set_value(opt_num_str("keep-alive-interval"), window, cx)
        });
        self.state.update(cx, |s, cx| {
            let active_ch = normalized_core_channel(&s.settings);
            let cur_k = &s.settings["kernel"];
            let runtime_changed = cur_k["mixedPort"].as_u64() != Some(mp as u64)
                || cur_k["controllerPort"].as_u64() != Some(cp as u64)
                || cur_k["controllerSecret"].as_str().unwrap_or("") != sec
                || cur_k["options"] != json!(opts);
            let mut kernel_patch = serde_json::Map::new();
            kernel_patch.insert("mixedPort".into(), json!(mp));
            kernel_patch.insert("controllerPort".into(), json!(cp));
            kernel_patch.insert("controllerSecret".into(), json!(sec));
            kernel_patch.insert("coreDownloadMirror".into(), json!(mir));
            kernel_patch.insert("subscriptionTimeoutSeconds".into(), json!(to));
            kernel_patch.insert("options".into(), json!(opts));
            let mut source_changed = cur_k["coreDownloadMirror"].as_str().unwrap_or("") != mir;
            if active_ch == "custom" {
                if cur_k["coreCustomRepo"].as_str().unwrap_or("") != custom_repo
                    || cur_k["coreCustomAssetPrefix"].as_str().unwrap_or("") != custom_prefix
                    || cur_k["coreCustomTag"].as_str().unwrap_or("") != custom_tag
                {
                    source_changed = true;
                }
                kernel_patch.insert("coreCustomRepo".into(), json!(custom_repo));
                kernel_patch.insert("coreCustomAssetPrefix".into(), json!(custom_prefix));
                kernel_patch.insert("coreCustomTag".into(), json!(custom_tag));
            }
            let patch = json!({ "kernel": Value::Object(kernel_patch.clone()) });
            apply_optimistic_settings_patch(
                s,
                patch,
                cx,
                move |settings| {
                    // Optimistically update in-memory settings so is_mihomo_dirty() clears immediately.
                    if let Some(k_obj) = settings["kernel"].as_object_mut() {
                        for (k, v) in kernel_patch {
                            k_obj.insert(k, v);
                        }
                    }
                },
                move |s, cx| {
                    if source_changed {
                        s.invalidate_core_update_check();
                    }
                    if runtime_changed {
                        s.reload_after_save(true, cx);
                    } else {
                        s.push_toast(
                            cx.t("networksettings", "changesSaved"),
                            ToastKind::Success,
                            cx,
                        );
                    }
                },
            );
        });
    }

    fn reset_mihomo_section(&mut self, appearance: WindowAppearance, cx: &mut Context<Self>) {
        // Only reset Mihomo subpage fields — never wipe TUN, DNS, Sniffer, Resources, mode, or channel!
        let def_k = qzyrium_core::settings::default_app_config_json()["kernel"].clone();
        let scoped = json!({
            "kernel": {
                "mixedPort": def_k["mixedPort"],
                "controllerPort": def_k["controllerPort"],
                "controllerSecret": def_k["controllerSecret"],
                "logLevel": def_k["logLevel"],
                "allowLan": def_k["allowLan"],
                "ipv6": def_k["ipv6"],
                "inheritMixedPort": def_k["inheritMixedPort"],
                "inheritLogLevel": def_k["inheritLogLevel"],
                "mirrorRuleProviders": def_k["mirrorRuleProviders"],
                "geoAutoUpdate": def_k["geoAutoUpdate"],
                "coreDownloadMirror": def_k["coreDownloadMirror"],
                "coreCustomRepo": def_k["coreCustomRepo"],
                "coreCustomAssetPrefix": def_k["coreCustomAssetPrefix"],
                "coreCustomTag": def_k["coreCustomTag"],
                "subscriptionTimeoutSeconds": def_k["subscriptionTimeoutSeconds"],
                "options": def_k["options"],
            }
        });
        self.reset_settings_section(scoped, appearance, cx, |s, cx| {
            s.invalidate_core_update_check();
            s.reload_core_if_running(cx);
        });
    }
}
