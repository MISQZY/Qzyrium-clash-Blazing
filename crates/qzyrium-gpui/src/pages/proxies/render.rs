use super::*;

impl Render for ProxiesPageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content_w = content_viewport_size(self.state.read(cx), window).width;
        let (padding, gap) = page_spacing_for(content_w);
        let p = cx.palette().clone();

        // Adaptive column count from actual available list width (1..5 columns).
        let list_w =
            f32::from(content_w) - 2.0 * f32::from(padding) - crate::components::SCROLLBAR_GUTTER;
        let columns: usize = if list_w >= 1520.0 {
            5
        } else if list_w >= 1140.0 {
            4
        } else if list_w >= 780.0 {
            3
        } else if list_w >= 480.0 {
            2
        } else {
            1
        };
        let animate = window.is_window_active() && !reduced_motion();
        let now = Instant::now();
        let vp_h = f32::from(self.list.viewport_bounds().size.height);
        let (rows, loop_enabled, has_groups, all_expanded) =
            self.build_proxy_list_rows(columns, vp_h, animate, now, window, cx);
        let no_matches = has_groups && rows.is_empty();
        if has_groups && !no_matches && vp_h <= 0.0 {
            window.request_animation_frame();
        }
        if loop_enabled && !self.list.is_scrollbar_dragging() {
            if let Some(recentered) =
                carousel::recentered_offset(self.list.logical_scroll_top(), rows.len())
            {
                self.list.scroll_to(recentered);
            }
        }
        let virtual_count = if loop_enabled {
            rows.len() * carousel::LOOP_COPIES
        } else {
            rows.len()
        };
        let carousel_transforms = carousel::compute_carousel_transforms(
            &rows,
            virtual_count,
            loop_enabled,
            &self.list,
            &self.scrollbar,
            !reduced_motion(),
        );

        let s = self.state.read(cx);
        let running = s.core_status == CoreState::Running;
        let protocols_hidden = s
            .active_profile()
            .and_then(|prof| prof.protocols_hidden)
            .unwrap_or(false);
        let testing_all = s.proxies_ui.testing_all;

        for name in self.testing.difference(&s.proxies_ui.testing_nodes) {
            self.results.insert(name.clone(), now);
        }
        if self.testing != s.proxies_ui.testing_nodes {
            self.testing.clone_from(&s.proxies_ui.testing_nodes);
        }
        self.results
            .retain(|_, start| animate && now.duration_since(*start).as_millis() < 150);
        if !self.results.is_empty() {
            window.request_animation_frame();
        }
        let result_opacity = if self.results.is_empty() {
            HashMap::new()
        } else {
            self.results
                .iter()
                .map(|(name, start)| {
                    (
                        name.clone(),
                        cubic_bezier(
                            now.duration_since(*start).as_secs_f32() / 0.15,
                            0.0,
                            0.0,
                            0.58,
                            1.0,
                        ),
                    )
                })
                .collect::<HashMap<_, _>>()
        };
        let providers_open = s.proxies_ui.providers_open;
        let service_check_node = s.proxies_ui.service_check_node.clone();
        let any_testing = testing_all
            || !s.proxies_ui.testing_groups.is_empty()
            || !s.proxies_ui.testing_nodes.is_empty();
        let (spin_phase, border_pulse) = if any_testing && animate {
            // Pace delay-test spinner/pulse redraws to ~30 FPS instead of 144Hz full-grid frames.
            if !self.anim_timer_active {
                self.anim_timer_active = true;
                cx.spawn(async move |this, cx| loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(33))
                        .await;
                    let keep_going = this
                        .update(cx, |this, cx| {
                            let s = this.state.read(cx);
                            let still_testing = s.proxies_ui.testing_all
                                || !s.proxies_ui.testing_groups.is_empty()
                                || !s.proxies_ui.testing_nodes.is_empty();
                            if this.window_active && still_testing && !reduced_motion() {
                                cx.notify();
                                true
                            } else {
                                this.anim_timer_active = false;
                                if this.window_active {
                                    cx.notify();
                                }
                                false
                            }
                        })
                        .unwrap_or(false);
                    if !keep_going {
                        break;
                    }
                })
                .detach();
            }
            let t = self.anim_start.elapsed().as_secs_f32();
            let phase = (t / 0.8) * std::f32::consts::TAU;
            let pulse = 0.65 * pulse_alpha(t, 1.6);
            (phase, pulse)
        } else {
            (0.0_f32, 0.5_f32)
        };

        let testing_lbl: SharedString = cx.t("proxies", "testing").into();
        let state_for_list = self.state.clone();
        let p_list = p.clone();
        let timeout_lbl: SharedString = cx.t("proxies", "timeout").into();
        let test_group_lbl: SharedString = cx.t("proxies", "testGroup").into();
        let reset_auto_lbl: SharedString = cx.t("proxies", "resetToAuto").into();
        let reset_auto_tooltip: SharedString = cx.t("proxies", "resetToAutoTooltip").into();

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .p(padding)
            .gap(gap)
            .child(self.render_proxies_header(&p, has_groups, border_pulse, cx))
            // Toolbar: Adaptive Search left | [Sort -> Expand/Collapse -> Only Available switch] right
            // Hidden when no proxy groups exist, matching Electron ProxiesPage.tsx (`groupNames.length > 0`).
            .when(has_groups, |page| {
                page.child(self.render_proxies_toolbar(&p, all_expanded, cx))
            })
            // Virtualized Proxy Groups & multi-column Node Grid as a single vertical 3D carousel.
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .when(!has_groups || no_matches, |el| {
                        el.child(self.render_proxies_empty(&p, no_matches, cx))
                    })
                    .when(has_groups && !no_matches, |el| {
                        let render_ctx = ProxyListRenderCtx {
                            state: state_for_list,
                            view: cx.entity().clone(),
                            hovered_node: self.hovered_node.clone(),
                            palette: p_list,
                            columns,
                            running,
                            testing_all,
                            protocols_hidden,
                            spin_phase,
                            border_pulse,
                            result_opacity,
                            timeout_lbl,
                            testing_lbl,
                            test_group_lbl,
                            reset_auto_lbl,
                            reset_auto_tooltip,
                        };
                        el.child(
                            div()
                                .relative()
                                .flex_1()
                                .min_w(px(0.0))
                                .min_h(px(0.0))
                                .w_full()
                                .overflow_hidden()
                                .child(
                                    list(self.list.clone(), move |v_idx, _win, cx| {
                                        let cycle_len = rows.len().max(1);
                                        let local_idx = v_idx % cycle_len;
                                        let copy_idx =
                                            if loop_enabled { v_idx / cycle_len } else { 0 };
                                        let suppress_bottom_pad =
                                            loop_enabled && local_idx + 1 == cycle_len;
                                        render_proxy_list_row(
                                            v_idx,
                                            copy_idx,
                                            &rows[local_idx],
                                            &render_ctx,
                                            carousel_transforms.get(v_idx),
                                            suppress_bottom_pad,
                                            cx,
                                        )
                                    })
                                    .size_full()
                                    .pr(px(crate::components::SCROLLBAR_GUTTER)),
                                )
                                .when(!loop_enabled, |el| el.vertical_scrollbar(&self.scrollbar))
                                .when(loop_enabled, |el| {
                                    el.child(carousel::render_loop_scrollbar(
                                        self.scrollbar.clone(),
                                        p.foreground.opacity(0.35),
                                        p.foreground.opacity(0.55),
                                    ))
                                }),
                        )
                    }),
            )
            // Providers Dialog (scoped Proxy vs Rule)
            .when(providers_open, |el| {
                el.child(render_providers_dialog(self.state.clone(), window, cx))
            })
            // 2-Tab Service Check Dialog (GeoCheck + Custom Endpoints)
            .when_some(service_check_node, |el, node| {
                el.child(render_service_check_dialog(
                    self.state.clone(),
                    node,
                    window,
                    cx,
                ))
            })
    }
}
