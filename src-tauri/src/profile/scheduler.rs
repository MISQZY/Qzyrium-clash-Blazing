use super::models::ProfileItem;
use serde_json::Value;
use std::collections::HashMap;
use tauri::{AppHandle, Emitter, Manager};

pub fn update_due(profile: &ProfileItem, settings: &Value, now: i64, startup: bool) -> bool {
    if profile.profile_type != "remote" || profile.url.is_none() || profile.auto_update == Some(false) { return false; }
    let general = &settings["general"];
    let age = now.saturating_sub(profile.last_fetched_at.unwrap_or(profile.updated_at));
    let delay = if startup {
        if general["updateProfilesOnStart"] != true { return false; }
        general["profileStartupMaxAgeHours"].as_u64().unwrap_or(24).min(720) * 60 * 60 * 1000
    } else {
        if general["autoUpdateProfiles"] != true { return false; }
        u64::from(profile.update_interval.or(profile.server_interval).unwrap_or_else(|| general["profileUpdateInterval"].as_u64().unwrap_or(60).min(43200) as u32).clamp(1,43200)) * 60 * 1000
    };
    age >= delay as i64
}

pub async fn run(app: AppHandle) {
    let mut startup = true;
    let mut attempted = HashMap::<String,i64>::new();
    loop {
        if let Some(state) = app.try_state::<crate::runtime::AppState>() {
            if state.shutting_down.load(std::sync::atomic::Ordering::SeqCst) { break; }
            let settings = state.settings_service.get_value().await;
            let profiles = state.profile_repo.get_list().await;
            attempted.retain(|id,_| profiles.iter().any(|profile| &profile.id == id));
            let now = chrono::Utc::now().timestamp_millis();
            let mut active_changed = false;
            for profile in profiles {
                if !update_due(&profile, &settings, now, startup) || attempted.get(&profile.id).is_some_and(|last| now.saturating_sub(*last) < 5 * 60 * 1000) { continue; }
                attempted.insert(profile.id.clone(), now);
                match state.profile_repo.update(&profile.id).await {
                    Ok(changed) => {
                        if changed && state.profile_repo.get_active().await.is_some_and(|active| active.id == profile.id) {
                            active_changed = true;
                        }
                    }
                    Err(error) => {
                        tracing::warn!("Scheduled profile update failed: {}", error);
                        let _ = app.emit("event:warning", error.to_string());
                    }
                }
                let _ = app.emit("event:settings-changed", ());
            }
            if active_changed && state.process_mgr.get_state().await == crate::core::CoreState::Running {
                let result = async {
                    crate::core::lifecycle::stop_core_internal(&state).await?;
                    crate::core::lifecycle::start_core_internal(&app,&state).await
                }.await;
                if let Err(error) = result { let _ = app.emit("event:warning", error); }
            }
        }
        startup = false;
        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn schedule_obeys_global_profile_and_provider_preferences() {
        let mut profile = ProfileItem { profile_type:"remote".into(), url:Some("https://example.com/sub".into()), last_fetched_at:Some(0), server_interval:Some(120), ..Default::default() };
        let settings=json!({"general":{"autoUpdateProfiles":true,"profileUpdateInterval":60,"updateProfilesOnStart":true,"profileStartupMaxAgeHours":24}});
        assert!(!update_due(&profile,&settings,60*60*1000,false));
        assert!(update_due(&profile,&settings,120*60*1000,false));
        profile.update_interval=Some(30);
        assert!(update_due(&profile,&settings,30*60*1000,false));
        assert!(!update_due(&profile,&settings,23*60*60*1000,true));
        assert!(update_due(&profile,&settings,24*60*60*1000,true));
        profile.auto_update=Some(false);
        assert!(!update_due(&profile,&settings,i64::MAX,false));
        assert!(!update_due(&profile,&settings,i64::MAX,true));
        profile.auto_update=None; profile.profile_type="local".into();
        assert!(!update_due(&profile,&settings,i64::MAX,false));
    }
}
