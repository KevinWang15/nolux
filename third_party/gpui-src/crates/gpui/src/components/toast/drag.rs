//! Shared press/drag behavior for in-window cards and non-activating popup windows.

use super::{NativeToastManager, STACK_PRIORITY};
use crate::{
    AnyElement, App, Bounds, Context, CursorStyle, ElementId, IntoElement, MouseButton,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderOnce, Window, anchored, canvas, deferred,
    div, point, prelude::*,
};
use std::{cell::Cell, rc::Rc, time::Duration};

const DRAG_THRESHOLD: f64 = 5.;

/// Makes a custom in-window toast movable. Position the wrapper's parent at the
/// normal stack location and give each notification a stable, distinct ID.
pub fn draggable_toast(id: impl Into<ElementId>, content: impl IntoElement) -> impl IntoElement {
    DraggableToast {
        id: id.into(),
        content: content.into_any_element(),
    }
}

#[derive(IntoElement)]
struct DraggableToast {
    id: ElementId,
    content: AnyElement,
}

impl RenderOnce for DraggableToast {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id, cx, |_, _| Rc::new(Drag::default()));
        let drag = state.read(cx).clone();
        let position = drag.position.get();
        let card = drag.surface(self.content);
        if let Some(position) = position {
            // Anchored children take up no space in their former flex stack.
            let dragging = drag.grab_offset.get().is_some();
            deferred(anchored().position(position).snap_to_window().child(card))
                .priority(STACK_PRIORITY + if dragging { 2 } else { 1 })
                .into_any_element()
        } else {
            card.into_any_element()
        }
    }
}

struct Popup {
    manager: NativeToastManager,
    id: u64,
    auto_dismiss: Option<Duration>,
}

pub(super) struct PopupFrame(Rc<Drag>);

impl crate::Render for PopupFrame {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0
            .surface(window.root.as_ref().unwrap().clone().into_any_element())
    }
}

pub(super) fn popup_frame(
    manager: NativeToastManager,
    id: u64,
    auto_dismiss: Option<Duration>,
) -> PopupFrame {
    PopupFrame(Rc::new(Drag {
        popup: Some(Popup {
            manager,
            id,
            auto_dismiss,
        }),
        ..Default::default()
    }))
}

#[derive(Default)]
struct Drag {
    popup: Option<Popup>,
    press: Cell<Option<Point<Pixels>>>,
    grab_offset: Cell<Option<Point<Pixels>>>,
    position: Cell<Option<Point<Pixels>>>,
}

impl Drag {
    fn surface(self: &Rc<Self>, content: AnyElement) -> AnyElement {
        let down = self.clone();
        let drag = self.clone();
        div()
            .relative()
            .when(self.popup.is_some(), |el| el.size_full())
            .occlude()
            .cursor(CursorStyle::OpenHand)
            .on_mouse_down(MouseButton::Left, move |event, window, _| {
                if !window.default_prevented() {
                    down.press.set(Some(event.position));
                    window.prevent_default();
                }
            })
            .child(content)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        if drag.grab_offset.get().is_some() {
                            window.set_window_cursor_style(CursorStyle::ClosedHand);
                        }
                        let moving = drag.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase.capture() {
                                moving.on_move(event, bounds, window, cx);
                            }
                        });
                        // Register after the card so its controls clear their pressed state in
                        // capture, then consume a drag release before it can bubble as a click.
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if phase.capture() && event.button == MouseButton::Left {
                                drag.finish(window, cx);
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }

    fn on_move(
        &self,
        event: &MouseMoveEvent,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(press) = self.press.get() else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.finish(window, cx);
            return;
        }
        let offset = match self.grab_offset.get() {
            Some(offset) => offset,
            None if (event.position - press).magnitude() < DRAG_THRESHOLD => return,
            None => {
                let offset = press - bounds.origin;
                self.grab_offset.set(Some(offset));
                if let Some(popup) = &self.popup {
                    popup.manager.begin_drag(popup.id, cx);
                    window.platform_window.raise_popup();
                }
                window.refresh();
                offset
            }
        };
        if self.popup.is_some() {
            if !move_popup(event.position, offset, window, cx) {
                // Wayland delegates interactive placement to the compositor, which
                // takes over the pointer and may also consume the release.
                window.start_window_move();
                self.finish(window, cx);
            }
        } else {
            self.position.set(Some(event.position - offset));
            window.refresh();
        }
        cx.stop_propagation();
    }

    fn finish(&self, window: &mut Window, cx: &mut App) {
        self.press.set(None);
        if self.grab_offset.take().is_some() {
            if let Some(popup) = &self.popup {
                popup
                    .manager
                    .schedule_dismiss(popup.id, popup.auto_dismiss, cx);
            }
            window.refresh();
            cx.stop_propagation();
        }
    }
}

// Use the desktop pointer when available. Windows uses physical desktop pixels
// across mixed-DPI monitors, while macOS reports window bounds local to a screen.
fn move_popup(local: Point<Pixels>, grab: Point<Pixels>, window: &mut Window, cx: &App) -> bool {
    let Some(current) = window.display(cx).or_else(|| cx.primary_display()) else {
        return false;
    };
    let bounds = window.bounds();
    let cursor = cx.cursor_position().unwrap_or_else(|| {
        map_point(
            bounds.origin + local,
            current.bounds(),
            current.desktop_bounds(),
        )
    });
    let display = if current.desktop_bounds().contains(&cursor) {
        current
    } else {
        cx.displays()
            .into_iter()
            .find(|d| d.desktop_bounds().contains(&cursor))
            .unwrap_or(current)
    };
    let screen = display.bounds();
    let pointer = map_point(cursor, display.desktop_bounds(), screen);
    let work = display.visible_bounds();
    let max = point(
        work.right() - bounds.size.width,
        work.bottom() - bounds.size.height,
    );
    let origin = (pointer - grab).min(&max).max(&work.origin);
    window.move_on_display(display.as_ref(), origin - screen.origin)
}

fn map_point(p: Point<Pixels>, from: Bounds<Pixels>, to: Bounds<Pixels>) -> Point<Pixels> {
    to.origin
        + point(
            to.size.width * ((p.x - from.left()) / from.size.width),
            to.size.height * ((p.y - from.top()) / from.size.height),
        )
}
