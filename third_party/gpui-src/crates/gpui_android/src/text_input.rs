// Adapted from gpui-mobile by Balamurali Pandranki (Apache-2.0). See NOTICE.
//! UI-thread IME events are queued, then applied on GPUI's native thread.

use gpui::{
    DispatchEventResult, KeyDownEvent, Keystroke, Modifiers, PlatformInput, PlatformInputHandler,
};
use parking_lot::Mutex;
use std::{
    cell::RefCell,
    collections::VecDeque,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

static SESSION: AtomicU64 = AtomicU64::new(0);
static COMPOSING: AtomicBool = AtomicBool::new(false);
static EVENTS: Mutex<VecDeque<ImeEvent>> = Mutex::new(VecDeque::new());

pub(super) struct ImeEvent {
    pub session: u64,
    pub kind: i32,
    pub text: String,
    pub start: usize,
    pub end: usize,
}

pub(super) fn new_session() -> u64 {
    let session = SESSION.fetch_add(1, Ordering::AcqRel) + 1;
    EVENTS.lock().clear();
    COMPOSING.store(false, Ordering::Release);
    session
}

pub(super) fn enqueue(event: ImeEvent) {
    if event.session == SESSION.load(Ordering::Acquire) {
        EVENTS.lock().push_back(event);
        #[cfg(target_os = "android")]
        super::frame_source::schedule_frame();
    }
}

pub(super) fn drain(
    slot: &RefCell<Option<PlatformInputHandler>>,
    input: &mut dyn FnMut(PlatformInput) -> DispatchEventResult,
) -> bool {
    let events = std::mem::take(&mut *EVENTS.lock());
    let changed = !events.is_empty();
    for event in events {
        if event.session != SESSION.load(Ordering::Acquire) {
            continue;
        }
        if event.kind == 4 {
            finish_composition(slot);
            input(PlatformInput::KeyDown(KeyDownEvent {
                keystroke: Keystroke {
                    key: "escape".into(),
                    key_char: None,
                    modifiers: Modifiers::default(),
                },
                is_held: false,
                prefer_character_input: false,
            }));
            continue;
        }
        // No RefCell borrow spans a GPUI update (which may replace the handler).
        let Some(mut handler) = slot.borrow_mut().take() else {
            continue;
        };
        match event.kind {
            0 => {
                COMPOSING.store(true, Ordering::Release);
                handler.replace_and_mark_text_in_range(
                    None,
                    &event.text,
                    Some(event.start..event.end),
                );
            }
            1 => {
                COMPOSING.store(false, Ordering::Release);
                handler.replace_text_in_range(None, &event.text);
                handler.unmark_text();
            }
            2 | 3 => {
                if let Some(selection) = handler.selected_text_range(false) {
                    let mut adjusted = None;
                    if let Some(text) = handler.text_for_range(0..usize::MAX, &mut adjusted) {
                        let range = deletion_range(
                            &text,
                            selection.range,
                            event.start,
                            event.end,
                            event.kind == 3,
                        );
                        handler.replace_text_in_range(Some(range), "");
                    }
                }
            }
            _ => {}
        }
        let mut current = slot.borrow_mut();
        if current.is_none() {
            *current = Some(handler);
        }
    }
    changed
}

pub(super) fn finish_composition(slot: &RefCell<Option<PlatformInputHandler>>) {
    if !COMPOSING.swap(false, Ordering::AcqRel) {
        return;
    }
    let handler = slot.borrow_mut().take();
    if let Some(mut handler) = handler {
        handler.unmark_text();
        let mut current = slot.borrow_mut();
        if current.is_none() {
            *current = Some(handler);
        }
    }
    #[cfg(target_os = "android")]
    super::jni::reset_keyboard_composition();
}

/// Android offers deletion in either UTF-16 units or Unicode code points.
/// Round UTF-16 endpoints outwards so a surrogate pair is never split.
fn deletion_range(
    text: &str,
    selection: std::ops::Range<usize>,
    before: usize,
    after: usize,
    code_points: bool,
) -> std::ops::Range<usize> {
    let mut boundaries = vec![0];
    for ch in text.chars() {
        boundaries.push(boundaries.last().unwrap() + ch.len_utf16());
    }
    let length = *boundaries.last().unwrap();
    if code_points {
        let start_index = boundaries.partition_point(|offset| *offset < selection.start);
        let end_index = boundaries.partition_point(|offset| *offset < selection.end);
        boundaries[start_index.saturating_sub(before)]
            ..boundaries[end_index.saturating_add(after).min(boundaries.len() - 1)]
    } else {
        let start = selection.start.saturating_sub(before);
        let end = selection.end.saturating_add(after).min(length);
        let start_index = boundaries
            .partition_point(|offset| *offset <= start)
            .saturating_sub(1);
        let end_index = boundaries.partition_point(|offset| *offset < end);
        boundaries[start_index]..boundaries[end_index]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_the_input_connection_discards_old_events() {
        let escape = |session| ImeEvent {
            session,
            kind: 4,
            text: String::new(),
            start: 0,
            end: 0,
        };
        let old = new_session();
        enqueue(escape(old));
        let current = new_session();
        enqueue(escape(old));
        enqueue(escape(current));
        let mut received = Vec::new();
        let handler = RefCell::new(None);
        assert!(drain(&handler, &mut |event| {
            if let PlatformInput::KeyDown(key) = event {
                received.push(key.keystroke.key);
            }
            DispatchEventResult::default()
        }));
        assert_eq!(received, ["escape"]);
        assert!(!drain(&handler, &mut |_| unreachable!()));
    }

    #[test]
    fn deletion_preserves_surrogate_pairs() {
        assert_eq!(deletion_range("你😀好", 3..3, 1, 0, false), 1..3);
        assert_eq!(deletion_range("你😀好", 1..1, 0, 1, false), 1..3);
        assert_eq!(deletion_range("你😀好", 3..3, 2, 0, true), 0..3);
        assert_eq!(deletion_range("你😀好", 1..1, 0, 2, true), 1..4);
        assert_eq!(deletion_range("你😀好", 0..0, 99, 99, true), 0..4);
    }
}
