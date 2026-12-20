mod core_card;
mod options_card;

use super::{
    SettingsPageView, subpage_footer_bar, subpage_header_with_reset, subpage_shell,
};
use crate::components::page_spacing;
use crate::i18n::ActiveI18n;
use crate::state::{CoreState, NavTab, ToastKind, normalized_core_channel};
use crate::theme::ActiveQzyriumPalette;
use gpui::{App, Context, IntoElement, ParentElement, Window, WindowAppearance};
use serde_json::{Value, json};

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
        let (pad, _gap) = page_spacing(window);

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
            window,
            |body| {
                body.child(subpage_header_with_reset(
                    &p,
                    cx.t("networksettings", "mihomoCore"),
                    "core-reset-btn",
                    cx.t("networksettings", "resetSection"),
                    cx.listener(move |this, _, _, cx| {
                        this.reset_mihomo_section(appearance, cx);
                    }),
                    cx.t("networksettings", "backToSettings"),
                    move |cx| {
                        st_back.update(cx, |s, cx| s.set_tab(NavTab::Settings, cx));
                    },
                ))
                .child(self.render_mihomo_core_source_card(&p, cx))
                .child(self.render_mihomo_effective_card(&p, cx))
                .child(self.render_mihomo_options_card(&p, cx))
            },
            footer,
        )
    }

    pub fn is_mihomo_dirty(&self, cx: &App) -> bool {
        let s = self.state.read(cx);
        let channel = normalized_core_channel(&s.settings);
        let saved_k = &s.settings["kernel"];
        let kopts = &saved_k["options"];
        let opt_str = |k: &str| kopts[k].as_str().unwrap_or("");
        let opt_u64_s = |k: &str| kopts[k].as_u64().map(|v| v.to_string()).unwrap_or_default();

        self.mixed_port_input.read(cx).value().trim()
            != saved_k["mixedPort"].as_u64().unwrap_or(7895).to_string()
            || self.ctrl_port_input.read(cx).value().trim()
                != saved_k["controllerPort"]
                    .as_u64()
                    .unwrap_or(9095)
                    .to_string()
            || self.ctrl_secret_input.read(cx).value().as_str()
                != saved_k["controllerSecret"].as_str().unwrap_or("")
            || self.mirror_input.read(cx).value().trim()
                != saved_k["coreDownloadMirror"].as_str().unwrap_or("")
            || self.sub_timeout_input.read(cx).value().trim()
                != saved_k["subscriptionTimeoutSeconds"]
                    .as_u64()
                    .unwrap_or(60)
                    .to_string()
            || (channel == "custom"
                && (self.core_custom_repo_input.read(cx).value().trim()
                    != saved_k["coreCustomRepo"].as_str().unwrap_or("")
                    || self.core_custom_prefix_input.read(cx).value().trim()
                        != saved_k["coreCustomAssetPrefix"].as_str().unwrap_or("")
                    || self.core_custom_tag_input.read(cx).value().trim()
                        != saved_k["coreCustomTag"].as_str().unwrap_or("")))
            || self.core_iface_input.read(cx).value().trim() != opt_str("interface-name")
            || self.core_fp_input.read(cx).value().trim() != opt_str("global-client-fingerprint")
            || self.core_bind_addr_input.read(cx).value().trim() != opt_str("bind-address")
            || self.core_http_port_input.read(cx).value().trim() != opt_u64_s("port")
            || self.core_socks_port_input.read(cx).value().trim() != opt_u64_s("socks-port")
            || self.core_ka_idle_input.read(cx).value().trim() != opt_u64_s("keep-alive-idle")
            || self.core_ka_interval_input.read(cx).value().trim()
                != opt_u64_s("keep-alive-interval")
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
        let http_port_raw = self.core_http_port_input.read(cx).value().trim().to_string();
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
        let socks_port_raw = self.core_socks_port_input.read(cx).value().trim().to_string();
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
        let set_opt_u64 =
            |map: &mut serde_json::Map<String, Value>,
             k: &'static str,
             raw: String|
             -> Result<(), &'static str> {
                if raw.is_empty() {
                    map.remove(k);
                    Ok(())
                } else if let Ok(n) = raw.parse::<u64>() {
                    map.insert(k.into(), json!(n));
                    Ok(())
                } else {
                    Err(k)
                }
            };
        if let Err(field) = set_opt_u64(
            &mut opts,
            "keep-alive-idle",
            self.core_ka_idle_input.read(cx).value().trim().to_string(),
        )
        .and_then(|_| {
            set_opt_u64(
                &mut opts,
                "keep-alive-interval",
                self.core_ka_interval_input.read(cx).value().trim().to_string(),
            )
        }) {
            self.state.update(cx, |s, cx| {
                let label = match field {
                    "keep-alive-idle" => cx.t("networksettings", "coreKeepAliveIdle"),
                    "keep-alive-interval" => cx.t("networksettings", "coreKeepAliveInterval"),
                    other => other.to_string(),
                };
                let msg = cx.t_args(
                    "networksettings",
                    "invalidNumericOption",
                    &[("field", &label)],
                );
                s.push_toast(msg, ToastKind::Error, cx);
            });
            return;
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
            self.core_bind_addr_input.read(cx).value().trim().to_string(),
        );
        let custom_repo = self.core_custom_repo_input.read(cx).value().trim().to_string();
        let custom_prefix = self
            .core_custom_prefix_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let custom_tag = self.core_custom_tag_input.read(cx).value().trim().to_string();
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
        self.core_socks_port_input
            .update(cx, |i, cx| i.set_value(opt_num_str("socks-port"), window, cx));
        self.core_ka_idle_input.update(cx, |i, cx| {
            i.set_value(opt_num_str("keep-alive-idle"), window, cx)
        });
        self.core_ka_interval_input.update(cx, |i, cx| {
            i.set_value(opt_num_str("keep-alive-interval"), window, cx)
        });
        self.state.update(cx, |s, cx| {
            let active_ch = normalized_core_channel(&s.settings);
            let prev_kernel = s.settings["kernel"].clone();
            let cur_k = &prev_kernel;
            let runtime_changed = cur_k["mixedPort"].as_u64() != Some(mp as u64)
                || cur_k["controllerPort"].as_u64() != Some(cp as u64)
                || cur_k["controllerSecret"].as_str().unwrap_or("") != sec
                || cur_k["coreDownloadMirror"].as_str().unwrap_or("") != mir
                || cur_k["options"] != json!(opts);
            let mut kernel_patch = serde_json::Map::new();
            kernel_patch.insert("mixedPort".into(), json!(mp));
            kernel_patch.insert("controllerPort".into(), json!(cp));
            kernel_patch.insert("controllerSecret".into(), json!(sec));
            kernel_patch.insert("coreDownloadMirror".into(), json!(mir));
            kernel_patch.insert("subscriptionTimeoutSeconds".into(), json!(to));
            kernel_patch.insert("options".into(), json!(opts));
            let mut source_changed =
                cur_k["coreDownloadMirror"].as_str().unwrap_or("") != mir;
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
            // Optimistically update in-memory settings so is_mihomo_dirty() clears immediately.
            if let Some(k_obj) = s.settings["kernel"].as_object_mut() {
                for (k, v) in &kernel_patch {
                    k_obj.insert(k.clone(), v.clone());
                }
            }
            cx.notify();
            let patch = json!({ "kernel": Value::Object(kernel_patch) });
            s.save_settings_patch_then(patch, cx, move |saved, s, cx| {
                if !saved {
                    s.settings["kernel"] = prev_kernel;
                    s.settings_snapshot_gen = s.settings_snapshot_gen.wrapping_add(1);
                    return;
                }
                if source_changed {
                    s.invalidate_core_update_check();
                }
                if runtime_changed {
                    s.reload_core_if_running(cx);
                }
                if !runtime_changed || s.core_status != CoreState::Running {
                    s.push_toast(
                        cx.t("networksettings", "changesSaved"),
                        ToastKind::Success,
                        cx,
                    );
                }
            });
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
