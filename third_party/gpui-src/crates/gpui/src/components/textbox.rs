//! Multi-line [`TextBox`] / [`TextArea`] and adjustable-height [`AutoGrowInput`] with full
//! multi-line editing, IME support, line & document navigation, multi-line mouse selection,
//! clipboard, undo/redo, vertical scrolling, and character/line counter footer.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::{
    AnyElement, App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    GlobalElementId, InspectorElementId, IntoElement, KeyBinding, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, Render, RenderOnce,
    ScrollEvent, SharedString, Style, StyleRefinement, Styled, TextAlign, TextRun, TextStyle,
    UTF16Selection, UnderlineStyle, Window, WrappedLine, div, fill, point, prelude::*, px,
    relative, size,
};

use super::cursor_blink::{CursorBlink, is_mounted_and_focused};
use super::input::{clamp_char_boundary, is_word_char};
use super::layout::focus_ring_shadow;
use super::theme::{ActiveTheme, ComponentSize};

/// Keyboard actions recognized by [`TextBoxState`] and [`AutoGrowInputState`].
#[allow(missing_docs)]
pub mod textbox_actions {
    use crate::actions;

    actions!(
        gpui_textbox,
        [
            Backspace,
            Delete,
            DeleteWordLeft,
            Left,
            Right,
            Up,
            Down,
            WordLeft,
            WordRight,
            SelectLeft,
            SelectRight,
            SelectUp,
            SelectDown,
            SelectWordLeft,
            SelectWordRight,
            SelectLineStart,
            SelectLineEnd,
            SelectDocStart,
            SelectDocEnd,
            SelectAll,
            LineStart,
            LineEnd,
            DocStart,
            DocEnd,
            Enter,
            Newline,
            Submit,
            Paste,
            Cut,
            Copy,
            Undo,
            Redo,
        ]
    );
}
use textbox_actions::*;

/// Registers cross-platform keybindings for [`TextBoxState`] and [`AutoGrowInputState`] under `"GpuiTextBox"`.
pub fn bind_textbox_keys(cx: &mut App) {
    let ctx = Some("GpuiTextBox");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new("alt-backspace", DeleteWordLeft, ctx),
        KeyBinding::new("ctrl-backspace", DeleteWordLeft, ctx),
        KeyBinding::new("left", Left, ctx),
        KeyBinding::new("right", Right, ctx),
        KeyBinding::new("up", Up, ctx),
        KeyBinding::new("down", Down, ctx),
        KeyBinding::new("alt-left", WordLeft, ctx),
        KeyBinding::new("alt-right", WordRight, ctx),
        KeyBinding::new("ctrl-left", WordLeft, ctx),
        KeyBinding::new("ctrl-right", WordRight, ctx),
        KeyBinding::new("shift-left", SelectLeft, ctx),
        KeyBinding::new("shift-right", SelectRight, ctx),
        KeyBinding::new("shift-up", SelectUp, ctx),
        KeyBinding::new("shift-down", SelectDown, ctx),
        KeyBinding::new("alt-shift-left", SelectWordLeft, ctx),
        KeyBinding::new("alt-shift-right", SelectWordRight, ctx),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, ctx),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, ctx),
        KeyBinding::new("shift-home", SelectLineStart, ctx),
        KeyBinding::new("shift-end", SelectLineEnd, ctx),
        KeyBinding::new("cmd-shift-left", SelectLineStart, ctx),
        KeyBinding::new("cmd-shift-right", SelectLineEnd, ctx),
        KeyBinding::new("cmd-shift-up", SelectDocStart, ctx),
        KeyBinding::new("cmd-shift-down", SelectDocEnd, ctx),
        KeyBinding::new("ctrl-shift-home", SelectDocStart, ctx),
        KeyBinding::new("ctrl-shift-end", SelectDocEnd, ctx),
        KeyBinding::new("home", LineStart, ctx),
        KeyBinding::new("end", LineEnd, ctx),
        KeyBinding::new("cmd-left", LineStart, ctx),
        KeyBinding::new("cmd-right", LineEnd, ctx),
        KeyBinding::new("cmd-up", DocStart, ctx),
        KeyBinding::new("cmd-down", DocEnd, ctx),
        KeyBinding::new("ctrl-home", DocStart, ctx),
        KeyBinding::new("ctrl-end", DocEnd, ctx),
        KeyBinding::new("enter", Enter, ctx),
        KeyBinding::new("shift-enter", Newline, ctx),
        KeyBinding::new("cmd-enter", Submit, ctx),
        KeyBinding::new("ctrl-enter", Submit, ctx),
        KeyBinding::new("cmd-a", SelectAll, ctx),
        KeyBinding::new("ctrl-a", SelectAll, ctx),
        KeyBinding::new("cmd-c", Copy, ctx),
        KeyBinding::new("ctrl-c", Copy, ctx),
        KeyBinding::new("cmd-x", Cut, ctx),
        KeyBinding::new("ctrl-x", Cut, ctx),
        KeyBinding::new("cmd-v", Paste, ctx),
        KeyBinding::new("ctrl-v", Paste, ctx),
        KeyBinding::new("cmd-z", Undo, ctx),
        KeyBinding::new("ctrl-z", Undo, ctx),
        KeyBinding::new("cmd-shift-z", Redo, ctx),
        KeyBinding::new("ctrl-shift-z", Redo, ctx),
        KeyBinding::new("ctrl-y", Redo, ctx),
    ]);
}

/// Events emitted by [`TextBoxState`] and [`AutoGrowInputState`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextBoxEvent {
    /// Emitted whenever the text changes.
    Change(SharedString),
    /// Emitted on `Cmd+Enter` / `Ctrl+Enter`, or on plain `Enter` when
    /// `submit_on_enter(true)` is enabled.
    Submit(SharedString),
    /// Emitted on focus.
    Focus,
    /// Emitted on blur.
    Blur,
}

/// Alias for [`TextBoxEvent`] emitted by [`AutoGrowInputState`].
pub type AutoGrowInputEvent = TextBoxEvent;

/// Returns `(font_size, line_height, px_x, py_y)` for a given [`ComponentSize`].
///
/// At 1 row plus the 2px vertical border, the total outer height matches
/// [`ComponentSize::height`] to the pixel so a single-line [`AutoGrowInput`]
/// aligns seamlessly with [`super::Input`] and [`super::Button`].
fn textbox_metrics(size: ComponentSize) -> (Pixels, Pixels, Pixels, Pixels) {
    match size {
        ComponentSize::Xs => (px(12.), px(16.), px(8.), px(4.)),
        ComponentSize::Sm => (px(13.), px(18.), px(10.), px(6.)),
        ComponentSize::Md => (px(14.), px(20.), px(12.), px(8.)),
        ComponentSize::Lg => (px(15.), px(22.), px(16.), px(10.)),
        ComponentSize::Xl => (px(16.), px(24.), px(20.), px(12.)),
    }
}

trait TextBoxBacking: EntityInputHandler + EventEmitter<TextBoxEvent> + 'static {
    fn textbox(&self) -> &TextBoxState;
    fn textbox_mut(&mut self) -> &mut TextBoxState;
}

#[derive(Clone)]
struct UndoEntry {
    content: String,
    selected_range: Range<usize>,
    selection_reversed: bool,
}

struct ShapedParagraph {
    byte_range: Range<usize>,
    wrapped: WrappedLine,
    first_visual_row: usize,
    visual_row_count: usize,
}

#[derive(Clone, Debug)]
struct VisualRow {
    paragraph_ix: usize,
    byte_range: Range<usize>,
    local_range: Range<usize>,
    start_x: Pixels,
    end_x: Pixels,
    ends_at_soft_wrap: bool,
}

fn line_ranges_of(content: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for (idx, ch) in content.char_indices() {
        if ch == '\n' {
            ranges.push(start..idx);
            start = idx + 1;
        }
    }
    ranges.push(start..content.len());
    ranges
}

/// Leaves 2px at the right edge of the text viewport so a 1.5px caret at a wrap boundary stays visible.
fn wrap_width_for_viewport(width: Pixels) -> Pixels {
    (width - px(2.)).max(px(1.))
}

fn visual_row_index_in(rows: &[VisualRow], offset: usize, affinity_upstream: bool) -> usize {
    if rows.is_empty() {
        return 0;
    }
    for (ix, vr) in rows.iter().enumerate() {
        if offset < vr.byte_range.start {
            return ix.saturating_sub(1);
        }
        if offset < vr.byte_range.end {
            return ix;
        }
        if offset == vr.byte_range.end && (!vr.ends_at_soft_wrap || affinity_upstream) {
            return ix;
        }
    }
    rows.len().saturating_sub(1)
}

