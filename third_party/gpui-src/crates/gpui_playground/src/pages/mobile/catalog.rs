use gpui::icons::LucideIcon;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sample {
    #[default]
    Refresh,
    Sheet,
    Swipe,
    Navigation,
    Keyboard,
    Hold,
    Grouped,
    Actions,
    Search,
    Wheel,
    Zoom,
    Reorder,
    Pager,
    Floating,
    Snack,
    Editing,
    Scaffold,
    Split,
    Tabs,
    Accessory,
    Collapse,
    Gallery,
    Multiple,
    Loading,
    Feedback,
}

pub(super) struct Example {
    pub sample: Sample,
    pub icon: LucideIcon,
    pub name: &'static str,
    pub guide: &'static str,
    pub code: &'static str,
}

pub(super) const PATTERNS: usize = Sample::Editing as usize;

pub(super) const EXAMPLES: &[Example] = &[
    Example {
        sample: Sample::Refresh,
        icon: LucideIcon::RefreshCw,
        name: "Pull to refresh",
        guide: "Pull down at the top of the feed, then release. A new build arrives after one second.",
        code: r#"pull_to_refresh("feed", self.refreshing, cx.listener(|app, _, _, cx| app.refresh(cx)))
    .size_full().child(list)"#,
    },
    Example {
        sample: Sample::Sheet,
        icon: LucideIcon::PanelBottom,
        name: "Bottom sheet",
        guide: "Open the sheet, then drag the handle up to expand. Scroll the contents or drag down to dismiss.",
        code: r#"bottom_sheet("details", self.open, on_dismiss)
    .title("Build details").snap_points([0.45, 0.72, 1.0]).child(content)"#,
    },
    Example {
        sample: Sample::Swipe,
        icon: LucideIcon::Inbox,
        name: "Swipe actions",
        guide: "Swipe a row in either direction. Open another row to close the first. Try enabling full swipe.",
        code: r#"swipe_actions("inbox-row").group(&self.group)
    .leading(pin).trailing(archive).full_swipe(self.full_swipe).child(row)"#,
    },
    Example {
        sample: Sample::Navigation,
        icon: LucideIcon::SquareStack,
        name: "Navigation stack",
        guide: "Open a folder. Drag from the left edge, then release to go back or slide back to cancel.",
        code: r#"navigation_stack("folders", self.depth, on_change)
    .child(root).child(folder).child(details)"#,
    },
    Example {
        sample: Sample::Keyboard,
        icon: LucideIcon::Keyboard,
        name: "Keyboard avoidance",
        guide: "Focus a field near the bottom, then show the simulated keyboard. Type using your computer keyboard.",
        code: r#"keyboard_avoiding_view("account")
    .field(&name_focus, name_input).field(&email_focus, email_input)"#,
    },
    Example {
        sample: Sample::Hold,
        icon: LucideIcon::Hand,
        name: "Long press menu",
        guide: "Hold a file or right-click it to open its menu. Select a command or tap outside to dismiss.",
        code: r#"long_press_menu("file", row)
    .entry(MenuEntry::item_with_icon("Bookmark", LucideIcon::Bookmark, on_bookmark))"#,
    },
    Example {
        sample: Sample::Grouped,
        icon: LucideIcon::LayoutList,
        name: "Grouped list",
        guide: "Change a setting. The trailing switch and the description can update independently.",
        code: r#"grouped_list().title("Notifications")
    .child(grouped_row("Build alerts").icon(LucideIcon::Bell).accessory(toggle))"#,
    },
    Example {
        sample: Sample::Actions,
        icon: LucideIcon::ListChecks,
        name: "Action sheet",
        guide: "Open the menu and choose a command. Use Cancel, the backdrop or a downward drag to close it.",
        code: r#"action_sheet("commands", self.open, on_dismiss)
    .title("Release notes").action(share).action(remove.destructive())"#,
    },
    Example {
        sample: Sample::Search,
        icon: LucideIcon::ListFilter,
        name: "Searchable picker",
        guide: "Filter 1,000 stations by name or number, then select one. Clear the query to return to the full list.",
        code: r#"searchable_picker("station", stations, self.selected,
    cx.listener(|app, index, _, cx| app.choose(*index, cx)))"#,
    },
    Example {
        sample: Sample::Wheel,
        icon: LucideIcon::Timer,
        name: "Wheel picker",
        guide: "Drag or flick the wheel, tap a value, or use the mouse wheel. The chosen interval snaps to the center.",
        code: r#"wheel_picker("interval", intervals, self.index, on_change)"#,
    },
    Example {
        sample: Sample::Zoom,
        icon: LucideIcon::Scan,
        name: "Zoomable view",
        guide: "Double-tap a detail or use the zoom buttons, then drag to explore. A supported trackpad can pinch.",
        code: r#"zoomable_view("photo").max_zoom(4.0).controls(true)
    .child(img(source).size_full())"#,
    },
    Example {
        sample: Sample::Reorder,
        icon: LucideIcon::ListOrdered,
        name: "Reorderable list",
        guide: "Hold a step to lift it. Drag near the top or bottom edge to scroll through the list.",
        code: r#"reorderable_list("steps", px(56.), cx.listener(|app, &(from, to), _, cx| {
    let row = app.rows.remove(from);
    app.rows.insert(to, row);
    cx.notify();
})).auto_scroll(&scroll).children(rows)"#,
    },
    Example {
        sample: Sample::Pager,
        icon: LucideIcon::GalleryHorizontal,
        name: "Swipe pager",
        guide: "Swipe left or right to change cards. Use the dots to jump to a specific page.",
        code: r#"swipe_pager("tour", self.page, on_change)
    .child(welcome).child(sync).child(ready)"#,
    },
    Example {
        sample: Sample::Floating,
        icon: LucideIcon::CirclePlus,
        name: "Floating action",
        guide: "Tap + to see creation shortcuts. Choose one to add an item, or tap outside to close.",
        code: r#"floating_action_button("create", new_file)
    .action(new_folder).action(new_note)"#,
    },
    Example {
        sample: Sample::Snack,
        icon: LucideIcon::MessageSquare,
        name: "Snackbar",
        guide: "Archive the message, then try Undo before the notification expires after five seconds.",
        code: r#"snackbar("notice", ToastItem::new(id, "Archived").success().action("Undo", undo), on_dismiss)
    .duration(Duration::from_secs(5))"#,
    },
    Example {
        sample: Sample::Editing,
        icon: LucideIcon::TextCursorInput,
        name: "Text selection",
        guide: "Hold or double-tap a word. Drag a handle, copy a passage or edit the note.",
        code: r#"// Reuse the editor and its existing IME, clipboard and undo support.
text_box(&self.note).w_full()
// Read-only text has the same touch handles.
selectable_text(&self.article)"#,
    },
    Example {
        sample: Sample::Scaffold,
        icon: LucideIcon::PanelsTopLeft,
        name: "Screen layout",
        guide: "Scroll the reading list. The title and the bottom action stay in place.",
        code: r#"mobile_scaffold("reading")
    .top_bar(title)
    .bottom_bar(actions)
    .child(scrollable_body)"#,
    },
    Example {
        sample: Sample::Split,
        icon: LucideIcon::PanelLeft,
        name: "Adaptive split",
        guide: "Open a note, then rotate the preview or switch to a tablet to see both panes.",
        code: r#"adaptive_split_view("notes", list, detail, self.selected.is_some(), on_back)
    .breakpoint(px(460.))"#,
    },
    Example {
        sample: Sample::Tabs,
        icon: LucideIcon::PanelBottom,
        name: "Bottom navigation",
        guide: "Switch tabs and open a note. Each tab remembers where you left it.",
        code: r#"bottom_navigation("library", self.tab, change_tab)
    .tab("Notes", LucideIcon::Notebook, 0)
    .tab("Shared", LucideIcon::Mail, 3)"#,
    },
    Example {
        sample: Sample::Accessory,
        icon: LucideIcon::Keyboard,
        name: "Keyboard accessory",
        guide: "Use the arrows above the keyboard to move between fields. Tap Done to dismiss.",
        code: r#"keyboard_accessory("form-tools")
    .field(&self.name.focus_handle(cx))
    .field(&self.email.focus_handle(cx))"#,
    },
    Example {
        sample: Sample::Collapse,
        icon: LucideIcon::ChevronsUp,
        name: "Collapsing header",
        guide: "Scroll the notes to collapse the title. Pull back down to expand it again.",
        code: r#"collapsible_header("notes", "Field notes")
    .actions(search_button)
    .children(rows)"#,
    },
    Example {
        sample: Sample::Gallery,
        icon: LucideIcon::Images,
        name: "Gallery",
        guide: "Swipe between prints. Double-tap to zoom, drag to pan, or pull down at normal size to close.",
        code: r#"swipeable_gallery("prints", self.index, change_page, close)
    .children(images)"#,
    },
    Example {
        sample: Sample::Multiple,
        icon: LucideIcon::ListChecks,
        name: "Selection mode",
        guide: "Hold a row to select it, then tap more rows. Use the toolbar to star them together.",
        code: r#"selection_mode("batch", selected.len(), cancel)
    .action(star_selected)
// For each item in the list
selection_row(id, active, checked, row, toggle, open)"#,
    },
    Example {
        sample: Sample::Loading,
        icon: LucideIcon::LoaderCircle,
        name: "Loading skeleton",
        guide: "Reload the reading list. Each placeholder reserves the space of the finished item.",
        code: r#"// Shared GPUI skeletons also respect reduced motion.
Skeleton::circle(px(40.))
Skeleton::line(px(14.)).w_full()"#,
    },
    Example {
        sample: Sample::Feedback,
        icon: LucideIcon::Vibrate,
        name: "Haptic feedback",
        guide: "Try each cue. The preview shows the requested event. Supported phones also give tactile feedback.",
        code: r#"window.haptic_feedback(gpui::HapticFeedback::Selection)"#,
    },
];
