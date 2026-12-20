use std::time::Duration;

use scheduler::Instant;
use smallvec::SmallVec;

use crate::icons::{Icon, LucideIcon};
use crate::{
    AnyElement, App, ElementId, IntoElement, ParentElement, RenderOnce, ScrollEvent, ScrollSource,
    StyleRefinement, Styled, TouchPhase, Window, div, prelude::*, px, radians,
};

const THRESHOLD: f32 = 88.;
const REST: f32 = 46.;
const SETTLE: Duration = Duration::from_millis(180);

/// Wraps a scrollable view or an empty state in a pull-to-refresh gesture.
///
/// The child handles ordinary scrolling. A fresh downward touch at its top
/// reveals the indicator. Release past the threshold to request a refresh.
/// Set `refreshing` while the request runs. External loads inhibit pulls
/// without shifting the content. Keep an accessible refresh button as well.
#[derive(IntoElement)]
pub struct PullToRefresh {
    id: ElementId,
    refreshing: bool,
    on_refresh: Box<dyn Fn(&(), &mut Window, &mut App)>,
    children: SmallVec<[AnyElement; 1]>,
    style: StyleRefinement,
}

/// Creates a [`PullToRefresh`] around its children. Give the container a
/// bounded height, for example with `.flex_1().min_h_0()` in a column.
pub fn pull_to_refresh(
    id: impl Into<ElementId>,
    refreshing: bool,
    on_refresh: impl Fn(&(), &mut Window, &mut App) + 'static,
) -> PullToRefresh {
    PullToRefresh {
        id: id.into(),
        refreshing,
        on_refresh: Box::new(on_refresh),
        children: SmallVec::new(),
        style: StyleRefinement::default(),
    }
}

impl ParentElement for PullToRefresh {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(children);
    }
}

impl Styled for PullToRefresh {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

#[derive(Default)]
struct Pull {
    distance: Option<f32>,
    requested: bool,
    height: f32,
    settling: Option<(Instant, f32)>,
}

impl Pull {
    /// Only a direct pan can arm the control. A fling may produce additional
    /// Moved and Ended events, but never a new Started event.
    fn pan(&mut self, phase: TouchPhase, dy: f32) -> bool {
        if phase == TouchPhase::Started {
            self.distance = Some(0.);
            self.settling = None;
        }
        let Some(distance) = self.distance.as_mut() else {
            return false;
        };
        *distance = (*distance + dy).max(0.);
        if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            self.requested = phase == TouchPhase::Ended && *distance >= THRESHOLD;
            self.distance = None;
            return self.requested;
        }
        false
    }

    fn display_height(&mut self, refreshing: bool, window: &Window, cx: &App) -> f32 {
        if refreshing {
            self.distance = None;
        } else if self.requested {
            self.requested = false;
            self.settling = None;
        }
        if let Some(distance) = self.distance {
            // Resistance grows with distance. At the trigger the exposed
            // strip is exactly the height of the refreshing indicator.
            self.height = 2. * REST * distance / (THRESHOLD + distance);
        } else {
            let target = if self.requested { REST } else { 0. };
            if self.height != target && !cx.reduce_motion() {
                let now = cx.background_executor().now();
                let (start, from) = *self.settling.get_or_insert((now, self.height));
                let t = now.saturating_duration_since(start).as_secs_f32() / SETTLE.as_secs_f32();
                if t < 1. {
                    window.request_animation_frame();
                    self.height = target + (from - target) * (1. - t).powi(3);
                    return self.height;
                }
            }
            self.height = target;
            self.settling = None;
        }
        self.height
    }
}

impl RenderOnce for PullToRefresh {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state((self.id.clone(), "pull"), cx, |_, _| Pull::default());
        let height = state.update(cx, |pull, cx| {
            pull.display_height(self.refreshing, window, cx)
        });
        let pending = state.read(cx).requested;
        let mut root = div().id(self.id).relative().overflow_hidden();
        crate::Refineable::refine(root.style(), &self.style);
        root.custom_scroll(
            state.entity_id(),
            move |delta, event| {
                !self.refreshing
                    && event.source == ScrollSource::Touch
                    && event.touch_phase == TouchPhase::Started
                    && delta.y > delta.x.abs()
            },
            move |event: &ScrollEvent, window, cx| {
                let phase = event.touch_phase;
                let dy = event.delta.pixel_delta(window.line_height()).y;
                let request = state.update(cx, |pull, cx| {
                    let armed = pull.distance.unwrap_or_default() >= THRESHOLD;
                    let request = pull.pan(phase, dy.into());
                    if !armed && pull.distance.unwrap_or_default() >= THRESHOLD {
                        window.haptic_feedback(crate::HapticFeedback::Impact);
                    }
                    cx.notify();
                    request
                });
                if phase == TouchPhase::Ended {
                    // A pull settles in place, so a fling must not eat the next tap.
                    window.prevent_default();
                }
                if request {
                    (self.on_refresh)(&(), window, cx);
                }
            },
        )
        // Translate the body without shrinking the list viewport or replacing
        // its scroll state. The indicator cannot intercept item taps.
        .child(
            div()
                .relative()
                .top(px(height))
                .size_full()
                .flex()
                .flex_col()
                .children(self.children),
        )
        .when(height > 0., |root| {
            let progress = (height / REST).min(1.);
            let (icon, label) = if pending {
                (Icon::new(LucideIcon::LoaderCircle).spin(), "Refreshing…")
            } else {
                (
                    Icon::new(LucideIcon::ArrowDown)
                        .rotate(radians(std::f32::consts::PI * progress)),
                    if progress >= 1. {
                        "Release to refresh"
                    } else {
                        "Pull to refresh"
                    },
                )
            };
            root.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(height))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .opacity((height / 28.).min(1.))
                    .child(icon.size(px(17.)))
                    .child(label),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Context, Render, ScrollDelta, ScrollHandle, TestAppContext, TouchEvent, TouchId,
        VisualTestContext, point,
    };
    use std::{cell::Cell, rc::Rc};

