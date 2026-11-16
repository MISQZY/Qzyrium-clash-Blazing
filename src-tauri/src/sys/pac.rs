use anyhow::{bail, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::RwLock;

pub fn generate_pac_script(settings: &serde_json::Value, effective_port: u16) -> Result<String> {
    let raw_host = settings
        .pointer("/sysProxy/host")
        .and_then(|h| h.as_str())
        .unwrap_or("127.0.0.1")
        .trim();
    let host = if raw_host.is_empty() {
        "127.0.0.1".to_string()
    } else if raw_host.contains(':') && !raw_host.starts_with('[') {
        format!("[{}]", raw_host)
    } else {
        raw_host.to_string()
    };

    let custom = settings
        .pointer("/sysProxy/pacScript")
        .and_then(|s| s.as_str())
        .map(|s| s.trim())
        .unwrap_or("");

    if !custom.is_empty() {
        let script = custom
            .replace("{{host}}", &host)
            .replace("{{port}}", &effective_port.to_string())
            .replace("%mixed-port%", &effective_port.to_string());
        if !regex::Regex::new(r"\bFindProxyForURL\s*(?:\(|=)").unwrap().is_match(&script) {
            bail!("PAC script must define FindProxyForURL");
        }
        return Ok(script);
    }

    let default_bypass = [
        "localhost",
        "127.*",
        "10.*",
        "172.16.*",
        "172.17.*",
        "172.18.*",
        "172.19.*",
        "172.20.*",
        "172.21.*",
        "172.22.*",
        "172.23.*",
        "172.24.*",
        "172.25.*",
        "172.26.*",
        "172.27.*",
        "172.28.*",
        "172.29.*",
        "172.30.*",
        "172.31.*",
        "192.168.*",
        "<local>",
    ];

    let bypass_vec: Vec<String> = if let Some(arr) = settings.pointer("/sysProxy/bypass").and_then(|b| b.as_array()) {
        arr.iter().filter_map(|v| v.as_str().map(String::from)).collect()
    } else {
        default_bypass.iter().map(|&s| s.to_string()).collect()
    };

    let bypass_json = serde_json::to_string(&bypass_vec).unwrap_or_else(|_| "[]".into());
    let proxy_target = format!("PROXY {host}:{effective_port}; SOCKS5 {host}:{effective_port}");

    let script = format!(
r#"function FindProxyForURL(url, host) {{
  var bypass = {bypass_json};
  if (isPlainHostName(host)) return "DIRECT";
  for (var i = 0; i < bypass.length; i++) {{
    if (bypass[i] === "<local>" || !bypass[i]) continue;
    if (shExpMatch(host, bypass[i])) return "DIRECT";
  }}
  return "{proxy_target}";
}}"#
    );

    Ok(script)
}

pub struct PacServer {
    port: u16,
    content: Arc<RwLock<String>>,
    running: Arc<AtomicBool>,
    handle: Option<tokio::task::JoinHandle<()>>,
}

impl PacServer {
    pub async fn start(initial_script: String) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let port = addr.port();
        let content = Arc::new(RwLock::new(initial_script));
        let running = Arc::new(AtomicBool::new(true));

        let content_clone = Arc::clone(&content);
        let running_clone = Arc::clone(&running);

        let handle = tokio::spawn(async move {
            loop {
                if !running_clone.load(Ordering::Relaxed) {
                    break;
                }

                let accept_res = tokio::select! {
                    res = listener.accept() => res,
                    _ = tokio::time::sleep(std::time::Duration::from_millis(300)) => continue,
                };

                let (mut socket, _) = match accept_res {
                    Ok(pair) => pair,
                    Err(_) => continue,
                };

                let script_body = content_clone.read().await.clone();

                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = match socket.read(&mut buf).await {
                        Ok(n) if n > 0 => n,
                        _ => return,
                    };

                    let request = String::from_utf8_lossy(&buf[..n]);
                    let path = request
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");

                    if path.starts_with("/proxy.pac") || path == "/" {
                        let body_bytes = script_body.as_bytes();
                        let header = format!(
                            "HTTP/1.1 200 OK\r\n\
                            Content-Type: application/x-ns-proxy-autoconfig\r\n\
                            Content-Length: {}\r\n\
                            Cache-Control: no-cache, no-store, must-revalidate\r\n\
                            Connection: close\r\n\r\n",
                            body_bytes.len()
                        );
                        let _ = socket.write_all(header.as_bytes()).await;
                        let _ = socket.write_all(body_bytes).await;
                    } else {
                        let header = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = socket.write_all(header.as_bytes()).await;
                    }
                    let _ = socket.flush().await;
                });
            }
        });

        Ok(Self {
            port,
            content,
            running,
            handle: Some(handle),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/proxy.pac", self.port)
    }

    pub async fn update_script(&self, new_script: String) {
        let mut w = self.content.write().await;
        *w = new_script;
    }

    pub fn stop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            h.abort();
        }
    }
}

impl Drop for PacServer {
    fn drop(&mut self) {
        self.stop();
    }
}
