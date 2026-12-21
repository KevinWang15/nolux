use std::fs::{self, OpenOptions};
use crate::platform::{current_exe, ErrorKind, PlatformError, PlatformResult};
use std::io::Write;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::{w, Error, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_CANCELLED, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::Security::{
    DuplicateTokenEx, GetTokenInformation, SecurityImpersonation, TokenElevation, TokenPrimary,
    TokenUIAccess, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    ProcessIdToSessionId, WTSActive, WTSConnected, WTSFreeMemory, WTSQuerySessionInformationW,
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, WTSSessionInfoEx,
    NOTIFY_FOR_THIS_SESSION, WTSINFOEXW, WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION,
    WTS_SESSIONSTATE_LOCK, WTS_SESSIONSTATE_UNLOCK,
};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, GetThreadDesktop, GetUserObjectInformationW, OpenInputDesktop, SetThreadDesktop,
    DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, HDESK, UOI_NAME,
};
use windows::Win32::System::Threading::{
    CreateProcessWithTokenW, GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId,
    OpenProcess, OpenProcessToken, LOGON_WITH_PROFILE, PROCESS_CREATION_FLAGS,
    PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetShellWindow,
    GetWindowThreadProcessId, PostMessageW, PostQuitMessage, RegisterClassW, TranslateMessage, MSG,
    SW_SHOWNORMAL, WINDOW_EX_STYLE, WM_CLOSE, WM_DESTROY, WM_WTSSESSION_CHANGE, WNDCLASSW,
    WS_OVERLAPPED, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};

const SESSION_WATCHER_CLASS: PCWSTR = w!("Nolux.SessionWatcher");
const MAX_LOCK_LOG_BYTES: u64 = 64 * 1024;

static WATCHER_LOCKED: AtomicBool = AtomicBool::new(false);
static WATCHER_UNLOCK_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub unsafe fn wide_ptr_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *ptr.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
}

pub fn is_handle_elevated(process_handle: HANDLE) -> Option<bool> {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(process_handle, TOKEN_QUERY, &mut token).is_err() {
            return None;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut returned = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut _),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok.then_some(elevation.TokenIsElevated != 0)
    }
}

pub fn is_process_elevated() -> bool {
    is_handle_elevated(unsafe { GetCurrentProcess() }).unwrap_or(false)
}

pub fn is_pid_elevated(pid: u32) -> Option<bool> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let elevated = is_handle_elevated(handle);
        let _ = CloseHandle(handle);
        elevated
    }
}

pub fn is_token_ui_access() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut ui_access: u32 = 0;
        let mut returned = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenUIAccess,
            Some(&mut ui_access as *mut _ as *mut _),
            size_of::<u32>() as u32,
            &mut returned,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && ui_access != 0
    }
}

pub fn pid_session_id(pid: u32) -> Option<u32> {
    unsafe {
        let mut session_id = 0u32;
        ProcessIdToSessionId(pid, &mut session_id)
            .ok()
            .map(|_| session_id)
    }
}

pub fn current_session_id() -> Option<u32> {
    pid_session_id(unsafe { GetCurrentProcessId() })
}

/// Returns `Some(true)` if the session is locked or at the pre-logon sign-in screen,
/// `Some(false)` if actively unlocked, or `None` if Windows cannot determine it.
pub fn is_session_locked(session_id: u32) -> Option<bool> {
    unsafe {
        let mut buffer = PWSTR::null();
        let mut bytes = 0u32;
        if WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            session_id,
            WTSSessionInfoEx,
            &mut buffer,
            &mut bytes,
        )
        .is_err()
        {
            return None;
        }
        if buffer.0.is_null() || (bytes as usize) < size_of::<WTSINFOEXW>() {
            if !buffer.0.is_null() {
                WTSFreeMemory(buffer.0 as *mut _);
            }
            return None;
        }
        let info = *(buffer.0 as *const WTSINFOEXW);
        WTSFreeMemory(buffer.0 as *mut _);
        if info.Level != 1 {
            return None;
        }
        let level1 = info.Data.WTSInfoExLevel1;
        if level1.SessionState == WTSConnected || level1.UserName[0] == 0 {
            return Some(true);
        }
        if level1.SessionState == WTSActive {
            if level1.SessionFlags == WTS_SESSIONSTATE_LOCK as i32 {
                return Some(true);
            }
            if level1.SessionFlags == WTS_SESSIONSTATE_UNLOCK as i32 {
                return Some(false);
            }
        }
        None
    }
}

pub fn is_current_session_locked() -> bool {
    is_session_locked(WTS_CURRENT_SESSION).unwrap_or(false)
}

