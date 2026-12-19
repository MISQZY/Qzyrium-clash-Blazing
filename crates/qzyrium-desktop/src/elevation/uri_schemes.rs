/// Register per-user URI schemes (`clash://`, `clash-meta://`, `clashmeta://`, `qzyrium://`, `mihomo://`)
/// so browser deep links open Qzyrium directly. Skipped for portable and sandboxed runs.
pub fn register_uri_schemes() {
    #[cfg(windows)]
    {
        if std::env::args_os().skip(1).any(|a| a == "--portable")
            || std::env::var_os("QZYRIUM_USER_DATA").is_some_and(|v| !v.is_empty())
        {
            return;
        }
        use winreg::enums::*;
        use winreg::RegKey;

        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let exe_str = exe.to_string_lossy().to_string();
        let command = format!("\"{}\" \"%1\"", exe_str);
        let icon_val = format!("\"{}\",0", exe_str);
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Some(exe_name) = exe.file_name().and_then(|n| n.to_str()) {
            let app_key_path = format!(r"Software\Classes\Applications\{}", exe_name);
            if let Ok((app_key, _)) = hkcu.create_subkey(&app_key_path) {
                let _ = app_key.set_value("FriendlyAppName", &crate::PRODUCT_NAME);
            }
        }
        for raw_scheme in qzyrium_core::DEEP_LINK_SCHEMES {
            let scheme = raw_scheme.trim_end_matches("://");
            let base = format!(r"Software\Classes\{}", scheme);
            let Ok((scheme_key, _)) = hkcu.create_subkey(&base) else {
                continue;
            };
            let _ = scheme_key.set_value(
                "",
                &format!("URL:{} ({}) Protocol", crate::PRODUCT_NAME, scheme),
            );
            let _ = scheme_key.set_value("URL Protocol", &"");
            if let Ok((icon_key, _)) = hkcu.create_subkey(format!(r"{}\DefaultIcon", base)) {
                let _ = icon_key.set_value("", &icon_val);
            }
            if let Ok((cmd_key, _)) = hkcu.create_subkey(format!(r"{}\shell\open\command", base)) {
                let current: String = cmd_key.get_value("").unwrap_or_default();
                if current != command {
                    let _ = cmd_key.set_value("", &command);
                }
            }
        }
    }
}
