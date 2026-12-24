    use super::*;

    #[test]
    fn remote_title_updates_non_manual_profiles_and_preserves_manual() {
        // Legacy profile (name_source == None) updates from provider_name header.
        let mut legacy = ProfileItem {
            name: "old.example.com".to_string(),
            name_source: None,
            ..Default::default()
        };
        apply_remote_title_if_not_manual(&mut legacy, Some("Provider A".to_string()), "");
        assert_eq!(legacy.name, "Provider A");
        assert_eq!(legacy.name_source.as_deref(), Some("subscription"));

        // Fallback profile updates from YAML `#profile-title:` when header is missing.
        let mut fallback = ProfileItem {
            name: "sub.example.com".to_string(),
            name_source: Some("fallback".to_string()),
            ..Default::default()
        };
        apply_remote_title_if_not_manual(
            &mut fallback,
            None,
            "#profile-title: From YAML\nproxies: []\n",
        );
        assert_eq!(fallback.name, "From YAML");
        assert_eq!(fallback.name_source.as_deref(), Some("subscription"));

        // Subscription-named profile updates when provider renames it.
        let mut sub = ProfileItem {
            name: "Old Brand".to_string(),
            name_source: Some("subscription".to_string()),
            ..Default::default()
        };
        apply_remote_title_if_not_manual(&mut sub, Some("New Brand".to_string()), "");
        assert_eq!(sub.name, "New Brand");
        assert_eq!(sub.name_source.as_deref(), Some("subscription"));

        // Manually named profile is never overwritten.
        let mut manual = ProfileItem {
            name: "My Custom Name".to_string(),
            name_source: Some("manual".to_string()),
            ..Default::default()
        };
        apply_remote_title_if_not_manual(
            &mut manual,
            Some("Provider Override".to_string()),
            "#profile-title: YAML Override\n",
        );
        assert_eq!(manual.name, "My Custom Name");
        assert_eq!(manual.name_source.as_deref(), Some("manual"));
    }

    #[test]
    fn auto_update_eligibility_respects_flag_and_per_profile_interval() {
        let now = 1_700_000_000i64;
        let disabled = ProfileItem {
            profile_type: "remote".into(),
            url: Some("https://example.com/sub".into()),
            auto_update: Some(false),
            updated_at: 0,
            ..Default::default()
        };
        assert!(!is_profile_due_for_auto_update(&disabled, Some(60), now));

        let fresh = ProfileItem {
            profile_type: "remote".into(),
            url: Some("https://example.com/sub".into()),
            auto_update: Some(true),
            update_interval: Some(120),
            updated_at: now - 60 * 60, // 60m old < 120m
            ..Default::default()
        };
        assert!(!is_profile_due_for_auto_update(&fresh, Some(30), now));

        let stale = ProfileItem {
            updated_at: now - 121 * 60, // 121m old >= 120m
            ..fresh.clone()
        };
        assert!(is_profile_due_for_auto_update(&stale, Some(30), now));

        let local = ProfileItem {
            profile_type: "local".into(),
            url: Some("https://example.com/sub".into()),
            updated_at: 0,
            ..Default::default()
        };
        assert!(!is_profile_due_for_auto_update(&local, Some(30), now));
    }

    #[tokio::test]
    async fn validator_rejection_preserves_yaml_bak_metadata_and_detects_concurrent_rule_edit() {
        use std::sync::Arc;
        use tokio::sync::Notify;

        let dir = tempfile::tempdir().unwrap();
        let mgr = Arc::new(ProfileManager::new(dir.path()));
        let orig_yaml = "proxies: []\nrules:\n  - MATCH,DIRECT\n";
        let initial_item = ProfileItem {
            id: "r1".into(),
            name: "Original Name".into(),
            name_source: Some("manual".into()),
            profile_type: "remote".into(),
            url: Some("https://example.com/sub".into()),
            updated_at: 1_700_000_000,
            ..Default::default()
        };
        mgr.save_profile_pair(std::slice::from_ref(&initial_item), "r1", orig_yaml)
            .await
            .unwrap();
        *mgr.profiles.lock().await = vec![initial_item.clone()];
        let bak_path = dir.path().join("profiles").join("r1.yaml.bak");
        std::fs::write(&bak_path, "proxies: []\nrules:\n  - MATCH,REJECT\n").unwrap();

        let new_yaml = "proxies: []\nrules:\n  - MATCH,PROXY\n".to_string();
        let err = mgr
            .update_profile_inner(
                "r1",
                ProfileFetchOptions::default(),
                {
                    let new_yaml = new_yaml.clone();
                    move |_, _| async move { Ok((new_yaml, SubscriptionMetadata::default())) }
                },
                |_, _| async { bail!("rejected by semantic validator") },
            )
            .await
            .unwrap_err();
        assert!(err.to_string().contains("rejected by semantic validator"));

        // Disk YAML, .yaml.bak, profiles.json, updated_at, and in-memory state are untouched
        assert_eq!(mgr.get_profile_content("r1").await.unwrap(), orig_yaml);
        assert_eq!(
            std::fs::read_to_string(&bak_path).unwrap(),
            "proxies: []\nrules:\n  - MATCH,REJECT\n"
        );
        let stored = mgr.get_profiles().await;
        assert_eq!(stored[0].updated_at, 1_700_000_000);
        assert_eq!(stored[0].name, "Original Name");

        // Concurrent custom_rules mutation while validator is paused must abort commit
        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let mgr_c = mgr.clone();
        let entered_c = entered.clone();
        let release_c = release.clone();
        let handle = tokio::spawn(async move {
            mgr_c
                .update_profile_inner(
                    "r1",
                    ProfileFetchOptions::default(),
                    move |_, _| async move {
                        Ok((
                            "proxies: []\nrules:\n  - MATCH,PROXY\n".to_string(),
                            SubscriptionMetadata::default(),
                        ))
                    },
                    move |_, _| async move {
                        entered_c.notify_one();
                        release_c.notified().await;
                        Ok(())
                    },
                )
                .await
        });
        entered.notified().await;
        let custom_rule = CustomRuleItem {
            id: "c1".into(),
            rule_type: "DOMAIN".into(),
            payload: "example.com".into(),
            proxy: "DIRECT".into(),
            additional_params: Vec::new(),
            position: Some("top".into()),
            offset: Some(0),
            source_rule: None,
            source_occurrence: None,
            replacement_rule: None,
            is_deleted: false,
            enabled: true,
            validation_error: None,
        };
        mgr.save_custom_rules("r1", vec![custom_rule.clone()])
            .await
            .unwrap();
        release.notify_one();
        let race_err = handle.await.unwrap().unwrap_err();
        assert!(race_err.to_string().contains("changed during update"));
        assert_eq!(mgr.get_profile_content("r1").await.unwrap(), orig_yaml);
        assert_eq!(mgr.get_profiles().await[0].custom_rules, vec![custom_rule]);
    }

    #[tokio::test]
    async fn concurrent_profile_updates_stream_without_wave_blocking() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use tokio::sync::Notify;

        let block_first = Arc::new(Notify::new());
        let fifth_done = Arc::new(Notify::new());
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));

        let ids: Vec<usize> = (0..6).collect();
        let results: Vec<usize> = stream::iter(ids)
            .map(|idx| {
                let block_first = block_first.clone();
                let fifth_done = fifth_done.clone();
                let active = active.clone();
                let max_active = max_active.clone();
                async move {
                    let cur = active.fetch_add(1, Ordering::SeqCst) + 1;
                    max_active.fetch_max(cur, Ordering::SeqCst);
                    if idx == 0 {
                        block_first.notified().await;
                    } else {
                        tokio::task::yield_now().await;
                        if idx == 4 {
                            fifth_done.notify_one();
                            block_first.notify_one();
                        }
                    }
                    active.fetch_sub(1, Ordering::SeqCst);
                    idx
                }
            })
            .buffer_unordered(4)
            .collect()
            .await;

        assert_eq!(results.len(), 6);
        assert!(max_active.load(Ordering::SeqCst) <= 4);
    }

    #[test]
    fn startup_staleness_and_scheduler_interval_semantics() {
        let now = 1_700_000_000i64;
        let max_age_24h = 24 * 3600;

        // Profile A: 25h old, 48h interval -> stale for startup, NOT due for periodic
        let a = ProfileItem {
            id: "a".into(),
            profile_type: "remote".into(),
            url: Some("https://example.com/a".into()),
            auto_update: Some(true),
            update_interval: Some(48 * 60),
            updated_at: now - 25 * 3600,
            ..Default::default()
        };
        // Profile B: 2h old, 1h interval -> NOT stale for startup, due for periodic
        let b = ProfileItem {
            id: "b".into(),
            profile_type: "remote".into(),
            url: Some("https://example.com/b".into()),
            auto_update: Some(true),
            update_interval: Some(60),
            updated_at: now - 2 * 3600,
            ..Default::default()
        };
        // Exact 24h boundary -> stale for startup
        let boundary = ProfileItem {
            id: "c".into(),
            updated_at: now - max_age_24h,
            ..b.clone()
        };
        assert!(is_profile_stale_for_startup(&a, max_age_24h, now));
        assert!(!is_profile_due_for_auto_update(&a, Some(60), now));
        assert!(!is_profile_stale_for_startup(&b, max_age_24h, now));
        assert!(is_profile_due_for_auto_update(&b, Some(60), now));
        assert!(is_profile_stale_for_startup(&boundary, max_age_24h, now));

        // Inherited interval: None -> server_interval -> global -> 1440
        let inherited = ProfileItem {
            id: "d".into(),
            profile_type: "remote".into(),
            url: Some("https://example.com/d".into()),
            auto_update: Some(true),
            update_interval: None,
            server_interval: None,
            updated_at: now - 10 * 60,
            ..Default::default()
        };
        assert_eq!(effective_profile_interval_mins(&inherited, Some(60)), 60);
        let with_server = ProfileItem {
            server_interval: Some(15),
            ..inherited.clone()
        };
        assert_eq!(effective_profile_interval_mins(&with_server, Some(60)), 15);
        // Scheduler wakes in 5m (300s) for 15m profile even though global is 60m
        assert_eq!(
            next_auto_update_delay_secs(&[with_server, inherited], Some(60), now),
            Some(5 * 60)
        );
        assert_eq!(next_auto_update_delay_secs(&[], Some(60), now), None);
    }

    #[tokio::test]
    async fn delete_profile_heals_dangling_active_id() {
        let dir = tempfile::tempdir().unwrap();
        let mgr = ProfileManager::new(dir.path());
        let p_a = mgr
            .add_profile_with_options(
                AddProfileDto {
                    profile_type: "local".into(),
                    name: Some("A".into()),
                    url: None,
                    content: Some("proxies: []\nrules:\n  - MATCH,DIRECT\n".into()),
                    custom_ua: None,
                    send_hwid: None,
                    update_via_proxy: None,
                },
                ProfileFetchOptions::default(),
            )
            .await
            .unwrap();
        let p_b = mgr
            .add_profile_with_options(
                AddProfileDto {
                    profile_type: "local".into(),
                    name: Some("B".into()),
                    url: None,
                    content: Some("proxies: []\nrules:\n  - MATCH,REJECT\n".into()),
                    custom_ua: None,
                    send_hwid: None,
                    update_via_proxy: None,
                },
                ProfileFetchOptions::default(),
            )
            .await
            .unwrap();
        mgr.set_active_profile_id(Some("non-existent".into())).await;
        mgr.delete_profile(&p_a.id).await.unwrap();
        assert_eq!(
            mgr.get_active_profile_id().await.as_deref(),
            Some(p_b.id.as_str())
        );
    }
