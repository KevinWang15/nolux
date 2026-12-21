//! Mode-aware logon autostart:
//! - Standard mode uses `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (zero admin).
//! - Admin mode uses a `HIGHEST`-privilege ONLOGON scheduled task and removes any `HKCU\Run`
//!   entry so a non-admin copy can never start alongside the elevated instance.

use super::session::{is_process_elevated, to_wide};
use crate::platform::{current_exe, AutostartMode, ErrorKind, PlatformError, PlatformResult};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Output};
use windows::core::{w, Error, PCWSTR};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

const TASK_NAME: &str = "Nolux";
const RUN_SUBKEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const RUN_VALUE_NAME: PCWSTR = w!("Nolux");

fn run_schtasks(args: &[&str]) -> PlatformResult<Output> {
    Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .map_err(|error| PlatformError::with_detail(ErrorKind::ToolLaunch, format!("schtasks.exe: {error}")))
}

fn task_error(kind: ErrorKind, output: &Output) -> PlatformError {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stderr = stderr.trim();
    if stderr.is_empty() {
        PlatformError::with_detail(kind, format!("exit code {:?}", output.status.code()))
    } else {
        PlatformError::with_detail(kind, stderr)
    }
}

fn has_scheduled_task() -> bool {
    run_schtasks(&["/Query", "/TN", TASK_NAME]).is_ok_and(|output| output.status.success())
}

fn has_hkcu_run_entry() -> bool {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_READ, &mut key).is_err() {
            return false;
        }
        let mut size = 0u32;
        let exists =
            RegQueryValueExW(key, RUN_VALUE_NAME, None, None, None, Some(&mut size)).is_ok();
        let _ = RegCloseKey(key);
        exists
    }
}

fn write_hkcu_run_entry(command: &str) -> PlatformResult<()> {
    let wide = to_wide(command);
    let bytes = unsafe {
        std::slice::from_raw_parts(
            wide.as_ptr() as *const u8,
            wide.len() * std::mem::size_of::<u16>(),
        )
    };
    unsafe {
        let mut key = HKEY::default();
        RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_SET_VALUE, &mut key)
            .ok()
            .map_err(PlatformError::wrap(ErrorKind::AutostartRegistry))?;
        let result = RegSetValueExW(key, RUN_VALUE_NAME, 0, REG_SZ, Some(bytes)).ok();
        let _ = RegCloseKey(key);
        result.map_err(PlatformError::wrap(ErrorKind::AutostartRegistry))
    }
}

fn delete_hkcu_run_entry() -> PlatformResult<()> {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_SET_VALUE, &mut key).is_err() {
            return Ok(());
        }
        let result = RegDeleteValueW(key, RUN_VALUE_NAME).ok();
        let _ = RegCloseKey(key);
        match result {
            Ok(()) => Ok(()),
            Err(error) if error == Error::from(ERROR_FILE_NOT_FOUND) => Ok(()),
            Err(error) => Err(PlatformError::with_detail(ErrorKind::AutostartRegistry, error)),
        }
    }
}

fn create_elevated_task(command: &str) -> PlatformResult<()> {
    let output = run_schtasks(&[
        "/Create", "/TN", TASK_NAME, "/SC", "ONLOGON", "/RL", "HIGHEST", "/TR", command, "/F",
    ])?;
    if !output.status.success() {
        return Err(task_error(ErrorKind::AutostartTaskCreate, &output));
    }
    Ok(())
}

fn delete_elevated_task_if_present(elevated: bool) -> PlatformResult<()> {
    if !has_scheduled_task() {
        return Ok(());
    }
    let output = run_schtasks(&["/Delete", "/TN", TASK_NAME, "/F"])?;
    if !output.status.success() {
        if !elevated {
            return Err(PlatformError::new(ErrorKind::AutostartTaskNeedsAdmin));
        }
        return Err(task_error(ErrorKind::AutostartTaskDelete, &output));
    }
    Ok(())
}

fn current_startup_command() -> PlatformResult<String> {
    Ok(startup_command(&current_exe()?))
}

pub fn current_mode() -> AutostartMode {
    if has_scheduled_task() {
        AutostartMode::ElevatedTask
    } else if has_hkcu_run_entry() {
        AutostartMode::UserRun
    } else {
        AutostartMode::None
    }
}

pub fn is_enabled() -> bool {
    current_mode() != AutostartMode::None
}

/// Refreshes the stored executable path on startup without changing standard vs elevated
/// autostart mode unless permanent admin mode (`prefer_elevated`) is active.
pub fn refresh_if_enabled(prefer_elevated: bool) -> PlatformResult<AutostartMode> {
    let mode = current_mode();
    if mode == AutostartMode::None {
        return Ok(AutostartMode::None);
    }
    let command = current_startup_command()?;
    match mode {
        AutostartMode::UserRun if prefer_elevated && is_process_elevated() => {
            create_elevated_task(&command)?;
            let _ = delete_hkcu_run_entry();
            Ok(AutostartMode::ElevatedTask)
        }
        AutostartMode::UserRun => {
            write_hkcu_run_entry(&command)?;
            Ok(AutostartMode::UserRun)
        }
        AutostartMode::ElevatedTask => {
            if is_process_elevated() {
                create_elevated_task(&command)?;
                let _ = delete_hkcu_run_entry();
            }
            Ok(AutostartMode::ElevatedTask)
        }
        AutostartMode::None => Ok(AutostartMode::None),
    }
}

/// Called during permanent upgrade to Admin mode:
/// removes any non-admin `HKCU\Run` entry and migrates autostart (if previously enabled)
/// to an elevated `HIGHEST` logon task so no non-admin instance will ever launch again.
pub fn migrate_to_admin_mode() -> PlatformResult<bool> {
    let was_enabled = has_hkcu_run_entry() || has_scheduled_task();
    let _ = delete_hkcu_run_entry();
    if was_enabled {
        create_elevated_task(&current_startup_command()?)?;
    }
    Ok(was_enabled)
}

/// Called during downgrade back to Standard mode:
/// removes the elevated scheduled task and preserves autostart via `HKCU\Run` if it was enabled.
pub fn migrate_to_standard_mode() -> PlatformResult<bool> {
    let was_enabled = has_hkcu_run_entry() || has_scheduled_task();
    delete_elevated_task_if_present(true)?;
    if was_enabled {
        write_hkcu_run_entry(&current_startup_command()?)?;
    }
    Ok(was_enabled)
}

pub fn set_enabled(enabled: bool) -> PlatformResult<()> {
    let elevated = is_process_elevated();
    if enabled {
        let command = current_startup_command()?;
        if elevated {
            create_elevated_task(&command)?;
            let _ = delete_hkcu_run_entry();
        } else {
            write_hkcu_run_entry(&command)?;
        }
        Ok(())
    } else {
        delete_hkcu_run_entry()?;
        delete_elevated_task_if_present(elevated)
    }
}

pub fn startup_command(exe: &Path) -> String {
    format!("\"{}\" --autostart", exe.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::startup_command;
    use std::path::Path;

    #[test]
    fn startup_command_quotes_paths_and_starts_hidden() {
        assert_eq!(
            startup_command(Path::new(r"C:\Users\Example Apps\Nolux.exe")),
            "\"C:\\Users\\Example Apps\\Nolux.exe\" --autostart"
        );
    }
}
