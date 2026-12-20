// Adapted from gpui-mobile (Apache-2.0) and Outpost (MIT). See NOTICE.
//! A NativeActivity gets a new native thread on each recreation. Only Android
//! events cross threads. GPUI, its callbacks and the renderer stay on one looper.

use crate::{frame_source, jni, keyboard, platform};
use android_activity::{
    AndroidApp, InputStatus, MainEvent, PollEvent,
    input::{InputEvent, KeyAction, MotionAction},
};
use gpui::{Application, ApplicationHandle, PlatformInput, TouchPhase};
use ndk::native_window::NativeWindow;
use std::{
    sync::{OnceLock, mpsc},
    thread::{self, ThreadId},
    time::Duration,
};

enum Command {
    Attach {
        surface: NativeWindow,
        scale: f32,
        activity: ThreadId,
    },
    Detach(mpsc::Sender<()>),
    Active(bool),
    OpenUrl(String),
    Touch(i32, TouchPhase, f32, f32),
    CancelTouches,
    Key(PlatformInput, bool),
}

static COMMANDS: OnceLock<mpsc::Sender<Command>> = OnceLock::new();
static OWNER: parking_lot::Mutex<Option<ThreadId>> = parking_lot::Mutex::new(None);

fn post(command: Command) {
    if let Some(sender) = COMMANDS.get() {
        if sender.send(command).is_ok() {
            frame_source::wake();
        }
    }
}

pub(super) fn open_url(url: String) {
    post(Command::OpenUrl(url));
}

/// Drive GPUI from the application's `android_main`. The launch callback runs
/// once per process on the GPUI thread, with the first surface ready. Configure
/// the application here and return the handle from [Application::run_embedded].
/// Use [Application::on_reopen] for subsequent Activity recreations.
pub fn run(
    app: AndroidApp,
    launch: impl FnOnce(Application) -> ApplicationHandle + Send + 'static,
) {
    let id = thread::current().id();
    {
        let mut owner = OWNER.lock();
        if let Err(err) = jni::bind(&app) {
            log::error!("Could not bind NativeActivity: {err}");
            return;
        }
        // A new Activity can arrive before the old TerminateWindow. Only the
        // owner is allowed to submit events or tear down the current surface.
        if owner.replace(id).is_some() {
            detach();
        }
        if COMMANDS.get().is_none() {
            let (tx, rx) = mpsc::channel();
            COMMANDS.set(tx).expect("first Android Activity");
            let emoji = app
                .asset_manager()
                .open(c"fonts/NotoColorEmoji.ttf")
                .and_then(|mut a| a.buffer().ok().map(<[u8]>::to_vec));
            thread::Builder::new()
                .name("gpui-main".into())
                .spawn(move || render(rx, emoji, launch))
                .expect("start Android GPUI thread");
        }
    }

    let mut destroyed = false;
    let mut attached = false;
    while !destroyed {
        app.poll_events(None, |event| {
            let PollEvent::Main(event) = event else {
                return;
            };
            let mut owner = OWNER.lock();
            destroyed = matches!(event, MainEvent::Destroy);
            if *owner != Some(id) {
                return;
            }
            match event {
                MainEvent::InitWindow { .. }
                | MainEvent::WindowResized { .. }
                | MainEvent::RedrawNeeded { .. }
                | MainEvent::ConfigChanged { .. }
                | MainEvent::ContentRectChanged { .. }
                | MainEvent::InsetsChanged { .. } => {
                    if let Some(window) = app.native_window() {
                        let density = app.config().density().unwrap_or(160).max(1);
                        post(Command::Attach {
                            surface: window,
                            scale: density as f32 / 160.,
                            activity: id,
                        });
                        attached = true;
                    }
                }
                MainEvent::TerminateWindow { .. } => {
                    detach();
                    attached = false;
                }
                MainEvent::Destroy => {
                    if attached {
                        detach();
                    }
                    jni::unbind();
                    *owner = None;
                }
                MainEvent::Resume { .. } | MainEvent::GainedFocus => post(Command::Active(true)),
                MainEvent::Pause | MainEvent::LostFocus => post(Command::Active(false)),
                MainEvent::InputAvailable => match app.input_events_iter() {
                    Ok(mut events) => while events.next(input) {},
                    Err(err) => log::error!("Android input: {err}"),
                },
                _ => {}
            }
        });
    }
}

fn detach() {
    // Acknowledge this specific detach, even if the preceding attach is
    // still queued. Android needs its surface back before we return.
    let (tx, rx) = mpsc::channel();
    post(Command::Detach(tx));
    if rx.recv_timeout(Duration::from_secs(2)).is_err() {
        log::error!("GPUI did not acknowledge Android surface release");
    }
}

