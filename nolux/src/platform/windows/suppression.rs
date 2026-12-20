//! Non-blocking suppression monitor:
//! - `SHQueryUserNotificationState` runs inline (works in both Standard and Admin mode).
//! - Display power-request polling (`powercfg /requests`) runs ONLY in Admin mode on a
//!   dedicated background worker thread so it never stalls the GPUI UI thread or wastes
//!   process spawns in Standard mode.

use super::session::is_process_elevated;
use crate::platform::PowerQueryStatus;
use crate::state::Suppression;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};

fn status_to_u8(status: PowerQueryStatus) -> u8 {
    match status {
        PowerQueryStatus::Unknown => 0,
        PowerQueryStatus::Available => 1,
        PowerQueryStatus::NeedsAdministrator => 2,
        PowerQueryStatus::Unavailable => 3,
    }
}

fn status_from_u8(value: u8) -> PowerQueryStatus {
    match value {
        1 => PowerQueryStatus::Available,
        2 => PowerQueryStatus::NeedsAdministrator,
        3 => PowerQueryStatus::Unavailable,
        _ => PowerQueryStatus::Unknown,
    }
}

struct WorkerShared {
    power_lock: AtomicBool,
    power_status: AtomicU8,
    polling_paused: AtomicBool,
    stop: Mutex<bool>,
    wake: Condvar,
}

pub struct SuppressionMonitor {
    shared: Arc<WorkerShared>,
    worker: Option<JoinHandle<()>>,
}

impl SuppressionMonitor {
    pub fn new() -> Self {
        let elevated = is_process_elevated();
        let initial_status = if elevated {
            PowerQueryStatus::Unknown
        } else {
            PowerQueryStatus::NeedsAdministrator
        };

        let shared = Arc::new(WorkerShared {
            power_lock: AtomicBool::new(false),
            power_status: AtomicU8::new(status_to_u8(initial_status)),
            polling_paused: AtomicBool::new(false),
            stop: Mutex::new(false),
            wake: Condvar::new(),
        });

        let worker = if elevated {
            let shared_bg = Arc::clone(&shared);
            Some(thread::spawn(move || power_poll_worker(shared_bg)))
        } else {
            None
        };

        Self { shared, worker }
    }

    /// Pause background `powercfg` polling while the session is locked or blackout is active.
    pub fn set_polling_paused(&self, paused: bool) {
        self.shared.polling_paused.store(paused, Ordering::Relaxed);
    }

    pub fn query(&self) -> Suppression {
        unsafe {
            if let Ok(state) = SHQueryUserNotificationState() {
                match state {
                    QUNS_RUNNING_D3D_FULL_SCREEN => return Suppression::DirectXFullScreen,
                    QUNS_BUSY => return Suppression::FullScreen,
                    QUNS_PRESENTATION_MODE => return Suppression::Presentation,
                    _ => {}
                }
            }
        }

        if self.shared.power_lock.load(Ordering::Relaxed) {
            Suppression::DisplayPowerRequest
        } else {
            Suppression::None
        }
    }

    pub fn power_status(&self) -> PowerQueryStatus {
        status_from_u8(self.shared.power_status.load(Ordering::Relaxed))
    }
}

