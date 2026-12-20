//! Single-instance dashboard guard, cross-integrity reveal signaling,
//! and atomic handoff/cleanup during Standard <-> Admin mode transitions.

use super::session::{
    append_lock_log, current_session_id, is_pid_elevated, pid_session_id, wide_ptr_to_string,
};
use std::mem::size_of;
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{w, Error, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, HANDLE,
    HLOCAL, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, GetCurrentProcessId, OpenEventW, OpenProcess, ResetEvent, SetEvent,
    TerminateProcess, WaitForSingleObject, EVENT_MODIFY_STATE, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE,
};

const INSTANCE_MUTEX: PCWSTR = w!(r"Local\Nolux.Dashboard.Mutex");
const REVEAL_EVENT: PCWSTR = w!(r"Local\Nolux.Dashboard.Reveal");
const SHUTDOWN_EVENT: PCWSTR = w!(r"Local\Nolux.Dashboard.Shutdown");

/// DACL + Medium Mandatory Label so a standard (Medium-IL) launch can signal
/// Reveal to an already-running elevated (High-IL) dashboard without triggering UAC.
const REVEAL_SDDL: PCWSTR = w!("D:(A;;GA;;;BA)(A;;GA;;;SY)(A;;0x00100002;;;AU)S:(ML;;NW;;;ME)");

/// Holds the single-instance mutex and IPC events for the active dashboard process.
pub struct InstanceGuard {
    mutex: HANDLE,
    reveal_event: Option<HANDLE>,
    shutdown_event: Option<HANDLE>,
}

impl InstanceGuard {
    /// Tries to become the sole dashboard instance in the current session.
    /// Returns `None` if another dashboard instance is already running (and signals it to reveal).
    pub fn acquire_or_reveal_existing() -> Option<Self> {
        unsafe {
            let mutex = match CreateMutexW(None, true, INSTANCE_MUTEX) {
                Ok(handle) => {
                    if GetLastError() == ERROR_ALREADY_EXISTS {
                        let _ = CloseHandle(handle);
                        signal_existing_reveal();
                        return None;
                    }
                    handle
                }
                Err(error) => {
                    // An elevated instance owns the mutex with a higher DACL/IL.
                    if error == Error::from(ERROR_ACCESS_DENIED) {
                        signal_existing_reveal();
                        return None;
                    }
                    return None;
                }
            };

            let reveal_event = create_event_with_sddl(REVEAL_EVENT, Some(REVEAL_SDDL));
            let shutdown_event = create_event_with_sddl(SHUTDOWN_EVENT, None);
            if let Some(ev) = shutdown_event {
                let _ = ResetEvent(ev);
            }
            if let Some(ev) = reveal_event {
                let _ = ResetEvent(ev);
            }

            Some(Self {
                mutex,
                reveal_event,
                shutdown_event,
            })
        }
    }

    pub fn take_reveal_requested(&self) -> bool {
        let Some(ev) = self.reveal_event else {
            return false;
        };
        unsafe {
            if WaitForSingleObject(ev, 0) == WAIT_OBJECT_0 {
                let _ = ResetEvent(ev);
                true
            } else {
                false
            }
        }
    }

    pub fn is_shutdown_requested(&self) -> bool {
        let Some(ev) = self.shutdown_event else {
            return false;
        };
        unsafe { WaitForSingleObject(ev, 0) == WAIT_OBJECT_0 }
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            if let Some(ev) = self.reveal_event.take() {
                let _ = CloseHandle(ev);
            }
            if let Some(ev) = self.shutdown_event.take() {
                let _ = CloseHandle(ev);
            }
            if !self.mutex.0.is_null() {
                let _ = CloseHandle(self.mutex);
                self.mutex = HANDLE::default();
            }
        }
    }
}

