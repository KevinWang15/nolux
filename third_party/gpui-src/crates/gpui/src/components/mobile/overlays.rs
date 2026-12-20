use super::{
    MobileAction, bottom_sheet, grouped_row,
    motion::{Handler, measure},
};
use crate::components::{
    ActiveTheme, ThemeMode, ToastItem, ToastVariant, button, focus::tab_stop, palette,
    toast::toast_accent,
};
use crate::icons::{Icon, LucideIcon};
use crate::{
    App, ElementId, FontWeight, IntoElement, RenderOnce, SharedString, Task, Window, div,
    prelude::*, px,
};
use std::{rc::Rc, time::Duration};

/// A list of commands in a modal bottom sheet.
#[derive(IntoElement)]
pub struct ActionSheet {
    id: ElementId,
    title: Option<SharedString>,
    open: bool,
    actions: Vec<MobileAction>,
    close: Handler<()>,
}
/// The dismissal callback runs for cancellation and before the chosen command.
pub fn action_sheet(
    id: impl Into<ElementId>,
    open: bool,
    on_dismiss: impl Fn(&(), &mut Window, &mut App) + 'static,
) -> ActionSheet {
    ActionSheet {
        id: id.into(),
        title: None,
        open,
        actions: Vec::new(),
        close: Rc::new(on_dismiss),
    }
}
impl ActionSheet {
    /// Identify the object or decision.
    pub fn title(mut self, t: impl Into<SharedString>) -> Self {
        self.title = Some(t.into());
        self
    }
    /// Append a command.
    pub fn action(mut self, a: MobileAction) -> Self {
        self.actions.push(a);
        self
    }
}
impl RenderOnce for ActionSheet {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme();
        let (b, probe) = measure(&self.id, w, cx);
        let height = f32::from(b.intersect(&w.fully_visible_bounds()).size.height).max(1.);
        let wanted = 28.
            + if self.title.is_some() { 40. } else { 0. }
            + 52. * self.actions.len() as f32
            + 64.;
        let close = self.close.clone();
        let hover = t.primary_soft;
        let mut panel = bottom_sheet((self.id, "commands"), self.open, move |_, w, cx| {
            close(&(), w, cx)
        })
        .snap_points([(wanted / height).min(1.)])
        .when_some(self.title, |p, s| p.title(s));
        for (i, a) in self.actions.into_iter().enumerate() {
            let close = self.close.clone();
            panel = panel.child(
                div()
                    .id(("choice", i))
                    .cursor_pointer()
                    .border_t_1()
                    .border_color(t.border)
                    .when(a.destructive, |d| d.text_color(t.destructive))
                    .hover(move |d| d.bg(hover))
                    .child(grouped_row(a.label).icon(a.icon))
                    .on_click(move |_, w, cx| {
                        close(&(), w, cx);
                        (a.run)(&(), w, cx);
                    }),
            );
        }
        div().absolute().inset_0().child(probe).child(
            panel.child(
                div().p(px(10.)).child(
                    button("cancel")
                        .label("Cancel")
                        .outline()
                        .w_full()
                        .h(px(44.))
                        .on_click(move |_, w, cx| (self.close)(&(), w, cx)),
                ),
            ),
        )
    }
}

/// A primary button with an optional expandable set of secondary commands.
#[derive(IntoElement)]
pub struct FloatingActionButton {
    id: ElementId,
    primary: MobileAction,
    actions: Vec<MobileAction>,
}
/// Render last inside a relative container. With additional actions, the
/// primary becomes the first choice in the expanded menu.
pub fn floating_action_button(
    id: impl Into<ElementId>,
    primary: MobileAction,
) -> FloatingActionButton {
    FloatingActionButton {
        id: id.into(),
        primary,
        actions: Vec::new(),
    }
}
impl FloatingActionButton {
    /// Append another command to the expandable menu.
    pub fn action(mut self, a: MobileAction) -> Self {
        self.actions.push(a);
        self
    }
}
impl RenderOnce for FloatingActionButton {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme();
        let (bounds, probe) = measure(&self.id, w, cx);
        let bottom = (bounds.bottom() - w.fully_visible_bounds().bottom()).max(px(0.)) + px(16.);
        let state = w.use_keyed_state((self.id.clone(), "expanded"), cx, |_, _| false);
        let multi = !self.actions.is_empty();
        let open = multi && *state.read(cx);
        let set = move |v, cx: &mut App| {
            state.update(cx, |s, cx| {
                *s = v;
                cx.notify();
            })
        };
        let hide = set.clone();
        let mut root = div().id(self.id).absolute().inset_0().child(probe);
        let mut stack = div()
            .absolute()
            .right(px(16.))
            .bottom(bottom)
            .flex()
            .flex_col()
            .items_end()
            .gap(px(10.));
        if open {
            root = root.child(
                div()
                    .id("dismiss")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(t.background.opacity(0.72))
                    .on_click(move |_, _, cx| hide(false, cx)),
            );
            for (i, a) in std::iter::once(self.primary.clone())
                .chain(self.actions)
                .enumerate()
            {
                let hide = set.clone();
                stack = stack.child(
                    button(("fab-action", i))
                        .label(a.label)
                        .leading_icon(a.icon)
                        .outline()
                        .when(a.destructive, |b| b.destructive())
                        .h(px(44.))
                        .bg(t.surface)
                        .on_click(move |_, w, cx| {
                            hide(false, cx);
                            (a.run)(&(), w, cx);
                        }),
                );
            }
        }
        let icon = if open {
            LucideIcon::X
        } else {
            self.primary.icon
        };
        let label = if open {
            "Close".into()
        } else if multi {
            "Show actions".into()
        } else {
            self.primary.label
        };
        root.child(
            stack.child(
                div()
                    .id("fab")
                    .aria_label(label)
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(56.))
                    .rounded_full()
                    .shadow_md()
                    .bg(t.primary)
                    .text_color(t.primary_foreground)
                    .cursor_pointer()
                    .child(Icon::new(icon).size(px(24.)))
                    .on_click(move |_, w, cx| {
                        if multi {
                            set(!open, cx)
                        } else {
                            (self.primary.run)(&(), w, cx)
                        }
                    }),
            ),
        )
    }
}

