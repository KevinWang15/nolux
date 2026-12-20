use super::{
    motion::{Handler, Motion, measure, scroll_y, vertical},
    swipe_pager, zoomable_view,
};
use crate::{
    AnyElement, App, BackGesturePhase, ElementId, IntoElement, ParentElement, RenderOnce, Window,
    components::{ActiveTheme, Button},
    div,
    icons::LucideIcon,
    prelude::*,
    px, relative,
};
use std::rc::Rc;

/// An image viewer with paging at fit, panning while zoomed and pull-down dismissal.
/// Supply one scalable child per page. Use a full-size parent.
#[derive(IntoElement)]
pub struct SwipeableGallery {
    id: ElementId,
    index: usize,
    change: Handler<usize>,
    dismiss: Handler<()>,
    pages: Vec<AnyElement>,
}
/// The owner retains the current page when the gallery is closed.
pub fn swipeable_gallery(
    id: impl Into<ElementId>,
    index: usize,
    change: impl Fn(&usize, &mut Window, &mut App) + 'static,
    dismiss: impl Fn(&(), &mut Window, &mut App) + 'static,
) -> SwipeableGallery {
    SwipeableGallery {
        id: id.into(),
        index,
        change: Rc::new(change),
        dismiss: Rc::new(dismiss),
        pages: vec![],
    }
}
impl ParentElement for SwipeableGallery {
    fn extend(&mut self, c: impl IntoIterator<Item = AnyElement>) {
        self.pages.extend(c)
    }
}
impl RenderOnce for SwipeableGallery {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let (bounds, probe) = measure(&self.id, w, cx);
        let height = f32::from(bounds.size.height).max(1.);
        let pan = w.use_keyed_state((self.id.clone(), "dismiss"), cx, |_, _| Motion::default());
        let y = pan.update(cx, |p, cx| p.draw(w, cx));
        let n = self.pages.len();
        let current = self.index.min(n.saturating_sub(1));
        let back = self.dismiss.clone();
        let close = self.dismiss.clone();
        let pager = swipe_pager("gallery-pages", current, move |i, w, cx| {
            (self.change)(i, w, cx)
        })
        .children(self.pages.into_iter().enumerate().map(|(i, child)| {
            // Keep page slots stable, without decoding distant images.
            div().size_full().when(i.abs_diff(current) <= 1, |el| {
                el.child(zoomable_view(("photo", i)).child(child))
            })
        }));
        let t = cx.theme();
        div()
            .id(self.id)
            .relative()
            .size_full()
            .overflow_hidden()
            .occlude()
            .child(probe)
            .on_back_gesture(move |e, w, cx| {
                if e.phase == BackGesturePhase::Committed {
                    back(&(), w, cx)
                }
            })
            .custom_scroll(
                pan.entity_id(),
                |d, e| vertical(d, e) && d.y > px(0.),
                move |e, w, cx| {
                    let now = cx.background_executor().now();
                    let dismiss = pan.update(cx, |p, cx| {
                        let dest = p.pan(e.touch_phase, scroll_y(e) / height, w, now);
                        p.value = p.value.clamp(0., 1.);
                        cx.notify();
                        if let Some(to) = dest {
                            p.settle(0., now);
                            to > 0.25
                        } else {
                            false
                        }
                    });
                    if dismiss {
                        (self.dismiss)(&(), w, cx)
                    }
                },
            )
            .child(
                div()
                    .absolute()
                    .top(relative(y))
                    .size_full()
                    .opacity(1. - 0.5 * y)
                    .child(pager),
            )
            .child(
                div()
                    .absolute()
                    .top(px(8.))
                    .right(px(8.))
                    .rounded_full()
                    .bg(t.surface)
                    .child(
                        Button::icon("close", LucideIcon::X)
                            .ghost()
                            .w(px(44.))
                            .h(px(44.))
                            .tooltip_text("Close gallery")
                            .on_click(move |_, w, cx| close(&(), w, cx)),
                    ),
            )
            .when(n > 1, |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(14.))
                        .w_full()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .px(px(14.))
                                .py(px(5.))
                                .bg(t.foreground.opacity(0.88))
                                .text_color(t.background)
                                .rounded_full()
                                .text_size(px(13.))
                                .child(format!("{} / {n}", current + 1)),
                        ),
                )
            })
    }
}
