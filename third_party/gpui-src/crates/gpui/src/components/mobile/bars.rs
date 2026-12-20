//! Screen-level actions. Navigation and selection stay in the host so they
//! survive list virtualization, orientation changes and deep links.
use super::{MobileAction, hold::hold, motion::Handler};
use crate::components::{ActiveTheme, Button, focus::tab_stop};
use crate::{
    App, ElementId, FocusHandle, FontWeight, HapticFeedback, IntoElement, RenderOnce, Role,
    SharedString, TouchPhase, Window, div,
    icons::{Icon, LucideIcon},
    prelude::*,
    px,
};
use std::rc::Rc;

/// A destination switcher. Keep each tab's navigation state in its owner.
#[derive(IntoElement)]
pub struct BottomNavigation {
    id: ElementId,
    selected: usize,
    tabs: Vec<(SharedString, LucideIcon, usize)>,
    change: Handler<usize>,
}
/// Tapping an active destination also fires the callback, e.g. to scroll to top.
pub fn bottom_navigation(
    id: impl Into<ElementId>,
    selected: usize,
    change: impl Fn(&usize, &mut Window, &mut App) + 'static,
) -> BottomNavigation {
    BottomNavigation {
        id: id.into(),
        selected,
        tabs: vec![],
        change: Rc::new(change),
    }
}
impl BottomNavigation {
    /// A zero count hides the badge.
    pub fn tab(mut self, label: impl Into<SharedString>, icon: LucideIcon, count: usize) -> Self {
        self.tabs.push((label.into(), icon, count));
        self
    }
}
impl RenderOnce for BottomNavigation {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme();
        div()
            .id(self.id)
            .role(Role::TabList)
            .flex()
            .w_full()
            .h(px(62.))
            .border_t_1()
            .border_color(t.border)
            .bg(t.surface)
            .children(
                self.tabs
                    .into_iter()
                    .enumerate()
                    .map(|(i, (label, icon, count))| {
                        let change = self.change.clone();
                        let active = self.selected == i;
                        let color = if active {
                            t.primary
                        } else {
                            t.muted_foreground
                        };
                        let accessible = if count > 0 {
                            format!("{label}, {count}")
                        } else {
                            label.to_string()
                        };
                        tab_stop(div().id(("tab", i)), true, &t)
                            .role(Role::Tab)
                            .aria_label(accessible)
                            .aria_selected(active)
                            .cursor_pointer()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .text_color(color)
                            .text_size(px(12.))
                            .gap(px(3.))
                            .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(
                                div()
                                    .relative()
                                    .child(Icon::new(icon).size(px(21.)).color(color))
                                    .when(count > 0, |d| {
                                        d.child(
                                            div()
                                                .absolute()
                                                .top(px(-5.))
                                                .left(px(15.))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .h(px(16.))
                                                .min_w(px(16.))
                                                .px(px(4.))
                                                .text_size(px(10.))
                                                .rounded_full()
                                                .bg(t.destructive)
                                                .text_color(t.destructive_foreground)
                                                .child(if count > 99 {
                                                    "99+".into()
                                                } else {
                                                    count.to_string()
                                                }),
                                        )
                                    }),
                            )
                            .child(div().max_w_full().truncate().child(label))
                            .on_click(move |_, w, cx| {
                                if !active {
                                    w.haptic_feedback(HapticFeedback::Selection);
                                }
                                change(&i, w, cx);
                            })
                    }),
            )
    }
}

/// A row of field navigation and app-specific commands above the keyboard.
#[derive(IntoElement)]
pub struct KeyboardAccessory {
    id: ElementId,
    fields: Vec<FocusHandle>,
    actions: Vec<MobileAction>,
    done: Option<Handler<()>>,
}
/// Place in the scaffold's bottom bar while the keyboard is visible.
pub fn keyboard_accessory(id: impl Into<ElementId>) -> KeyboardAccessory {
    KeyboardAccessory {
        id: id.into(),
        fields: vec![],
        actions: vec![],
        done: None,
    }
}
impl KeyboardAccessory {
    /// Add editable, enabled fields in traversal order.
    pub fn field(mut self, focus: &FocusHandle) -> Self {
        self.fields.push(focus.clone());
        self
    }
    /// An icon command with an accessible label.
    pub fn action(mut self, action: MobileAction) -> Self {
        self.actions.push(action);
        self
    }
    /// Invoked after requesting dismissal of the software keyboard.
    pub fn on_done(mut self, done: impl Fn(&(), &mut Window, &mut App) + 'static) -> Self {
        self.done = Some(Rc::new(done));
        self
    }
}
fn actions(items: Vec<MobileAction>) -> impl IntoIterator<Item = impl IntoElement> {
    items.into_iter().enumerate().map(|(i, a)| {
        Button::icon(("command", i), a.icon)
            .ghost()
            .w(px(44.))
            .h(px(44.))
            .tooltip_text(a.label)
            .on_click(move |_, w, cx| (a.run)(&(), w, cx))
    })
}
impl RenderOnce for KeyboardAccessory {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let current = self.fields.iter().position(|f| f.contains_focused(w, cx));
        let mut bar = div()
            .id(self.id)
            .role(Role::Toolbar)
            .h(px(46.))
            .w_full()
            .flex()
            .items_center()
            .bg(cx.theme().surface)
            .border_t_1()
            .border_color(cx.theme().border)
            .px(px(6.));
        if self.fields.len() > 1 {
            for (id, icon, target) in [
                (
                    "Previous field",
                    LucideIcon::ChevronUp,
                    current.and_then(|i| i.checked_sub(1)),
                ),
                (
                    "Next field",
                    LucideIcon::ChevronDown,
                    Some(current.map_or(0, |i| i + 1)),
                ),
            ] {
                let field = target.and_then(|i| self.fields.get(i).cloned());
                bar = bar.child(
                    Button::icon(id, icon)
                        .ghost()
                        .tooltip_text(id)
                        .w(px(44.))
                        .h(px(44.))
                        .disabled(field.is_none())
                        .on_click(move |_, w, cx| {
                            if let Some(f) = &field {
                                w.focus(f, cx);
                                w.request_virtual_keyboard();
                            }
                        }),
                );
            }
        }
        bar.children(actions(self.actions))
            .child(div().flex_1())
            .child(
                crate::components::button("done")
                    .ghost()
                    .label("Done")
                    .h(px(44.))
                    .on_click(move |_, w, cx| {
                        w.dismiss_virtual_keyboard();
                        if let Some(done) = &self.done {
                            done(&(), w, cx);
                        }
                    }),
            )
    }
}

