// Adapted from gpui-mobile by Balamurali Pandranki (Apache-2.0). See NOTICE.
//! Attach Rust threads to Android and access the current Activity.
//! Keep local references inside the callback passed to [with_env].

use android_activity::AndroidApp;
use jni::{
    JavaVM,
    objects::{JObject, JString, JValue},
    refs::Global,
};
use parking_lot::Mutex;
use std::{
    ffi::c_void,
    sync::{Arc, OnceLock},
};

static VM: OnceLock<JavaVM> = OnceLock::new();
static ACTIVITY: Mutex<Option<Arc<Global<JObject<'static>>>>> = Mutex::new(None);

pub(crate) fn bind(app: &AndroidApp) -> Result<(), String> {
    // SAFETY: NativeActivity owns this VM for the life of the process and its
    // global Activity reference is valid for the duration of android_main.
    let vm = VM.get_or_init(|| unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) });
    let global = vm
        .attach_current_thread(|env| -> jni::errors::Result<_> {
            let raw = app.activity_as_ptr() as jni::sys::jobject;
            let object = unsafe { env.as_cast_raw::<JObject>(&raw)? };
            env.new_global_ref(&object)
        })
        .e()?;
    *ACTIVITY.lock() = Some(Arc::new(global));
    Ok(())
}

pub(crate) fn unbind() {
    ACTIVITY.lock().take();
}

pub(crate) fn vm() -> Option<&'static JavaVM> {
    VM.get()
}
pub(crate) fn host_activity() -> Option<Arc<Global<JObject<'static>>>> {
    ACTIVITY.lock().clone()
}

/// Run a JNI operation on this thread inside a local reference frame.
pub fn with_env<T>(f: impl FnOnce(&mut jni::Env) -> Result<T, String>) -> Result<T, String> {
    let vm = VM.get().ok_or("Android VM is unavailable")?;
    vm.attach_current_thread(|env| -> jni::errors::Result<_> {
        let result = f(env);
        if result.is_err() {
            env.exception_clear();
        }
        Ok(result)
    })
    .e()?
}

/// Obtain a local reference that stays valid if Android replaces the Activity.
pub fn activity<'local>(env: &mut jni::Env<'local>) -> Result<JObject<'local>, String> {
    let current = host_activity().ok_or("Android Activity is unavailable")?;
    env.new_local_ref(&**current).e()
}

/// Read a Java String returned by an Activity method.
pub fn get_string(env: &mut jni::Env<'_>, obj: &JObject<'_>) -> String {
    if obj.is_null() {
        return String::new();
    }
    match env.as_cast::<JString>(obj) {
        Ok(text) => text.to_string(),
        Err(error) => {
            env.exception_clear();
            log::warn!("Expected a Java String: {error}");
            String::new()
        }
    }
}

/// Extension trait for converting `jni::errors::Result<T>` to `Result<T, String>`.
pub(crate) trait JniExt<T> {
    fn e(self) -> Result<T, String>;
}

impl<T> JniExt<T> for jni::errors::Result<T> {
    fn e(self) -> Result<T, String> {
        self.map_err(|e| e.to_string())
    }
}

/// Find an application class by name using the Activity's classloader.
///
/// From native threads, `JNIEnv::FindClass` uses the system classloader
/// which doesn't know about application classes.  This helper uses the
/// Activity's classloader via `activity.getClass().getClassLoader().loadClass(name)`.
///
/// `class_name` uses Java dot notation (e.g. `"dev.gpui.android.GpuiHelper"`).
pub(crate) fn find_app_class<'local>(
    env: &mut jni::Env<'local>,
    class_name: &str,
) -> Result<jni::objects::JClass<'local>, String> {
    let act = activity(env)?;

    // activity.getClassLoader() — call on the Context instance directly.
    // Do NOT use activity.getClass().getClassLoader(): NativeActivity is a
    // framework class loaded by BootClassLoader, which cannot see app classes.
    let class_loader = env
        .call_method(
            &act,
            jni::jni_str!("getClassLoader"),
            jni::jni_sig!("()Ljava/lang/ClassLoader;"),
            &[],
        )
        .and_then(|v| v.l())
        .map_err(|e| {
            env.exception_clear();
            let msg = format!("getClassLoader failed: {e}");
            log::error!("find_app_class({class_name}): {msg}");
            msg
        })?;

    // classLoader.loadClass("dev.gpui.android.GpuiHelper")
    let jname = env.new_string(class_name).e()?;
    let loaded = env
        .call_method(
            &class_loader,
            jni::jni_str!("loadClass"),
            jni::jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
            &[JValue::Object(&jname)],
        )
        .and_then(|v| v.l())
        .map_err(|e| {
            // Print full Java stack trace to logcat, then clear.
            env.exception_describe();
            env.exception_clear();
            let msg = format!("loadClass({class_name}) failed: {e}");
            log::error!("{msg}");
            msg
        })?;

    log::debug!("find_app_class: loaded {class_name}");
    Ok(unsafe { jni::objects::JClass::from_raw(env, loaded.as_raw()) })
}
pub(crate) fn unicode_char_for_key_event(key_code: i32, action: i32, meta_state: i32) -> u32 {
    with_env(|env| {
        let key_event = match env.new_object(
            jni::jni_str!("android/view/KeyEvent"),
            jni::jni_sig!("(II)V"),
            &[JValue::Int(action), JValue::Int(key_code)],
        ) {
            Ok(o) => o,
            Err(_) => {
                env.exception_clear();
                return Ok(0);
            }
        };
        match env.call_method(
            &key_event,
            jni::jni_str!("getUnicodeChar"),
            jni::jni_sig!("(I)I"),
            &[JValue::Int(meta_state)],
        ) {
            Ok(v) => {
                let c = v.i().unwrap_or(0);
                Ok(if c > 0 { c as u32 } else { 0 })
            }
            Err(_) => {
                env.exception_clear();
                Ok(0)
            }
        }
    })
    .unwrap_or(0)
}
fn call_obj<'local>(
    env: &mut jni::Env<'local>,
    target: &JObject<'local>,
    name: &jni::strings::JNIStr,
    sig: jni::signature::MethodSignature<'_, '_>,
) -> Option<JObject<'local>> {
    match env.call_method(target, name, sig, &[]).and_then(|v| v.l()) {
        Ok(obj) if !obj.is_null() => Some(obj),
        Ok(_) => None,
        Err(_) => {
            env.exception_clear();
            None
        }
    }
}

