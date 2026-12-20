//! The input, multiline editor and read-only text view share touch interactions.
//! Each host owns text, shaping, clipboard policy and undo. Offsets are UTF-8.
use super::{ActiveTheme, mobile::EdgeAutoScroll};
use crate::{
    Anchor, Bounds, Context, DispatchPhase, FocusHandle, HitboxBehavior, IntoElement,
    LongPressEvent, Pixels, Point, TouchDragEvent, TouchPhase, Window, anchored, canvas, deferred,
    div, point, prelude::*, px,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Edit {
    Cut,
    Copy,
    Paste,
    All,
}

pub(super) trait TouchText: Sized + 'static {
    fn touch(&mut self) -> &mut Selection;
    fn focus(&self) -> &FocusHandle;
    fn enabled(&self) -> bool;
    fn editable(&self) -> bool;
    fn text(&self) -> &str;
    fn range(&self) -> Range<usize>;
    fn bounds(&self) -> Bounds<Pixels>;
    fn index(&self, point: Point<Pixels>) -> usize;
    fn caret(&self, index: usize, end: bool) -> Option<Bounds<Pixels>>;
    fn select(&mut self, anchor: usize, head: usize, w: &mut Window, cx: &mut Context<Self>);
    fn edit(&mut self, action: Edit, w: &mut Window, cx: &mut Context<Self>);
    fn scroll(&mut self, _dy: Pixels) -> bool {
        false
    }
}

#[derive(Default)]
pub(super) struct Selection {
    open: bool,
    drag: Option<Drag>,
}
#[derive(Clone, Copy)]
struct Drag {
    anchor: usize,
    finger: Point<Pixels>,
    offset: Point<Pixels>,
    edge: EdgeAutoScroll,
}

fn word(text: &str, pos: usize) -> Range<usize> {
    // Use Unicode word boundaries, preserving emoji sequences and combining marks.
    let mut previous = 0..0;
    for (i, token) in text.split_word_bound_indices() {
        if i > pos {
            break;
        }
        if !token.trim().is_empty() {
            previous = i..i + token.len();
        }
        if i + token.len() > pos {
            break;
        }
    }
    if previous.end < pos {
        pos..pos
    } else {
        previous
    }
}

pub(super) fn select_word<T: TouchText>(
    s: &mut T,
    pos: Point<Pixels>,
    w: &mut Window,
    cx: &mut Context<T>,
) {
    let r = word(s.text(), s.index(pos));
    s.select(r.start, r.end, w, cx);
    *s.touch() = Selection {
        open: true,
        drag: None,
    };
    cx.notify();
}

fn drag<T: TouchText>(
    s: &mut T,
    p: Point<Pixels>,
    phase: TouchPhase,
    w: &mut Window,
    cx: &mut Context<T>,
) {
    let Some(mut d) = s.touch().drag else { return };
    if phase != TouchPhase::Cancelled {
        d.finger = p;
        let target = p + d.offset;
        let i = s.index(target);
        s.select(d.anchor, i, w, cx);
    }
    s.touch().drag = matches!(phase, TouchPhase::Started | TouchPhase::Moved).then_some(d);
    cx.notify();
}

fn visible<T: TouchText>(s: &T, end: bool) -> Option<Bounds<Pixels>> {
    let r = s.range();
    let caret = s.caret(if end { r.end } else { r.start }, end)?;
    let b = s.bounds();
    (caret.left() >= b.left() - px(1.)
        && caret.left() <= b.right() + px(1.)
        && caret.center().y >= b.top()
        && caret.center().y <= b.bottom())
    .then_some(caret)
}

fn handle(b: Bounds<Pixels>, end: bool) -> Point<Pixels> {
    point(
        b.left(),
        if end {
            b.bottom() + px(6.)
        } else {
            b.top() - px(6.)
        },
    )
}

fn loupe(text: &str, pos: usize) -> (String, String) {
    let prefix = &text[..pos];
    let left = prefix
        .grapheme_indices(true)
        .rev()
        .nth(3)
        .map_or(prefix, |(i, _)| &prefix[i..]);
    (
        left.replace('\n', " "),
        text[pos..]
            .graphemes(true)
            .take(4)
            .collect::<String>()
            .replace('\n', " "),
    )
}