fn shape_paragraphs(
    content: &str,
    ranges: &[Range<usize>],
    marked_range: Option<&Range<usize>>,
    style: &TextStyle,
    font_size: Pixels,
    wrap_width: Option<Pixels>,
    window: &Window,
) -> (Vec<ShapedParagraph>, Vec<VisualRow>) {
    let mut paragraphs = Vec::with_capacity(ranges.len());
    let mut visual_rows = Vec::with_capacity(ranges.len());

    for range in ranges {
        let slice = &content[range.clone()];
        let text = SharedString::from(slice.to_owned());
        let base_run = TextRun {
            len: text.len(),
            font: style.font(),
            color: style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if let Some(marked) = marked_range {
            let overlap_start = marked.start.max(range.start);
            let overlap_end = marked.end.min(range.end);
            if overlap_start < overlap_end {
                let s = overlap_start - range.start;
                let e = overlap_end - range.start;
                vec![
                    TextRun {
                        len: s,
                        ..base_run.clone()
                    },
                    TextRun {
                        len: e - s,
                        underline: Some(UnderlineStyle {
                            color: Some(style.color),
                            thickness: px(1.),
                            wavy: false,
                        }),
                        ..base_run.clone()
                    },
                    TextRun {
                        len: text.len().saturating_sub(e),
                        ..base_run
                    },
                ]
                .into_iter()
                .filter(|r| r.len > 0)
                .collect()
            } else if text.is_empty() {
                Vec::new()
            } else {
                vec![base_run]
            }
        } else if text.is_empty() {
            Vec::new()
        } else {
            vec![base_run]
        };

        let wrapped = window
            .text_system()
            .shape_text(text, font_size, &runs, wrap_width, None)
            .ok()
            .and_then(|mut lines| lines.drain(..).next())
            .unwrap_or_default();

        let paragraph_ix = paragraphs.len();
        let first_visual_row = visual_rows.len();
        let unwrapped = &wrapped.unwrapped_layout;
        let line_len = range.end - range.start;
        let mut local_start = 0usize;
        let mut start_x = px(0.);

        for boundary in wrapped.wrap_boundaries() {
            let Some(glyph) = unwrapped
                .runs
                .get(boundary.run_ix)
                .and_then(|r| r.glyphs.get(boundary.glyph_ix))
            else {
                continue;
            };
            let local_end = glyph.index.min(line_len).max(local_start);
            let end_x = glyph.position.x.max(start_x);
            visual_rows.push(VisualRow {
                paragraph_ix,
                byte_range: (range.start + local_start)..(range.start + local_end),
                local_range: local_start..local_end,
                start_x,
                end_x,
                ends_at_soft_wrap: true,
            });
            local_start = local_end;
            start_x = end_x;
        }

        visual_rows.push(VisualRow {
            paragraph_ix,
            byte_range: (range.start + local_start)..range.end,
            local_range: local_start..line_len,
            start_x,
            end_x: unwrapped.width.max(start_x),
            ends_at_soft_wrap: false,
        });

        let visual_row_count = visual_rows.len() - first_visual_row;
        paragraphs.push(ShapedParagraph {
            byte_range: range.clone(),
            wrapped,
            first_visual_row,
            visual_row_count,
        });
    }

    (paragraphs, visual_rows)
}

/// Alias for [`TextBoxState`].
pub type TextAreaState = TextBoxState;

/// Entity state backing a multi-line [`TextBox`] / [`TextArea`].
pub struct TextBoxState {
    focus_handle: FocusHandle,
    content: String,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    cursor_affinity_upstream: bool,
    marked_range: Option<Range<usize>>,
    preferred_x: Option<Pixels>,
    last_paragraphs: Vec<ShapedParagraph>,
    last_visual_rows: Vec<VisualRow>,
    content_generation: u64,
    last_layout_generation: u64,
    last_bounds: Option<Bounds<Pixels>>,
    last_line_height: Pixels,
    scroll_x: Pixels,
    scroll_y: Pixels,
    /// Last `(cursor_offset, content_generation, cursor_affinity_upstream)` for which scroll
    /// auto-followed the caret, allowing manual mouse-wheel and scrollbar dragging without
    /// snapping back.
    last_cursor_scroll_sync: Option<(usize, u64, bool)>,
    /// The scroll position and its largest value, for the window's scroll
    /// routing (`custom_scroll`), which asks between frames.
    scroll_extent: std::rc::Rc<std::cell::Cell<(Pixels, Pixels)>>,
    scrollbar_state: std::rc::Rc<std::cell::RefCell<crate::OverlayScrollbarState>>,
    touch: super::touch_text::Selection,
    is_selecting: bool,
    rows: usize,
    max_rows: Option<usize>,
    soft_wrap: bool,
    submit_on_enter: bool,
    size: ComponentSize,
    disabled: bool,
    read_only: bool,
    invalid: bool,
    max_length: Option<usize>,
    show_counter: bool,
    undo_stack: Vec<UndoEntry>,
    redo_stack: Vec<UndoEntry>,
    was_focused: bool,
    blink: CursorBlink,
    frame_style: StyleRefinement,
}

impl EventEmitter<TextBoxEvent> for TextBoxState {}

impl Focusable for TextBoxState {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextBoxBacking for TextBoxState {
    fn textbox(&self) -> &TextBoxState {
        self
    }

    fn textbox_mut(&mut self) -> &mut TextBoxState {
        self
    }
}

impl TextBoxState {
    fn new_with_focus(focus_handle: FocusHandle) -> Self {
        let (_, line_height, _, _) = textbox_metrics(ComponentSize::Md);
        Self {
            focus_handle,
            content: String::new(),
            placeholder: SharedString::new_static(""),
            selected_range: 0..0,
            selection_reversed: false,
            cursor_affinity_upstream: false,
            marked_range: None,
            preferred_x: None,
            last_paragraphs: Vec::new(),
            last_visual_rows: Vec::new(),
            content_generation: 1,
            last_layout_generation: 0,
            last_bounds: None,
            last_line_height: line_height,
            scroll_x: px(0.),
            scroll_y: px(0.),
            last_cursor_scroll_sync: None,
            scroll_extent: Default::default(),
            scrollbar_state: std::rc::Rc::new(std::cell::RefCell::new(
                crate::OverlayScrollbarState::default(),
            )),
            touch: Default::default(),
            is_selecting: false,
            rows: 4,
            max_rows: None,
            soft_wrap: true,
            submit_on_enter: false,
            size: ComponentSize::Md,
            disabled: false,
            read_only: false,
            invalid: false,
            max_length: None,
            show_counter: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            was_focused: false,
            blink: CursorBlink::new(),
            frame_style: StyleRefinement::default(),
        }
    }

    /// Creates a new empty multi-line [`TextBoxState`] defaulting to 4 visible rows.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self::new_with_focus(cx.focus_handle())
    }

    fn should_blink_cursor(&self, window: &Window) -> bool {
        !self.disabled
            && self.focus_handle.is_focused(window)
            && window.is_window_active()
            && self.selected_range.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn blink(&self) -> &CursorBlink {
        &self.blink
    }

    #[cfg(test)]
    pub(crate) fn last_bounds(&self) -> Option<Bounds<Pixels>> {
        self.last_bounds
    }

    #[cfg(test)]
    pub(crate) fn scroll_extent_value(&self) -> (Pixels, Pixels) {
        self.scroll_extent.get()
    }

    #[cfg(test)]
    pub(crate) fn scroll_x_value(&self) -> Pixels {
        self.scroll_x
    }

    /// Sets initial text content.
    pub fn default_value(mut self, value: impl Into<String>) -> Self {
        self.content = value.into();
        let len = self.content.len();
        self.selected_range = len..len;
        self.content_generation = self.content_generation.wrapping_add(1);
        self
    }

    /// Sets placeholder text.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Sets the number of visible text rows (minimum 1).
    ///
    /// When [`Self::max_rows`] / [`Self::auto_grow`] is configured, this acts as the
    /// minimum number of visible rows.
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows.max(1);
        if let Some(max) = self.max_rows {
            self.max_rows = Some(max.max(self.rows));
        }
        self
    }

    /// Enables auto-growing height between `min_rows` and `max_rows` (inclusive).
    ///
    /// Height expands line-by-line as linebreaks are inserted until `max_rows` is reached,
    /// then switches to vertical scrolling with an overlay scrollbar.
    pub fn auto_grow(mut self, min_rows: usize, max_rows: usize) -> Self {
        self.rows = min_rows.max(1);
        self.max_rows = Some(max_rows.max(self.rows));
        self
    }

    /// Sets an optional maximum number of visible rows for auto-growing height.
    ///
    /// Pass `None` to keep a fixed height equal to `rows`.
    pub fn max_rows(mut self, max_rows: Option<usize>) -> Self {
        self.max_rows = max_rows.map(|m| m.max(self.rows));
        self
    }

    /// Enables or disables soft word-wrapping at the input's width (default `true`).
    ///
    /// When enabled, long lines wrap visually onto multiple rows instead of scrolling
    /// horizontally, and auto-grow inputs expand height by visual wrapped rows up to
    /// `max_rows`. Pass `false` for horizontal-scrolling unwrapped text (e.g. code).
    pub fn soft_wrap(mut self, enabled: bool) -> Self {
        self.soft_wrap = enabled;
        self.content_generation = self.content_generation.wrapping_add(1);
        self
    }

    /// Configures whether pressing plain `Enter` emits [`TextBoxEvent::Submit`] instead of
    /// inserting a linebreak (`Shift+Enter` always inserts a linebreak).
    pub fn submit_on_enter(mut self, enabled: bool) -> Self {
        self.submit_on_enter = enabled;
        self
    }

    /// Sets typography and padding scale (default [`ComponentSize::Md`]).
    pub fn size(mut self, size: ComponentSize) -> Self {
        self.size = size;
        self.last_line_height = textbox_metrics(size).1;
        self
    }

    /// Disables interaction.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Allows selection/copying without allowing edits.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Highlights the border with destructive error styling.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Sets an optional maximum Unicode character count.
    pub fn max_length(mut self, max_length: usize) -> Self {
        self.max_length = Some(max_length);
        self
    }

    /// Displays a character/line counter in the bottom bar.
    pub fn show_counter(mut self, show: bool) -> Self {
        self.show_counter = show;
        self
    }

    /// Returns the full multi-line text content.
    pub fn value(&self) -> &str {
        &self.content
    }

    /// Returns the current selection byte range within [`Self::value`].
    pub fn selected_range(&self) -> Range<usize> {
        self.selected_range.clone()
    }

    /// Returns the number of hard (`\n`-delimited) lines in the current text.
    pub fn line_count(&self) -> usize {
        self.content.split('\n').count()
    }

    fn has_fresh_layout(&self) -> bool {
        !self.last_visual_rows.is_empty() && self.last_layout_generation == self.content_generation
    }

    /// Returns the number of visual display rows after soft-wrapping at the current width.
    ///
    /// When soft-wrapping is disabled (or before the first layout pass), this equals
    /// [`Self::line_count`].
    pub fn visual_line_count(&self) -> usize {
        if self.soft_wrap && self.has_fresh_layout() {
            self.last_visual_rows.len()
        } else {
            self.line_count()
        }
    }

    /// Returns the number of visible rows currently rendered.
    ///
    /// Equal to `rows` in fixed-height mode, or `visual_line_count().clamp(min_rows, max_rows)`
    /// in auto-grow mode.
    pub fn effective_rows(&self) -> usize {
        match self.max_rows {
            Some(max) => self.visual_line_count().clamp(self.rows, max.max(self.rows)),
            None => self.rows,
        }
    }

    /// Returns whether soft word-wrapping is enabled.
    pub fn is_soft_wrap(&self) -> bool {
        self.soft_wrap
    }

    /// Returns the configured minimum (or fixed) visible row count.
    pub fn min_rows(&self) -> usize {
        self.rows
    }

    /// Returns the configured maximum visible row count when auto-grow is active.
    pub fn max_rows_limit(&self) -> Option<usize> {
        self.max_rows
    }

    /// Returns whether plain `Enter` submits instead of inserting a linebreak.
    pub fn is_submit_on_enter(&self) -> bool {
        self.submit_on_enter
    }

    fn set_value_in<S: TextBoxBacking>(
        &mut self,
        value: impl Into<String>,
        emit: bool,
        cx: &mut Context<S>,
    ) {
        let mut next = value.into();
        if let Some(max) = self.max_length {
            next = next.chars().take(max).collect();
        }
        self.content = next;
        self.touch = Default::default();
        self.content_generation = self.content_generation.wrapping_add(1);
        let len = self.content.len();
        self.selected_range = len..len;
        self.selection_reversed = false;
        self.cursor_affinity_upstream = false;
        self.marked_range = None;
        self.preferred_x = None;
        self.scroll_x = px(0.);
        self.scroll_y = px(0.);
        self.last_cursor_scroll_sync = None;
        self.blink.reset(cx);
        if emit {
            cx.emit(TextBoxEvent::Change(SharedString::from(
                self.content.clone(),
            )));
        }
        cx.notify();
    }

    /// Programmatically sets the text value and emits [`TextBoxEvent::Change`].
    pub fn set_value(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        self.set_value_in(value, true, cx);
    }

    /// Programmatically sets the text value WITHOUT emitting [`TextBoxEvent::Change`].
    pub fn set_value_silent(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        self.set_value_in(value, false, cx);
    }

    /// Clears all text and emits [`TextBoxEvent::Change`].
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.set_value(String::new(), cx);
    }

    /// Updates the disabled state dynamically.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.disabled = disabled;
        if disabled {
            self.blink.stop();
            self.is_selecting = false;
            if !self.selected_range.is_empty() {
                let cursor = self.cursor_offset();
                self.selected_range = cursor..cursor;
                self.selection_reversed = false;
                self.cursor_affinity_upstream = false;
                self.preferred_x = None;
            }
        }
        cx.notify();
    }

    /// Updates the invalid error state dynamically.
    pub fn set_invalid(&mut self, invalid: bool, cx: &mut Context<Self>) {
        self.invalid = invalid;
        cx.notify();
    }

    /// Updates the read-only state dynamically.
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        self.read_only = read_only;
        cx.notify();
    }

    fn set_soft_wrap_in<S: TextBoxBacking>(&mut self, enabled: bool, cx: &mut Context<S>) {
        if self.soft_wrap != enabled {
            self.soft_wrap = enabled;
            self.content_generation = self.content_generation.wrapping_add(1);
            self.cursor_affinity_upstream = false;
            self.preferred_x = None;
            if enabled {
                self.scroll_x = px(0.);
            }
            cx.notify();
        }
    }

    /// Updates soft word-wrapping dynamically.
    pub fn set_soft_wrap(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.set_soft_wrap_in(enabled, cx);
    }

    fn can_edit(&self) -> bool {
        !self.disabled && !self.read_only
    }

    fn push_undo(&mut self) {
        self.undo_stack.push(UndoEntry {
            content: self.content.clone(),
            selected_range: self.selected_range.clone(),
            selection_reversed: self.selection_reversed,
        });
        if self.undo_stack.len() > 200 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn line_ranges(&self) -> Vec<Range<usize>> {
        line_ranges_of(&self.content)
    }

    fn line_index_for_offset(&self, offset: usize) -> usize {
        self.content[..offset.min(self.content.len())]
            .bytes()
            .filter(|&b| b == b'\n')
            .count()
    }

    fn visual_x_for_offset(&self, vr_ix: usize, offset: usize) -> Pixels {
        let Some(vr) = self.last_visual_rows.get(vr_ix) else {
            return px(0.);
        };
        let Some(para) = self.last_paragraphs.get(vr.paragraph_ix) else {
            return px(0.);
        };
        let local = offset
            .clamp(vr.byte_range.start, vr.byte_range.end)
            .saturating_sub(para.byte_range.start);
        (para.wrapped.unwrapped_layout.x_for_index(local) - vr.start_x).max(px(0.))
    }

    fn offset_in_visual_row_for_x(&self, vr_ix: usize, local_x: Pixels) -> (usize, bool) {
        let Some(vr) = self.last_visual_rows.get(vr_ix) else {
            return (0, false);
        };
        let Some(para) = self.last_paragraphs.get(vr.paragraph_ix) else {
            return (vr.byte_range.start, false);
        };
        let target_x = vr.start_x + local_x.max(px(0.));
        if target_x >= vr.end_x {
            return (vr.byte_range.end, vr.ends_at_soft_wrap);
        }
        let local_idx = para
            .wrapped
            .unwrapped_layout
            .closest_index_for_x(target_x)
            .clamp(vr.local_range.start, vr.local_range.end);
        let offset = (para.byte_range.start + local_idx).min(vr.byte_range.end);
        let upstream =
            vr.ends_at_soft_wrap && offset == vr.byte_range.end && offset > vr.byte_range.start;
        (offset, upstream)
    }

    fn move_to_with_affinity<S: TextBoxBacking>(
        &mut self,
        offset: usize,
        reset_x: bool,
        affinity_upstream: bool,
        window: &Window,
        cx: &mut Context<S>,
    ) {
        let offset = clamp_char_boundary(&self.content, offset);
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.cursor_affinity_upstream = affinity_upstream;
        if reset_x {
            self.preferred_x = None;
        }
        self.blink.reset(cx);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn move_to<S: TextBoxBacking>(
        &mut self,
        offset: usize,
        reset_x: bool,
        window: &Window,
        cx: &mut Context<S>,
    ) {
        self.move_to_with_affinity(offset, reset_x, false, window, cx);
    }

    fn select_to_with_affinity<S: TextBoxBacking>(
        &mut self,
        offset: usize,
        reset_x: bool,
        affinity_upstream: bool,
        window: &Window,
        cx: &mut Context<S>,
    ) {
        let offset = clamp_char_boundary(&self.content, offset);
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        } else if self.selected_range.is_empty() {
            self.selection_reversed = false;
        }
        self.cursor_affinity_upstream = affinity_upstream;
        if reset_x {
            self.preferred_x = None;
        }
        self.blink.reset(cx);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_to<S: TextBoxBacking>(
        &mut self,
        offset: usize,
        reset_x: bool,
        window: &Window,
        cx: &mut Context<S>,
    ) {
        self.select_to_with_affinity(offset, reset_x, false, window, cx);
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    fn previous_word_boundary(&self, offset: usize) -> usize {
        let slice = &self.content[..offset.min(self.content.len())];
        let mut iter = slice.char_indices().rev().peekable();
        while let Some(&(_, ch)) = iter.peek() {
            if !is_word_char(ch) {
                iter.next();
            } else {
                break;
            }
        }
        for (idx, ch) in iter {
            if !is_word_char(ch) {
                return idx + ch.len_utf8();
            }
        }
        0
    }

    fn next_word_boundary(&self, offset: usize) -> usize {
        let start = offset.min(self.content.len());
        let slice = &self.content[start..];
        let mut iter = slice.char_indices().peekable();
        while let Some(&(_, ch)) = iter.peek() {
            if !is_word_char(ch) {
                iter.next();
            } else {
                break;
            }
        }
        for (idx, ch) in iter {
            if !is_word_char(ch) {
                return start + idx;
            }
        }
        self.content.len()
    }

    fn vertical_target_from(&mut self, from: usize, delta: isize) -> (usize, bool) {
        // Use shaped visual rows when fresh layout is available so Up/Down step cleanly across
        // soft-wrapped rows as well as hard linebreaks.
        if self.has_fresh_layout() {
            let current_vr = visual_row_index_in(
                &self.last_visual_rows,
                from,
                self.cursor_affinity_upstream,
            );
            let target_vr = (current_vr as isize + delta)
                .clamp(0, self.last_visual_rows.len().saturating_sub(1) as isize)
                as usize;
            if target_vr == current_vr {
                self.preferred_x = None;
                return if delta < 0 {
                    (0, false)
                } else {
                    (self.content.len(), false)
                };
            }
            let x = self
                .preferred_x
                .unwrap_or_else(|| self.visual_x_for_offset(current_vr, from));
            self.preferred_x = Some(x);
            return self.offset_in_visual_row_for_x(target_vr, x);
        }

        let ranges = self.line_ranges();
        let current_line = self.line_index_for_offset(from);
        let target_line = (current_line as isize + delta)
            .clamp(0, ranges.len().saturating_sub(1) as isize) as usize;
        if target_line == current_line {
            self.preferred_x = None;
            return if delta < 0 {
                (0, false)
            } else {
                (self.content.len(), false)
            };
        }

        let col = self.content[ranges[current_line].start..from]
            .chars()
            .count();
        let target_range = &ranges[target_line];
        let offset = self.content[target_range.clone()]
            .char_indices()
            .nth(col)
            .map(|(i, _)| target_range.start + i)
            .unwrap_or(target_range.end);
        (offset, false)
    }

    fn vertical_target(&mut self, delta: isize) -> (usize, bool) {
        let cursor = self.cursor_offset();
        self.vertical_target_from(cursor, delta)
    }

    fn index_for_mouse_position_with_affinity(&self, position: Point<Pixels>) -> (usize, bool) {
        let Some(bounds) = self.last_bounds else {
            return (0, false);
        };
        if self.last_visual_rows.is_empty() {
            return (0, false);
        }
        let rel_y = (position.y - bounds.top() + self.scroll_y).max(px(0.));
        let vr_ix = ((rel_y.0 / self.last_line_height.0.max(1.0)).floor() as usize)
            .min(self.last_visual_rows.len().saturating_sub(1));
        let local_x = (position.x - bounds.left() + self.scroll_x).max(px(0.));
        self.offset_in_visual_row_for_x(vr_ix, local_x)
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        self.index_for_mouse_position_with_affinity(position).0
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn left<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), true, window, cx);
        } else {
            self.move_to(self.selected_range.start, true, window, cx);
        }
    }

    fn right<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), true, window, cx);
        } else {
            self.move_to(self.selected_range.end, true, window, cx);
        }
    }

    fn up<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        let from = if self.selected_range.is_empty() {
            self.cursor_offset()
        } else {
            self.preferred_x = None;
            self.cursor_affinity_upstream = false;
            self.selected_range.start
        };
        let (target, upstream) = self.vertical_target_from(from, -1);
        self.move_to_with_affinity(target, false, upstream, window, cx);
    }

    fn down<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        let from = if self.selected_range.is_empty() {
            self.cursor_offset()
        } else {
            self.preferred_x = None;
            self.cursor_affinity_upstream = false;
            self.selected_range.end
        };
        let (target, upstream) = self.vertical_target_from(from, 1);
        self.move_to_with_affinity(target, false, upstream, window, cx);
    }

    fn word_left<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        let target = self.previous_word_boundary(self.cursor_offset());
        self.move_to(target, true, window, cx);
    }

    fn word_right<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        let target = self.next_word_boundary(self.cursor_offset());
        self.move_to(target, true, window, cx);
    }

    fn select_left<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), true, window, cx);
    }

    fn select_right<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        self.select_to(self.next_boundary(self.cursor_offset()), true, window, cx);
    }

    fn select_up<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        let (target, upstream) = self.vertical_target(-1);
        self.select_to_with_affinity(target, false, upstream, window, cx);
    }

    fn select_down<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        let (target, upstream) = self.vertical_target(1);
        self.select_to_with_affinity(target, false, upstream, window, cx);
    }

    fn select_word_left<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        let target = self.previous_word_boundary(self.cursor_offset());
        self.select_to(target, true, window, cx);
    }

    fn select_word_right<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        let target = self.next_word_boundary(self.cursor_offset());
        self.select_to(target, true, window, cx);
    }

    fn current_line_bounds(&self) -> (usize, usize, bool) {
        let cursor = self.cursor_offset();
        if self.soft_wrap && self.has_fresh_layout() {
            let vr_ix = visual_row_index_in(
                &self.last_visual_rows,
                cursor,
                self.cursor_affinity_upstream,
            );
            let vr = &self.last_visual_rows[vr_ix];
            return (vr.byte_range.start, vr.byte_range.end, vr.ends_at_soft_wrap);
        }
        let line_idx = self.line_index_for_offset(cursor);
        let range = &self.line_ranges()[line_idx];
        (range.start, range.end, false)
    }

    fn select_line_start<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        let (start, _, _) = self.current_line_bounds();
        self.select_to_with_affinity(start, true, false, window, cx);
    }

    fn select_line_end<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        let (_, end, ends_at_soft_wrap) = self.current_line_bounds();
        self.select_to_with_affinity(end, true, ends_at_soft_wrap, window, cx);
    }

    fn select_doc_start<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        self.select_to(0, true, window, cx);
    }

    fn select_doc_end<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        self.select_to(self.content.len(), true, window, cx);
    }

    fn select_all<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        self.move_to(0, true, window, cx);
        self.select_to(self.content.len(), true, window, cx);
    }

    fn line_start<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        let (start, _, _) = self.current_line_bounds();
        self.move_to_with_affinity(start, true, false, window, cx);
    }

    fn line_end<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        let (_, end, ends_at_soft_wrap) = self.current_line_bounds();
        self.move_to_with_affinity(end, true, ends_at_soft_wrap, window, cx);
    }

    fn doc_start<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        self.move_to(0, true, window, cx);
    }

    fn doc_end<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        self.move_to(self.content.len(), true, window, cx);
    }

    fn enter<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        if self.submit_on_enter {
            if self.disabled {
                return;
            }
            cx.emit(TextBoxEvent::Submit(SharedString::from(
                self.content.clone(),
            )));
            return;
        }
        if !self.can_edit() {
            return;
        }
        self.replace_text_in_range_in(None, "\n", window, cx);
    }

    fn newline<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        if !self.can_edit() {
            return;
        }
        self.replace_text_in_range_in(None, "\n", window, cx);
    }

    fn submit<S: TextBoxBacking>(&mut self, _window: &mut Window, cx: &mut Context<S>) {
        if self.disabled {
            return;
        }
        cx.emit(TextBoxEvent::Submit(SharedString::from(
            self.content.clone(),
        )));
    }

    fn backspace<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        if !self.can_edit() {
            return;
        }
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if prev == self.cursor_offset() {
                if self.blink.reset(cx) {
                    cx.notify();
                }
                return;
            }
            self.select_to(prev, true, window, cx);
        }
        self.replace_text_in_range_in(None, "", window, cx);
    }

    fn delete<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        if !self.can_edit() {
            return;
        }
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if next == self.cursor_offset() {
                if self.blink.reset(cx) {
                    cx.notify();
                }
                return;
            }
            self.select_to(next, true, window, cx);
        }
        self.replace_text_in_range_in(None, "", window, cx);
    }

    fn delete_word_left<S: TextBoxBacking>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<S>,
    ) {
        if !self.can_edit() {
            return;
        }
        if self.selected_range.is_empty() {
            let target = self.previous_word_boundary(self.cursor_offset());
            self.select_to(target, true, window, cx);
        }
        self.replace_text_in_range_in(None, "", window, cx);
    }

    fn paste<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        if !self.can_edit() {
            return;
        }
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
            self.replace_text_in_range_in(None, &normalized, window, cx);
        }
    }

    fn copy<S: TextBoxBacking>(&mut self, _window: &mut Window, cx: &mut Context<S>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        if !self.can_edit() {
            return;
        }
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range_in(None, "", window, cx);
        }
    }

    fn undo<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        if !self.can_edit() {
            return;
        }
        if let Some(entry) = self.undo_stack.pop() {
            self.redo_stack.push(UndoEntry {
                content: self.content.clone(),
                selected_range: self.selected_range.clone(),
                selection_reversed: self.selection_reversed,
            });
            self.content = entry.content;
            self.content_generation = self.content_generation.wrapping_add(1);
            self.selected_range = entry.selected_range;
            self.selection_reversed = entry.selection_reversed;
            self.cursor_affinity_upstream = false;
            self.marked_range = None;
            self.blink.reset(cx);
            window.notify_text_input_changed(&self.focus_handle);
            cx.emit(TextBoxEvent::Change(SharedString::from(
                self.content.clone(),
            )));
            cx.notify();
        }
    }

    fn redo<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        if !self.can_edit() {
            return;
        }
        if let Some(entry) = self.redo_stack.pop() {
            self.undo_stack.push(UndoEntry {
                content: self.content.clone(),
                selected_range: self.selected_range.clone(),
                selection_reversed: self.selection_reversed,
            });
            self.content = entry.content;
            self.content_generation = self.content_generation.wrapping_add(1);
            self.selected_range = entry.selected_range;
            self.selection_reversed = entry.selection_reversed;
            self.cursor_affinity_upstream = false;
            self.marked_range = None;
            self.blink.reset(cx);
            window.notify_text_input_changed(&self.focus_handle);
            cx.emit(TextBoxEvent::Change(SharedString::from(
                self.content.clone(),
            )));
            cx.notify();
        }
    }

    fn on_mouse_down<S: TextBoxBacking>(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<S>,
    ) {
        if self.disabled {
            return;
        }
        window.focus(&self.focus_handle, cx);
        self.touch = Default::default();
        if self.can_edit() {
            window.request_virtual_keyboard();
        }
        self.is_selecting = true;
        let (idx, upstream) = self.index_for_mouse_position_with_affinity(event.position);
        if event.click_count == 3 {
            let line_idx = self.line_index_for_offset(idx);
            let range = self.line_ranges()[line_idx].clone();
            self.selected_range = range;
            self.selection_reversed = false;
            self.cursor_affinity_upstream = false;
            self.blink.reset(cx);
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
        } else if event.modifiers.shift {
            self.select_to_with_affinity(idx, true, upstream, window, cx);
        } else {
            self.move_to_with_affinity(idx, true, upstream, window, cx);
        }
    }

    fn on_mouse_up(&mut self) {
        self.is_selecting = false;
    }

    fn on_mouse_move<S: TextBoxBacking>(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<S>,
    ) {
        if self.is_selecting {
            let (idx, upstream) = self.index_for_mouse_position_with_affinity(event.position);
            self.select_to_with_affinity(idx, true, upstream, window, cx);
        }
    }

    fn on_scroll_wheel<S: TextBoxBacking>(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<S>,
    ) {
        let delta = event.delta.pixel_delta(self.last_line_height);
        let content_height = self.last_line_height * self.visual_line_count() as f32;
        let view_height = self.last_line_height * self.effective_rows() as f32;
        let max_scroll = (content_height - view_height).max(px(0.));
        let old_scroll_y = self.scroll_y;
        self.scroll_y = (self.scroll_y - delta.y).clamp(px(0.), max_scroll);
        self.scroll_extent.set((self.scroll_y, max_scroll));
        if self.scroll_y != old_scroll_y {
            crate::OverlayScrollbarState::note_scroll(
                &self.scrollbar_state,
                true,
                false,
                cx.entity_id(),
                window,
                cx,
            );
        }
        cx.notify();
    }

    fn text_for_range_in(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range_in(&mut self) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range_in<S: TextBoxBacking>(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<S>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        self.cursor_affinity_upstream = false;
        self.preferred_x = None;
        self.blink.reset(cx);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16_in(&mut self) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range_in(&self) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text_in<S: TextBoxBacking>(&mut self, window: &mut Window, cx: &mut Context<S>) {
        if self.marked_range.take().is_some() {
            self.content_generation = self.content_generation.wrapping_add(1);
        }
        self.blink.reset(cx);
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range_in<S: TextBoxBacking>(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<S>,
    ) {
        if !self.can_edit() {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());

        let mut insert_text = new_text;
        let owned_truncated;
        if let Some(max_len) = self.max_length {
            let current_chars = self.content.chars().count();
            let replaced_chars = self.content[range.clone()].chars().count();
            let remaining = max_len.saturating_sub(current_chars.saturating_sub(replaced_chars));
            if insert_text.chars().count() > remaining {
                owned_truncated = insert_text.chars().take(remaining).collect::<String>();
                insert_text = &owned_truncated;
            }
        }

        self.push_undo();
        self.content.replace_range(range.clone(), insert_text);
        self.content_generation = self.content_generation.wrapping_add(1);
        let new_cursor = range.start + insert_text.len();
        self.selected_range = new_cursor..new_cursor;
        self.selection_reversed = false;
        self.cursor_affinity_upstream = false;
        self.marked_range = None;
        self.preferred_x = None;
        self.blink.reset(cx);
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextBoxEvent::Change(SharedString::from(
            self.content.clone(),
        )));
        cx.notify();
    }

    fn replace_and_mark_text_in_range_in<S: TextBoxBacking>(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<S>,
    ) {
        if !self.can_edit() {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());

        self.content.replace_range(range.clone(), new_text);
        self.content_generation = self.content_generation.wrapping_add(1);
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        self.cursor_affinity_upstream = false;
        self.preferred_x = None;
        self.blink.reset(cx);
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextBoxEvent::Change(SharedString::from(
            self.content.clone(),
        )));
        cx.notify();
    }

    fn bounds_for_range_in(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        let vr_ix = visual_row_index_in(
            &self.last_visual_rows,
            range.start,
            self.cursor_affinity_upstream,
        );
        let vr = self.last_visual_rows.get(vr_ix)?;
        let start_x = self.visual_x_for_offset(vr_ix, range.start);
        let end_x = self.visual_x_for_offset(vr_ix, range.end.min(vr.byte_range.end));
        let top = bounds.top() + self.last_line_height * vr_ix as f32 - self.scroll_y;
        Some(Bounds::from_corners(
            point(bounds.left() + start_x - self.scroll_x, top),
            point(
                bounds.left() + end_x - self.scroll_x,
                top + self.last_line_height,
            ),
        ))
    }

    fn selection_bounds_for_range_in(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
    ) -> Vec<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        if range.is_empty() || self.last_visual_rows.is_empty() {
            return self
                .bounds_for_range_in(range_utf16, bounds)
                .into_iter()
                .collect();
        }
        let mut rects = Vec::new();
        for (vr_ix, vr) in self.last_visual_rows.iter().enumerate() {
            let sel_start = range.start.max(vr.byte_range.start);
            let sel_end = range.end.min(vr.byte_range.end);
            let includes_newline = !vr.ends_at_soft_wrap
                && range.start <= vr.byte_range.end
                && range.end > vr.byte_range.end;
            if sel_start < sel_end || includes_newline {
                let x1 = bounds.left() + self.visual_x_for_offset(vr_ix, sel_start) - self.scroll_x;
                let mut x2 =
                    bounds.left() + self.visual_x_for_offset(vr_ix, sel_end) - self.scroll_x;
                if includes_newline {
                    x2 += px(6.);
                }
                let top = bounds.top() + self.last_line_height * vr_ix as f32 - self.scroll_y;
                rects.push(Bounds::from_corners(
                    point(x1, top),
                    point(x2, top + self.last_line_height),
                ));
            }
        }
        rects
    }

    fn character_index_for_point_in(&mut self, point: Point<Pixels>) -> Option<usize> {
        let idx = self.index_for_mouse_position(point);
        Some(self.offset_to_utf16(idx))
    }
}

