use anyhow::{bail, Result};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tracing::{info, warn};

fn format_host_port(host: &str, port: u16) -> String {
    let trimmed = host.trim();
    if trimmed.contains(':') && !trimmed.starts_with('[') {
        format!("[{}]:{}", trimmed, port)
    } else {
        format!("{}:{}", trimmed, port)
    }
}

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
    let endpoint = format_host_port(host, port);
    format!(
        "function FindProxyForURL(url, host) {{\n  if ({}) {{\n    return \"DIRECT\";\n  }}\n  return \"PROXY {}; SOCKS5 {}\";\n}}\n",
        bypass_expr, endpoint, endpoint
    )
}

/// Render and validate a custom PAC script, substituting `{{host}}`, `{{port}}`, and `%mixed-port%`.
pub fn render_custom_pac_script(template: &str, host: &str, port: u16) -> Result<String> {
    let port_str = port.to_string();
    let rendered = template
        .replace("{{host}}", host.trim())
        .replace("{{port}}", &port_str)
        .replace("%mixed-port%", &port_str);
    if !rendered.contains("FindProxyForURL") {
        bail!("Custom PAC script must define FindProxyForURL(url, host)");
    }
    Ok(rendered)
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
                        let (mut stream, _) = match accept {
                            Ok(pair) => pair,
                            Err(e) => {
                                warn!("PAC server accept error: {e}");
                                tokio::time::sleep(Duration::from_millis(50)).await;
                                continue;
                            }
                        };
                        let body = script_ref.read().map(|s| s.clone()).unwrap_or_default();
                        tokio::spawn(async move {
                            let mut buf = [0u8; 2048];
                            let n = match tokio::time::timeout(
                                Duration::from_secs(3),
                                stream.read(&mut buf),
                            )
                            .await
                            {
                                Ok(Ok(n)) if n > 0 => n,
                                _ => return,
                            };
                            let req_line = std::str::from_utf8(&buf[..n])
                                .unwrap_or("")
                                .lines()
                                .next()
                                .unwrap_or("");
                            let mut parts = req_line.split_whitespace();
                            let method = parts.next().unwrap_or("");
                            let path = parts.next().unwrap_or("").split('?').next().unwrap_or("");
                            let resp = if matches!(method, "GET" | "HEAD") && path == "/proxy.pac" {
                                let head = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
                                    body.len()
                                );
                                if method == "HEAD" {
                                    head
                                } else {
                                    format!("{head}{body}")
                                }
                            } else {
                                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                            };
                            let _ = tokio::time::timeout(
                                Duration::from_secs(3),
                                stream.write_all(resp.as_bytes()),
                            )
                            .await;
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
