//! Native macOS 0-nit fullscreen blackout across all screens:
//! - True HDR / OLED / Mini-LED XDR displays use `CAMetalLayer` with `RGBA16Float`,
//!   `wantsExtendedDynamicRangeContent = true`, and `kCGColorSpaceExtendedLinearSRGB`
//!   clearing directly to linear `(0.0, 0.0, 0.0, 1.0)`.
//! - Built-in Apple displays (including uniform-backlight IPS LCDs like MacBook Air)
//!   and non-HDR Apple displays additionally power down their hardware backlight to
//!   `0.0` via `DisplayServices` and restore the exact previous brightness on wake.

use block2::RcBlock;
use crate::platform::RefreshError;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSEvent, NSEventMask, NSEventType, NSScreen,
    NSScreenSaverWindowLevel, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_foundation::CGSize;
use objc2_core_graphics::{
    kCGColorSpaceExtendedLinearSRGB, CGColorSpace, CGDisplayHideCursor, CGDisplayIsBuiltin,
    CGDisplayShowCursor, CGError, CGMainDisplayID,
};
use objc2_foundation::{MainThreadMarker, NSRect, NSString};
use objc2_metal::{
    MTLClearColor, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue,
    MTLCreateSystemDefaultDevice, MTLDevice, MTLLoadAction, MTLPixelFormat,
    MTLRenderPassDescriptor, MTLStoreAction,
};
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use std::cell::Cell;
use std::ptr::{null_mut, NonNull};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

type DisplayServicesCanChangeBrightnessFn = unsafe extern "C" fn(u32) -> bool;
type DisplayServicesGetBrightnessFn = unsafe extern "C" fn(u32, *mut f32) -> i32;
type DisplayServicesSetBrightnessFn = unsafe extern "C" fn(u32, f32) -> i32;

struct DisplayServicesApi {
    can_change: DisplayServicesCanChangeBrightnessFn,
    get_brightness: DisplayServicesGetBrightnessFn,
    set_brightness: DisplayServicesSetBrightnessFn,
}

fn display_services() -> Option<&'static DisplayServicesApi> {
    static API: OnceLock<Option<DisplayServicesApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let path = c"/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices";
        let handle = libc::dlopen(path.as_ptr(), libc::RTLD_LAZY);
        if handle.is_null() {
            return None;
        }
        let can_change_ptr = libc::dlsym(handle, c"DisplayServicesCanChangeBrightness".as_ptr());
        let get_ptr = libc::dlsym(handle, c"DisplayServicesGetBrightness".as_ptr());
        let set_ptr = libc::dlsym(handle, c"DisplayServicesSetBrightness".as_ptr());
        if can_change_ptr.is_null() || get_ptr.is_null() || set_ptr.is_null() {
            return None;
        }
        Some(DisplayServicesApi {
            can_change: std::mem::transmute::<*mut libc::c_void, DisplayServicesCanChangeBrightnessFn>(
                can_change_ptr,
            ),
            get_brightness: std::mem::transmute::<*mut libc::c_void, DisplayServicesGetBrightnessFn>(
                get_ptr,
            ),
            set_brightness: std::mem::transmute::<*mut libc::c_void, DisplayServicesSetBrightnessFn>(
                set_ptr,
            ),
        })
    })
    .as_ref()
}

/// Attempts to power down the hardware backlight for `display_id` to `0.0`.
/// Returns `(backlight_is_zero, brightness_to_restore)`.
fn zero_display_backlight(display_id: u32) -> (bool, Option<f32>) {
    let Some(api) = display_services() else {
        return (false, None);
    };
    unsafe {
        if !(api.can_change)(display_id) {
            return (false, None);
        }
        let mut current = -1.0f32;
        if (api.get_brightness)(display_id, &mut current) != 0 || !current.is_finite() {
            return (false, None);
        }
        let saved = current.clamp(0.0, 1.0);
        if saved <= 0.0 {
            return (true, None);
        }
        if (api.set_brightness)(display_id, 0.0) == 0 {
            (true, Some(saved))
        } else {
            (false, None)
        }
    }
}

fn restore_display_backlight(display_id: u32, brightness: f32) {
    if let Some(api) = display_services() {
        unsafe {
            let _ = (api.set_brightness)(display_id, brightness.clamp(0.0, 1.0));
        }
    }
}

