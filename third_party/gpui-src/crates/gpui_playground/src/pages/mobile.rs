//! Cross-platform samples, using GPUI's touch recognizer even on desktop.
mod catalog;
mod device;
mod patterns;
mod samples;

use crate::code_box::code_snippet;
use crate::state::PlaygroundApp;
use catalog::EXAMPLES;
use device::Device;
use gpui::components::{mobile::SwipeGroup, *};
use gpui::icons::{Icon, LucideIcon};
use gpui::{Context, Entity, FontWeight, IntoElement, Window, div, prelude::*, px};

pub struct MobileDemo {
    device: Device,
    patterns: patterns::Patterns,
    step_scroll: gpui::ScrollHandle,
    current: usize,
    updates: usize,
    refreshing: bool,
    open: bool,
    group: SwipeGroup,
    full_swipe: bool,
    keyboard: bool,
    fields: Vec<Entity<InputState>>,
    options: [bool; 3],
    depth: usize,
    selected: Option<usize>,
    interval: usize,
    page: usize,
    steps: Vec<&'static str>,
    result: String,
    created: Vec<&'static str>,
    archived: bool,
    notice: Option<u64>,
    serial: u64,
}

impl MobileDemo {
    pub fn new(cx: &mut Context<PlaygroundApp>) -> Self {
        Self {
            device: Device::default(),
            patterns: patterns::Patterns::new(cx),
            step_scroll: gpui::ScrollHandle::new(),
            current: 0,
            updates: 0,
            refreshing: false,
            open: false,
            group: SwipeGroup::default(),
            full_swipe: false,
            keyboard: false,
            fields: [
                "Ada",
                "Lovelace",
                "London",
                "Engineering",
                "ada@example.com",
                "@ada",
            ]
            .into_iter()
            .map(|s| cx.new(|cx| InputState::new(cx).placeholder(s).clearable(true)))
            .collect(),
            options: [true, false, true],
            depth: 0,
            selected: None,
            interval: 4,
            page: 0,
            steps: vec![
                "Check out code",
                "Install dependencies",
                "Run tests",
                "Build package",
                "Sign package",
                "Upload artifacts",
                "Run staging checks",
                "Update documentation",
                "Publish release",
                "Notify the team",
                "Archive logs",
                "Clean workspace",
            ],
            result: String::new(),
            created: Vec::new(),
            archived: false,
            notice: None,
            serial: 0,
        }
    }

    fn select(&mut self, index: usize) {
        self.current = index;
        self.open = false;
        self.keyboard = index == catalog::Sample::Accessory as usize;
        self.notice = None;
        self.result.clear();
    }
}