impl EntityInputHandler for TextBoxState {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        self.text_for_range_in(range_utf16, actual_range)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        self.selected_text_range_in()
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_selected_text_range_in(range_utf16, window, cx);
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        self.text_length_utf16_in()
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_text_range_in()
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.unmark_text_in(window, cx);
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_text_in_range_in(range_utf16, new_text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_and_mark_text_in_range_in(
            range_utf16,
            new_text,
            new_selected_range_utf16,
            window,
            cx,
        );
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.bounds_for_range_in(range_utf16, bounds)
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.selection_bounds_for_range_in(range_utf16, bounds)
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        self.character_index_for_point_in(point)
    }
}

struct MultiLineTextElement<S: TextBoxBacking> {
    state: Entity<S>,
}

struct MultiLinePrepaint {
    paragraphs: Vec<ShapedParagraph>,
    visual_rows: Vec<VisualRow>,
    content_generation: u64,
    placeholder_lines: Vec<WrappedLine>,
    selections: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
    line_height: Pixels,
    scroll_x: Pixels,
    scroll_y: Pixels,
    max_scroll_y: Pixels,
    cursor_scroll_sync: (usize, u64, bool),
    container_hitbox: crate::Hitbox,
    scrollbar_prepaint: Option<Box<crate::OverlayScrollbarPrepaint>>,
}

