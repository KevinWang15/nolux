//! GPUI for Android NativeActivity. See the crate README for APK integration.
//!
//! Android owns each Activity's main loop. [run] forwards its events to a
//! single persistent GPUI thread and launches the app on the first surface.

#[cfg(any(target_os = "android", test))]
mod frame_pacer;
#[cfg(any(target_os = "android", test))]
mod keyboard;
#[cfg(any(target_os = "android", test))]
mod text_input;
#[cfg(any(target_os = "android", test))]
mod touch;

#[cfg(target_os = "android")]
mod a11y;
#[cfg(target_os = "android")]
mod clipboard;
#[cfg(target_os = "android")]
mod dispatcher;
#[cfg(target_os = "android")]
mod document_picker;
#[cfg(target_os = "android")]
mod frame_source;
#[cfg(target_os = "android")]
mod host;
#[cfg(target_os = "android")]
pub mod jni;
#[cfg(target_os = "android")]
mod platform;
#[cfg(target_os = "android")]
mod url;
#[cfg(target_os = "android")]
mod window;

#[cfg(target_os = "android")]
pub use {android_activity::AndroidApp, host::run, platform::current_platform, url::launch_url};
