//! Native macOS Menu Bar icon (`NSStatusItem` + `NSMenu`).
//! `gpui_macos` does not implement `set_tray_icon`, so we own the status item cleanly here.

use crate::i18n;
use crate::platform::{ErrorKind, PlatformError, PlatformResult, TrayCommand};
use objc2::rc::Retained;
use objc2::{define_class, msg_send, sel, AnyThread, MainThreadOnly};
use objc2_app_kit::{NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength};
use objc2_foundation::{MainThreadMarker, NSData, NSObject, NSSize, NSString};
use std::sync::atomic::{AtomicU8, Ordering};

static PENDING_TRAY_CMD: AtomicU8 = AtomicU8::new(0);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NoluxTrayTarget"]
    struct TrayTarget;

    impl TrayTarget {
        #[unsafe(method(onShow:))]
        fn on_show(&self, _sender: *mut NSObject) {
            PENDING_TRAY_CMD.store(1, Ordering::Release);
        }

        #[unsafe(method(onBlackNow:))]
        fn on_black_now(&self, _sender: *mut NSObject) {
            PENDING_TRAY_CMD.store(2, Ordering::Release);
        }

        #[unsafe(method(onTogglePause:))]
        fn on_toggle_pause(&self, _sender: *mut NSObject) {
            PENDING_TRAY_CMD.store(3, Ordering::Release);
        }

        #[unsafe(method(onQuit:))]
        fn on_quit(&self, _sender: *mut NSObject) {
            PENDING_TRAY_CMD.store(4, Ordering::Release);
        }
    }
);

impl TrayTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

pub struct TrayController {
    status_item: Option<Retained<NSStatusItem>>,
    header_item: Retained<NSMenuItem>,
    show_item: Retained<NSMenuItem>,
    black_item: Retained<NSMenuItem>,
    pause_item: Retained<NSMenuItem>,
    quit_item: Retained<NSMenuItem>,
    _menu: Retained<NSMenu>,
    _target: Retained<TrayTarget>,
}

fn menu_item(
    mtm: MainThreadMarker,
    action: Option<objc2::runtime::Sel>,
    target: &TrayTarget,
) -> Retained<NSMenuItem> {
    let empty = NSString::from_str("");
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc(), &empty, action, &empty)
    };
    if action.is_some() {
        unsafe { item.setTarget(Some(target)) };
    } else {
        item.setEnabled(false);
    }
    item
}

impl TrayController {
    pub fn install(paused: bool) -> PlatformResult<Self> {
        let mtm = MainThreadMarker::new().ok_or_else(|| {
            PlatformError::with_detail(ErrorKind::TrayInit, "not on the main thread")
        })?;
        let status_bar = NSStatusBar::systemStatusBar();
        let status_item = status_bar.statusItemWithLength(NSVariableStatusItemLength);

        if let Some(button) = status_item.button(mtm) {
            let png_bytes = include_bytes!("../../../assets/nolux-menubar.png");
            let data = NSData::with_bytes(png_bytes);
            if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
                image.setSize(NSSize::new(18.0, 18.0));
                image.setTemplate(true);
                button.setImage(Some(&image));
            } else {
                button.setTitle(&NSString::from_str("Nolux"));
            }
        }

        let target = TrayTarget::new(mtm);
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);

        let header_item = menu_item(mtm, None, &target);
        let show_item = menu_item(mtm, Some(sel!(onShow:)), &target);
        let black_item = menu_item(mtm, Some(sel!(onBlackNow:)), &target);
        let pause_item = menu_item(mtm, Some(sel!(onTogglePause:)), &target);
        let quit_item = menu_item(mtm, Some(sel!(onQuit:)), &target);

        menu.addItem(&header_item);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&show_item);
        menu.addItem(&black_item);
        menu.addItem(&pause_item);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&quit_item);
        status_item.setMenu(Some(&menu));

        let controller = Self {
            status_item: Some(status_item),
            header_item,
            show_item,
            black_item,
            pause_item,
            quit_item,
            _menu: menu,
            _target: target,
        };
        controller.refresh_locale(paused);
        Ok(controller)
    }

    /// Updates the pause-dependent items.
    pub fn sync_state(&self, paused: bool) {
        let t = i18n::t();
        let header = if paused { t.tray_status_paused } else { t.tray_status_monitoring };
        let pause = if paused { t.tray_resume } else { t.tray_pause };
        self.header_item.setTitle(&NSString::from_str(header));
        self.pause_item.setTitle(&NSString::from_str(pause));
    }

    /// Re-renders every string (tooltip and all items) in the active locale.
    pub fn refresh_locale(&self, paused: bool) {
        let t = i18n::t();
        if let (Some(item), Some(mtm)) = (&self.status_item, MainThreadMarker::new()) {
            if let Some(button) = item.button(mtm) {
                button.setToolTip(Some(&NSString::from_str(t.app_title)));
            }
        }
        self.show_item.setTitle(&NSString::from_str(t.tray_show));
        self.black_item
            .setTitle(&NSString::from_str(&format!("{} (⌃⌘W)", t.tray_black_out)));
        self.quit_item.setTitle(&NSString::from_str(t.tray_quit));
        self.sync_state(paused);
    }

    pub fn take_command(&self) -> Option<TrayCommand> {
        match PENDING_TRAY_CMD.swap(0, Ordering::AcqRel) {
            1 => Some(TrayCommand::Show),
            2 => Some(TrayCommand::BlackNow),
            3 => Some(TrayCommand::TogglePause),
            4 => Some(TrayCommand::Quit),
            _ => None,
        }
    }

    pub fn remove_now(&mut self) {
        if let Some(item) = self.status_item.take() {
            NSStatusBar::systemStatusBar().removeStatusItem(&item);
        }
    }
}

impl Drop for TrayController {
    fn drop(&mut self) {
        self.remove_now();
    }
}
