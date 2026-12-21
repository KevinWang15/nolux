//! Global macOS blackout hotkey (`⌃⌘W`) using Carbon `RegisterEventHotKey`.
//! Unlike `CGEventTap` or global `NSEvent` monitors, Carbon hotkeys work system-wide
//! with ZERO Accessibility and ZERO Input Monitoring permissions.

use crate::platform::{ErrorKind, PlatformError, PlatformResult};
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};

const K_EVENT_CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const K_EVENT_HOT_KEY_PRESSED: u32 = 5;
const HOTKEY_SIGNATURE: u32 = u32::from_be_bytes(*b"NLUX");
const HOTKEY_ID: u32 = 1;

/// ANSI virtual keycode for `W` on macOS (`kVK_ANSI_W`).
const K_VK_ANSI_W: u32 = 0x0D;
/// Carbon modifier mask: `cmdKey` (1 << 8) | `controlKey` (1 << 12).
const CMD_KEY: u32 = 1 << 8;
const CONTROL_KEY: u32 = 1 << 12;

type OSStatus = i32;
type EventTargetRef = *mut c_void;
type EventHandlerRef = *mut c_void;
type EventHotKeyRef = *mut c_void;
type EventHandlerCallRef = *mut c_void;
type EventRef = *mut c_void;

type EventHandlerProcPtr =
    unsafe extern "C" fn(EventHandlerCallRef, EventRef, *mut c_void) -> OSStatus;

#[repr(C)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

#[repr(C)]
struct EventHotKeyID {
    signature: u32,
    id: u32,
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> EventTargetRef;
    fn InstallEventHandler(
        target: EventTargetRef,
        handler: EventHandlerProcPtr,
        num_types: u32,
        list: *const EventTypeSpec,
        user_data: *mut c_void,
        out_ref: *mut EventHandlerRef,
    ) -> OSStatus;
    fn RemoveEventHandler(handler: EventHandlerRef) -> OSStatus;
    fn RegisterEventHotKey(
        hot_key_code: u32,
        hot_key_modifiers: u32,
        hot_key_id: EventHotKeyID,
        target: EventTargetRef,
        options: u32,
        out_ref: *mut EventHotKeyRef,
    ) -> OSStatus;
    fn UnregisterEventHotKey(hot_key: EventHotKeyRef) -> OSStatus;
}

static HOTKEY_TRIGGERED: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn hotkey_handler(
    _next: EventHandlerCallRef,
    _event: EventRef,
    _user_data: *mut c_void,
) -> OSStatus {
    HOTKEY_TRIGGERED.store(true, Ordering::Release);
    0
}

pub struct GlobalBlackoutHotkey {
    handler_ref: EventHandlerRef,
    hotkey_ref: EventHotKeyRef,
}

impl GlobalBlackoutHotkey {
    pub fn register() -> PlatformResult<Self> {
        unsafe {
            let target = GetApplicationEventTarget();
            if target.is_null() {
                return Err(PlatformError::with_detail(
                    ErrorKind::HotkeyRegister,
                    "GetApplicationEventTarget returned null",
                ));
            }

            let spec = EventTypeSpec {
                event_class: K_EVENT_CLASS_KEYBOARD,
                event_kind: K_EVENT_HOT_KEY_PRESSED,
            };
            let mut handler_ref: EventHandlerRef = null_mut();
            let status =
                InstallEventHandler(target, hotkey_handler, 1, &spec, null_mut(), &mut handler_ref);
            if status != 0 {
                return Err(PlatformError::with_detail(
                    ErrorKind::HotkeyRegister,
                    format!("InstallEventHandler OSStatus {status}"),
                ));
            }

            let mut hotkey_ref: EventHotKeyRef = null_mut();
            let hot_key_id = EventHotKeyID {
                signature: HOTKEY_SIGNATURE,
                id: HOTKEY_ID,
            };
            let status = RegisterEventHotKey(
                K_VK_ANSI_W,
                CMD_KEY | CONTROL_KEY,
                hot_key_id,
                target,
                0,
                &mut hotkey_ref,
            );
            if status != 0 {
                let _ = RemoveEventHandler(handler_ref);
                return Err(PlatformError::with_detail(
                    ErrorKind::HotkeyRegister,
                    format!("RegisterEventHotKey OSStatus {status}"),
                ));
            }

            Ok(Self {
                handler_ref,
                hotkey_ref,
            })
        }
    }

    pub fn take_triggered(&self) -> bool {
        HOTKEY_TRIGGERED.swap(false, Ordering::AcqRel)
    }
}

impl Drop for GlobalBlackoutHotkey {
    fn drop(&mut self) {
        unsafe {
            if !self.hotkey_ref.is_null() {
                let _ = UnregisterEventHotKey(self.hotkey_ref);
                self.hotkey_ref = null_mut();
            }
            if !self.handler_ref.is_null() {
                let _ = RemoveEventHandler(self.handler_ref);
                self.handler_ref = null_mut();
            }
        }
    }
}
