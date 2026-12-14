use anyhow::Result;
use std::sync::{Arc, RwLock};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tracing::info;

pub fn generate_default_pac_script(host: &str, port: u16, bypass: &[String]) -> String {
    let conditions: Vec<String> = bypass
        .iter()
        .filter(|b| !b.is_empty() && b.as_str() != "<local>")
        .map(|pattern| {
            let escaped = pattern.replace('\\', "\\\\").replace('"', "\\\"");
            format!("shExpMatch(host, \"{}\")", escaped)
        })
        .collect();
    let bypass_expr = if conditions.is_empty() {
        "isPlainHostName(host)".to_string()
    } else {
        format!("isPlainHostName(host) || {}", conditions.join(" || "))
    };
    format!(
        "function FindProxyForURL(url, host) {{\n  if ({}) {{\n    return \"DIRECT\";\n  }}\n  return \"PROXY {}:{}; SOCKS5 {}:{}; DIRECT\";\n}}\n",
        bypass_expr, host, port, host, port
    )
}

/// Lightweight local HTTP server serving `/proxy.pac`.
pub struct PacServer {
    port: u16,
    script: Arc<RwLock<String>>,
    _shutdown: tokio::sync::oneshot::Sender<()>,
}

impl PacServer {
    pub async fn start(initial_script: String) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let script = Arc::new(RwLock::new(initial_script));
        let script_ref = script.clone();
        let (tx, mut rx) = tokio::sync::oneshot::channel::<()>();

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut rx => break,
                    accept = listener.accept() => {
                        let Ok((mut stream, _)) = accept else { break };
                        let body = script_ref.read().map(|s| s.clone()).unwrap_or_default();
                        tokio::spawn(async move {
                            let mut buf = [0u8; 1024];
                            let _ = stream.read(&mut buf).await;
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            );
                            let _ = stream.write_all(resp.as_bytes()).await;
                            let _ = stream.shutdown().await;
                        });
                    }
                }
            }
        });

        info!("PAC HTTP server started on http://127.0.0.1:{}/proxy.pac", port);
        Ok(Self {
            port,
            script,
            _shutdown: tx,
        })
    }

    pub fn pac_url(&self) -> String {
        format!("http://127.0.0.1:{}/proxy.pac", self.port)
    }

    pub fn update_script(&self, new_script: String) {
        if let Ok(mut guard) = self.script.write() {
            *guard = new_script;
        }
    }
}
