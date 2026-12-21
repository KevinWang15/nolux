use super::blackout::{display_layout, handle_topmost_windowpos, register_blackout_class, Blackout};
use super::session::{
    active_input_desktop_name, append_lock_log, attach_to_input_desktop, close_desktop_handle,
    current_session_id, current_thread_desktop_name, is_session_locked, is_token_ui_access,
    to_wide,
};
use crate::config::Config;
use crate::platform::{ErrorKind, PlatformResult};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, HANDLE, HWND, LPARAM, LRESULT, POINT, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED};
use windows::Win32::System::RemoteDesktop::WTS_CURRENT_SESSION;
use windows::Win32::System::StationsAndDesktops::HDESK;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    OpenEventW, WaitForSingleObject, SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DispatchMessageW, GetCursorPos, MsgWaitForMultipleObjects, PeekMessageW,
    SetCursor, TranslateMessage, MSG, PM_REMOVE, QS_ALLINPUT, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_POINTERDOWN,
    WM_RBUTTONDOWN, WM_SETCURSOR, WM_SYSKEYDOWN,
};

/// Exit code signalling `NoluxService` that the active locked desktop switched
/// (e.g. Windows 10/11 `Default` LockApp curtain <-> `Winlogon` LogonUI sign-in)
/// after D3D11/DXGI already ran on the old desktop, so a fresh worker should
/// respawn immediately on the new active desktop.
pub const EXIT_CODE_DESKTOP_SWITCH: u32 = 2;

const STARTUP_SETTLE_DELAY: Duration = Duration::from_secs(2);
const WAKE_GRACE_MS: u64 = crate::state::BLACKOUT_WAKE_GRACE_MS as u64;
const CURSOR_WAKE_THRESHOLD_PX: i32 = 4;

static WAKE_REQUESTED: AtomicBool = AtomicBool::new(false);
static WORKER_ELAPSED_MS: AtomicU64 = AtomicU64::new(0);
static WAKE_GRACE_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static BLACKOUT_CURSOR_X: AtomicI32 = AtomicI32::new(0);
static BLACKOUT_CURSOR_Y: AtomicI32 = AtomicI32::new(0);

fn is_supported_lock_desktop(name: &str) -> bool {
    name.eq_ignore_ascii_case("Winlogon") || name.eq_ignore_ascii_case("Default")
}

