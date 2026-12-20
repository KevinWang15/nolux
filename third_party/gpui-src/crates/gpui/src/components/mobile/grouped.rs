use crate::components::ActiveTheme;
use crate::icons::{Icon, LucideIcon};
use crate::{
    AnyElement, App, FontWeight, IntoElement, ParentElement, RenderOnce, SharedString, Window, div,
    prelude::*, px,
};

/// One inset group, with optional text above and below its rows.
#[derive(Default, IntoElement)]
pub struct GroupedList {
    title: Option<SharedString>,
    footer: Option<SharedString>,
    children: Vec<AnyElement>,
}
/// Group settings or other related rows. Stack multiple groups for sections.
pub fn grouped_list() -> GroupedList {
    GroupedList::default()
}
impl GroupedList {
    /// A section heading above the group.
    pub fn title(mut self, t: impl Into<SharedString>) -> Self {
        self.title = Some(t.into());
        self
    }
    /// Explanatory text below the group.
    pub fn footer(mut self, t: impl Into<SharedString>) -> Self {
        self.footer = Some(t.into());
        self
    }
}
impl ParentElement for GroupedList {
    fn extend(&mut self, c: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(c)
    }
}
impl RenderOnce for GroupedList {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme();
        let caption = |s| {
            div()
                .px(px(12.))
                .text_size(px(13.))
                .text_color(t.muted_foreground)
                .child(s)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(7.))
            .w_full()
            .flex_shrink_0()
            .when_some(self.title, |d, s| {
                d.child(caption(s).font_weight(FontWeight::SEMIBOLD))
            })
            .child(
                div()
                    .w_full()
                    .rounded(px(16.))
                    .overflow_hidden()
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border)
                    .children(self.children.into_iter().enumerate().map(|(i, row)| {
                        div()
                            .when(i > 0, |d| d.border_t_1().border_color(t.border))
                            .child(row)
                    })),
            )
            .when_some(self.footer, |d, s| d.child(caption(s)))
    }
}

/// One row with an optional leading symbol, explanation and trailing control.
#[derive(IntoElement)]
pub struct GroupedRow {
    label: SharedString,
    icon: Option<LucideIcon>,
    description: Option<SharedString>,
    accessory: Option<AnyElement>,
}
/// A touch-sized row. Accessories such as switches keep their own interactions.
pub fn grouped_row(label: impl Into<SharedString>) -> GroupedRow {
    GroupedRow {
        label: label.into(),
        icon: None,
        description: None,
        accessory: None,
    }
}
impl GroupedRow {
    /// Leading icon.
    pub fn icon(mut self, icon: LucideIcon) -> Self {
        self.icon = Some(icon);
        self
    }
    /// Secondary line of text.
    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }
    /// A trailing element such as a toggle or disclosure indicator.
    pub fn accessory(mut self, el: impl IntoElement) -> Self {
        self.accessory = Some(el.into_any_element());
        self
    }
}
impl RenderOnce for GroupedRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .w_full()
            .min_h(px(50.))
            .px(px(16.))
            .py(px(10.))
            .flex()
            .items_center()
            .gap(px(12.))
            .when_some(self.icon, |d, i| d.child(Icon::new(i).size(px(19.))))
            .child(div().flex_1().min_w_0().child(self.label).when_some(
                self.description,
                |d, s| {
                    d.child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .text_size(px(13.))
                            .child(s),
                    )
                },
            ))
            .children(self.accessory)
    }
}
