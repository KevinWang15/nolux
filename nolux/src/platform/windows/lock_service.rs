use super::session::{append_lock_log, is_session_locked, to_wide, wide_ptr_to_string};
use crate::config::Config;
use crate::platform::LockServiceStatus;
use std::collections::HashMap;
use std::ffi::c_void;
use std::fs;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{Error, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_INSUFFICIENT_BUFFER, ERROR_SERVICE_ALREADY_RUNNING,
    ERROR_SERVICE_DOES_NOT_EXIST, HANDLE, LUID, NO_ERROR, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Security::{
    AdjustTokenPrivileges, DuplicateTokenEx, LookupPrivilegeValueW, SetTokenInformation,
    SecurityIdentification, TokenPrimary, TokenSessionId, TokenUIAccess, LUID_AND_ATTRIBUTES,
    SE_ASSIGNPRIMARYTOKEN_NAME, SE_INCREASE_QUOTA_NAME, SE_PRIVILEGE_ENABLED, SE_TCB_NAME,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_ALL_ACCESS, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::RemoteDesktop::{
    WTSGetActiveConsoleSessionId, WTSSESSION_NOTIFICATION,
};
use windows::Win32::System::Services::{
    ChangeServiceConfigW, CloseServiceHandle, ControlService, CreateServiceW, DeleteService,
    OpenSCManagerW, OpenServiceW, QueryServiceConfigW, QueryServiceStatus,
    RegisterServiceCtrlHandlerExW, SetServiceStatus, StartServiceCtrlDispatcherW, StartServiceW,
    QUERY_SERVICE_CONFIGW, SC_HANDLE, SC_MANAGER_CONNECT, SC_MANAGER_CREATE_SERVICE,
    SERVICE_ACCEPT_SESSIONCHANGE, SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP,
    SERVICE_ALL_ACCESS, SERVICE_AUTO_START, SERVICE_CONTROL_INTERROGATE,
    SERVICE_CONTROL_SESSIONCHANGE, SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP,
    SERVICE_ERROR_NORMAL, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
    SERVICE_START_PENDING, SERVICE_STATUS, SERVICE_STATUS_CURRENT_STATE, SERVICE_STATUS_HANDLE,
    SERVICE_STOPPED, SERVICE_STOP_PENDING, SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateProcessAsUserW, GetCurrentProcess, OpenProcessToken, ResetEvent, SetEvent,
    TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    WTS_CONSOLE_CONNECT, WTS_CONSOLE_DISCONNECT, WTS_SESSION_LOCK, WTS_SESSION_LOGOFF,
    WTS_SESSION_LOGON, WTS_SESSION_UNLOCK,
};

pub const SERVICE_NAME: &str = "NoluxService";
const SERVICE_DISPLAY_NAME: &str = "Nolux 锁屏 0 nit 保护服务";
const NO_ACTIVE_SESSION: u32 = 0xFFFF_FFFF;

pub fn service_bin_path(exe: &Path) -> String {
    format!("\"{}\" --service", exe.to_string_lossy())
}

pub fn query_status() -> LockServiceStatus {
    let expected = match std::env::current_exe() {
        Ok(exe) => service_bin_path(&exe),
        Err(error) => return LockServiceStatus::Error(error.to_string()),
    };

    unsafe {
        let scm = match OpenSCManagerW(None, None, SC_MANAGER_CONNECT) {
            Ok(h) => h,
            Err(error) => return LockServiceStatus::Error(format!("无法连接服务管理器：{error}")),
        };
        let name_wide = to_wide(SERVICE_NAME);
        let service = match OpenServiceW(
            scm,
            PCWSTR(name_wide.as_ptr()),
            SERVICE_QUERY_STATUS | SERVICE_QUERY_CONFIG,
        ) {
            Ok(h) => h,
            Err(error) => {
                let _ = CloseServiceHandle(scm);
                if error == Error::from(ERROR_SERVICE_DOES_NOT_EXIST) {
                    return LockServiceStatus::NotInstalled;
                }
                return LockServiceStatus::Error(format!("无法查询锁屏服务：{error}"));
            }
        };

        let mut status = SERVICE_STATUS::default();
        let query_ok = QueryServiceStatus(service, &mut status).is_ok();
        let configured_path = read_service_bin_path(service);
        let _ = CloseServiceHandle(service);
        let _ = CloseServiceHandle(scm);

        if !query_ok {
            return LockServiceStatus::Error("读取服务运行状态失败".to_string());
        }
        if let Some(actual) = configured_path {
            if !actual.eq_ignore_ascii_case(&expected) {
                return LockServiceStatus::NeedsPathUpdate;
            }
        }
        if status.dwCurrentState == SERVICE_RUNNING {
            LockServiceStatus::Running
        } else {
            LockServiceStatus::Stopped
        }
    }
}

unsafe fn read_service_bin_path(service: SC_HANDLE) -> Option<String> {
    let mut needed = 0u32;
    let err = QueryServiceConfigW(service, None, 0, &mut needed);
    if err.is_ok() || needed == 0 {
        return None;
    }
    if err.err() != Some(Error::from(ERROR_INSUFFICIENT_BUFFER)) {
        return None;
    }
    let mut buf = vec![0u8; needed as usize];
    QueryServiceConfigW(
        service,
        Some(buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW),
        needed,
        &mut needed,
    )
    .ok()?;
    let cfg = &*(buf.as_ptr() as *const QUERY_SERVICE_CONFIGW);
    Some(wide_ptr_to_string(cfg.lpBinaryPathName.0))
}

pub fn install_and_start_service() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法确定程序路径：{e}"))?;
    let bin_path = service_bin_path(&exe);
    let name_wide = to_wide(SERVICE_NAME);
    let display_wide = to_wide(SERVICE_DISPLAY_NAME);
    let bin_wide = to_wide(&bin_path);

    unsafe {
        let scm = OpenSCManagerW(None, None, SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE)
            .map_err(|e| format!("打开服务管理器失败（需管理员权限）：{e}"))?;

        let service = match OpenServiceW(scm, PCWSTR(name_wide.as_ptr()), SERVICE_ALL_ACCESS) {
            Ok(existing) => {
                // Stop first if path changed so SCM launches the updated executable.
                let needs_restart = read_service_bin_path(existing)
                    .is_some_and(|cur| !cur.eq_ignore_ascii_case(&bin_path));
                if needs_restart {
                    stop_service_and_wait(existing);
                }
                if let Err(error) = ChangeServiceConfigW(
                    existing,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_AUTO_START,
                    SERVICE_ERROR_NORMAL,
                    PCWSTR(bin_wide.as_ptr()),
                    None,
                    None,
                    None,
                    None,
                    None,
                    PCWSTR(display_wide.as_ptr()),
                ) {
                    let _ = CloseServiceHandle(existing);
                    let _ = CloseServiceHandle(scm);
                    return Err(format!("更新锁屏服务配置失败：{error}"));
                }
                existing
            }
            Err(_) => match CreateServiceW(
                scm,
                PCWSTR(name_wide.as_ptr()),
                PCWSTR(display_wide.as_ptr()),
                SERVICE_ALL_ACCESS,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_AUTO_START,
                SERVICE_ERROR_NORMAL,
                PCWSTR(bin_wide.as_ptr()),
                None,
                None,
                None,
                None,
                None,
            ) {
                Ok(created) => created,
                Err(error) => {
                    let _ = CloseServiceHandle(scm);
                    return Err(format!("创建锁屏保护服务失败：{error}"));
                }
            },
        };

        if let Err(error) = StartServiceW(service, None) {
            if error != Error::from(ERROR_SERVICE_ALREADY_RUNNING) {
                let _ = CloseServiceHandle(service);
                let _ = CloseServiceHandle(scm);
                return Err(format!("启动锁屏保护服务失败：{error}"));
            }
        }

        let started = wait_for_service_state(service, SERVICE_RUNNING, Duration::from_secs(10));
        let _ = CloseServiceHandle(service);
        let _ = CloseServiceHandle(scm);
        if !started {
            return Err("锁屏保护服务未能在 10 秒内进入运行状态".to_string());
        }
    }

    let config = Config::load();
    if config.keep_display_on_lock {
        apply_keep_display_on_lock(true);
    }
    append_lock_log(&format!("service installed and started: {bin_path}"));
    Ok(())
}

pub fn uninstall_service() -> Result<(), String> {
    let name_wide = to_wide(SERVICE_NAME);
    unsafe {
        let scm = OpenSCManagerW(None, None, SC_MANAGER_CONNECT)
            .map_err(|e| format!("打开服务管理器失败（需管理员权限）：{e}"))?;
        let service = match OpenServiceW(scm, PCWSTR(name_wide.as_ptr()), SERVICE_ALL_ACCESS) {
            Ok(h) => h,
            Err(error) => {
                let _ = CloseServiceHandle(scm);
                if error == Error::from(ERROR_SERVICE_DOES_NOT_EXIST) {
                    apply_keep_display_on_lock(false);
                    return Ok(());
                }
                return Err(format!("打开锁屏保护服务失败：{error}"));
            }
        };

        stop_service_and_wait(service);
        let delete_res = DeleteService(service);
        let _ = CloseServiceHandle(service);
        let _ = CloseServiceHandle(scm);

        if let Err(error) = delete_res {
            return Err(format!("删除锁屏保护服务失败：{error}"));
        }
    }

    apply_keep_display_on_lock(false);
    append_lock_log("service stopped and uninstalled");
    Ok(())
}

unsafe fn stop_service_and_wait(service: SC_HANDLE) {
    let mut status = SERVICE_STATUS::default();
    let _ = ControlService(service, SERVICE_CONTROL_STOP, &mut status);
    let _ = wait_for_service_state(service, SERVICE_STOPPED, Duration::from_secs(10));
}

unsafe fn wait_for_service_state(
    service: SC_HANDLE,
    target: SERVICE_STATUS_CURRENT_STATE,
    timeout: Duration,
) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        let mut status = SERVICE_STATUS::default();
        if QueryServiceStatus(service, &mut status).is_ok() && status.dwCurrentState == target {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(150));
    }
}

