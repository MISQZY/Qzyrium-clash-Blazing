//! Android JNI bridge for `com.qzyrium.vpn.NativeCore`.
//!
//! All core logic lives in host-testable `bridge_*` functions in [`crate::bridge`]
//! (re-exported here for backwards compatibility), while `#[cfg(target_os = "android")]`
//! exposes thin JNI entry points.

pub use crate::bridge::*;

#[cfg(target_os = "android")]
#[allow(non_snake_case)]
mod jni_exports {
    use crate::bridge::*;
    use jni::objects::{JClass, JString};
    use jni::sys::{jboolean, jint, jstring};
    use jni::JNIEnv;

    fn jstr_checked(env: &mut JNIEnv, input: &JString) -> Result<Option<String>, ()> {
        if input.is_null() {
            return Ok(None);
        }
        match env.get_string(input) {
            Ok(s) => Ok(Some(s.into())),
            Err(_) => {
                let _ = env.exception_clear();
                Err(())
            }
        }
    }

    fn to_jstring(env: &mut JNIEnv, s: &str) -> jstring {
        if env.exception_check().unwrap_or(false) {
            return std::ptr::null_mut();
        }
        match env.new_string(s) {
            Ok(out) => out.into_raw(),
            Err(_) => {
                let _ = env.exception_clear();
                std::ptr::null_mut()
            }
        }
    }