fn desktop_name(desktop: HDESK) -> Option<String> {
    unsafe {
        let mut needed = 0u32;
        let _ = GetUserObjectInformationW(HANDLE(desktop.0), UOI_NAME, None, 0, Some(&mut needed));
        if needed < 2 {
            return None;
        }
        let mut buf = vec![0u16; (needed as usize).div_ceil(2)];
        GetUserObjectInformationW(
            HANDLE(desktop.0),
            UOI_NAME,
            Some(buf.as_mut_ptr() as *mut _),
            (buf.len() * 2) as u32,
            Some(&mut needed),
        )
        .ok()?;
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

pub fn current_thread_desktop_name() -> Option<String> {
    unsafe {
        let desktop = GetThreadDesktop(GetCurrentThreadId()).ok()?;
        desktop_name(desktop)
    }
}

pub fn active_input_desktop_name() -> Option<String> {
    unsafe {
        let desktop =
            OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS).ok()?;
        let name = desktop_name(desktop);
        let _ = CloseDesktop(desktop);
        name
    }
}

/// Attaches the calling thread to the session's current active input desktop
/// (e.g., `Default` for Windows 10/11 LockApp curtain or `Winlogon` for LogonUI sign-in).
/// The caller MUST NOT own any open windows on the current thread before calling.
/// Returns the opened desktop handle (keep alive until switching away) and its name.
pub fn attach_to_input_desktop() -> Result<(HDESK, String), String> {
    const DESKTOP_ALL_RIGHTS: u32 = 0x000F_01FF;
    unsafe {
        let desktop = OpenInputDesktop(
            DESKTOP_CONTROL_FLAGS(0),
            false,
            DESKTOP_ACCESS_FLAGS(DESKTOP_ALL_RIGHTS),
        )
        .map_err(|e| format!("OpenInputDesktop failed: {e}"))?;
        let name = desktop_name(desktop).unwrap_or_else(|| "?".to_string());
        if let Err(error) = SetThreadDesktop(desktop) {
            let _ = CloseDesktop(desktop);
            return Err(format!("SetThreadDesktop('{name}') failed: {error}"));
        }
        Ok((desktop, name))
    }
}

pub fn close_desktop_handle(desktop: Option<HDESK>) {
    if let Some(handle) = desktop {
        unsafe {
            let _ = CloseDesktop(handle);
        }
    }
}

#[derive(Debug)]
pub enum ElevationLaunchError {
    Cancelled,
    Failed(PlatformError),
}

/// Launches the current executable elevated via UAC (`runas`).
/// Returns the spawned process handle if launched; caller owns closing it.
pub fn launch_self_elevated(params: &str, show: i32) -> Result<HANDLE, ElevationLaunchError> {
    let exe = current_exe().map_err(ElevationLaunchError::Failed)?;
    let exe_wide = to_wide(&exe.to_string_lossy());
    let params_wide = to_wide(params);
    let dir_wide = exe.parent().map(|p| to_wide(&p.to_string_lossy()));

    let mut sei = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe_wide.as_ptr()),
        lpParameters: PCWSTR(params_wide.as_ptr()),
        lpDirectory: dir_wide
            .as_ref()
            .map(|d| PCWSTR(d.as_ptr()))
            .unwrap_or(PCWSTR::null()),
        nShow: show,
        ..Default::default()
    };

    unsafe {
        if let Err(error) = ShellExecuteExW(&mut sei) {
            if error == Error::from(ERROR_CANCELLED) {
                return Err(ElevationLaunchError::Cancelled);
            }
            return Err(ElevationLaunchError::Failed(PlatformError::with_detail(
                ErrorKind::ElevationRequest,
                error,
            )));
        }
        if sei.hProcess.0.is_null() {
            return Err(ElevationLaunchError::Failed(PlatformError::with_detail(
                ErrorKind::ElevationRequest,
                "no process handle returned",
            )));
        }
        Ok(sei.hProcess)
    }
}

