//! Mode-aware logon autostart:
//! - Standard mode uses `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (zero admin).
//! - Admin mode uses a `HIGHEST`-privilege ONLOGON scheduled task and removes any `HKCU\Run`
//!   entry so a non-admin copy can never start alongside the elevated instance.

use super::session::{is_process_elevated, to_wide};
use crate::platform::AutostartMode;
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

fn run_tool(program: &str, args: &[&str]) -> Result<Output, String> {
    Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .map_err(|error| format!("无法运行 {program}：{error}"))
}

fn task_error(action: &str, output: &Output) -> String {
    let details = String::from_utf8_lossy(&output.stderr);
    let details = details.trim();
    if details.is_empty() {
        format!("{action}失败（计划程序退出码 {:?}）", output.status.code())
    } else {
        format!("{action}失败：{details}")
    }
}

fn has_scheduled_task() -> Result<bool, String> {
    let output = run_tool("schtasks.exe", &["/Query", "/TN", TASK_NAME])?;
    Ok(output.status.success())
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

fn write_hkcu_run_entry(command: &str) -> Result<(), String> {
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
            .map_err(|e| format!("无法打开用户启动项注册表键：{e}"))?;
        let res = RegSetValueExW(key, RUN_VALUE_NAME, 0, REG_SZ, Some(bytes)).ok();
        let _ = RegCloseKey(key);
        res.map_err(|e| format!("写入开机自动启动项失败：{e}"))
    }
}

fn delete_hkcu_run_entry() -> Result<(), String> {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_SET_VALUE, &mut key).is_err() {
            return Ok(());
        }
        let res = RegDeleteValueW(key, RUN_VALUE_NAME).ok();
        let _ = RegCloseKey(key);
        match res {
            Ok(()) => Ok(()),
            Err(error) if error == Error::from(ERROR_FILE_NOT_FOUND) => Ok(()),
            Err(error) => Err(format!("删除用户开机启动项失败：{error}")),
        }
    }
}

fn create_elevated_task(command: &str) -> Result<(), String> {
    let output = run_tool(
        "schtasks.exe",
        &[
            "/Create", "/TN", TASK_NAME, "/SC", "ONLOGON", "/RL", "HIGHEST", "/TR", command, "/F",
        ],
    )?;
    if !output.status.success() {
        return Err(task_error("创建最高权限登录任务", &output));
    }
    Ok(())
}

fn delete_elevated_task_if_present(elevated: bool) -> Result<(), String> {
    if !has_scheduled_task().unwrap_or(false) {
        return Ok(());
    }
    let output = run_tool("schtasks.exe", &["/Delete", "/TN", TASK_NAME, "/F"])?;
    if !output.status.success() {
        if !elevated {
            return Err("检测到管理员开机任务：请升级或以管理员身份运行后再关闭".to_string());
        }
        return Err(task_error("删除登录任务", &output));
    }
    Ok(())
}

pub fn current_mode() -> Result<AutostartMode, String> {
    if has_scheduled_task().unwrap_or(false) {
        return Ok(AutostartMode::ElevatedTask);
    }
    if has_hkcu_run_entry() {
        return Ok(AutostartMode::UserRun);
    }
    Ok(AutostartMode::None)
}

pub fn is_enabled() -> Result<bool, String> {
    Ok(current_mode()? != AutostartMode::None)
}

/// Refreshes the stored executable path on startup without changing standard vs elevated
/// autostart mode unless permanent admin mode (`prefer_elevated`) is active.
pub fn refresh_if_enabled(prefer_elevated: bool) -> Result<AutostartMode, String> {
    let mode = current_mode()?;
    if mode == AutostartMode::None {
        return Ok(AutostartMode::None);
    }
    let exe = std::env::current_exe().map_err(|error| format!("无法确定程序位置：{error}"))?;
    let command = startup_command(&exe);
    let can_elevate = prefer_elevated && is_process_elevated();
    match mode {
        AutostartMode::UserRun => {
            if can_elevate {
                create_elevated_task(&command)?;
                let _ = delete_hkcu_run_entry();
                Ok(AutostartMode::ElevatedTask)
            } else {
                write_hkcu_run_entry(&command)?;
                Ok(AutostartMode::UserRun)
            }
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
pub fn migrate_to_admin_mode() -> Result<bool, String> {
    let had_run = has_hkcu_run_entry();
    let had_task = has_scheduled_task().unwrap_or(false);
    let _ = delete_hkcu_run_entry();

    if had_run || had_task {
        let exe = std::env::current_exe().map_err(|error| format!("无法确定程序位置：{error}"))?;
        let command = startup_command(&exe);
        create_elevated_task(&command)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// Called during downgrade back to Standard mode:
/// removes the elevated scheduled task and preserves autostart via `HKCU\Run` if it was enabled.
pub fn migrate_to_standard_mode() -> Result<bool, String> {
    let had_run = has_hkcu_run_entry();
    let had_task = has_scheduled_task().unwrap_or(false);
    delete_elevated_task_if_present(true)?;

    if had_run || had_task {
        let exe = std::env::current_exe().map_err(|error| format!("无法确定程序位置：{error}"))?;
        let command = startup_command(&exe);
        write_hkcu_run_entry(&command)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let elevated = is_process_elevated();
    if enabled {
        let exe = std::env::current_exe().map_err(|error| format!("无法确定程序位置：{error}"))?;
        let command = startup_command(&exe);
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
    fn startup_command_quotes_paths_and_minimizes() {
        assert_eq!(
            startup_command(Path::new(r"C:\Users\Example Apps\Nolux.exe")),
            "\"C:\\Users\\Example Apps\\Nolux.exe\" --autostart"
        );
    }
}