pub fn run_lock_worker() -> i32 {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Prevent Windows native `.scr` screensavers from launching over the lock screen
        // even when no desktop user process is running.
        let _ = SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED);
    }

    let stop_event_name = parse_arg_value("--stop-event");
    let stop_event = stop_event_name.as_deref().and_then(open_stop_event);

    // Attach immediately to whichever input desktop is active for the locked session
    // BEFORE creating any windows or D3D11 devices:
    // - Windows 10/11 Lock Screen curtain (`LockApp.exe`) lives on `Default` (`ZBID_LOCK`).
    // - Sign-In / Password screen (`LogonUI.exe`) lives on `Winlogon`.
    // With `TokenUIAccess = 1`, our `WS_EX_TOPMOST` blackout surface sits in `ZBID_UIACCESS`,
    // strictly above both `LockApp.exe` and `LogonUI.exe`.
    let mut attached_desktop: Option<HDESK> = None;
    let mut attached_desktop_name = current_thread_desktop_name().unwrap_or_else(|| "?".to_string());
    if let Some(input_name) = active_input_desktop_name() {
        if is_supported_lock_desktop(&input_name)
            && !input_name.eq_ignore_ascii_case(&attached_desktop_name)
        {
            match attach_to_input_desktop() {
                Ok((hdesk, name)) => {
                    attached_desktop = Some(hdesk);
                    attached_desktop_name = name;
                }
                Err(error) => {
                    append_lock_log(&format!("lock-worker initial desktop attach failed: {error}"));
                }
            }
        }
    }

    let session_id = current_session_id()
        .map(|s| s.to_string())
        .unwrap_or_else(|| "?".to_string());
    let ui_access = is_token_ui_access();
    let mut config = Config::load();
    let (init_now, init_last_input) = input_snapshot();

    append_lock_log(&format!(
        "lock-worker start: session={session_id} desktop='{attached_desktop_name}' ui_access={ui_access} last_input_ok={} timeout_s={} paused={}",
        init_last_input.is_some(),
        config.timeout_ms / 1_000,
        config.paused
    ));

    if let Err(error) = unsafe { register_blackout_class(Some(lock_blackout_wnd_proc)) } {
        append_lock_log(&format!("lock-worker failed to register blackout class: {error}"));
        cleanup_worker(stop_event, attached_desktop);
        return 1;
    }

    let started_at = Instant::now();
    let mut last_config_reload = Instant::now();
    let mut last_black_refresh = Instant::now();
    let mut next_black_attempt: Option<Instant> = None;

    let mut prev_last_input = init_last_input;
    // Start idle tracking from worker startup so stale pre-lock idle never snaps immediately.
    let mut last_activity_tick = init_now;
    let mut prev_cursor = cursor_pos();

    let mut blackout: Option<Blackout> = None;
    let mut blackout_last_input = init_last_input;
    let mut current_layout = display_layout();
    let mut exit_code: i32 = 0;

    loop {
        WORKER_ELAPSED_MS.store(started_at.elapsed().as_millis() as u64, Ordering::Relaxed);
        pump_messages();

        if is_stop_signaled(stop_event) {
            append_lock_log("lock-worker stop event signaled");
            break;
        }

        // Follow locked desktop transitions cleanly (`Default` LockApp curtain <-> `Winlogon` LogonUI).
        if let Some(input_name) = active_input_desktop_name() {
            if is_supported_lock_desktop(&input_name)
                && !input_name.eq_ignore_ascii_case(&attached_desktop_name)
            {
                if blackout.take().is_some() {
                    append_lock_log(&format!(
                        "lock-worker dropped blackout for desktop switch '{attached_desktop_name}' -> '{input_name}'"
                    ));
                    pump_messages();
                }
                match attach_to_input_desktop() {
                    Ok((new_desk, new_name)) => {
                        let prev = attached_desktop.replace(new_desk);
                        close_desktop_handle(prev);
                        append_lock_log(&format!(
                            "lock-worker switched desktop: '{attached_desktop_name}' -> '{new_name}'"
                        ));
                        attached_desktop_name = new_name;
                        let (switch_now, switch_input) = input_snapshot();
                        last_activity_tick = switch_now;
                        if switch_input.is_some() {
                            prev_last_input = switch_input;
                        }
                        prev_cursor = cursor_pos();
                        current_layout = display_layout();
                    }
                    Err(error) => {
                        // D3D11/DXGI may retain thread desktop state; exit with EXIT_CODE_DESKTOP_SWITCH
                        // so `NoluxService` immediately respawns a clean worker on the new desktop.
                        append_lock_log(&format!(
                            "lock-worker requesting respawn for desktop '{input_name}': {error}"
                        ));
                        exit_code = EXIT_CODE_DESKTOP_SWITCH as i32;
                        break;
                    }
                }
            }
        }

        if last_config_reload.elapsed() >= Duration::from_secs(1) {
            // Belt-and-suspenders: never remain active if Windows reports the session unlocked.
            if is_session_locked(WTS_CURRENT_SESSION) == Some(false) {
                append_lock_log("lock-worker exiting: WTS reports session unlocked");
                break;
            }
            config = Config::load();
            last_config_reload = Instant::now();
            if config.paused && blackout.is_some() {
                blackout = None;
                append_lock_log("lock-worker paused via config; exited blackout");
            }
        }

        let (now, last_input) = input_snapshot();
        let cur_pos = cursor_pos();
        let cursor_moved = cursor_moved_beyond(prev_cursor, cur_pos, CURSOR_WAKE_THRESHOLD_PX);
        let input_changed = match (last_input, prev_last_input) {
            (Some(cur), Some(prev)) => cur != prev,
            _ => false,
        };
        if last_input.is_some() {
            prev_last_input = last_input;
        }
        if cursor_moved {
            prev_cursor = cur_pos;
        }

        if let Some(active) = &mut blackout {
            let past_grace = past_wake_grace();
            let wake_from_wnd = WAKE_REQUESTED.swap(false, Ordering::Relaxed) && past_grace;
            if !past_grace {
                // Absorb any residual mouse/keyboard activity during the 0.5s post-entry grace
                // window so it never triggers an immediate or delayed wake when grace expires.
                if last_input.is_some() {
                    blackout_last_input = last_input;
                }
                BLACKOUT_CURSOR_X.store(cur_pos.x, Ordering::Relaxed);
                BLACKOUT_CURSOR_Y.store(cur_pos.y, Ordering::Relaxed);
            }
            let wake_from_input = past_grace
                && match (last_input, blackout_last_input) {
                    (Some(cur), Some(base)) => cur != base,
                    _ => false,
                };
            let wake_from_cursor = past_grace
                && cursor_moved_beyond(
                    POINT {
                        x: BLACKOUT_CURSOR_X.load(Ordering::Relaxed),
                        y: BLACKOUT_CURSOR_Y.load(Ordering::Relaxed),
                    },
                    cur_pos,
                    CURSOR_WAKE_THRESHOLD_PX,
                );

            if wake_from_wnd || wake_from_input || wake_from_cursor {
                drop(blackout.take());
                last_activity_tick = now;
                prev_cursor = cur_pos;
                append_lock_log(&format!(
                    "lock-worker exited blackout on '{attached_desktop_name}' (wnd={wake_from_wnd} input={wake_from_input} cursor={wake_from_cursor})"
                ));
            } else if last_black_refresh.elapsed() >= Duration::from_millis(500) {
                let new_layout = display_layout();
                let mut needs_rebuild = new_layout != current_layout;
                if !needs_rebuild {
                    match active.refresh() {
                        Ok(()) => {}
                        Err(error) if error.kind == ErrorKind::BlackoutPresent => {
                            append_lock_log(&format!(
                                "lock-worker surface lost on '{attached_desktop_name}' ({error}); rebuilding"
                            ));
                            needs_rebuild = true;
                        }
                        Err(error) => {
                            append_lock_log(&format!("lock-worker blackout refresh failed: {error}"));
                            blackout = None;
                            next_black_attempt = Some(Instant::now() + Duration::from_secs(10));
                        }
                    }
                }
                if needs_rebuild {
                    blackout = None;
                    match enter_lock_blackout(&started_at) {
                        Ok(session) => {
                            append_lock_log(&format!(
                                "lock-worker rebuilt blackout on '{attached_desktop_name}': {}",
                                session.blackout.report()
                            ));
                            blackout = Some(session.blackout);
                            blackout_last_input = session.last_input;
                            current_layout = session.layout;
                        }
                        Err(error) => {
                            append_lock_log(&format!(
                                "lock-worker failed to rebuild blackout: {error}"
                            ));
                            current_layout = new_layout;
                            next_black_attempt = Some(Instant::now() + Duration::from_secs(1));
                        }
                    }
                }
                last_black_refresh = Instant::now();
            } else {
                active.ensure_topmost();
            }
        } else {
            if input_changed || cursor_moved {
                last_activity_tick = now;
            }
            let idle_ms = now.wrapping_sub(last_activity_tick);
            let settled = started_at.elapsed() >= STARTUP_SETTLE_DELAY;
            let retry_ok = next_black_attempt.is_none_or(|t| Instant::now() >= t);

            if !config.paused && settled && retry_ok && idle_ms >= config.timeout_ms {
                if is_session_locked(WTS_CURRENT_SESSION) == Some(false) {
                    append_lock_log("lock-worker skipping blackout: WTS reports session unlocked");
                    break;
                }
                match enter_lock_blackout(&started_at) {
                    Ok(session) => {
                        append_lock_log(&format!(
                            "lock-worker entered blackout on '{attached_desktop_name}' (idle_ms={idle_ms}): {}",
                            session.blackout.report()
                        ));
                        blackout = Some(session.blackout);
                        blackout_last_input = session.last_input;
                        if session.last_input.is_some() {
                            prev_last_input = session.last_input;
                        }
                        current_layout = session.layout;
                        last_black_refresh = Instant::now();
                        next_black_attempt = None;
                    }
                    Err(error) => {
                        append_lock_log(&format!("lock-worker blackout creation failed: {error}"));
                        next_black_attempt = Some(Instant::now() + Duration::from_secs(10));
                    }
                }
            }
        }

        wait_for_event_or_message(stop_event, 100);
    }

    drop(blackout);
    cleanup_worker(stop_event, attached_desktop);
    append_lock_log(&format!("lock-worker exited cleanly (code={exit_code})"));
    exit_code
}

