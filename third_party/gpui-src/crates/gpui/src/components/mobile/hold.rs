use super::motion::Handler;
use crate::components::{ActiveTheme, MenuEntry, popup_menu};
use crate::{
    AnyElement, App, Bounds, DispatchPhase, ElementId, Entity, HitboxBehavior, IntoElement,
    LongPressEvent, MouseButton, ParentElement, Pixels, RenderOnce, TouchPhase, Window, canvas,
    div, prelude::*, px,
};
use std::rc::Rc;

// A hold belongs to the innermost hit target. Once captured, finish even if
// the finger leaves the element. Short taps and ordinary scrolls pass through.
pub(super) fn hold<T: 'static>(
    owner: Entity<T>,
    listener: impl Fn(&LongPressEvent, Bounds<Pixels>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    canvas(
        |b, w, _| w.insert_hitbox(b, HitboxBehavior::Normal),
        move |bounds, hit, w, _| {
            w.on_mouse_event(move |e: &LongPressEvent, phase, w, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                if e.phase == TouchPhase::Started {
                    if w.default_prevented() || !hit.is_hovered_at(e.start_position, w) {
                        return;
                    }
                    w.capture_long_press(&owner);
                    w.haptic_feedback(crate::HapticFeedback::LongPress);
                } else if !w.has_long_press_capture(&owner) {
                    return;
                }
                w.prevent_default();
                cx.stop_propagation();
                listener(e, bounds, w, cx);
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// A context menu opened by holding its child or pressing the secondary button.
#[derive(IntoElement)]
pub struct LongPressMenu {
    id: ElementId,
    child: AnyElement,
    entries: Vec<MenuEntry>,
}
/// Use the same entries and focus handling as the desktop popup menu.
pub fn long_press_menu(id: impl Into<ElementId>, child: impl IntoElement) -> LongPressMenu {
    LongPressMenu {
        id: id.into(),
        child: child.into_any_element(),
        entries: Vec::new(),
    }
}
impl LongPressMenu {
    /// Add a command, separator or other menu entry.
    pub fn entry(mut self, entry: MenuEntry) -> Self {
        self.entries.push(entry);
        self
    }
    /// Append a group of menu entries.
    pub fn entries(mut self, entries: impl IntoIterator<Item = MenuEntry>) -> Self {
        self.entries.extend(entries);
        self
    }
}
impl RenderOnce for LongPressMenu {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let el = div().id(self.id.clone()).relative().child(self.child);
        if self.entries.is_empty() {
            return el;
        }
        let state = w.use_keyed_state((self.id, "hold"), cx, |_, _| None);
        let owner = state.clone();
        let position = *state.read(cx);
        let set = move |p, cx: &mut App| {
            state.update(cx, |pos, cx| {
                *pos = p;
                cx.notify();
            })
        };
        let right = set.clone();
        let touch = set.clone();
        el.on_mouse_down(MouseButton::Right, move |e, _, cx| {
            right(Some(e.position), cx);
            cx.stop_propagation();
        })
        .child(hold(owner, move |e, _, _, cx| {
            if e.phase == TouchPhase::Started {
                touch(Some(e.position), cx)
            }
        }))
        .child(
            popup_menu("menu", position)
                .entries(self.entries)
                .on_close(move |_, _, cx| set(None, cx)),
        )
    }
}

#[derive(Clone, Copy)]
struct Drag {
    len: usize,
    from: usize,
    to: usize,
    delta: Pixels,
    origin: crate::Point<Pixels>,
    finger: crate::Point<Pixels>,
    initial_scroll: Pixels,
    edge: super::EdgeAutoScroll,
}

impl Drag {
    fn update(&mut self, height: Pixels, scroll: Pixels, w: &Window) {
        self.delta = self.finger.y - self.origin.y + (self.initial_scroll - scroll);
        let to = (self.from as f32 + (self.delta / height).round()).clamp(0., (self.len - 1) as f32)
            as usize;
        if self.to != to {
            self.to = to;
            w.haptic_feedback(crate::HapticFeedback::Selection);
        }
    }
}

/// A list of fixed-height rows. Hold any row, then drag it to a new slot.
/// Put the list in a scroll container when there are more rows than fit.
/// Keep row order stable during a drag. A count change cancels the move.
#[derive(IntoElement)]
pub struct ReorderableList {
    id: ElementId,
    height: Pixels,
    scroll: Option<crate::ScrollHandle>,
    children: Vec<AnyElement>,
    on_move: Handler<(usize, usize)>,
}
/// On release, the owner removes the item at the first index and inserts it at the second.
pub fn reorderable_list(
    id: impl Into<ElementId>,
    row_height: Pixels,
    on_move: impl Fn(&(usize, usize), &mut Window, &mut App) + 'static,
) -> ReorderableList {
    ReorderableList {
        id: id.into(),
        height: row_height.max(px(1.)),
        scroll: None,
        children: Vec::new(),
        on_move: Rc::new(on_move),
    }
}
impl ReorderableList {
    /// Pass the enclosing vertical scroll view's handle to allow dragging past its edges.
    pub fn auto_scroll(mut self, scroll: &crate::ScrollHandle) -> Self {
        self.scroll = Some(scroll.clone());
        self
    }
}
impl ParentElement for ReorderableList {
    fn extend(&mut self, c: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(c)
    }
}
impl RenderOnce for ReorderableList {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let len = self.children.len();
        let h = self.height;
        let drag = w.use_keyed_state((self.id.clone(), "reordering"), cx, |_, _| None::<Drag>);
        let active = drag.update(cx, |slot, cx| {
            if !w.has_long_press_capture(&drag) || slot.is_some_and(|d| d.len != len) {
                *slot = None;
            }
            if let (Some(d), Some(scroll)) = (slot.as_mut(), &self.scroll)
                && d.finger != d.origin
            {
                d.edge
                    .scroll_y(scroll, d.finger, cx.background_executor().now(), w);
                d.update(h, scroll.offset().y, w);
            }
            *slot
        });
        let mut el = div().id(self.id).relative().w_full().h(h * len as f32);
        if len == 0 {
            return el;
        }
        let mut raised = None;
        for (i, child) in self.children.into_iter().enumerate() {
            let mut y = h * i as f32;
            let mut row = div()
                .id(("row", i))
                .absolute()
                .left_0()
                .w_full()
                .h(h)
                .child(child);
            if let Some(d) = active {
                if d.from == i {
                    row = row
                        .top(y + d.delta)
                        .bg(cx.theme().surface)
                        .shadow_md()
                        .opacity(0.95);
                    raised = Some(row);
                    continue;
                } else if i > d.from && i <= d.to {
                    y -= h;
                } else if i < d.from && i >= d.to {
                    y += h;
                }
            }
            el = el.child(row.top(y));
        }
        el.children(raised)
            .child(hold(drag.clone(), move |e, b, w, cx| {
                let moved = drag.update(cx, |slot, cx| {
                    let scroll = self.scroll.as_ref().map_or(px(0.), |s| s.offset().y);
                    cx.notify();
                    if e.phase == TouchPhase::Started {
                        let from =
                            (((e.start_position.y - b.top()) / h).floor() as usize).min(len - 1);
                        *slot = Some(Drag {
                            len,
                            from,
                            to: from,
                            delta: px(0.),
                            origin: e.start_position,
                            finger: e.start_position,
                            initial_scroll: scroll,
                            edge: Default::default(),
                        });
                    }
                    if e.phase == TouchPhase::Cancelled {
                        *slot = None;
                        return None;
                    }
                    let d = slot.as_mut()?;
                    if d.finger != d.origin
                        || (e.position - d.origin).magnitude() > f64::from(w.touch_slop())
                    {
                        d.finger = e.position;
                    }
                    d.update(h, scroll, w);
                    if e.phase != TouchPhase::Ended {
                        return None;
                    }
                    let Drag { from, to, .. } = slot.take()?;
                    (from != to).then_some((from, to))
                });
                if let Some(pair) = moved {
                    (self.on_move)(&pair, w, cx);
                }
            }))
    }
}
