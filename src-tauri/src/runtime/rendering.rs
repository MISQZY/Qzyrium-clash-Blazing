use serde_json::Value;

pub fn browser_arguments(settings: &Value, existing: &str) -> String {
    let mut arguments = existing.trim().to_string();
    let mut add = |argument: &str| {
        if !arguments
            .split_whitespace()
            .any(|current| current == argument)
        {
            if !arguments.is_empty() {
                arguments.push(' ');
            }
            arguments.push_str(argument);
        }
    };
    if settings["general"]["disableGpu"] == true {
        add("--disable-gpu");
        add("--disable-gpu-compositing");
    }
    if settings["general"]["lowMemoryMode"] == true {
        add("--disk-cache-size=16777216");
        add("--media-cache-size=0");
    }
    arguments
}

pub fn configure(settings: &Value) {
    #[cfg(windows)]
    {
        let current = std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").unwrap_or_default();
        let arguments = browser_arguments(settings, &current);
        if !arguments.is_empty() {
            std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", arguments);
        }
    }
    #[cfg(target_os = "linux")]
    if settings["general"]["disableGpu"] == true {
        std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn rendering_preferences_preserve_debug_flags_and_do_not_duplicate_switches() {
        let settings = json!({"general":{"disableGpu":true,"lowMemoryMode":true}});
        let first = browser_arguments(&settings, "--remote-debugging-port=9123");
        assert!(first.contains("--remote-debugging-port=9123"));
        assert!(first.contains("--disable-gpu"));
        assert!(first.contains("--disk-cache-size=16777216"));
        assert_eq!(browser_arguments(&settings, &first), first);
        assert_eq!(browser_arguments(&json!({}), ""), "");
    }
}
