use super::catalog::Sample;
use crate::state::PlaygroundApp;
use gpui::components::{mobile::*, *};
use gpui::icons::{Icon, LucideIcon as I};
use gpui::{
    AnyElement, Context, EntityInputHandler, Focusable, FontWeight, IntoElement, Window, div,
    prelude::*, px, relative,
};
use std::time::Duration;

type Cx<'a> = Context<'a, PlaygroundApp>;

pub(super) fn render(sample: Sample, app: &PlaygroundApp, cx: &mut Cx) -> AnyElement {
    match sample {
        Sample::Refresh => feed(app, cx).into_any_element(),
        Sample::Sheet | Sample::Actions => {
            sheets(app, cx, sample == Sample::Actions).into_any_element()
        }
        Sample::Swipe => inbox(app, cx).into_any_element(),
        Sample::Navigation => folders(app, cx).into_any_element(),
        Sample::Keyboard | Sample::Accessory => {
            form(app, cx, sample == Sample::Accessory).into_any_element()
        }
        Sample::Hold => files(app, cx).into_any_element(),
        Sample::Grouped => settings(app, cx).into_any_element(),
        Sample::Search => stations(app, cx).into_any_element(),
        Sample::Wheel => intervals(app, cx).into_any_element(),
        Sample::Zoom => map(cx).into_any_element(),
        Sample::Reorder => steps(app, cx).into_any_element(),
        Sample::Pager => tour(app, cx).into_any_element(),
        Sample::Floating => create(app, cx).into_any_element(),
        Sample::Snack => archive(app, cx).into_any_element(),
        other => super::patterns::render(other, app, cx),
    }
}

fn column() -> gpui::Div {
    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
}
fn fill() -> gpui::Div {
    div().flex_1().min_h_0().relative()
}
fn list() -> gpui::Stateful<gpui::Div> {
    fill()
        .id("list")
        .overflow_y_scroll()
        .restrict_scroll_to_axis()
}
pub(super) fn header(title: impl Into<gpui::SharedString>, cx: &Cx) -> gpui::Div {
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .px(px(16.))
        .h(px(52.))
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::BOLD)
                .text_size(px(17.))
                .child(title.into()),
        )
}
fn feedback(app: &PlaygroundApp, cx: &Cx) -> gpui::Div {
    div()
        .flex_shrink_0()
        .px(px(16.))
        .text_color(cx.theme().primary)
        .text_size(px(13.))
        .when(!app.mobile.result.is_empty(), |d| {
            d.py(px(10.)).child(app.mobile.result.clone())
        })
}
fn command(label: &'static str, icon: I, msg: impl Into<String>, cx: &Cx) -> MobileAction {
    let msg = msg.into();
    MobileAction::new(
        label,
        icon,
        cx.listener(move |app, _, _, cx| {
            app.mobile.result = msg.clone();
            app.log_event("Mobile", msg.clone(), cx);
        }),
    )
}

fn feed(app: &PlaygroundApp, cx: &Cx) -> impl IntoElement {
    let t = cx.theme();
    let busy = app.mobile.refreshing;
    let list = div()
        .id("mobile-feed")
        .size_full()
        .overflow_y_scroll()
        .restrict_scroll_to_axis()
        .text_color(t.foreground)
        .children((1..=12).rev().map(|index| {
            let number = index + app.mobile.updates;
            div()
                .flex()
                .items_center()
                .h(px(58.))
                .px(px(16.))
                .gap(px(12.))
                .border_b_1()
                .border_color(t.border)
                .child(
                    Icon::new(I::GitCommitHorizontal)
                        .size(px(19.))
                        .color(t.muted_foreground),
                )
                .child(div().flex_1().child(format!("Build #{number}")))
                .child(
                    div()
                        .text_color(t.muted_foreground)
                        .text_size(px(13.))
                        .child(if index == 12 && app.mobile.updates > 0 {
                            "Just now".into()
                        } else {
                            format!("{}m ago", 13 - index)
                        }),
                )
        }));
    column()
        .child(
            header("Recent builds", cx).child(
                button("refresh-builds")
                    .label("Refresh")
                    .leading_icon(I::RefreshCw)
                    .outline()
                    .loading(busy)
                    .on_click(cx.listener(|a, _, w, cx| refresh(a, w, cx))),
            ),
        )
        .child(
            fill().cursor_grab().child(
                pull_to_refresh("feed", busy, cx.listener(|a, _, w, cx| refresh(a, w, cx)))
                    .size_full()
                    .text_color(t.primary)
                    .child(list),
            ),
        )
}