/// Launches the current executable de-elevated using Explorer's medium-integrity user token.
pub fn launch_self_as_standard_user(params: &str) -> PlatformResult<()> {
    let exe = current_exe()?;
    let relaunch_error = |detail: String| PlatformError::with_detail(ErrorKind::StandardRelaunch, detail);
    unsafe {
        let shell_hwnd = GetShellWindow();
        if shell_hwnd.0.is_null() {
            return Err(relaunch_error("desktop shell (Explorer) not found".to_string()));
        }
        let mut shell_pid = 0u32;
        let _ = GetWindowThreadProcessId(shell_hwnd, Some(&mut shell_pid));
        if shell_pid == 0 {
            return Err(relaunch_error("desktop shell process id unavailable".to_string()));
        }

        let shell_proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, shell_pid)
            .map_err(|e| relaunch_error(format!("open shell process: {e}")))?;
        let mut shell_token = HANDLE::default();
        let open_res = OpenProcessToken(shell_proc, TOKEN_DUPLICATE, &mut shell_token);
        let _ = CloseHandle(shell_proc);
        open_res.map_err(|e| relaunch_error(format!("open shell token: {e}")))?;

        let mut primary_token = HANDLE::default();
        let dup_res = DuplicateTokenEx(
            shell_token,
            TOKEN_ASSIGN_PRIMARY | TOKEN_DUPLICATE | TOKEN_QUERY,
            None,
            SecurityImpersonation,
            TokenPrimary,
            &mut primary_token,
        );
        let _ = CloseHandle(shell_token);
        dup_res.map_err(|e| relaunch_error(format!("duplicate token: {e}")))?;

        let exe_wide = to_wide(&exe.to_string_lossy());
        let cmd = if params.is_empty() {
            format!("\"{}\"", exe.to_string_lossy())
        } else {
            format!("\"{}\" {params}", exe.to_string_lossy())
        };
        let mut cmd_wide = to_wide(&cmd);
        let dir_wide = exe.parent().map(|p| to_wide(&p.to_string_lossy()));

        let si = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            wShowWindow: SW_SHOWNORMAL.0 as u16,
            ..Default::default()
        };
        let mut pi = PROCESS_INFORMATION::default();
        let create_res = CreateProcessWithTokenW(
            primary_token,
            LOGON_WITH_PROFILE,
            PCWSTR(exe_wide.as_ptr()),
            PWSTR(cmd_wide.as_mut_ptr()),
            PROCESS_CREATION_FLAGS(0),
            None,
            dir_wide
                .as_ref()
                .map(|d| PCWSTR(d.as_ptr()))
                .unwrap_or(PCWSTR::null()),
            &si,
            &mut pi,
        );
        let _ = CloseHandle(primary_token);
        create_res.map_err(|e| relaunch_error(format!("create process: {e}")))?;
        let _ = CloseHandle(pi.hThread);
        let _ = CloseHandle(pi.hProcess);
        Ok(())
    }
}

pub fn lock_log_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join("nolux-lock.log")))
        .unwrap_or_else(|| PathBuf::from("nolux-lock.log"))
}

pub fn append_lock_log(message: &str) {
    let path = lock_log_path();
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > MAX_LOCK_LOG_BYTES {
            let _ = fs::write(&path, b"");
        }
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "[{secs}] {message}");
    }
}

pub struct SessionLockWatcher {
    hwnd: Arc<AtomicIsize>,
    thread: Option<JoinHandle<()>>,
}

impl SessionLockWatcher {
    pub fn start() -> Self {
        WATCHER_LOCKED.store(is_current_session_locked(), Ordering::Relaxed);
        let hwnd_slot = Arc::new(AtomicIsize::new(0));
        let hwnd_in_thread = Arc::clone(&hwnd_slot);
        let handle = thread::spawn(move || unsafe {
            let Ok(instance) = GetModuleHandleW(None) else {
                return;
            };
            let class = WNDCLASSW {
                hInstance: HINSTANCE(instance.0),
                lpszClassName: SESSION_WATCHER_CLASS,
                lpfnWndProc: Some(session_watcher_wnd_proc),
                ..Default::default()
            };
            let _ = RegisterClassW(&class);
            let Ok(hwnd) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                SESSION_WATCHER_CLASS,
                w!("Nolux.SessionWatcher"),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                HINSTANCE(instance.0),
                None,
            ) else {
                return;
            };
            hwnd_in_thread.store(hwnd.0 as isize, Ordering::Release);
            let registered =
                WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).is_ok();
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if registered {
                let _ = WTSUnRegisterSessionNotification(hwnd);
            }
            hwnd_in_thread.store(0, Ordering::Release);
        });
        Self {
            hwnd: hwnd_slot,
            thread: Some(handle),
        }
    }

    pub fn is_locked(&self) -> bool {
        WATCHER_LOCKED.load(Ordering::Relaxed)
    }

    pub fn unlock_seq(&self) -> u64 {
        WATCHER_UNLOCK_SEQ.load(Ordering::Relaxed)
    }
}

impl Drop for SessionLockWatcher {
    fn drop(&mut self) {
        let raw = self.hwnd.load(Ordering::Acquire);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(HWND(raw as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

unsafe extern "system" fn session_watcher_wnd_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_WTSSESSION_CHANGE => {
            match wparam.0 as u32 {
                WTS_SESSION_LOCK => {
                    WATCHER_LOCKED.store(true, Ordering::Relaxed);
                }
                WTS_SESSION_UNLOCK => {
                    WATCHER_LOCKED.store(false, Ordering::Relaxed);
                    WATCHER_UNLOCK_SEQ.fetch_add(1, Ordering::Relaxed);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}
