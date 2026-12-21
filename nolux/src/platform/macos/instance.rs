//! Single-instance guard on macOS using an exclusive `flock` lock file
//! plus `NSDistributedNotificationCenter` to reveal an already-running instance.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSObjectProtocol,
    NSString,
};
use std::fs::{self, File, OpenOptions};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const REVEAL_NOTIFICATION: &str = "com.nolux.reveal";

static SIGNAL_SHUTDOWN: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_termination_signal(_sig: libc::c_int) {
    SIGNAL_SHUTDOWN.store(true, Ordering::Release);
}

fn install_signal_handlers() {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = handle_termination_signal as *const () as usize;
        libc::sigemptyset(&mut sa.sa_mask);
        sa.sa_flags = 0;
        libc::sigaction(libc::SIGTERM, &sa, std::ptr::null_mut());
        libc::sigaction(libc::SIGINT, &sa, std::ptr::null_mut());
    });
}

fn lock_file_path() -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        let dir = PathBuf::from(home).join("Library").join("Caches");
        let _ = fs::create_dir_all(&dir);
        return dir.join("Nolux.lock");
    }
    std::env::temp_dir().join("Nolux.lock")
}

pub struct InstanceGuard {
    _lock_file: File,
    reveal_requested: Arc<AtomicBool>,
    observer: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl InstanceGuard {
    pub fn acquire_or_reveal_existing() -> Option<Self> {
        let path = lock_file_path();
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&path)
            .ok()?;

        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc != 0 {
            post_reveal_notification();
            return None;
        }

        install_signal_handlers();

        let reveal_requested = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&reveal_requested);
        let observer = unsafe {
            let center = NSDistributedNotificationCenter::defaultCenter();
            let name = NSString::from_str(REVEAL_NOTIFICATION);
            let block = RcBlock::new(move |_notif: NonNull<NSNotification>| {
                flag.store(true, Ordering::Release);
            });
            center.addObserverForName_object_queue_usingBlock(Some(&name), None, None, &block)
        };

        Some(Self {
            _lock_file: file,
            reveal_requested,
            observer: Some(observer),
        })
    }

    pub fn take_reveal_requested(&self) -> bool {
        self.reveal_requested.swap(false, Ordering::AcqRel)
    }

    pub fn is_shutdown_requested(&self) -> bool {
        SIGNAL_SHUTDOWN.load(Ordering::Acquire)
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        if let Some(observer) = self.observer.take() {
            unsafe {
                let center: Retained<NSNotificationCenter> =
                    NSDistributedNotificationCenter::defaultCenter().into_super();
                let obj: &AnyObject = AsRef::as_ref(&*observer);
                center.removeObserver(obj);
            }
        }
        // `_lock_file` closes on drop, releasing the flock automatically.
    }
}

pub fn post_reveal_notification() {
    let center = NSDistributedNotificationCenter::defaultCenter();
    let name = NSString::from_str(REVEAL_NOTIFICATION);
    unsafe {
        center.postNotificationName_object(&name, None);
    }
}