// ---------------------------------------------------------------------------
// Service runtime (Session 0, NT AUTHORITY\SYSTEM)
// ---------------------------------------------------------------------------

struct ServiceControlState {
    stop_requested: bool,
    session_locks: HashMap<u32, (bool, Instant)>,
}

struct ServiceGlobals {
    state: Mutex<ServiceControlState>,
    wake_event: AtomicIsize,
    status_handle: AtomicIsize,
}

static SERVICE_GLOBALS: OnceLock<ServiceGlobals> = OnceLock::new();

pub fn run_service() -> i32 {
    let mut name_wide = to_wide(SERVICE_NAME);
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: PWSTR(name_wide.as_mut_ptr()),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    unsafe {
        if let Err(error) = StartServiceCtrlDispatcherW(table.as_ptr()) {
            append_lock_log(&format!("StartServiceCtrlDispatcherW failed: {error}"));
            return 1;
        }
    }
    0
}

unsafe extern "system" fn service_main(_argc: u32, _argv: *mut PWSTR) {
    let globals = SERVICE_GLOBALS.get_or_init(|| ServiceGlobals {
        state: Mutex::new(ServiceControlState {
            stop_requested: false,
            session_locks: HashMap::new(),
        }),
        wake_event: AtomicIsize::new(0),
        status_handle: AtomicIsize::new(0),
    });

    let name_wide = to_wide(SERVICE_NAME);
    let Ok(status_handle) =
        RegisterServiceCtrlHandlerExW(PCWSTR(name_wide.as_ptr()), Some(service_ctrl_handler), None)
    else {
        append_lock_log("RegisterServiceCtrlHandlerExW failed");
        return;
    };
    globals
        .status_handle
        .store(status_handle.0 as isize, Ordering::Release);
    report_service_status(status_handle, SERVICE_START_PENDING, 0, 3_000);

    let Ok(wake_event) = CreateEventW(None, true, false, None) else {
        append_lock_log("CreateEventW failed for service wake event");
        report_service_status(status_handle, SERVICE_STOPPED, 1, 0);
        return;
    };
    globals
        .wake_event
        .store(wake_event.0 as isize, Ordering::Release);

    enable_process_privilege(SE_TCB_NAME);
    enable_process_privilege(SE_ASSIGNPRIMARYTOKEN_NAME);
    enable_process_privilege(SE_INCREASE_QUOTA_NAME);

    report_service_status(
        status_handle,
        SERVICE_RUNNING,
        SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN | SERVICE_ACCEPT_SESSIONCHANGE,
        0,
    );
    append_lock_log("NoluxService running");

    service_reconcile_loop(globals, wake_event);

    let _ = CloseHandle(wake_event);
    globals.wake_event.store(0, Ordering::Release);
    report_service_status(status_handle, SERVICE_STOPPED, 0, 0);
    append_lock_log("NoluxService stopped");
}