impl<S: TextBoxBacking> Element for MultiLineTextElement<S> {
    type RequestLayoutState = ();
    type PrepaintState = MultiLinePrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let (soft_wrap, min_rows, max_rows, content, marked_range) = {
            let tb = self.state.read(cx).textbox();
            (
                tb.soft_wrap,
                tb.rows,
                tb.max_rows,
                tb.content.clone(),
                tb.marked_range.clone(),
            )
        };
        let line_height = window.line_height();

        let Some(max_rows) = max_rows.filter(|_| soft_wrap) else {
            let rows = match max_rows {
                Some(max) => content
                    .split('\n')
                    .count()
                    .clamp(min_rows, max.max(min_rows)),
                None => min_rows,
            };
            let mut style = Style::default();
            style.size.width = relative(1.).into();
            style.size.height = (line_height * rows as f32).into();
            return (window.request_layout(style, [], cx), ());
        };

        let text_style = window.text_style();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let max_rows = max_rows.max(min_rows);
        let layout_id = window.request_measured_layout(
            style,
            move |known_dimensions, available_space, window, _cx| {
                let wrap_width = known_dimensions.width.or(match available_space.width {
                    crate::AvailableSpace::Definite(w) => Some(w),
                    _ => None,
                });
                let measured_width = wrap_width.unwrap_or(px(0.));
                if content.is_empty() {
                    return size(measured_width, line_height * min_rows as f32);
                }
                let ranges = line_ranges_of(&content);
                let effective_wrap = wrap_width.map(wrap_width_for_viewport);
                let (_, visual_rows) = shape_paragraphs(
                    &content,
                    &ranges,
                    marked_range.as_ref(),
                    &text_style,
                    font_size,
                    effective_wrap,
                    window,
                );
                let visible_rows = visual_rows.len().clamp(min_rows, max_rows);
                size(measured_width, line_height * visible_rows as f32)
            },
        );
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let theme = cx.theme();
        let state = self.state.read(cx).textbox();
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let is_empty = state.content.is_empty();
        let soft_wrap = state.soft_wrap;
        let content_generation = state.content_generation;
        let ranges = state.line_ranges();
        let selected_range = state.selected_range.clone();
        let cursor_offset = state.cursor_offset();
        let cursor_affinity_upstream = state.cursor_affinity_upstream;
        let marked_range = state.marked_range.clone();
        let mut scroll_x = if soft_wrap { px(0.) } else { state.scroll_x };
        let mut scroll_y = state.scroll_y;
        let wrap_width = soft_wrap.then(|| wrap_width_for_viewport(bounds.size.width));

