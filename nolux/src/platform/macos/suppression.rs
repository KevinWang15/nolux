//! macOS suppression & keep-display-awake backend using native IOKit power assertions.
//! Works completely WITHOUT administrator/root privileges and WITHOUT spawning subprocesses.

use crate::platform::PowerQueryStatus;
use crate::state::Suppression;
use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

type IOReturn = i32;
type IOPMAssertionID = u32;
type IOPMAssertionLevel = u32;

const K_IORETURN_SUCCESS: IOReturn = 0;
const K_IOPM_ASSERTION_LEVEL_ON: IOPMAssertionLevel = 255;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithName(
        assertion_type: CFStringRef,
        assertion_level: IOPMAssertionLevel,
        assertion_name: CFStringRef,
        assertion_id: *mut IOPMAssertionID,
    ) -> IOReturn;
    fn IOPMAssertionRelease(assertion_id: IOPMAssertionID) -> IOReturn;
    fn IOPMCopyAssertionsByProcess(assertions_by_process: *mut CFDictionaryRef) -> IOReturn;
}

/// Keeps the display awake while unlocked so macOS display sleep does not race our 0-nit blackout.
pub struct DisplayWakeAssertion {
    assertion_id: Option<IOPMAssertionID>,
}

impl DisplayWakeAssertion {
    pub fn acquire() -> Self {
        let assertion_type = CFString::from_static_string("PreventUserIdleDisplaySleep");
        let assertion_name = CFString::from_static_string("Nolux active display protection");
        let mut assertion_id: IOPMAssertionID = 0;
        let rc = unsafe {
            IOPMAssertionCreateWithName(
                assertion_type.as_concrete_TypeRef(),
                K_IOPM_ASSERTION_LEVEL_ON,
                assertion_name.as_concrete_TypeRef(),
                &mut assertion_id,
            )
        };
        Self {
            assertion_id: (rc == K_IORETURN_SUCCESS).then_some(assertion_id),
        }
    }
}

impl Drop for DisplayWakeAssertion {
    fn drop(&mut self) {
        if let Some(id) = self.assertion_id.take() {
            unsafe {
                let _ = IOPMAssertionRelease(id);
            }
        }
    }
}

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
        let shared = Arc::new(WorkerShared {
            power_lock: AtomicBool::new(false),
            power_status: AtomicU8::new(status_to_u8(PowerQueryStatus::Unknown)),
            polling_paused: AtomicBool::new(false),
            stop: Mutex::new(false),
            wake: Condvar::new(),
        });
        let shared_bg = Arc::clone(&shared);
        let worker = Some(thread::spawn(move || assertion_poll_worker(shared_bg)));
        Self { shared, worker }
    }

    pub fn set_polling_paused(&self, paused: bool) {
        self.shared.polling_paused.store(paused, Ordering::Relaxed);
    }

    pub fn query(&self) -> Suppression {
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

impl Default for SuppressionMonitor {
    fn default() -> Self {
        Self::new()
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

fn assertion_poll_worker(shared: Arc<WorkerShared>) {
    let self_pid = std::process::id() as i32;
    loop {
        if !shared.polling_paused.load(Ordering::Relaxed) {
            match has_other_display_sleep_assertion(self_pid) {
                Ok(active) => {
                    shared.power_lock.store(active, Ordering::Relaxed);
                    shared
                        .power_status
                        .store(status_to_u8(PowerQueryStatus::Available), Ordering::Relaxed);
                }
                Err(()) => {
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
            .wait_timeout(guard, Duration::from_secs(2))
            .unwrap();
        if *guard {
            break;
        }
    }
}

fn is_display_assertion_type(assert_type: &str) -> bool {
    matches!(
        assert_type,
        "PreventUserIdleDisplaySleep" | "NoDisplaySleepAssertion" | "PreventSystemSleep"
    )
}

fn has_other_display_sleep_assertion(self_pid: i32) -> Result<bool, ()> {
    let mut dict_ref: CFDictionaryRef = std::ptr::null();
    let rc = unsafe { IOPMCopyAssertionsByProcess(&mut dict_ref) };
    if rc != K_IORETURN_SUCCESS || dict_ref.is_null() {
        return Err(());
    }

    let dict: CFDictionary<CFNumber, CFArray<CFDictionary<CFString, CFType>>> =
        unsafe { CFDictionary::wrap_under_create_rule(dict_ref) };
    let assert_type_key = CFString::from_static_string("AssertType");
    let (keys, values) = dict.get_keys_and_values();

    for (key_ptr, val_ptr) in keys.into_iter().zip(values) {
        let pid_num = unsafe { CFNumber::wrap_under_get_rule(key_ptr.cast()) };
        if pid_num.to_i32() == Some(self_pid) {
            continue;
        }
        let assertions: CFArray<CFDictionary<CFString, CFType>> =
            unsafe { CFArray::wrap_under_get_rule(val_ptr.cast()) };
        for entry in assertions.iter() {
            if let Some(val) = entry.find(&assert_type_key) {
                if let Some(assert_str) = val.downcast::<CFString>() {
                    if is_display_assertion_type(&assert_str.to_string()) {
                        return Ok(true);
                    }
                }
            }
        }
    }

    Ok(false)
}