unsafe extern "system" fn service_ctrl_handler(
    control: u32,
    event_type: u32,
    event_data: *mut c_void,
    _context: *mut c_void,
) -> u32 {
    let Some(globals) = SERVICE_GLOBALS.get() else {
        return NO_ERROR.0;
    };
    let status_handle = SERVICE_STATUS_HANDLE(globals.status_handle.load(Ordering::Acquire) as *mut _);
    match control {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            if let Ok(mut state) = globals.state.lock() {
                state.stop_requested = true;
            }
            report_service_status(status_handle, SERVICE_STOP_PENDING, 0, 5_000);
            signal_wake(globals);
        }
        SERVICE_CONTROL_SESSIONCHANGE => {
            if !event_data.is_null() {
                let notif = &*(event_data as *const WTSSESSION_NOTIFICATION);
                let sid = notif.dwSessionId;
                if let Ok(mut state) = globals.state.lock() {
                    match event_type {
                        WTS_SESSION_LOCK | WTS_SESSION_LOGOFF => {
                            state.session_locks.insert(sid, (true, Instant::now()));
                            append_lock_log(&format!("SCM session event: lock/logoff sid={sid}"));
                        }
                        WTS_SESSION_UNLOCK | WTS_SESSION_LOGON => {
                            state.session_locks.insert(sid, (false, Instant::now()));
                            append_lock_log(&format!("SCM session event: unlock/logon sid={sid}"));
                        }
                        WTS_CONSOLE_CONNECT | WTS_CONSOLE_DISCONNECT => {
                            append_lock_log(&format!("SCM console event={event_type} sid={sid}"));
                        }
                        _ => {}
                    }
                }
                signal_wake(globals);
            }
        }
        SERVICE_CONTROL_INTERROGATE => {}
        _ => {}
    }
    NO_ERROR.0
}

