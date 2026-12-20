//! Frame-driven auto-scroll during a captured drag.
use crate::{Bounds, Pixels, Point, ScrollHandle, Window, px};
use scheduler::Instant;

/// Tracks one drag. Drop it on release or cancellation. Call once per frame
/// while the finger is held, including frames without new pointer events.
#[derive(Default, Clone, Copy)]
pub struct EdgeAutoScroll {
    last: Option<Instant>,
}

impl EdgeAutoScroll {
    /// Signed distance to scroll the viewport. Positive means down or right.
    /// The edge band shrinks in a small viewport so there is always a neutral zone.
    pub fn step(&mut self, start: Pixels, end: Pixels, finger: Pixels, now: Instant) -> Pixels {
        let band = ((end - start) * 0.25).min(px(48.));
        if band <= px(0.) {
            self.last = None;
            return px(0.);
        }
        let speed = ((finger - end + band) / band).clamp(0., 1.)
            - ((start + band - finger) / band).clamp(0., 1.);
        if speed == 0. {
            self.last = None;
            return px(0.);
        }
        let dt = self.last.replace(now).map_or(1. / 60., |t| {
            now.saturating_duration_since(t).as_secs_f32().min(0.05)
        });
        px(speed * speed.abs() * 680. * dt)
    }

    /// Pan a GPUI scroll view vertically. Stop scheduling frames at either limit.
    pub fn scroll_y(
        &mut self,
        scroll: &ScrollHandle,
        position: Point<Pixels>,
        now: Instant,
        window: &Window,
    ) -> Pixels {
        let bounds: Bounds<Pixels> = scroll.bounds().intersect(&window.fully_visible_bounds());
        let step = self.step(bounds.top(), bounds.bottom(), position.y, now);
        let mut offset = scroll.offset();
        let before = offset.y;
        offset.y = (offset.y - step).clamp(-scroll.max_offset().y, px(0.));
        if before != offset.y {
            scroll.set_offset(offset);
            window.request_animation_frame();
        }
        before - offset.y
    }
}