fn screen_display_id(screen: &NSScreen) -> Option<u32> {
    let key = NSString::from_str("NSScreenNumber");
    let desc = screen.deviceDescription();
    let obj = desc.objectForKey(&key)?;
    let id: u32 = unsafe { msg_send![&*obj, unsignedIntValue] };
    (id != 0).then_some(id)
}

define_class!(
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[name = "NoluxBlackoutWindow"]
    struct BlackoutWindow;

    impl BlackoutWindow {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key_window(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main_window(&self) -> bool {
            true
        }

        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn constrain_frame_rect(
            &self,
            frame_rect: NSRect,
            _screen: Option<&NSScreen>,
        ) -> NSRect {
            frame_rect
        }
    }
);

impl BlackoutWindow {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        unsafe {
            msg_send![
                super(this),
                initWithContentRect: frame,
                styleMask: NSWindowStyleMask::Borderless,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        }
    }
}

const WAKE_GRACE_MS: u64 = crate::state::BLACKOUT_WAKE_GRACE_MS as u64;
const CURSOR_WAKE_THRESHOLD_PT: f64 = 4.0;

static WAKE_REQUESTED: AtomicBool = AtomicBool::new(false);
static ENTERED_MONOTONIC_MS: AtomicU64 = AtomicU64::new(0);
static START_ORIGIN: OnceLock<Instant> = OnceLock::new();

fn monotonic_ms() -> u64 {
    START_ORIGIN
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as u64
}

pub fn take_local_wake_requested() -> bool {
    WAKE_REQUESTED.swap(false, Ordering::AcqRel)
}

struct Surface {
    window: Retained<NSWindow>,
    layer: Retained<CAMetalLayer>,
    display_id: Option<u32>,
    is_builtin: bool,
    edr: bool,
    backlight_zeroed: bool,
    saved_brightness: Option<f32>,
    closed: bool,
}

impl Surface {
    fn close_window(&mut self) {
        if !self.closed {
            self.closed = true;
            self.window.orderOut(None);
            self.window.close();
        }
    }

    fn restore_backlight(&mut self) {
        if let (Some(display_id), Some(saved)) = (self.display_id, self.saved_brightness.take()) {
            restore_display_backlight(display_id, saved);
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.close_window();
        self.restore_backlight();
    }
}

pub struct Blackout {
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    surfaces: Vec<Surface>,
    event_monitor: Option<Retained<AnyObject>>,
    cursor_hidden: bool,
}

impl Blackout {
    pub fn new() -> Result<Self, String> {
        let mtm = MainThreadMarker::new()
            .ok_or_else(|| "黑屏窗口必须在 macOS 主线程创建".to_string())?;
        let device = MTLCreateSystemDefaultDevice()
            .ok_or_else(|| "无法获取 Metal GPU 设备".to_string())?;
        let queue = device
            .newCommandQueue()
            .ok_or_else(|| "无法创建 Metal 命令队列".to_string())?;

        let screens = NSScreen::screens(mtm);
        if screens.is_empty() {
            return Err("未找到可用显示器".to_string());
        }

        let edr_color_space =
            unsafe { CGColorSpace::with_name(Some(kCGColorSpaceExtendedLinearSRGB)) };
        let mut surfaces = Vec::new();

        for screen in screens.iter() {
            let frame = screen.frame();
            let scale = screen.backingScaleFactor().max(1.0);
            let display_id = screen_display_id(&screen);
            let is_builtin = display_id.is_some_and(|id| CGDisplayIsBuiltin(id));
            let max_potential_edr = screen.maximumPotentialExtendedDynamicRangeColorComponentValue();
            let max_ref_edr = screen.maximumReferenceExtendedDynamicRangeColorComponentValue();

            // Built-in IPS LCDs (e.g. MacBook Air) report maxPotentialEDR > 1.0 even
            // though they lack OLED / Mini-LED local dimming (maxReferenceEDR == 0.0).
            // Requesting EDR on those LCDs can raise the global backlight instead of
            // dimming pixels. Only enable EDR on panels with true HDR / local dimming.
            let edr = if is_builtin {
                max_ref_edr > 1.0
            } else {
                max_potential_edr > 1.0
            };

            let window: Retained<NSWindow> = BlackoutWindow::new(mtm, frame).into_super();
            unsafe { window.setReleasedWhenClosed(false) };
            window.setLevel(NSScreenSaverWindowLevel);
            window.setFrame_display(frame, true);
            window.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle,
            );
            window.setOpaque(true);
            window.setBackgroundColor(Some(&NSColor::blackColor()));
            window.setHasShadow(false);
            window.setHidesOnDeactivate(false);
            window.setIgnoresMouseEvents(false);

            let layer = CAMetalLayer::new();
            layer.setDevice(Some(&device));
            if edr {
                layer.setPixelFormat(MTLPixelFormat::RGBA16Float);
                layer.setWantsExtendedDynamicRangeContent(true);
                if let Some(cs) = edr_color_space.as_deref() {
                    layer.setColorspace(Some(cs));
                }
            } else {
                layer.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
                layer.setWantsExtendedDynamicRangeContent(false);
            }
            layer.setOpaque(true);
            layer.setContentsScale(scale);
            layer.setDrawableSize(CGSize::new(
                (frame.size.width * scale).max(1.0),
                (frame.size.height * scale).max(1.0),
            ));

            if let Some(content_view) = window.contentView() {
                layer.setFrame(content_view.bounds());
                // AppKit layer-hosting views require `setLayer:` BEFORE `setWantsLayer:YES`.
                content_view.setLayer(Some(&layer));
                content_view.setWantsLayer(true);
            }

            let surface = Surface {
                window,
                layer,
                display_id,
                is_builtin,
                edr,
                backlight_zeroed: false,
                saved_brightness: None,
                closed: false,
            };
            present_zero_frame(&queue, &surface.layer)?;
            surfaces.push(surface);
        }

        WAKE_REQUESTED.store(false, Ordering::Release);
        ENTERED_MONOTONIC_MS.store(monotonic_ms(), Ordering::Release);

        let origin_mouse = Cell::new(NSEvent::mouseLocation());
        let monitor_block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            let now = monotonic_ms();
            let entered = ENTERED_MONOTONIC_MS.load(Ordering::Acquire);
            let ev = unsafe { event.as_ref() };
            if now.saturating_sub(entered) < WAKE_GRACE_MS {
                if ev.r#type() == NSEventType::MouseMoved {
                    origin_mouse.set(NSEvent::mouseLocation());
                } else if ev.r#type() == NSEventType::KeyDown {
                    return null_mut();
                }
                return event.as_ptr();
            }

            let base = origin_mouse.get();
            let should_wake = match ev.r#type() {
                NSEventType::MouseMoved => {
                    let cur = NSEvent::mouseLocation();
                    (cur.x - base.x).abs() >= CURSOR_WAKE_THRESHOLD_PT
                        || (cur.y - base.y).abs() >= CURSOR_WAKE_THRESHOLD_PT
                }
                NSEventType::LeftMouseDown
                | NSEventType::RightMouseDown
                | NSEventType::OtherMouseDown
                | NSEventType::ScrollWheel
                | NSEventType::KeyDown => true,
                _ => false,
            };
            if should_wake {
                WAKE_REQUESTED.store(true, Ordering::Release);
                if ev.r#type() == NSEventType::KeyDown {
                    return null_mut();
                }
            }
            event.as_ptr()
        });

        let mask = NSEventMask::MouseMoved
            | NSEventMask::LeftMouseDown
            | NSEventMask::RightMouseDown
            | NSEventMask::OtherMouseDown
            | NSEventMask::ScrollWheel
            | NSEventMask::KeyDown;
        let event_monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &monitor_block)
        };

        for surface in &surfaces {
            surface.window.orderFrontRegardless();
        }
        if let Some(first) = surfaces.first() {
            first.window.makeKeyAndOrderFront(None);
        }

        let cursor_hidden = CGDisplayHideCursor(CGMainDisplayID()) == CGError::Success;

        // Power down built-in (and non-HDR Apple) hardware backlights AFTER the black
        // Metal surfaces are covering the screen so IPS LCDs reach true 0 nit cleanly.
        for surface in &mut surfaces {
            if surface.is_builtin || !surface.edr {
                if let Some(display_id) = surface.display_id {
                    let (zeroed, saved) = zero_display_backlight(display_id);
                    surface.backlight_zeroed = zeroed;
                    surface.saved_brightness = saved;
                }
            }
        }

        // Start the full 0.5s wake grace period once all blackout surfaces are on screen.
        ENTERED_MONOTONIC_MS.store(monotonic_ms(), Ordering::Release);
        WAKE_REQUESTED.store(false, Ordering::Release);

        Ok(Self {
            queue,
            surfaces,
            event_monitor,
            cursor_hidden,
        })
    }

    pub fn rebuild(previous: Option<Self>) -> Result<Self, String> {
        drop(previous);
        Self::new()
    }

    pub fn refresh(&self) -> Result<(), RefreshError> {
        for surface in &self.surfaces {
            present_zero_frame(&self.queue, &surface.layer).map_err(RefreshError::SurfaceLost)?;
            surface.window.setLevel(NSScreenSaverWindowLevel);
            surface.window.orderFrontRegardless();
        }
        Ok(())
    }

    pub fn report(&self) -> String {
        let total = self.surfaces.len();
        let backlight_count = self.surfaces.iter().filter(|s| s.backlight_zeroed).count();
        let edr_count = self.surfaces.iter().filter(|s| s.edr).count();
        let both_count = self
            .surfaces
            .iter()
            .filter(|s| s.backlight_zeroed && s.edr)
            .count();

        if both_count == total {
            format!("{total} 块显示器：Metal EDR + 硬件背光关闭 (0 nit)")
        } else if backlight_count == total && edr_count == 0 {
            format!("{total} 块显示器：硬件背光关闭 (0 nit)")
        } else if edr_count == total && backlight_count == 0 {
            format!("{total} 块显示器：Metal EDR / 线性 0 nit")
        } else if backlight_count > 0 || edr_count > 0 {
            let mut parts = Vec::new();
            if backlight_count > 0 {
                parts.push(format!("{backlight_count} 块硬件背光关闭"));
            }
            let edr_only = edr_count.saturating_sub(both_count);
            if edr_only > 0 {
                parts.push(format!("{edr_only} 块 Metal EDR"));
            }
            let sdr_only = total.saturating_sub(backlight_count + edr_only);
            if sdr_only > 0 {
                parts.push(format!("{sdr_only} 块纯黑覆盖"));
            }
            format!("0 nit 保护：{}", parts.join(" · "))
        } else {
            format!("{total} 块显示器：Metal 纯黑覆盖")
        }
    }
}

