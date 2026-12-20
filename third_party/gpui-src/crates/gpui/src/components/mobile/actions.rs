use super::motion::{Handler, Motion, horizontal, measure, scroll_x};
use crate::components::ActiveTheme;
use crate::icons::{Icon, LucideIcon};
use crate::{
    AnyElement, App, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, TouchPhase,
    WeakEntity, Window, div, prelude::*, px,
};
use smallvec::SmallVec;
use std::{cell::RefCell, rc::Rc};

/// A labeled command shared by swipe rows, sheets and floating action buttons.
#[derive(Clone)]
pub struct MobileAction {
    pub(super) label: SharedString,
    pub(super) icon: LucideIcon,
    pub(super) destructive: bool,
    pub(super) run: Handler<()>,
}
impl MobileAction {
    /// Creates a command with a text label even when only the icon is shown.
    pub fn new(
        label: impl Into<SharedString>,
        icon: LucideIcon,
        run: impl Fn(&(), &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            icon,
            destructive: false,
            run: Rc::new(run),
        }
    }
    /// Use the theme's destructive color. Confirmation belongs to the caller.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }
}

/// Share one group across the rows of a list to keep only one row open.
#[derive(Default, Clone)]
pub struct SwipeGroup(Rc<RefCell<Option<WeakEntity<Motion>>>>);

