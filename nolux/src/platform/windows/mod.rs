pub mod autostart;
pub mod blackout;
pub mod instance;
pub mod lock_service;
pub mod lock_worker;
pub mod power_policy;
pub mod session;
pub mod suppression;

pub use blackout::{display_layout, Blackout};
pub use instance::InstanceGuard;
pub use session::{is_process_elevated, SessionLockWatcher};
pub use suppression::SuppressionMonitor;

use crate::config::Config;
use crate::i18n::{self, fill, Locale};
use crate::platform::{
    DowngradeResult, ErrorKind, LaunchNotice, LaunchOptions, LockServiceStatus, PlatformError,
    PlatformKind, PlatformResult, TrayCommand, UpgradeResult,
};
use crate::state::InputKind;
use gpui::{App, TrayEvent, TrayIconData, TrayIconOptions, TrayMenuItem, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use windows::Win32::Foundation::{CloseHandle, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const KIND: PlatformKind = PlatformKind::Windows;
pub const SUPPORTS_ADMIN_LOCK_SERVICE: bool = true;
pub const GLOBAL_BLACKOUT_HOTKEY_LABEL: Option<&str> = None;
pub const MONO_FONT_FAMILY: &str = "Cascadia Mono";

/// UI font per locale, so CJK text uses the correct regional glyph forms
/// (Simplified Chinese vs Japanese) and Latin text uses the native Windows UI face.
pub fn ui_font_family(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "Segoe UI",
        Locale::Zh => "Microsoft YaHei UI",
        Locale::Ja => "Yu Gothic UI",
    }
}

static LAST_INPUT_KIND: AtomicU8 = AtomicU8::new(0);

pub struct PlatformSession;

impl PlatformSession {
    pub fn init() -> PlatformResult<Self> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            blackout::register_blackout_class(Some(blackout_wnd_proc))
                .map_err(PlatformError::wrap(ErrorKind::GraphicsInit))?;
            // Prevent the legacy Windows saver and unlocked display timeout from racing us.
            SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED);
        }
        Ok(Self)
    }
}

impl Drop for PlatformSession {
    fn drop(&mut self) {
        unsafe {
            SetThreadExecutionState(ES_CONTINUOUS);
        }
    }
}

pub struct InputMonitor {
    mouse_hook: HHOOK,
    keyboard_hook: HHOOK,
}

impl InputMonitor {
    pub fn new() -> Self {
        let (mouse_hook, keyboard_hook) = unsafe { install_input_hooks() };
        Self {
            mouse_hook,
            keyboard_hook,
        }
    }

    pub fn is_healthy(&self) -> bool {
        !self.mouse_hook.0.is_null() && !self.keyboard_hook.0.is_null()
    }

    pub fn startup_warning(&self) -> Option<PlatformError> {
        (!self.is_healthy()).then(|| PlatformError::new(ErrorKind::InputHooks))
    }

    pub fn snapshot(&self) -> (u32, u32, InputKind) {
        let now = unsafe { GetTickCount() };
        let mut info = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: now,
        };
        unsafe {
            let _ = GetLastInputInfo(&mut info);
        }
        let kind = match LAST_INPUT_KIND.swap(0, Ordering::Relaxed) {
            1 => InputKind::MouseMove,
            2 => InputKind::MouseButton,
            3 => InputKind::Keyboard,
            _ => InputKind::Unknown,
        };
        (now, info.dwTime, kind)
    }

    pub fn peek_now_and_last_input(&self) -> (u32, u32) {
        let now = unsafe { GetTickCount() };
        let mut info = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: now,
        };
        unsafe {
            let _ = GetLastInputInfo(&mut info);
        }
        (now, info.dwTime)
    }

    pub fn take_blackout_hotkey(&self) -> bool {
        false
    }

    pub fn take_wake_requested(&self) -> bool {
        false
    }

    pub fn on_blackout_entered(&self) {}

    pub fn on_blackout_exited(&self) {}
}

