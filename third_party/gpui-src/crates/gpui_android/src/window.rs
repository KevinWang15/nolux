// Adapted from gpui-mobile by Balamurali Pandranki (Apache-2.0). See NOTICE.
//! The application and WGPU device survive replacement of the Android surface.

use crate::{a11y, frame_source, jni as bridge, text_input, touch::Contacts};
use anyhow::Result;
use futures::channel::oneshot;
use gpui::{
    AnyWindowHandle, Bounds, Capslock, DevicePixels, DispatchEventResult, DisplayId, GpuSpecs,
    Modifiers, Pixels, PlatformAtlas, PlatformDisplay, PlatformInput, PlatformInputHandler,
    PlatformWindow, PromptButton, PromptLevel, RequestFrameOptions, Size, TouchPhase,
    WindowAppearance, WindowBackgroundAppearance, WindowBounds, WindowControlArea,
    WindowVisibility, px, size,
};
use gpui_wgpu::{GpuContext, WgpuRenderer, WgpuSurfaceConfig, wgpu};
use ndk::native_window::NativeWindow;
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    rc::Rc,
    sync::{Arc, OnceLock},
    time::Duration,
};

/// Own an NDK reference for as long as WGPU has the surface.
#[derive(Clone, Debug)]
struct Surface(NativeWindow);

impl HasWindowHandle for Surface {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.0.window_handle()
    }
}
impl HasDisplayHandle for Surface {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::android())
    }
}

