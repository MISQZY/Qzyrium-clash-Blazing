//! Live connection snapshots and closing individual, process, or all connections.

use super::{AppState, CoreState, NavTab};
use crate::i18n::ActiveI18n;
use gpui::Context;
use std::sync::Arc;

impl AppState {
    pub(super) fn needs_connection_rows(&self) -> bool {
        !self.is_view_inactive()
            && (self.active_tab == NavTab::Connections
                || (self.active_tab == NavTab::Rules && self.split_tunnel_open))
    }

    pub fn fetch_connections(&mut self, cx: &mut Context<Self>) {
        if (self.connections_ui.paused && self.needs_connection_rows()) || self.connections_pending
        {
            return;
        }
        enum Snapshot {
            Usage(qzyrium_core::UsageSnapshot),
            Details(qzyrium_core::ConnectionsSnapshot),
        }
        self.connections_pending = true;
        self.connections_request = self.connections_request.wrapping_add(1);
        let request = self.connections_request;
        let session_gen = self.session_gen;
        let details = self.needs_connection_rows();
        self.spawn_tokio(
            cx,
            move |services| async move {
                if details {
                    services
                        .api_client
                        .get_connections_snapshot()
                        .await
                        .map(Snapshot::Details)
                } else {
                    services
                        .api_client
                        .get_connection_usage()
                        .await
                        .map(Snapshot::Usage)
                }
            },
            move |res, s, cx| {
                if s.session_gen != session_gen || s.connections_request != request {
                    return;
                }
                s.connections_pending = false;
                if s.core_status != CoreState::Running
                    || (s.connections_ui.paused && s.needs_connection_rows())
                {
                    return;
                }
                if details != s.needs_connection_rows() {
                    s.fetch_connections(cx);
                    return;
                }
                match res {
                    Ok(Snapshot::Usage(snap)) => {
                        s.connections_consecutive_errors = 0;
                        s.traffic_accounting.update_from_usage_snapshot(&snap);
                        let rows = snap.connections.unwrap_or_default();
                        s.connections_ui.download_total = snap.download_total;
                        s.connections_ui.upload_total = snap.upload_total;
                        if !s.is_view_inactive() && s.active_tab == NavTab::Dashboard {
                            if !s.lite_dashboard {
                                let mut next_chains: std::collections::HashMap<Vec<String>, usize> =
                                    std::collections::HashMap::with_capacity(rows.len());
                                for row in rows {
                                    *next_chains
                                        .entry(row.chains.unwrap_or_default())
                                        .or_default() += 1;
                                }
                                if next_chains != s.globe_chains {
                                    s.globe_chains = next_chains;
                                    s.recompute_globe_locations(cx);
                                }
                            } else if !s.globe_chains.is_empty() {
                                s.globe_chains.clear();
                            }
                            cx.notify();
                        }
                    }
                    Ok(Snapshot::Details(snap)) => {
                        s.connections_consecutive_errors = 0;
                        s.traffic_accounting.update_from_snapshot(&snap);
                        s.connections_ui.download_total = snap.download_total;
                        s.connections_ui.upload_total = snap.upload_total;
                        // Keep ConnectionDetailsDialog snapshot alive even after connection closes (matches classic)
                        if let Some(ref sel_id) = s.connections_ui.selected_id {
                            if let Some(live) = snap.connections.iter().find(|c| &c.id == sel_id) {
                                s.connections_ui.selected_snapshot = Some(live.clone());
                            }
                        }
                        s.connections_ui.items = Arc::new(snap.connections);
                        s.connections_version = s.connections_version.wrapping_add(1);
                        cx.notify();
                    }
                    Err(err) => {
                        s.connections_consecutive_errors =
                            s.connections_consecutive_errors.saturating_add(1);
                        if s.connections_consecutive_errors >= 5
                            && s.connections_consecutive_errors % 5 == 0
                            && !s.busy
                        {
                            tracing::warn!(
                                "Mihomo connections endpoint failed {} consecutive times: {}",
                                s.connections_consecutive_errors,
                                err
                            );
                            let session_gen = s.session_gen;
                            s.spawn_tokio_default(
                                cx,
                                |services| async move { services.hooks.is_core_running().await },
                                move |alive, s, cx| {
                                    if !alive
                                        && s.session_gen == session_gen
                                        && s.core_status == CoreState::Running
                                        && !s.busy
                                        && s.connections_consecutive_errors >= 5
                                    {
                                        s.core_exited(cx);
                                    }
                                },
                            );
                            cx.notify();
                        }
                    }
                }
            },
        );
    }