fn sheets(app: &PlaygroundApp, cx: &Cx, actions: bool) -> impl IntoElement {
    let (name, icon, label) = if actions {
        ("Release notes", I::FileText, "Show actions")
    } else {
        ("Build #12", I::Package, "View details")
    };
    let open = app.mobile.open;
    let dismiss = cx.listener(|a, _: &(), _, cx| {
        a.mobile.open = false;
        cx.notify();
    });
    let body = column()
        .items_center()
        .justify_center()
        .gap(px(14.))
        .child(Icon::new(icon).size(px(44.)).color(cx.theme().primary))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(19.))
                .child(name),
        )
        .child(
            button("show-sheet")
                .label(label)
                .on_click(cx.listener(|a, _, _, cx| {
                    a.mobile.open = true;
                    cx.notify();
                })),
        )
        .child(feedback(app, cx));
    if actions {
        body.child(
            action_sheet("actions", open, dismiss)
                .title(name)
                .action(command("Share", I::Share, "Sharing release notes", cx))
                .action(command("Duplicate", I::Copy, "Copy created", cx))
                .action(command("Remove", I::Trash, "Removed from this device", cx).destructive()),
        )
    } else {
        body.child(
            bottom_sheet("build", open, dismiss)
                .title("Build details")
                .snap_points([0.45, 0.72, 1.])
                .children(
                    [
                        "Checkout",
                        "Install tools",
                        "Restore cache",
                        "Check formatting",
                        "Run unit tests",
                        "Build Linux",
                        "Build macOS",
                        "Build Windows",
                        "Sign packages",
                        "Upload artifacts",
                        "Notify team",
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, label)| {
                        grouped_row(label)
                            .icon(I::CircleCheck)
                            .accessory(format!("{}s", i * 3 + 1))
                    }),
                ),
        )
    }
}

fn inbox(app: &PlaygroundApp, cx: &Cx) -> impl IntoElement {
    let t = cx.theme();
    let m = &app.mobile;
    column()
        .child(header("Inbox", cx))
        .child(
            grouped_row("Full swipe").accessory(switch("full", m.full_swipe).on_change(
                cx.listener(|a, v: &bool, _, cx| {
                    a.mobile.full_swipe = *v;
                    cx.notify();
                }),
            )),
        )
        .child(
            list().children(
                [
                    "Release planning",
                    "Design review",
                    "Roadmap",
                    "Build results",
                    "Customer notes",
                    "Mobile app",
                    "Offline mode",
                    "Next steps",
                    "Feedback",
                ]
                .into_iter()
                .enumerate()
                .map(|(i, name)| {
                    swipe_actions(("mail", i))
                        .group(&m.group)
                        .full_swipe(m.full_swipe)
                        .leading(command("Pin", I::Pin, format!("Pinned {name}"), cx))
                        .trailing(command(
                            "Archive",
                            I::Archive,
                            format!("Archived {name}"),
                            cx,
                        ))
                        .trailing(command("Flag", I::Star, format!("Flagged {name}"), cx))
                        .child(
                            div()
                                .h(px(60.))
                                .bg(t.surface)
                                .border_b_1()
                                .border_color(t.border)
                                .flex()
                                .items_center()
                                .child(grouped_row(name).icon(I::Mail)),
                        )
                }),
            ),
        )
        .child(feedback(app, cx))
}