/// A row that reveals actions on either side while leaving vertical pans to the list.
#[derive(IntoElement)]
pub struct SwipeActions {
    id: ElementId,
    leading: Vec<MobileAction>,
    trailing: Vec<MobileAction>,
    group: Option<SwipeGroup>,
    full: bool,
    body: SmallVec<[AnyElement; 1]>,
}
/// Wrap an ordinary row. The row supplies its own height and background.
pub fn swipe_actions(id: impl Into<ElementId>) -> SwipeActions {
    SwipeActions {
        id: id.into(),
        leading: vec![],
        trailing: vec![],
        group: None,
        full: false,
        body: SmallVec::new(),
    }
}
impl SwipeActions {
    /// Reveal this action by swiping right.
    pub fn leading(mut self, action: MobileAction) -> Self {
        self.leading.push(action);
        self
    }
    /// Reveal this action by swiping left.
    pub fn trailing(mut self, action: MobileAction) -> Self {
        self.trailing.push(action);
        self
    }
    /// Close the previous row when a new swipe starts.
    pub fn group(mut self, group: &SwipeGroup) -> Self {
        self.group = Some(group.clone());
        self
    }
    /// Run the first action after dragging through two thirds of the remaining row.
    pub fn full_swipe(mut self, enabled: bool) -> Self {
        self.full = enabled;
        self
    }
}
impl ParentElement for SwipeActions {
    fn extend(&mut self, e: impl IntoIterator<Item = AnyElement>) {
        self.body.extend(e)
    }
}
impl RenderOnce for SwipeActions {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (bounds, probe) = measure(&self.id, window, cx);
        let width = f32::from(bounds.size.width);
        let state =
            window.use_keyed_state((self.id.clone(), "slide"), cx, |_, _| Motion::default());
        let mut row = div()
            .id(self.id)
            .relative()
            .w_full()
            .overflow_hidden()
            .child(probe);
        let unit = 76f32.min(width / (self.leading.len().max(self.trailing.len()) + 1) as f32);
        let left = self.leading.len() as f32 * unit;
        let right = self.trailing.len() as f32 * unit;
        let (x, dragging) = state.update(cx, |m, cx| {
            // The revealed side is stable, but its width can change with
            // rotation or the actions available for this row.
            let target = if m.target > 0. {
                left
            } else if m.target < 0. {
                -right
            } else {
                0.
            };
            (m.follow(target, window, cx), m.dragging())
        });
        // Resist dragging beyond the commands without losing the raw distance
        // needed when the user reverses direction.
        let extent = if x > 0. { left } else { right };
        let extra = (x.abs() - extent).max(0.);
        let x = if !self.full && extra > 0. {
            x.signum() * (extent + 32. * extra / (extra + 96.))
        } else {
            x
        };
        let open = x.abs() > 0.5;
        if open {
            let actions = if x > 0. {
                &self.leading
            } else {
                &self.trailing
            };
            let mut buttons = div()
                .absolute()
                .top_0()
                .bottom_0()
                .flex()
                .w(px(x.abs()))
                .when(x > 0., |d| d.left_0())
                .when(x <= 0., |d| d.right_0());
            for (i, a) in actions.iter().enumerate() {
                let run = a.run.clone();
                let slide = state.clone();
                buttons = buttons.child(
                    div()
                        .id(("action", i))
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(3.))
                        .overflow_hidden()
                        .cursor_pointer()
                        .aria_label(a.label.clone())
                        .bg(if a.destructive {
                            theme.destructive
                        } else if i == 0 {
                            theme.primary
                        } else {
                            theme.foreground
                        })
                        .text_color(if a.destructive {
                            theme.destructive_foreground
                        } else if i == 0 {
                            theme.primary_foreground
                        } else {
                            theme.background
                        })
                        .child(Icon::new(a.icon).size(px(18.)))
                        .child(div().text_size(px(12.)).child(a.label.clone()))
                        .on_click(move |_, w, cx| {
                            slide.update(cx, |m, cx| {
                                m.settle(0., cx.background_executor().now());
                                cx.notify();
                            });
                            run(&(), w, cx);
                        }),
                );
            }
            row = row.child(buttons);
        }
        let close = state.clone();
        let child = div()
            .relative()
            .left(px(x))
            .w_full()
            .children(self.body)
            // The open-row tap shield must not hide a pinch target while
            // a drag is in progress. A pinch cancels the pending swipe.
            .when(open && !dragging, |d| {
                d.child(div().id("close").absolute().inset_0().occlude().on_click(
                    move |_, _, cx| {
                        close.update(cx, |m, cx| {
                            m.settle(0., cx.background_executor().now());
                            cx.notify();
                        })
                    },
                ))
            });
        row.child(child).custom_scroll(
            state.entity_id(),
            move |d, e| {
                horizontal(d, e) && (open || if d.x > px(0.) { left > 0. } else { right > 0. })
            },
            move |e, w, cx| {
                let now = cx.background_executor().now();
                if e.touch_phase == TouchPhase::Started
                    && let Some(group) = &self.group
                    && let Some(previous) = group
                        .0
                        .replace(Some(state.downgrade()))
                        .and_then(|v| v.upgrade())
                    && previous != state
                {
                    previous.update(cx, |m, cx| {
                        m.settle(0., now);
                        cx.notify();
                    });
                }
                let execute = state.update(cx, |m, cx| {
                    let projected = m.pan(e.touch_phase, scroll_x(e), w, now);
                    let bound = |side: f32| if side > 0. { width } else { 0. };
                    m.value = m.value.clamp(-bound(right), bound(left));
                    cx.notify();
                    if let Some(end) = projected {
                        // An already revealed action must not execute on a closing swipe.
                        let start = (m.origin * m.value.signum()).max(0.);
                        let execute = self.full
                            && width > start
                            && m.value.abs() - start >= (width - start) * 2. / 3.;
                        let stop = if execute {
                            0.
                        } else if end > left * 0.5 {
                            left
                        } else if end < -right * 0.5 {
                            -right
                        } else {
                            0.
                        };
                        m.settle(stop, now);
                        if execute {
                            return Some(m.value > 0.);
                        }
                    }
                    None
                });
                if let Some(leading) = execute
                    && let Some(a) = if leading {
                        self.leading.first()
                    } else {
                        self.trailing.first()
                    }
                {
                    (a.run)(&(), w, cx);
                }
            },
        )
    }
}
