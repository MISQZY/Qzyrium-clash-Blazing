//! Global capture-phase smooth scrolling for discrete mouse-wheel events.
//!
//! Converts notched `ScrollDelta::Lines` pointer events into frame-paced
//! `ScrollDelta::Pixels` events via `window.on_next_frame(...)`, leaving
//! continuous trackpad/touch scrolling untouched.

use gpui::{
    canvas, point, px, DispatchPhase, IntoElement, MouseDownEvent, PlatformInput, ScrollDelta,
    ScrollEvent, ScrollSource, Styled, TouchPhase, Window,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

const PX_PER_LINE: f32 = 22.0;
const TAU_SECS: f32 = 0.048;
const MIN_FIRST_DT: f32 = 1.0 / 120.0;
const MAX_DT: f32 = 0.05;
const SNAP_THRESHOLD_PX: f32 = 0.35;
const MAX_REMAINING_PX: f32 = 1400.0;
const RESET_MOVE_DIST_PX: f32 = 48.0;

#[derive(Debug, Default)]
struct SmoothScrollCore {
    remaining_x: f32,
    remaining_y: f32,
    last_origin: Option<(f32, f32)>,
    first_tick: bool,
}

impl SmoothScrollCore {
    fn push_lines(&mut self, lines_x: f32, lines_y: f32, pos_x: f32, pos_y: f32) -> bool {
        if !lines_x.is_finite() || !lines_y.is_finite() || (lines_x == 0.0 && lines_y == 0.0) {
            return false;
        }
        if let Some((ox, oy)) = self.last_origin {
            if (pos_x - ox).hypot(pos_y - oy) > RESET_MOVE_DIST_PX {
                self.remaining_x = 0.0;
                self.remaining_y = 0.0;
            }
        }
        self.last_origin = Some((pos_x, pos_y));

        let dx = lines_x * PX_PER_LINE;
        let dy = lines_y * PX_PER_LINE;
        Self::accumulate_axis(&mut self.remaining_x, dx);
        Self::accumulate_axis(&mut self.remaining_y, dy);
        true
    }

    #[inline]
    fn accumulate_axis(remaining: &mut f32, delta: f32) {
        if *remaining * delta < 0.0 {
            *remaining = 0.0;
        }
        *remaining = (*remaining + delta).clamp(-MAX_REMAINING_PX, MAX_REMAINING_PX);
    }

    fn advance(&mut self, dt_secs: f32) -> Option<(f32, f32)> {
        if !self.is_active() {
            return None;
        }
        let dt = if self.first_tick {
            dt_secs.clamp(MIN_FIRST_DT, MAX_DT)
        } else {
            dt_secs.clamp(0.001, MAX_DT)
        };
        self.first_tick = false;

        let blend = 1.0 - (-dt / TAU_SECS).exp();
        let step_x = Self::step_axis(&mut self.remaining_x, blend);
        let step_y = Self::step_axis(&mut self.remaining_y, blend);
        if step_x != 0.0 || step_y != 0.0 {
            Some((step_x, step_y))
        } else {
            None
        }
    }

    #[inline]
    fn step_axis(remaining: &mut f32, blend: f32) -> f32 {
        if *remaining == 0.0 {
            0.0
        } else if remaining.abs() <= SNAP_THRESHOLD_PX {
            let step = *remaining;
            *remaining = 0.0;
            step
        } else {
            let step = *remaining * blend;
            *remaining -= step;
            step
        }
    }

    #[inline]
    fn is_active(&self) -> bool {
        self.remaining_x != 0.0 || self.remaining_y != 0.0
    }

    fn cancel(&mut self) {
        self.remaining_x = 0.0;
        self.remaining_y = 0.0;
        self.last_origin = None;
        self.first_tick = true;
    }
}

#[derive(Default)]
struct SmoothScrollRuntime {
    core: SmoothScrollCore,
    scheduled: bool,
    last_tick: Option<Instant>,
}

impl SmoothScrollRuntime {
    fn cancel(&mut self) {
        self.core.cancel();
        self.last_tick = None;
    }
}

/// Root-level smooth wheel scrolling controller.
#[derive(Clone, Default)]
pub struct SmoothScroll {
    runtime: Rc<RefCell<SmoothScrollRuntime>>,
}

impl SmoothScroll {
    pub fn new() -> Self {
        Self::default()
    }

    /// Immediately stop any in-flight wheel momentum.
    pub fn cancel(&self) {
        self.runtime.borrow_mut().cancel();
    }

    /// Zero-size overlay element that registers capture-phase listeners before workspace children.
    pub fn interceptor(&self) -> impl IntoElement {
        let runtime = self.runtime.clone();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let scroll_rt = runtime.clone();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture
                        || super::reduced_motion()
                        || event.source != ScrollSource::Pointer
                        || event.modifiers.control
                        || event.modifiers.platform
                    {
                        return;
                    }
                    let ScrollDelta::Lines(lines) = event.delta else {
                        return;
                    };

                    let should_schedule = {
                        let mut rt = scroll_rt.borrow_mut();
                        if !rt.core.push_lines(
                            lines.x,
                            lines.y,
                            event.position.x.into(),
                            event.position.y.into(),
                        ) {
                            return;
                        }
                        cx.stop_propagation();
                        if !rt.scheduled {
                            rt.scheduled = true;
                            rt.core.first_tick = true;
                            rt.last_tick = Some(Instant::now());
                            true
                        } else {
                            false
                        }
                    };

                    if should_schedule {
                        schedule_tick(scroll_rt.clone(), window);
                    }
                });

                let down_rt = runtime.clone();
                window.on_mouse_event(move |_event: &MouseDownEvent, phase, _window, _cx| {
                    if phase == DispatchPhase::Capture {
                        down_rt.borrow_mut().cancel();
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
}

fn schedule_tick(runtime: Rc<RefCell<SmoothScrollRuntime>>, window: &mut Window) {
    window.on_next_frame(move |window, cx| {
        if !window.is_window_active() || super::reduced_motion() {
            let mut rt = runtime.borrow_mut();
            rt.cancel();
            rt.scheduled = false;
            return;
        }

        let (step, keep_going) = {
            let mut rt = runtime.borrow_mut();
            let now = Instant::now();
            let dt = rt
                .last_tick
                .map(|prev| now.duration_since(prev).as_secs_f32())
                .unwrap_or(MIN_FIRST_DT);
            let step = rt.core.advance(dt);
            let keep_going = rt.core.is_active();
            rt.last_tick = keep_going.then_some(now);
            rt.scheduled = keep_going;
            (step, keep_going)
        };

        if let Some((dx, dy)) = step {
            window.dispatch_event(
                PlatformInput::Scroll(ScrollEvent {
                    position: window.mouse_position(),
                    delta: ScrollDelta::Pixels(point(px(dx), px(dy))),
                    modifiers: window.modifiers(),
                    touch_phase: TouchPhase::Moved,
                    source: ScrollSource::Pointer,
                }),
                cx,
            );
        }

        if keep_going {
            schedule_tick(runtime, window);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conserves_distance_and_settles_quickly() {
        let mut core = SmoothScrollCore::default();
        assert!(core.push_lines(0.0, -3.0, 100.0, 100.0));
        core.first_tick = true;

        let mut total_y = 0.0;
        let mut frames = 0;
        while let Some((sx, sy)) = core.advance(1.0 / 60.0) {
            assert_eq!(sx, 0.0);
            total_y += sy;
            frames += 1;
            assert!(
                frames < 40,
                "expected smooth scroll to settle in < 40 frames"
            );
        }
        assert!((total_y - (-3.0 * PX_PER_LINE)).abs() < 1e-3);
        assert!(!core.is_active());
    }

    #[test]
    fn resets_momentum_on_direction_reversal() {
        let mut core = SmoothScrollCore::default();
        assert!(core.push_lines(0.0, -5.0, 100.0, 100.0));
        core.first_tick = true;
        let _ = core.advance(1.0 / 60.0);
        assert!(core.remaining_y < 0.0);

        assert!(core.push_lines(0.0, 2.0, 100.0, 100.0));
        assert!((core.remaining_y - 2.0 * PX_PER_LINE).abs() < 1e-4);
    }

    #[test]
    fn resets_momentum_when_cursor_jumps() {
        let mut core = SmoothScrollCore::default();
        assert!(core.push_lines(0.0, -5.0, 100.0, 100.0));
        assert!(core.push_lines(0.0, -2.0, 200.0, 100.0));
        assert!((core.remaining_y - (-2.0 * PX_PER_LINE)).abs() < 1e-4);
    }

    #[test]
    fn clamps_remaining_at_max() {
        let mut core = SmoothScrollCore::default();
        assert!(core.push_lines(0.0, -1000.0, 0.0, 0.0));
        assert_eq!(core.remaining_y, -MAX_REMAINING_PX);
        assert!(core.push_lines(1000.0, 0.0, 0.0, 0.0));
        assert_eq!(core.remaining_x, MAX_REMAINING_PX);
    }

    #[test]
    fn ignores_zero_and_non_finite_deltas() {
        let mut core = SmoothScrollCore::default();
        assert!(!core.push_lines(0.0, 0.0, 10.0, 10.0));
        assert!(!core.push_lines(f32::NAN, 1.0, 10.0, 10.0));
        assert!(!core.push_lines(1.0, f32::INFINITY, 10.0, 10.0));
        assert!(!core.is_active());
    }
}