fn cleanup_worker(stop_event: Option<HANDLE>, attached_desktop: Option<HDESK>) {
    unsafe {
        let _ = SetThreadExecutionState(ES_CONTINUOUS);
    }
    close_handle(stop_event);
    close_desktop_handle(attached_desktop);
}

struct LockBlackoutSession {
    blackout: Blackout,
    last_input: Option<u32>,
    layout: Vec<(i32, i32, i32, i32)>,
}

fn enter_lock_blackout(started_at: &Instant) -> PlatformResult<LockBlackoutSession> {
    let init_elapsed = started_at.elapsed().as_millis() as u64;
    WORKER_ELAPSED_MS.store(init_elapsed, Ordering::Relaxed);
    WAKE_GRACE_UNTIL_MS.store(
        init_elapsed.saturating_add(WAKE_GRACE_MS),
        Ordering::Relaxed,
    );
    WAKE_REQUESTED.store(false, Ordering::Relaxed);

    let blackout = Blackout::new()?;
    // Start the full 0.5s grace window AFTER the black surfaces are actually shown.
    let pos = cursor_pos();
    BLACKOUT_CURSOR_X.store(pos.x, Ordering::Relaxed);
    BLACKOUT_CURSOR_Y.store(pos.y, Ordering::Relaxed);
    let shown_elapsed = started_at.elapsed().as_millis() as u64;
    WORKER_ELAPSED_MS.store(shown_elapsed, Ordering::Relaxed);
    WAKE_GRACE_UNTIL_MS.store(
        shown_elapsed.saturating_add(WAKE_GRACE_MS),
        Ordering::Relaxed,
    );
    WAKE_REQUESTED.store(false, Ordering::Relaxed);

    let (_, last_input) = input_snapshot();
    let layout = display_layout();
    Ok(LockBlackoutSession {
        blackout,
        last_input,
        layout,
    })
}