pub fn render(
    app: &PlaygroundApp,
    window: &Window,
    cx: &mut Context<PlaygroundApp>,
) -> impl IntoElement {
    let t = cx.theme();
    let demo = &app.mobile;
    let device = &demo.device;
    let narrow = window.viewport_size().width < px(1000.);
    let current = &EXAMPLES[demo.current];
    let hover = t.primary_soft;
    let patterns = demo.current >= catalog::PATTERNS;
    let switcher = div()
        .flex()
        .gap(px(3.))
        .pb(px(6.))
        .child(
            button("controls")
                .ghost()
                .size(ComponentSize::Sm)
                .label("Controls")
                .selected(!patterns)
                .on_click(cx.listener(|a, _, _, cx| {
                    a.mobile.select(0);
                    cx.notify();
                })),
        )
        .child(
            button("patterns")
                .ghost()
                .size(ComponentSize::Sm)
                .label("Patterns")
                .selected(patterns)
                .on_click(cx.listener(|a, _, _, cx| {
                    a.mobile.select(catalog::PATTERNS);
                    cx.notify();
                })),
        );
    let catalog = div()
        .id("mobile-examples")
        .flex_shrink_0()
        .p(px(6.))
        .rounded(px(14.))
        .border_1()
        .border_color(t.border)
        .bg(t.surface)
        .when(!narrow, |d| d.w(px(203.)))
        .when(narrow, |d| d.w_full().h(px(120.)).overflow_y_scroll())
        .child(switcher)
        .children(
            EXAMPLES
                .iter()
                .enumerate()
                .filter(|(i, _)| (*i >= catalog::PATTERNS) == patterns)
                .map(|(i, item)| {
                    let active = i == demo.current;
                    div()
                        .id(("example", i))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .px(px(10.))
                        .h(px(36.))
                        .text_size(px(13.5))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .when(active, |d| {
                            d.bg(t.primary_soft)
                                .text_color(t.primary)
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .child(Icon::new(item.icon).size(px(16.)).color(if active {
                            t.primary
                        } else {
                            t.muted_foreground
                        }))
                        .child(item.name)
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.mobile.select(i);
                            cx.notify();
                        }))
                }),
        );
    let controls = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(
            button("phone-size")
                .ghost()
                .selected(!device.tablet)
                .leading_icon(LucideIcon::Smartphone)
                .label("Phone")
                .on_click(cx.listener(|a, _, _, cx| {
                    a.mobile.device.tablet = false;
                    cx.notify();
                })),
        )
        .child(
            button("tablet-size")
                .ghost()
                .selected(device.tablet)
                .leading_icon(LucideIcon::Tablet)
                .label("Tablet")
                .on_click(cx.listener(|a, _, _, cx| {
                    a.mobile.device.tablet = true;
                    cx.notify();
                })),
        )
        .child(
            Button::icon("rotate", LucideIcon::RotateCw)
                .outline()
                .tooltip_text("Rotate device")
                .on_click(cx.listener(|a, _, _, cx| {
                    a.mobile.device.rotated ^= true;
                    cx.notify();
                })),
        )
        .child(
            Button::icon("insets", LucideIcon::ScanLine)
                .outline()
                .selected(device.safe)
                .tooltip_text("Toggle safe areas")
                .on_click(cx.listener(|a, _, _, cx| {
                    a.mobile.device.safe ^= true;
                    cx.notify();
                })),
        );
    let stage = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.))
                        .child(current.name),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(t.muted_foreground)
                        .child(current.guide),
                ),
        )
        .child(
            div()
                .w_full()
                .min_h(px(504.))
                .flex()
                .justify_center()
                .items_center()
                .py(px(10.))
                .px(px(8.))
                .rounded(px(16.))
                .bg(t.primary.opacity(0.055))
                .border_1()
                .border_color(t.border)
                .child(device.frame(samples::render(current.sample, app, cx), cx)),
        );
    v_stack()
        .spacing(px(16.))
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .flex_wrap()
                .gap(px(8.))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(23.))
                        .child("Mobile"),
                )
                .child(controls),
        )
        .child(
            div()
                .w_full()
                .flex()
                .items_start()
                .gap(px(20.))
                .when(narrow, |d| d.flex_col())
                .child(catalog)
                .child(stage.when(narrow, |d| d.flex_none().w_full())),
        )
        .child(code_snippet(
            ("mobile-code", demo.current),
            current.name,
            format!("use gpui::components::mobile::*;\n\n{}", current.code),
            cx.listener(|app, _, _, cx| app.log_event("Mobile", "Copied example", cx)),
            cx,
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Page;
    use gpui::{
        MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render, TestAppContext, point,
        size,
    };

    #[gpui::test]
    fn catalog_renders_on_phone_and_rotated_tablet(cx: &mut TestAppContext) {
        cx.update(|cx| {
            init_components(cx);
            cx.set_reduce_motion(true);
        });
        let window = cx.open_window(size(px(1320.), px(900.)), |_, cx| PlaygroundApp::new(cx));
        for tablet in [false, true] {
            for (i, example) in EXAMPLES.iter().enumerate() {
                window
                    .update(cx, |app, _, cx| {
                        app.page = Page::Mobile;
                        let demo = &mut app.mobile;
                        demo.select(i);
                        demo.device.tablet = tablet;
                        demo.device.rotated = tablet;
                        demo.open = true;
                        demo.notice = Some(1);
                        demo.keyboard = true;
                        assert!(!example.code.is_empty());
                        cx.notify();
                    })
                    .unwrap();
                cx.run_until_parked();
            }
        }
    }

    #[derive(Default)]
    struct TestPhone {
        device: Device,
        page: usize,
        taps: usize,
    }
    impl Render for TestPhone {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.device.frame(
                mobile::swipe_pager(
                    "pager",
                    self.page,
                    cx.listener(|s, i: &usize, _, cx| {
                        s.page = *i;
                        cx.notify();
                    }),
                )
                .children((0usize..2).map(|i| {
                    div()
                        .id(("page-button", i))
                        .size_full()
                        .on_click(cx.listener(|s, _, _, _| s.taps += 1))
                })),
                cx,
            )
        }
    }

    #[gpui::test]
    fn mouse_drag_routes_to_child_and_click_is_delivered_once(cx: &mut TestAppContext) {
        cx.update(|cx| {
            init_components(cx);
            cx.set_reduce_motion(true);
        });
        let (phone, cx) = cx.add_window_view(|_, _| TestPhone::default());
        cx.run_until_parked();
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        let start = point(px(287.), px(140.));
        let end = point(px(37.), px(140.));
        let press = |position| MouseDownEvent {
            position,
            button: MouseButton::Left,
            ..Default::default()
        };
        let release = |position| MouseUpEvent {
            position,
            button: MouseButton::Left,
            ..Default::default()
        };
        cx.simulate_event(press(start));
        cx.simulate_event(MouseMoveEvent {
            position: start,
            ..Default::default()
        });
        cx.simulate_event(MouseMoveEvent {
            position: end,
            pressed_button: Some(MouseButton::Left),
            ..Default::default()
        });
        cx.simulate_event(release(end));
        cx.simulate_event(press(start));
        cx.simulate_event(release(start));
        cx.run_until_parked();
        cx.update(|_, cx| {
            let phone = phone.read(cx);
            assert_eq!(phone.page, 1);
            assert_eq!(phone.taps, 1);
        });
    }
}