fn active_display<'local>(
    env: &mut jni::Env<'local>,
    activity_obj: &JObject<'local>,
) -> Option<JObject<'local>> {
    if super::window::device_api_level() >= 30 {
        if let Some(d) = call_obj(
            env,
            activity_obj,
            jni::jni_str!("getDisplay"),
            jni::jni_sig!("()Landroid/view/Display;"),
        ) {
            return Some(d);
        }
    }
    let wm = call_obj(
        env,
        activity_obj,
        jni::jni_str!("getWindowManager"),
        jni::jni_sig!("()Landroid/view/WindowManager;"),
    )?;
    call_obj(
        env,
        &wm,
        jni::jni_str!("getDefaultDisplay"),
        jni::jni_sig!("()Landroid/view/Display;"),
    )
}

fn display_mode_spec(env: &mut jni::Env<'_>, mode: &JObject<'_>) -> Option<(i32, i32, f32)> {
    let w = env
        .call_method(
            mode,
            jni::jni_str!("getPhysicalWidth"),
            jni::jni_sig!("()I"),
            &[],
        )
        .and_then(|v| v.i())
        .map_err(|_| env.exception_clear())
        .ok()?;
    let h = env
        .call_method(
            mode,
            jni::jni_str!("getPhysicalHeight"),
            jni::jni_sig!("()I"),
            &[],
        )
        .and_then(|v| v.i())
        .map_err(|_| env.exception_clear())
        .ok()?;
    let hz = env
        .call_method(
            mode,
            jni::jni_str!("getRefreshRate"),
            jni::jni_sig!("()F"),
            &[],
        )
        .and_then(|v| v.f())
        .map_err(|_| env.exception_clear())
        .ok()?;
    Some((w, h, hz))
}

/// Queries the active display's `(current_hz, max_supported_hz)` at the
/// current physical resolution via JNI. Uses `Activity.getDisplay()` on
/// API 30 (accurate on foldables and multi-display devices) with a fallback
/// to `WindowManager.getDefaultDisplay()` on API 26–29. Returns `None` if
/// unavailable.
pub(crate) fn query_display_refresh_rates() -> Option<(f32, f32)> {
    with_env(|env| {
        let activity_obj = activity(env)?;
        let display = active_display(env, &activity_obj).ok_or("no active display")?;
        let current = call_obj(
            env,
            &display,
            jni::jni_str!("getMode"),
            jni::jni_sig!("()Landroid/view/Display$Mode;"),
        )
        .ok_or("getMode returned null")?;
        let (cur_w, cur_h, cur_hz) = display_mode_spec(env, &current).ok_or("mode query failed")?;
        let mut max_hz = cur_hz;
        if let Some(modes_obj) = call_obj(
            env,
            &display,
            jni::jni_str!("getSupportedModes"),
            jni::jni_sig!("()[Landroid/view/Display$Mode;"),
        ) {
            if let Ok(modes) = env.cast_local::<jni::objects::JObjectArray<'_>>(modes_obj) {
                for ix in 0..modes.len(env).unwrap_or(0) {
                    let Ok(mode) = modes.get_element(env, ix) else {
                        env.exception_clear();
                        continue;
                    };
                    if mode.is_null() {
                        continue;
                    }
                    if let Some((w, h, hz)) = display_mode_spec(env, &mode) {
                        if w == cur_w && h == cur_h && hz > max_hz {
                            max_hz = hz;
                        }
                    }
                }
            } else {
                env.exception_clear();
            }
        }
        Ok((cur_hz, max_hz))
    })
    .ok()
}
/// The Java-side `InputProxy` belongs to the Activity, so an Activity recreation takes
/// the IME with it — while GPUI still considers the same field focused and therefore
/// never asks for the keyboard again. Remembering the request lets a new Activity put
/// the IME back; see [`restore_keyboard`].
static SHOWN_KEYBOARD: std::sync::Mutex<Option<KeyboardType>> = std::sync::Mutex::new(None);

