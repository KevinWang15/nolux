//! Native macOS Metal EDR / 0-nit fullscreen blackout surfaces across all screens.
//! Uses `CAMetalLayer` with `RGBA16Float`, `wantsExtendedDynamicRangeContent = true`,
//! and `kCGColorSpaceExtendedLinearSRGB` clearing directly to `(0.0, 0.0, 0.0, 1.0)`.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSEvent, NSEventMask, NSEventType, NSScreen,
    NSScreenSaverWindowLevel, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_foundation::CGSize;
use objc2_core_graphics::{
    kCGColorSpaceExtendedLinearSRGB, CGColorSpace, CGDisplayHideCursor, CGDisplayShowCursor,
    CGError, CGMainDisplayID,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect};
use objc2_metal::{
    MTLClearColor, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue,
    MTLCreateSystemDefaultDevice, MTLDevice, MTLLoadAction, MTLPixelFormat,
    MTLRenderPassDescriptor, MTLStoreAction,
};
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use std::ptr::{null_mut, NonNull};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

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

const WAKE_GRACE_MS: u64 = 450;
const CURSOR_WAKE_THRESHOLD_PT: f64 = 4.0;

static WAKE_REQUESTED: AtomicBool = AtomicBool::new(false);
static ENTERED_MONOTONIC_MS: AtomicU64 = AtomicU64::new(0);
static START_ORIGIN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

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
    edr: bool,
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.window.orderOut(None);
        self.window.close();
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

        let color_space =
            unsafe { CGColorSpace::with_name(Some(kCGColorSpaceExtendedLinearSRGB)) };
        let mut surfaces = Vec::new();

        for screen in screens.iter() {
            let frame = screen.frame();
            let scale = screen.backingScaleFactor().max(1.0);
            let max_edr = screen.maximumPotentialExtendedDynamicRangeColorComponentValue();
            let edr = max_edr > 1.0;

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
            layer.setPixelFormat(MTLPixelFormat::RGBA16Float);
            layer.setWantsExtendedDynamicRangeContent(true);
            layer.setOpaque(true);
            layer.setContentsScale(scale);
            layer.setDrawableSize(CGSize::new(
                (frame.size.width * scale).max(1.0),
                (frame.size.height * scale).max(1.0),
            ));
            if let Some(cs) = color_space.as_deref() {
                layer.setColorspace(Some(cs));
            }

            if let Some(content_view) = window.contentView() {
                content_view.setWantsLayer(true);
                content_view.setLayer(Some(&layer));
            }

            let surface = Surface { window, layer, edr };
            present_zero_frame(&queue, &surface.layer)?;
            surfaces.push(surface);
        }

        WAKE_REQUESTED.store(false, Ordering::Release);
        ENTERED_MONOTONIC_MS.store(monotonic_ms(), Ordering::Release);

        let origin_mouse: NSPoint = NSEvent::mouseLocation();
        let monitor_block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            let now = monotonic_ms();
            let entered = ENTERED_MONOTONIC_MS.load(Ordering::Acquire);
            if now.saturating_sub(entered) >= WAKE_GRACE_MS {
                let ev = unsafe { event.as_ref() };
                let should_wake = match ev.r#type() {
                    NSEventType::MouseMoved => {
                        let cur = NSEvent::mouseLocation();
                        (cur.x - origin_mouse.x).abs() >= CURSOR_WAKE_THRESHOLD_PT
                            || (cur.y - origin_mouse.y).abs() >= CURSOR_WAKE_THRESHOLD_PT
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

        Ok(Self {
            queue,
            surfaces,
            event_monitor,
            cursor_hidden,
        })
    }

    pub fn refresh(&self) -> Result<(), String> {
        for surface in &self.surfaces {
            present_zero_frame(&self.queue, &surface.layer)?;
            surface.window.setLevel(NSScreenSaverWindowLevel);
            surface.window.orderFrontRegardless();
        }
        Ok(())
    }

    pub fn report(&self) -> String {
        let edr_count = self.surfaces.iter().filter(|s| s.edr).count();
        if edr_count == self.surfaces.len() {
            format!("{} 块显示器：Metal EDR / 线性 0 nit", self.surfaces.len())
        } else if edr_count == 0 {
            format!("{} 块显示器：Metal SDR 0 nit 黑色", self.surfaces.len())
        } else {
            format!(
                "Metal EDR 0 nit：{}/{} 块；其余显示器使用 SDR 黑色",
                edr_count,
                self.surfaces.len()
            )
        }
    }
}

impl Drop for Blackout {
    fn drop(&mut self) {
        if let Some(monitor) = self.event_monitor.take() {
            unsafe { NSEvent::removeMonitor(&monitor) };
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
    NSScreen::screens(mtm)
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
        .collect()
}