impl Drop for Blackout {
    fn drop(&mut self) {
        if let Some(monitor) = self.event_monitor.take() {
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
        // Close blackout overlays first so the desktop appears immediately as the
        // hardware backlights are restored.
        for surface in &mut self.surfaces {
            surface.close_window();
        }
        for surface in &mut self.surfaces {
            surface.restore_backlight();
        }
        if self.cursor_hidden {
            let _ = CGDisplayShowCursor(CGMainDisplayID());
            self.cursor_hidden = false;
        }
    }
}

fn present_zero_frame(
    queue: &ProtocolObject<dyn MTLCommandQueue>,
    layer: &CAMetalLayer,
) -> Result<(), String> {
    let Some(drawable) = layer.nextDrawable() else {
        // Drawable can be transiently unavailable during display sleep/reconfig; skip cleanly.
        return Ok(());
    };
    let texture = drawable.texture();
    let pass = MTLRenderPassDescriptor::renderPassDescriptor();
    let attachment = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
    attachment.setTexture(Some(&texture));
    attachment.setLoadAction(MTLLoadAction::Clear);
    attachment.setStoreAction(MTLStoreAction::Store);
    attachment.setClearColor(MTLClearColor {
        red: 0.0,
        green: 0.0,
        blue: 0.0,
        alpha: 1.0,
    });

    let command_buffer = queue
        .commandBuffer()
        .ok_or_else(|| "无法创建 Metal 命令缓冲区".to_string())?;
    if let Some(encoder) = command_buffer.renderCommandEncoderWithDescriptor(&pass) {
        encoder.endEncoding();
    }
    command_buffer.presentDrawable(ProtocolObject::from_ref(&*drawable));
    command_buffer.commit();
    Ok(())
}

pub fn display_layout() -> Vec<(i32, i32, i32, i32)> {
    let Some(mtm) = MainThreadMarker::new() else {
        return Vec::new();
    };
    let mut layout: Vec<(i32, i32, i32, i32)> = NSScreen::screens(mtm)
        .iter()
        .map(|screen| {
            let frame = screen.frame();
            (
                frame.origin.x.round() as i32,
                frame.origin.y.round() as i32,
                (frame.origin.x + frame.size.width).round() as i32,
                (frame.origin.y + frame.size.height).round() as i32,
            )
        })
        .collect();
    layout.sort_unstable();
    layout
}
