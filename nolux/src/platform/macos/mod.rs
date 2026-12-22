pub mod autostart;
pub mod blackout;
pub mod hotkey;
pub mod instance;
pub mod session;
pub mod suppression;
pub mod tray;

pub use blackout::{display_layout, Blackout};
pub use instance::InstanceGuard;
pub use session::SessionLockWatcher;
pub use suppression::SuppressionMonitor;

use crate::config::Config;
use crate::i18n::{self, fill, Locale};
use crate::platform::{
    DowngradeResult, ErrorKind, LaunchOptions, LockServiceStatus, PlatformError, PlatformKind,
    PlatformResult, TrayCommand, UpgradeResult,
};
use crate::state::InputKind;
use gpui::{App, Window};
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSView, NSWindow};
use objc2_core_graphics::{CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventType};
use objc2_foundation::MainThreadMarker;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

pub const KIND: PlatformKind = PlatformKind::MacOs;
pub const SUPPORTS_ADMIN_LOCK_SERVICE: bool = false;
pub const GLOBAL_BLACKOUT_HOTKEY_LABEL: Option<&str> = Some("⌃⌘W");
pub const MONO_FONT_FAMILY: &str = "Menlo";

/// UI font per locale, so CJK text uses the correct regional glyph forms.
pub fn ui_font_family(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "Helvetica Neue",
        Locale::Zh => "PingFang SC",
        Locale::Ja => "Hiragino Sans",
    }
}

/// Ignore accidental mouse/key movement and residual hotkey release events for 0.5s
/// right after entering blackout.
const POST_BLACKOUT_GRACE_MS: u64 = crate::state::BLACKOUT_WAKE_GRACE_MS as u64;

/// Momentary modifier keys (excluding latched CapsLock) tracked for hotkey release suppression.
const HELD_MODIFIER_MASK: u64 = CGEventFlags::MaskShift.0
    | CGEventFlags::MaskControl.0
    | CGEventFlags::MaskAlternate.0
    | CGEventFlags::MaskCommand.0
    | CGEventFlags::MaskSecondaryFn.0;
const CAPS_LOCK_MASK: u64 = CGEventFlags::MaskAlphaShift.0;
const TRACKED_MODIFIER_MASK: u64 = HELD_MODIFIER_MASK | CAPS_LOCK_MASK;

fn current_modifier_flags() -> u64 {
    CGEventSource::flags_state(CGEventSourceStateID::CombinedSessionState).0
        & TRACKED_MODIFIER_MASK
}

fn timestamp_from_idle_seconds(now_ms: u64, idle_s: f64) -> u64 {
    let idle_ms = if idle_s.is_finite() && idle_s >= 0.0 {
        (idle_s * 1_000.0).min(u32::MAX as f64) as u64
    } else {
        0
    };
    now_ms.saturating_sub(idle_ms)
}

/// Tracks modifier keys (`⌘`, `⌃`, `⌥`, `⇧`, `Fn`, `⇪`) across blackout entry/exit so that:
/// - Releasing `⌃⌘` after triggering `⌃⌘W` (even slowly, after the grace window) never wakes.
/// - Pressing Command or any other modifier key alone after the grace window reliably wakes
///   blackout (including brief taps between 100 ms ticks) and resets the idle timer.
struct ModifierTracker {
    held_at_entry: u64,
    prev_flags: u64,
    ignore_flags_changed_until_ms: u64,
}

impl ModifierTracker {
    fn new(initial_flags: u64) -> Self {
        Self {
            held_at_entry: 0,
            prev_flags: initial_flags & TRACKED_MODIFIER_MASK,
            ignore_flags_changed_until_ms: 0,
        }
    }

    fn on_blackout_entered(&mut self, now_ms: u64, cur_flags: u64) {
        let masked = cur_flags & TRACKED_MODIFIER_MASK;
        self.held_at_entry = masked & HELD_MODIFIER_MASK;
        self.prev_flags = masked;
        self.ignore_flags_changed_until_ms = now_ms.saturating_add(POST_BLACKOUT_GRACE_MS);
    }

    fn on_blackout_exited(&mut self, now_ms: u64, cur_flags: u64) {
        self.held_at_entry = 0;
        self.prev_flags = cur_flags & TRACKED_MODIFIER_MASK;
        self.ignore_flags_changed_until_ms = now_ms.saturating_add(150);
    }