/// Checks if a dashboard instance is already running in this session without creating/acquiring it.
/// If one is running, signals it to show its window and returns `true`.
pub fn reveal_if_already_running() -> bool {
    unsafe {
        match CreateMutexW(None, false, INSTANCE_MUTEX) {
            Ok(handle) => {
                let already = GetLastError() == ERROR_ALREADY_EXISTS;
                let _ = CloseHandle(handle);
                if already {
                    signal_existing_reveal();
                }
                already
            }
            Err(error) if error == Error::from(ERROR_ACCESS_DENIED) => {
                signal_existing_reveal();
                true
            }
            Err(_) => false,
        }
    }
}

pub fn signal_existing_reveal() {
    unsafe {
        if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, REVEAL_EVENT) {
            let _ = SetEvent(ev);
            let _ = CloseHandle(ev);
        }
    }
}

pub fn signal_existing_shutdown() {
    unsafe {
        if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, SHUTDOWN_EVENT) {
            let _ = SetEvent(ev);
            let _ = CloseHandle(ev);
        }
    }
}

/// Cleanly stops the replaced dashboard process and sweeps any remaining non-admin
/// Nolux dashboard processes in the current session before taking over.
pub fn replace_non_admin_instances(replace_pid: Option<u32>) {
    signal_existing_shutdown();

    let self_pid = unsafe { GetCurrentProcessId() };
    let self_session = current_session_id();

    if let Some(pid) = replace_pid.filter(|&p| p != 0 && p != self_pid) {
        wait_or_terminate_pid(pid, Duration::from_secs(3));
    }

    // Sweep any other lingering non-elevated Nolux.exe processes in this session.
    // (The LocalSystem service runs in Session 0, and lock-worker runs as SYSTEM / elevated.)
    let self_exe_name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()))
        .unwrap_or_else(|| "nolux.exe".to_string());

    for pid in find_matching_pids(&self_exe_name) {
        if pid == self_pid || Some(pid) == replace_pid {
            continue;
        }
        if self_session.is_some() && pid_session_id(pid) != self_session {
            continue;
        }
        if is_pid_elevated(pid) == Some(false) {
            append_lock_log(&format!(
                "upgrade sweep: terminating lingering non-admin process pid={pid}"
            ));
            wait_or_terminate_pid(pid, Duration::from_secs(2));
        }
    }

    // Wait briefly for the OS to release the mutex handle after process teardown.
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if let Ok(handle) = unsafe { CreateMutexW(None, false, INSTANCE_MUTEX) } {
            let exists = unsafe { GetLastError() == ERROR_ALREADY_EXISTS };
            unsafe {
                let _ = CloseHandle(handle);
            }
            if !exists {
                break;
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Waits for a specific PID to exit gracefully, then terminates it if still running.
pub fn wait_or_terminate_pid(pid: u32, grace: Duration) {
    unsafe {
        let Ok(proc_handle) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid)
        else {
            return;
        };
        let wait = WaitForSingleObject(proc_handle, grace.as_millis().min(u32::MAX as u128) as u32);
        if wait != WAIT_OBJECT_0 {
            let _ = TerminateProcess(proc_handle, 0);
            let _ = WaitForSingleObject(proc_handle, 1_500);
        }
        let _ = CloseHandle(proc_handle);
    }
}

fn find_matching_pids(exe_name_lower: &str) -> Vec<u32> {
    let mut pids = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return pids;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let name = wide_ptr_to_string(entry.szExeFile.as_ptr()).to_lowercase();
                if name == exe_name_lower {
                    pids.push(entry.th32ProcessID);
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    pids
}

unsafe fn create_event_with_sddl(name: PCWSTR, sddl: Option<PCWSTR>) -> Option<HANDLE> {
    if let Some(sddl_str) = sddl {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl_str,
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .is_ok()
        {
            let sa = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd.0,
                bInheritHandle: false.into(),
            };
            let result = CreateEventW(Some(&sa), true, false, name);
            let _ = LocalFree(HLOCAL(sd.0));
            if let Ok(handle) = result {
                return Some(handle);
            }
        }
    }
    CreateEventW(None, true, false, name).ok()
}
