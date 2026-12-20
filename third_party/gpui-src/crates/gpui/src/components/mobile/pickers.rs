use super::motion::{Handler, Motion, scroll_y, vertical};
use crate::components::{ActiveTheme, InputEvent, InputState, input};
use crate::icons::{Icon, LucideIcon};
use crate::{
    App, ElementId, Entity, IntoElement, RenderOnce, ScrollSource, ScrollStrategy, SharedString,
    Subscription, UniformListScrollHandle, Window, div, prelude::*, px, relative, uniform_list,
};
use std::rc::Rc;

struct Search {
    input: Entity<InputState>,
    query: String,
    scroll: UniformListScrollHandle,
    _watch: Subscription,
}

/// Single selection with a search field and virtualized result rows.
#[derive(IntoElement)]
pub struct SearchablePicker {
    id: ElementId,
    labels: Vec<SharedString>,
    selected: Option<usize>,
    change: Handler<usize>,
}
/// Fill the containing view. Selection indices always refer to the original
/// list, even for duplicate display names or when filters change.
pub fn searchable_picker(
    id: impl Into<ElementId>,
    labels: impl IntoIterator<Item = impl Into<SharedString>>,
    selected: Option<usize>,
    on_select: impl Fn(&usize, &mut Window, &mut App) + 'static,
) -> SearchablePicker {
    SearchablePicker {
        id: id.into(),
        labels: labels.into_iter().map(Into::into).collect(),
        selected,
        change: Rc::new(on_select),
    }
}
impl RenderOnce for SearchablePicker {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let selected = self.selected;
        let state = w.use_keyed_state((self.id.clone(), "query"), cx, |_, cx| {
            let input = cx.new(|cx| InputState::new(cx).placeholder("Search").clearable(true));
            let scroll = UniformListScrollHandle::new();
            if let Some(i) = selected.filter(|i| *i < self.labels.len()) {
                scroll.scroll_to_item(i, ScrollStrategy::Center);
            }
            let watch = cx.subscribe(&input, |s: &mut Search, _, event, cx| {
                if let InputEvent::CommittedChange(text) = event {
                    s.query = text.trim().to_lowercase();
                    s.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    cx.notify();
                }
            });
            Search {
                input,
                query: String::new(),
                scroll,
                _watch: watch,
            }
        });
        let search = state.read(cx);
        let rows: Vec<_> = self
            .labels
            .into_iter()
            .enumerate()
            .filter(|(_, s)| search.query.is_empty() || s.to_lowercase().contains(&search.query))
            .collect();
        let el = div()
            .id(self.id)
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(12.))
                    .pt(px(8.))
                    .child(input(&search.input).w_full()),
            );
        if rows.is_empty() {
            return el.child(
                div()
                    .p(px(18.))
                    .text_color(cx.theme().muted_foreground)
                    .child("No matches"),
            );
        }
        el.child(
            uniform_list("results", rows.len(), move |range, _, cx| {
                let t = cx.theme();
                range
                    .map(|idx| {
                        let (i, label) = rows[idx].clone();
                        let choose = self.change.clone();
                        div()
                            .id(("option", i))
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .px(px(16.))
                            .h(px(48.))
                            .cursor_pointer()
                            .border_b_1()
                            .border_color(t.border)
                            .when(selected == Some(i), |d| {
                                d.bg(t.primary_soft).text_color(t.primary)
                            })
                            .child(div().flex_1().min_w_0().truncate().child(label))
                            .when(selected == Some(i), |d| {
                                d.child(Icon::new(LucideIcon::Check).size(px(18.)))
                            })
                            .on_click(move |_, w, cx| choose(&i, w, cx))
                    })
                    .collect()
            })
            .track_scroll(&search.scroll)
            .flex_1()
            .min_h_0()
            .w_full(),
        )
    }
}

/// A snapping column of choices. Only the nearest five rows are visible.
#[derive(IntoElement)]
pub struct WheelPicker {
    id: ElementId,
    labels: Vec<SharedString>,
    selected: usize,
    change: Handler<usize>,
}
/// Center the selected item. Drag or tap to request another index.
pub fn wheel_picker(
    id: impl Into<ElementId>,
    labels: impl IntoIterator<Item = impl Into<SharedString>>,
    selected: usize,
    on_select: impl Fn(&usize, &mut Window, &mut App) + 'static,
) -> WheelPicker {
    WheelPicker {
        id: id.into(),
        labels: labels.into_iter().map(Into::into).collect(),
        selected,
        change: Rc::new(on_select),
    }
}
impl RenderOnce for WheelPicker {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        const ROW: f32 = 44.;
        let t = cx.theme();
        let n = self.labels.len();
        let mut el = div()
            .id(self.id.clone())
            .relative()
            .w_full()
            .h(px(5. * ROW))
            .overflow_hidden();
        if n == 0 {
            return el;
        }
        let selected = self.selected.min(n - 1);
        let base = selected as f32;
        let state = w.use_keyed_state((self.id, "wheel"), cx, |_, _| Motion::at(base));
        let pos = state.update(cx, |m, cx| m.follow(base, w, cx));
        el = el.child(
            div()
                .absolute()
                .top(px(2. * ROW))
                .w_full()
                .h(px(ROW))
                .rounded(px(12.))
                .bg(t.primary_soft),
        );
        for i in (pos as usize).saturating_sub(2)..n.min(pos as usize + 4) {
            let delta = i as f32 - pos;
            let click = self.change.clone();
            el = el.child(
                div()
                    .id(("slot", i))
                    .absolute()
                    .top(relative(0.5))
                    .mt(px((delta - 0.5) * ROW))
                    .flex()
                    .justify_center()
                    .items_center()
                    .h(px(ROW))
                    .w_full()
                    .cursor_pointer()
                    .opacity((1. - delta.abs() * 0.32).max(0.1))
                    .when(delta.abs() < 0.5, |d| d.text_color(t.primary))
                    .child(self.labels[i].clone())
                    .on_click(move |_, w, cx| click(&i, w, cx)),
            );
        }
        el.custom_scroll(
            state.entity_id(),
            |d, e| vertical(d, e) || e.source == ScrollSource::Pointer && d.y.abs() > d.x.abs(),
            move |e, w, cx| {
                let step = -scroll_y(e);
                let now = cx.background_executor().now();
                let next = state.update(cx, |m, cx| {
                    let previous = m.value.round();
                    let finish = if e.source == ScrollSource::Pointer {
                        (step != 0.).then_some(base + step.signum())
                    } else {
                        m.pan(e.touch_phase, step / ROW, w, now)
                    };
                    m.value = m.value.clamp(0., (n - 1) as f32);
                    if e.source == ScrollSource::Touch && m.value.round() != previous {
                        w.haptic_feedback(crate::HapticFeedback::Selection);
                    }
                    cx.notify();
                    finish.map(|to| {
                        m.settle(base, now);
                        (to.round() as usize).min(n - 1)
                    })
                });
                if let Some(i) = next
                    && i != selected
                {
                    (self.change)(&i, w, cx);
                }
            },
        )
    }
}