pub(super) fn overlay<T: TouchText>(
    s: &mut T,
    w: &mut Window,
    cx: &mut Context<T>,
) -> impl IntoElement + use<T> {
    let mut root = div().absolute().inset_0().size_full();
    if !s.enabled() || !s.focus().is_focused(w) || w.last_input_was_keyboard() {
        *s.touch() = Selection::default();
    }
    if !s.enabled() {
        return root;
    }
    let owner = cx.entity();
    let listener = canvas(
        |b, w, _| w.insert_hitbox(b, HitboxBehavior::Normal),
        move |_, hit, w, _| {
            let held = owner.clone();
            w.on_mouse_event(move |e: &LongPressEvent, phase, w, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let start = e.phase == TouchPhase::Started;
                if start {
                    if w.default_prevented()
                        || !hit.is_hovered_at(e.start_position, w)
                        || !held.read(cx).bounds().contains(&e.start_position)
                    {
                        return;
                    }
                    w.capture_long_press(&held);
                    w.haptic_feedback(crate::HapticFeedback::LongPress);
                } else if !w.has_long_press_capture(&held) {
                    return;
                }
                w.prevent_default();
                cx.stop_propagation();
                held.update(cx, |s, cx| {
                    if start {
                        w.focus(s.focus(), cx);
                        if s.editable() {
                            w.request_virtual_keyboard();
                        }
                        select_word(s, e.position, w, cx);
                        return;
                    }
                    if !s.touch().open {
                        return;
                    }
                    if e.phase == TouchPhase::Moved && s.touch().drag.is_none() {
                        // Wait for a deliberate drag before changing the word
                        // selection or starting edge scrolling.
                        if (e.position - e.start_position).magnitude() <= f64::from(w.touch_slop())
                        {
                            return;
                        }
                        let range = s.range();
                        let anchor = if s.index(e.position) < range.start {
                            range.end
                        } else {
                            range.start
                        };
                        s.touch().drag = Some(Drag {
                            anchor,
                            finger: e.position,
                            offset: Point::default(),
                            edge: Default::default(),
                        });
                    }
                    drag(s, e.position, e.phase, w, cx);
                });
            });
            w.on_mouse_event(move |e: &TouchDragEvent, phase, w, cx| {
                if phase != DispatchPhase::Bubble || w.default_prevented() {
                    return;
                }
                let s = owner.read(cx);
                let start = e.phase == TouchPhase::Started;
                if start {
                    if !s.focus().is_focused(w) {
                        return;
                    }
                    let Some((end, caret)) = [false, true]
                        .into_iter()
                        .filter_map(|end| visible(s, end).map(|b| (end, b)))
                        .filter(|(end, b)| (handle(*b, *end) - e.position).magnitude() < 21.)
                        .min_by_key(|(end, b)| (handle(*b, *end) - e.position).magnitude() as u32)
                    else {
                        return;
                    };
                    let r = s.range();
                    let anchor = if end { r.start } else { r.end };
                    let claimed = owner.update(cx, |s, cx| {
                        if !s.touch().open || (r.is_empty() && !end) {
                            return false;
                        }
                        s.touch().drag = Some(Drag {
                            anchor,
                            finger: e.position,
                            offset: caret.center() - e.position,
                            edge: Default::default(),
                        });
                        cx.notify();
                        true
                    });
                    if !claimed {
                        return;
                    }
                } else {
                    if !owner.update(cx, |s, cx| {
                        if s.touch().drag.is_none() {
                            return false;
                        }
                        drag(s, e.position, e.phase, w, cx);
                        true
                    }) {
                        return;
                    }
                }
                w.prevent_default();
                cx.stop_propagation();
            });
        },
    )
    .size_full();
    root = root.child(listener);
    if !s.touch().open {
        return root;
    }
    let t = cx.theme();
    let active = s.touch().drag;
    let r = s.range();
    let first = visible(s, false);
    let last = visible(s, true);
    for (end, caret) in [(false, first), (true, last)] {
        let Some(b) = caret else { continue };
        if !end && r.is_empty() {
            continue;
        }
        let origin = point(
            b.left() - px(6.),
            if end { b.top() } else { b.top() - px(12.) },
        );
        let marker = div()
            .flex()
            .flex_col()
            .items_center()
            .when(!end, |d| d.flex_col_reverse())
            .child(div().w(px(2.)).h(b.size.height).bg(t.caret_color()))
            .child(div().size(px(12.)).rounded_full().bg(t.caret_color()));
        root = root.child(deferred(anchored().position(origin).child(marker)).priority(7));
    }
    let mut bar = div()
        .id("text-tools")
        .occlude()
        .on_mouse_down_out(cx.listener(|s, _, _, cx| {
            *s.touch() = Selection::default();
            cx.notify();
        }))
        .flex()
        .items_center()
        .px(px(5.))
        .h(px(44.))
        .rounded(px(13.))
        .bg(t.foreground)
        .text_color(t.background)
        .shadow_md();
    let (start, end) = if let Some(d) = active {
        let target = d.finger + d.offset;
        // Follow the moving end of the selection, even when the handles cross.
        // The raw finger position can be several lines away from the caret.
        let (index, caret) = if d.anchor == r.start {
            (r.end, last)
        } else {
            (r.start, first)
        };
        let (left, right) = loupe(s.text(), index);
        bar = bar
            .debug_selector(|| "text-loupe".into())
            .text_size(px(21.))
            .px(px(12.))
            .whitespace_nowrap()
            .child(left)
            // The loupe uses inverse colors, so fall back to its own ink.
            .child(
                div()
                    .flex_shrink_0()
                    .mx(px(1.))
                    .w(px(2.))
                    .h(px(24.))
                    .bg(t.caret.unwrap_or(t.background)),
            )
            .child(right);
        let b = s.bounds();
        let mut edge = d.edge;
        let dy = edge.step(
            b.top(),
            b.bottom(),
            target.y,
            cx.background_executor().now(),
        );
        s.touch().drag = Some(Drag { edge, ..d });
        if dy != px(0.) {
            let owner = cx.weak_entity();
            w.on_next_frame(move |w, cx| {
                let _ = owner.update(cx, |s, cx| {
                    if s.touch()
                        .drag
                        .is_some_and(|current| current.finger == d.finger)
                        && s.focus().is_focused(w)
                        && s.enabled()
                        && s.scroll(dy)
                    {
                        drag(s, d.finger, TouchPhase::Moved, w, cx);
                    }
                });
            });
        }
        let Some(caret) = caret else { return root };
        (caret, caret)
    } else {
        let Some(b) = first.or(last) else { return root };
        let editable = s.editable();
        let mut actions = Vec::new();
        if !r.is_empty() {
            if editable {
                actions.push(("Cut", Edit::Cut));
            }
            actions.push(("Copy", Edit::Copy));
        }
        if editable {
            actions.push(("Paste", Edit::Paste));
        }
        if r.len() != s.text().len() {
            actions.push(("Select all", Edit::All));
        }
        if actions.is_empty() {
            return root;
        }
        for (label, action) in actions {
            bar = bar.child(
                div()
                    .id(label)
                    .h_full()
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .text_size(px(13.))
                    .aria_label(label)
                    .on_mouse_down(crate::MouseButton::Left, |_, w, cx| {
                        w.prevent_default();
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if s.enabled() && s.focus().is_focused(w) {
                            s.touch().open = action == Edit::All;
                            s.edit(action, w, cx);
                            cx.notify();
                        }
                    }))
                    .child(label),
            );
        }
        (b, last.unwrap_or(b))
    };
    let x = (start.left() + end.left()) * 0.5;
    let (anchor, pos) = if start.top() >= w.fully_visible_bounds().top() + px(70.) {
        (Anchor::BottomCenter, point(x, start.top() - px(18.)))
    } else {
        (Anchor::TopCenter, point(x, end.bottom() + px(18.)))
    };
    root.child(
        deferred(
            anchored()
                .anchor(anchor)
                .position(pos)
                .snap_to_window_with_margin(px(6.))
                .child(bar),
        )
        .priority(9),
    )
}
