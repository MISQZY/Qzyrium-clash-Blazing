//! Reusable Tokio-to-GPUI async bridge helpers on `AppState`.

use super::{AppState, CoreServices};
use crate::i18n::ActiveI18n;
use anyhow::Result;
use gpui::Context;
use std::future::Future;
use std::sync::Arc;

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

    pub(super) fn localize_error(err: &anyhow::Error, cx: &Context<Self>) -> String {
        crate::error_i18n::localize_error_message(&err.to_string(), cx.i18n())
    }
}
