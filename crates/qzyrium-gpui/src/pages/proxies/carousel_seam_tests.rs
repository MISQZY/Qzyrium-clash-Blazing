    use super::*;
    use crate::init_gpui_headless;
    use crate::state::{CoreServices, NoopDesktopHooks};
    use gpui::{AppContext as _, Modifiers, ScrollDelta, ScrollEvent, TestAppContext, TouchPhase, point, size};
    use gpui_component::scroll::ScrollbarHandle as _;
    use qzyrium_core::{MihomoApiClient, ProfileManager, ProxyGroup, SettingService};
    use std::sync::Arc;

    fn sample_groups() -> Vec<ProxyGroup> {
        vec![
            ProxyGroup {
                name: "Auto".to_string(),
                group_type: "URLTest".to_string(),
                now: "EU-1".to_string(),
                all: (1..=6).map(|i| format!("EU-{i}")).collect(),
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "Germany".to_string(),
                group_type: "Fallback".to_string(),
                now: "DE-1".to_string(),
                all: (1..=6).map(|i| format!("DE-{i}")).collect(),
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "Finland".to_string(),
                group_type: "Selector".to_string(),
                now: "FI-1".to_string(),
                all: (1..=6).map(|i| format!("FI-{i}")).collect(),
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "Netherlands".to_string(),
                group_type: "Selector".to_string(),
                now: "NL-1".to_string(),
                all: vec!["NL-1".to_string(), "NL-2".to_string()],
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "Sweden".to_string(),
                group_type: "Selector".to_string(),
                now: "SE-1".to_string(),
                all: vec!["SE-1".to_string(), "SE-2".to_string()],
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "Poland".to_string(),
                group_type: "Selector".to_string(),
                now: "PL-1".to_string(),
                all: vec!["PL-1".to_string(), "PL-2".to_string()],
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "UK".to_string(),
                group_type: "Selector".to_string(),
                now: "UK-1".to_string(),
                all: vec!["UK-1".to_string(), "UK-2".to_string()],
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "US".to_string(),
                group_type: "Selector".to_string(),
                now: "US-1".to_string(),
                all: vec!["US-1".to_string(), "US-2".to_string()],
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "EmptyGroup".to_string(),
                group_type: "Selector".to_string(),
                now: String::new(),
                all: Vec::new(),
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "Fallback".to_string(),
                group_type: "Fallback".to_string(),
                now: "Auto".to_string(),
                all: vec!["Auto".to_string(), "DIRECT".to_string()],
                hidden: false,
                icon: None,
            },
        ]
    }

    fn circular_delta(new_pos: f32, old_pos: f32, total_h: f32) -> f32 {
        let mut d = new_pos - old_pos;
        if d > total_h * 0.5 {
            d -= total_h;
        } else if d < -total_h * 0.5 {
            d += total_h;
        }
        d
    }

    #[gpui::test]
    fn diagnose_loop_seam_scrolling(cx: &mut TestAppContext) {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        let data_dir =
            std::env::temp_dir().join(format!("qzyrium-carousel-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&data_dir).expect("create test dir");
        let services = Arc::new(CoreServices {
            app_version: "0.4.1-test".to_string(),
            tokio: rt.handle().clone(),
            data_dir: data_dir.clone(),
            settings: Arc::new(SettingService::new(&data_dir)),
            profiles: Arc::new(ProfileManager::new(&data_dir)),
            api_client: Arc::new(MihomoApiClient::new(0, None)),
            hooks: Arc::new(NoopDesktopHooks),
        });

        cx.update(|app| {
            init_gpui_headless(app, "ru", "dark", &[]);
        });

        let window = cx.add_window(move |window, cx| {
            let state = cx.new(|cx| {
                let mut s = AppState::new(services.clone(), cx);
                s.proxies_ui.groups = Arc::new(sample_groups());
                s.proxies_ui.expanded_groups.insert("Auto".to_string());
                s.proxies_ui.expanded_groups.insert("Germany".to_string());
                s.proxies_ui.expanded_groups.insert("Finland".to_string());
                s.proxies_ui.expanded_groups.insert("EmptyGroup".to_string());
                s
            });
            ProxiesPageView::new(state, window, cx)
        });

        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.simulate_resize(size(px(900.0), px(600.0)));
        vcx.run_until_parked();
        let _ = vcx.refresh();
        vcx.run_until_parked();

        // Capture metrics via window root entity.
        let root_entity = window
            .root(&mut vcx)
            .expect("root view");

        let (cycle_len, total_h, is_looped, vp_h) = root_entity.read_with(&vcx, |v, _| {
            let m = v.scrollbar.borrow_metrics();
            (
                m.cycle_len(),
                m.total_height(),
                v.is_looped,
                f32::from(v.list.viewport_bounds().size.height),
            )
        });
        eprintln!(
            "[diag] initial: cycle_len={cycle_len}, total_h={total_h}, is_looped={is_looped}, vp_h={vp_h}"
        );
        assert!(is_looped, "expected looped carousel");

        let mut height_mismatches = Vec::new();
        let mut delta_mismatches = Vec::new();
        let mut transform_mismatches = Vec::new();
        let mut recenter_up_count = 0usize;
        let mut recenter_down_count = 0usize;

        let check_heights_and_transforms = |label: &str,
                                            vcx: &gpui::VisualTestContext,
                                            h_out: &mut Vec<String>,
                                            t_out: &mut Vec<String>| {
            root_entity.read_with(vcx, |v, _| {
                let top = v.list.logical_scroll_top();
                let vp = v.list.viewport_bounds();
                let vp_h_cur = f32::from(vp.size.height);
                let vp_w_cur = f32::from(vp.size.width);
                let rows = v
                    .rows_cache
                    .as_ref()
                    .map(|c| c.rows.clone())
                    .expect("rows cache");
                let virtual_count = cycle_len * carousel::LOOP_COPIES;
                let transforms = carousel::compute_carousel_transforms(
                    &rows,
                    virtual_count,
                    v.is_looped,
                    &v.list,
                    &v.scrollbar,
                    true,
                );
                let m = v.scrollbar.borrow_metrics();
                let mut cursor_y = -f32::from(top.offset_in_item);
                for offset in 0..16 {
                    let ix = top.item_ix + offset;
                    if ix >= virtual_count {
                        break;
                    }
                    let expected_h = m.row_height(ix % cycle_len);
                    let top_y = cursor_y;
                    cursor_y += expected_h;

                    if let Some(b) = v.list.bounds_for_item(ix) {
                        let actual_h = f32::from(b.size.height);
                        if (actual_h - expected_h).abs() > 0.5 {
                            h_out.push(format!(
                                "{label}: ix={ix} (local={}) actual_h={actual_h:.2} expected_h={expected_h:.2}",
                                ix % cycle_len
                            ));
                        }
                    }

                    let expected_t = carousel::compute_row_transform_with_strength(
                        top_y + expected_h * 0.5,
                        vp_h_cur,
                        vp_w_cur,
                        1.0,
                        1.0,
                    );
                    let actual_t = transforms.get(ix);
                    if (actual_t.inset_x - expected_t.inset_x).abs() > 0.5
                        || (actual_t.opacity - expected_t.opacity).abs() > 0.02
                    {
                        t_out.push(format!(
                            "{label}: ix={ix} inset=({:.2} vs {:.2}) opacity=({:.3} vs {:.3})",
                            actual_t.inset_x,
                            expected_t.inset_x,
                            actual_t.opacity,
                            expected_t.opacity
                        ));
                    }
                    if top_y > vp_h_cur + 180.0 {
                        break;
                    }
                }
            });
        };

        let scroll_step = |label: &str,
                           delta_y: f32,
                           vcx: &mut gpui::VisualTestContext,
                           height_mismatches: &mut Vec<String>,
                           delta_mismatches: &mut Vec<String>,
                           transform_mismatches: &mut Vec<String>,
                           recenter_up: &mut usize,
                           recenter_down: &mut usize| {
            let (old_ix, old_pos) = root_entity.read_with(vcx, |v, _| {
                let top = v.list.logical_scroll_top();
                let pos = -f32::from(v.scrollbar.offset().y);
                (top.item_ix, pos)
            });

            vcx.simulate_event(ScrollEvent {
                position: point(px(450.0), px(350.0)),
                delta: ScrollDelta::Pixels(point(px(0.0), px(delta_y))),
                modifiers: Modifiers::none(),
                touch_phase: TouchPhase::Moved,
                ..Default::default()
            });
            vcx.run_until_parked();
            let _ = vcx.refresh();
            vcx.run_until_parked();

            let (new_ix, new_off, new_pos) = root_entity.read_with(vcx, |v, _| {
                let top = v.list.logical_scroll_top();
                let pos = -f32::from(v.scrollbar.offset().y);
                (top.item_ix, f32::from(top.offset_in_item), pos)
            });

            let old_copy = old_ix / cycle_len;
            let new_copy = new_ix / cycle_len;
            if new_copy < old_copy && delta_y < 0.0 {
                *recenter_down += 1;
                eprintln!(
                    "[diag] RECENTER DOWN at {label}: copy {old_copy}->{new_copy}, ix {old_ix}->{new_ix}, pos {old_pos:.2}->{new_pos:.2}, off={new_off:.2}"
                );
            } else if new_copy > old_copy && delta_y > 0.0 {
                *recenter_up += 1;
                eprintln!(
                    "[diag] RECENTER UP at {label}: copy {old_copy}->{new_copy}, ix {old_ix}->{new_ix}, pos {old_pos:.2}->{new_pos:.2}, off={new_off:.2}"
                );
            }

            let actual_dy = circular_delta(new_pos, old_pos, total_h);
            let expected_dy = -delta_y;
            if (actual_dy - expected_dy).abs() > 1.0 {
                delta_mismatches.push(format!(
                    "{label}: expected_dy={expected_dy:.2}, actual_dy={actual_dy:.2} (old_ix={old_ix}->{new_ix}, old_pos={old_pos:.2}->{new_pos:.2}, off={new_off:.2})"
                ));
            }
            check_heights_and_transforms(label, vcx, height_mismatches, transform_mismatches);
        };

        assert!(total_h > 1400.0, "expected taller cycle > 1400px, got {total_h}");

        // 1. Scroll UP FIRST directly from initial open (copy 3, idx 0 — right at CycleDivider).
        let fast_up_steps = ((total_h * 2.0) / 180.0).ceil() as usize;
        for i in 0..fast_up_steps {
            scroll_step(
                &format!("up-fast-first-{i}"),
                180.0,
                &mut vcx,
                &mut height_mismatches,
                &mut delta_mismatches,
                &mut transform_mismatches,
                &mut recenter_up_count,
                &mut recenter_down_count,
            );
        }

        // 2. Slow scroll UP across 2.5 cycles.
        let slow_steps = ((total_h * 2.5) / 25.0).ceil() as usize;
        for i in 0..slow_steps {
            scroll_step(
                &format!("up-slow-{i}"),
                25.0,
                &mut vcx,
                &mut height_mismatches,
                &mut delta_mismatches,
                &mut transform_mismatches,
                &mut recenter_up_count,
                &mut recenter_down_count,
            );
        }

        // 3. Slow scroll DOWN across 2.5 cycles.
        for i in 0..slow_steps {
            scroll_step(
                &format!("down-slow-{i}"),
                -25.0,
                &mut vcx,
                &mut height_mismatches,
                &mut delta_mismatches,
                &mut transform_mismatches,
                &mut recenter_up_count,
                &mut recenter_down_count,
            );
        }

        // 4. Fast flicks DOWN across 2 cycles.
        let fast_down_steps = ((total_h * 2.0) / 180.0).ceil() as usize;
        for i in 0..fast_down_steps {
            scroll_step(
                &format!("down-fast-{i}"),
                -180.0,
                &mut vcx,
                &mut height_mismatches,
                &mut delta_mismatches,
                &mut transform_mismatches,
                &mut recenter_up_count,
                &mut recenter_down_count,
            );
        }

        eprintln!(
            "[diag] recenter_down={recenter_down_count}, recenter_up={recenter_up_count}, height_mismatches={}, delta_mismatches={}, transform_mismatches={}",
            height_mismatches.len(),
            delta_mismatches.len(),
            transform_mismatches.len()
        );
        for m in height_mismatches.iter().take(15) {
            eprintln!("[height] {m}");
        }
        for m in delta_mismatches.iter().take(15) {
            eprintln!("[delta] {m}");
        }
        for m in transform_mismatches.iter().take(15) {
            eprintln!("[transform] {m}");
        }

        let _ = std::fs::remove_dir_all(&data_dir);

        assert!(recenter_down_count > 0, "did not trigger recenter down");
        assert!(recenter_up_count > 0, "did not trigger recenter up");
        assert!(
            height_mismatches.is_empty(),
            "height mismatches detected: {}",
            height_mismatches.len()
        );
        assert!(
            delta_mismatches.is_empty(),
            "delta mismatches detected: {}",
            delta_mismatches.len()
        );
        assert!(
            transform_mismatches.is_empty(),
            "transform mismatches detected: {}",
            transform_mismatches.len()
        );
    }
