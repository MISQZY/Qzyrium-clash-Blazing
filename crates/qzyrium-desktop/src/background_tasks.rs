use crate::events::AppEvent;
use qzyrium_core::MihomoApiClient;
use serde_json::json;
use std::sync::Arc;
use tao::event_loop::EventLoopProxy;
use tokio::time::{sleep, Duration};

pub fn spawn_background_streams(
    api_client: Arc<MihomoApiClient>,
    event_proxy: EventLoopProxy<AppEvent>,
) {
    // Traffic Stream
    let mut traffic_rx = api_client.start_traffic_stream();
    let proxy_traffic = event_proxy.clone();
    tokio::spawn(async move {
        while traffic_rx.changed().await.is_ok() {
            let (up, down) = {
                let s = traffic_rx.borrow();
                (s.up, s.down)
            };
            let payload = json!({
                "up": up,
                "down": down,
            });
            let script = format!("window.__qzyrium_ipc_emit('event:traffic', {});", payload);
            let _ = proxy_traffic.send_event(AppEvent::EvaluateScript(script));
            sleep(Duration::from_millis(500)).await;
        }
    });

    // Logs Stream
    let mut logs_rx = api_client.start_logs_stream();
    let proxy_logs = event_proxy;
    tokio::spawn(async move {
        while let Ok(log) = logs_rx.recv().await {
            let payload = json!([{
                "type": log.log_type,
                "payload": log.payload,
                "time": log.time,
                "source": "mihomo"
            }]);
            let script = format!("window.__qzyrium_ipc_emit('event:log', {});", payload);
            let _ = proxy_logs.send_event(AppEvent::EvaluateScript(script));
        }
    });
}
