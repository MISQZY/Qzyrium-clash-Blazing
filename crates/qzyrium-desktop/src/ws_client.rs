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

/// Event-driven WebSocket loop synchronized to [`CoreEpoch`] watch notifications.
/// Idles with zero polling while `is_ready(epoch)` is false, reconnects immediately whenever the
/// core epoch changes (port/secret rotation or mode switch), and applies capped exponential backoff
/// (`1s..=6s`) on transient disconnects.
pub(crate) fn spawn_epoch_ws_loop<Ready, Prepare, PrepareFut, OnText, OnTextFut>(
    tokio_handle: &tokio::runtime::Handle,
    mut epoch_rx: watch::Receiver<Option<CoreEpoch>>,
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
                let epoch = *epoch_rx.borrow();
                if is_ready(epoch) {
                    break;
                }
                if epoch_rx.changed().await.is_err() {
                    return;
                }
            }
            // Mark current epoch as seen so subsequent changes wake `changed()` inside select!
            let Some(current_epoch) = *epoch_rx.borrow_and_update() else {
                continue;
            };
            let Some(url) = prepare_url(current_epoch).await else {
                return;
            };

            let mut epoch_changed = false;
            let connect_res = tokio::select! {
                changed = epoch_rx.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    epoch_changed = true;
                    None
                }
                res = tokio::time::timeout(Duration::from_secs(5), tokio_tungstenite::connect_async(&url)) => {
                    res.ok().and_then(|r| r.ok())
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
                            epoch_changed = true;
                            break;
                        }
                        frame = ws.next() => {
                            match frame {
                                Some(Ok(Message::Text(text))) => {
                                    if matches!(on_text(text.to_string()).await, WsControl::Stop) {
                                        return;
                                    }
                                }
                                Some(Ok(Message::Ping(payload))) => {
                                    let _ = ws.send(Message::Pong(payload)).await;
                                }
                                Some(Ok(Message::Pong(_) | Message::Binary(_) | Message::Frame(_))) => {}
                                Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                            }
                        }
                    }
                }
            }

            if epoch_changed {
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
                _ = tokio::time::sleep(backoff) => {
                    backoff = (backoff * 2).min(Duration::from_secs(6));
                }
            }
        }
    });
}