fn signal_wake(globals: &ServiceGlobals) {
    let raw = globals.wake_event.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = SetEvent(HANDLE(raw as *mut _));
        }
    }
}

unsafe fn report_service_status(
    handle: SERVICE_STATUS_HANDLE,
    state: SERVICE_STATUS_CURRENT_STATE,
    controls: u32,
    wait_hint: u32,
) {
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: controls,
        dwWin32ExitCode: NO_ERROR.0,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: wait_hint,
    };
    let _ = SetServiceStatus(handle, &status);
}

struct RunningWorker {
    session_id: u32,
    process: HANDLE,
    stop_event: HANDLE,
}

impl RunningWorker {
    fn is_alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.process, 0) == WAIT_TIMEOUT }
    }

    fn stop(self) {
        unsafe {
            let _ = SetEvent(self.stop_event);
            if WaitForSingleObject(self.process, 2_000) != WAIT_OBJECT_0 {
                let _ = TerminateProcess(self.process, 0);
                let _ = WaitForSingleObject(self.process, 1_000);
            }
            let _ = CloseHandle(self.process);
            let _ = CloseHandle(self.stop_event);
        }
    }
}

fn service_reconcile_loop(globals: &ServiceGlobals, wake_event: HANDLE) {
    let mut worker: Option<RunningWorker> = None;
    let mut next_spawn_allowed = Instant::now();
    let mut applied_keep_display: Option<bool> = None;
    let mut worker_nonce: u64 = 1;

    loop {
        unsafe {
            let _ = ResetEvent(wake_event);
        }

        let (stop_requested, session_hint) = {
            let guard = globals.state.lock().unwrap();
            let active = unsafe { WTSGetActiveConsoleSessionId() };
            let hint = guard.session_locks.get(&active).copied();
            (guard.stop_requested, hint)
        };
        if stop_requested {
            break;
        }

        let config = Config::load();
        if applied_keep_display != Some(config.keep_display_on_lock) {
            apply_keep_display_on_lock(config.keep_display_on_lock);
            applied_keep_display = Some(config.keep_display_on_lock);
        }

        let active_session = unsafe { WTSGetActiveConsoleSessionId() };
        let locked = if active_session == NO_ACTIVE_SESSION {
            false
        } else {
            determine_session_locked(active_session, session_hint)
        };

        let should_run = locked && !config.paused && active_session != NO_ACTIVE_SESSION;

        if let Some(active_worker) = worker.take() {
            if !active_worker.is_alive() {
                append_lock_log(&format!(
                    "lock-worker for session {} exited",
                    active_worker.session_id
                ));
                unsafe {
                    let _ = CloseHandle(active_worker.process);
                    let _ = CloseHandle(active_worker.stop_event);
                }
                next_spawn_allowed = Instant::now() + Duration::from_secs(3);
            } else if !should_run || active_worker.session_id != active_session {
                append_lock_log(&format!(
                    "stopping lock-worker (session={}, should_run={should_run}, active={active_session})",
                    active_worker.session_id
                ));
                active_worker.stop();
            } else {
                worker = Some(active_worker);
            }
        }

        if should_run && worker.is_none() && Instant::now() >= next_spawn_allowed {
            let nonce = worker_nonce;
            worker_nonce = worker_nonce.wrapping_add(1);
            match spawn_winlogon_worker(active_session, nonce) {
                Ok(spawned) => {
                    append_lock_log(&format!(
                        "spawned Winlogon lock-worker for session {active_session}"
                    ));
                    worker = Some(spawned);
                }
                Err(error) => {
                    append_lock_log(&format!(
                        "failed to spawn Winlogon lock-worker for session {active_session}: {error}"
                    ));
                    next_spawn_allowed = Instant::now() + Duration::from_secs(5);
                }
            }
        }

        unsafe {
            let _ = WaitForSingleObject(wake_event, 1_000);
        }
    }

    if let Some(active_worker) = worker.take() {
        active_worker.stop();
    }
}

