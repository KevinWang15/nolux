//! The same notes and actions exercise composition at phone and tablet widths.
use super::{catalog::Sample, samples::header};
use crate::state::PlaygroundApp;
use gpui::components::{mobile::*, *};
use gpui::icons::{Icon, LucideIcon as I};
use gpui::{
    AnyElement, Context, Entity, FontWeight, HapticFeedback, IntoElement, div, prelude::*, px,
    relative, rgb,
};
use std::{collections::BTreeSet, time::Duration};

type Cx<'a> = Context<'a, PlaygroundApp>;
const NOTES: [(&str, &str); 12] = [
    (
        "Harbor walk",
        "Take the morning ferry and follow the blue trail from the pier.",
    ),
    (
        "A small garden",
        "Plant basil by the window. Mint needs a pot of its own.",
    ),
    (
        "Weekend reading",
        "Finish the last chapter and return the book to the library.",
    ),
    (
        "The night train",
        "Reserve a window seat on the left for the mountain pass.",
    ),
    (
        "Studio checklist",
        "Pack the tripod, two spare batteries and a lens cloth.",
    ),
    (
        "Color studies",
        "Compare the same view in the early morning and at sunset.",
    ),
    (
        "Trail map",
        "The northern route follows the river all the way to the old mill.",
    ),
    (
        "Museum hours",
        "The print collection stays open late every Thursday.",
    ),
    (
        "Photo book",
        "Print the first six photographs on uncoated paper.",
    ),
    (
        "Dinner plans",
        "Make fresh pasta with basil and tomatoes from the market.",
    ),
    (
        "City lights",
        "Bring a small sketchbook on the evening walk.",
    ),
    (
        "Packing list",
        "A light jacket, headphones, a rain cover and a camera.",
    ),
];

pub(super) struct Patterns {
    editor: Entity<TextBoxState>,
    passage: Entity<SelectableTextState>,
    tab: usize,
    // Separate destinations for the split view and each navigation tab.
    detail: [Option<usize>; 4],
    selected: BTreeSet<usize>,
    starred: BTreeSet<usize>,
    loading: bool,
    gallery: usize,
    closed: bool,
    saved: bool,
}
impl Patterns {
    pub(super) fn new(cx: &mut Cx) -> Self {
        Self {
            editor:cx.new(|cx|TextBoxState::new(cx).soft_wrap(true).rows(4)
                .default_value("Meet at the west pier before sunrise. Bring the camera and a thermos of coffee.")),
            passage:cx.new(|cx|SelectableTextState::new(cx).scrollable(false)
                .default_value("The first ferry leaves at seven. Tickets are available at the harbor.")),
            tab:0,detail:[None;4],selected:Default::default(),starred:BTreeSet::from([1,4,6]),
            loading:false,gallery:0,closed:false,saved:false,
        }
    }
}

fn row(i: usize, p: &Patterns, cx: &Cx) -> impl IntoElement {
    let t = cx.theme();
    let (title, body) = NOTES[i];
    let starred = p.starred.contains(&i);
    div()
        .flex()
        .items_center()
        .h(px(70.))
        .gap(px(12.))
        .px(px(14.))
        .border_b_1()
        .border_color(t.border)
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(40.))
                .flex_shrink_0()
                .rounded(px(12.))
                .bg(t.primary_soft)
                .child(
                    Icon::new([I::Mountain, I::Sun, I::BookOpen, I::Cloud][i % 4])
                        .size(px(20.))
                        .color(t.primary),
                ),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(13.))
                        .text_color(t.muted_foreground)
                        .child(body),
                ),
        )
        .when(starred, |d| {
            d.child(Icon::new(I::Star).color(palette::AMBER_600).size(px(16.)))
        })
}