    fn observe(
        &mut self,
        now_ms: u64,
        cur_flags: u64,
        flags_changed_last_ms: u64,
        blackout_entered_ms: u64,
    ) -> Option<u64> {
        let masked = cur_flags & TRACKED_MODIFIER_MASK;
        let cur_held = masked & HELD_MODIFIER_MASK;
        let prev = self.prev_flags;
        self.prev_flags = masked;

        // Narrow the set of modifiers held at blackout entry as the user releases `⌃⌘W`,
        // pushing the `FlagsChanged` suppression boundary past the release timestamp.
        let prev_held_entry = self.held_at_entry;
        let remaining_held_entry = prev_held_entry & cur_held;
        if remaining_held_entry != prev_held_entry {
            self.held_at_entry = remaining_held_entry;
            let release_guard = now_ms.max(flags_changed_last_ms).saturating_add(80);
            self.ignore_flags_changed_until_ms =
                self.ignore_flags_changed_until_ms.max(release_guard);
        }

        let grace_end = if blackout_entered_ms != 0 {
            blackout_entered_ms.saturating_add(POST_BLACKOUT_GRACE_MS)
        } else {
            0
        };

        let prev_held = prev & HELD_MODIFIER_MASK;
        let newly_pressed_held = (cur_held & !prev_held) != 0;
        let caps_toggled = (masked & CAPS_LOCK_MASK) != (prev & CAPS_LOCK_MASK);
        if newly_pressed_held || caps_toggled {
            return (now_ms >= grace_end).then_some(now_ms);
        }

        // Catch quick modifier taps (e.g., tapping Command alone between two 100 ms polls)
        // once all modifiers held at blackout entry have been released.
        if remaining_held_entry == 0
            && flags_changed_last_ms > self.ignore_flags_changed_until_ms
            && flags_changed_last_ms >= grace_end
        {
            return Some(flags_changed_last_ms);
        }

        None
    }
}

pub struct PlatformSession {
    _wake_assertion: suppression::DisplayWakeAssertion,
}

impl PlatformSession {
    pub fn init() -> PlatformResult<Self> {
        Ok(Self {
            _wake_assertion: suppression::DisplayWakeAssertion::acquire(),
        })
    }
}

pub struct InputMonitor {
    origin: Instant,
    hotkey: Option<hotkey::GlobalBlackoutHotkey>,
    hotkey_error: Option<PlatformError>,
    blackout_entered_ms: AtomicU64,
    stable_last_input_ms: AtomicU64,
    modifiers: Mutex<ModifierTracker>,
}

impl InputMonitor {
    pub fn new() -> Self {
        let (hotkey, hotkey_error) = match hotkey::GlobalBlackoutHotkey::register() {
            Ok(hk) => (Some(hk), None),
            Err(err) => (None, Some(err)),
        };
        let monitor = Self {
            origin: Instant::now(),
            hotkey,
            hotkey_error,
            blackout_entered_ms: AtomicU64::new(0),
            stable_last_input_ms: AtomicU64::new(0),
            modifiers: Mutex::new(ModifierTracker::new(current_modifier_flags())),
        };
        // Seed initial stable timestamp from current OS idle time.
        let (now_ms, raw_last_ms, _) = monitor.sample_raw_input();
        let initial = raw_last_ms.min(now_ms);
        monitor
            .stable_last_input_ms
            .store(initial, Ordering::Release);
        monitor
    }

    pub fn startup_warning(&self) -> Option<PlatformError> {
        self.hotkey_error.clone()
    }

    fn sample_raw_input(&self) -> (u64, u64, InputKind) {
        let now_ms = self.origin.elapsed().as_millis() as u64;
        let state = CGEventSourceStateID::CombinedSessionState;

        let mouse_move_s =
            CGEventSource::seconds_since_last_event_type(state, CGEventType::MouseMoved);
        let mouse_btn_s = [
            CGEventType::LeftMouseDown,
            CGEventType::RightMouseDown,
            CGEventType::OtherMouseDown,
            CGEventType::ScrollWheel,
        ]
        .into_iter()
        .map(|ty| CGEventSource::seconds_since_last_event_type(state, ty))
        .fold(f64::INFINITY, f64::min);
        let key_down_s =
            CGEventSource::seconds_since_last_event_type(state, CGEventType::KeyDown);

        let (min_s, mut kind) = if key_down_s <= mouse_btn_s && key_down_s <= mouse_move_s {
            (key_down_s, InputKind::Keyboard)
        } else if mouse_btn_s <= mouse_move_s {
            (mouse_btn_s, InputKind::MouseButton)
        } else {
            (mouse_move_s, InputKind::MouseMove)
        };
        let mut raw_last_ms = timestamp_from_idle_seconds(now_ms, min_s);

        let cur_flags = current_modifier_flags();
        let flags_changed_s =
            CGEventSource::seconds_since_last_event_type(state, CGEventType::FlagsChanged);
        let flags_changed_last_ms = timestamp_from_idle_seconds(now_ms, flags_changed_s);
        let entered = self.blackout_entered_ms.load(Ordering::Acquire);
        let modifier_input_ms = self
            .modifiers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .observe(now_ms, cur_flags, flags_changed_last_ms, entered);
        if let Some(mod_ms) = modifier_input_ms {
            if mod_ms >= raw_last_ms {
                raw_last_ms = mod_ms;
                kind = InputKind::Keyboard;
            }
        }

        (now_ms, raw_last_ms, kind)
    }