fn determine_session_locked(session_id: u32, scm_hint: Option<(bool, Instant)>) -> bool {
    // Immediately honor fresh SCM lock/unlock notifications while WTS metadata catches up.
    if let Some((locked, at)) = scm_hint {
        if at.elapsed() < Duration::from_secs(2) {
            return locked;
        }
    }
    if let Some(wts_locked) = is_session_locked(session_id) {
        return wts_locked;
    }
    scm_hint.map(|(locked, _)| locked).unwrap_or(false)
}

fn spawn_winlogon_worker(session_id: u32, nonce: u64) -> Result<RunningWorker, String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let event_name = format!(
        "Global\\Nolux.LockWorker.Stop.{}.{nonce}",
        std::process::id()
    );
    let event_wide = to_wide(&event_name);
    let stop_event = unsafe { CreateEventW(None, true, false, PCWSTR(event_wide.as_ptr())) }
        .map_err(|e| format!("CreateEventW failed: {e}"))?;

    unsafe {
        let mut raw_token = HANDLE::default();
        if let Err(error) = OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut raw_token)
        {
            let _ = CloseHandle(stop_event);
            return Err(format!("OpenProcessToken failed: {error}"));
        }

        let mut dup_token = HANDLE::default();
        let dup_res = DuplicateTokenEx(
            raw_token,
            TOKEN_ALL_ACCESS,
            None,
            SecurityIdentification,
            TokenPrimary,
            &mut dup_token,
        );
        let _ = CloseHandle(raw_token);
        if let Err(error) = dup_res {
            let _ = CloseHandle(stop_event);
            return Err(format!("DuplicateTokenEx failed: {error}"));
        }

        if let Err(error) = SetTokenInformation(
            dup_token,
            TokenSessionId,
            &session_id as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        ) {
            let _ = CloseHandle(dup_token);
            let _ = CloseHandle(stop_event);
            return Err(format!("SetTokenInformation(TokenSessionId) failed: {error}"));
        }

        // Setting TokenUIAccess = 1 places WS_EX_TOPMOST windows in ZBID_UIACCESS,
        // above LockApp (ZBID_LOCK) and LogonUI. Requires SeTcbPrivilege (held by LocalSystem).
        let ui_access: u32 = 1;
        if let Err(error) = SetTokenInformation(
            dup_token,
            TokenUIAccess,
            &ui_access as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        ) {
            append_lock_log(&format!(
                "SetTokenInformation(TokenUIAccess=1) failed (continuing without UIAccess): {error}"
            ));
        }

        let mut desktop = to_wide("WinSta0\\Winlogon");
        let exe_wide = to_wide(&exe.to_string_lossy());
        let mut cmd_wide = to_wide(&format!(
            "\"{}\" --lock-worker --stop-event \"{}\"",
            exe.to_string_lossy(),
            event_name
        ));
        let dir_wide = exe.parent().map(|p| to_wide(&p.to_string_lossy()));

        let si = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(desktop.as_mut_ptr()),
            ..Default::default()
        };
        let mut pi = PROCESS_INFORMATION::default();
        let create_res = CreateProcessAsUserW(
            dup_token,
            PCWSTR(exe_wide.as_ptr()),
            PWSTR(cmd_wide.as_mut_ptr()),
            None,
            None,
            false,
            CREATE_NO_WINDOW,
            None,
            dir_wide
                .as_ref()
                .map(|d| PCWSTR(d.as_ptr()))
                .unwrap_or(PCWSTR::null()),
            &si,
            &mut pi,
        );
        let _ = CloseHandle(dup_token);

        if let Err(error) = create_res {
            let _ = CloseHandle(stop_event);
            return Err(format!("CreateProcessAsUserW failed: {error}"));
        }
        let _ = CloseHandle(pi.hThread);
        Ok(RunningWorker {
            session_id,
            process: pi.hProcess,
            stop_event,
        })
    }
}

