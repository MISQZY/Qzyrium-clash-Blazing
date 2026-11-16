use tauri::{AppHandle, Emitter, Manager};
use std::sync::atomic::Ordering;

pub async fn enqueue(app: &AppHandle, request: crate::sys::PendingProfileImport) {
    if let Some(state) = app.try_state::<crate::runtime::AppState>() {
        let mut pending = state.pending_imports.lock().await;
        pending.push_back(request);
        if pending.len() == 1 && state.import_ready.load(Ordering::SeqCst) {
            if let Some(request) = pending.front() { let _ = app.emit("event:import-profile", request); }
        }
    }
}

pub async fn ready(app: &AppHandle, state: &crate::runtime::AppState) {
    let pending = state.pending_imports.lock().await;
    state.import_ready.store(true, Ordering::SeqCst);
    if let Some(request) = pending.front() { let _ = app.emit("event:import-profile", request); }
}

pub async fn complete(app: &AppHandle, state: &crate::runtime::AppState, id: &str) {
    let mut pending = state.pending_imports.lock().await;
    if pending.front().is_some_and(|request| request.id == id) { pending.pop_front(); }
    if state.import_ready.load(Ordering::SeqCst) {
        if let Some(request) = pending.front() { let _ = app.emit("event:import-profile", request); }
    }
}