/// Contextual toolbar for a collection with selected rows.
#[derive(IntoElement)]
pub struct SelectionMode {
    id: ElementId,
    count: usize,
    actions: Vec<MobileAction>,
    cancel: Handler<()>,
}
/// Supply this as the screen's top bar while selection is active.
pub fn selection_mode(
    id: impl Into<ElementId>,
    count: usize,
    cancel: impl Fn(&(), &mut Window, &mut App) + 'static,
) -> SelectionMode {
    SelectionMode {
        id: id.into(),
        count,
        cancel: Rc::new(cancel),
        actions: vec![],
    }
}
impl SelectionMode {
    /// Add a command that operates on the current selection.
    pub fn action(mut self, action: MobileAction) -> Self {
        self.actions.push(action);
        self
    }
}
impl RenderOnce for SelectionMode {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme();
        let back = self.cancel.clone();
        div()
            .id(self.id)
            .role(Role::Toolbar)
            .flex()
            .items_center()
            .w_full()
            .h(px(56.))
            .bg(t.primary_soft)
            .text_color(t.primary)
            .px(px(6.))
            .gap(px(8.))
            .on_back_gesture(move |e, w, cx| {
                if e.phase == crate::BackGesturePhase::Committed {
                    back(&(), w, cx)
                }
            })
            .child(
                Button::icon("clear", LucideIcon::X)
                    .w(px(44.))
                    .h(px(44.))
                    .ghost()
                    .tooltip_text("Cancel selection")
                    .on_click(move |_, w, cx| (self.cancel)(&(), w, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{} selected", self.count)),
            )
            .children(actions(self.actions))
    }
}

/// A long press selects a row. In selection mode a tap toggles it. Outside
/// selection mode a tap calls the normal open handler.
pub fn selection_row(
    id: impl Into<ElementId>,
    active: bool,
    selected: bool,
    child: impl IntoElement,
    toggle: impl Fn(&(), &mut Window, &mut App) + 'static,
    open: impl Fn(&(), &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    SelectionRow {
        id: id.into(),
        active,
        selected,
        child: child.into_any_element(),
        toggle: Rc::new(toggle),
        open: Rc::new(open),
    }
}
#[derive(IntoElement)]
struct SelectionRow {
    id: ElementId,
    active: bool,
    selected: bool,
    child: crate::AnyElement,
    toggle: Handler<()>,
    open: Handler<()>,
}
impl RenderOnce for SelectionRow {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let owner = w.use_keyed_state((self.id.clone(), "select-row"), cx, |_, _| ());
        let t = cx.theme();
        let tap = if self.active {
            self.toggle.clone()
        } else {
            self.open
        };
        tab_stop(div().id(self.id), true, &t)
            .relative()
            .flex()
            .w_full()
            .min_h(px(48.))
            .items_center()
            .cursor_pointer()
            .role(Role::ListBoxOption)
            .aria_selected(self.selected)
            .when(self.selected, |d| d.bg(t.primary_soft))
            .when(self.active, |d| {
                d.child(
                    div().pl(px(14.)).child(
                        Icon::new(if self.selected {
                            LucideIcon::CircleCheck
                        } else {
                            LucideIcon::Circle
                        })
                        .color(if self.selected {
                            t.primary
                        } else {
                            t.muted_foreground
                        })
                        .size(px(21.)),
                    ),
                )
            })
            .child(div().flex_1().min_w_0().child(self.child))
            .on_click(move |_, w, cx| tap(&(), w, cx))
            .child(hold(owner, move |e, _, w, cx| {
                if e.phase == TouchPhase::Started {
                    (self.toggle)(&(), w, cx);
                }
            }))
    }
}
