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
use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType};
use objc2_foundation::MainThreadMarker;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicU64, Ordering};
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

        let (min_s, kind) = if key_down_s <= mouse_btn_s && key_down_s <= mouse_move_s {
            (key_down_s, InputKind::Keyboard)
        } else if mouse_btn_s <= mouse_move_s {
            (mouse_btn_s, InputKind::MouseButton)
        } else {
            (mouse_move_s, InputKind::MouseMove)
        };

        let idle_ms = if min_s.is_finite() && min_s >= 0.0 {
            (min_s * 1_000.0).min(u32::MAX as f64) as u64
        } else {
            0
        };
        (now_ms, now_ms.saturating_sub(idle_ms), kind)
    }

    /// Queries macOS idle time across discrete active-input event types ONLY
    /// (excluding `KeyUp` and `FlagsChanged` so releasing `⌃⌘W` never dismisses blackout),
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
        self.blackout_entered_ms.store(now_ms, Ordering::Release);
        self.stable_last_input_ms.store(now_ms, Ordering::Release);
    }

    pub fn on_blackout_exited(&self) {
        let now_ms = self.origin.elapsed().as_millis() as u64;
        self.blackout_entered_ms.store(0, Ordering::Release);
        self.stable_last_input_ms.store(now_ms, Ordering::Release);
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
