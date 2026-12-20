//! Motion shared by controls that finish a direct touch at a resting position.
//! The window routes each gesture to one owner, including across long pauses.
use crate::{
    App, Bounds, ElementId, IntoElement, Pixels, ScrollEvent, ScrollSource, TouchPhase, Window,
    canvas, prelude::*, px,
};
use scheduler::Instant;
use std::{cell::Cell, rc::Rc};

pub(super) type Handler<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

pub(super) fn horizontal(delta: crate::Point<Pixels>, e: &ScrollEvent) -> bool {
    e.source == ScrollSource::Touch
        && e.touch_phase == TouchPhase::Started
        && delta.x.abs() > delta.y.abs()
}

pub(super) fn vertical(delta: crate::Point<Pixels>, e: &ScrollEvent) -> bool {
    e.source == ScrollSource::Touch
        && e.touch_phase == TouchPhase::Started
        && delta.y.abs() > delta.x.abs()
}

// Containers can be embedded in a split view or simulator. Never infer their
// size from the whole window. A scroll can move the origin even when size stays fixed.
pub(super) fn measure(
    id: &ElementId,
    window: &mut Window,
    cx: &mut App,
) -> (Bounds<Pixels>, impl IntoElement + use<>) {
    let cell = window
        .use_keyed_state((id.clone(), "bounds"), cx, |_, _| {
            Rc::new(Cell::new(Bounds::<Pixels>::default()))
        })
        .read(cx)
        .clone();
    (
        cell.get(),
        canvas(
            move |bounds, window, _| {
                if cell.replace(bounds) != bounds {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    )
}

#[derive(Default)]
pub(super) struct Motion {
    pub value: f32,
    pub target: f32,
    pub origin: f32,
    start: Option<(Instant, f32)>,
    sample: Option<Instant>,
    velocity: f32,
}

impl Motion {
    pub fn at(value: f32) -> Self {
        Self {
            value,
            target: value,
            ..Self::default()
        }
    }
    pub fn dragging(&self) -> bool {
        self.sample.is_some()
    }
    pub fn settle(&mut self, to: f32, now: Instant) {
        self.sample = None;
        self.target = to;
        self.start = Some((now, self.value));
    }
    /// A change from the owner supersedes a gesture that started on the old value.
    pub fn follow(&mut self, target: f32, window: &Window, cx: &App) -> f32 {
        if self.target != target {
            self.settle(target, cx.background_executor().now());
        }
        self.draw(window, cx)
    }
    pub fn draw(&mut self, window: &Window, cx: &App) -> f32 {
        if let Some((start, from)) = self.start {
            let t = cx
                .background_executor()
                .now()
                .saturating_duration_since(start)
                .as_secs_f32();
            if cx.reduce_motion() || t >= 0.32 || (from - self.target).abs() < 0.001 {
                self.value = self.target;
                self.start = None;
            } else {
                // Critically damped spring with no overshoot at the bounds.
                let k = t * 23.;
                self.value = self.target + (from - self.target) * (1. + k) * (-k).exp();
                window.request_animation_frame();
            }
        }
        self.value
    }
    // Return a projected landing point once, on release. Ignore synthetic
    // momentum following the end of a direct pan.
    pub fn pan(
        &mut self,
        phase: TouchPhase,
        delta: f32,
        window: &mut Window,
        now: Instant,
    ) -> Option<f32> {
        if phase == TouchPhase::Started {
            self.start = None;
            self.origin = self.value;
            self.velocity = 0.;
            self.sample = Some(now);
        }
        let last = self.sample?;
        let elapsed = now.saturating_duration_since(last).as_secs_f32();
        if elapsed > 0.10 {
            self.velocity = 0.;
        }
        if delta != 0. {
            if elapsed > 0. && elapsed <= 0.10 {
                self.velocity = 0.5 * self.velocity + 0.5 * delta / elapsed.max(0.008);
            }
            self.value += delta;
            self.sample = Some(now);
        }
        match phase {
            TouchPhase::Ended => {
                window.prevent_default();
                self.sample = None;
                Some(self.value + self.velocity * 0.14)
            }
            TouchPhase::Cancelled => {
                self.settle(self.target, now);
                None
            }
            _ => None,
        }
    }
}

pub(super) fn scroll_y(e: &ScrollEvent) -> f32 {
    e.delta.pixel_delta(px(22.)).y.into()
}
pub(super) fn scroll_x(e: &ScrollEvent) -> f32 {
    e.delta.pixel_delta(px(22.)).x.into()
}
