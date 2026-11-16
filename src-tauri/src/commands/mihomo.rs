use crate::commands::AppState;
use crate::core::CoreState;
use serde_json::Value;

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
            let client = state.api_client.lock().await;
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
        "mihomo:get-effective-core" => {
            let (mixed, controller, _, _) = state.settings_service.get_core_ports().await;
            Ok(Some(serde_json::json!({
                "mixedPort": mixed,
                "controllerPort": controller,
                "mode": "rule",
                "logLevel": "info"
            })))
        }
        "mihomo:get-config-preview" => {
            let config_path = state.data_dir.join("active-config.yaml");
            let content = std::fs::read_to_string(config_path).unwrap_or_default();
            Ok(Some(serde_json::json!({ "preview": content })))
        }
        "mihomo:patch-configs" => {
            if state.process_mgr.get_state().await == CoreState::Running {
                let patch = payload.first().cloned().unwrap_or(Value::Null);
                let client = state.api_client.lock().await;
                let _ = client.patch_configs(patch).await;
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
            let client = state.api_client.lock().await;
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
                let client = state.api_client.lock().await;
                let _ = client.select_proxy(group, proxy).await;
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
            let url = payload.get(1).and_then(|v| v.as_str());
            let timeout = payload.get(2).and_then(|v| v.as_u64());
            let client = state.api_client.lock().await;
            let delay = client.test_delay(name, url, timeout).await.unwrap_or(0);
            Ok(Some(serde_json::json!(delay)))
        }
        "mihomo:get-rules" => {
            if state.process_mgr.get_state().await != CoreState::Running {
                return Ok(Some(serde_json::json!([])));
            }
            let client = state.api_client.lock().await;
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
            let client = state.api_client.lock().await;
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
            let client = state.api_client.lock().await;
            match client.get_providers(kind).await {
                Ok(prov) => Ok(Some(prov)),
                Err(_) => Ok(Some(serde_json::json!([]))),
            }
        }
        "mihomo:update-provider" => {
            if state.process_mgr.get_state().await == CoreState::Running {
                let kind = payload.get(0).and_then(|v| v.as_str()).unwrap_or("proxy");
                let name = payload.get(1).and_then(|v| v.as_str()).unwrap_or_default();
                let client = state.api_client.lock().await;
                let _ = client.update_provider(kind, name).await;
            }
            Ok(Some(Value::Null))
        }
        "mihomo:close-connection" => {
            if state.process_mgr.get_state().await == CoreState::Running {
                let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
                let client = state.api_client.lock().await;
                let _ = client.close_connection(id).await;
            }
            Ok(Some(Value::Null))
        }
        "mihomo:close-all-connections" => {
            if state.process_mgr.get_state().await == CoreState::Running {
                let client = state.api_client.lock().await;
                let _ = client.close_all_connections().await;
            }
            Ok(Some(Value::Null))
        }
        "mihomo:get-globe-locations" => Ok(Some(serde_json::json!({
            "locations": [],
            "routes": []
        }))),
        _ => Ok(None),
    }
}
