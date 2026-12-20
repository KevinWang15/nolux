use super::motion::measure;
use crate::{
    AnyElement, App, ElementId, FocusHandle, IntoElement, ParentElement, Pixels, RenderOnce,
    ScrollHandle, Window, div, prelude::*, px,
};

/// A scrolling form that avoids the keyboard and keeps its focused field visible.
/// Each child is one row. Register editable rows with [`Self::field`].
#[derive(IntoElement)]
pub struct KeyboardAvoidingView {
    id: ElementId,
    rows: Vec<AnyElement>,
    fields: Vec<(usize, FocusHandle)>,
    extra: Pixels,
}
/// Use the intersection of the container and the window's visible area.
/// Nesting in a view that already avoids the keyboard adds no extra inset.
pub fn keyboard_avoiding_view(id: impl Into<ElementId>) -> KeyboardAvoidingView {
    KeyboardAvoidingView {
        id: id.into(),
        rows: Vec::new(),
        fields: Vec::new(),
        extra: px(0.),
    }
}
impl KeyboardAvoidingView {
    /// Associate a row with its input or containing focus handle.
    pub fn field(mut self, focus: &FocusHandle, child: impl IntoElement) -> Self {
        self.fields.push((self.rows.len(), focus.clone()));
        self.child(child)
    }
    /// Include a bottom overlay such as a host-provided keyboard or accessory.
    pub fn bottom_inset(mut self, inset: Pixels) -> Self {
        self.extra = inset;
        self
    }
}
impl ParentElement for KeyboardAvoidingView {
    fn extend(&mut self, c: impl IntoIterator<Item = AnyElement>) {
        self.rows.extend(c)
    }
}
impl RenderOnce for KeyboardAvoidingView {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let (bounds, probe) = measure(&self.id, w, cx);
        let safe = w.fully_visible_bounds();
        let bottom = (bounds.bottom() - safe.bottom())
            .max(self.extra)
            .max(px(0.));
        let top = (safe.top() - bounds.top()).max(px(0.));
        let focused = self
            .fields
            .iter()
            .find(|(_, f)| f.contains_focused(w, cx))
            .map(|(i, _)| *i);
        let state = w.use_keyed_state((self.id.clone(), "focused-row"), cx, |_, _| {
            (ScrollHandle::new(), None)
        });
        let scroll = state.update(cx, |(scroll, last), _| {
            let current = (focused, bounds.size.height - top - bottom);
            if *last != Some(current) {
                if let Some(i) = focused {
                    scroll.scroll_to_item(i);
                }
                *last = Some(current);
            }
            scroll.clone()
        });
        div()
            .id(self.id)
            .relative()
            .size_full()
            .pt(top)
            .pb(bottom)
            .child(probe)
            .child(
                div()
                    .id("form")
                    .size_full()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&scroll)
                    .children(self.rows),
            )
    }
}
