//! Animated traffic value display matching Electron's `TrafficValue.tsx`.
//!
//! Base color is `muted_foreground`. When a counter increases (and `lowMemoryMode`
//! is disabled), it highlights with `primary` for the first 35% of 2000ms (700ms)
//! and eases out back to `muted_foreground` over the remaining 65% (1300ms).
//! Respects `reduced_motion` and caller-provided `animate` gating.

use crate::components::lucide_icon;
use crate::format::format_bytes_locale;
use crate::theme::{QzyriumPalette, mix_hsla};
use gpui::{
    Animation, AnimationExt as _, AnyElement, IntoElement, ParentElement, Pixels, SharedString,
    Styled, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt as _;
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub(super) const TRAFFIC_PULSE_DURATION: Duration = Duration::from_millis(2000);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TrafficDirection {
    Download,
    Upload,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct TrafficPulse {
    pub gen: u64,
    pub started_at: Instant,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum PulseTarget {
    Hero,
    Proc(String),
    Conn(String),
    Detail(String),
}

#[derive(Clone, Copy, Debug)]
struct TrafficEntry {
    last_value: u64,
    pulse: Option<TrafficPulse>,
}

#[derive(Clone, Copy, Debug)]
struct TrafficPairEntry {
    dl: TrafficEntry,
    ul: TrafficEntry,
    seen_epoch: u64,
}

pub(super) type ActivePulseMap = HashMap<PulseTarget, (Option<TrafficPulse>, Option<TrafficPulse>)>;

/// Computes the `primary` color blend weight (1.0 -> 0.0) for a normalized progress in `0.0..=1.0`.
/// Holds at 1.0 until 0.35, then eases out quadratically to 0.0 at 1.0.
pub(super) fn pulse_primary_weight(progress: f32) -> f32 {
    if progress <= 0.35 {
        1.0
    } else if progress >= 1.0 {
        0.0
    } else {
        let u = (progress - 0.35) / 0.65;
        (1.0 - u).powi(2)
    }
}

#[derive(Default)]
pub(super) struct TrafficPulseTracker {
    entries: HashMap<PulseTarget, TrafficPairEntry>,
    next_gen: u64,
    epoch: u64,
}

fn update_single_entry(
    entry: &mut TrafficEntry,
    value: u64,
    now: Instant,
    next_gen: &mut u64,
) {
    if value > entry.last_value {
        entry.last_value = value;
        *next_gen = next_gen.wrapping_add(1);
        entry.pulse = Some(TrafficPulse {
            gen: *next_gen,
            started_at: now,
        });
    } else if value < entry.last_value {
        entry.last_value = value;
        entry.pulse = None;
    } else if entry
        .pulse
        .is_some_and(|p| now.saturating_duration_since(p.started_at) >= TRAFFIC_PULSE_DURATION)
    {
        entry.pulse = None;
    }
}

impl TrafficPulseTracker {
    pub(super) fn clear_and_shrink(&mut self) {
        if !self.entries.is_empty() {
            self.entries.clear();
            self.entries.shrink_to_fit();
        }
    }

    pub(super) fn begin_sync(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    pub(super) fn observe_pair_at(&mut self, target: PulseTarget, dl: u64, ul: u64, now: Instant) {
        let epoch = self.epoch;
        if let Some(pair) = self.entries.get_mut(&target) {
            update_single_entry(&mut pair.dl, dl, now, &mut self.next_gen);
            update_single_entry(&mut pair.ul, ul, now, &mut self.next_gen);
            pair.seen_epoch = epoch;
        } else {
            self.entries.insert(
                target,
                TrafficPairEntry {
                    dl: TrafficEntry {
                        last_value: dl,
                        pulse: None,
                    },
                    ul: TrafficEntry {
                        last_value: ul,
                        pulse: None,
                    },
                    seen_epoch: epoch,
                },
            );
        }
    }

    pub(super) fn finish_sync(&mut self) {
        let epoch = self.epoch;
        self.entries.retain(|_, entry| entry.seen_epoch == epoch);
    }

    pub(super) fn active_pulses(&self, now: Instant) -> ActivePulseMap {
        self.entries
            .iter()
            .filter_map(|(target, pair)| {
                let dl = pair
                    .dl
                    .pulse
                    .filter(|p| now.saturating_duration_since(p.started_at) < TRAFFIC_PULSE_DURATION);
                let ul = pair
                    .ul
                    .pulse
                    .filter(|p| now.saturating_duration_since(p.started_at) < TRAFFIC_PULSE_DURATION);
                if dl.is_some() || ul.is_some() {
                    Some((target.clone(), (dl, ul)))
                } else {
                    None
                }
            })
            .collect()
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_traffic_value(
    p: &QzyriumPalette,
    anim_key: &str,
    value: u64,
    direction: TrafficDirection,
    pulse: Option<TrafficPulse>,
    show_icon: bool,
    font_size: Pixels,
    semibold: bool,
    animate: bool,
    locale: &str,
    mono: SharedString,
) -> AnyElement {
    let formatted = format_bytes_locale(value, locale);
    let icon_name = match direction {
        TrafficDirection::Download => "arrow-down",
        TrafficDirection::Upload => "arrow-up",
    };
    let primary = p.primary;
    let base_color = p.muted_foreground;

    let style_el = move |el: gpui::Div, color: gpui::Hsla| {
        el.flex()
            .items_center()
            .gap(px(2.0))
            .text_size(font_size)
            .font_family(mono.clone())
            .when(semibold, |e| e.font_semibold())
            .when(!semibold, |e| e.font_medium())
            .text_color(color)
            .child(formatted.clone())
            .when(show_icon, |e| {
                e.child(lucide_icon(icon_name, px(12.0), color))
            })
    };

    if animate && !crate::components::reduced_motion() {
        if let Some(pulse) = pulse {
            let elapsed = pulse.started_at.elapsed();
            if elapsed < TRAFFIC_PULSE_DURATION {
                let remaining = TRAFFIC_PULSE_DURATION.saturating_sub(elapsed);
                let anim_id = SharedString::from(format!("traffic-pulse-{anim_key}-{}", pulse.gen));
                return div()
                    .with_animation(anim_id, Animation::new(remaining), move |el, _| {
                        let progress =
                            (pulse.started_at.elapsed().as_secs_f32() / 2.0).clamp(0.0, 1.0);
                        let color = mix_hsla(primary, pulse_primary_weight(progress), base_color);
                        style_el(el, color)
                    })
                    .into_any_element();
            }
        }
    }

    style_el(div(), base_color).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulse_weight_holds_then_eases_out() {
        assert_eq!(pulse_primary_weight(0.0), 1.0);
        assert_eq!(pulse_primary_weight(0.35), 1.0);
        let mid = pulse_primary_weight(0.675);
        assert!((mid - 0.25).abs() < 1e-4, "expected 0.25, got {mid}");
        assert_eq!(pulse_primary_weight(1.0), 0.0);
        assert_eq!(pulse_primary_weight(1.5), 0.0);
    }

    #[test]
    fn tracker_lifecycle_and_low_memory() {
        let t0 = Instant::now();
        let mut tracker = TrafficPulseTracker::default();
        let key = PulseTarget::Conn("k".to_string());

        // First sight does not pulse.
        tracker.begin_sync();
        tracker.observe_pair_at(key.clone(), 100, 50, t0);
        tracker.finish_sync();
        assert!(tracker.entries[&key].dl.pulse.is_none());

        // Increase triggers pulse.
        tracker.begin_sync();
        tracker.observe_pair_at(key.clone(), 200, 50, t0 + Duration::from_millis(100));
        tracker.finish_sync();
        let pulse_gen = tracker.entries[&key].dl.pulse.expect("pulse").gen;

        // Equal value preserves existing pulse.
        tracker.begin_sync();
        tracker.observe_pair_at(key.clone(), 200, 50, t0 + Duration::from_millis(200));
        tracker.finish_sync();
        assert_eq!(tracker.entries[&key].dl.pulse.expect("pulse").gen, pulse_gen);

        // Decrease cancels pulse.
        tracker.begin_sync();
        tracker.observe_pair_at(key.clone(), 150, 50, t0 + Duration::from_millis(300));
        tracker.finish_sync();
        assert!(tracker.entries[&key].dl.pulse.is_none());

        // Another increase pulses, then clear_and_shrink frees tracker.
        tracker.begin_sync();
        tracker.observe_pair_at(key.clone(), 300, 50, t0 + Duration::from_millis(400));
        tracker.finish_sync();
        assert!(tracker.entries[&key].dl.pulse.is_some());

        tracker.clear_and_shrink();
        assert!(tracker.entries.is_empty());

        // Re-observing after clear baselines without pulsing.
        tracker.begin_sync();
        tracker.observe_pair_at(key.clone(), 400, 50, t0 + Duration::from_millis(500));
        tracker.finish_sync();
        assert!(tracker.entries[&key].dl.pulse.is_none());

        // Missing keys are pruned on finish_sync.
        tracker.begin_sync();
        tracker.finish_sync();
        assert!(tracker.entries.is_empty());
    }
}