impl Surface {
    fn config(&self) -> WgpuSurfaceConfig {
        WgpuSurfaceConfig {
            size: size(DevicePixels(self.0.width()), DevicePixels(self.0.height())),
            transparent: false,
            preferred_present_mode: Some(wgpu::PresentMode::Mailbox),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Display {
    size: Cell<Size<DevicePixels>>,
    scale: Cell<f32>,
}

impl PlatformDisplay for Display {
    fn id(&self) -> DisplayId {
        DisplayId::new(0)
    }
    fn uuid(&self) -> Result<uuid::Uuid> {
        Ok(uuid::Uuid::new_v5(
            &uuid::Uuid::NAMESPACE_OID,
            b"android-primary",
        ))
    }
    fn bounds(&self) -> Bounds<Pixels> {
        let physical = self.size.get();
        let factor = self.scale.get();
        Bounds::new(
            Default::default(),
            size(
                px(physical.width.0 as f32 / factor),
                px(physical.height.0 as f32 / factor),
            ),
        )
    }
    fn scale_factor(&self) -> f32 {
        self.scale.get()
    }
    fn refresh_interval(&self) -> Option<Duration> {
        Some(frame_source::refresh_interval())
    }
}

#[derive(Default)]
struct Callbacks {
    frame: RefCell<Option<Box<dyn FnMut(RequestFrameOptions)>>>,
    input: RefCell<Option<Box<dyn FnMut(PlatformInput) -> DispatchEventResult>>>,
    resize: RefCell<Option<Box<dyn FnMut(Size<Pixels>, f32)>>>,
    active: RefCell<Option<Box<dyn FnMut(bool)>>>,
    visibility: RefCell<Option<Box<dyn FnMut(WindowVisibility)>>>,
    close: RefCell<Option<Box<dyn FnOnce()>>>,
}

pub(crate) struct AndroidWindow {
    pub caps: Cell<bool>,
    pub handle: Cell<Option<AnyWindowHandle>>,
    pub display: Rc<Display>,
    renderer: RefCell<WgpuRenderer>,
    gpu: GpuContext,
    surface: RefCell<Option<Surface>>,
    active: Cell<bool>,
    redraw: Cell<bool>,
    contacts: RefCell<Contacts>,
    handler: RefCell<Option<PlatformInputHandler>>,
    accessibility: RefCell<Option<accesskit_android::InjectingAdapter>>,
    callbacks: Callbacks,
}

impl AndroidWindow {
    pub fn new(native: NativeWindow, scale: f32) -> Result<Self> {
        request_high_frame_rate(&native);
        let gpu = Rc::new(RefCell::new(None));
        let surface = Surface(native);
        let display = Rc::new(Display {
            size: Cell::new(surface.config().size),
            scale: Cell::new(scale),
        });
        let renderer = WgpuRenderer::new(gpu.clone(), &surface, surface.config(), None)?;
        Ok(Self {
            caps: Cell::default(),
            handle: Cell::default(),
            display,
            renderer: RefCell::new(renderer),
            gpu,
            surface: RefCell::new(Some(surface)),
            active: Cell::new(false),
            redraw: Cell::new(true),
            contacts: RefCell::default(),
            handler: RefCell::default(),
            accessibility: RefCell::default(),
            callbacks: Callbacks::default(),
        })
    }

    pub fn attach(&self, native: NativeWindow, scale: f32) -> Result<()> {
        let next = Surface(native);
        let config = next.config();
        let physical = config.size;
        let changed = self
            .surface
            .borrow()
            .as_ref()
            .is_none_or(|old| old.0 != next.0);
        let resized = physical != self.display.size.get();
        if changed {
            request_high_frame_rate(&next.0);
            let gpu = self.gpu.borrow();
            let instance = &gpu
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("Android GPU unavailable"))?
                .instance;
            self.renderer
                .borrow_mut()
                .replace_surface(&next, config, instance)?;
            self.surface.replace(Some(next));
            bridge::restore_keyboard();
        } else if resized {
            self.renderer.borrow_mut().update_drawable_size(physical);
        }
        if resized || self.display.scale.get() != scale {
            self.display.scale.set(scale);
            self.display.size.set(physical);
            if let Some(callback) = self.callbacks.resize.borrow_mut().as_mut() {
                callback(self.display.bounds().size, scale);
            }
        }
        if changed || resized {
            self.redraw.set(true);
            frame_source::resume();
        }
        Ok(())
    }

    pub fn detach(&self) {
        self.set_active(false);
        self.renderer.borrow_mut().unconfigure_surface();
        self.surface.take();
    }

    pub fn is_active(&self) -> bool {
        self.active.get()
    }
    pub fn set_active(&self, active: bool) {
        let active = active && self.surface.borrow().is_some();
        if self.active.replace(active) == active {
            return;
        }
        if active {
            self.redraw.set(true);
            frame_source::resume();
        } else {
            self.cancel_touches();
        }
        if let Some(callback) = self.callbacks.active.borrow_mut().as_mut() {
            callback(active);
        }
        if let Some(callback) = self.callbacks.visibility.borrow_mut().as_mut() {
            callback(self.visibility());
        }
    }
    fn visibility(&self) -> WindowVisibility {
        if self.is_active() {
            WindowVisibility::Visible
        } else {
            WindowVisibility::Hidden
        }
    }

    pub fn attach_accessibility(&self) {
        self.accessibility.take();
        let size = self.display.size.get();
        a11y::set_root_size(size.width.0.into(), size.height.0.into());
        self.accessibility.replace(a11y::install());
    }

    pub fn request_frame(&self) {
        let dirty = self.drain_ime();
        let (signal_at, signal_source) = frame_source::take_vsync_signal();
        if let Some(callback) = self.callbacks.frame.borrow_mut().as_mut() {
            callback(RequestFrameOptions {
                require_presentation: false,
                force_render: self.redraw.replace(false) || dirty,
                signal_at,
                signal_source,
            });
        }
    }

    fn drain_ime(&self) -> bool {
        let Some(callbacks) = &mut *self.callbacks.input.borrow_mut() else {
            return false;
        };
        text_input::drain(&self.handler, callbacks.as_mut())
    }

    pub fn input(&self, event: PlatformInput) {
        if let Some(callback) = self.callbacks.input.borrow_mut().as_mut() {
            callback(event);
        }
    }

    pub fn touch(&self, id: i32, phase: TouchPhase, x: f32, y: f32) {
        if phase == TouchPhase::Started {
            self.drain_ime();
            text_input::finish_composition(&self.handler);
        }
        if let Some(event) =
            self.contacts
                .borrow_mut()
                .update(id, phase, x, y, self.display.scale.get())
        {
            self.input(PlatformInput::Touch(event));
        }
    }

    pub fn cancel_touches(&self) {
        for event in self.contacts.borrow_mut().cancel() {
            self.input(PlatformInput::Touch(event));
        }
    }
}

pub(crate) struct WindowAdapter(pub Rc<AndroidWindow>);

impl HasWindowHandle for WindowAdapter {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let surface = self.0.surface.borrow();
        let handle = surface
            .as_ref()
            .ok_or(HandleError::Unavailable)?
            .window_handle()?;
        // SAFETY: the render thread holds a NativeWindow reference until it
        // processes the next surface event, after this GPUI callback returns.
        Ok(unsafe { WindowHandle::borrow_raw(handle.as_raw()) })
    }
}
impl HasDisplayHandle for WindowAdapter {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::android())
    }
}