        let (paragraphs, visual_rows) = shape_paragraphs(
            &state.content,
            &ranges,
            marked_range.as_ref(),
            &style,
            font_size,
            wrap_width,
            window,
        );

        let placeholder_lines = if is_empty && !state.placeholder.is_empty() {
            let run = TextRun {
                len: state.placeholder.len(),
                font: style.font(),
                color: theme.placeholder,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .shape_text(state.placeholder.clone(), font_size, &[run], wrap_width, None)
                .map(|lines| lines.into_vec())
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let cursor_vr_ix =
            visual_row_index_in(&visual_rows, cursor_offset, cursor_affinity_upstream);
        let cursor_top_abs = line_height * cursor_vr_ix as f32;
        let content_height = line_height * visual_rows.len() as f32;
        let max_scroll_y = (content_height - bounds.size.height).max(px(0.));
        let cursor_scroll_sync = (cursor_offset, content_generation, cursor_affinity_upstream);
        let follow_cursor = state.last_cursor_scroll_sync != Some(cursor_scroll_sync);
        if follow_cursor {
            if cursor_top_abs - scroll_y + line_height > bounds.size.height {
                scroll_y = (cursor_top_abs + line_height - bounds.size.height).max(px(0.));
            } else if cursor_top_abs < scroll_y {
                scroll_y = cursor_top_abs.max(px(0.));
            }
        }
        scroll_y = scroll_y.clamp(px(0.), max_scroll_y);

        let visible_width = bounds.size.width.max(px(1.));
        if !soft_wrap {
            let max_line_width = paragraphs
                .iter()
                .map(|p| p.wrapped.unwrapped_layout.width)
                .fold(px(0.), |a, b| a.max(b));
            if let Some(vr) = visual_rows.get(cursor_vr_ix)
                && let Some(para) = paragraphs.get(vr.paragraph_ix)
            {
                let local = cursor_offset
                    .clamp(vr.byte_range.start, vr.byte_range.end)
                    .saturating_sub(para.byte_range.start);
                let cursor_x = para.wrapped.unwrapped_layout.x_for_index(local);
                let pad = px(6.);
                if cursor_x - scroll_x > visible_width - pad {
                    scroll_x = (cursor_x - visible_width + pad).max(px(0.));
                } else if cursor_x < scroll_x {
                    scroll_x = cursor_x.max(px(0.));
                }
            }
            if max_line_width <= visible_width {
                scroll_x = px(0.);
            }
        }

        let mut selections = Vec::new();
        let mut cursor = None;

        if selected_range.is_empty() {
            if let Some(vr) = visual_rows.get(cursor_vr_ix)
                && let Some(para) = paragraphs.get(vr.paragraph_ix)
            {
                let local = cursor_offset
                    .clamp(vr.byte_range.start, vr.byte_range.end)
                    .saturating_sub(para.byte_range.start);
                let rel_x = (para.wrapped.unwrapped_layout.x_for_index(local) - vr.start_x)
                    .max(px(0.));
                let mut x = bounds.left() + rel_x - scroll_x;
                if soft_wrap {
                    x = x.min((bounds.right() - px(1.5)).max(bounds.left()));
                }
                let y = bounds.top() + cursor_top_abs - scroll_y;
                if y + line_height >= bounds.top() && y <= bounds.bottom() {
                    cursor = Some(fill(
                        Bounds::new(point(x, y), size(px(1.5), line_height)),
                        theme.caret_color(),
                    ));
                }
            }
        } else {
            for (vr_ix, vr) in visual_rows.iter().enumerate() {
                let row_start = vr.byte_range.start;
                let row_end = vr.byte_range.end;
                let includes_newline = !vr.ends_at_soft_wrap
                    && selected_range.start <= row_end
                    && selected_range.end > row_end;
                let sel_start = selected_range.start.max(row_start);
                let sel_end = selected_range.end.min(row_end);
                if sel_start < sel_end || includes_newline {
                    let y = bounds.top() + line_height * vr_ix as f32 - scroll_y;
                    if y + line_height < bounds.top() || y > bounds.bottom() {
                        continue;
                    }
                    let para = &paragraphs[vr.paragraph_ix];
                    let start_local = sel_start.saturating_sub(para.byte_range.start);
                    let end_local = sel_end.saturating_sub(para.byte_range.start);
                    let x1 = (bounds.left()
                        + (para.wrapped.unwrapped_layout.x_for_index(start_local) - vr.start_x)
                            .max(px(0.))
                        - scroll_x)
                        .max(bounds.left());
                    let mut x2 = bounds.left()
                        + (para.wrapped.unwrapped_layout.x_for_index(end_local) - vr.start_x)
                            .max(px(0.))
                        - scroll_x;
                    if includes_newline {
                        x2 += px(6.);
                    }
                    x2 = x2.min(bounds.right());
                    if x2 > x1 {
                        selections.push(fill(
                            Bounds::from_corners(point(x1, y), point(x2, y + line_height)),
                            theme.selection,
                        ));
                    }
                }
            }
        }

        let container_hitbox = window.insert_hitbox(bounds, crate::HitboxBehavior::Normal);
        let scrollbar_prepaint = crate::prepaint_overlay_scrollbars(
            bounds,
            crate::Edges::default(),
            point(crate::Overflow::Visible, crate::Overflow::Scroll),
            point(px(0.), max_scroll_y),
            crate::ScrollbarVisibility::Auto,
            window,
            cx,
        );

        MultiLinePrepaint {
            paragraphs,
            visual_rows,
            content_generation,
            placeholder_lines,
            selections,
            cursor,
            line_height,
            scroll_x,
            scroll_y,
            max_scroll_y,
            cursor_scroll_sync,
            container_hitbox,
            scrollbar_prepaint,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (focus_handle, disabled, cursor_visible, scrollbar_state, scroll_extent) = {
            let state = self.state.read(cx).textbox();
            (
                state.focus_handle.clone(),
                state.disabled,
                state.blink.is_visible(),
                state.scrollbar_state.clone(),
                state.scroll_extent.clone(),
            )
        };
        let focused = !disabled && focus_handle.is_focused(window);
        if focused {
            window.handle_input(
                &focus_handle,
                ElementInputHandler::new(bounds, self.state.clone()),
                cx,
            );
        }

        window.with_content_mask(Some(ContentMask::new(bounds)), |window| {
            if focused {
                for quad in prepaint.selections.drain(..) {
                    window.paint_quad(quad);
                }
            }

            if !prepaint.placeholder_lines.is_empty() {
                let mut y = bounds.top();
                for line in prepaint.placeholder_lines.drain(..) {
                    let h = line.size(prepaint.line_height).height;
                    if y <= bounds.bottom() {
                        let _ = line.paint(
                            point(bounds.left(), y),
                            prepaint.line_height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                    y += h;
                }
            } else {
                for para in &prepaint.paragraphs {
                    let y = bounds.top()
                        + prepaint.line_height * para.first_visual_row as f32
                        - prepaint.scroll_y;
                    let para_height = prepaint.line_height * para.visual_row_count as f32;
                    if y + para_height < bounds.top() || y > bounds.bottom() {
                        continue;
                    }
                    let _ = para.wrapped.paint(
                        point(bounds.left() - prepaint.scroll_x, y),
                        prepaint.line_height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
            }

            if focused
                && window.is_window_active()
                && cursor_visible
                && let Some(cursor) = prepaint.cursor.take()
            {
                window.paint_quad(cursor);
            }
        });

        let paragraphs = std::mem::take(&mut prepaint.paragraphs);
        let visual_rows = std::mem::take(&mut prepaint.visual_rows);
        let content_generation = prepaint.content_generation;
        let line_height = prepaint.line_height;
        let scroll_x = prepaint.scroll_x;
        let scroll_y = prepaint.scroll_y;
        let max_scroll_y = prepaint.max_scroll_y;
        let cursor_scroll_sync = prepaint.cursor_scroll_sync;
        self.state.update(cx, |backing, _cx| {
            let state = backing.textbox_mut();
            state.last_paragraphs = paragraphs;
            state.last_visual_rows = visual_rows;
            state.last_layout_generation = content_generation;
            state.last_bounds = Some(bounds);
            state.last_line_height = line_height;
            state.scroll_x = scroll_x;
            state.scroll_y = scroll_y;
            state.last_cursor_scroll_sync = Some(cursor_scroll_sync);
            state.scroll_extent.set((scroll_y, max_scroll_y));
        });

        if let Some(scrollbar_prepaint) = prepaint.scrollbar_prepaint.as_ref() {
            let controller = TextBoxScrollbarController {
                state: self.state.clone(),
                scroll_extent,
            };
            crate::paint_overlay_scrollbars(
                scrollbar_prepaint,
                &prepaint.container_hitbox,
                crate::ScrollbarVisibility::Auto,
                None,
                scrollbar_state,
                controller,
                window,
                cx,
            );
        }
    }
}

struct TextBoxScrollbarController<S: TextBoxBacking> {
    state: Entity<S>,
    scroll_extent: std::rc::Rc<std::cell::Cell<(Pixels, Pixels)>>,
}

impl<S: TextBoxBacking> Clone for TextBoxScrollbarController<S> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            scroll_extent: self.scroll_extent.clone(),
        }
    }
}

impl<S: TextBoxBacking> crate::ScrollbarController for TextBoxScrollbarController<S> {
    fn offset(&self) -> Point<Pixels> {
        let (y, _) = self.scroll_extent.get();
        point(px(0.), -y)
    }

    fn max_offset(&self) -> Point<Pixels> {
        let (_, max) = self.scroll_extent.get();
        point(px(0.), max)
    }

    fn set_offset(&self, offset: Point<Pixels>, _window: &mut Window, cx: &mut App) {
        self.state.update(cx, |backing, cx| {
            let state = backing.textbox_mut();
            let (_, max) = state.scroll_extent.get();
            state.scroll_y = (-offset.y).clamp(px(0.), max);
            state.scroll_extent.set((state.scroll_y, max));
            cx.notify();
        });
    }
}

impl<S: TextBoxBacking> super::touch_text::TouchText for S {
    fn touch(&mut self) -> &mut super::touch_text::Selection {
        &mut self.textbox_mut().touch
    }
    fn focus(&self) -> &FocusHandle {
        &self.textbox().focus_handle
    }
    fn enabled(&self) -> bool {
        !self.textbox().disabled && self.textbox().marked_range.is_none()
    }
    fn editable(&self) -> bool {
        self.textbox().can_edit()
    }
    fn text(&self) -> &str {
        &self.textbox().content
    }
    fn range(&self) -> Range<usize> {
        self.textbox().selected_range.clone()
    }
    fn bounds(&self) -> Bounds<Pixels> {
        self.textbox().last_bounds.unwrap_or_default()
    }
    fn index(&self, mut p: crate::Point<Pixels>) -> usize {
        let b = self.bounds();
        p.y = p.y.clamp(b.top(), (b.bottom() - px(1.)).max(b.top()));
        self.textbox().index_for_mouse_position(p)
    }
    fn caret(&self, i: usize, end: bool) -> Option<Bounds<Pixels>> {
        let tb = self.textbox();
        if !tb.has_fresh_layout() && !tb.content.is_empty() {
            return None;
        }
        let b = tb.last_bounds?;
        let row = visual_row_index_in(&tb.last_visual_rows, i, end);
        let x = tb.visual_x_for_offset(row, i) - tb.scroll_x;
        let y = tb.last_line_height * row as f32 - tb.scroll_y;
        Some(Bounds::new(
            point(b.left() + x, b.top() + y),
            crate::size(px(0.), tb.last_line_height),
        ))
    }
    fn select(&mut self, a: usize, b: usize, w: &mut Window, cx: &mut Context<Self>) {
        let tb = self.textbox_mut();
        tb.move_to(a, true, w, cx);
        tb.select_to(b, true, w, cx);
    }
    fn scroll(&mut self, dy: Pixels) -> bool {
        let tb = self.textbox_mut();
        let before = tb.scroll_y;
        tb.scroll_y = (before + dy).clamp(px(0.), tb.scroll_extent.get().1);
        before != tb.scroll_y
    }
    fn edit(&mut self, op: super::touch_text::Edit, w: &mut Window, cx: &mut Context<Self>) {
        use super::touch_text::Edit;
        let tb = self.textbox_mut();
        match op {
            Edit::Copy => tb.copy(w, cx),
            Edit::Cut => tb.cut(w, cx),
            Edit::Paste => tb.paste(w, cx),
            Edit::All => tb.select_all(w, cx),
        }
    }
}

fn access_blink<S: TextBoxBacking>(this: &mut S) -> &mut CursorBlink {
    &mut this.textbox_mut().blink
}

fn blink_still_active<S: TextBoxBacking>(this: &S, window: &Window, _cx: &App) -> bool {
    let tb = this.textbox();
    is_mounted_and_focused(&tb.focus_handle, window) && tb.should_blink_cursor(window)
}

fn render_textbox_backing<S: TextBoxBacking>(
    this: &mut S,
    window: &mut Window,
    cx: &mut Context<S>,
) -> impl IntoElement {
    let (font_size, line_height, px_x, py_y) = {
        let tb = this.textbox_mut();
        let metrics = textbox_metrics(tb.size);
        tb.last_line_height = metrics.1;
        if !tb.soft_wrap || tb.content.is_empty() || tb.has_fresh_layout() {
            let content_height = metrics.1 * tb.visual_line_count() as f32;
            let view_height = metrics.1 * tb.effective_rows() as f32;
            let max_scroll = (content_height - view_height).max(px(0.));
            tb.scroll_y = tb.scroll_y.clamp(px(0.), max_scroll);
            tb.scroll_extent.set((tb.scroll_y, max_scroll));
        }
        metrics
    };

    let theme = cx.theme();
    let (focused, disabled, invalid, is_selecting, focus_handle, scroll_extent, counter_text, frame_style) = {
        let tb = this.textbox_mut();
        let focused = tb.focus_handle.is_focused(window);
        if focused != tb.was_focused {
            tb.was_focused = focused;
            if !focused {
                tb.is_selecting = false;
                if !tb.selected_range.is_empty() {
                    let cursor = tb.cursor_offset();
                    tb.selected_range = cursor..cursor;
                    tb.selection_reversed = false;
                    tb.cursor_affinity_upstream = false;
                    tb.preferred_x = None;
                    window.notify_text_selection_changed(&tb.focus_handle);
                }
            }
            cx.emit(if focused {
                TextBoxEvent::Focus
            } else {
                TextBoxEvent::Blur
            });
        }
        let should_blink = tb.should_blink_cursor(window) && !cx.reduce_motion();
        tb.blink.sync(
            should_blink,
            window,
            cx,
            access_blink::<S>,
            blink_still_active::<S>,
        );

        let counter_text = if tb.show_counter {
            let chars = tb.content.chars().count();
            if let Some(max) = tb.max_length {
                Some(format!("{chars} / {max}"))
            } else {
                let lines = tb.line_count();
                Some(format!("{lines} lines · {chars} chars"))
            }
        } else {
            None
        };

        (
            focused,
            tb.disabled,
            tb.invalid,
            tb.is_selecting,
            tb.focus_handle.clone(),
            tb.scroll_extent.clone(),
            counter_text,
            tb.frame_style.clone(),
        )
    };

    let border_color = if invalid {
        theme.destructive
    } else if focused {
        theme.ring
    } else {
        theme.input_border
    };

    let bg = if disabled {
        theme.disabled_bg
    } else {
        theme.input_bg
    };

    let text_color = if disabled {
        theme.disabled_foreground
    } else {
        theme.foreground
    };

    let mut frame = div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(theme.radius_md)
        .bg(bg)
        .border_1()
        .border_color(border_color)
        .overflow_hidden()
        .when(!disabled && theme.elevation_shadows, |el| el.shadow_2xs())
        .when(focused && !disabled, |el| {
            let ring = focus_ring_shadow(&theme, invalid);
            el.when(!ring.is_empty(), |el| el.shadow(ring))
        })
        .when(!focused && !disabled, |el| {
            let hover_border = if invalid {
                theme.destructive
            } else {
                theme.input_border_hover
            };
            el.hover(move |s| s.border_color(hover_border))
        })
        .child(
            div()
                .w_full()
                .px(px_x)
                .py(py_y)
                .overflow_hidden()
                .key_context("GpuiTextBox")
                // One tab stop, unless disabled.
                .track_focus(&focus_handle.tab_stop(!disabled))
                .text_size(font_size)
                .line_height(line_height)
                .text_color(text_color)
                .when(!disabled, |el| {
                    el.cursor(CursorStyle::IBeam)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this: &mut S, ev: &MouseDownEvent, window, cx| {
                                if window.last_input_was_touch()
                                    && ev.click_count == 2
                                    && this.textbox().marked_range.is_none()
                                {
                                    super::touch_text::select_word(this, ev.position, window, cx);
                                } else {
                                    this.textbox_mut().on_mouse_down(ev, window, cx);
                                }
                            }),
                        )
                        .custom_scroll(
                            cx.entity_id(),
                            {
                                // Scrolls itself; can it still move this way?
                                let extent = scroll_extent;
                                move |delta: crate::Point<Pixels>, _: &crate::ScrollEvent| {
                                    let (y, max) = extent.get();
                                    (delta.y > px(0.) && y > px(0.))
                                        || (delta.y < px(0.) && y < max)
                                }
                            },
                            cx.listener(|this: &mut S, ev, window, cx| {
                                this.textbox_mut().on_scroll_wheel(ev, window, cx);
                            }),
                        )
                })
                .when(!disabled && focused, |el| {
                    el.on_action(cx.listener(|this: &mut S, _: &Backspace, window, cx| {
                        this.textbox_mut().backspace(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &Delete, window, cx| {
                        this.textbox_mut().delete(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &DeleteWordLeft, window, cx| {
                        this.textbox_mut().delete_word_left(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &Left, window, cx| {
                        this.textbox_mut().left(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &Right, window, cx| {
                        this.textbox_mut().right(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &Up, window, cx| {
                        this.textbox_mut().up(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &Down, window, cx| {
                        this.textbox_mut().down(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &WordLeft, window, cx| {
                        this.textbox_mut().word_left(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &WordRight, window, cx| {
                        this.textbox_mut().word_right(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &SelectLeft, window, cx| {
                        this.textbox_mut().select_left(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &SelectRight, window, cx| {
                        this.textbox_mut().select_right(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &SelectUp, window, cx| {
                        this.textbox_mut().select_up(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &SelectDown, window, cx| {
                        this.textbox_mut().select_down(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &SelectWordLeft, window, cx| {
                        this.textbox_mut().select_word_left(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &SelectWordRight, window, cx| {
                        this.textbox_mut().select_word_right(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &SelectLineStart, window, cx| {
                        this.textbox_mut().select_line_start(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &SelectLineEnd, window, cx| {
                        this.textbox_mut().select_line_end(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &SelectDocStart, window, cx| {
                        this.textbox_mut().select_doc_start(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &SelectDocEnd, window, cx| {
                        this.textbox_mut().select_doc_end(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &SelectAll, window, cx| {
                        this.textbox_mut().select_all(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &LineStart, window, cx| {
                        this.textbox_mut().line_start(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &LineEnd, window, cx| {
                        this.textbox_mut().line_end(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &DocStart, window, cx| {
                        this.textbox_mut().doc_start(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &DocEnd, window, cx| {
                        this.textbox_mut().doc_end(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &Enter, window, cx| {
                        this.textbox_mut().enter(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &Newline, window, cx| {
                        this.textbox_mut().newline(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &Submit, window, cx| {
                        this.textbox_mut().submit(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &Paste, window, cx| {
                        this.textbox_mut().paste(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &Cut, window, cx| {
                        this.textbox_mut().cut(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &Copy, window, cx| {
                        this.textbox_mut().copy(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &Undo, window, cx| {
                        this.textbox_mut().undo(window, cx);
                    }))
                    .on_action(cx.listener(|this: &mut S, _: &Redo, window, cx| {
                        this.textbox_mut().redo(window, cx);
                    }))
                })
                .when(!disabled && (focused || is_selecting), |el| {
                    el.on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this: &mut S, _: &MouseUpEvent, _, _| {
                            this.textbox_mut().on_mouse_up();
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this: &mut S, _: &MouseUpEvent, _, _| {
                            this.textbox_mut().on_mouse_up();
                        }),
                    )
                    .on_mouse_move(cx.listener(|this: &mut S, ev, window, cx| {
                        this.textbox_mut().on_mouse_move(ev, window, cx);
                    }))
                })
                .when(disabled, |el| el.cursor_not_allowed())
                .relative()
                .child(MultiLineTextElement { state: cx.entity() })
                .child(super::touch_text::overlay(this, window, cx)),
        )
        .when_some(counter_text, |el, text| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .px(px_x)
                    .py(px(5.))
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(theme.surface_muted.opacity(0.45))
                    .text_size(px(11.5))
                    .text_color(theme.muted_foreground)
                    .child(text),
            )
        });
    crate::Refineable::refine(frame.style(), &frame_style);
    frame
}

impl Render for TextBoxState {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        render_textbox_backing(self, window, cx)
    }
}

/// Alias for [`TextBox`].
pub type TextArea = TextBox;

/// Renderable multi-line text box element wrapping an [`Entity<TextBoxState>`],
/// with optional footer action toolbar (a "textarea with actions").
#[derive(IntoElement)]
pub struct TextBox {
    state: Entity<TextBoxState>,
    footer: Option<AnyElement>,
    style: StyleRefinement,
}

/// Convenience constructor for [`TextBox::new`].
pub fn text_box(state: &Entity<TextBoxState>) -> TextBox {
    TextBox::new(state)
}

/// Convenience constructor alias for [`TextBox::new`].
pub fn text_area(state: &Entity<TextBoxState>) -> TextBox {
    TextBox::new(state)
}

impl TextBox {
    /// Creates a [`TextBox`] element backed by `state`.
    pub fn new(state: &Entity<TextBoxState>) -> Self {
        Self {
            state: state.clone(),
            footer: None,
            style: StyleRefinement::default(),
        }
    }

    /// Attaches a custom bottom toolbar (e.g. attach/post buttons) below the text box.
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }
}

impl Styled for TextBox {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for TextBox {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.state.read(cx).frame_style != self.style {
            self.state.update(cx, |state, cx| {
                state.frame_style = self.style;
                cx.notify();
            });
        }
        if let Some(footer) = self.footer {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .w_full()
                .child(self.state)
                .child(footer)
                .into_any_element()
        } else {
            self.state.into_any_element()
        }
    }
}

// ---------------------------------------------------------------------------
// AutoGrowInput / AutoGrowInputState
// ---------------------------------------------------------------------------

/// Entity state backing an adjustable-height [`AutoGrowInput`].
///
/// Starts at single-line height (`min_rows = 1`, matching [`super::Input`] for the
/// same [`ComponentSize`]) and automatically expands row-by-row as linebreaks are
/// entered up to `max_rows` (default `6`), after which vertical scrolling with GPUI's
/// overlay scrollbar takes over.
pub struct AutoGrowInputState {
    inner: TextBoxState,
}

impl EventEmitter<TextBoxEvent> for AutoGrowInputState {}

impl Focusable for AutoGrowInputState {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.inner.focus_handle.clone()
    }
}

impl TextBoxBacking for AutoGrowInputState {
    fn textbox(&self) -> &TextBoxState {
        &self.inner
    }

    fn textbox_mut(&mut self) -> &mut TextBoxState {
        &mut self.inner
    }
}

impl AutoGrowInputState {
    /// Creates a new empty [`AutoGrowInputState`] starting at 1 line (`min_rows = 1`)
    /// and growing automatically up to 6 lines (`max_rows = 6`).
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            inner: TextBoxState::new_with_focus(cx.focus_handle()).auto_grow(1, 6),
        }
    }

    #[cfg(test)]
    pub(crate) fn last_bounds(&self) -> Option<Bounds<Pixels>> {
        self.inner.last_bounds()
    }

    #[cfg(test)]
    pub(crate) fn scroll_extent_value(&self) -> (Pixels, Pixels) {
        self.inner.scroll_extent_value()
    }

    #[cfg(test)]
    pub(crate) fn scroll_x_value(&self) -> Pixels {
        self.inner.scroll_x_value()
    }

    /// Sets initial text content.
    pub fn default_value(mut self, value: impl Into<String>) -> Self {
        self.inner = self.inner.default_value(value);
        self
    }

    /// Sets placeholder text.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.inner = self.inner.placeholder(placeholder);
        self
    }

    /// Sets the minimum number of visible rows (default `1`).
    pub fn min_rows(mut self, min_rows: usize) -> Self {
        self.inner = self.inner.rows(min_rows);
        self
    }

    /// Sets the maximum number of visible rows before scrolling begins (default `6`).
    pub fn max_rows(mut self, max_rows: usize) -> Self {
        self.inner = self.inner.max_rows(Some(max_rows));
        self
    }

    /// Sets typography and padding scale (default [`ComponentSize::Md`]).
    ///
    /// At 1 line, outer height matches [`super::Input`] of the same [`ComponentSize`].
    pub fn size(mut self, size: ComponentSize) -> Self {
        self.inner = self.inner.size(size);
        self
    }

    /// Enables or disables soft word-wrapping at the input's width (default `true`).
    ///
    /// When enabled, long lines wrap visually onto multiple rows and expand height
    /// automatically up to `max_rows` instead of scrolling horizontally.
    pub fn soft_wrap(mut self, enabled: bool) -> Self {
        self.inner = self.inner.soft_wrap(enabled);
        self
    }

    /// When `true`, pressing plain `Enter` emits [`AutoGrowInputEvent::Submit`] while
    /// `Shift+Enter` inserts a linebreak (chat-composer behavior). When `false` (default),
    /// `Enter` inserts a linebreak and `Cmd+Enter` / `Ctrl+Enter` submits.
    pub fn submit_on_enter(mut self, enabled: bool) -> Self {
        self.inner = self.inner.submit_on_enter(enabled);
        self
    }

    /// Disables interaction.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.inner = self.inner.disabled(disabled);
        self
    }

    /// Allows selection/copying without allowing edits.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.inner = self.inner.read_only(read_only);
        self
    }

    /// Highlights the border with destructive error styling.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.inner = self.inner.invalid(invalid);
        self
    }

    /// Sets an optional maximum Unicode character count.
    pub fn max_length(mut self, max_length: usize) -> Self {
        self.inner = self.inner.max_length(max_length);
        self
    }

    /// Displays a character/line counter in the bottom bar.
    pub fn show_counter(mut self, show: bool) -> Self {
        self.inner = self.inner.show_counter(show);
        self
    }

    /// Returns the current text content.
    pub fn value(&self) -> &str {
        self.inner.value()
    }

    /// Returns the current selection byte range within [`Self::value`].
    pub fn selected_range(&self) -> Range<usize> {
        self.inner.selected_range()
    }

    /// Returns the number of hard (`\n`-delimited) lines in the current text.
    pub fn line_count(&self) -> usize {
        self.inner.line_count()
    }

    /// Returns the number of visual display rows after soft-wrapping at the current width.
    pub fn visual_line_count(&self) -> usize {
        self.inner.visual_line_count()
    }

    /// Returns whether soft word-wrapping is enabled.
    pub fn is_soft_wrap(&self) -> bool {
        self.inner.is_soft_wrap()
    }

    /// Returns the number of visible rows currently rendered (`min_rows..=max_rows`).
    pub fn effective_rows(&self) -> usize {
        self.inner.effective_rows()
    }

    /// Returns the configured minimum row count.
    pub fn min_rows_limit(&self) -> usize {
        self.inner.min_rows()
    }

    /// Returns the configured maximum row count.
    pub fn max_rows_limit(&self) -> usize {
        self.inner.max_rows_limit().unwrap_or(self.inner.min_rows())
    }

    /// Returns whether plain `Enter` submits instead of inserting a linebreak.
    pub fn is_submit_on_enter(&self) -> bool {
        self.inner.is_submit_on_enter()
    }

    /// Programmatically sets the text value and emits [`AutoGrowInputEvent::Change`].
    pub fn set_value(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        self.inner.set_value_in(value, true, cx);
    }

    /// Programmatically sets the text value WITHOUT emitting [`AutoGrowInputEvent::Change`].
    pub fn set_value_silent(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        self.inner.set_value_in(value, false, cx);
    }

    /// Clears all text and emits [`AutoGrowInputEvent::Change`].
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.set_value(String::new(), cx);
    }

    /// Updates the disabled state dynamically.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.inner.disabled = disabled;
        if disabled {
            self.inner.blink.stop();
            self.inner.is_selecting = false;
            if !self.inner.selected_range.is_empty() {
                let cursor = self.inner.cursor_offset();
                self.inner.selected_range = cursor..cursor;
                self.inner.selection_reversed = false;
                self.inner.preferred_x = None;
            }
        }
        cx.notify();
    }

    /// Updates the invalid error state dynamically.
    pub fn set_invalid(&mut self, invalid: bool, cx: &mut Context<Self>) {
        self.inner.invalid = invalid;
        cx.notify();
    }

    /// Updates the read-only state dynamically.
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        self.inner.read_only = read_only;
        cx.notify();
    }

    /// Updates soft word-wrapping dynamically.
    pub fn set_soft_wrap(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.inner.set_soft_wrap_in(enabled, cx);
    }
}

impl EntityInputHandler for AutoGrowInputState {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        self.inner.text_for_range_in(range_utf16, actual_range)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        self.inner.selected_text_range_in()
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inner.set_selected_text_range_in(range_utf16, window, cx);
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        self.inner.text_length_utf16_in()
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.inner.marked_text_range_in()
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inner.unmark_text_in(window, cx);
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inner
            .replace_text_in_range_in(range_utf16, new_text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inner.replace_and_mark_text_in_range_in(
            range_utf16,
            new_text,
            new_selected_range_utf16,
            window,
            cx,
        );
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.inner.bounds_for_range_in(range_utf16, bounds)
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.inner.selection_bounds_for_range_in(range_utf16, bounds)
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        self.inner.character_index_for_point_in(point)
    }
}

impl Render for AutoGrowInputState {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        render_textbox_backing(self, window, cx)
    }
}

/// Renderable adjustable-height input element wrapping an [`Entity<AutoGrowInputState>`].
///
/// Starts at 1-line height like a single-line [`super::Input`], grows row-by-row as
/// linebreaks are entered up to `max_rows`, and scrolls vertically once the cap is exceeded.
#[derive(IntoElement)]
pub struct AutoGrowInput {
    state: Entity<AutoGrowInputState>,
    footer: Option<AnyElement>,
    style: StyleRefinement,
}

/// Convenience constructor for [`AutoGrowInput::new`].
pub fn auto_grow_input(state: &Entity<AutoGrowInputState>) -> AutoGrowInput {
    AutoGrowInput::new(state)
}

impl AutoGrowInput {
    /// Creates an [`AutoGrowInput`] element backed by `state`.
    pub fn new(state: &Entity<AutoGrowInputState>) -> Self {
        Self {
            state: state.clone(),
            footer: None,
            style: StyleRefinement::default(),
        }
    }

    /// Attaches a custom bottom toolbar below the auto-growing input.
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }
}

impl Styled for AutoGrowInput {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for AutoGrowInput {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.state.read(cx).inner.frame_style != self.style {
            self.state.update(cx, |state, cx| {
                state.inner.frame_style = self.style;
                cx.notify();
            });
        }
        if let Some(footer) = self.footer {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .w_full()
                .child(self.state)
                .child(footer)
                .into_any_element()
        } else {
            self.state.into_any_element()
        }
    }
}
