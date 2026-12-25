use anyhow::Result;
pub use qzyrium_core::pac::{generate_default_pac_script, render_custom_pac_script};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tracing::{info, warn};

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
    script: Arc<RwLock<Arc<str>>>,
    _shutdown: tokio::sync::oneshot::Sender<()>,
}

impl PacServer {
    pub async fn start(initial_script: String) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let script: Arc<RwLock<Arc<str>>> = Arc::new(RwLock::new(Arc::from(initial_script)));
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
                        let script_for_req = script_ref.clone();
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
                            let _ = tokio::time::timeout(Duration::from_secs(3), async {
                                if !host_ok {
                                    let _ = stream
                                        .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                                        .await;
                                } else if matches!(method, "GET" | "HEAD") && path == "/proxy.pac" {
                                    let body: Arc<str> = script_for_req
                                        .read()
                                        .map(|s| Arc::clone(&*s))
                                        .unwrap_or_else(|_| Arc::from(""));
                                    let head = format!(
                                        "HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
                                        body.len()
                                    );
                                    if stream.write_all(head.as_bytes()).await.is_ok()
                                        && method == "GET"
                                    {
                                        let _ = stream.write_all(body.as_bytes()).await;
                                    }
                                } else {
                                    let _ = stream
                                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                                        .await;
                                }
                            })
                            .await;
                            let _ = stream.shutdown().await;
                        });
                    }
                }
            }
        });

        info!(
            "PAC HTTP server started on http://127.0.0.1:{}/proxy.pac",
            port
        );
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
            *guard = Arc::from(new_script);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpStream;

    #[tokio::test]
    async fn pac_server_enforces_host_header_and_serves_pac() {
        let server = PacServer::start("function FindProxyForURL(u,h){return 'DIRECT';}".into())
            .await
            .unwrap();
        let port = server.port;

        // Valid loopback Host header succeeds
        let mut ok_stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        ok_stream
            .write_all(
                format!("GET /proxy.pac HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes(),
            )
            .await
            .unwrap();
        let mut resp = String::new();
        ok_stream.read_to_string(&mut resp).await.unwrap();
        assert!(resp.starts_with("HTTP/1.1 200 OK"), "got: {resp}");
        assert!(resp.contains("FindProxyForURL"));

        // DNS-rebinding Host header is rejected with 403
        let mut bad_stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        bad_stream
            .write_all(
                format!("GET /proxy.pac HTTP/1.1\r\nHost: attacker.example:{port}\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
        let mut bad_resp = String::new();
        bad_stream.read_to_string(&mut bad_resp).await.unwrap();
        assert!(
            bad_resp.starts_with("HTTP/1.1 403 Forbidden"),
            "got: {bad_resp}"
        );

        // Unknown path returns 404
        let mut nf_stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        nf_stream
            .write_all(format!("GET /other HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut nf_resp = String::new();
        nf_stream.read_to_string(&mut nf_resp).await.unwrap();
        assert!(
            nf_resp.starts_with("HTTP/1.1 404 Not Found"),
            "got: {nf_resp}"
        );
    }
}