    /// Queries macOS idle time across discrete active-input event types plus safe modifier-key
    /// press detection (excluding `KeyUp` and `⌃⌘W` hotkey releases so releasing `⌃⌘W` never
    /// dismisses blackout, while pressing Command or any other modifier key alone wakes cleanly),
    /// with hysteresis so floating-point clock jitter never triggers false resets.
    pub fn snapshot(&self) -> (u32, u32, InputKind) {
        let (now_ms, raw_last_ms, kind) = self.sample_raw_input();
        let entered = self.blackout_entered_ms.load(Ordering::Acquire);
        let stable = self.stable_last_input_ms.load(Ordering::Acquire);

        // Ignore any input timestamp that occurred before or within the post-blackout grace window.
        let min_new_threshold = if entered != 0 {
            entered.saturating_add(POST_BLACKOUT_GRACE_MS).max(stable.saturating_add(150))
        } else {
            stable.saturating_add(150)
        };

        if raw_last_ms >= min_new_threshold {
            self.stable_last_input_ms
                .store(raw_last_ms, Ordering::Release);
            if entered != 0 {
                self.blackout_entered_ms.store(0, Ordering::Release);
            }
            (now_ms as u32, raw_last_ms as u32, kind)
        } else {
            (now_ms as u32, stable as u32, InputKind::Unknown)
        }
    }

    pub fn peek_now_and_last_input(&self) -> (u32, u32) {
        let now_ms = self.origin.elapsed().as_millis() as u64;
        let stable = self.stable_last_input_ms.load(Ordering::Acquire);
        (now_ms as u32, stable as u32)
    }

    pub fn take_blackout_hotkey(&self) -> bool {
        self.hotkey
            .as_ref()
            .is_some_and(hotkey::GlobalBlackoutHotkey::take_triggered)
    }

    pub fn take_wake_requested(&self) -> bool {
        blackout::take_local_wake_requested()
    }

    pub fn on_blackout_entered(&self) {
        let now_ms = self.origin.elapsed().as_millis() as u64;
        let cur_flags = current_modifier_flags();
        self.blackout_entered_ms.store(now_ms, Ordering::Release);
        self.stable_last_input_ms.store(now_ms, Ordering::Release);
        self.modifiers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_blackout_entered(now_ms, cur_flags);
    }

    pub fn on_blackout_exited(&self) {
        let now_ms = self.origin.elapsed().as_millis() as u64;
        let cur_flags = current_modifier_flags();
        self.blackout_entered_ms.store(0, Ordering::Release);
        self.stable_last_input_ms.store(now_ms, Ordering::Release);
        self.modifiers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_blackout_exited(now_ms, cur_flags);
    }
}

impl Default for InputMonitor {
    fn default() -> Self {
        Self::new()
    }
}

pub struct TrayController {
    inner: tray::TrayController,
}

impl TrayController {
    pub fn install(_cx: &App, paused: bool) -> PlatformResult<Self> {
        Ok(Self {
            inner: tray::TrayController::install(paused)?,
        })
    }

    pub fn sync_state(&self, paused: bool, _cx: &App) {
        self.inner.sync_state(paused);
    }

    /// Re-renders every menu bar string after a locale change.
    pub fn refresh_locale(&self, paused: bool, _cx: &App) {
        self.inner.refresh_locale(paused);
    }

    pub fn take_command(&self) -> Option<TrayCommand> {
        self.inner.take_command()
    }

    pub fn remove(mut self, _cx: &App) {
        self.inner.remove_now();
    }
}

fn native_ns_window(window: &Window) -> Option<Retained<NSWindow>> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(appkit) => {
            let view = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
            view.window()
        }
        _ => None,
    }
}

pub fn show_window(window: &mut Window) {
    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
    if let Some(ns_win) = native_ns_window(window) {
        if ns_win.isMiniaturized() {
            ns_win.deminiaturize(None);
        }
        ns_win.makeKeyAndOrderFront(None);
    }
    window.activate_window();
}

pub fn hide_window(window: &mut Window) {
    if let Some(ns_win) = native_ns_window(window) {
        ns_win.orderOut(None);
    }
}

pub fn is_window_minimized(window: &Window) -> bool {
    native_ns_window(window).is_some_and(|w| w.isMiniaturized())
}

pub fn is_window_visible(window: &Window) -> bool {
    native_ns_window(window).is_some_and(|w| w.isVisible())
}

pub fn is_process_elevated() -> bool {
    false
}

pub fn query_lock_service_status() -> LockServiceStatus {
    LockServiceStatus::NotInstalled
}

pub fn set_lock_service_enabled(_enabled: bool) -> PlatformResult<()> {
    Err(PlatformError::new(ErrorKind::LockServiceUnsupported))
}

