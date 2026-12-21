mod eclipse;
mod theme;
mod view;

use self::theme::{dashboard_theme, format_timeout_label, ACCENT_AMBER, ACCENT_EMERALD};
use crate::config::{parse_timeout_seconds, Config, MAX_TIMEOUT_SECONDS, MIN_TIMEOUT_SECONDS};
use crate::platform::{
    self, autostart, display_layout, AutostartMode, Blackout, DowngradeResult, InputMonitor,
    InstanceGuard, LaunchOptions, LockServiceStatus, PlatformSession, PowerQueryStatus,
    RefreshError, SessionLockWatcher, SuppressionMonitor, TrayCommand, TrayController,
    UpgradeResult,
};
use crate::state::{format_countdown, Action, SaverState, Suppression};
use gpui::components::{
    init_components, BadgeColor, ButtonVariant, ComponentSize, ConfirmButtonEvent,
    ConfirmButtonState, InputEvent, InputState, StatusTone, Theme,
};
use gpui::icons::{LucideAssetSource, LucideIcon};
use gpui::{
    point, prelude::*, px, rgb, size, App, Bounds, Context, Entity, Hsla, Image, ImageFormat,
    Pixels, PlatformDisplay, Subscription, Task, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowCornerPreference, WindowOptions,
};
use gpui_platform::application;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) const WINDOW_WIDTH: f32 = 820.0;
pub(super) const TITLE_BAR_HEIGHT: f32 = 42.0;
pub(super) const STATUS_BAR_HEIGHT: f32 = 30.0;
// `visible_bounds()` already excludes the taskbar / Dock / menu bar, so only a small
// breathing margin is needed before clamping on compact displays.
const SCREEN_VERTICAL_MARGIN: f32 = 8.0;

fn estimated_initial_height() -> f32 {
    if platform::SUPPORTS_ADMIN_LOCK_SERVICE && platform::is_process_elevated() {
        734.0
    } else {
        642.0
    }
}

pub fn run(options: LaunchOptions) -> Result<(), String> {
    let _platform_session = PlatformSession::init()?;

    let autostart = options.autostart;
    let smoke_test = options.smoke_test;
    let options_cell = Rc::new(RefCell::new(Some(options)));
    let startup_error = Rc::new(RefCell::new(None));
    let startup_error_in_app = Rc::clone(&startup_error);

    application()
        .with_assets(LucideAssetSource::new())
        .run(move |cx: &mut App| {
            init_components(cx);
            Theme::set_global(dashboard_theme(), cx);

            let options_for_view = Rc::clone(&options_cell);
            let initial_height = estimated_initial_height();
            let bounds = Bounds::centered(None, size(px(WINDOW_WIDTH), px(initial_height)), cx);
            // Always open hidden first so GPUI completes its synchronous initial layout/measure
            // pass offscreen, letting us resize and re-center to the exact content height before
            // the window is ever revealed (zero resize flash).
            let dashboard_window = match cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Nolux · 零光".into()),
                        appears_transparent: true,
                        traffic_light_position: Some(point(px(14.), px(15.))),
                    }),
                    window_background: WindowBackgroundAppearance::Opaque,
                    window_corner_preference: WindowCornerPreference::Round,
                    is_resizable: false,
                    is_minimizable: true,
                    window_min_size: None,
                    app_id: Some("Nolux".to_string()),
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                move |window, cx| {
                    let opts = options_for_view.borrow_mut().take().unwrap_or(LaunchOptions {
                        autostart,
                        smoke_test,
                        instance_guard: None,
                        initial_notice: None,
                    });
                    let dashboard = cx.new(|cx| Dashboard::new(window, cx, opts));
                    window.on_window_should_close(cx, move |window, _cx| {
                        if smoke_test {
                            true
                        } else {
                            platform::hide_window(window);
                            false
                        }
                    });
                    dashboard
                },
            ) {
                Ok(window) => window,
                Err(error) => {
                    *startup_error_in_app.borrow_mut() = Some(error.to_string());
                    cx.quit();
                    return;
                }
            };

            let initially_paused = dashboard_window
                .read_with(cx, |this, _| this.state.is_paused())
                .unwrap_or(false);
            match TrayController::install(cx, initially_paused) {
                Ok(tray) => {
                    let _ = dashboard_window.update(cx, |this, _, _| {
                        this.tray = Some(tray);
                    });
                }
                Err(error) => {
                    let _ = dashboard_window.update(cx, |this, _, cx| {
                        this.last_event = format!("系统托盘／菜单栏初始化失败：{error}");
                        cx.notify();
                    });
                }
            }

            let _ = dashboard_window.update(cx, |this, window, cx| {
                this.prepare_initial_geometry_and_reveal(!autostart, initial_height, window, cx);
            });

            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
        });

    if let Some(error) = startup_error.borrow_mut().take() {
        return Err(error);
    }
    Ok(())
}

