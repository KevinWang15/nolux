// Adapted from gpui-mobile by Balamurali Pandranki (Apache-2.0). See NOTICE.
//! GPUI callbacks live as long as the window. Each Android Activity needs its
//! own AccessKit delegate on the new content view. The delegate calls back on
//! the Java UI thread, while GPUI pushes tree updates on the render thread.
//!
//! AccessKit keeps requesting updates after the last client disconnects. Use
//! the Activity's AccessibilityManager listener to suspend tree construction
//! while no screen reader or automation client is connected.

use accesskit_android::{InjectingAdapter, jni as jni21};
use gpui::A11yCallbacks;
use gpui::accesskit::{ActionHandler, ActionRequest, ActivationHandler, Rect, TreeUpdate};
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

struct Shared {
    callbacks: Mutex<A11yCallbacks>,
    /// The adapter has asked for its initial tree. `accesskit_android` 0.7
    /// stays active from then on, so GPUI is not asked again by a client
    /// connecting later: [`clients_changed`] does that.
    adapter_active: AtomicBool,
    /// GPUI builds the tree: between its activation and deactivation.
    building: AtomicBool,
}

/// The installed adapter's callbacks, for the activity's native listener.
static CURRENT: Mutex<Option<Arc<Shared>>> = Mutex::new(None);

/// The window's size in physical pixels, for [`with_root_bounds`].
static ROOT_SIZE: Mutex<Option<(f64, f64)>> = Mutex::new(None);

/// Records the window's size in physical pixels. Called when the adapter is
/// installed and with every tree update, so a rotation is picked up.
pub(crate) fn set_root_size(width: f64, height: f64) {
    *ROOT_SIZE.lock() = Some((width, height));
}

/// Gives the tree's root node the window's bounds when it has none.
///
/// GPUI's root node (`Role::Window`) carries no bounds, and `accesskit_android`
/// reports the host view with the root's bounds, so the host came out as
/// `[0,0][0,0]`. `uiautomator dump` does not mind, but Appium's UiAutomator2
/// server drops an element with an empty rectangle together with all of its
/// children, so its page source ended at `android:id/content` and no GPUI
/// node could be found. Node bounds are in physical pixels from the window's
/// origin (see `gpui`'s `element.rs`), so the root is `0,0` to the window size.
pub(crate) fn with_root_bounds(mut update: TreeUpdate) -> TreeUpdate {
    let Some((width, height)) = *ROOT_SIZE.lock() else {
        return update;
    };
    let Some(root) = update.tree.as_ref().map(|tree| tree.root) else {
        return update;
    };
    for (id, node) in &mut update.nodes {
        if *id == root && node.bounds().is_none() {
            node.set_bounds(Rect {
                x0: 0.0,
                y0: 0.0,
                x1: width,
                y1: height,
            });
        }
    }
    update
}

struct Activation(Arc<Shared>);

impl ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        // A client asked for the tree: the first one for this view, or a
        // hover event (which also asks).
        self.0.adapter_active.store(true, Ordering::SeqCst);
        self.0.building.store(true, Ordering::SeqCst);
        (self.0.callbacks.lock().activation)().map(with_root_bounds)
    }
}

/// `GpuiActivity`'s `AccessibilityManager` state listener: whether any
/// accessibility client (a screen reader, UiAutomation) is connected. Runs on
/// the Java UI thread.
pub(crate) fn clients_changed(connected: bool) {
    let Some(shared) = CURRENT.lock().clone() else {
        return;
    };
    if connected {
        // The first connection to this view activates through the adapter
        // (`request_initial_tree`); this is a later one.
        if shared.adapter_active.load(Ordering::SeqCst)
            && !shared.building.swap(true, Ordering::SeqCst)
        {
            log::info!("a11y: a client connected again, GPUI builds the tree");
            let _ = (shared.callbacks.lock().activation)();
        }
    } else if shared.building.swap(false, Ordering::SeqCst) {
        log::info!("a11y: no client left, GPUI stops building the tree");
        (shared.callbacks.lock().deactivation)();
    }
}

struct Action(Arc<Shared>);

impl ActionHandler for Action {
    fn do_action(&mut self, request: ActionRequest) {
        (self.0.callbacks.lock().action)(request)
    }
}