pub fn upgrade_to_admin(_config: &mut Config) -> UpgradeResult {
    UpgradeResult::Failed(PlatformError::new(ErrorKind::AdminUnsupported))
}

pub fn downgrade_to_standard(
    _config: &mut Config,
    _instance_guard: &mut Option<InstanceGuard>,
) -> DowngradeResult {
    DowngradeResult::Failed(PlatformError::new(ErrorKind::AdminUnsupported))
}

pub fn show_error_dialog(message: &str) {
    eprintln!("{message}");
}

pub fn entry_point() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    i18n::set_locale(Config::load().language);
    let autostart = args.iter().any(|arg| arg == "--autostart");
    let smoke_test = args.iter().any(|arg| arg == "--smoke-test");

    let instance_guard = if smoke_test {
        None
    } else {
        match InstanceGuard::acquire_or_reveal_existing() {
            Some(guard) => Some(guard),
            None => return,
        }
    };

    if let Err(error) = crate::app::run(LaunchOptions {
        autostart,
        smoke_test,
        instance_guard,
        launch_notice: None,
    }) {
        show_error_dialog(&fill(i18n::t().dialog_startup_failed, &[("error", &error)]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMD: u64 = CGEventFlags::MaskCommand.0;
    const CTRL: u64 = CGEventFlags::MaskControl.0;
    const SHIFT: u64 = CGEventFlags::MaskShift.0;
    const CAPS: u64 = CGEventFlags::MaskAlphaShift.0;

    #[test]
    fn command_tap_between_polls_wakes_blackout() {
        let mut tracker = ModifierTracker::new(0);
        tracker.on_blackout_entered(1_000, 0);

        // Inside grace window: ignored.
        assert_eq!(tracker.observe(1_300, CMD, 1_300, 1_000), None);
        assert_eq!(tracker.observe(1_400, 0, 1_350, 1_000), None);

        // After grace window: quick Command tap (down+up between polls) wakes via FlagsChanged.
        assert_eq!(tracker.observe(1_700, 0, 1_650, 1_000), Some(1_650));
    }

    #[test]
    fn slow_hotkey_release_does_not_wake_but_subsequent_command_does() {
        let mut tracker = ModifierTracker::new(CTRL | CMD);
        tracker.on_blackout_entered(1_000, CTRL | CMD);

        // User holds ⌃⌘ well past the 500 ms grace period.
        assert_eq!(tracker.observe(1_600, CTRL | CMD, 980, 1_000), None);
        assert_eq!(tracker.observe(2_500, CTRL | CMD, 980, 1_000), None);

        // User slowly releases ⌘ then ⌃: must NOT wake.
        assert_eq!(tracker.observe(2_600, CTRL, 2_580, 1_000), None);
        assert_eq!(tracker.observe(2_700, 0, 2_690, 1_000), None);
        // Subsequent poll with stale release timestamp (even with slight jitter) still must NOT wake.
        assert_eq!(tracker.observe(2_800, 0, 2_710, 1_000), None);

        // Now user taps Command alone to wake: wakes immediately!
        assert_eq!(tracker.observe(2_900, CMD, 2_890, 1_000), Some(2_900));
    }

    #[test]
    fn fast_hotkey_release_inside_grace_does_not_wake() {
        let mut tracker = ModifierTracker::new(CTRL | CMD);
        tracker.on_blackout_entered(1_000, CTRL | CMD);

        // Released inside the 500 ms grace period.
        assert_eq!(tracker.observe(1_200, 0, 1_180, 1_000), None);
        assert_eq!(tracker.observe(1_600, 0, 1_180, 1_000), None);

        // Fresh Command tap after grace wakes.
        assert_eq!(tracker.observe(1_700, 0, 1_680, 1_000), Some(1_680));
    }

    #[test]
    fn new_modifier_press_while_hotkey_held_wakes_after_grace() {
        let mut tracker = ModifierTracker::new(CTRL | CMD);
        tracker.on_blackout_entered(1_000, CTRL | CMD);

        assert_eq!(tracker.observe(1_600, CTRL | CMD | SHIFT, 1_590, 1_000), Some(1_600));
    }

    #[test]
    fn latched_capslock_does_not_block_command_wake_and_toggling_caps_wakes() {
        let mut tracker = ModifierTracker::new(CAPS);
        tracker.on_blackout_entered(1_000, CAPS);

        // Quick Command tap wakes even while CapsLock is latched on.
        assert_eq!(tracker.observe(1_700, CAPS, 1_650, 1_000), Some(1_650));

        // Toggling CapsLock off also wakes.
        tracker.on_blackout_entered(2_000, CAPS);
        assert_eq!(tracker.observe(2_600, 0, 2_590, 2_000), Some(2_600));
    }
}