impl Drop for InputMonitor {
    fn drop(&mut self) {
        unsafe {
            if !self.mouse_hook.0.is_null() {
                let _ = UnhookWindowsHookEx(self.mouse_hook);
            }
            if !self.keyboard_hook.0.is_null() {
                let _ = UnhookWindowsHookEx(self.keyboard_hook);
            }
        }
    }
}

fn build_tray_menu(paused: bool) -> Vec<TrayMenuItem> {
    let t = i18n::t();
    vec![
        TrayMenuItem::status(if paused {
            t.tray_status_paused
        } else {
            t.tray_status_monitoring
        }),
        TrayMenuItem::action("show", t.tray_show),
        TrayMenuItem::action("black-now", t.tray_black_out),
        TrayMenuItem::action(
            "toggle-pause",
            if paused { t.tray_resume } else { t.tray_pause },
        ),
        TrayMenuItem::separator(),
        TrayMenuItem::action("quit", t.tray_quit),
    ]
}

pub struct TrayController {
    pending: Arc<AtomicU8>,
}

impl TrayController {
    pub fn install(cx: &App, paused: bool) -> PlatformResult<Self> {
        let icon = TrayIconData::from_image_bytes(include_bytes!("../../../assets/nolux-tray.png"))
            .map_err(PlatformError::wrap(ErrorKind::TrayInit))?;
        cx.set_tray_icon(TrayIconOptions {
            icon,
            tooltip: i18n::t().app_title.into(),
            menu: build_tray_menu(paused),
            menu_on_left_click: false,
        })
        .map_err(PlatformError::wrap(ErrorKind::TrayInit))?;

        let pending = Arc::new(AtomicU8::new(0));
        let pending_cb = Arc::clone(&pending);
        cx.on_tray_event(move |event, _cx| {
            let code = match event {
                TrayEvent::LeftClick | TrayEvent::DoubleClick => 1,
                TrayEvent::MenuItem(id) => match id.as_ref() {
                    "show" => 1,
                    "black-now" => 2,
                    "toggle-pause" => 3,
                    "quit" => 4,
                    _ => 0,
                },
                TrayEvent::RightClick => 0,
            };
            if code != 0 {
                pending_cb.store(code, Ordering::Release);
            }
        });

        Ok(Self { pending })
    }

    /// Rebuilds the menu for the current pause state and locale.
    pub fn sync_state(&self, paused: bool, cx: &App) {
        let _ = cx.update_tray_menu(build_tray_menu(paused));
    }

    /// Re-renders every tray string after a locale change.
    pub fn refresh_locale(&self, paused: bool, cx: &App) {
        let _ = cx.update_tray_tooltip(i18n::t().app_title);
        self.sync_state(paused, cx);
    }

    pub fn take_command(&self) -> Option<TrayCommand> {
        match self.pending.swap(0, Ordering::AcqRel) {
            1 => Some(TrayCommand::Show),
            2 => Some(TrayCommand::BlackNow),
            3 => Some(TrayCommand::TogglePause),
            4 => Some(TrayCommand::Quit),
            _ => None,
        }
    }

    pub fn remove(self, cx: &App) {
        cx.remove_tray_icon();
    }
}

pub fn show_window(window: &mut Window) {
    window.set_cloaked(false);
    if let Some(hwnd) = native_hwnd(window) {
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
        }
    }
    window.show();
    window.activate_window();
}

pub fn hide_window(window: &mut Window) {
    if let Some(hwnd) = native_hwnd(window) {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    } else {
        window.hide();
    }
}

pub fn is_window_minimized(window: &Window) -> bool {
    native_hwnd(window).is_some_and(|hwnd| unsafe { IsIconic(hwnd).as_bool() })
}

pub fn is_window_visible(window: &Window) -> bool {
    native_hwnd(window).is_some_and(|hwnd| unsafe { IsWindowVisible(hwnd).as_bool() })
}