impl Drop for SuppressionMonitor {
    fn drop(&mut self) {
        if let Ok(mut stop) = self.shared.stop.lock() {
            *stop = true;
            self.shared.wake.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn power_poll_worker(shared: Arc<WorkerShared>) {
    loop {
        if !shared.polling_paused.load(Ordering::Relaxed) {
            match query_display_power_request() {
                Ok(active) => {
                    shared.power_lock.store(active, Ordering::Relaxed);
                    shared
                        .power_status
                        .store(status_to_u8(PowerQueryStatus::Available), Ordering::Relaxed);
                }
                Err(PowerQueryError::AccessDenied) => {
                    shared.power_lock.store(false, Ordering::Relaxed);
                    shared.power_status.store(
                        status_to_u8(PowerQueryStatus::NeedsAdministrator),
                        Ordering::Relaxed,
                    );
                    // No point retrying powercfg if token lacks elevation.
                    break;
                }
                Err(PowerQueryError::Other) => {
                    shared.power_lock.store(false, Ordering::Relaxed);
                    shared
                        .power_status
                        .store(status_to_u8(PowerQueryStatus::Unavailable), Ordering::Relaxed);
                }
            }
        }

        let guard = shared.stop.lock().unwrap();
        if *guard {
            break;
        }
        let (guard, _) = shared
            .wake
            .wait_timeout(guard, Duration::from_secs(3))
            .unwrap();
        if *guard {
            break;
        }
    }
}

#[derive(Debug)]
enum PowerQueryError {
    AccessDenied,
    Other,
}

fn query_display_power_request() -> Result<bool, PowerQueryError> {
    let output = Command::new("powercfg.exe")
        .arg("/requests")
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .map_err(|_| PowerQueryError::Other)?;
    if !output.status.success() {
        return Err(PowerQueryError::AccessDenied);
    }

    let text = String::from_utf8_lossy(&output.stdout);
    let self_name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|s| s.to_string_lossy().to_lowercase()))
        .unwrap_or_else(|| "nolux.exe".to_string());
    Ok(parse_display_section(&text, &self_name))
}

fn parse_display_section(text: &str, self_name: &str) -> bool {
    let mut in_display = false;
    let mut blocks = Vec::<String>::new();
    let mut current = String::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("DISPLAY:") {
            in_display = true;
            continue;
        }
        if !in_display {
            continue;
        }
        if matches!(
            trimmed.to_ascii_uppercase().as_str(),
            "SYSTEM:" | "AWAYMODE:" | "EXECUTION:" | "PERFBOOST:" | "ACTIVELOCKSCREEN:"
        ) {
            break;
        }
        if trimmed.is_empty() {
            if !current.trim().is_empty() {
                blocks.push(std::mem::take(&mut current));
            }
        } else {
            current.push_str(trimmed);
            current.push('\n');
        }
    }
    if !current.trim().is_empty() {
        blocks.push(current);
    }

    blocks.into_iter().any(|block| {
        let lower = block.to_lowercase();
        let empty =
            lower.contains("none.") || block.contains('无') || lower.contains("no requests");
        let only_us = lower.contains(self_name) && !has_other_request(&lower, self_name);
        !empty
            && !only_us
            && (lower.contains("[process]")
                || lower.contains("[driver]")
                || lower.contains("[service]"))
    })
}

fn has_other_request(block_lower: &str, self_name: &str) -> bool {
    block_lower.lines().any(|line| {
        let request_line =
            line.contains("[process]") || line.contains("[driver]") || line.contains("[service]");
        request_line && !line.contains(self_name)
    })
}

#[cfg(test)]
mod tests {
    use super::parse_display_section;

    #[test]
    fn no_display_request() {
        assert!(!parse_display_section(
            "DISPLAY:\nNone.\n\nSYSTEM:\nNone.",
            "nolux.exe"
        ));
        assert!(!parse_display_section(
            "DISPLAY:\n无。\n\nSYSTEM:\n无。",
            "nolux.exe"
        ));
    }

    #[test]
    fn video_display_request_is_detected() {
        let text =
            "DISPLAY:\n[PROCESS] \\Device\\HarddiskVolume4\\Video\\player.exe\n\nSYSTEM:\nNone.";
        assert!(parse_display_section(text, "nolux.exe"));
    }

    #[test]
    fn our_keep_display_awake_request_is_ignored() {
        let text =
            "DISPLAY:\n[PROCESS] \\Device\\HarddiskVolume4\\Apps\\Nolux.exe\n\nSYSTEM:\nNone.";
        assert!(!parse_display_section(text, "nolux.exe"));
    }

    #[test]
    fn another_request_is_not_hidden_by_ours() {
        let text = "DISPLAY:\n[PROCESS] C:\\Apps\\Nolux.exe\n\n[PROCESS] C:\\Video\\player.exe\n\nSYSTEM:\nNone.";
        assert!(parse_display_section(text, "nolux.exe"));
    }
}