fn folders(app: &PlaygroundApp, cx: &Cx) -> impl IntoElement {
    let depth = app.mobile.depth;
    navigation_stack(
        "folders",
        depth,
        cx.listener(|a, i: &usize, _, cx| {
            a.mobile.depth = *i;
            cx.notify();
        }),
    )
    .children(
        ["Files", "Projects", "Mobile"]
            .into_iter()
            .enumerate()
            .map(|(i, title)| {
                column()
                    .child(header(title, cx).when(i > 0, |d| {
                        d.child(
                            button("back")
                                .ghost()
                                .leading_icon(I::ChevronLeft)
                                .label("Back")
                                .on_click(cx.listener(move |a, _, _, cx| {
                                    a.mobile.depth = i - 1;
                                    cx.notify();
                                })),
                        )
                    }))
                    .child(
                        list()
                            .when(i < 2, |d| {
                                d.child(
                                    div()
                                        .id("enter")
                                        .cursor_pointer()
                                        .text_color(cx.theme().primary)
                                        .child(
                                            grouped_row(if i == 0 { "Projects" } else { "Mobile" })
                                                .icon(I::Folder)
                                                .accessory(Icon::new(I::ChevronRight)),
                                        )
                                        .on_click(cx.listener(move |a, _, _, cx| {
                                            a.mobile.depth = i + 1;
                                            cx.notify();
                                        })),
                                )
                            })
                            .children(
                                (1..=14).map(|j| {
                                    grouped_row(format!("{title} {j}.md")).icon(I::FileText)
                                }),
                            ),
                    )
            }),
    )
}

fn form(app: &PlaygroundApp, cx: &Cx, accessory: bool) -> impl IntoElement {
    let m = &app.mobile;
    let t = cx.theme();
    let height = if accessory { 186. } else { 140. };
    let mut fields =
        keyboard_avoiding_view("account").bottom_inset(px(if m.keyboard { height } else { 0. }));
    for (name, field) in [
        "First name",
        "Last name",
        "City",
        "Team",
        "Email",
        "Username",
    ]
    .into_iter()
    .zip(&m.fields)
    {
        fields = fields.field(
            &field.focus_handle(cx),
            div()
                .px(px(14.))
                .py(px(6.))
                .child(div().pb(px(4.)).child(name))
                .child(input(field).w_full()),
        );
    }
    column()
        .child(
            header("Profile", cx).child(
                button("keyboard")
                    .leading_icon(I::Keyboard)
                    .label(if m.keyboard {
                        "Hide keyboard"
                    } else {
                        "Show keyboard"
                    })
                    .outline()
                    .on_click(cx.listener(|a, _, w, cx| {
                        a.mobile.keyboard ^= true;
                        if a.mobile.keyboard
                            && !a
                                .mobile
                                .fields
                                .iter()
                                .any(|f| f.focus_handle(cx).is_focused(w))
                        {
                            a.mobile
                                .fields
                                .last()
                                .unwrap()
                                .focus_handle(cx)
                                .focus(w, cx);
                        }
                        cx.notify();
                    })),
            ),
        )
        .child(fill().child(fields).when(m.keyboard, |d| {
            d.child(
                div()
                    .absolute()
                    .bottom_0()
                    .w_full()
                    .h(px(height))
                    .occlude()
                    .when(accessory, |d| {
                        let mut bar = keyboard_accessory("keyboard-tools").on_done(cx.listener(
                            |a, _, w, cx| {
                                a.mobile.keyboard = false;
                                w.blur(cx);
                                cx.notify();
                            },
                        ));
                        for f in &m.fields {
                            bar = bar.field(&f.focus_handle(cx));
                        }
                        d.child(bar)
                    })
                    .bg(t.border)
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(5.))
                    .children(["QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"].map(|keys| {
                        div()
                            .flex()
                            .gap(px(4.))
                            .children(keys.chars().map(|letter| {
                                div()
                                    .id(("key", letter as usize))
                                    .cursor_pointer()
                                    .on_mouse_down(gpui::MouseButton::Left, |_, w, _| {
                                        w.prevent_default()
                                    })
                                    .on_click(cx.listener(move |a, _, w, cx| {
                                        if let Some(field) = a
                                            .mobile
                                            .fields
                                            .iter()
                                            .find(|f| f.focus_handle(cx).is_focused(w))
                                        {
                                            field.update(cx, |s, cx| {
                                                s.replace_text_in_range(
                                                    None,
                                                    &letter.to_ascii_lowercase().to_string(),
                                                    w,
                                                    cx,
                                                )
                                            });
                                        }
                                    }))
                                    .rounded(px(5.))
                                    .bg(t.surface)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .w(px(24.))
                                    .h(px(25.))
                                    .child(letter.to_string())
                            }))
                    }))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(t.muted_foreground)
                            .child("Tap a key or use your keyboard"),
                    ),
            )
        }))
}