fn enable_process_privilege(name: PCWSTR) {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
        .is_err()
        {
            return;
        }
        let mut luid = LUID::default();
        if LookupPrivilegeValueW(None, name, &mut luid).is_ok() {
            let tp = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES {
                    Luid: luid,
                    Attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            let _ = AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None);
        }
        let _ = CloseHandle(token);
    }
}

// ---------------------------------------------------------------------------
// Console lock display-off timeout (VIDEOCONLOCK) save/restore
// ---------------------------------------------------------------------------

fn power_state_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join("nolux-service.state")))
        .unwrap_or_else(|| PathBuf::from("nolux-service.state"))
}

fn load_saved_videoconlock_ac() -> Option<u32> {
    fs::read_to_string(power_state_path())
        .ok()?
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("saved_videoconlock_ac=")
                .and_then(|v| v.parse::<u32>().ok())
        })
}

fn save_videoconlock_ac(value: Option<u32>) {
    let path = power_state_path();
    match value {
        Some(v) => {
            let _ = fs::write(path, format!("saved_videoconlock_ac={v}\r\n"));
        }
        None => {
            let _ = fs::remove_file(path);
        }
    }
}

fn apply_keep_display_on_lock(keep_on: bool) {
    if keep_on {
        if load_saved_videoconlock_ac().is_none() {
            if let Some(current) = query_videoconlock_ac() {
                if current != 0 {
                    save_videoconlock_ac(Some(current));
                }
            }
        }
        if set_videoconlock_ac(0) {
            append_lock_log("set VIDEOCONLOCK AC=0 (keep display signal alive for 0 nit blackout)");
        }
    } else if let Some(previous) = load_saved_videoconlock_ac() {
        if set_videoconlock_ac(previous) {
            append_lock_log(&format!("restored VIDEOCONLOCK AC={previous}"));
        }
        save_videoconlock_ac(None);
    }
}

