//! macOS screen lock / unlock and Fast User Switching observer via
//! `NSDistributedNotificationCenter` (`com.apple.screenIsLocked` / `screenIsUnlocked`)
//! and `NSWorkspace` session notifications.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceSessionDidBecomeActiveNotification,
    NSWorkspaceSessionDidResignActiveNotification,
};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSObjectProtocol,
    NSString,
};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

pub struct SessionLockWatcher {
    locked: Arc<AtomicBool>,
    unlock_seq: Arc<AtomicU64>,
    distributed_observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    workspace_observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl SessionLockWatcher {
    pub fn start() -> Self {
        let locked = Arc::new(AtomicBool::new(false));
        let unlock_seq = Arc::new(AtomicU64::new(0));
        let mut distributed_observers = Vec::new();
        let mut workspace_observers = Vec::new();

        unsafe {
            let dnc = NSDistributedNotificationCenter::defaultCenter();

            {
                let locked_flag = Arc::clone(&locked);
                let name = NSString::from_str("com.apple.screenIsLocked");
                let block = RcBlock::new(move |_notif: NonNull<NSNotification>| {
                    locked_flag.store(true, Ordering::Release);
                });
                distributed_observers.push(
                    dnc.addObserverForName_object_queue_usingBlock(Some(&name), None, None, &block),
                );
            }
            {
                let locked_flag = Arc::clone(&locked);
                let seq = Arc::clone(&unlock_seq);
                let name = NSString::from_str("com.apple.screenIsUnlocked");
                let block = RcBlock::new(move |_notif: NonNull<NSNotification>| {
                    locked_flag.store(false, Ordering::Release);
                    seq.fetch_add(1, Ordering::AcqRel);
                });
                distributed_observers.push(
                    dnc.addObserverForName_object_queue_usingBlock(Some(&name), None, None, &block),
                );
            }

            let ws_nc = NSWorkspace::sharedWorkspace().notificationCenter();
            {
                let locked_flag = Arc::clone(&locked);
                let block = RcBlock::new(move |_notif: NonNull<NSNotification>| {
                    locked_flag.store(true, Ordering::Release);
                });
                workspace_observers.push(ws_nc.addObserverForName_object_queue_usingBlock(
                    Some(NSWorkspaceSessionDidResignActiveNotification),
                    None,
                    None,
                    &block,
                ));
            }
            {
                let locked_flag = Arc::clone(&locked);
                let seq = Arc::clone(&unlock_seq);
                let block = RcBlock::new(move |_notif: NonNull<NSNotification>| {
                    locked_flag.store(false, Ordering::Release);
                    seq.fetch_add(1, Ordering::AcqRel);
                });
                workspace_observers.push(ws_nc.addObserverForName_object_queue_usingBlock(
                    Some(NSWorkspaceSessionDidBecomeActiveNotification),
                    None,
                    None,
                    &block,
                ));
            }
        }

        Self {
            locked,
            unlock_seq,
            distributed_observers,
            workspace_observers,
        }
    }

    pub fn is_locked(&self) -> bool {
        self.locked.load(Ordering::Acquire)
    }

    pub fn unlock_seq(&self) -> u64 {
        self.unlock_seq.load(Ordering::Acquire)
    }
}

impl Drop for SessionLockWatcher {
    fn drop(&mut self) {
        unsafe {
            let dnc: Retained<NSNotificationCenter> =
                NSDistributedNotificationCenter::defaultCenter().into_super();
            for observer in self.distributed_observers.drain(..) {
                let obj: &AnyObject = AsRef::as_ref(&*observer);
                dnc.removeObserver(obj);
            }
            let ws_nc = NSWorkspace::sharedWorkspace().notificationCenter();
            for observer in self.workspace_observers.drain(..) {
                let obj: &AnyObject = AsRef::as_ref(&*observer);
                ws_nc.removeObserver(obj);
            }
        }
    }
}
