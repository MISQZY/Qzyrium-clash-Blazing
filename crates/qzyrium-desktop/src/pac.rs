use anyhow::{bail, Result};
use qzyrium_core::net::format_host_port;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tracing::{info, warn};

pub fn generate_default_pac_script(host: &str, port: u16, bypass: &[String]) -> String {
    let safe_host = host
        .trim()
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '-' | '_'))
        .then(|| host.trim())
        .filter(|h| !h.is_empty())
        .unwrap_or("127.0.0.1");
    let conditions: Vec<String> = bypass
        .iter()
        .filter(|b| !b.is_empty() && b.as_str() != "<local>")
        .map(|pattern| {
            let escaped = serde_json::to_string(pattern).unwrap_or_else(|_| "\"\"".to_string());
            format!("shExpMatch(host, {})", escaped)
        })
        .collect();
    let bypass_expr = if conditions.is_empty() {
        "isPlainHostName(host)".to_string()
    } else {
        format!("isPlainHostName(host) || {}", conditions.join(" || "))
    };
    let endpoint = format_host_port(safe_host, port);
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

fn is_allowed_pac_host(header_val: &str, port: u16) -> bool {
    let trimmed = header_val.trim().to_ascii_lowercase();
    let expected_ip = format!("127.0.0.1:{port}");
    let expected_local = format!("localhost:{port}");
    trimmed == expected_ip
        || trimmed == expected_local
        || trimmed == "127.0.0.1"
        || trimmed == "localhost"
}

fn extract_host_header(raw_req: &str) -> Option<&str> {
    for line in raw_req.lines().skip(1) {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("host") {
                return Some(value.trim());
            }
        }
    }
    None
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

        let sem = Arc::new(tokio::sync::Semaphore::new(32));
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
                        let Ok(permit) = sem.clone().try_acquire_owned() else {
                            let _ = stream.shutdown().await;
                            continue;
                        };
                        let body = script_ref.read().map(|s| s.clone()).unwrap_or_default();
                        tokio::spawn(async move {
                            let _permit = permit;
                            let mut buf = [0u8; 2048];
                            let mut total = 0usize;
                            let read_ok = tokio::time::timeout(Duration::from_secs(3), async {
                                while total < buf.len() {
                                    let n = stream.read(&mut buf[total..]).await.unwrap_or(0);
                                    if n == 0 {
                                        break;
                                    }
                                    total += n;
                                    if buf[..total].windows(4).any(|w| w == b"\r\n\r\n") {
                                        break;
                                    }
                                }
                                total > 0
                            })
                            .await
                            .unwrap_or(false);
                            if !read_ok {
                                return;
                            }
                            let raw_req = std::str::from_utf8(&buf[..total]).unwrap_or("");
                            let host_ok = extract_host_header(raw_req)
                                .is_some_and(|h| is_allowed_pac_host(h, port));
                            let req_line = raw_req.lines().next().unwrap_or("");
                            let mut parts = req_line.split_whitespace();
                            let method = parts.next().unwrap_or("");
                            let path = parts.next().unwrap_or("").split('?').next().unwrap_or("");
                            let resp = if !host_ok {
                                "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                            } else if matches!(method, "GET" | "HEAD") && path == "/proxy.pac" {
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

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpStream;

    #[test]
    fn pac_script_escapes_bypass_patterns_and_validates_custom() {
        let script = generate_default_pac_script(
            "127.0.0.1",
            7895,
            &["localhost".into(), r#"evil");alert(1);//"#.into()],
        );
        assert!(script.contains("PROXY 127.0.0.1:7895; SOCKS5 127.0.0.1:7895"));
        assert!(script.contains(r#"shExpMatch(host, "evil\");alert(1);//")"#));
        assert!(render_custom_pac_script(
            "function FindProxyForURL(url, host) { return \"PROXY {{host}}:{{port}}\"; }",
            "127.0.0.1",
            7895
        )
        .unwrap()
        .contains("127.0.0.1:7895"));
        assert!(render_custom_pac_script("function nope() {}", "127.0.0.1", 7895).is_err());
    }

    #[tokio::test]
    async fn pac_server_enforces_host_header_and_serves_pac() {
        let server = PacServer::start("function FindProxyForURL(u,h){return 'DIRECT';}".into())
            .await
            .unwrap();
        let port = server.port;

        // Valid loopback Host header succeeds
        let mut ok_stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        ok_stream
            .write_all(format!("GET /proxy.pac HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut resp = String::new();
        ok_stream.read_to_string(&mut resp).await.unwrap();
        assert!(resp.starts_with("HTTP/1.1 200 OK"), "got: {resp}");
        assert!(resp.contains("FindProxyForURL"));

        // DNS-rebinding Host header is rejected with 403
        let mut bad_stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        bad_stream
            .write_all(format!("GET /proxy.pac HTTP/1.1\r\nHost: attacker.example:{port}\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut bad_resp = String::new();
        bad_stream.read_to_string(&mut bad_resp).await.unwrap();
        assert!(bad_resp.starts_with("HTTP/1.1 403 Forbidden"), "got: {bad_resp}");

        // Unknown path returns 404
        let mut nf_stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        nf_stream
            .write_all(format!("GET /other HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut nf_resp = String::new();
        nf_stream.read_to_string(&mut nf_resp).await.unwrap();
        assert!(nf_resp.starts_with("HTTP/1.1 404 Not Found"), "got: {nf_resp}");
    }
}