/// A transient bottom notification. Reuses toast variants and inline actions.
#[derive(IntoElement)]
pub struct Snackbar {
    id: ElementId,
    item: ToastItem,
    timeout: Duration,
    dismiss: Handler<u64>,
}
/// Give each new notification a distinct item ID. Removing the component or
/// replacing the item cancels its old timeout. The owner handles dismissal.
pub fn snackbar(
    id: impl Into<ElementId>,
    item: ToastItem,
    on_dismiss: impl Fn(&u64, &mut Window, &mut App) + 'static,
) -> Snackbar {
    Snackbar {
        id: id.into(),
        item,
        timeout: Duration::from_secs(5),
        dismiss: Rc::new(on_dismiss),
    }
}
impl Snackbar {
    /// Time to leave the message visible. Zero disables automatic dismissal.
    pub fn duration(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}
impl RenderOnce for Snackbar {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let (bounds, probe) = measure(&self.id, w, cx);
        let bottom = (bounds.bottom() - w.fully_visible_bounds().bottom()).max(px(0.)) + px(12.);
        let id = self.item.id;
        let timer = w.use_keyed_state(
            (self.id.clone(), "timer"),
            cx,
            |_, _| None::<(u64, Task<()>)>,
        );
        timer.update(cx, |running, cx| {
            if self.timeout.is_zero() {
                *running = None;
            } else if running.as_ref().is_none_or(|(old, _)| *old != id) {
                let wait = cx.background_executor().timer(self.timeout);
                let dismiss = self.dismiss.clone();
                *running = Some((
                    id,
                    w.spawn(cx, async move |cx| {
                        wait.await;
                        let _ = cx.update(|w, cx| dismiss(&id, w, cx));
                    }),
                ));
            }
        });
        let theme = cx.theme();
        let dark_bar = theme.mode == ThemeMode::Light;
        let (_, symbol, busy) = toast_accent(self.item.variant, &theme);
        let accent = match (dark_bar, self.item.variant) {
            (true, ToastVariant::Success) => palette::EMERALD_300,
            (false, ToastVariant::Success) => palette::EMERALD_700,
            (true, ToastVariant::Destructive) => palette::ROSE_300,
            (false, ToastVariant::Destructive) => palette::ROSE_700,
            (true, ToastVariant::Warning) => palette::AMBER_300,
            (false, ToastVariant::Warning) => palette::AMBER_800,
            (true, _) => palette::INDIGO_200,
            (false, _) => palette::INDIGO_700,
        };
        let icon = Icon::new(symbol).size(px(20.)).color(accent);
        let mut bar = div()
            .id(self.id)
            .occlude()
            .flex()
            .items_center()
            .gap(px(10.))
            .w_full()
            .max_w(px(420.))
            .min_h(px(56.))
            .pl(px(16.))
            .pr(px(6.))
            .py(px(6.))
            .rounded(px(16.))
            .shadow_md()
            .bg(theme.foreground)
            .text_color(theme.background)
            .text_size(px(14.))
            .child(if busy { icon.spin() } else { icon })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .py(px(4.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.item.title)
                    .when_some(self.item.description, |d, s| {
                        d.child(
                            div()
                                .text_size(px(13.))
                                .text_color(theme.background.opacity(0.78))
                                .child(s),
                        )
                    }),
            );
        let close = self.dismiss;
        if let Some(action) = self.item.action {
            let hover = theme.background.opacity(0.09);
            let color = if dark_bar {
                palette::INDIGO_200
            } else {
                palette::INDIGO_700
            };
            bar = bar.child(
                tab_stop(div().id("action"), true, &theme)
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .min_w(px(44.))
                    .min_h(px(44.))
                    .px(px(12.))
                    .rounded(px(12.))
                    .cursor_pointer()
                    .hover(move |d| d.bg(hover))
                    .text_color(color)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(action.label)
                    .on_click(move |_, w, cx| {
                        close(&id, w, cx);
                        (action.on_click)(w, cx);
                    }),
            );
        } else {
            bar = bar.child(
                tab_stop(div().id("dismiss"), true, &theme)
                    .aria_label("Dismiss")
                    .cursor_pointer()
                    .size(px(44.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(LucideIcon::X)
                            .size(px(16.))
                            .color(theme.background.opacity(0.8)),
                    )
                    .on_click(move |_, w, cx| close(&id, w, cx)),
            );
        }
        div().absolute().inset_0().child(probe).child(
            div()
                .absolute()
                .bottom(bottom)
                .left(px(12.))
                .right(px(12.))
                .flex()
                .justify_center()
                .child(bar),
        )
    }
}
