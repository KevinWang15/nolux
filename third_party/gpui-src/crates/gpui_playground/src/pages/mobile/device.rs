//! The preview adapts a primary mouse press into a single touch sequence.
//! Native touches, wheel, pinch, keyboard and secondary clicks stay native.
use gpui::components::ActiveTheme;
use gpui::icons::{Icon, LucideIcon};
use gpui::{
    App, DispatchPhase, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, PlatformInput, Point, TouchEvent, TouchId, TouchPhase, Window, canvas, div, prelude::*,
    px,
};
use std::{cell::Cell, rc::Rc};

fn send(phase: TouchPhase, position: Point<Pixels>, window: &mut Window, cx: &mut App) {
    cx.stop_propagation();
    window.prevent_default();
    window.defer(cx, move |window, cx| {
        window.dispatch_event(
            PlatformInput::Touch(TouchEvent {
                id: TouchId(1),
                phase,
                position,
                ..Default::default()
            }),
            cx,
        );
    });
}

fn touch_surface(active: Rc<Cell<bool>>) -> impl IntoElement {
    canvas(
        |bounds, w, _| w.content_mask().bounds.intersect(&bounds),
        move |_, hit, w, _| {
            let start = active.clone();
            w.on_mouse_event(move |e: &MouseDownEvent, p, w, cx| {
                if p == DispatchPhase::Capture
                    && e.button == MouseButton::Left
                    && !w.last_input_was_touch()
                    && hit.contains(&e.position)
                {
                    // A new press supersedes a sequence whose release was lost.
                    if start.replace(true) {
                        send(TouchPhase::Cancelled, e.position, w, cx);
                    }
                    send(TouchPhase::Started, e.position, w, cx);
                }
            });
            let pan = active.clone();
            w.on_mouse_event(move |e: &MouseMoveEvent, p, w, cx| {
                // Windows can send a hover move when the window repaints
                // under the cursor. Only a release ends the simulated touch.
                if p == DispatchPhase::Capture
                    && pan.get()
                    && e.pressed_button == Some(MouseButton::Left)
                {
                    send(TouchPhase::Moved, e.position, w, cx);
                }
            });
            w.on_mouse_event(move |e: &MouseUpEvent, p, w, cx| {
                if p == DispatchPhase::Capture
                    && e.button == MouseButton::Left
                    && active.replace(false)
                {
                    send(TouchPhase::Ended, e.position, w, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

pub(super) struct Device {
    pub tablet: bool,
    pub rotated: bool,
    pub safe: bool,
    active: Rc<Cell<bool>>,
}
impl Default for Device {
    fn default() -> Self {
        Self {
            tablet: false,
            rotated: false,
            safe: true,
            active: Default::default(),
        }
    }
}
impl Device {
    pub fn frame(&self, body: impl IntoElement, cx: &App) -> impl IntoElement {
        let theme = cx.theme();
        let (width, height) = match (self.tablet, self.rotated) {
            (false, false) => (344., 488.),
            (false, true) => (560., 316.),
            (true, false) => (478., 526.),
            (true, true) => (644., 396.),
        };
        div()
            .id("mobile-device")
            // The frame is a separate touch viewport. An unclaimed drag at
            // a page boundary must not scroll the desktop catalog behind it.
            .custom_scroll(
                "mobile-device",
                |_, e| e.source == gpui::ScrollSource::Touch,
                |e, w, _| {
                    if e.touch_phase == TouchPhase::Ended {
                        w.prevent_default();
                    }
                },
            )
            .relative()
            .w_full()
            .max_w(px(width))
            .h(px(height))
            .rounded(px(28.))
            .border_color(theme.foreground.opacity(0.86))
            .border_4()
            .overflow_hidden()
            .bg(theme.background)
            .text_color(theme.foreground)
            .text_size(px(14.))
            .shadow_md()
            .flex()
            .flex_col()
            .when(self.safe, |d| {
                d.child(
                    div()
                        .h(px(26.))
                        .flex_shrink_0()
                        .px(px(21.))
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .text_size(px(12.))
                        .child(div().flex_1().child("9:41"))
                        .child(Icon::new(LucideIcon::Signal).size(px(13.)))
                        .child(Icon::new(LucideIcon::Wifi).size(px(13.)))
                        .child(Icon::new(LucideIcon::BatteryFull).size(px(16.))),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(body),
            )
            .when(self.safe, |d| {
                d.child(
                    div()
                        .h(px(16.))
                        .flex_shrink_0()
                        .flex()
                        .justify_center()
                        .items_center()
                        .child(
                            div()
                                .rounded_full()
                                .h(px(4.))
                                .w(px(96.))
                                .bg(theme.foreground.opacity(0.72)),
                        ),
                )
            })
            .child(touch_surface(self.active.clone()))
    }
}