pub(crate) fn init(callbacks: A11yCallbacks) {
    *CURRENT.lock() = Some(Arc::new(Shared {
        callbacks: Mutex::new(callbacks),
        adapter_active: AtomicBool::new(false),
        building: AtomicBool::new(false),
    }));
}

/// Attach a fresh delegate after the new Activity has its content view.
pub(crate) fn install() -> Option<InjectingAdapter> {
    let shared = CURRENT.lock().clone()?;
    clients_changed(false);
    shared.adapter_active.store(false, Ordering::SeqCst);
    // Keep the exact Activity alive for the entire JNI 0.21 call, including
    // when a replacement Activity has already become the current one.
    let host = super::jni::host_activity()?;
    let vm_ptr = super::jni::vm()?.get_raw();
    let activity_ptr = host.as_raw();
    // SAFETY: Android owns the VM and host keeps the global reference alive.
    let vm = match unsafe { jni21::JavaVM::from_raw(vm_ptr as *mut jni21::sys::JavaVM) } {
        Ok(vm) => vm,
        Err(err) => {
            log::warn!("a11y: JavaVM::from_raw failed ({err:?}), accessibility stays off");
            return None;
        }
    };
    let activity =
        unsafe { jni21::objects::JObject::from_raw(activity_ptr as jni21::sys::jobject) };
    let mut env = match vm.attach_current_thread() {
        Ok(env) => env,
        Err(err) => {
            log::warn!("a11y: attach_current_thread failed ({err:?}), accessibility stays off");
            return None;
        }
    };

    // GpuiActivity#gpuiA11yHost: the leaf view NativeActivity draws into.
    let host = match env
        .call_method(&activity, "gpuiA11yHost", "()Landroid/view/View;", &[])
        .and_then(|v| v.l())
    {
        Ok(host) if !host.is_null() => host,
        other => {
            let _ = env.exception_clear();
            log::warn!("a11y: gpuiA11yHost returned no view ({other:?}), accessibility stays off");
            return None;
        }
    };

    // `InjectingAdapter::new` panics when its Java helper class cannot be
    // loaded (an `InMemoryDexClassLoader` failure seen on Android 8.1). A
    // panic here would take the whole app down, so keep accessibility off.
    let created = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        InjectingAdapter::new(&mut env, &host, Activation(shared.clone()), Action(shared))
    }));
    match created {
        Ok(adapter) => {
            log::info!("a11y: AccessKit adapter attached to the content view");
            Some(adapter)
        }
        Err(_) => {
            // The `unwrap` that panicked left the Java exception pending.
            let detail = describe_pending_exception(&mut env);
            log::error!(
                "a11y: AccessKit adapter failed to start, accessibility stays off: {detail}"
            );
            None
        }
    }
}

/// `toString()` of the pending Java exception, its cause and its suppressed
/// exceptions (a failed class load hides the real reason there); clears it.
fn describe_pending_exception(env: &mut jni21::JNIEnv) -> String {
    use jni21::objects::{JObject, JObjectArray};
    fn text(env: &mut jni21::JNIEnv, throwable: &JObject) -> String {
        env.call_method(throwable, "toString", "()Ljava/lang/String;", &[])
            .and_then(|v| v.l())
            .ok()
            .and_then(|s| env.get_string(&s.into()).ok().map(String::from))
            .unwrap_or_else(|| "?".into())
    }
    let Ok(throwable) = env.exception_occurred() else {
        return "no pending exception".into();
    };
    let _ = env.exception_clear();
    let throwable: JObject = throwable.into();
    let mut out = text(env, &throwable);
    if let Ok(suppressed) = env
        .call_method(&throwable, "getSuppressed", "()[Ljava/lang/Throwable;", &[])
        .and_then(|v| v.l())
    {
        let suppressed = JObjectArray::from(suppressed);
        let n = env.get_array_length(&suppressed).unwrap_or(0);
        for i in 0..n {
            if let Ok(item) = env.get_object_array_element(&suppressed, i) {
                out.push_str(" | suppressed: ");
                out.push_str(&text(env, &item));
            }
        }
    }
    if let Ok(cause) = env
        .call_method(&throwable, "getCause", "()Ljava/lang/Throwable;", &[])
        .and_then(|v| v.l())
    {
        if !cause.is_null() {
            out.push_str(" | cause: ");
            out.push_str(&text(env, &cause));
        }
    }
    out
}
