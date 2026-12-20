# GPUI for Android

`gpui_android` drives a single GPUI window in an Android NativeActivity. It
owns the render thread and WGPU surface, dispatches input, and bridges the
system clipboard, keyboard, document picker and accessibility services.

## Integration

Build the application as a `cdylib` with `gpui` and `gpui_android` from the
same revision. Call `run` in the NativeActivity entry point. It invokes the
launch callback once, when the first surface is ready.

```rust
#[unsafe(no_mangle)]
fn android_main(app: gpui_android::AndroidApp) {
    gpui_android::run(app, |application| {
        application.run_embedded(|cx| {
            // Open the application's window with cx.open_window(...).
        })
    });
}
```

Compile the sources under `java/dev/gpui/android` into the APK and merge
`assets/` into the Android assets directory. Use `dev.gpui.android.GpuiActivity`
or a subclass as the launcher. Set its `android.app.lib_name` metadata to
the Rust library name without the `lib` prefix or `.so` extension. Declare
`dev.gpui.android.GpuiPathPicker` as an activity with `android:exported="false"`
for document selection.

Android can replace the activity or surface while the GPUI application
stays alive. Register `Application::on_reopen` to recreate any app-specific
native views. Use `Application::on_open_urls` for links received through
`onNewIntent`. Subclasses should forward lifecycle methods to their parent.
Acquire the current activity through `jni::activity` inside `jni::with_env`
when calling Java.

## Development

Run `cargo test -p gpui_android --lib` on the host for input and frame pacing
tests. Use `cargo ndk -t arm64-v8a --platform 28 check -p gpui_android` to
check the Android backend with the NDK. Test rendering, IME input and
activity recreation in a Vulkan-capable Android app or emulator.
