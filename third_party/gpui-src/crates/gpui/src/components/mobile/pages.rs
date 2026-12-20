use super::motion::{Handler, Motion, horizontal, measure, scroll_x};
use crate::components::ActiveTheme;
use crate::{
    AnyElement, App, BackGesturePhase, ElementId, IntoElement, MouseButton, NavigationDirection,
    ParentElement, RenderOnce, Window, div, prelude::*, px, relative,
};
use std::rc::Rc;

/// Controlled page container. Keep pages in stable order to retain child state.
/// A navigation stack allows edge-back. A pager allows movement in both directions.
#[derive(IntoElement)]
pub struct MobilePages {
    id: ElementId,
    index: usize,
    stack: bool,
    enabled: bool,
    on_change: Handler<usize>,
    children: Vec<AnyElement>,
}
/// Present the child at `index` above earlier pages. Change the index to push
/// or pop. A completed back gesture requests the preceding index from the owner.
pub fn navigation_stack(
    id: impl Into<ElementId>,
    index: usize,
    on_change: impl Fn(&usize, &mut Window, &mut App) + 'static,
) -> MobilePages {
    MobilePages {
        id: id.into(),
        index,
        stack: true,
        enabled: true,
        on_change: Rc::new(on_change),
        children: Vec::new(),
    }
}
/// Slide between adjacent pages by dragging horizontally.
pub fn swipe_pager(
    id: impl Into<ElementId>,
    index: usize,
    on_change: impl Fn(&usize, &mut Window, &mut App) + 'static,
) -> MobilePages {
    MobilePages {
        stack: false,
        ..navigation_stack(id, index, on_change)
    }
}
impl MobilePages {
    /// Disable interactive changes, for example while editing an unsaved form.
    pub fn gestures_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}
impl ParentElement for MobilePages {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(children)
    }
}

impl RenderOnce for MobilePages {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let n = self.children.len().saturating_sub(1);
        let current = self.index.min(n);
        let base = current as f32;
        let stack = self.stack;
        let (bounds, probe) = measure(&self.id, w, cx);
        let width = f32::from(bounds.size.width).max(1.);
        let motion = w.use_keyed_state((self.id.clone(), "pages"), cx, |_, _| Motion::at(base));
        let interactive = self.enabled && n > 0;
        let pos = motion.update(cx, |m, cx| {
            // Removing the scroll region also removes its release listener.
            if !interactive && m.dragging() {
                m.settle(base, cx.background_executor().now());
            }
            m.follow(base, w, cx)
        });
        let can_back = current > 0 && self.enabled;
        let mut root = div()
            .id(self.id)
            .relative()
            .size_full()
            .overflow_hidden()
            .child(probe);
        // Hit testing uses the original start point throughout a system back
        // gesture. Keep the listener stationary and above the covered pages,
        // so the moving page cannot hide it or leave it behind.
        let mut backdrop = div().absolute().inset_0().occlude();
        if stack && can_back {
            let change = self.on_change.clone();
            let mouse_back = change.clone();
            let slide = motion.clone();
            backdrop = backdrop
                .on_mouse_down(
                    MouseButton::Navigate(NavigationDirection::Back),
                    move |_, w, cx| {
                        mouse_back(&(current - 1), w, cx);
                        cx.stop_propagation();
                    },
                )
                .on_back_gesture(move |e, w, cx| {
                    slide.update(cx, |m, cx| {
                        let now = cx.background_executor().now();
                        match e.phase {
                            BackGesturePhase::Started | BackGesturePhase::Progressed => {
                                *m = Motion::at(base);
                                m.value = base - e.progress.clamp(0., 1.);
                            }
                            BackGesturePhase::Committed | BackGesturePhase::Cancelled => {
                                m.settle(base, now)
                            }
                        }
                        cx.notify();
                    });
                    if e.phase == BackGesturePhase::Committed {
                        change(&(current - 1), w, cx);
                    }
                });
        }
        if interactive {
            root = root
                .when(stack, |d| d.prioritize_touch_scroll())
                .custom_scroll(
                    motion.entity_id(),
                    move |d, e| {
                        horizontal(d, e)
                            && if stack {
                                can_back && d.x > px(0.) && e.position.x - bounds.left() < px(32.)
                            } else {
                                if d.x > px(0.) { can_back } else { current < n }
                            }
                    },
                    move |e, w, cx| {
                        let now = cx.background_executor().now();
                        let next = motion.update(cx, |m, cx| {
                            let end = m.pan(e.touch_phase, -scroll_x(e) / width, w, now);
                            let min = (base - 1.).max(0.);
                            let max = if stack {
                                base
                            } else {
                                (base + 1.).min(n as f32)
                            };
                            m.value = m.value.clamp(min, max);
                            cx.notify();
                            end.map(|dest| {
                                m.settle(base, now);
                                dest.round().clamp(min, max) as usize
                            })
                        });
                        if let Some(page) = next
                            && page != current
                        {
                            (self.on_change)(&page, w, cx);
                        }
                    },
                );
        }
        let mut pages = self.children.into_iter().enumerate().map(|(i, child)| {
            let offset = i as f32 - pos;
            let x = if stack && offset < 0. {
                if offset <= -1. { -1. } else { offset * 0.24 }
            } else {
                offset
            };
            div()
                .id(("page", i))
                .absolute()
                .top_0()
                .left(relative(x))
                .size_full()
                .overflow_hidden()
                .bg(theme.background)
                .child(child)
        });
        if stack && current > 0 {
            root = root.children(pages.by_ref().take(current)).child(backdrop);
        }
        root.children(pages)
    }
}