fn query_videoconlock_ac() -> Option<u32> {
    let output = Command::new("powercfg.exe")
        .args(["/query", "SCHEME_CURRENT", "SUB_VIDEO", "VIDEOCONLOCK"])
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    parse_videoconlock_ac(&text)
}

fn set_videoconlock_ac(seconds: u32) -> bool {
    let sec_str = seconds.to_string();
    let ok1 = Command::new("powercfg.exe")
        .args([
            "/setacvalueindex",
            "SCHEME_CURRENT",
            "SUB_VIDEO",
            "VIDEOCONLOCK",
            &sec_str,
        ])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .is_ok_and(|s| s.success());
    if !ok1 {
        return false;
    }
    Command::new("powercfg.exe")
        .args(["/setactive", "SCHEME_CURRENT"])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .is_ok_and(|s| s.success())
}

fn parse_hex_value(line: &str) -> Option<u32> {
    let idx = line.find("0x").or_else(|| line.find("0X"))?;
    let hex: String = line[idx + 2..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    u32::from_str_radix(&hex, 16).ok()
}

pub fn parse_videoconlock_ac(text: &str) -> Option<u32> {
    for line in text.lines() {
        if (line.contains("Current AC") || line.contains("当前交流"))
            && (line.contains("0x") || line.contains("0X"))
        {
            if let Some(value) = parse_hex_value(line) {
                return Some(value);
            }
        }
    }
    // Locale-independent fallback: the last two hex values in `powercfg /query`
    // are Current AC Power Setting Index and Current DC Power Setting Index.
    let hex_values: Vec<u32> = text.lines().filter_map(parse_hex_value).collect();
    if hex_values.len() >= 2 {
        Some(hex_values[hex_values.len() - 2])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_videoconlock_ac, service_bin_path};
    use std::path::Path;

    #[test]
    fn service_bin_path_quotes_executable() {
        assert_eq!(
            service_bin_path(Path::new(r"C:\Apps\Nolux App\Nolux.exe")),
            "\"C:\\Apps\\Nolux App\\Nolux.exe\" --service"
        );
    }

    #[test]
    fn parses_english_powercfg_videoconlock_ac() {
        let sample = "\
Power Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (Balanced)
  Subgroup GUID: 7516b95f-f776-4464-8c53-06167f40cc99  (Display)
    Power Setting GUID: 8ec4b3a5-6868-48c2-be75-4f3044be88a7  (Console lock display off timeout)
      Minimum Possible Setting: 0x00000000
      Maximum Possible Setting: 0xffffffff
      Possible Settings increment: 0x00000001
      Possible Settings units: Seconds
    Current AC Power Setting Index: 0x0000003c
    Current DC Power Setting Index: 0x0000001e
";
        assert_eq!(parse_videoconlock_ac(sample), Some(60));
    }

    #[test]
    fn parses_chinese_powercfg_videoconlock_ac() {
        let sample = "\
电源方案 GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (平衡)
  子组 GUID: 7516b95f-f776-4464-8c53-06167f40cc99  (显示)
    电源设置 GUID: 8ec4b3a5-6868-48c2-be75-4f3044be88a7  (控制台锁定显示关闭超时)
      最小可能设置: 0x00000000
      最大可能设置: 0xffffffff
      可能设置增量: 0x00000001
      可能设置单位: 秒
    当前交流电源设置索引: 0x00000078
    当前直流电源设置索引: 0x0000003c
";
        assert_eq!(parse_videoconlock_ac(sample), Some(120));
    }
}
