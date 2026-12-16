//! Reproducible peak-memory workloads against synthetic local Mihomo responses.
use qzyrium_core::MihomoApiClient;
use std::io::{Read, Write};
use std::net::TcpListener;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let (count, row) = match mode.as_str() {
        "rules" => (
            100_000,
            r#"{"type":"DomainSuffix","payload":"test.example.org","proxy":"DIRECT","size":1}"#,
        ),
        "dashboard" | "connections" => (
            10_000,
            r#"{"id":"connection","metadata":{"type":"Tun","host":"test.example.org","network":"tcp","destinationIP":"192.0.2.1","destinationPort":"443","sourceIP":"127.0.0.1","sourcePort":"1234","process":"browser.exe","processPath":"browser.exe","dnsMode":"normal","destinationGeoIP":null},"chains":["proxy","group"],"upload":256,"download":1024,"rule":"DomainSuffix","start":"2026-01-01T00:00:00Z"}"#,
        ),
        "proxies" => (
            10_000,
            r#"{"type":"Direct","history":[{"delay":123,"time":"2026-01-01T00:00:00Z"}],"udp":true,"hidden":false}"#,
        ),
        _ => anyhow::bail!("Pass rules, dashboard, connections or proxies"),
    };
    let socket = TcpListener::bind("127.0.0.1:0")?;
    let client = MihomoApiClient::new(socket.local_addr()?.port(), None);
    let key = if mode == "dashboard" {
        "connections".to_owned()
    } else {
        mode.clone()
    };
    let server = std::thread::spawn(move || -> std::io::Result<()> {
        let (mut stream, _) = socket.accept()?;
        let _ = stream.read(&mut [0; 2048])?;
        let mut out = std::io::BufWriter::new(stream);
        write!(
            out,
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{{\"{key}\":"
        )?;
        let map = key == "proxies";
        out.write_all(if map { b"{" } else { b"[" })?;
        for i in 0..count {
            if i > 0 {
                out.write_all(b",")?;
            }
            if map {
                write!(out, "\"proxy{i}\":")?;
            }
            out.write_all(row.as_bytes())?;
        }
        out.write_all(if map { b"}}" } else { b"]}" })?;
        out.flush()
    });
    let rows = match mode.as_str() {
        "rules" => client.get_rules().await?.len(),
        "dashboard" => client
            .get_connection_usage()
            .await?
            .connections
            .unwrap_or_default()
            .len(),
        "connections" => client.get_connections_snapshot().await?.connections.len(),
        _ => client.get_proxies().await?.1.len(),
    };
    server.join().unwrap()?;
    assert_eq!(rows, count);
    // Let an external sampler read the OS peak even for very short runs.
    std::thread::sleep(std::time::Duration::from_millis(250));
    Ok(())
}