    fn catch_jni_string<'local>(
        env: &mut JNIEnv<'local>,
        f: impl FnOnce(&mut JNIEnv<'local>) -> Option<String>,
    ) -> jstring {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match f(env) {
            Some(s) => to_jstring(env, &s),
            None => std::ptr::null_mut(),
        }))
        .unwrap_or(std::ptr::null_mut())
    }

    /// Catches panics across the JNI boundary and converts an `Option<String>` into a `jstring`
    /// (returning null on panic, `None`, or JNI string allocation error).
    macro_rules! jni_catch_string {
        ($env:ident, { $($body:tt)* }) => {
            catch_jni_string(&mut $env, |$env| {
                let _ = &$env;
                $($body)*
            })
        };
    }

    /// Extracts a required non-null `JString`, returning `None` (null `jstring`) on null or JNI error.
    macro_rules! jni_req_str {
        ($env:expr, $arg:expr) => {
            match jstr_checked($env, &$arg) {
                Ok(Some(s)) => s,
                _ => return None,
            }
        };
    }

    /// Extracts an optional `JString` with a default fallback on null, returning `None` on JNI error.
    macro_rules! jni_str_arg {
        ($env:expr, $arg:expr) => {
            jni_str_arg!($env, $arg, "")
        };
        ($env:expr, $arg:expr, $default:expr) => {
            match jstr_checked($env, &$arg) {
                Ok(Some(s)) => std::borrow::Cow::Owned(s),
                Ok(None) => std::borrow::Cow::Borrowed($default),
                Err(()) => return None,
            }
        };
    }

    /// Declarative table macro generating `#[no_mangle] pub unsafe extern "system"` JNI string shims.
    macro_rules! define_jni_str_fns {
        (@arg $env:expr, req, $arg:ident) => {
            jni_req_str!($env, $arg)
        };
        (@arg $env:expr, opt, $arg:ident) => {
            jni_str_arg!($env, $arg)
        };
        (@arg $env:expr, opt, $arg:ident, $default:expr) => {
            jni_str_arg!($env, $arg, $default)
        };
        (@ret Result, $call:expr) => {
            ($call).ok()
        };
        (@ret String, $call:expr) => {
            Some($call)
        };
        (@ret StaticStr, $call:expr) => {
            Some($call.to_owned())
        };
        ($(
            $jni_name:ident ( $( $mode:ident $arg:ident $(= $default:expr)? ),* $(,)? )
                => $ret_kind:ident $bridge:ident ;
        )*) => {
            $(
                /// # Safety
                /// The JVM must supply a valid JNI environment and local references for this call.
                #[no_mangle]
                pub unsafe extern "system" fn $jni_name(
                    mut env: JNIEnv,
                    _: JClass,
                    $( $arg: JString ),*
                ) -> jstring {
                    jni_catch_string!(env, {
                        $( let $arg = define_jni_str_fns!(@arg env, $mode, $arg $(, $default)?); )*
                        define_jni_str_fns!(@ret $ret_kind, $bridge( $( &$arg ),* ))
                    })
                }
            )*
        };
    }

    define_jni_str_fns! {
        Java_com_qzyrium_vpn_NativeCore_convertSubscription(req input)
            => Result bridge_convert_subscription;
        Java_com_qzyrium_vpn_NativeCore_buildConfigWithSettings(
            req profile_yaml,
            opt settings_json,
            opt custom_rules_json,
        ) => Result bridge_build_config_with_settings;
        Java_com_qzyrium_vpn_NativeCore_buildConfigWithSettingsResult(
            opt profile_yaml,
            opt settings_json,
            opt custom_rules_json,
        ) => String bridge_build_config_with_settings_result;
        Java_com_qzyrium_vpn_NativeCore_parseOfflineProxies(
            opt profile_yaml,
            opt run_dir,
            opt selected_json,
        ) => String bridge_parse_offline_proxies;
        Java_com_qzyrium_vpn_NativeCore_parseClashDeepLink(opt uri)
            => String bridge_parse_clash_deep_link;
        Java_com_qzyrium_vpn_NativeCore_parseSubscriptionMetadata(
            opt headers_json = "{}",
            opt yaml_content,
        ) => String bridge_parse_subscription_metadata;
        Java_com_qzyrium_vpn_NativeCore_validateRule(opt rule_type, opt payload)
            => String bridge_validate_rule;
        Java_com_qzyrium_vpn_NativeCore_resolveEffectiveRules(
            opt base_rules_json = "[]",
            opt custom_rules_json = "[]",
        ) => String bridge_resolve_effective_rules;
        Java_com_qzyrium_vpn_NativeCore_resolveEffectiveRulesChecked(
            opt base_rules_json = "[]",
            opt custom_rules_json = "[]",
        ) => String bridge_resolve_effective_rules_checked;
        Java_com_qzyrium_vpn_NativeCore_parseBaseRulesFromYaml(opt profile_yaml)
            => String bridge_parse_base_rules_from_yaml;
        Java_com_qzyrium_vpn_NativeCore_mergeRuleOverrides(
            opt base_rules_json = "[]",
            opt custom_rules_json = "[]",
        ) => String bridge_merge_rule_overrides;
        Java_com_qzyrium_vpn_NativeCore_toCustomRules(opt visual_rules_json = "[]")
            => String bridge_to_custom_rules;
        Java_com_qzyrium_vpn_NativeCore_serializeRulesToYaml(opt visual_rules_json = "[]")
            => String bridge_serialize_rules_to_yaml;
        Java_com_qzyrium_vpn_NativeCore_parseYamlToVisualRules(
            opt yaml_text,
            opt base_rules_json = "[]",
        ) => String bridge_parse_yaml_to_visual_rules;
        Java_com_qzyrium_vpn_NativeCore_collectProxyGroupsFromYaml(opt profile_yaml)
            => String bridge_collect_proxy_groups_from_yaml;
        Java_com_qzyrium_vpn_NativeCore_validateCustomTheme(opt raw_json)
            => String bridge_validate_custom_theme_result;
        Java_com_qzyrium_vpn_NativeCore_parseMihomoLogLine(opt line)
            => String bridge_parse_mihomo_log_line;
        Java_com_qzyrium_vpn_NativeCore_checkAppUpdate(
            opt target = "android",
            opt current_version = "0.0.0",
        ) => String bridge_check_app_update;
        Java_com_qzyrium_vpn_NativeCore_checkAppUpdateEx(
            opt target = "android",
            opt current_version = "0.0.0",
            opt preferred_abis_csv,
            opt fallback_proxy,
        ) => String bridge_check_app_update_ex;
        Java_com_qzyrium_vpn_NativeCore_encryptBackupJson(
            req plaintext_json,
            opt password,
        ) => String bridge_encrypt_backup_json;
        Java_com_qzyrium_vpn_NativeCore_decryptBackupJson(
            req raw_json,
            opt password,
        ) => String bridge_decrypt_backup_json;
        Java_com_qzyrium_vpn_NativeCore_downloadGeoFile(
            opt file_name,
            opt dest_dir,
            opt mirror_prefix,
            opt fallback_proxy,
        ) => String bridge_download_geo_file_result;
        Java_com_qzyrium_vpn_NativeCore_coreVersion()
            => StaticStr bridge_core_version;
        Java_com_qzyrium_vpn_NativeCore_serviceCheckPresets()
            => String bridge_service_check_presets;
        Java_com_qzyrium_vpn_NativeCore_sampleThemeTemplate()
            => String bridge_sample_theme_template;
        Java_com_qzyrium_vpn_NativeCore_normalizeMobileBackupJson(
            opt raw_json,
        ) => String bridge_normalize_mobile_backup_json_result;
        Java_com_qzyrium_vpn_NativeCore_localizeCoreError(
            opt raw,
            opt locale = "en",
        ) => String bridge_localize_core_error;
        Java_com_qzyrium_vpn_NativeCore_fetchDirectOrigin()
            => String bridge_fetch_direct_origin;
        Java_com_qzyrium_vpn_NativeCore_fetchSubscription(
            opt url,
            opt user_agent,
            opt hwid_salt,
            opt proxy_url,
        ) => String bridge_fetch_subscription;
        Java_com_qzyrium_vpn_NativeCore_fetchProfileLogo(
            opt url,
            opt cache_dir,
        ) => String bridge_fetch_profile_logo;
        Java_com_qzyrium_vpn_NativeCore_downloadAndSanitizeBackground(
            opt url,
            opt cache_dir,
            opt fallback_proxy,
        ) => String bridge_download_and_sanitize_background;
        Java_com_qzyrium_vpn_NativeCore_sanitizeSettingsJson(
            opt raw_json,
        ) => String bridge_sanitize_settings_json;
    }

    /// # Safety
    /// The JVM must supply a valid JNI environment and local references for this call.
    #[no_mangle]
    pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_classifyServiceCheck(
        mut env: JNIEnv,
        _: JClass,
        target_json: JString,
        status_code: jint,
        body: JString,
        final_url: JString,
        region_hint: JString,
    ) -> jstring {
        jni_catch_string!(env, {
            let target = jni_str_arg!(env, target_json, "{}");
            let body_s = jni_str_arg!(env, body);
            let url_s = jni_str_arg!(env, final_url);
            let region_s = jni_str_arg!(env, region_hint);
            let code = u16::try_from(status_code).unwrap_or(0);
            Some(bridge_classify_service_check(
                &target, code, &body_s, &url_s, &region_s,
            ))
        })
    }

    /// # Safety
    /// The JVM must supply a valid JNI environment and local references for this call.
    #[no_mangle]
    #[allow(clippy::too_many_arguments)]
    pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_resolveGlobeLocations(
        mut env: JNIEnv,
        _: JClass,
        profile_yaml: JString,
        run_dir: JString,
        groups_json: JString,
        nodes_json: JString,
        connections_json: JString,
        origin_json: JString,
        fallback_country: JString,
        mode: JString,
        core_running: jboolean,
    ) -> jstring {
        jni_catch_string!(env, {
            let yaml = jni_str_arg!(env, profile_yaml);
            let dir = jni_str_arg!(env, run_dir);
            let groups = jni_str_arg!(env, groups_json, "[]");
            let nodes = jni_str_arg!(env, nodes_json, "{}");
            let conns = jni_str_arg!(env, connections_json, "[]");
            let origin = jni_str_arg!(env, origin_json);
            let country = jni_str_arg!(env, fallback_country);
            let mode_str = jni_str_arg!(env, mode, "rule");
            Some(bridge_resolve_globe_locations(
                &yaml,
                &dir,
                &groups,
                &nodes,
                &conns,
                &origin,
                &country,
                &mode_str,
                core_running != 0,
            ))
        })
    }

    /// # Safety
    /// The JVM must supply a valid JNI environment and local references for this call.
    #[no_mangle]
    pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_validateExternalUrl(
        mut env: JNIEnv,
        _: JClass,
        url: JString,
        allow_http: jboolean,
    ) -> jstring {
        jni_catch_string!(env, {
            let raw_url = jni_str_arg!(env, url);
            Some(bridge_validate_external_url_result(
                &raw_url,
                allow_http != 0,
            ))
        })
    }

    /// # Safety
    /// The JVM must supply a valid JNI environment and local references for this call.
    #[no_mangle]
    pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_isBlockedIp(
        mut env: JNIEnv,
        _: JClass,
        ip: JString,
    ) -> jboolean {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let blocked = match jstr_checked(&mut env, &ip) {
                Ok(Some(s)) => bridge_is_blocked_ip(&s),
                _ => true,
            };
            jboolean::from(blocked)
        }))
        .unwrap_or(1)
    }

    /// # Safety
    /// The JVM must supply a valid JNI environment and local references for this call.
    #[no_mangle]
    pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_resolveThemePalette(
        mut env: JNIEnv,
        _: JClass,
        preference: JString,
        is_system_dark: jboolean,
        custom_pack_json: JString,
    ) -> jstring {
        jni_catch_string!(env, {
            let pref = jni_str_arg!(env, preference, "dark");
            let custom = jni_str_arg!(env, custom_pack_json);
            Some(bridge_resolve_theme_palette(
                &pref,
                is_system_dark != 0,
                &custom,
            ))
        })
    }

    /// # Safety
    /// The JVM must supply a valid JNI environment and local references for this call.
    #[no_mangle]
    pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_convertSubscriptionWithOptions(
        mut env: JNIEnv,
        _: JClass,
        input: JString,
        include_auto_group: jboolean,
        auto_interval_secs: jint,
        auto_max_candidates: jint,
    ) -> jstring {
        jni_catch_string!(env, {
            let raw = jni_req_str!(env, input);
            let interval = u64::try_from(auto_interval_secs).ok()?;
            let max_nodes = usize::try_from(auto_max_candidates).ok()?;
            bridge_convert_subscription_with_options(
                &raw,
                include_auto_group != 0,
                interval,
                max_nodes,
            )
            .ok()
        })
    }

    /// # Safety
    /// The JVM must supply a valid JNI environment and local references for this call.
    #[no_mangle]
    #[allow(clippy::too_many_arguments)]
    pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_fetchSubscriptionWithOptions(
        mut env: JNIEnv,
        _: JClass,
        url: JString,
        user_agent: JString,
        hwid_salt: JString,
        proxy_url: JString,
        include_auto_group: jboolean,
        auto_interval_secs: jint,
        auto_max_candidates: jint,
    ) -> jstring {
        jni_catch_string!(env, {
            let u = jni_str_arg!(env, url);
            let ua = jni_str_arg!(env, user_agent);
            let salt = jni_str_arg!(env, hwid_salt);
            let proxy = jni_str_arg!(env, proxy_url);
            let interval = u64::try_from(auto_interval_secs).ok()?;
            let max_nodes = usize::try_from(auto_max_candidates).ok()?;
            Some(bridge_fetch_subscription_with_options(
                &u,
                &ua,
                &salt,
                &proxy,
                include_auto_group != 0,
                interval,
                max_nodes,
            ))
        })
    }

    /// # Safety
    /// The JVM must supply a valid JNI environment and local references for this call.
    #[no_mangle]
    pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_runServiceChecks(
        mut env: JNIEnv,
        _: JClass,
        mixed_port: jint,
        node_name: JString,
        targets_json: JString,
    ) -> jstring {
        jni_catch_string!(env, {
            let node = jni_str_arg!(env, node_name);
            let targets = jni_str_arg!(env, targets_json);
            let port = u16::try_from(mixed_port).ok().filter(|&p| p > 0)?;
            Some(bridge_run_service_checks_result(port, &node, &targets))
        })
    }

    /// # Safety
    /// The JVM must supply a valid JNI environment and local references for this call.
    #[no_mangle]
    pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_spawnProcessWithInheritedFd(
        mut env: JNIEnv,
        _: JClass,
        binary_path: JString,
        args_json: JString,
        env_json: JString,
        source_fd: jint,
        target_fd: jint,
    ) -> jstring {
        use std::os::unix::io::{AsRawFd, IntoRawFd};

        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let Ok(Some(bin)) = jstr_checked(&mut env, &binary_path) else {
                return std::ptr::null_mut();
            };
            let args = match jstr_checked(&mut env, &args_json) {
                Ok(Some(s)) => s,
                Ok(None) => "[]".to_string(),
                Err(()) => return std::ptr::null_mut(),
            };
            let envs = match jstr_checked(&mut env, &env_json) {
                Ok(Some(s)) => s,
                Ok(None) => "{}".to_string(),
                Err(()) => return std::ptr::null_mut(),
            };

            match crate::process_fd::spawn_process_with_inherited_fd_owned(
                &bin, &args, &envs, source_fd, target_fd,
            ) {
                Ok(spawned) => {
                    let payload = serde_json::json!({
                        "ok": true,
                        "pid": spawned.pid,
                        "stdoutFd": spawned.stdout_fd.as_raw_fd(),
                    })
                    .to_string();
                    let jstr = to_jstring(&mut env, &payload);
                    if jstr.is_null() {
                        // JVM failed to allocate the return string: kill + reap child and let
                        // `spawned.stdout_fd` drop/close cleanly so nothing leaks.
                        let _ = crate::process_fd::bridge_signal_process(
                            spawned.pid,
                            libc::SIGKILL,
                        );
                        let _ = crate::process_fd::bridge_wait_process_exit(spawned.pid);
                        return std::ptr::null_mut();
                    }
                    let _ = spawned.stdout_fd.into_raw_fd();
                    jstr
                }
                Err(err) => {
                    let payload = serde_json::json!({ "ok": false, "error": err }).to_string();
                    to_jstring(&mut env, &payload)
                }
            }
        }))
        .unwrap_or(std::ptr::null_mut())
    }

    /// # Safety
    /// The JVM must supply a valid JNI environment and local references for this call.
    #[no_mangle]
    pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_waitProcessExit(
        _env: JNIEnv,
        _: JClass,
        pid: jint,
    ) -> jint {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            crate::process_fd::bridge_wait_process_exit(pid)
        }))
        .unwrap_or(-1)
    }

    /// # Safety
    /// The JVM must supply a valid JNI environment and local references for this call.
    #[no_mangle]
    pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_signalProcess(
        _env: JNIEnv,
        _: JClass,
        pid: jint,
        sig: jint,
    ) -> jboolean {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            jboolean::from(crate::process_fd::bridge_signal_process(pid, sig))
        }))
        .unwrap_or(0)
    }
}

#[cfg(target_os = "android")]
pub use jni_exports::*;
