use crate::hooks::CoreEpoch;
use futures_util::{SinkExt, StreamExt};
use std::future::Future;
use std::time::Duration;
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::Message;

pub(crate) enum WsControl {
    Continue,
    Stop,
}

fn redact_ws_url(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}

/// Append `?token=...` or `&token=...` to a Mihomo WebSocket URL when `secret` is non-empty.
pub(crate) fn append_ws_token(url: &mut String, secret: Option<&str>, has_query: bool) {
    if let Some(sec) = secret {
        if !sec.is_empty() {
            let sep = if has_query { '&' } else { '?' };
            url.push(sep);
            url.push_str("token=");
            url.push_str(&urlencoding::encode(sec));
        }
    }
}

/// Event-driven WebSocket loop synchronized to [`CoreEpoch`] and `active_rx` watch notifications.
/// Idles with zero polling while `!active` or `is_ready(epoch)` is false, closes cleanly when
/// `active` flips false, reconnects immediately whenever the core epoch changes or `active` flips
/// true, and applies capped exponential backoff (`1s..=6s`) on transient disconnects.
pub(crate) fn spawn_epoch_ws_loop<Ready, Prepare, PrepareFut, OnText, OnTextFut>(
    tokio_handle: &tokio::runtime::Handle,
    mut epoch_rx: watch::Receiver<Option<CoreEpoch>>,
    mut active_rx: watch::Receiver<bool>,
    mut is_ready: Ready,
    mut prepare_url: Prepare,
    mut on_text: OnText,
) where
    Ready: FnMut(Option<CoreEpoch>) -> bool + Send + 'static,
    Prepare: FnMut(CoreEpoch) -> PrepareFut + Send + 'static,
    PrepareFut: Future<Output = Option<String>> + Send,
    OnText: FnMut(String) -> OnTextFut + Send + 'static,
    OnTextFut: Future<Output = WsControl> + Send,
{
    tokio_handle.spawn(async move {
        let mut backoff = Duration::from_secs(1);
        loop {
            loop {
                let epoch = *epoch_rx.borrow_and_update();
                let active = *active_rx.borrow_and_update();
                if active && is_ready(epoch) {
                    break;
                }
                tokio::select! {
                    res = epoch_rx.changed() => {
                        if res.is_err() {
                            return;
                        }
                    }
                    res = active_rx.changed() => {
                        if res.is_err() {
                            return;
                        }
                    }
                }
            }
            let Some(current_epoch) = *epoch_rx.borrow_and_update() else {
                continue;
            };
            if !*active_rx.borrow_and_update() {
                continue;
            }
            let Some(url) = prepare_url(current_epoch).await else {
                return;
            };

            let mut state_changed = false;
            let connect_res = tokio::select! {
                changed = epoch_rx.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    state_changed = true;
                    None
                }
                changed = active_rx.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    state_changed = true;
                    None
                }
                res = tokio::time::timeout(
                    Duration::from_secs(5),
                    tokio_tungstenite::connect_async_with_config(
                        &url,
                        Some(tokio_tungstenite::tungstenite::protocol::WebSocketConfig {
                            max_message_size: Some(1024 * 1024),
                            max_frame_size: Some(1024 * 1024),
                            ..Default::default()
                        }),
                        false,
                    ),
                ) => {
                    match res {
                        Ok(Ok(pair)) => Some(pair),
                        Ok(Err(e)) => {
                            tracing::debug!("WS connect error for {}: {e}", redact_ws_url(&url));
                            None
                        }
                        Err(_) => {
                            tracing::debug!("WS connect timeout for {}", redact_ws_url(&url));
                            None
                        }
                    }
                }
            };

            if let Some((mut ws, _)) = connect_res {
                backoff = Duration::from_secs(1);
                loop {
                    tokio::select! {
                        changed = epoch_rx.changed() => {
                            if changed.is_err() {
                                return;
                            }
                            let _ = tokio::time::timeout(Duration::from_secs(2), ws.close(None)).await;
                            state_changed = true;
                            break;
                        }
                        changed = active_rx.changed() => {
                            if changed.is_err() {
                                return;
                            }
                            if !*active_rx.borrow_and_update() {
                                let _ = tokio::time::timeout(Duration::from_secs(2), ws.close(None)).await;
                                state_changed = true;
                                break;
                            }
                        }
                        frame = tokio::time::timeout(Duration::from_secs(45), ws.next()) => {
                            match frame {
                                Ok(Some(Ok(Message::Text(text)))) => {
                                    if matches!(on_text(text.to_string()).await, WsControl::Stop) {
                                        return;
                                    }
                                }
                                Ok(Some(Ok(Message::Ping(payload)))) => {
                                    let _ = tokio::time::timeout(
                                        Duration::from_secs(2),
                                        ws.send(Message::Pong(payload)),
                                    )
                                    .await;
                                }
                                Ok(Some(Ok(Message::Pong(_) | Message::Binary(_) | Message::Frame(_)))) => {}
                                Ok(Some(Ok(Message::Close(_)))) | Ok(None) => break,
                                Ok(Some(Err(e))) => {
                                    tracing::debug!("WS stream error for {}: {e}", redact_ws_url(&url));
                                    break;
                                }
                                Err(_) => {
                                    // Quiet streams (e.g. /logs with low log level) may emit no frames for 45s.
                                    // Send a Ping keepalive before reconnecting so idle connections don't churn.
                                    if !matches!(
                                        tokio::time::timeout(
                                            Duration::from_secs(2),
                                            ws.send(Message::Ping(Default::default())),
                                        )
                                        .await,
                                        Ok(Ok(()))
                                    ) {
                                        tracing::debug!(
                                            "WS keepalive ping failed for {}; reconnecting",
                                            redact_ws_url(&url)
                                        );
                                        break;
                                    }
                                    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
                                    let mut alive = false;
                                    let mut stop = false;
                                    let pong_res = tokio::select! {
                                        biased;
                                        changed = epoch_rx.changed() => {
                                            if changed.is_err() {
                                                return;
                                            }
                                            let _ = tokio::time::timeout(
                                                Duration::from_secs(1),
                                                ws.close(None),
                                            )
                                            .await;
                                            state_changed = true;
                                            break;
                                        }
                                        changed = active_rx.changed() => {
                                            if changed.is_err() {
                                                return;
                                            }
                                            if !*active_rx.borrow_and_update() {
                                                let _ = tokio::time::timeout(
                                                    Duration::from_secs(1),
                                                    ws.close(None),
                                                )
                                                .await;
                                                state_changed = true;
                                                break;
                                            }
                                            continue;
                                        }
                                        res = tokio::time::timeout_at(deadline, ws.next()) => res,
                                    };
                                    if let Ok(frame) = pong_res {
                                        match frame {
                                            Some(Ok(Message::Text(text))) => {
                                                alive = true;
                                                if matches!(
                                                    on_text(text.to_string()).await,
                                                    WsControl::Stop
                                                ) {
                                                    stop = true;
                                                }
                                            }
                                            Some(Ok(Message::Ping(payload))) => {
                                                let _ = tokio::time::timeout(
                                                    Duration::from_secs(2),
                                                    ws.send(Message::Pong(payload)),
                                                )
                                                .await;
                                                alive = true;
                                            }
                                            Some(Ok(
                                                Message::Pong(_)
                                                | Message::Binary(_)
                                                | Message::Frame(_),
                                            )) => {
                                                alive = true;
                                            }
                                            Some(Ok(Message::Close(_))) | None => {}
                                            Some(Err(e)) => {
                                                tracing::debug!(
                                                    "WS stream error after ping for {}: {e}",
                                                    redact_ws_url(&url)
                                                );
                                            }
                                        }
                                    }
                                    if stop {
                                        return;
                                    }
                                    if !alive {
                                        tracing::debug!(
                                            "WS keepalive timeout for {}; reconnecting",
                                            redact_ws_url(&url)
                                        );
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if state_changed {
                backoff = Duration::from_secs(1);
                continue;
            }
            tokio::select! {
                changed = epoch_rx.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    backoff = Duration::from_secs(1);
                }
                changed = active_rx.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    backoff = Duration::from_secs(1);
                }
                _ = tokio::time::sleep(backoff) => {
                    backoff = (backoff * 2).min(Duration::from_secs(6));
                }
            }
        }
    });
}
