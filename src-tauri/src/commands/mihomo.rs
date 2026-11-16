use crate::commands::AppState;
use crate::core::CoreState;
use serde_json::Value;

fn delay_options(payload: &[Value], settings: &Value) -> Result<(String, u64), String> {
    let url = payload.get(1).and_then(Value::as_str)
        .or_else(|| settings["general"]["delayTestUrl"].as_str())
        .filter(|url| !url.trim().is_empty())
        .unwrap_or("https://www.gstatic.com/generate_204");
    let parsed = reqwest::Url::parse(url).map_err(|_| "Invalid latency test URL")?;
    if !["http", "https"].contains(&parsed.scheme()) { return Err("Latency test URL must use HTTP or HTTPS".into()); }
    let timeout = payload.get(2).and_then(Value::as_u64)
        .or_else(|| settings["general"]["delayTestTimeout"].as_u64()).unwrap_or(5000);
    if !(100..=60000).contains(&timeout) { return Err("Invalid latency test timeout: expected 100 to 60000 ms".into()); }
    Ok((url.to_string(), timeout))
}

pub async fn handle(
    channel: &str,
    payload: &[Value],
    state: &AppState,
) -> Result<Option<Value>, String> {
    match channel {
        "mihomo:get-configs" => {
            let (mixed, _, _, _) = state.settings_service.get_core_ports().await;
            if state.process_mgr.get_state().await != CoreState::Running {
                return Ok(Some(serde_json::json!({
                    "port": mixed,
                    "socks-port": 0,
                    "mixed-port": mixed,
                    "mode": "rule",
                    "log-level": "info"
                })));
            }
            let client = state.api_client.lock().await.clone();
            match client.get_configs().await {
                Ok(cfg) => Ok(Some(cfg)),
                Err(_) => Ok(Some(serde_json::json!({
                    "port": mixed,
                    "socks-port": 0,
                    "mixed-port": mixed,
                    "mode": "rule",
                    "log-level": "info"
                }))),
            }
        }
        "mihomo:get-effective-core" | "mihomo:get-config-preview" => {
            let mut settings = state.settings_service.get_value().await;
            if let Some(patch) = payload.first().filter(|p| !p.is_null()) {
                crate::settings::deep_merge(&mut settings, patch);
            }
            let profile = state.profile_repo.get_active().await;
            let original = match &profile {
                Some(profile) => state.profile_repo.get_raw_config(&profile.id).await
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| format!("Profile file is missing: {}", profile.name))?,
                None => String::new(),
            };
            let mut builder = crate::core::config_builder::ActiveConfigBuilder::from_settings(settings);
            if let Some(profile) = &profile {
                let rules = state.profile_repo.get_custom_rules(&profile.id).await.map_err(|e| e.to_string())?;
                builder = builder.with_rules(rules);
            }
            if channel == "mihomo:get-effective-core" {
                Ok(Some(builder.effective_values(&original).map_err(|e| e.to_string())?))
            } else {
                let effective = builder.render(&original).map_err(|e| e.to_string())?;
                Ok(Some(serde_json::json!({
                    "profileName": profile.map(|p| p.name), "original": original, "effective": effective
                })))
            }
        }
        "mihomo:patch-configs" => {
            if state.process_mgr.get_state().await == CoreState::Running {
                let patch = payload.first().cloned().unwrap_or(Value::Null);
                let client = state.api_client.lock().await.clone();
                client.patch_configs(patch).await.map_err(|e| e.to_string())?;
            }
            Ok(Some(Value::Null))
        }
        "mihomo:get-proxies" => {
            if state.process_mgr.get_state().await != CoreState::Running {
                if let Some(active) = state.profile_repo.get_active().await {
                    if let Ok(Some(yaml)) = state.profile_repo.get_raw_config(&active.id).await {
                        return Ok(Some(crate::core::config_builder::parse_offline_proxies(&yaml)));
                    }
                }
                return Ok(Some(serde_json::json!({})));
            }
            let client = state.api_client.lock().await.clone();
            match client.get_proxies().await {
                Ok(proxies) => Ok(Some(proxies)),
                Err(_) => {
                    if let Some(active) = state.profile_repo.get_active().await {
                        if let Ok(Some(yaml)) = state.profile_repo.get_raw_config(&active.id).await {
                            return Ok(Some(crate::core::config_builder::parse_offline_proxies(&yaml)));
                        }
                    }
                    Ok(Some(serde_json::json!({})))
                }
            }
        }
        "mihomo:select-proxy" => {
            let group = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let proxy = payload.get(1).and_then(|v| v.as_str()).unwrap_or_default();
            if state.process_mgr.get_state().await == CoreState::Running {
                let client = state.api_client.lock().await.clone();
                client.select_proxy(group, proxy).await.map_err(|e| e.to_string())?;
                if state.settings_service.get_value().await["general"]["autoCloseConnection"]
                    .as_bool()
                    .unwrap_or(false)
                {
                    let _ = client.close_all_connections().await;
                }
            }
            Ok(Some(Value::Null))
        }
        "mihomo:test-delay" => {
            if state.process_mgr.get_state().await != CoreState::Running {
                return Ok(Some(serde_json::json!(0)));
            }
            let name = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let settings = state.settings_service.get_value().await;
            let (url, timeout) = delay_options(payload, &settings)?;
            let client = state.api_client.lock().await.clone();
            let delay = client.test_delay(name, Some(&url), Some(timeout)).await.map_err(|e| e.to_string())?;
            Ok(Some(serde_json::json!(delay)))
        }
        "mihomo:check-services" => {
            let name = payload.first().and_then(|v| v.as_str()).ok_or("Proxy name must be a string")?;
            let client = state.api_client.lock().await.clone();
            let res = client.check_services(name).await.map_err(|e| e.to_string())?;
            Ok(Some(res))
        }
        "mihomo:get-rules" => {
            if state.process_mgr.get_state().await != CoreState::Running {
                return Ok(Some(serde_json::json!([])));
            }
            let client = state.api_client.lock().await.clone();
            match client.get_rules().await {
                Ok(rules) => Ok(Some(rules)),
                Err(_) => Ok(Some(serde_json::json!([]))),
            }
        }
        "mihomo:get-connections" => {
            if state.process_mgr.get_state().await != CoreState::Running {
                return Ok(Some(serde_json::json!({
                    "downloadTotal": 0,
                    "uploadTotal": 0,
                    "connections": []
                })));
            }
            let client = state.api_client.lock().await.clone();
            match client.get_connections().await {
                Ok(conns) => Ok(Some(conns)),
                Err(_) => Ok(Some(serde_json::json!({
                    "downloadTotal": 0,
                    "uploadTotal": 0,
                    "connections": []
                }))),
            }
        }
        "mihomo:get-providers" => {
            if state.process_mgr.get_state().await != CoreState::Running {
                return Ok(Some(serde_json::json!([])));
            }
            let kind = payload.first().and_then(|v| v.as_str()).unwrap_or("proxy");
            let client = state.api_client.lock().await.clone();
            match client.get_providers(kind).await {
                Ok(prov) => Ok(Some(prov)),
                Err(_) => Ok(Some(serde_json::json!([]))),
            }
        }
        "mihomo:update-provider" => {
            if state.process_mgr.get_state().await == CoreState::Running {
                let kind = payload.get(0).and_then(|v| v.as_str()).unwrap_or("proxy");
                let name = payload.get(1).and_then(|v| v.as_str()).unwrap_or_default();
                let client = state.api_client.lock().await.clone();
                client.update_provider(kind, name).await.map_err(|e| e.to_string())?;
            }
            Ok(Some(Value::Null))
        }
        "mihomo:close-connection" => {
            if state.process_mgr.get_state().await == CoreState::Running {
                let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
                let client = state.api_client.lock().await.clone();
                let _ = client.close_connection(id).await;
            }
            Ok(Some(Value::Null))
        }
        "mihomo:close-all-connections" => {
            if state.process_mgr.get_state().await == CoreState::Running {
                let client = state.api_client.lock().await.clone();
                let _ = client.close_all_connections().await;
            }
            Ok(Some(Value::Null))
        }
        "mihomo:get-globe-locations" => {
            let locs = state.globe_resolver.get_locations(state).await;
            Ok(Some(serde_json::to_value(locs).unwrap_or(Value::Null)))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn latency_tests_honor_preferences_and_explicit_overrides() {
        let settings = json!({"general": {"delayTestUrl": "https://example.com/check", "delayTestTimeout": 15000}});
        assert_eq!(delay_options(&[json!("node"), Value::Null, Value::Null], &settings).unwrap(),
            ("https://example.com/check".into(), 15000));
        assert_eq!(delay_options(&[json!("node"), json!("http://example.org/"), json!(1000)], &settings).unwrap(),
            ("http://example.org/".into(), 1000));
        for timeout in [0, 99, 60001] {
            assert!(delay_options(&[json!("node"), Value::Null, json!(timeout)], &settings).is_err());
        }
        assert!(delay_options(&[json!("node"), json!("file:///secret")], &settings).is_err());
    }
}