fn list() -> gpui::Stateful<gpui::Div> {
    div()
        .id("items")
        .size_full()
        .overflow_y_scroll()
        .restrict_scroll_to_axis()
}
fn editing(p: &Patterns, cx: &Cx) -> impl IntoElement {
    let t = cx.theme();
    mobile_scaffold("editor")
        .top_bar(header("Trip notes", cx))
        .child(
            list()
                .p(px(16.))
                .child(
                    div()
                        .pb(px(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Your note"),
                )
                .child(text_box(&p.editor).w_full())
                .child(
                    div()
                        .mt(px(20.))
                        .pb(px(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Reference"),
                )
                .child(
                    div()
                        .rounded(px(14.))
                        .bg(t.surface)
                        .p(px(14.))
                        .border_1()
                        .border_color(t.border)
                        .child(selectable_text(&p.passage)),
                ),
        )
}

fn notes(p: &Patterns, sample: Sample, cx: &Cx) -> AnyElement {
    let t = cx.theme();
    let rows = (0..NOTES.len()).map(|i| row(i, p, cx));
    match sample {
        Sample::Scaffold => mobile_scaffold("layout")
            .top_bar(header("Reading list", cx))
            .bottom_bar(
                div()
                    .p(px(12.))
                    .border_t_1()
                    .border_color(t.border)
                    .bg(t.surface)
                    .child(
                        button("save")
                            .w_full()
                            .primary()
                            .h(px(44.))
                            .leading_icon(if p.saved {
                                I::Check
                            } else {
                                I::ArrowDownToLine
                            })
                            .label(if p.saved {
                                "Saved offline"
                            } else {
                                "Save for offline reading"
                            })
                            .on_click(cx.listener(|a, _, _, cx| {
                                a.mobile.patterns.saved ^= true;
                                cx.notify();
                            })),
                    ),
            )
            .child(list().children(rows))
            .into_any_element(),
        Sample::Collapse => collapsible_header("field-notes", "Field notes")
            .children(rows)
            .into_any_element(),
        _ => {
            let reload = Button::icon("reload", I::RefreshCw)
                .ghost()
                .tooltip_text("Reload list")
                .disabled(p.loading)
                .on_click(cx.listener(|a, _, _, cx| {
                    a.mobile.patterns.loading = true;
                    cx.notify();
                    cx.spawn(async move |app, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(1600))
                            .await;
                        let _ = app.update(cx, |app, cx| {
                            app.mobile.patterns.loading = false;
                            cx.notify();
                        });
                    })
                    .detach();
                }));
            mobile_scaffold("skeleton")
                .top_bar(header("Reading list", cx).child(reload))
                .child(
                    list()
                        .when(p.loading, |l| {
                            l.children((0..NOTES.len()).map(|i| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(12.))
                                    .px(px(14.))
                                    .h(px(70.))
                                    .border_b_1()
                                    .border_color(t.border)
                                    .child(skeleton().size(px(40.)).rounded(px(12.)))
                                    .child(
                                        div()
                                            .flex_1()
                                            .flex()
                                            .flex_col()
                                            .gap(px(8.))
                                            .child(
                                                Skeleton::line(px(14.))
                                                    .w(relative(0.45 + 0.1 * (i % 3) as f32)),
                                            )
                                            .child(Skeleton::line(px(12.)).w(relative(0.86))),
                                    )
                            }))
                        })
                        .when(!p.loading, |l| l.children(rows)),
                )
                .into_any_element()
        }
    }
}