fn files(app: &PlaygroundApp, cx: &Cx) -> impl IntoElement {
    column()
        .child(header("Files", cx))
        .child(
            list().children(
                [
                    "Brief.md",
                    "Design.png",
                    "Roadmap.md",
                    "Settings.json",
                    "Readme.md",
                    "Script.rs",
                ]
                .into_iter()
                .enumerate()
                .map(|(i, name)| {
                    long_press_menu(("file", i), grouped_row(name).icon(I::FileText))
                        .entry(MenuEntry::item_with_icon(
                            "Bookmark",
                            I::Bookmark,
                            cx.listener(move |a, _, _, cx| {
                                a.mobile.result = format!("Bookmarked {name}");
                                cx.notify();
                            }),
                        ))
                        .entry(MenuEntry::item_with_icon(
                            "Share",
                            I::Share,
                            cx.listener(move |a, _, _, cx| {
                                a.mobile.result = format!("Sharing {name}");
                                cx.notify();
                            }),
                        ))
                }),
            ),
        )
        .child(feedback(app, cx))
}

fn settings(app: &PlaygroundApp, cx: &Cx) -> impl IntoElement {
    let toggle = |i: usize| {
        switch(("setting", i), app.mobile.options[i]).on_change(cx.listener(
            move |a, v: &bool, _, cx| {
                a.mobile.options[i] = *v;
                cx.notify();
            },
        ))
    };
    column().child(header("Settings", cx)).child(
        list()
            .p(px(14.))
            .child(
                grouped_list()
                    .title("Notifications")
                    .child(
                        grouped_row("Build alerts")
                            .icon(I::Bell)
                            .accessory(toggle(0)),
                    )
                    .child(
                        grouped_row("Quiet hours")
                            .icon(I::Moon)
                            .accessory(toggle(1)),
                    )
                    .footer(if app.mobile.options[1] {
                        "Muted from 10 pm until 7 am."
                    } else {
                        "Alerts can arrive at any time."
                    }),
            )
            .child(div().h(px(18.)))
            .child(
                grouped_list()
                    .title("Sync")
                    .child(
                        grouped_row("Wi-Fi only")
                            .description("Save mobile data")
                            .icon(I::Wifi)
                            .accessory(toggle(2)),
                    )
                    .child(grouped_row("Region").icon(I::Globe).accessory("Auto")),
            ),
    )
}
fn refresh(app: &mut PlaygroundApp, window: &mut Window, cx: &mut Context<PlaygroundApp>) {
    if app.mobile.refreshing {
        return;
    }
    app.mobile.refreshing = true;
    app.log_event("PullToRefresh", "Requested an update", cx);

    // Give the spinner a full second on screen, even on a slow first frame.
    cx.on_next_frame(window, |_, _, cx| {
        cx.spawn(async move |app, cx| {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let _ = app.update(cx, |app, cx| {
                app.mobile.updates += 1;
                app.mobile.refreshing = false;
                app.log_event("PullToRefresh", "New activity arrived", cx);
            });
        })
        .detach();
    });
}