pub(super) const TIMEOUT_PRESETS: [u32; 4] = [60, 180, 300, 600];

pub(super) struct StatusSummary {
    pub label: &'static str,
    pub eyebrow: &'static str,
    pub countdown: String,
    pub badge_color: BadgeColor,
    pub tone: StatusTone,
    pub accent: Hsla,
}

pub(super) struct Dashboard {
    pub(super) state: SaverState,
    pub(super) monitor: SuppressionMonitor,
    pub(super) suppression: Suppression,
    blackout: Option<Blackout>,
    pub(super) input: InputMonitor,
    tray: Option<TrayController>,
    instance_guard: Option<InstanceGuard>,
    session_watcher: SessionLockWatcher,
    was_locked: bool,
    last_unlock_seq: u64,
    pub(super) lock_service_status: LockServiceStatus,
    last_service_poll: Instant,
    pub(super) elevated: bool,
    pub(super) last_event: String,
    pub(super) output_report: String,
    last_black_refresh: Instant,
    last_display_poll: Instant,
    blackout_rebuild_retries: u8,
    next_black_attempt: Option<Instant>,
    pub(super) display_layout: Vec<(i32, i32, i32, i32)>,
    pub(super) config: Config,
    pub(super) autostart_enabled: bool,
    pub(super) logo_image: Arc<Image>,
    pub(super) timeout_input: Entity<InputState>,
    pub(super) downgrade_confirm: Entity<ConfirmButtonState>,
    pub(super) measured_body_height: Rc<Cell<Option<f32>>>,
    applied_window_height: Option<f32>,
    pub(super) preview_eclipse: bool,
    pub(super) dial_visual: Option<f32>,
    pub(super) dial_last_frame: Option<Instant>,
    pub(super) ui_epoch: Instant,
    smoke_started: Option<Instant>,
    _reveal_task: Option<Task<()>>,
    _tick_task: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Dashboard {
    fn new(window: &mut Window, cx: &mut Context<Self>, options: LaunchOptions) -> Self {
        let smoke_test = options.smoke_test;
        let config = Config::load();

        let initial_timeout_seconds = config.timeout_ms / 1_000;
        let timeout_input = cx.new(|cx| {
            InputState::new(cx)
                .default_value(initial_timeout_seconds.to_string())
                .placeholder("秒数")
                .suffix("秒")
                .size(ComponentSize::Sm)
                .max_length(5)
        });
        let timeout_sub = cx.subscribe_in(
            &timeout_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                this.handle_timeout_input_event(event, window, cx);
            },
        );

        let downgrade_confirm = cx.new(|cx| {
            ConfirmButtonState::new("切换回标准模式", "确认切回标准模式？", cx)
                .icon(LucideIcon::RotateCcw)
                .idle_variant(ButtonVariant::Ghost)
                .size(ComponentSize::Sm)
                .disarm_after(Duration::from_secs(4))
        });
        let downgrade_sub = cx.subscribe(
            &downgrade_confirm,
            |this, _, event: &ConfirmButtonEvent, cx| {
                if matches!(event, ConfirmButtonEvent::Confirmed) {
                    this.downgrade_to_standard_mode(cx);
                    cx.notify();
                }
            },
        );

        let elevated = platform::is_process_elevated();
        let mut state = SaverState::new(config.timeout_ms);
        state.set_paused(smoke_test || config.paused);
        let input = InputMonitor::new();
        let session_watcher = SessionLockWatcher::start();
        let was_locked = session_watcher.is_locked();
        let last_unlock_seq = session_watcher.unlock_seq();
        let lock_service_status = platform::query_lock_service_status();

        let mut last_event = options.initial_notice.unwrap_or_else(|| {
            if smoke_test {
                "界面冒烟测试：自动黑屏已禁用".to_string()
            } else if !platform::SUPPORTS_ADMIN_LOCK_SERVICE {
                "macOS 原生模式已就绪 · 按 ⌃⌘W 可随时立即黑屏".to_string()
            } else if elevated {
                "管理员完整模式已就绪 · 桌面与 Win+L 锁屏保护运行中".to_string()
            } else {
                "标准模式已就绪（无需管理员权限）· 正在监测输入活动".to_string()
            }
        });
        if let Some(warning) = input.startup_warning() {
            last_event = warning.to_string();
        }
        let autostart_enabled = match autostart::refresh_if_enabled(config.admin_mode) {
            Ok(mode) => mode != AutostartMode::None,
            Err(error) => {
                last_event = error;
                autostart::is_enabled().unwrap_or(false)
            }
        };

        let display_sub = cx.observe_window_display(window, |this, window, cx| {
            this.reconcile_display_layout(window, cx);
            cx.notify();
        });

        let tick_task = cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let result = this.update_in(cx, |this, window, cx| {
                if this
                    .instance_guard
                    .as_ref()
                    .is_some_and(InstanceGuard::is_shutdown_requested)
                {
                    this.quit_cleanly(cx);
                    return;
                }
                if this
                    .instance_guard
                    .as_ref()
                    .is_some_and(InstanceGuard::take_reveal_requested)
                {
                    this.reveal_dashboard(window, cx);
                    this.last_event = "已唤醒当前运行中的控制面板".to_string();
                }

                if let Some(cmd) = this.tray.as_ref().and_then(TrayController::take_command) {
                    match cmd {
                        TrayCommand::Show => {
                            this.reveal_dashboard(window, cx);
                            this.last_event = "已恢复控制面板".to_string();
                        }
                        TrayCommand::BlackNow => {
                            this.enter_blackout(
                                "托盘／菜单栏触发：立即进入 0 nit 保护".to_string(),
                            );
                        }
                        TrayCommand::TogglePause => {
                            this.set_automatic(this.state.is_paused(), cx);
                        }
                        TrayCommand::Quit => {
                            this.quit_cleanly(cx);
                            return;
                        }
                    }
                }

                if this.input.take_blackout_hotkey() {
                    if this.state.is_active() {
                        this.exit_blackout();
                        this.last_event = "快捷键触发：已退出 0 nit 保护".to_string();
                    } else {
                        let hotkey = platform::GLOBAL_BLACKOUT_HOTKEY_LABEL.unwrap_or("快捷键");
                        this.enter_blackout(format!("快捷键 {hotkey}：立即进入 0 nit 保护"));
                    }
                }

                this.tick(window, cx);
                if this
                    .smoke_started
                    .is_some_and(|started| started.elapsed() >= Duration::from_secs(6))
                {
                    this.quit_cleanly(cx);
                } else {
                    cx.notify();
                }
            });
            if result.is_err() {
                break;
            }
        });

        Self {
            state,
            monitor: SuppressionMonitor::new(),
            suppression: Suppression::None,
            blackout: None,
            input,
            tray: None,
            instance_guard: options.instance_guard,
            session_watcher,
            was_locked,
            last_unlock_seq,
            lock_service_status,
            last_service_poll: Instant::now(),
            elevated,
            last_event,
            output_report: platform::DEFAULT_OUTPUT_REPORT.to_string(),
            last_black_refresh: Instant::now(),
            last_display_poll: Instant::now(),
            blackout_rebuild_retries: 0,
            next_black_attempt: None,
            display_layout: display_layout(),
            config,
            autostart_enabled,
            logo_image: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../assets/nolux.png").to_vec(),
            )),
            timeout_input,
            downgrade_confirm,
            measured_body_height: Rc::new(Cell::new(None)),
            applied_window_height: None,
            preview_eclipse: false,
            dial_visual: None,
            dial_last_frame: None,
            ui_epoch: Instant::now(),
            smoke_started: smoke_test.then(Instant::now),
            _reveal_task: None,
            _tick_task: tick_task,
            _subscriptions: vec![timeout_sub, downgrade_sub, display_sub],
        }
    }

    pub(super) fn quit_cleanly(&mut self, cx: &mut Context<Self>) {
        self.blackout = None;
        self.instance_guard = None;
        if let Some(tray) = self.tray.take() {
            tray.remove(cx);
        }
        cx.quit();
    }

    pub(super) fn hide_to_tray(&mut self, window: &mut Window) {
        platform::hide_window(window);
        self.last_event = if platform::SUPPORTS_ADMIN_LOCK_SERVICE {
            "窗口已收起到系统托盘 · 后台监测继续".to_string()
        } else {
            "窗口已收起到顶部菜单栏 · 后台监测继续".to_string()
        };
    }

    fn desired_window_height(&self, window: &Window, cx: &App) -> Option<f32> {
        let body_h = self.measured_body_height.get()?;
        if !body_h.is_finite() || body_h <= 0.0 {
            return None;
        }
        let natural_h = (TITLE_BAR_HEIGHT + body_h + STATUS_BAR_HEIGHT).ceil();
        let max_h = window
            .display(cx)
            .map(|d| (d.visible_bounds().size.height.as_f32() - SCREEN_VERTICAL_MARGIN).max(420.0))
            .unwrap_or(960.0);
        Some(natural_h.clamp(320.0, max_h))
    }

    fn centered_bounds_for_height(
        window: &Window,
        height: f32,
        cx: &App,
    ) -> Option<(Rc<dyn PlatformDisplay>, Bounds<Pixels>)> {
        let display = window.display(cx).or_else(|| cx.primary_display())?;
        let full = display.bounds();
        let vis = display.visible_bounds();
        let vis_local_x = (vis.origin.x - full.origin.x).as_f32().max(0.0);
        let vis_local_y = (vis.origin.y - full.origin.y).as_f32().max(0.0);
        let origin_x = vis_local_x + ((vis.size.width.as_f32() - WINDOW_WIDTH) * 0.5).max(0.0);
        let origin_y = vis_local_y + ((vis.size.height.as_f32() - height) * 0.5).max(0.0);
        Some((
            display,
            Bounds::new(
                point(px(origin_x.round()), px(origin_y.round())),
                size(px(WINDOW_WIDTH), px(height)),
            ),
        ))
    }

    fn apply_centered_bounds(window: &mut Window, height: f32, cx: &App) {
        if let Some((display, bounds)) = Self::centered_bounds_for_height(window, height, cx) {
            if !window.set_bounds_on_display(display.as_ref(), bounds, false) {
                window.resize(bounds.size);
                window.move_on_display(display.as_ref(), bounds.origin);
            }
        } else {
            window.resize(size(px(WINDOW_WIDTH), px(height)));
        }
    }

    fn apply_anchored_height(window: &mut Window, height: f32, cx: &App) {
        let target_size = size(px(WINDOW_WIDTH), px(height));
        let Some(display) = window.display(cx) else {
            window.resize(target_size);
            return;
        };
        let full = display.bounds();
        let vis = display.visible_bounds();
        let vis_local_y = (vis.origin.y - full.origin.y).as_f32().max(0.0);
        let vis_bottom = vis_local_y + vis.size.height.as_f32();
        let current = window.bounds();
        let mut origin_y = current.origin.y.as_f32();
        let overflowed = origin_y + height > vis_bottom;
        if overflowed {
            origin_y = (vis_bottom - height).max(vis_local_y);
        }

        if cfg!(target_os = "macos") {
            // macOS `setContentSize:` anchors the bottom-left corner, so explicitly
            // re-pin the top-left corner right after resizing so the title bar stays put.
            window.resize(target_size);
            window.move_on_display(
                display.as_ref(),
                point(current.origin.x, px(origin_y.round())),
            );
        } else if overflowed {
            let bounds = Bounds::new(
                point(current.origin.x, px(origin_y.round())),
                target_size,
            );
            if !window.set_bounds_on_display(display.as_ref(), bounds, false) {
                window.resize(target_size);
            }
        } else {
            // Windows `SetWindowPos(..., SWP_NOMOVE)` keeps top-left anchored natively.
            window.resize(target_size);
        }
    }

    fn sync_auto_height(&mut self, window: &mut Window, cx: &App) {
        let Some(desired_h) = self.desired_window_height(window, cx) else {
            return;
        };
        if self
            .applied_window_height
            .is_some_and(|applied| (applied - desired_h).abs() < 1.0)
        {
            return;
        }
        self.applied_window_height = Some(desired_h);
        Self::apply_anchored_height(window, desired_h, cx);
    }

    fn prepare_initial_geometry_and_reveal(
        &mut self,
        should_show: bool,
        fallback_height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let exact_h = self
            .desired_window_height(window, cx)
            .unwrap_or(fallback_height);
        self.applied_window_height = Some(exact_h);

        if !should_show {
            Self::apply_centered_bounds(window, exact_h, cx);
            return;
        }

        // Zero-flash startup reveal:
        // 1. Cloak the window in DWM (`DWMWA_CLOAK`) so Windows will not composite it yet.
        // 2. Atomically resize & re-center to the exact measured height while hidden/cloaked.
        // 3. On Windows, logically show while cloaked and force a synchronous paint at the
        //    exact final swapchain size; uncloak only after the final frame is presented.
        // 4. On macOS, let the offscreen frame settle first, then orderFront at final size.
        window.set_cloaked(true);
        Self::apply_centered_bounds(window, exact_h, cx);
        if cfg!(target_os = "windows") {
            window.show();
            window.refresh();
            window.paint_now();
        }

        let reveal_task = cx.spawn_in(window, async move |this, cx| {
            // Yield once so queued `SetWindowPos` / `ShowWindow` / `paint_now` (or AppKit
            // `setContentSize:` / `setFrameTopLeftPoint:`) have executed in FIFO order.
            let needs_second_pass = this
                .update_in(cx, |this, window, cx| {
                    if let Some(updated_h) = this.desired_window_height(window, cx) {
                        if this
                            .applied_window_height
                            .is_none_or(|applied| (applied - updated_h).abs() >= 1.0)
                        {
                            this.applied_window_height = Some(updated_h);
                            Self::apply_centered_bounds(window, updated_h, cx);
                            if cfg!(target_os = "windows") {
                                window.refresh();
                                window.paint_now();
                            }
                            return true;
                        }
                    }
                    false
                })
                .unwrap_or(false);

            if cfg!(target_os = "windows") {
                // Give DWM one VSync (~16–24ms) to commit the painted DirectComposition visual
                // before uncloaking so the very first visible pixel is already at final size.
                let settle_ms = if needs_second_pass { 32 } else { 20 };
                cx.background_executor()
                    .timer(Duration::from_millis(settle_ms))
                    .await;
                let _ = this.update_in(cx, |_this, window, cx| {
                    window.set_cloaked(false);
                    cx.activate(true);
                });
            } else {
                if needs_second_pass {
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                }
                let _ = this.update_in(cx, |_this, window, cx| {
                    window.refresh();
                    platform::show_window(window);
                    cx.activate(true);
                });
            }
        });
        self._reveal_task = Some(reveal_task);
    }

    fn reconcile_display_layout(&mut self, window: &mut Window, cx: &App) {
        self.last_display_poll = Instant::now();
        let new_layout = display_layout();
        if new_layout == self.display_layout {
            return;
        }
        let prev_count = self.display_layout.len();
        let new_count = new_layout.len();
        self.display_layout = new_layout;

        // Re-evaluate auto-height whenever display topology or work area changes.
        self.applied_window_height = None;
        self.sync_auto_height(window, cx);

        if self.state.is_active() {
            self.rebuild_blackout_for_display_change();
        } else {
            self.output_report = platform::DEFAULT_OUTPUT_REPORT.to_string();
            let count = new_count.max(1);
            self.last_event = if new_count > prev_count {
                format!("检测到显示器接入 · 当前 {count} 块显示器")
            } else if new_count < prev_count {
                format!("检测到显示器移除 · 当前 {count} 块显示器")
            } else {
                format!("显示器布局已更新 · 当前 {count} 块显示器")
            };
        }
    }

    fn rebuild_blackout_for_display_change(&mut self) {
        let old = self.blackout.take();
        match Blackout::rebuild(old) {
            Ok(blackout) => {
                self.output_report = blackout.report();
                self.blackout = Some(blackout);
                self.input.on_blackout_entered();
                let (now, last_input) = self.input.peek_now_and_last_input();
                self.state.mark_entered(now, last_input);
                self.display_layout = display_layout();
                self.blackout_rebuild_retries = 0;
                self.last_black_refresh = Instant::now();
                let count = self.display_layout.len().max(1);
                self.last_event = format!("显示器布局变化（{count} 块）· 黑屏表面已重建");
            }
            Err(error) => {
                // DisplayPort / USB-C docks can momentarily report 0 outputs or reset DXGI
                // during hotplug; retry up to 6 times (3s) before exiting blackout.
                self.blackout_rebuild_retries = self.blackout_rebuild_retries.saturating_add(1);
                if self.blackout_rebuild_retries < 6 {
                    self.last_event = format!("显示器热插拔中，正在重建黑屏表面… ({error})");
                } else {
                    self.last_event = format!("显示器变化后黑屏失败：{error}");
                    self.exit_blackout();
                }
            }
        }
    }

    fn tick(&mut self, window: &mut Window, cx: &App) {
        self.sync_auto_height(window, cx);
        if self.last_display_poll.elapsed() >= Duration::from_millis(500) {
            self.reconcile_display_layout(window, cx);
        }
        if !self.state.is_active()
            && platform::is_window_minimized(window)
            && platform::is_window_visible(window)
        {
            self.hide_to_tray(window);
        }

        if platform::SUPPORTS_ADMIN_LOCK_SERVICE
            && self.last_service_poll.elapsed() >= Duration::from_secs(3)
        {
            self.lock_service_status = platform::query_lock_service_status();
            self.last_service_poll = Instant::now();
        }

        let is_locked = self.session_watcher.is_locked();
        let unlock_seq = self.session_watcher.unlock_seq();
        self.monitor
            .set_polling_paused(is_locked || self.state.is_active() || self.state.is_paused());

        if is_locked {
            if self.blackout.is_some() || self.state.is_active() {
                self.blackout = None;
                self.state.mark_exited();
                self.input.on_blackout_exited();
            }
            self.was_locked = true;
            return;
        }
        if self.was_locked || unlock_seq != self.last_unlock_seq {
            self.was_locked = false;
            self.last_unlock_seq = unlock_seq;
            self.input.on_blackout_exited();
            let (now, last_input) = self.input.peek_now_and_last_input();
            self.state.reset_idle(now, last_input);
            self.last_event = "会话已解锁 · 已恢复桌面监测".to_string();
            return;
        }

        if self.state.is_active() && self.input.take_wake_requested() {
            self.exit_blackout();
            self.last_event = "检测到键鼠活动 · 已退出保护并重置倒计时".to_string();
            return;
        }

        let (now, last_input, input_kind) = self.input.snapshot();

        if !self.state.is_active() {
            let current = self.monitor.query();
            if current != self.suppression {
                if let Some(reason) = current.reason() {
                    self.last_event = reason.to_string();
                } else if self.suppression != Suppression::None {
                    self.last_event = "全屏／显示锁已解除 · 倒计时继续".to_string();
                }
                self.suppression = current;
            }
        }

        let (action, reason) = self
            .state
            .tick(now, last_input, self.suppression, input_kind);
        if let Some(reason) = reason {
            self.last_event = reason.to_string();
        }
        match action {
            Action::EnterBlackout => {
                let allowed = self
                    .next_black_attempt
                    .is_none_or(|retry| Instant::now() >= retry);
                if allowed {
                    let event = format!(
                        "{} 无操作条件已满足 · 进入 0 nit 保护",
                        format_timeout_label(self.state.timeout_ms() / 1_000)
                    );
                    self.enter_blackout(event);
                } else {
                    self.state.mark_exited();
                }
            }
            Action::ExitBlackout => self.exit_blackout(),
            Action::None => {}
        }

        if self.state.is_active()
            && self.last_black_refresh.elapsed() >= Duration::from_millis(500)
        {
            if self.blackout.is_none() {
                self.rebuild_blackout_for_display_change();
            } else if let Some(blackout) = &self.blackout {
                match blackout.refresh() {
                    Ok(()) => {
                        self.blackout_rebuild_retries = 0;
                    }
                    Err(RefreshError::SurfaceLost(_)) => {
                        self.rebuild_blackout_for_display_change();
                    }
                    Err(RefreshError::ExternallyClosed(error)) => {
                        self.last_event = error;
                        self.exit_blackout();
                    }
                }
            }
            self.last_black_refresh = Instant::now();
        }
    }

    pub(super) fn enter_blackout(&mut self, event: String) {
        if self.blackout.is_some() {
            return;
        }
        match Blackout::new() {
            Ok(blackout) => {
                self.output_report = blackout.report();
                self.blackout = Some(blackout);
                self.input.on_blackout_entered();
                let (now, last_input) = self.input.peek_now_and_last_input();
                self.state.mark_entered(now, last_input);
                self.last_event = event;
                self.last_black_refresh = Instant::now();
                self.last_display_poll = Instant::now();
                self.blackout_rebuild_retries = 0;
                self.next_black_attempt = None;
                self.display_layout = display_layout();
            }
            Err(error) => {
                self.state.mark_exited();
                self.output_report = format!("黑屏创建失败：{error}");
                self.last_event = "10 秒后重试 · 也可再次点击“立即黑屏”".to_string();
                self.next_black_attempt = Some(Instant::now() + Duration::from_secs(10));
            }
        }
    }

    fn exit_blackout(&mut self) {
        self.blackout = None;
        self.blackout_rebuild_retries = 0;
        self.input.on_blackout_exited();
        let (now, last_input) = self.input.peek_now_and_last_input();
        self.state.reset_idle(now, last_input);
        self.last_black_refresh = Instant::now();
    }

    fn reveal_dashboard(&mut self, window: &mut Window, cx: &App) {
        if self.state.is_active() {
            self.exit_blackout();
        }
        self.sync_auto_height(window, cx);
        platform::show_window(window);
    }

    fn handle_timeout_input_event(
        &mut self,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change(text) => {
                let trimmed = text.trim();
                let invalid = !trimmed.is_empty() && parse_timeout_seconds(trimmed).is_none();
                self.timeout_input.update(cx, |inp, cx| {
                    inp.set_invalid(invalid, cx);
                });
                cx.notify();
            }
            InputEvent::Submit(_) => {
                self.commit_timeout_input(true, window, cx);
                cx.notify();
            }
            InputEvent::Blur => {
                self.commit_timeout_input(false, window, cx);
                cx.notify();
            }
            InputEvent::Focus | InputEvent::AcceptSuggestion(_) | InputEvent::CommittedChange(_) => {
                cx.notify();
            }
        }
    }

    pub(super) fn commit_timeout_input(
        &mut self,
        explicit_submit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current_seconds = self.config.timeout_ms / 1_000;
        let raw = self.timeout_input.read(cx).value().trim().to_string();

        if let Some(seconds) = parse_timeout_seconds(&raw) {
            if seconds != current_seconds {
                self.set_timeout_seconds(seconds, cx);
            } else {
                self.sync_timeout_input(current_seconds, cx);
            }
            if explicit_submit {
                window.blur(cx);
            }
            return;
        }

        if raw.is_empty() || !explicit_submit {
            self.sync_timeout_input(current_seconds, cx);
            if explicit_submit {
                window.blur(cx);
            }
            return;
        }

        self.timeout_input.update(cx, |inp, cx| {
            inp.set_invalid(true, cx);
        });
        if !self.state.is_active() {
            let (now, last_input) = self.input.peek_now_and_last_input();
            self.state.reset_idle(now, last_input);
        }
        self.last_event = format!(
            "请输入 {MIN_TIMEOUT_SECONDS}–{MAX_TIMEOUT_SECONDS} 之间的整数秒数"
        );
    }

    pub(super) fn cancel_timeout_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current_seconds = self.config.timeout_ms / 1_000;
        self.sync_timeout_input(current_seconds, cx);
        if !self.state.is_active() {
            let (now, last_input) = self.input.peek_now_and_last_input();
            self.state.reset_idle(now, last_input);
        }
        self.last_event = format!(
            "已取消修改 · 当前阈值为 {}",
            format_timeout_label(current_seconds)
        );
        window.blur(cx);
    }

    fn sync_timeout_input(&self, seconds: u32, cx: &mut Context<Self>) {
        let formatted = seconds.to_string();
        self.timeout_input.update(cx, |inp, cx| {
            if inp.value() != formatted {
                inp.set_value_silent(formatted, cx);
            }
            inp.set_invalid(false, cx);
        });
    }

    pub(super) fn timeout_input_pending_valid(&self, cx: &App) -> Option<u32> {
        let current_seconds = self.config.timeout_ms / 1_000;
        let parsed = parse_timeout_seconds(self.timeout_input.read(cx).value())?;
        (parsed != current_seconds).then_some(parsed)
    }

    pub(super) fn set_timeout_seconds(&mut self, seconds: u32, cx: &mut Context<Self>) {
        let clamped = seconds.clamp(MIN_TIMEOUT_SECONDS, MAX_TIMEOUT_SECONDS);
        self.config.timeout_ms = clamped.saturating_mul(1_000);
        self.state.set_timeout_ms(self.config.timeout_ms);
        if !self.state.is_active() {
            let (now, last_input) = self.input.peek_now_and_last_input();
            self.state.reset_idle(now, last_input);
        }
        self.config.save();
        self.sync_timeout_input(clamped, cx);
        self.last_event = format!("无操作阈值已设为 {}", format_timeout_label(clamped));
    }

    pub(super) fn set_automatic(&mut self, automatic: bool, cx: &App) {
        self.state.set_paused(!automatic);
        if automatic {
            let (now, last_input) = self.input.peek_now_and_last_input();
            self.state.reset_idle(now, last_input);
        }
        self.config.paused = !automatic;
        self.config.save();
        if let Some(tray) = &self.tray {
            tray.sync_state(!automatic, cx);
        }
        self.last_event = if automatic {
            "自动黑屏已恢复 · 按当前无输入时长倒计时".to_string()
        } else if platform::SUPPORTS_ADMIN_LOCK_SERVICE {
            "自动黑屏已暂停（含锁屏保护）· 仍可手动黑屏".to_string()
        } else {
            "自动黑屏已暂停 · 仍可随时按 ⌃⌘W 手动黑屏".to_string()
        };
    }

    pub(super) fn set_autostart(&mut self, enabled: bool) {
        match autostart::set_enabled(enabled) {
            Ok(()) => {
                self.autostart_enabled = enabled;
                self.last_event = if enabled {
                    if self.elevated {
                        "开机自启已开启 · 登录后静默以管理员权限驻留托盘".to_string()
                    } else if platform::SUPPORTS_ADMIN_LOCK_SERVICE {
                        "开机自启已开启 · 登录后静默驻留系统托盘".to_string()
                    } else {
                        "开机自启已开启 · 登录后自动驻留顶部菜单栏".to_string()
                    }
                } else {
                    "开机自动启动已关闭".to_string()
                };
            }
            Err(error) => self.last_event = error,
        }
    }

    pub(super) fn upgrade_to_admin_mode(&mut self) {
        match platform::upgrade_to_admin(&mut self.config) {
            UpgradeResult::CompletedInline { autostart_enabled } => {
                self.autostart_enabled = autostart_enabled;
                self.lock_service_status = platform::query_lock_service_status();
                self.last_service_poll = Instant::now();
                self.last_event = "已切换至永久管理员完整模式 · 锁屏服务运行中".to_string();
            }
            UpgradeResult::HandoffStarted => {
                self.last_event =
                    "正在切换至管理员完整模式：安装锁屏服务并清理标准进程…".to_string();
            }
            UpgradeResult::Cancelled => {
                self.last_event = "已取消 UAC 授权 · 继续以标准模式运行".to_string();
            }
            UpgradeResult::Failed(error) => {
                self.lock_service_status = platform::query_lock_service_status();
                self.last_event = error;
            }
        }
    }

    fn downgrade_to_standard_mode(&mut self, cx: &mut Context<Self>) {
        if !self.elevated {
            self.config.admin_mode = false;
            self.config.save();
            self.last_event = "当前已处于标准模式".to_string();
            return;
        }
        self.blackout = None;
        match platform::downgrade_to_standard(&mut self.config, &mut self.instance_guard) {
            DowngradeResult::Relaunched => {
                self.quit_cleanly(cx);
            }
            DowngradeResult::RevertedNeedsManualRestart(error) => {
                self.lock_service_status = platform::query_lock_service_status();
                self.last_event = format!(
                    "已卸载锁屏服务并切回标准模式，请手动重新打开 Nolux：{error}"
                );
            }
            DowngradeResult::Failed(error) => {
                self.last_event = error;
            }
        }
    }

    pub(super) fn set_lock_service_enabled(&mut self, enabled: bool) {
        let result = platform::set_lock_service_enabled(enabled);
        self.lock_service_status = platform::query_lock_service_status();
        self.last_service_poll = Instant::now();
        match result {
            Ok(()) => {
                self.last_event = if enabled {
                    "锁屏保护服务已启动 · Win+L 后自动提供 0 nit 保护".to_string()
                } else {
                    "锁屏保护服务已停止并卸载 · 已恢复原系统锁屏熄屏超时".to_string()
                };
            }
            Err(error) => self.last_event = error,
        }
    }

    pub(super) fn set_keep_display_on_lock(&mut self, enabled: bool) {
        self.config.keep_display_on_lock = enabled;
        self.config.save();
        self.last_event = if enabled {
            "锁屏保持显示信号已开启 · 将用 0 nit 替代交流锁屏熄屏".to_string()
        } else {
            "锁屏保持显示信号已关闭 · 将恢复原系统锁屏熄屏超时".to_string()
        };
    }

    pub(super) fn is_full_admin_mode(&self) -> bool {
        platform::SUPPORTS_ADMIN_LOCK_SERVICE && self.elevated && self.config.admin_mode
    }

    pub(super) fn is_monitoring(&self) -> bool {
        !self.state.is_paused() && !self.state.is_active() && self.suppression == Suppression::None
    }

    pub(super) fn status(&self) -> StatusSummary {
        if self.state.is_active() {
            StatusSummary {
                label: "保护中",
                eyebrow: "0 nit 保护进行中",
                countdown: "00:00".to_string(),
                badge_color: BadgeColor::Green,
                tone: StatusTone::Success,
                accent: rgb(ACCENT_EMERALD).into(),
            }
        } else if self.state.is_paused() {
            StatusSummary {
                label: "已暂停",
                eyebrow: "自动保护已暂停",
                // Frozen at the full threshold: resuming restarts the countdown from here.
                countdown: format_countdown(self.state.timeout_ms()),
                badge_color: BadgeColor::Amber,
                tone: StatusTone::Warning,
                accent: rgb(ACCENT_AMBER).into(),
            }
        } else if self.suppression != Suppression::None {
            StatusSummary {
                label: "已暂缓",
                eyebrow: "已检测到活动抑制锁",
                countdown: "LOCK".to_string(),
                badge_color: BadgeColor::Amber,
                tone: StatusTone::Warning,
                accent: rgb(ACCENT_AMBER).into(),
            }
        } else {
            let (now, last_input) = self.input.peek_now_and_last_input();
            StatusSummary {
                label: "监测中",
                eyebrow: "距离 0 nit 自动保护",
                countdown: format_countdown(self.state.remaining_ms(now, last_input)),
                badge_color: BadgeColor::Green,
                tone: StatusTone::Success,
                accent: rgb(ACCENT_EMERALD).into(),
            }
        }
    }

    pub(super) fn current_reason(&self) -> &'static str {
        self.suppression
            .reason()
            .unwrap_or(if self.state.is_paused() {
                "输入监测仍在运行，随时可点击“继续”或手动立即黑屏"
            } else if self.state.is_active() {
                "任意鼠标移动或键盘按键都会立即退出并重置倒计时"
            } else {
                "无全屏应用或显示唤醒锁，无操作超时后将自动黑屏"
            })
    }

    pub(super) fn power_chip_text(&self) -> (&'static str, bool) {
        match self.monitor.power_status() {
            PowerQueryStatus::Available => {
                if platform::SUPPORTS_ADMIN_LOCK_SERVICE {
                    ("全屏 + 窗口化视频防黑屏已启用", true)
                } else {
                    ("IOKit 显示唤醒锁检测已启用（零权限）", true)
                }
            }
            PowerQueryStatus::NeedsAdministrator => ("全屏防黑屏已启用 · 窗口化视频需管理员", false),
            PowerQueryStatus::Unavailable => ("全屏防黑屏已启用 · 电源锁查询受限", false),
            PowerQueryStatus::Unknown => ("正在初始化显示锁检测…", false),
        }
    }
}

impl Drop for Dashboard {
    fn drop(&mut self) {
        self.blackout = None;
        self.instance_guard = None;
    }
}