    #[derive(Clone, Default)]
    struct List {
        scroll: ScrollHandle,
        requests: Rc<Cell<u32>>,
        taps: Rc<Cell<u32>>,
    }

    impl Render for List {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            pull_to_refresh(
                "refresh",
                self.requests.get() > 0,
                cx.listener(|s, _, _, cx| {
                    s.requests.set(s.requests.get() + 1);
                    cx.notify();
                }),
            )
            .size(px(240.))
            .child(
                div()
                    .id("scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        div()
                            .id("entry")
                            .h(px(600.))
                            .on_click(cx.listener(|s, _, _, _| s.taps.set(s.taps.get() + 1))),
                    ),
            )
        }
    }

    fn setup(cx: &mut TestAppContext) -> (&mut VisualTestContext, List) {
        let list = List::default();
        let state = list.clone();
        let (_, cx) = cx.add_window_view(move |_, _| state);
        cx.run_until_parked();
        (cx, list)
    }

    fn touch(cx: &mut VisualTestContext, phase: TouchPhase, y: f32) {
        cx.simulate_event(TouchEvent {
            id: TouchId(1),
            phase,
            position: point(px(45.), px(y)),
            ..Default::default()
        });
        cx.run_until_parked();
    }

    #[crate::test]
    fn release_refreshes_once_and_a_tap_after_a_pull_still_clicks(cx: &mut TestAppContext) {
        use TouchPhase::*;
        let (cx, list) = setup(cx);
        touch(cx, Started, 20.);
        touch(cx, Moved, 140.);
        assert_eq!(list.requests.get(), 0);
        cx.executor().advance_clock(Duration::from_millis(800));
        touch(cx, Ended, 140.);
        assert_eq!(list.requests.get(), 1);
        // The spinner occupies the first 46 px. Tap the row below it.
        touch(cx, Started, 112.);
        touch(cx, Ended, 112.);
        assert_eq!(list.taps.get(), 1);
        touch(cx, Started, 20.);
        touch(cx, Moved, 150.);
        touch(cx, Ended, 150.);
        assert_eq!(list.requests.get(), 1);
        assert_eq!(list.taps.get(), 1);
    }

    #[crate::test]
    fn releasing_at_fling_speed_does_not_consume_the_next_tap(cx: &mut TestAppContext) {
        use TouchPhase::*;
        let (cx, list) = setup(cx);
        touch(cx, Started, 10.);
        for y in [38., 66., 94., 122.] {
            cx.executor().advance_clock(Duration::from_millis(12));
            touch(cx, Moved, y);
        }
        touch(cx, Ended, 122.);
        touch(cx, Started, 120.);
        touch(cx, Ended, 120.);
        assert_eq!(list.requests.get(), 1);
        assert_eq!(list.taps.get(), 1);
    }

    #[crate::test]
    fn cancellation_reversal_and_a_short_pull_never_refresh(cx: &mut TestAppContext) {
        use TouchPhase::*;
        let (cx, list) = setup(cx);
        for (peak, last, phase) in [
            (50., 50., Ended),
            (160., 50., Ended),
            (160., 160., Cancelled),
        ] {
            touch(cx, Started, 15.);
            touch(cx, Moved, peak);
            touch(cx, Moved, last);
            touch(cx, phase, last);
        }
        assert_eq!(list.requests.get(), 0);
        assert_eq!(list.taps.get(), 0);
        assert_eq!(list.scroll.offset().y, px(0.));
    }

    #[crate::test]
    fn reaching_the_top_mid_gesture_and_wheeling_do_not_refresh(cx: &mut TestAppContext) {
        use TouchPhase::*;
        let (cx, list) = setup(cx);
        touch(cx, Started, 100.);
        touch(cx, Moved, 40.);
        touch(cx, Ended, 40.);
        assert!(list.scroll.offset().y < px(0.));
        touch(cx, Started, 10.);
        touch(cx, Moved, 90.);
        touch(cx, Moved, 210.);
        touch(cx, Ended, 210.);
        assert_eq!(list.scroll.offset().y, px(0.));
        for phase in [Started, Ended] {
            cx.simulate_event(ScrollEvent {
                position: point(px(10.), px(10.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(150.))),
                touch_phase: phase,
                ..Default::default()
            });
        }
        assert_eq!(list.requests.get(), 0);
    }
}