impl PlatformWindow for WindowAdapter {
    fn on_display_changed(&self, _: Box<dyn FnMut()>) {}
    fn display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        Some(self.0.display.clone())
    }
    fn scale_factor(&self) -> f32 {
        self.0.display.scale.get()
    }
    fn bounds(&self) -> Bounds<Pixels> {
        self.0.display.bounds()
    }
    fn is_maximized(&self) -> bool {
        true
    }
    fn visibility(&self) -> WindowVisibility {
        self.0.visibility()
    }
    fn window_bounds(&self) -> WindowBounds {
        WindowBounds::Fullscreen(self.bounds())
    }
    fn content_size(&self) -> Size<Pixels> {
        self.bounds().size
    }
    fn resize(&mut self, _: Size<Pixels>) {}
    fn appearance(&self) -> WindowAppearance {
        WindowAppearance::Light
    }
    fn mouse_position(&self) -> gpui::Point<Pixels> {
        Default::default()
    }
    fn modifiers(&self) -> Modifiers {
        Modifiers::default()
    }
    fn capslock(&self) -> Capslock {
        Capslock {
            on: self.0.caps.get(),
        }
    }
    fn set_input_handler(&mut self, handler: PlatformInputHandler) {
        self.0.handler.replace(Some(handler));
    }
    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.0.handler.take()
    }
    fn a11y_init(&self, callbacks: gpui::A11yCallbacks) {
        a11y::init(callbacks);
        self.0.attach_accessibility();
    }
    fn a11y_tree_update(&self, update: gpui::accesskit::TreeUpdate) {
        let size = self.0.display.size.get();
        a11y::set_root_size(size.width.0.into(), size.height.0.into());
        if let Some(adapter) = self.0.accessibility.borrow_mut().as_mut() {
            adapter.update_if_active(|| a11y::with_root_bounds(update));
        }
    }
    fn text_input_state_changed(&self, change: gpui::TextInputStateChange) {
        match change {
            gpui::TextInputStateChange::FocusGained => {
                bridge::show_keyboard(bridge::KeyboardType::Default)
            }
            gpui::TextInputStateChange::FocusLost => bridge::hide_keyboard(),
            _ => {}
        }
    }
    fn prompt(
        &self,
        _: PromptLevel,
        _: &str,
        _: Option<&str>,
        _: &[PromptButton],
    ) -> Option<oneshot::Receiver<usize>> {
        None
    }
    fn activate(&self) {}
    fn is_active(&self) -> bool {
        self.0.is_active()
    }
    fn is_hovered(&self) -> bool {
        false
    }
    fn background_appearance(&self) -> WindowBackgroundAppearance {
        WindowBackgroundAppearance::Opaque
    }
    fn set_title(&mut self, _: &str) {}
    fn set_background_appearance(&self, _: WindowBackgroundAppearance) {}
    fn minimize(&self) {}
    fn zoom(&self) {}
    fn toggle_fullscreen(&self) {}
    fn is_fullscreen(&self) -> bool {
        true
    }
    fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>) {
        self.0.callbacks.frame.replace(Some(callback));
    }
    fn on_input(&self, callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        self.0.callbacks.input.replace(Some(callback));
    }
    fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>) {
        self.0.callbacks.active.replace(Some(callback));
    }
    fn on_visibility_change(&self, callback: Box<dyn FnMut(WindowVisibility)>) {
        self.0.callbacks.visibility.replace(Some(callback));
    }
    fn on_hover_status_change(&self, _: Box<dyn FnMut(bool)>) {}
    fn on_resize(&self, callback: Box<dyn FnMut(Size<Pixels>, f32)>) {
        self.0.callbacks.resize.replace(Some(callback));
    }
    fn on_moved(&self, _: Box<dyn FnMut()>) {}
    fn on_should_close(&self, _: Box<dyn FnMut() -> bool>) {}
    fn on_hit_test_window_control(&self, _: Box<dyn FnMut() -> Option<WindowControlArea>>) {}
    fn on_close(&self, callback: Box<dyn FnOnce()>) {
        self.0.callbacks.close.replace(Some(callback));
    }
    fn on_appearance_changed(&self, _: Box<dyn FnMut()>) {}
    fn frame_waker(&self) -> Option<Rc<dyn Fn()>> {
        Some(Rc::new(frame_source::schedule_frame))
    }
    fn schedule_frame(&self) {
        frame_source::schedule_frame();
    }
    fn draw(&self, scene: &gpui::Scene) {
        if self.0.surface.borrow().is_some() {
            self.0.renderer.borrow_mut().draw(scene);
        }
    }
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.0.renderer.borrow().sprite_atlas().clone()
    }
    fn is_subpixel_rendering_supported(&self) -> bool {
        self.0.renderer.borrow().supports_dual_source_blending()
    }
    fn gpu_specs(&self) -> Option<GpuSpecs> {
        self.0.renderer.borrow().gpu_specs()
    }
    fn update_ime_position(&self, bounds: Bounds<Pixels>) {
        let _ = bridge::with_env(|env| {
            let activity = bridge::activity(env)?;
            let scale = self.scale_factor();
            let coords = [bounds.origin.x, bounds.origin.y, bounds.size.height]
                .map(|n| jni::objects::JValue::Float(f32::from(n) * scale));
            env.call_method(
                &activity,
                jni::jni_str!("gpuiUpdateCursor"),
                jni::jni_sig!("(FFF)V"),
                &coords,
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
        });
    }
}
type SetFrameRateFn = unsafe extern "C" fn(*mut ndk_sys::ANativeWindow, f32, i8) -> i32;
type SetFrameRateWithChangeStrategyFn =
    unsafe extern "C" fn(*mut ndk_sys::ANativeWindow, f32, i8, i8) -> i32;