pub fn query_lock_service_status() -> LockServiceStatus {
    lock_service::query_status()
}

pub fn set_lock_service_enabled(enabled: bool) -> PlatformResult<()> {
    if enabled {
        lock_service::install_and_start_service()
    } else {
        lock_service::uninstall_service()
    }
}

pub fn upgrade_to_admin(config: &mut Config) -> UpgradeResult {
    if is_process_elevated() {
        return match lock_service::install_and_start_service() {
            Ok(()) => {
                config.admin_mode = true;
                config.save();
                let autostart_enabled =
                    autostart::migrate_to_admin_mode().unwrap_or_else(|_| autostart::is_enabled());
                instance::replace_non_admin_instances(None);
                UpgradeResult::CompletedInline { autostart_enabled }
            }
            Err(error) => UpgradeResult::Failed(error),
        };
    }

    let pid = unsafe { GetCurrentProcessId() };
    let params = format!("--upgrade-admin --replace-pid {pid}");
    match session::launch_self_elevated(&params, SW_SHOWNORMAL.0) {
        Ok(handle) => {
            unsafe {
                let _ = CloseHandle(handle);
            }
            UpgradeResult::HandoffStarted
        }
        Err(session::ElevationLaunchError::Cancelled) => UpgradeResult::Cancelled,
        Err(session::ElevationLaunchError::Failed(error)) => UpgradeResult::Failed(error),
    }
}

pub fn downgrade_to_standard(
    config: &mut Config,
    instance_guard: &mut Option<InstanceGuard>,
) -> DowngradeResult {
    if let Err(error) = lock_service::uninstall_service() {
        return DowngradeResult::Failed(error);
    }
    if let Err(error) = autostart::migrate_to_standard_mode() {
        return DowngradeResult::Failed(error);
    }

    config.admin_mode = false;
    config.save();
    *instance_guard = None;

    match session::launch_self_as_standard_user("--downgraded") {
        Ok(()) => DowngradeResult::Relaunched,
        Err(error) => {
            *instance_guard = InstanceGuard::acquire_or_reveal_existing();
            DowngradeResult::RevertedNeedsManualRestart(error)
        }
    }
}

