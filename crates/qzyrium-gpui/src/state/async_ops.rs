//! Reusable Tokio-to-GPUI async bridge helpers on `AppState`.

use super::{AppState, CoreServices, ToastKind};
use crate::i18n::ActiveI18n;
use anyhow::Result;
use gpui::Context;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

impl AppState {
    /// Run a fallible async task on the Tokio runtime and deliver its `Result<T>` back on the GPUI thread.
    pub(super) fn spawn_tokio<T, F, Fut, OnDone>(
        &self,
        cx: &mut Context<Self>,
        work: F,
        on_done: OnDone,
    ) where
        T: Send + 'static,
        F: FnOnce(Arc<CoreServices>) -> Fut,
        Fut: Future<Output = Result<T>> + Send + 'static,
        OnDone: FnOnce(Result<T>, &mut Self, &mut Context<Self>) + 'static,
    {
        let tokio = self.services.tokio.clone();
        let fut = work(self.services.clone());
        cx.spawn(async move |this, cx| {
            let res = tokio
                .spawn(fut)
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| on_done(res, s, cx));
        })
        .detach();
    }

    /// Run a fallible async task on Tokio, automatically pushing an error toast on `Err`,
    /// and always invoking `on_done` with `Some(val)` on success or `None` on failure
    /// (allowing callers to clear busy/loading flags unconditionally).
    pub(super) fn spawn_tokio_ok<T, F, Fut, OnDone>(
        &self,
        cx: &mut Context<Self>,
        work: F,
        on_done: OnDone,
    ) where
        T: Send + 'static,
        F: FnOnce(Arc<CoreServices>) -> Fut,
        Fut: Future<Output = Result<T>> + Send + 'static,
        OnDone: FnOnce(Option<T>, &mut Self, &mut Context<Self>) + 'static,
    {
        self.spawn_tokio(cx, work, move |res, s, cx| {
            let ok = match res {
                Ok(v) => Some(v),
                Err(e) => {
                    s.push_toast(e.to_string(), ToastKind::Error, cx);
                    None
                }
            };
            on_done(ok, s, cx);
        });
    }

    /// Run a fallible blocking task on Tokio's blocking pool and deliver its `Result<T>` back on the GPUI thread.
    pub(super) fn spawn_tokio_blocking<T, F, OnDone>(
        &self,
        cx: &mut Context<Self>,
        work: F,
        on_done: OnDone,
    ) where
        T: Send + 'static,
        F: FnOnce(Arc<CoreServices>) -> Result<T> + Send + 'static,
        OnDone: FnOnce(Result<T>, &mut Self, &mut Context<Self>) + 'static,
    {
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services
                .tokio
                .clone()
                .spawn_blocking(move || work(services))
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!(e)));
            let _ = this.update(cx, |s, cx| on_done(res, s, cx));
        })
        .detach();
    }

    /// Run a fallible blocking task on Tokio's blocking pool, automatically pushing an error toast
    /// on `Err`, and always invoking `on_done` with `Some(val)` on success or `None` on failure.
    pub(super) fn spawn_tokio_blocking_ok<T, F, OnDone>(
        &self,
        cx: &mut Context<Self>,
        work: F,
        on_done: OnDone,
    ) where
        T: Send + 'static,
        F: FnOnce(Arc<CoreServices>) -> Result<T> + Send + 'static,
        OnDone: FnOnce(Option<T>, &mut Self, &mut Context<Self>) + 'static,
    {
        self.spawn_tokio_blocking(cx, work, move |res, s, cx| {
            let ok = match res {
                Ok(v) => Some(v),
                Err(e) => {
                    s.push_toast(e.to_string(), ToastKind::Error, cx);
                    None
                }
            };
            on_done(ok, s, cx);
        });
    }

    /// Run an async task on the Tokio runtime, falling back to `T::default()` if the task fails to join.
    pub(super) fn spawn_tokio_default<T, F, Fut, OnDone>(
        &self,
        cx: &mut Context<Self>,
        work: F,
        on_done: OnDone,
    ) where
        T: Default + Send + 'static,
        F: FnOnce(Arc<CoreServices>) -> Fut,
        Fut: Future<Output = T> + Send + 'static,
        OnDone: FnOnce(T, &mut Self, &mut Context<Self>) + 'static,
    {
        let tokio = self.services.tokio.clone();
        let fut = work(self.services.clone());
        cx.spawn(async move |this, cx| {
            let val = tokio.spawn(fut).await.unwrap_or_default();
            let _ = this.update(cx, |s, cx| on_done(val, s, cx));
        })
        .detach();
    }

    /// Guard against concurrent OS dialogs, run a blocking dialog task on Tokio's blocking pool,
    /// push an error toast on `Err`, clear `file_dialog_open`, and notify.
    pub(crate) fn spawn_file_dialog_blocking<T, F, OnDone>(
        &mut self,
        cx: &mut Context<Self>,
        work: F,
        on_done: OnDone,
    ) -> bool
    where
        T: Send + 'static,
        F: FnOnce(Arc<CoreServices>) -> Result<T> + Send + 'static,
        OnDone: FnOnce(Option<T>, &mut Self, &mut Context<Self>) + 'static,
    {
        if self.file_dialog_open {
            return false;
        }
        self.file_dialog_open = true;
        self.spawn_tokio_blocking_ok(cx, work, move |res, s, cx| {
            s.file_dialog_open = false;
            on_done(res, s, cx);
            cx.notify();
        });
        true
    }

    /// Guard against concurrent OS dialogs for tasks combining async service calls with a blocking dialog.
    pub(super) fn spawn_file_dialog_async<T, F, Fut, OnDone>(
        &mut self,
        cx: &mut Context<Self>,
        work: F,
        on_done: OnDone,
    ) -> bool
    where
        T: Send + 'static,
        F: FnOnce(Arc<CoreServices>) -> Fut,
        Fut: Future<Output = Result<T>> + Send + 'static,
        OnDone: FnOnce(Option<T>, &mut Self, &mut Context<Self>) + 'static,
    {
        if self.file_dialog_open {
            return false;
        }
        self.file_dialog_open = true;
        self.spawn_tokio_ok(cx, work, move |res, s, cx| {
            s.file_dialog_open = false;
            on_done(res, s, cx);
            cx.notify();
        });
        true
    }

    /// Schedule a one-shot callback on `AppState` after `delay`.
    pub(super) fn spawn_after<F>(&self, cx: &mut Context<Self>, delay: Duration, on_fire: F)
    where
        F: FnOnce(&mut Self, &mut Context<Self>) + 'static,
    {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, on_fire);
        })
        .detach();
    }

    pub(super) fn localize_error(err: &anyhow::Error, cx: &Context<Self>) -> String {
        crate::error_i18n::localize_error_message(&err.to_string(), cx.i18n())
    }
}