/// Re-request the keyboard on the current Activity if one was showing.
///
/// Called by [`super::host`] once a recreated Activity's surface is attached. A fresh
/// IME session is started, which is what we want: the proxy is a new object.
pub(crate) fn restore_keyboard() {
    let keyboard_type = *SHOWN_KEYBOARD.lock().expect("poisoned");
    if let Some(keyboard_type) = keyboard_type {
        log::info!("restore_keyboard: re-showing {keyboard_type:?} on the new Activity");
        show_keyboard(keyboard_type);
    }
}

/// Show the UI-thread EditText proxy supplied by GpuiActivity.
///
/// Unlike NativeActivity's key-event-only connection, its InputConnection
/// supports composing text, commits and Unicode surrounding-text deletion.
pub fn show_keyboard(keyboard_type: KeyboardType) {
    *SHOWN_KEYBOARD.lock().expect("poisoned") = Some(keyboard_type);
    let kind = match keyboard_type {
        KeyboardType::Default => 0,
        KeyboardType::EmailAddress => 1,
        KeyboardType::Phone => 2,
        KeyboardType::NumberPad => 3,
        KeyboardType::URL => 4,
        KeyboardType::Decimal => 5,
    };
    let session = super::text_input::new_session();
    if let Err(error) = with_env(|env| {
        let activity = activity(env)?;
        env.call_method(
            &activity,
            jni::jni_str!("gpuiShowKeyboard"),
            jni::jni_sig!("(IJ)V"),
            &[JValue::Int(kind), JValue::Long(session as i64)],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }) {
        log::warn!("IME requires GpuiActivity: {error}");
        let _ = with_env(|env| {
            env.exception_clear();
            Ok(())
        });
    }
}

/// Hide the software keyboard on Android.
///
/// Invalidates queued IME callbacks and clears the native composition buffer.
pub fn hide_keyboard() {
    *SHOWN_KEYBOARD.lock().expect("poisoned") = None;
    let session = super::text_input::new_session();
    let _ = with_env(|env| {
        let activity = activity(env)?;
        let result = env.call_method(
            &activity,
            jni::jni_str!("gpuiHideKeyboard"),
            jni::jni_sig!("(J)V"),
            &[JValue::Long(session as i64)],
        );
        env.exception_clear();
        result.map_err(|e| e.to_string())?;
        Ok(())
    });
}

pub(super) fn reset_keyboard_composition() {
    let session = super::text_input::new_session();
    let _ = with_env(|env| {
        let activity = activity(env)?;
        let result = env.call_method(
            &activity,
            jni::jni_str!("gpuiResetComposition"),
            jni::jni_sig!("(J)V"),
            &[JValue::Long(session as i64)],
        );
        env.exception_clear();
        result.map_err(|e| e.to_string())?;
        Ok(())
    });
}

/// Receive Java InputConnection updates without touching GPUI on the UI thread.
///
/// # Safety
/// Called by JNI with a valid Java string and JNI call frame.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_dev_gpui_android_GpuiActivity_nativeIme(
    _env: *mut c_void,
    _class: *mut c_void,
    session: i64,
    kind: i32,
    text: *mut c_void,
    start: i32,
    end: i32,
) {
    let _ = with_env(|env| {
        let text = unsafe { JObject::from_raw(env, text as jni::sys::jobject) };
        super::text_input::enqueue(super::text_input::ImeEvent {
            session: session as u64,
            kind,
            text: get_string(env, &text),
            start: start.max(0) as usize,
            end: end.max(0) as usize,
        });
        Ok(())
    });
}

/// `GpuiActivity`'s `AccessibilityManager` state listener: an
/// accessibility client (a screen reader, UiAutomation) connected or the last
/// one left. Switches GPUI's accessibility tree on or off (see `a11y.rs`).
///
/// # Safety
/// Called by JNI on the UI thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Java_dev_gpui_android_GpuiActivity_nativeA11yClients(
    _env: *mut c_void,
    _class: *mut c_void,
    connected: u8,
) {
    super::a11y::clients_changed(connected != 0);
}

#[unsafe(no_mangle)]
unsafe extern "system" fn Java_dev_gpui_android_GpuiActivity_nativeOpenUrl(
    _env: *mut c_void,
    _class: *mut c_void,
    url: *mut c_void,
) {
    let _ = with_env(|env| {
        // SAFETY: the Java caller supplies a String in the current JNI frame.
        let object = unsafe { JObject::from_raw(env, url.cast()) };
        super::host::open_url(get_string(env, &object));
        Ok(())
    });
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyboardType {
    /// Standard text keyboard.
    #[default]
    Default,
    /// Keyboard optimized for email addresses (includes @ and .).
    EmailAddress,
    /// Phone number pad.
    Phone,
    /// Numeric keypad (digits only).
    NumberPad,
    /// Keyboard optimized for URL entry.
    URL,
    /// Decimal number pad (digits and decimal point).
    Decimal,
}
