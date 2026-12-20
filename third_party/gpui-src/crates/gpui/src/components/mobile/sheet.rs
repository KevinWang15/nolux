use super::motion::{Handler, Motion, measure, scroll_y, vertical};
use crate::components::{ActiveTheme, focus::modal_focus};
use crate::{
    AnyElement, App, BackGesturePhase, ElementId, FontWeight, IntoElement, KeyDownEvent,
    ParentElement, RenderOnce, SharedString, Window, black, div, prelude::*, px,
};
use smallvec::SmallVec;
use std::rc::Rc;

/// A bottom-aligned panel within its parent. Render it last in a relative
/// container, including when closed, so focus and the exit animation can finish.
#[derive(IntoElement)]
pub struct BottomSheet {
    id: ElementId,
    open: bool,
    stops: Vec<f32>,
    title: Option<SharedString>,
    close: Handler<()>,
    children: SmallVec<[AnyElement; 1]>,
}

/// A draggable sheet with an independently scrollable body at its largest stop.
pub fn bottom_sheet(
    id: impl Into<ElementId>,
    open: bool,
    on_dismiss: impl Fn(&(), &mut Window, &mut App) + 'static,
) -> BottomSheet {
    BottomSheet {
        id: id.into(),
        open,
        stops: vec![0.55, 1.],
        title: None,
        close: Rc::new(on_dismiss),
        children: SmallVec::new(),
    }
}
impl BottomSheet {
    /// Fractions of the available height. Opens at the smallest stop.
    pub fn snap_points(mut self, points: impl IntoIterator<Item = f32>) -> Self {
        let mut stops: Vec<_> = points.into_iter().filter(|v| *v > 0. && *v <= 1.).collect();
        stops.sort_by(f32::total_cmp);
        stops.dedup();
        if !stops.is_empty() {
            self.stops = stops;
        }
        self
    }
    /// A heading above the scrolling content.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }
}
impl ParentElement for BottomSheet {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(children);
    }
}
fn nearest_stop(stops: &[f32], projected: f32) -> f32 {
    stops.iter().copied().fold(stops[0], |best, n| {
        if (n - projected).abs() < (best - projected).abs() {
            n
        } else {
            best
        }
    })
}

impl RenderOnce for BottomSheet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = modal_focus((self.id.clone(), "focus"), self.open, window, cx);
        let theme = cx.theme();
        let (bounds, probe) = measure(&self.id, window, cx);
        let safe = window.fully_visible_bounds();
        let available = bounds.intersect(&safe);
        let extent = f32::from(available.size.height).max(1.);
        let bottom = (bounds.bottom() - safe.bottom()).max(px(0.));
        let state =
            window.use_keyed_state((self.id.clone(), "sheet"), cx, |_, _| Motion::default());
        let first = self.stops[0];
        let max = *self.stops.last().unwrap();
        let height = state.update(cx, |motion, cx| {
            // Content-sized sheets can change stops when the keyboard or
            // available height changes. Keep the nearest open stop.
            let target = if self.open {
                nearest_stop(&self.stops, motion.target)
            } else {
                0.
            };
            motion.follow(target, window, cx).clamp(0., max)
        });
        let root = div().absolute().inset_0().child(probe);
        if !self.open && height == 0. {
            return root.into_any_element();
        }
        let escape = self.close.clone();
        let back = self.close.clone();
        let shade = self.close.clone();
        let panel = div()
            .id("surface")
            .relative()
            .w_full()
            .h(px(extent * height))
            .bg(theme.surface)
            .text_color(theme.foreground)
            .rounded_t(px(22.))
            .overflow_hidden()
            .flex()
            .flex_col()
            .occlude()
            .custom_scroll(state.entity_id(), vertical, move |e, window, cx| {
                let now = cx.background_executor().now();
                let dismiss = state.update(cx, |motion, cx| {
                    let end = motion.pan(e.touch_phase, -scroll_y(e) / extent, window, now);
                    motion.value = motion.value.clamp(0., max);
                    cx.notify();
                    if let Some(projected) = end {
                        let to = if projected <= first * 0.5 {
                            0.
                        } else {
                            nearest_stop(&self.stops, projected)
                        };
                        motion.settle(to, now);
                        return to == 0.;
                    }
                    false
                });
                if dismiss {
                    (self.close)(&(), window, cx);
                }
            })
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .justify_center()
                    .py(px(12.))
                    .cursor_grab()
                    .child(
                        div()
                            .w(px(38.))
                            .h(px(4.))
                            .rounded_full()
                            .bg(theme.muted_foreground.opacity(0.45)),
                    ),
            )
            .when_some(self.title, |d, title| {
                d.child(
                    div()
                        .px(px(20.))
                        .pb(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
            })
            .child(
                div()
                    .id("sheet-content")
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .when(height >= max - 0.001, |d| {
                        d.overflow_y_scroll().restrict_scroll_to_axis()
                    })
                    .children(self.children),
            );
        root.id(self.id)
            .when(self.open, |el| el.track_focus(&focus).focus_trap())
            .occlude()
            .overflow_hidden()
            .on_key_down(move |e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    escape(&(), w, cx);
                    cx.stop_propagation();
                }
            })
            .on_back_gesture(move |e, w, cx| {
                if e.phase == BackGesturePhase::Committed {
                    back(&(), w, cx)
                }
            })
            .child(
                div()
                    .id("scrim")
                    .absolute()
                    .inset_0()
                    .bg(black().opacity(0.38 * (height / first).min(1.)))
                    .on_click(move |_, w, cx| shade(&(), w, cx)),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(bottom)
                    .child(panel),
            )
            // Keep the exit animation visible without accepting a second
            // tap on the sheet, its backdrop, or the content behind it.
            .when(!self.open, |el| {
                el.child(div().absolute().inset_0().occlude())
            })
            .into_any_element()
    }
}
