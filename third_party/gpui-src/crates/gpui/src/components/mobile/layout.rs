use super::{
    motion::{Handler, measure},
    navigation_stack,
};
use crate::components::ActiveTheme;
use crate::{
    AnyElement, App, ElementId, FontWeight, IntoElement, ParentElement, Pixels, RenderOnce,
    ScrollHandle, SharedString, Window, div, prelude::*, px,
};
use std::rc::Rc;

/// A screen with independently sized bars and a flexible content area.
/// Only the part of a system inset overlapping this screen is reserved.
#[derive(IntoElement)]
pub struct MobileScaffold {
    id: ElementId,
    top: Option<AnyElement>,
    bottom: Option<AnyElement>,
    content: Vec<AnyElement>,
}

/// Give this a sized parent. Put scrolling on the body, leaving both bars fixed.
pub fn mobile_scaffold(id: impl Into<ElementId>) -> MobileScaffold {
    MobileScaffold {
        id: id.into(),
        top: None,
        bottom: None,
        content: Vec::new(),
    }
}

impl MobileScaffold {
    /// A title bar or selection toolbar.
    pub fn top_bar(mut self, bar: impl IntoElement) -> Self {
        self.top = Some(bar.into_any_element());
        self
    }
    /// A tab bar, composer or keyboard accessory.
    pub fn bottom_bar(mut self, bar: impl IntoElement) -> Self {
        self.bottom = Some(bar.into_any_element());
        self
    }
}
impl ParentElement for MobileScaffold {
    fn extend(&mut self, c: impl IntoIterator<Item = AnyElement>) {
        self.content.extend(c)
    }
}
impl RenderOnce for MobileScaffold {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let (b, probe) = measure(&self.id, w, cx);
        let visible = w.fully_visible_bounds();
        let viewport = w.viewport_size();
        let mut root = div()
            .id(self.id)
            .size_full()
            .relative()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(probe);
        if !b.is_empty() {
            root = root
                .pt((visible.top() - b.top().max(px(0.))).max(px(0.)))
                .pb((b.bottom().min(viewport.height) - visible.bottom()).max(px(0.)))
                .pl((visible.left() - b.left().max(px(0.))).max(px(0.)))
                .pr((b.right().min(viewport.width) - visible.right()).max(px(0.)));
        }
        root.when_some(self.top, |el, bar| {
            el.child(div().flex_shrink_0().child(bar))
        })
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .children(self.content),
        )
        .when_some(self.bottom, |el, bar| {
            el.child(div().flex_shrink_0().child(bar))
        })
    }
}

/// A list and its detail. The caller owns selection across rotation.
#[derive(IntoElement)]
pub struct AdaptiveSplitView {
    id: ElementId,
    list: AnyElement,
    detail: AnyElement,
    selected: bool,
    breakpoint: Pixels,
    back: Handler<()>,
}

/// Below the breakpoint the same views use interactive stack navigation.
/// Pass a placeholder as detail when no item is selected.
pub fn adaptive_split_view(
    id: impl Into<ElementId>,
    list: impl IntoElement,
    detail: impl IntoElement,
    selected: bool,
    back: impl Fn(&(), &mut Window, &mut App) + 'static,
) -> AdaptiveSplitView {
    AdaptiveSplitView {
        id: id.into(),
        list: list.into_any_element(),
        detail: detail.into_any_element(),
        selected,
        back: Rc::new(back),
        breakpoint: px(640.),
    }
}
impl AdaptiveSplitView {
    /// Minimum available width to show both columns.
    pub fn breakpoint(mut self, width: Pixels) -> Self {
        self.breakpoint = width.max(px(1.));
        self
    }
}
impl RenderOnce for AdaptiveSplitView {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let (b, probe) = measure(&self.id, w, cx);
        let root = div()
            .id(self.id)
            .relative()
            .size_full()
            .flex()
            .overflow_hidden()
            .child(probe);
        if b.size.width < self.breakpoint {
            root.child(
                navigation_stack("compact", self.selected as usize, move |_, w, cx| {
                    (self.back)(&(), w, cx)
                })
                .child(self.list)
                .child(self.detail),
            )
        } else {
            root.child(
                div()
                    .w((b.size.width * 0.39).min(px(360.)))
                    .h_full()
                    .flex_shrink_0()
                    .border_r_1()
                    .border_color(cx.theme().border)
                    .child(self.list),
            )
            .child(div().flex_1().min_w_0().h_full().child(self.detail))
        }
    }
}

/// Scrollable screen with a large title that becomes a compact pinned header.
/// A fixed spacer keeps the scroll range independent of the animated header.
#[derive(IntoElement)]
pub struct CollapsibleHeader {
    id: ElementId,
    title: SharedString,
    actions: Option<AnyElement>,
    body: Vec<AnyElement>,
}
/// Each child belongs to the scrolling body.
pub fn collapsible_header(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
) -> CollapsibleHeader {
    CollapsibleHeader {
        id: id.into(),
        title: title.into(),
        actions: None,
        body: vec![],
    }
}
impl CollapsibleHeader {
    /// Keep the trailing controls available at every scroll position.
    pub fn actions(mut self, actions: impl IntoElement) -> Self {
        self.actions = Some(actions.into_any_element());
        self
    }
}
impl ParentElement for CollapsibleHeader {
    fn extend(&mut self, c: impl IntoIterator<Item = AnyElement>) {
        self.body.extend(c)
    }
}
impl RenderOnce for CollapsibleHeader {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme();
        let scroll = w
            .use_keyed_state((self.id.clone(), "body-scroll"), cx, |_, _| {
                ScrollHandle::new()
            })
            .read(cx)
            .clone();
        let fraction = (-scroll.offset().y / px(48.)).clamp(0., 1.);
        let compact = cx.reduce_motion();
        let progress = if compact {
            if fraction < 0.5 { 0. } else { 1. }
        } else {
            fraction
        };
        div()
            .id(self.id)
            .size_full()
            .relative()
            .overflow_hidden()
            .child(
                div()
                    .id("content")
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .size_full()
                    .track_scroll(&scroll)
                    .child(div().h(px(100.)).flex_shrink_0())
                    .children(self.body),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .w_full()
                    .h(px(100. - 48. * fraction))
                    .block_mouse_except_scroll()
                    .bg(t.background)
                    .border_b_1()
                    .border_color(t.border.opacity(fraction))
                    .child(
                        div()
                            .absolute()
                            .left(px(16.))
                            .right(px(56.))
                            .bottom(px(9. + 5. * progress))
                            .text_size(px(30. - 12. * progress))
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(self.title),
                    )
                    .when_some(self.actions, |el, bar| {
                        el.child(div().absolute().right(px(8.)).top(px(4.)).child(bar))
                    }),
            )
    }
}
