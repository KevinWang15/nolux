//! Native macOS Menu Bar icon (`NSStatusItem` + `NSMenu`).
//! `gpui_macos` does not implement `set_tray_icon`, so we own the status item cleanly here.

use crate::platform::TrayCommand;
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
    pause_item: Retained<NSMenuItem>,
    _menu: Retained<NSMenu>,
    _target: Retained<TrayTarget>,
}

impl TrayController {
    pub fn install(paused: bool) -> Result<Self, String> {
        let mtm = MainThreadMarker::new()
            .ok_or_else(|| "菜单栏图标必须在 macOS 主线程初始化".to_string())?;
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
            button.setToolTip(Some(&NSString::from_str("Nolux · 零光")));
        }

        let target = TrayTarget::new(mtm);
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);

        let empty_key = NSString::from_str("");

        let header = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str(if paused {
                    "Nolux · 已暂停"
                } else {
                    "Nolux · 0 nit 监测中"
                }),
                None,
                &empty_key,
            )
        };
        header.setEnabled(false);
        menu.addItem(&header);
        menu.addItem(&NSMenuItem::separatorItem(mtm));

        let show_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str("显示控制面板"),
                Some(sel!(onShow:)),
                &empty_key,
            )
        };
        unsafe { show_item.setTarget(Some(&target)) };
        menu.addItem(&show_item);

        let black_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str("立即黑屏（⌃⌘W）"),
                Some(sel!(onBlackNow:)),
                &empty_key,
            )
        };
        unsafe { black_item.setTarget(Some(&target)) };
        menu.addItem(&black_item);

        let pause_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str(if paused {
                    "继续自动黑屏"
                } else {
                    "暂停自动黑屏"
                }),
                Some(sel!(onTogglePause:)),
                &empty_key,
            )
        };
        unsafe { pause_item.setTarget(Some(&target)) };
        menu.addItem(&pause_item);

        menu.addItem(&NSMenuItem::separatorItem(mtm));

        let quit_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str("退出"),
                Some(sel!(onQuit:)),
                &empty_key,
            )
        };
        unsafe { quit_item.setTarget(Some(&target)) };
        menu.addItem(&quit_item);

        status_item.setMenu(Some(&menu));

        Ok(Self {
            status_item: Some(status_item),
            header_item: header,
            pause_item,
            _menu: menu,
            _target: target,
        })
    }

    pub fn sync_state(&self, paused: bool) {
        self.header_item.setTitle(&NSString::from_str(if paused {
            "Nolux · 已暂停"
        } else {
            "Nolux · 0 nit 监测中"
        }));
        self.pause_item.setTitle(&NSString::from_str(if paused {
            "继续自动黑屏"
        } else {
            "暂停自动黑屏"
        }));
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