fn browse(p: &Patterns, split: bool, cx: &Cx) -> impl IntoElement {
    let t = cx.theme();
    let slot = if split { 3 } else { p.tab };
    let selected = p.detail[slot];
    let back = cx.listener(move |a, _: &(), _, cx| {
        a.mobile.patterns.detail[slot] = None;
        cx.notify();
    });
    let items = list().children(
        (0..NOTES.len())
            .filter(|i| match slot {
                1 => *i < 3,
                2 => p.starred.contains(i),
                _ => true,
            })
            .map(|i| {
                div()
                    .id(("item", i))
                    .cursor_pointer()
                    .when(selected == Some(i), |d| d.bg(t.primary_soft))
                    .child(row(i, p, cx))
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.mobile.patterns.detail[slot] = Some(i);
                        cx.notify();
                    }))
            }),
    );
    let body = mobile_scaffold("folders")
        .top_bar(header(["Notes", "Shared", "Starred", "Notes"][slot], cx))
        .child(items);
    let detail = if let Some(i) = selected {
        mobile_scaffold("note")
            .top_bar(
                header("Note", cx).child(
                    button("back")
                        .ghost()
                        .label("Back")
                        .leading_icon(I::ChevronLeft)
                        .on_click(cx.listener(move |a, _, _, cx| {
                            a.mobile.patterns.detail[slot] = None;
                            cx.notify();
                        })),
                ),
            )
            .child(
                list()
                    .p(px(20.))
                    .child(
                        div()
                            .text_size(px(23.))
                            .font_weight(FontWeight::BOLD)
                            .pb(px(14.))
                            .child(NOTES[i].0),
                    )
                    .child(div().line_height(px(23.)).child(NOTES[i].1)),
            )
            .into_any_element()
    } else {
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .items_center()
            .justify_center()
            .text_color(t.muted_foreground)
            .child(
                Icon::new(I::Notebook)
                    .size(px(34.))
                    .color(t.muted_foreground),
            )
            .child("Choose a note")
            .into_any_element()
    };
    if split {
        adaptive_split_view("notes", body, detail, selected.is_some(), back)
            .breakpoint(px(455.))
            .into_any_element()
    } else {
        let bar = bottom_navigation(
            "destinations",
            slot,
            cx.listener(|a, i: &usize, _, cx| {
                let p = &mut a.mobile.patterns;
                if p.tab == *i {
                    p.detail[*i] = None;
                }
                p.tab = *i;
                cx.notify();
            }),
        )
        .tab("Notes", I::Notebook, 0)
        .tab("Shared", I::Mail, 3)
        .tab("Starred", I::Star, 0);
        mobile_scaffold("tabs")
            .bottom_bar(bar)
            .child(
                navigation_stack(
                    ("tab-stack", slot),
                    selected.is_some() as usize,
                    move |_, w, cx| back(&(), w, cx),
                )
                .child(body)
                .child(detail),
            )
            .into_any_element()
    }
}

fn multiple(p: &Patterns, cx: &Cx) -> impl IntoElement {
    let active = !p.selected.is_empty();
    let top = if active {
        let remove = p.selected.is_subset(&p.starred);
        selection_mode(
            "batch",
            p.selected.len(),
            cx.listener(|a, _, _, cx| {
                a.mobile.patterns.selected.clear();
                cx.notify();
            }),
        )
        .action(MobileAction::new(
            if remove {
                "Remove stars"
            } else {
                "Star selected"
            },
            if remove { I::StarOff } else { I::Star },
            cx.listener(move |a, _, _, cx| {
                let p = &mut a.mobile.patterns;
                for i in std::mem::take(&mut p.selected) {
                    if remove {
                        p.starred.remove(&i);
                    } else {
                        p.starred.insert(i);
                    }
                }
                cx.notify();
            }),
        ))
        .into_any_element()
    } else {
        header("Notes", cx)
            .child(
                button("select")
                    .ghost()
                    .label("Select")
                    .on_click(cx.listener(|a, _, _, cx| {
                        a.mobile.patterns.selected.insert(0);
                        cx.notify();
                    })),
            )
            .into_any_element()
    };
    mobile_scaffold("select")
        .top_bar(top)
        .child(list().children((0..NOTES.len()).map(|i| {
            selection_row(
                ("note", i),
                active,
                p.selected.contains(&i),
                row(i, p, cx),
                cx.listener(move |a, _, _, cx| {
                    let set = &mut a.mobile.patterns.selected;
                    if !set.remove(&i) {
                        set.insert(i);
                    }
                    cx.notify();
                }),
                cx.listener(move |a, _, _, cx| {
                    let set = &mut a.mobile.patterns.starred;
                    if !set.remove(&i) {
                        set.insert(i);
                    }
                    cx.notify();
                }),
            )
        })))
}