const DEFAULT_FRAME_RATE_COMPATIBILITY: i8 = 0;
const ONLY_IF_SEAMLESS: i8 = 0;
const FALLBACK_HIGH_FRAME_RATE: f32 = 120.0;

// Resolve an optional libandroid symbol at runtime.
//
// Linking API 30/31 frame-rate entry points directly would make the shared
// library fail to `dlopen` on older devices before our own code runs, so we
// always go through `dlsym`. Keep this dynamic lookup even if `ndk` grows
// nicer wrappers — reintroducing a static link would crash on pre-API-30.
fn load_libandroid_symbol(name: &std::ffi::CStr) -> *mut c_void {
    static LIBANDROID: OnceLock<usize> = OnceLock::new();
    let handle = *LIBANDROID.get_or_init(|| {
        let ptr =
            unsafe { libc::dlopen(c"libandroid.so".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        ptr as usize
    }) as *mut c_void;
    if !handle.is_null() {
        let sym = unsafe { libc::dlsym(handle, name.as_ptr()) };
        if !sym.is_null() {
            return sym;
        }
    }
    unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) }
}

fn load_set_frame_rate() -> Option<SetFrameRateFn> {
    static SYMBOL: OnceLock<Option<SetFrameRateFn>> = OnceLock::new();
    *SYMBOL.get_or_init(|| {
        let symbol = load_libandroid_symbol(c"ANativeWindow_setFrameRate");
        if symbol.is_null() {
            None
        } else {
            Some(unsafe { std::mem::transmute::<*mut c_void, SetFrameRateFn>(symbol) })
        }
    })
}

