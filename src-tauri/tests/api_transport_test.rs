use qzyrium_clash_lib::core::MihomoApiClient;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use std::time::Duration;
use futures_util::SinkExt;

async fn http_response(status: &str, body: &str) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let response = format!("HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", status, body.len(), body);
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buf = [0; 4096];
        let _bytes_read = stream.read(&mut buf).await.unwrap();
        stream.write_all(response.as_bytes()).await.unwrap();
    });
    port
}

#[tokio::test]
async fn rest_rejects_http_errors_and_missing_measurements() {
    let port = http_response("401 Unauthorized", r#"{"message":"Unauthorized"}"#).await;
    let client = MihomoApiClient::new(port, None);
    assert!(client.get_version().await.unwrap_err().to_string().contains("401"));
    let port = http_response("200 OK", r#"{"message":"no measurement"}"#).await;
    let client = MihomoApiClient::new(port, None);
    assert!(client.test_delay("DIRECT", None, None).await.is_err());
}

#[tokio::test]
async fn mixed_port_uses_running_configuration_and_rejects_invalid_ports() {
    let port = http_response("200 OK", r#"{"mixed-port":8123}"#).await;
    assert_eq!(MihomoApiClient::new(port, None).get_mixed_port().await.unwrap(), 8123);
    for body in [r#"{}"#, r#"{"mixed-port":0}"#, r#"{"mixed-port":65536}"#, r#"{"mixed-port":-1}"#] {
        let port = http_response("200 OK", body).await;
        assert!(MihomoApiClient::new(port, None).get_mixed_port().await.is_err());
    }
}

#[tokio::test]
async fn empty_core_collections_are_arrays_in_the_renderer_contract() {
    let port = http_response("200 OK", r#"{"connections":null,"uploadTotal":0,"downloadTotal":0}"#).await;
    let client = MihomoApiClient::new(port, None);
    assert_eq!(client.get_connections().await.unwrap()["connections"], serde_json::json!([]));
    let port = http_response("200 OK", r#"{"rules":null}"#).await;
    assert_eq!(MihomoApiClient::new(port, None).get_rules().await.unwrap(), serde_json::json!([]));
}

#[tokio::test]
async fn providers_return_only_summary_metadata() {
    let port = http_response("200 OK", r#"{"providers":{"subscription":{"vehicleType":"HTTP","updatedAt":"2026-11-16","proxies":[{"name":"secret node","password":"private-password"}]}}}"#).await;
    let client = MihomoApiClient::new(port, None);
    let result = client.get_providers("proxies").await.unwrap();
    assert_eq!(result[0]["name"], "subscription");
    assert_eq!(result[0]["itemCount"], 1);
    assert_eq!(result[0]["vehicleType"], "HTTP");
    assert!(!result.to_string().contains("private-password"));
    assert!(client.get_providers("invalid").await.is_err());
}

#[tokio::test]
async fn traffic_retargets_an_open_socket_and_encodes_authentication() {
    let first = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let second = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut client = MihomoApiClient::new(first.local_addr().unwrap().port(), None);
    let (tx, mut rx) = broadcast::channel(8);
    client.start_traffic_ws(tx);
    let initial = tokio::spawn(async move {
        let (socket, _) = first.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(socket).await.unwrap();
        ws.send(tokio_tungstenite::tungstenite::Message::Text(r#"{"up":1,"down":2}"#.into())).await.unwrap();
        // Keep the first connection open until the client switches targets.
        use futures_util::StreamExt;
        while ws.next().await.is_some() {}
    });
    assert_eq!(tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap().unwrap()["up"], 1);
    client.update_target(second.local_addr().unwrap().port(), Some("a&b ?#/%".into()));
    let replacement = tokio::spawn(async move {
        let (socket, _) = second.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_hdr_async(socket,
            |request: &tokio_tungstenite::tungstenite::handshake::server::Request, response| {
                assert_eq!(request.uri().query(), Some("token=a%26b%20%3F%23%2F%25"));
                Ok(response)
            }).await.unwrap();
        ws.send(tokio_tungstenite::tungstenite::Message::Text(r#"{"up":3,"down":4}"#.into())).await.unwrap();
    });
    assert_eq!(tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap().unwrap()["down"], 4);
    replacement.await.unwrap();
    drop(client);
    initial.abort();
}

#[tokio::test]
async fn service_checks_share_a_bounded_parallel_request_budget() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = MihomoApiClient::new(listener.local_addr().unwrap().port(), None);
    let server = tokio::spawn(async move {
        for _ in 0..2 {
            let mut sockets = Vec::new();
            // Require three outstanding requests before replying: serial checks cannot pass.
            for _ in 0..3 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = [0; 4096];
                let _bytes_read = socket.read(&mut request).await.unwrap();
                sockets.push(socket);
            }
            for mut socket in sockets {
                socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: close\r\n\r\n{\"delay\":42}").await.unwrap();
            }
        }
    });
    let result = tokio::time::timeout(Duration::from_secs(3), client.check_services("DIRECT")).await.unwrap().unwrap();
    assert_eq!(result.as_array().unwrap().len(), 6);
    assert!(result.as_array().unwrap().iter().all(|item| item["delay"] == 42));
    server.await.unwrap();
}