    pub fn close_connection(&mut self, id: String, cx: &mut Context<Self>) {
        let id_c = id.clone();
        let session_gen = self.session_gen;
        self.spawn_tokio(
            cx,
            move |services| async move { services.api_client.close_connection(&id_c).await },
            move |res, s, cx| {
                if s.session_gen != session_gen {
                    return;
                }
                match res {
                    Ok(()) => {
                        Arc::make_mut(&mut s.connections_ui.items).retain(|c| c.id != id);
                        s.connections_version = s.connections_version.wrapping_add(1);
                        if s.connections_ui.selected_id.as_deref() == Some(&id) {
                            s.connections_ui.selected_id = None;
                            s.connections_ui.selected_snapshot = None;
                        }
                    }
                    Err(err) => {
                        let msg = Self::localize_error(&err, cx);
                        s.push_toast(msg, super::ToastKind::Error, cx);
                        s.fetch_connections(cx);
                    }
                }
                cx.notify();
            },
        );
    }

    pub fn close_process_connections(&mut self, process: String, cx: &mut Context<Self>) {
        use futures_util::stream::{self, StreamExt};
        use std::collections::HashSet;

        let ids: Vec<String> = self
            .connections_ui
            .items
            .iter()
            .filter(|c| c.display_process() == process)
            .map(|c| c.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        let session_gen = self.session_gen;
        self.spawn_tokio_default(
            cx,
            move |services| async move {
                let api = services.api_client.clone();
                let outcomes: Vec<(String, bool)> = stream::iter(ids)
                    .map(|id| {
                        let api = api.clone();
                        async move {
                            let ok = api.close_connection_or_gone(&id).await.is_ok();
                            (id, ok)
                        }
                    })
                    .buffer_unordered(8)
                    .collect()
                    .await;
                let mut closed = HashSet::new();
                let mut failed = 0usize;
                for (id, ok) in outcomes {
                    if ok {
                        closed.insert(id);
                    } else {
                        failed += 1;
                    }
                }
                (closed, failed)
            },
            move |(closed_ids, failed), s, cx| {
                if s.session_gen != session_gen {
                    return;
                }
                if !closed_ids.is_empty() {
                    Arc::make_mut(&mut s.connections_ui.items)
                        .retain(|c| !closed_ids.contains(&c.id));
                    s.connections_version = s.connections_version.wrapping_add(1);
                    if s.connections_ui
                        .selected_id
                        .as_ref()
                        .is_some_and(|sel| closed_ids.contains(sel))
                    {
                        s.connections_ui.selected_id = None;
                        s.connections_ui.selected_snapshot = None;
                    }
                }
                if failed > 0 {
                    let msg = cx.t_args(
                        "connections",
                        "closeProcessFailed",
                        &[("process", &process), ("failed", &failed.to_string())],
                    );
                    s.push_toast(msg, super::ToastKind::Warning, cx);
                    s.fetch_connections(cx);
                }
                cx.notify();
            },
        );
    }

    pub fn close_all_connections(&mut self, cx: &mut Context<Self>) {
        let session_gen = self.session_gen;
        self.spawn_tokio(
            cx,
            |services| async move { services.api_client.close_all_connections().await },
            move |res, s, cx| {
                if s.session_gen != session_gen {
                    return;
                }
                match res {
                    Ok(()) => {
                        s.connections_ui.items = Arc::default();
                        s.connections_ui.selected_id = None;
                        s.connections_ui.selected_snapshot = None;
                        s.connections_version = s.connections_version.wrapping_add(1);
                    }
                    Err(err) => {
                        let msg = Self::localize_error(&err, cx);
                        s.push_toast(msg, super::ToastKind::Error, cx);
                        s.fetch_connections(cx);
                    }
                }
                cx.notify();
            },
        );
    }
}
