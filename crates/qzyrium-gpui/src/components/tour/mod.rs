//! Onboarding interactive 9-step Tour Overlay, exact vector Cyber-Glitch Cat Mascot
//! (`TourMascot.tsx` 8 poses + theme-adaptive SVG colors), floating SmartClipboardBanner,
//! and real GitHub-backed WhatsNewDialog.

mod mascot;
mod overlay;
mod whats_new;

pub use mascot::{render_tour_mascot, MascotPose};
pub use overlay::render_tour_overlay;
pub use whats_new::{render_smart_clipboard_banner, render_whats_new_dialog};

use gpui::{Bounds, Pixels};
use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    static TOUR_TARGETS: RefCell<HashMap<&'static str, Bounds<Pixels>>> = RefCell::new(HashMap::new());
}

pub fn record_tour_target(name: &'static str, bounds: Bounds<Pixels>) {
    if f32::from(bounds.size.width) > 1.0 && f32::from(bounds.size.height) > 1.0 {
        TOUR_TARGETS.with(|m| {
            m.borrow_mut().insert(name, bounds);
        });
    }
}

pub fn get_tour_target(name: &'static str) -> Option<Bounds<Pixels>> {
    TOUR_TARGETS.with(|m| m.borrow().get(name).copied())
}