fn stations(app: &PlaygroundApp, cx: &Cx) -> impl IntoElement {
    let station = |i: usize| {
        format!(
            "{} · {:04}",
            [
                "Central", "Harbor", "Westlake", "Museum", "Park", "North", "南站", "東京",
                "Uptown", "Union"
            ][i % 10],
            i + 1
        )
    };
    column()
        .child(header(
            app.mobile
                .selected
                .map(station)
                .unwrap_or_else(|| "Choose station".into()),
            cx,
        ))
        .child(fill().child(searchable_picker(
            "stations",
            (0..1000).map(station),
            app.mobile.selected,
            cx.listener(|a, i: &usize, _, cx| {
                a.mobile.selected = Some(*i);
                cx.notify();
            }),
        )))
}
fn intervals(app: &PlaygroundApp, cx: &Cx) -> impl IntoElement {
    let value = app.mobile.interval;
    column().child(header("Reminder", cx)).child(
        list()
            .p(px(16.))
            .child(
                div()
                    .py(px(20.))
                    .text_center()
                    .child(format!("Remind me in {} minutes", (value + 1) * 5)),
            )
            .child(wheel_picker(
                "interval",
                (1..=24).map(|i| format!("{} min", i * 5)),
                value,
                cx.listener(|a, i: &usize, _, cx| {
                    a.mobile.interval = *i;
                    cx.notify();
                }),
            )),
    )
}
fn map(cx: &Cx) -> impl IntoElement {
    let t = cx.theme();
    let plan = div()
        .size_full()
        .relative()
        .bg(t.surface)
        .children((0..48).map(|i| {
            let color = match i {
                2 | 8 | 19 | 34 | 35 | 40 => t.success.opacity(0.35),
                4 | 10 | 15 | 21 | 27 | 33 | 38 | 44 => t.info.opacity(0.4),
                _ => t.primary.opacity(0.12),
            };
            div()
                .absolute()
                .left(relative((i % 6) as f32 / 6. + 0.01))
                .top(relative((i / 6) as f32 / 8. + 0.01))
                .w(relative(1. / 6. - 0.02))
                .h(relative(1. / 8. - 0.02))
                .rounded(px(6.))
                .bg(color)
        }))
        .children(
            [
                (0.16, 0.18, "Park"),
                (0.56, 0.42, "Gallery"),
                (0.1, 0.7, "Library"),
                (0.6, 0.79, "Hotel"),
            ]
            .map(|(x, y, name)| {
                div()
                    .absolute()
                    .left(relative(x))
                    .top(relative(y))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .rounded_full()
                    .bg(t.surface)
                    .shadow_sm()
                    .px(px(8.))
                    .py(px(5.))
                    .text_size(px(12.))
                    .child(Icon::new(I::MapPin).size(px(15.)).color(t.primary))
                    .child(name)
            }),
        );
    column()
        .child(header("Explore", cx))
        .child(fill().child(zoomable_view("map").controls(true).child(plan)))
}

fn steps(app: &PlaygroundApp, cx: &Cx) -> impl IntoElement {
    let t = cx.theme();
    column().child(header("Build steps", cx)).child(
        list()
            .track_scroll(&app.mobile.step_scroll)
            .p(px(12.))
            .child(
                reorderable_list(
                    "steps",
                    px(56.),
                    cx.listener(|a, &(from, to): &(usize, usize), _, cx| {
                        let step = a.mobile.steps.remove(from);
                        a.mobile.steps.insert(to, step);
                        a.log_event("Build steps", format!("{step} moved to {}", to + 1), cx);
                    }),
                )
                .auto_scroll(&app.mobile.step_scroll)
                .children(app.mobile.steps.iter().enumerate().map(|(i, &label)| {
                    div()
                        .h(px(56.))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(12.))
                        .bg(t.surface)
                        .border_b_1()
                        .border_color(t.border)
                        .cursor_grab()
                        .child(
                            div()
                                .text_color(t.muted_foreground)
                                .child((i + 1).to_string()),
                        )
                        .child(div().flex_1().child(label))
                        .child(
                            Icon::new(I::GripVertical)
                                .size(px(18.))
                                .color(t.muted_foreground),
                        )
                })),
            ),
    )
}
fn tour(app: &PlaygroundApp, cx: &Cx) -> impl IntoElement {
    let t = cx.theme();
    let index = app.mobile.page;
    let pages = [
        (
            I::Laptop,
            "Start a project",
            "Create your first project on this device.",
        ),
        (I::Cloud, "Keep it in sync", "Pick up where you left off."),
        (I::CircleCheck, "All set", "Your project is ready to share."),
    ];
    column()
        .child(
            fill().child(
                swipe_pager(
                    "tour",
                    index,
                    cx.listener(|a, i: &usize, _, cx| {
                        a.mobile.page = *i;
                        cx.notify();
                    }),
                )
                .children(pages.map(|(icon, title, description)| {
                    column()
                        .justify_center()
                        .items_center()
                        .p(px(20.))
                        .gap(px(14.))
                        .child(
                            div()
                                .size(px(92.))
                                .rounded_full()
                                .bg(t.primary_soft)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Icon::new(icon).size(px(42.)).color(t.primary)),
                        )
                        .child(
                            div()
                                .text_size(px(21.))
                                .font_weight(FontWeight::BOLD)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_center()
                                .text_color(t.muted_foreground)
                                .child(description),
                        )
                })),
            ),
        )
        .child(
            div()
                .flex()
                .justify_center()
                .pb(px(16.))
                .children((0..pages.len()).map(|i| {
                    div()
                        .id(("dot", i))
                        .w(px(40.))
                        .h(px(44.))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .aria_label(pages[i].1)
                        .child(
                            div()
                                .rounded_full()
                                .h(px(8.))
                                .w(px(if index == i { 20. } else { 8. }))
                                .bg(if i == index { t.primary } else { t.border }),
                        )
                        .on_click(cx.listener(move |a, _, _, cx| {
                            a.mobile.page = i;
                            cx.notify();
                        }))
                })),
        )
}