fn input(event: &InputEvent) -> InputStatus {
    match event {
        InputEvent::MotionEvent(motion) => {
            use MotionAction::*;
            let action = motion.action();
            if action == Cancel {
                post(Command::CancelTouches);
                return InputStatus::Handled;
            }
            for (index, p) in motion.pointers().enumerate() {
                let phase = match action {
                    PointerUp | PointerDown if index != motion.pointer_index() => continue,
                    Down | PointerDown => TouchPhase::Started,
                    Up | PointerUp => TouchPhase::Ended,
                    Move => TouchPhase::Moved,
                    _ => return InputStatus::Unhandled,
                };
                post(Command::Touch(p.pointer_id(), phase, p.x(), p.y()));
            }
        }
        InputEvent::KeyEvent(key) => {
            let code = u32::from(key.key_code()) as i32;
            let meta = key.meta_state().0 as i32;
            let action = match key.action() {
                KeyAction::Down => 0,
                KeyAction::Up => 1,
                _ => return InputStatus::Unhandled,
            };
            let unicode = jni::unicode_char_for_key_event(code, action, meta);
            let Some(keystroke) = keyboard::android_key_to_keystroke(code, meta, unicode) else {
                return InputStatus::Unhandled;
            };
            post(Command::Key(
                if action == 0 {
                    PlatformInput::KeyDown(gpui::KeyDownEvent {
                        keystroke,
                        is_held: key.repeat_count() > 0,
                        prefer_character_input: unicode != 0,
                    })
                } else {
                    PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke })
                },
                keyboard::android_meta_caps_lock(meta),
            ));
        }
        _ => return InputStatus::Unhandled,
    }
    InputStatus::Handled
}

fn render(
    rx: mpsc::Receiver<Command>,
    emoji: Option<Vec<u8>>,
    launch: impl FnOnce(Application) -> ApplicationHandle,
) {
    // SAFETY: a dedicated, process-lived thread exclusively polls this looper.
    assert!(!unsafe { ndk_sys::ALooper_prepare(0) }.is_null());
    frame_source::install();
    let platform = platform::init(emoji);
    let mut launch = Some(launch);
    let mut _app = None;
    let mut attached_activity = None;
    let mut urls = Vec::new();
    let mut active = true;
    loop {
        for cmd in rx.try_iter() {
            match cmd {
                Command::Attach {
                    surface,
                    scale,
                    activity,
                } => {
                    if let Err(err) = platform.attach(surface, scale) {
                        log::error!("Attaching Android surface: {err:#}");
                        continue;
                    }
                    // A failed attach must leave the next surface eligible to reopen.
                    let previous = attached_activity.replace(activity);
                    let win = platform.window.get().expect("attached Android window");
                    if let Some(start) = launch.take() {
                        _app = Some(start(Application::with_platform(platform.clone())));
                    } else if previous != Some(activity) {
                        // NativeActivity can call android_main before Java has
                        // finished onCreate. The first surface is our safe point
                        // for rebinding native views to the new Activity.
                        win.attach_accessibility();
                        platform.reopen();
                    }
                    win.set_active(active);
                }
                Command::Detach(ack) => {
                    if let Some(win) = platform.window.get() {
                        win.detach();
                    }
                    let _ = ack.send(());
                }
                Command::Active(state) => {
                    active = state;
                    if let Some(win) = platform.window.get() {
                        win.set_active(active);
                    }
                }
                Command::OpenUrl(url) => urls.push(url),
                Command::Key(event, caps) => {
                    if let Some(win) = platform.window.get() {
                        win.caps.set(caps);
                        win.input(event);
                    }
                }
                Command::Touch(id, phase, x, y) => {
                    if let Some(win) = platform.window.get() {
                        win.touch(id, phase, x, y);
                    }
                }
                Command::CancelTouches => {
                    if let Some(win) = platform.window.get() {
                        win.cancel_touches();
                    }
                }
            }
        }
        if launch.is_none() && !urls.is_empty() {
            platform.deliver_urls(std::mem::take(&mut urls));
        }
        platform.dispatcher.poll();
        let window = platform.window.get().filter(|win| win.is_active());
        if let Some(win) = window
            && frame_source::take_frame()
        {
            win.request_frame();
        }
        let timeout =
            frame_source::poll_timeout(platform.dispatcher.next_delayed_due(), window.is_some());
        // SAFETY: no FDs registered by this loop require output arguments.
        unsafe {
            ndk_sys::ALooper_pollOnce(
                timeout.as_millis() as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
    }
}
