// Adapted from gpui-mobile by Balamurali Pandranki (Apache-2.0). See NOTICE.
//! One GPUI platform and window per Android process, owned by the render thread.

use crate::{
    clipboard,
    dispatcher::AndroidDispatcher,
    keyboard::AndroidKeyboardLayout,
    window::{AndroidWindow, WindowAdapter},
};
use anyhow::{Result, anyhow};
use futures::channel::oneshot;
use gpui::{
    Action, ActivityGuard, AnyWindowHandle, BackgroundExecutor, ClipboardItem, CursorStyle,
    ForegroundExecutor, GestureTuning, KeybindingKeystroke, Keymap, Keystroke, Menu, MenuItem,
    OperatingSystem, PathPromptOptions, Platform, PlatformDisplay, PlatformGestures, PlatformInfo,
    PlatformKeyboardLayout, PlatformKeyboardMapper, PlatformTarget, PlatformTextSystem,
    PlatformWindow, ScrollPhysics, Task, ThermalState, WindowAppearance, WindowParams,
};
use gpui_wgpu::CosmicTextSystem;
use ndk::native_window::NativeWindow;
use std::{
    borrow::Cow,
    cell::{OnceCell, RefCell},
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

thread_local! {
    static PLATFORM: OnceCell<Rc<AndroidPlatform>> = const { OnceCell::new() };
}

pub(crate) fn init(emoji: Option<Vec<u8>>) -> Rc<AndroidPlatform> {
    PLATFORM.with(|slot| {
        slot.get_or_init(|| Rc::new(AndroidPlatform::new(emoji)))
            .clone()
    })
}

/// Access the current render thread's platform. NativeActivity creates it in [crate::run].
pub fn current_platform(headless: bool) -> Rc<dyn Platform> {
    if headless {
        return Rc::new(AndroidPlatform::new(None));
    }
    PLATFORM.with(|slot| {
        slot.get()
            .expect("call from the gpui_android::run callback")
            .clone()
    })
}

pub(crate) struct AndroidPlatform {
    pub dispatcher: Arc<AndroidDispatcher>,
    pub window: OnceCell<Rc<AndroidWindow>>,
    text_system: Arc<CosmicTextSystem>,
    urls: RefCell<Option<Box<dyn FnMut(Vec<String>)>>>,
    reopen: RefCell<Option<Box<dyn FnMut()>>>,
    quit: RefCell<Option<Box<dyn FnMut() -> bool>>>,
}

impl AndroidPlatform {
    fn new(emoji: Option<Vec<u8>>) -> Self {
        let dispatcher = AndroidDispatcher::new();
        let text_system = Arc::new(CosmicTextSystem::new("Roboto"));
        let mut fonts: Vec<_> = [
            "Roboto-Regular.ttf",
            "Roboto-Bold.ttf",
            "Roboto-Italic.ttf",
            "Roboto-BoldItalic.ttf",
            "Roboto-Medium.ttf",
            "Roboto-Light.ttf",
            "Roboto-Thin.ttf",
            "RobotoFlex-Regular.ttf",
            "DroidSans.ttf",
            "DroidSans-Bold.ttf",
            "DroidSansMono.ttf",
            "RobotoMono-Regular.ttf",
            "NotoSans-Regular.ttf",
            "NotoSans-Bold.ttf",
            "NotoSans-Italic.ttf",
            "NotoSans-BoldItalic.ttf",
            "NotoSansCJK-Regular.ttc",
            "NotoSansDevanagari-Regular.otf",
            "NotoSansArabic-Regular.ttf",
            "NotoSansHebrew-Regular.ttf",
            "NotoSansThai-Regular.ttf",
            "NotoColorEmojiFlags.ttf",
            // Some recent Android builds only supply variable Roboto faces.
            "SourceSansPro-Regular.ttf",
            "SourceSansPro-SemiBold.ttf",
            "SourceSansPro-Bold.ttf",
            "NotoSansSymbols-Regular-Subsetted.ttf",
            "NotoSansSymbols-Regular-Subsetted2.ttf",
        ]
        .into_iter()
        .filter_map(|name| std::fs::read(Path::new("/system/fonts").join(name)).ok())
        .map(Cow::Owned)
        .collect();
        // Swash needs bitmap emoji. Newer Android system fonts may only have COLRv1.
        if let Some(bytes) = emoji {
            fonts.push(Cow::Owned(bytes));
        }
        if let Err(err) = text_system.add_fonts(fonts) {
            log::warn!("Loading Android fonts: {err}");
        }
        Self {
            dispatcher,
            text_system,
            window: OnceCell::new(),
            urls: RefCell::default(),
            reopen: RefCell::default(),
            quit: RefCell::default(),
        }
    }

    pub fn attach(&self, surface: NativeWindow, scale: f32) -> Result<()> {
        if let Some(window) = self.window.get() {
            window.attach(surface, scale)?;
        } else {
            let window = AndroidWindow::new(surface, scale)?;
            self.window
                .set(Rc::new(window))
                .map_err(|_| anyhow!("window already attached"))?;
        }
        Ok(())
    }

    pub fn deliver_urls(&self, urls: Vec<String>) {
        if let Some(callback) = self.urls.borrow_mut().as_mut() {
            callback(urls);
        }
    }
    pub fn reopen(&self) {
        if let Some(callback) = self.reopen.borrow_mut().as_mut() {
            callback();
        }
    }
}

struct AndroidGestures;
impl PlatformGestures for AndroidGestures {
    fn tuning(&self) -> GestureTuning {
        GestureTuning {
            scroll_physics: ScrollPhysics::android(),
            ..GestureTuning::default()
        }
    }
}

impl Platform for AndroidPlatform {
    fn platform_info(&self) -> PlatformInfo {
        PlatformInfo {
            os: OperatingSystem::Android,
            target: PlatformTarget::Native,
        }
    }

    fn gestures(&self) -> Option<Rc<dyn PlatformGestures>> {
        Some(Rc::new(AndroidGestures))
    }
    fn background_executor(&self) -> BackgroundExecutor {
        BackgroundExecutor::new(self.dispatcher.clone())
    }
    fn foreground_executor(&self) -> ForegroundExecutor {
        ForegroundExecutor::new(self.dispatcher.clone())
    }
    fn text_system(&self) -> Arc<dyn PlatformTextSystem> {
        self.text_system.clone()
    }
    fn run(&self, ready: Box<dyn FnOnce()>) {
        ready();
    }
    fn quit(&self) {
        if self
            .quit
            .borrow_mut()
            .as_mut()
            .is_none_or(|callback| callback())
        {
            let _ = crate::jni::with_env(|env| {
                let activity = crate::jni::activity(env)?;
                env.call_method(
                    &activity,
                    jni::jni_str!("finish"),
                    jni::jni_sig!("()V"),
                    &[],
                )
                .map(|_| ())
                .map_err(|e| e.to_string())
            });
        }
    }
    fn on_quit(&self, callback: Box<dyn FnMut() -> bool>) {
        self.quit.replace(Some(callback));
    }
    fn on_reopen(&self, callback: Box<dyn FnMut()>) {
        self.reopen.replace(Some(callback));
    }
    fn on_open_urls(&self, callback: Box<dyn FnMut(Vec<String>)>) {
        self.urls.replace(Some(callback));
    }
    fn open_url(&self, url: &str) {
        if let Err(err) = crate::launch_url(url) {
            log::warn!("Opening URL: {err}");
        }
    }
    fn register_url_scheme(&self, _: &str) -> Task<Result<()>> {
        Task::ready(Ok(()))
    }
    fn on_displays_changed(&self, _: Box<dyn FnMut()>) {}
    fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        self.window
            .get()
            .map(|w| w.display.clone() as Rc<dyn PlatformDisplay>)
    }
    fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>> {
        self.primary_display().into_iter().collect()
    }
    fn active_window(&self) -> Option<AnyWindowHandle> {
        self.window.get().filter(|w| w.is_active())?.handle.get()
    }
    fn open_window(
        &self,
        handle: AnyWindowHandle,
        _: WindowParams,
    ) -> Result<Box<dyn PlatformWindow>> {
        let window = self
            .window
            .get()
            .ok_or_else(|| anyhow!("no Android surface"))?;
        anyhow::ensure!(
            window.handle.get().is_none(),
            "Android supports a single window"
        );
        window.handle.set(Some(handle));
        Ok(Box::new(WindowAdapter(window.clone())))
    }
    fn window_appearance(&self) -> WindowAppearance {
        WindowAppearance::Light
    }
    fn prompt_for_paths(
        &self,
        options: PathPromptOptions,
    ) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>> {
        crate::document_picker::prompt(options)
    }
    fn prompt_for_new_path(
        &self,
        _: &Path,
        _: Option<&str>,
    ) -> oneshot::Receiver<Result<Option<PathBuf>>> {
        let (tx, rx) = oneshot::channel();
        let _ = tx.send(Ok(None));
        rx
    }
    fn read_from_clipboard(&self) -> Option<ClipboardItem> {
        clipboard::get_text()
            .ok()
            .flatten()
            .map(ClipboardItem::new_string)
    }
    fn write_to_clipboard(&self, item: ClipboardItem) {
        if let Some(text) = item.text()
            && let Err(err) = clipboard::set_text(&text)
        {
            log::warn!("Writing Android clipboard: {err}");
        }
    }
    // Android credentials belong to the host's Keystore implementation.
    fn write_credentials(&self, _: &str, _: &str, _: &[u8]) -> Task<Result<()>> {
        Task::ready(Err(anyhow!("use Android Keystore")))
    }
    fn read_credentials(&self, _: &str) -> Task<Result<Option<(String, Vec<u8>)>>> {
        Task::ready(Ok(None))
    }
    fn delete_credentials(&self, _: &str) -> Task<Result<()>> {
        Task::ready(Ok(()))
    }
    fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout> {
        Box::new(AndroidKeyboardLayout::new("Android"))
    }
    fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper> {
        Rc::new(AndroidKeyboardMapper)
    }
    fn on_keyboard_layout_change(&self, _: Box<dyn FnMut()>) {}
    fn restart(&self, _: Option<PathBuf>, _: Vec<std::ffi::OsString>) {}
    fn activate(&self, _: bool) {}
    fn hide(&self) {}
    fn hide_other_apps(&self) {}
    fn unhide_other_apps(&self) {}
    fn can_select_mixed_files_and_dirs(&self) -> bool {
        false
    }
    fn reveal_path(&self, _: &Path) {}
    fn open_with_system(&self, _: &Path) {}
    fn on_system_wake(&self, _: Box<dyn FnMut()>) {}
    fn on_system_sleep(&self, _: Box<dyn FnMut()>) {}
    fn hide_cursor_until_mouse_moves(&self) {}
    fn is_cursor_visible(&self) -> bool {
        false
    }
    fn on_thermal_state_change(&self, _: Box<dyn FnMut()>) {}
    fn thermal_state(&self) -> ThermalState {
        ThermalState::Nominal
    }
    fn set_menus(&self, _menus: Vec<Menu>, _keymap: &Keymap) {}

    fn set_dock_menu(&self, _menu: Vec<MenuItem>, _keymap: &Keymap) {}

    fn on_app_menu_action(&self, _callback: Box<dyn FnMut(&dyn Action)>) {}

    fn on_will_open_app_menu(&self, _callback: Box<dyn FnMut()>) {}

    fn on_validate_app_menu_command(&self, _callback: Box<dyn FnMut(&dyn Action) -> bool>) {}
    fn prevent_idle_sleep(&self, reason: &str) -> Task<Result<ActivityGuard>> {
        Task::ready(Err(anyhow::anyhow!(
            "Idle sleep prevention for {reason:?} is not supported on Android"
        )))
    }

    fn app_path(&self) -> Result<PathBuf> {
        let exe = std::fs::read_link("/proc/self/exe").unwrap_or_else(|_| PathBuf::from(""));
        Ok(exe)
    }

    fn path_for_auxiliary_executable(&self, _name: &str) -> Result<PathBuf> {
        anyhow::bail!("auxiliary executables are not supported on Android")
    }

    fn set_cursor_style(&self, _style: CursorStyle) {}

    fn should_auto_hide_scrollbars(&self) -> bool {
        true
    }
}
struct AndroidKeyboardMapper;

impl PlatformKeyboardMapper for AndroidKeyboardMapper {
    fn map_key_equivalent(
        &self,
        keystroke: Keystroke,
        _use_key_equivalents: bool,
    ) -> KeybindingKeystroke {
        KeybindingKeystroke::from_keystroke(keystroke)
    }

    fn get_key_equivalents(&self) -> Option<&HashMap<char, char, rustc_hash::FxBuildHasher>> {
        None
    }
}