fn create(app: &PlaygroundApp, cx: &Cx) -> impl IntoElement {
    let add = |name: &'static str, icon: I| {
        MobileAction::new(
            name,
            icon,
            cx.listener(move |a, _, _, cx| {
                a.mobile.created.insert(0, name);
                cx.notify();
            }),
        )
    };
    column()
        .child(header("My files", cx))
        .child(
            list()
                .when(app.mobile.created.is_empty(), |d| {
                    d.child(
                        div()
                            .p(px(20.))
                            .text_color(cx.theme().muted_foreground)
                            .child("Tap + to add your first file."),
                    )
                })
                .children(app.mobile.created.iter().enumerate().map(|(i, &name)| {
                    grouped_row(format!("{name} {}", app.mobile.created.len() - i)).icon(
                        if name == "New folder" {
                            I::Folder
                        } else {
                            I::FileText
                        },
                    )
                })),
        )
        .child(
            floating_action_button("create", add("New file", I::Plus))
                .action(add("New folder", I::FolderPlus))
                .action(add("New note", I::SquarePen)),
        )
}

fn archive(app: &PlaygroundApp, cx: &Cx) -> impl IntoElement {
    let undo = cx.listener(|a, _: &(), _, cx| {
        a.mobile.notice = None;
        a.mobile.archived = false;
        cx.notify();
    });
    column()
        .child(header("Messages", cx))
        .child(
            fill()
                .flex()
                .flex_col()
                .p(px(16.))
                .gap(px(12.))
                .when(!app.mobile.archived, |d| {
                    d.child(
                        grouped_list().child(
                            grouped_row("Release notes")
                                .description("The new build is ready.")
                                .icon(I::Mail),
                        ),
                    )
                    .child(
                        button("archive")
                            .leading_icon(I::Archive)
                            .label("Archive")
                            .on_click(cx.listener(|a, _, _, cx| {
                                a.mobile.serial += 1;
                                a.mobile.notice = Some(a.mobile.serial);
                                a.mobile.archived = true;
                                cx.notify();
                            })),
                    )
                })
                .when(app.mobile.archived, |d| {
                    d.flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(10.))
                        .pb(px(48.))
                        .child(
                            Icon::new(I::Inbox)
                                .size(px(32.))
                                .color(cx.theme().muted_foreground),
                        )
                        .child(
                            div()
                                .text_color(cx.theme().muted_foreground)
                                .child("Inbox empty"),
                        )
                        .when(app.mobile.notice.is_none(), |d| {
                            d.child(button("restore").outline().label("Reset demo").on_click(
                                cx.listener(|a, _, _, cx| {
                                    a.mobile.archived = false;
                                    cx.notify();
                                }),
                            ))
                        })
                }),
        )
        .when_some(app.mobile.notice, |d, id| {
            d.child(snackbar(
                "notice",
                ToastItem::new(id, "Message archived")
                    .success()
                    .action("Undo", move |w, cx| undo(&(), w, cx)),
                cx.listener(|a, id: &u64, _, cx| {
                    if a.mobile.notice == Some(*id) {
                        a.mobile.notice = None;
                        cx.notify();
                    }
                }),
            ))
        })
}