// Relative shapes keep the print crisp at every magnification.
fn print(i: usize) -> impl IntoElement {
    let (sky, sun, hills, front) = [
        (0xf6c78b, 0xfff4cf, 0xdf7753, 0x713748),
        (0xbce6ec, 0xf8fbeb, 0x4caaa2, 0x144255),
        (0x393775, 0xffdd9e, 0x6c61ab, 0x212146),
    ][i];
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .bg(rgb(sky))
        .child(
            div()
                .absolute()
                .top(relative(0.19))
                .left(relative(0.55))
                .w(relative(0.31))
                .aspect_ratio(1.)
                .rounded_full()
                .bg(rgb(sun)),
        )
        .child(
            div()
                .absolute()
                .top(relative(0.47))
                .left(relative(-0.48))
                .w(relative(1.5))
                .h(relative(1.25))
                .rounded_full()
                .bg(rgb(hills)),
        )
        .child(
            div()
                .absolute()
                .top(relative(0.62))
                .left(relative(-0.05))
                .w(relative(1.65))
                .h(relative(1.2))
                .rounded_full()
                .bg(rgb(front)),
        )
}
fn gallery(p: &Patterns, cx: &Cx) -> AnyElement {
    if p.closed {
        return mobile_scaffold("prints")
            .top_bar(header("Prints", cx))
            .child(
                div()
                    .p(px(16.))
                    .flex()
                    .gap(px(8.))
                    .children((0..3).map(|i| {
                        div()
                            .id(("open", i))
                            .cursor_pointer()
                            .rounded(px(12.))
                            .overflow_hidden()
                            .flex_1()
                            .h(px(132.))
                            .child(print(i))
                            .on_click(cx.listener(move |a, _, _, cx| {
                                a.mobile.patterns.closed = false;
                                a.mobile.patterns.gallery = i;
                                cx.notify();
                            }))
                    })),
            )
            .into_any_element();
    }
    swipeable_gallery(
        "prints",
        p.gallery,
        cx.listener(|a, i: &usize, _, cx| {
            a.mobile.patterns.gallery = *i;
            cx.notify();
        }),
        cx.listener(|a, _, _, cx| {
            a.mobile.patterns.closed = true;
            cx.notify();
        }),
    )
    .children((0..3).map(print))
    .into_any_element()
}
fn feedback(app: &PlaygroundApp, cx: &Cx) -> impl IntoElement {
    let t = cx.theme();
    mobile_scaffold("feedback")
        .top_bar(header("Touch feedback", cx))
        .child(
            list()
                .p(px(16.))
                .children(
                    [
                        (
                            "Selection",
                            "Changing a picker value",
                            HapticFeedback::Selection,
                            I::List,
                        ),
                        (
                            "Impact",
                            "Crossing the refresh threshold",
                            HapticFeedback::Impact,
                            I::Zap,
                        ),
                        (
                            "Long press",
                            "Lifting an item to move it",
                            HapticFeedback::LongPress,
                            I::MoveVertical,
                        ),
                    ]
                    .map(|(label, detail, kind, icon)| {
                        div()
                            .id(label)
                            .cursor_pointer()
                            .mb(px(10.))
                            .rounded(px(14.))
                            .bg(t.surface)
                            .border_1()
                            .border_color(t.border)
                            .child(
                                grouped_row(label)
                                    .description(detail)
                                    .icon(icon)
                                    .accessory(Icon::new(I::Vibrate)),
                            )
                            .on_click(cx.listener(move |a, _, w, cx| {
                                w.haptic_feedback(kind);
                                a.mobile.result = format!("{label} requested");
                                a.log_event("Haptics", label, cx);
                            }))
                    }),
                )
                .child(
                    div()
                        .text_center()
                        .text_color(t.muted_foreground)
                        .py(px(12.))
                        .child(app.mobile.result.clone()),
                ),
        )
}
pub(super) fn render(sample: Sample, app: &PlaygroundApp, cx: &Cx) -> AnyElement {
    let p = &app.mobile.patterns;
    match sample {
        Sample::Editing => editing(p, cx).into_any_element(),
        Sample::Scaffold | Sample::Collapse | Sample::Loading => notes(p, sample, cx),
        Sample::Split | Sample::Tabs => browse(p, sample == Sample::Split, cx).into_any_element(),
        Sample::Multiple => multiple(p, cx).into_any_element(),
        Sample::Gallery => gallery(p, cx),
        Sample::Feedback => feedback(app, cx).into_any_element(),
        _ => unreachable!("control sample"),
    }
}