fn past_wake_grace() -> bool {
    WORKER_ELAPSED_MS.load(Ordering::Relaxed) >= WAKE_GRACE_UNTIL_MS.load(Ordering::Relaxed)
}

fn parse_arg_value(flag: &str) -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == flag {
            return args.next();
        }
    }
    None
}

fn open_stop_event(name: &str) -> Option<HANDLE> {
    let wide = to_wide(name);
    unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(wide.as_ptr())).ok() }
}

fn close_handle(handle: Option<HANDLE>) {
    if let Some(h) = handle {
        unsafe {
            let _ = CloseHandle(h);
        }
    }
}

fn is_stop_signaled(stop_event: Option<HANDLE>) -> bool {
    stop_event.is_some_and(|h| unsafe { WaitForSingleObject(h, 0) == WAIT_OBJECT_0 })
}

fn wait_for_event_or_message(stop_event: Option<HANDLE>, timeout_ms: u32) {
    unsafe {
        if let Some(handle) = stop_event {
            let handles = [handle];
            let _ = MsgWaitForMultipleObjects(Some(&handles), false, timeout_ms, QS_ALLINPUT);
        } else {
            let _ = MsgWaitForMultipleObjects(None, false, timeout_ms, QS_ALLINPUT);
        }
    }
}

fn pump_messages() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn input_snapshot() -> (u32, Option<u32>) {
    let now = unsafe { GetTickCount() };
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    let ok = unsafe { GetLastInputInfo(&mut info).as_bool() };
    (now, ok.then_some(info.dwTime))
}

fn cursor_pos() -> POINT {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    pt
}

fn cursor_moved_beyond(a: POINT, b: POINT, threshold: i32) -> bool {
    let dx = (a.x - b.x).abs();
    let dy = (a.y - b.y).abs();
    dx >= threshold || dy >= threshold
}

unsafe extern "system" fn lock_blackout_wnd_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Some(result) = handle_topmost_windowpos(message, lparam) {
        return result;
    }
    match message {
        WM_SETCURSOR => {
            SetCursor(None);
            LRESULT(1)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL
        | WM_KEYDOWN | WM_SYSKEYDOWN | WM_POINTERDOWN => {
            if past_wake_grace() {
                WAKE_REQUESTED.store(true, Ordering::Relaxed);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if past_wake_grace() {
                let cur = cursor_pos();
                let origin = POINT {
                    x: BLACKOUT_CURSOR_X.load(Ordering::Relaxed),
                    y: BLACKOUT_CURSOR_Y.load(Ordering::Relaxed),
                };
                if cursor_moved_beyond(origin, cur, CURSOR_WAKE_THRESHOLD_PX) {
                    WAKE_REQUESTED.store(true, Ordering::Relaxed);
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}