pub fn show_error_dialog(message: &str) {
    let text = session::to_wide(message);
    let caption = session::to_wide(i18n::t().app_title);
    unsafe {
        MessageBoxW(
            None,
            windows::core::PCWSTR(text.as_ptr()),
            windows::core::PCWSTR(caption.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn show_startup_failure(error: &str) {
    show_error_dialog(&fill(i18n::t().dialog_startup_failed, &[("error", &error)]));
}

pub fn entry_point() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if has_flag(&args, "--service") {
        std::process::exit(lock_service::run_service());
    }
    if has_flag(&args, "--lock-worker") {
        std::process::exit(lock_worker::run_lock_worker());
    }

    // The UI language must be known before any dialog or tray text is produced.
    let config = Config::load();
    i18n::set_locale(config.language);

    let autostart = has_flag(&args, "--autostart");
    let smoke_test = has_flag(&args, "--smoke-test");
    let upgrade_admin = has_flag(&args, "--upgrade-admin");
    let downgraded = has_flag(&args, "--downgraded");
    let replace_pid = parse_u32_arg(&args, "--replace-pid");

    if upgrade_admin {
        run_upgrade_to_admin(replace_pid, autostart);
        return;
    }

    if !smoke_test && instance::reveal_if_already_running() {
        return;
    }

    let mut launch_notice = downgraded.then_some(LaunchNotice::Downgraded);

    if !smoke_test && config.admin_mode && !is_process_elevated() {
        let forward = if autostart { "--autostart" } else { "" };
        let show = if autostart {
            SW_HIDE.0
        } else {
            SW_SHOWNORMAL.0
        };
        match session::launch_self_elevated(forward, show) {
            Ok(handle) => {
                unsafe {
                    let _ = CloseHandle(handle);
                }
                return;
            }
            Err(session::ElevationLaunchError::Cancelled) => {
                launch_notice = Some(LaunchNotice::ElevationCancelled);
            }
            Err(session::ElevationLaunchError::Failed(error)) => {
                launch_notice = Some(LaunchNotice::ElevationFailed(error));
            }
        }
    }

    let instance_guard = if smoke_test {
        None
    } else {
        match InstanceGuard::acquire_or_reveal_existing() {
            Some(guard) => Some(guard),
            None => return,
        }
    };

    if !smoke_test && config.admin_mode && is_process_elevated()
        && lock_service::query_status() == LockServiceStatus::NeedsPathUpdate
    {
        let _ = lock_service::install_and_start_service();
    }

    if let Err(error) = crate::app::run(LaunchOptions {
        autostart,
        smoke_test,
        instance_guard,
        launch_notice,
    }) {
        show_startup_failure(&error);
    }
}

fn run_upgrade_to_admin(replace_pid: Option<u32>, autostart: bool) {
    if !is_process_elevated() {
        show_error_dialog(i18n::t().dialog_upgrade_needs_admin);
        std::process::exit(1);
    }

    session::append_lock_log(&format!(
        "upgrade-admin started (replace_pid={replace_pid:?})"
    ));

    if let Err(error) = lock_service::install_and_start_service() {
        session::append_lock_log(&format!("upgrade-admin service install failed: {error}"));
        show_error_dialog(&fill(
            i18n::t().dialog_service_install_failed,
            &[("error", &error.localized())],
        ));
        std::process::exit(1);
    }

    let mut config = Config::load();
    config.admin_mode = true;
    config.save();

    let autostart_migrated = match autostart::migrate_to_admin_mode() {
        Ok(migrated) => migrated,
        Err(error) => {
            session::append_lock_log(&format!("upgrade-admin autostart migration warning: {error}"));
            false
        }
    };

    instance::replace_non_admin_instances(replace_pid);

    let Some(instance_guard) = InstanceGuard::acquire_or_reveal_existing() else {
        session::append_lock_log("upgrade-admin: another elevated instance is already active");
        return;
    };

    session::append_lock_log("upgrade-admin completed; launching elevated dashboard");
    if let Err(error) = crate::app::run(LaunchOptions {
        autostart,
        smoke_test: false,
        instance_guard: Some(instance_guard),
        launch_notice: Some(LaunchNotice::AdminModeActivated { autostart_migrated }),
    }) {
        show_startup_failure(&error);
    }
}

fn native_hwnd(window: &Window) -> Option<HWND> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

unsafe fn install_input_hooks() -> (HHOOK, HHOOK) {
    let instance = GetModuleHandleW(None).unwrap_or_default();
    let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), HINSTANCE(instance.0), 0)
        .unwrap_or_default();
    let keyboard = SetWindowsHookExW(
        WH_KEYBOARD_LL,
        Some(keyboard_hook_proc),
        HINSTANCE(instance.0),
        0,
    )
    .unwrap_or_default();
    (mouse, keyboard)
}

unsafe extern "system" fn blackout_wnd_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Some(result) = blackout::handle_topmost_windowpos(message, lparam) {
        return result;
    }
    match message {
        WM_SETCURSOR => {
            SetCursor(None);
            LRESULT(1)
        }
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kind = match wparam.0 as u32 {
            WM_MOUSEMOVE => 1,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL => 2,
            _ => 0,
        };
        if kind != 0 {
            LAST_INPUT_KIND.store(kind, Ordering::Relaxed);
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn keyboard_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        LAST_INPUT_KIND.store(3, Ordering::Relaxed);
    }
    CallNextHookEx(None, code, wparam, lparam)
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|arg| arg == flag)
}

fn parse_u32_arg(args: &[String], flag: &str) -> Option<u32> {
    args.windows(2)
        .find(|pair| pair[0] == flag)
        .and_then(|pair| pair[1].parse::<u32>().ok())
}