fn load_set_frame_rate_with_change_strategy() -> Option<SetFrameRateWithChangeStrategyFn> {
    static SYMBOL: OnceLock<Option<SetFrameRateWithChangeStrategyFn>> = OnceLock::new();
    *SYMBOL.get_or_init(|| {
        let symbol = load_libandroid_symbol(c"ANativeWindow_setFrameRateWithChangeStrategy");
        if symbol.is_null() {
            None
        } else {
            Some(unsafe {
                std::mem::transmute::<*mut c_void, SetFrameRateWithChangeStrategyFn>(symbol)
            })
        }
    })
}

// `android_get_device_api_level` only exists in libc from API 29. A direct
// call is a load-time (strong) link, so `dlopen` fails on API < 29 with
// `cannot locate symbol "android_get_device_api_level"`. Resolve it with
// `dlsym` instead; when it is missing the device is older than API 29, which
// has no frame-rate API either, so report 0 (every branch then skips).
pub(super) fn device_api_level() -> std::ffi::c_int {
    static API_LEVEL: OnceLock<std::ffi::c_int> = OnceLock::new();
    *API_LEVEL.get_or_init(|| {
        let symbol = load_libandroid_symbol(c"android_get_device_api_level");
        if symbol.is_null() {
            0
        } else {
            let get_api_level = unsafe {
                std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> std::ffi::c_int>(
                    symbol,
                )
            };
            unsafe { get_api_level() }
        }
    })
}

/// Request the display's native max refresh rate from the native window when
/// the platform exposes the API, and seed the frame pacer with the active rate.
///
/// The NDK entry points are resolved with `dlsym` so this library still loads
/// on pre-API-30/31 devices where the symbols do not exist.
fn request_high_frame_rate(window: &NativeWindow) {
    let target_hz = match super::jni::query_display_refresh_rates() {
        Some((active_hz, max_hz)) if max_hz.is_finite() && max_hz > 0.0 => {
            super::frame_source::set_refresh_rate_hz(active_hz);
            log::info!(
                "Display refresh rate: active={active_hz:.2} Hz, max_supported={max_hz:.2} Hz"
            );
            max_hz
        }
        _ => FALLBACK_HIGH_FRAME_RATE,
    };

    let api_level = device_api_level();
    let native_window = window.ptr().as_ptr();

    let status = if api_level >= 31 {
        load_set_frame_rate_with_change_strategy().map(|set_frame_rate| unsafe {
            set_frame_rate(
                native_window,
                target_hz,
                DEFAULT_FRAME_RATE_COMPATIBILITY,
                ONLY_IF_SEAMLESS,
            )
        })
    } else if api_level >= 30 {
        load_set_frame_rate().map(|set_frame_rate| unsafe {
            set_frame_rate(native_window, target_hz, DEFAULT_FRAME_RATE_COMPATIBILITY)
        })
    } else {
        None
    };

    match status {
        Some(0) => log::info!("Requested {target_hz:.2} Hz native window frame rate"),
        Some(status) => log::warn!("ANativeWindow_setFrameRate* failed with status {status}"),
        None => log::debug!("Skipping high frame rate request on API {api_level}"),
    }
}
