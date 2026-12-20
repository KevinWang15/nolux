use crate::config::Config;
use crate::platform::{
    self, autostart, display_layout, AutostartMode, Blackout, DowngradeResult, InputMonitor,
    InstanceGuard, LaunchOptions, LockServiceStatus, PlatformSession, PowerQueryStatus,
    SessionLockWatcher, SuppressionMonitor, TrayCommand, TrayController, UpgradeResult,
};
use crate::state::{format_countdown, Action, SaverState, Suppression};
use gpui::components::*;
use gpui::icons::{lucide_icon, IconSize, LucideAssetSource, LucideIcon};
use gpui::{
    div, img, linear_color_stop, linear_gradient, point, prelude::*, px, rgb, size, App, Bounds,
    Context, Entity, FontWeight, Hsla, Image, ImageFormat, IntoElement, Render, SharedString,
    Subscription, Task, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds,
    WindowOptions,
};
use gpui_platform::application;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

const ACCENT_EMERALD: u32 = 0x66_d9_ad;
const ACCENT_AMBER: u32 = 0xf0_b3_4a;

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
            let bounds = Bounds::centered(None, size(px(820.), px(700.)), cx);
            let dashboard_window = match cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Nolux · 零光".into()),
                        appears_transparent: true,
                        traffic_light_position: Some(point(px(14.), px(15.))),
                    }),
                    window_background: WindowBackgroundAppearance::Opaque,
                    window_min_size: Some(size(px(720.), px(620.))),
                    app_id: Some("Nolux".to_string()),
                    show: !autostart,
                    focus: !autostart,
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

            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(!autostart);
        });

    if let Some(error) = startup_error.borrow_mut().take() {
        return Err(error);
    }
    Ok(())
}

fn dashboard_theme() -> Theme {
    let accent: Hsla = rgb(ACCENT_EMERALD).into();
    Theme::dark()
        .with_accent(accent)
        .with_surfaces(
            rgb(0x07_0a_0f).into(),
            rgb(0x0c_11_18).into(),
            rgb(0x10_17_22).into(),
            rgb(0x09_0d_13).into(),
        )
        .with_surface_states(
            rgb(0x15_1f_2b).into(),
            rgb(0x1b_28_36).into(),
            rgb(0x20_32_40).into(),
        )
        .with_borders(
            rgb(0x1b_25_31).into(),
            rgb(0x25_33_42).into(),
            rgb(0x36_58_5a).into(),
        )
        .with_text_colors(
            rgb(0xed_f4_f2).into(),
            rgb(0x8b_9c_a9).into(),
            rgb(0x58_6a_78).into(),
        )
        .with_focus_ring_width(px(0.))
        .with_elevation_shadows(false)
        .with_radii(px(6.), px(9.), px(12.), px(16.))
        .with_font_family(platform::UI_FONT_FAMILY)
        .with_mono_font_family(platform::MONO_FONT_FAMILY)
}

fn format_timeout_label(seconds: u32) -> String {
    if seconds < 60 {
        format!("{seconds} 秒")
    } else if seconds.is_multiple_of(60) {
        format!("{} 分钟", seconds / 60)
    } else {
        format!("{} 分 {} 秒", seconds / 60, seconds % 60)
    }
}

struct Dashboard {
    state: SaverState,
    monitor: SuppressionMonitor,
    suppression: Suppression,
    blackout: Option<Blackout>,
    input: InputMonitor,
    tray: Option<TrayController>,
    instance_guard: Option<InstanceGuard>,
    session_watcher: SessionLockWatcher,
    was_locked: bool,
    last_unlock_seq: u64,
    lock_service_status: LockServiceStatus,
    last_service_poll: Instant,
    elevated: bool,
    last_event: String,
    output_report: String,
    last_black_refresh: Instant,
    next_black_attempt: Option<Instant>,
    display_layout: Vec<(i32, i32, i32, i32)>,
    config: Config,
    autostart_enabled: bool,
    logo_image: Arc<Image>,
    downgrade_confirm: Entity<ConfirmButtonState>,
    smoke_started: Option<Instant>,
    _tick_task: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Dashboard {
    fn new(window: &mut Window, cx: &mut Context<Self>, options: LaunchOptions) -> Self {
        let smoke_test = options.smoke_test;
        let config = Config::load();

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
        let autostart_enabled = match autostart::refresh_if_enabled() {
            Ok(mode) => mode != AutostartMode::None,
            Err(error) => {
                last_event = error;
                autostart::is_enabled().unwrap_or(false)
            }
        };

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
                    this.reveal_dashboard(window);
                    this.last_event = "已唤醒当前运行中的控制面板".to_string();
                }

                if let Some(cmd) = this.tray.as_ref().and_then(TrayController::take_command) {
                    match cmd {
                        TrayCommand::Show => {
                            this.reveal_dashboard(window);
                            this.last_event = "已恢复控制面板".to_string();
                        }
                        TrayCommand::BlackNow => {
                            this.enter_blackout(
                                "托盘／菜单栏触发：立即进入 0 nit 保护".to_string(),
                                window,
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
                        this.exit_blackout(window);
                        this.last_event = "快捷键触发：已退出 0 nit 保护".to_string();
                    } else {
                        let hotkey = platform::GLOBAL_BLACKOUT_HOTKEY_LABEL.unwrap_or("快捷键");
                        this.enter_blackout(
                            format!("快捷键 {hotkey}：立即进入 0 nit 保护"),
                            window,
                        );
                    }
                }

                this.tick(window);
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
            next_black_attempt: None,
            display_layout: display_layout(),
            config,
            autostart_enabled,
            logo_image: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../assets/nolux.png").to_vec(),
            )),
            downgrade_confirm,
            smoke_started: smoke_test.then(Instant::now),
            _tick_task: tick_task,
            _subscriptions: vec![downgrade_sub],
        }
    }

    fn quit_cleanly(&mut self, cx: &mut Context<Self>) {
        self.blackout = None;
        self.instance_guard = None;
        if let Some(tray) = self.tray.take() {
            tray.remove(cx);
        }
        cx.quit();
    }

    fn tick(&mut self, window: &mut Window) {
        if !self.state.is_active()
            && platform::is_window_minimized(window)
            && platform::is_window_visible(window)
        {
            platform::hide_window(window);
            self.last_event = if platform::SUPPORTS_ADMIN_LOCK_SERVICE {
                "窗口已收起到系统托盘 · 后台监测继续".to_string()
            } else {
                "窗口已收起到顶部菜单栏 · 后台监测继续".to_string()
            };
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
            let (_, last_input) = self.input.peek_now_and_last_input();
            self.state.reset_idle(last_input);
            self.last_event = "会话已解锁 · 已恢复桌面监测".to_string();
            return;
        }

        if self.state.is_active() && self.input.take_wake_requested() {
            self.exit_blackout(window);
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
                    self.enter_blackout(event, window);
                } else {
                    self.state.mark_exited();
                }
            }
            Action::ExitBlackout => self.exit_blackout(window),
            Action::None => {}
        }

        if self.state.is_active() && self.last_black_refresh.elapsed() >= Duration::from_secs(1) {
            if display_layout() != self.display_layout {
                self.blackout = None;
                match Blackout::new() {
                    Ok(blackout) => {
                        self.output_report = blackout.report();
                        self.blackout = Some(blackout);
                        self.input.on_blackout_entered();
                        let (_, last_input) = self.input.peek_now_and_last_input();
                        self.state.mark_entered(last_input);
                        self.display_layout = display_layout();
                        self.last_event = "显示器布局变化 · 黑屏表面已重建".to_string();
                    }
                    Err(error) => {
                        self.last_event = format!("显示器变化后黑屏失败：{error}");
                        self.exit_blackout(window);
                    }
                }
            } else if let Some(blackout) = &self.blackout {
                if let Err(error) = blackout.refresh() {
                    self.last_event = error;
                    self.state.mark_exited();
                    self.exit_blackout(window);
                }
            }
            self.last_black_refresh = Instant::now();
        }
    }

    fn enter_blackout(&mut self, event: String, _window: &mut Window) {
        if self.blackout.is_some() {
            return;
        }
        match Blackout::new() {
            Ok(blackout) => {
                self.output_report = blackout.report();
                self.blackout = Some(blackout);
                self.input.on_blackout_entered();
                let (_, last_input) = self.input.peek_now_and_last_input();
                self.state.mark_entered(last_input);
                self.last_event = event;
                self.last_black_refresh = Instant::now();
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

    fn exit_blackout(&mut self, _window: &mut Window) {
        self.blackout = None;
        self.input.on_blackout_exited();
        let (_, last_input) = self.input.peek_now_and_last_input();
        self.state.reset_idle(last_input);
        self.last_black_refresh = Instant::now();
    }

    fn reveal_dashboard(&mut self, window: &mut Window) {
        if self.state.is_active() {
            self.blackout = None;
            self.input.on_blackout_exited();
            let (_, last_input) = self.input.peek_now_and_last_input();
            self.state.reset_idle(last_input);
            self.last_black_refresh = Instant::now();
        }
        platform::show_window(window);
    }

    fn set_timeout_seconds(&mut self, seconds: u32) {
        self.config.timeout_ms = seconds.saturating_mul(1_000);
        self.state.set_timeout_ms(self.config.timeout_ms);
        self.config.save();
        self.last_event = format!("无操作阈值已设为 {}", format_timeout_label(seconds));
    }

    fn set_automatic(&mut self, automatic: bool, cx: &App) {
        self.state.set_paused(!automatic);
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

    fn set_autostart(&mut self, enabled: bool) {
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

    fn upgrade_to_admin_mode(&mut self) {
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

    fn set_lock_service_enabled(&mut self, enabled: bool) {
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

    fn set_keep_display_on_lock(&mut self, enabled: bool) {
        self.config.keep_display_on_lock = enabled;
        self.config.save();
        self.last_event = if enabled {
            "锁屏保持显示信号已开启 · 将用 0 nit 替代交流锁屏熄屏".to_string()
        } else {
            "锁屏保持显示信号已关闭 · 将恢复原系统锁屏熄屏超时".to_string()
        };
    }

    fn is_full_admin_mode(&self) -> bool {
        platform::SUPPORTS_ADMIN_LOCK_SERVICE && self.elevated && self.config.admin_mode
    }

    fn status(&self) -> (&'static str, &'static str, String, BadgeColor, StatusTone, Hsla) {
        if self.state.is_active() {
            (
                "保护中",
                "0 nit 保护进行中",
                "00:00".to_string(),
                BadgeColor::Green,
                StatusTone::Success,
                rgb(ACCENT_EMERALD).into(),
            )
        } else if self.state.is_paused() {
            (
                "已暂停",
                "自动保护已暂停",
                "— —".to_string(),
                BadgeColor::Amber,
                StatusTone::Warning,
                rgb(ACCENT_AMBER).into(),
            )
        } else if self.suppression != Suppression::None {
            (
                "已暂缓",
                "已检测到活动抑制锁",
                "LOCK".to_string(),
                BadgeColor::Amber,
                StatusTone::Warning,
                rgb(ACCENT_AMBER).into(),
            )
        } else {
            let (now, last_input) = self.input.peek_now_and_last_input();
            (
                "监测中",
                "距离 0 nit 自动保护",
                format_countdown(self.state.remaining_ms(now, last_input)),
                BadgeColor::Green,
                StatusTone::Success,
                rgb(ACCENT_EMERALD).into(),
            )
        }
    }

    fn current_reason(&self) -> &'static str {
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

    fn power_chip_text(&self) -> (&'static str, bool) {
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

    fn capability_chip(
        &self,
        label: &'static str,
        enabled: bool,
        theme: &Theme,
    ) -> impl IntoElement {
        let accent: Hsla = rgb(ACCENT_EMERALD).into();
        let (icon, icon_color, text_color, bg_color, border_color) = if enabled {
            (
                LucideIcon::Check,
                accent,
                theme.foreground,
                accent.opacity(0.09),
                accent.opacity(0.24),
            )
        } else {
            (
                LucideIcon::Lock,
                theme.disabled_foreground,
                theme.muted_foreground,
                theme.surface_muted.opacity(0.65),
                theme.border,
            )
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(5.))
            .px(px(8.))
            .py(px(3.))
            .rounded_full()
            .bg(bg_color)
            .border_1()
            .border_color(border_color)
            .child(lucide_icon(icon).size(IconSize::Xs).color(icon_color))
            .child(div().text_size(px(11.5)).text_color(text_color).child(label))
    }

    fn render_hero_stage(
        &self,
        theme: &Theme,
        eyebrow: &'static str,
        countdown: String,
        accent: Hsla,
        progress: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_monitoring = !self.state.is_paused()
            && !self.state.is_active()
            && self.suppression == Suppression::None;
        let eyebrow_icon = if self.state.is_active() {
            LucideIcon::Moon
        } else if self.state.is_paused() {
            LucideIcon::Pause
        } else if self.suppression != Suppression::None {
            LucideIcon::Lock
        } else {
            LucideIcon::Sparkles
        };

        let corona_top: Hsla = if is_monitoring || self.state.is_active() {
            rgb(0x0d_1b_1b).into()
        } else {
            rgb(0x18_14_0d).into()
        };
        let obsidian_bottom: Hsla = rgb(0x09_0e_14).into();
        let (power_label, power_full) = self.power_chip_text();
        let hide_label = "后台隐藏";

        div()
            .w_full()
            .rounded(theme.radius_xl)
            .border_1()
            .border_color(accent.opacity(0.22))
            .bg(linear_gradient(
                145.,
                linear_color_stop(corona_top, 0.0),
                linear_color_stop(obsidian_bottom, 1.0),
            ))
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .px(px(22.))
                    .pt(px(18.))
                    .pb(px(16.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(20.))
                            .w_full()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(4.))
                                    .child(
                                        h_stack()
                                            .spacing(px(6.))
                                            .child(
                                                lucide_icon(eyebrow_icon)
                                                    .size(IconSize::Xs)
                                                    .color(accent),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(theme.muted_foreground)
                                                    .child(eyebrow),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(52.))
                                            .line_height(px(56.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .font_features(tabular_numerals())
                                            .text_color(accent)
                                            .child(countdown),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .line_height(px(18.))
                                            .text_color(theme.foreground.opacity(0.86))
                                            .child(self.current_reason()),
                                    )
                                    .child(
                                        h_stack().spacing(px(6.)).mt(px(2.)).child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(5.))
                                                .px(px(8.))
                                                .py(px(2.))
                                                .rounded_full()
                                                .bg(theme.surface_muted.opacity(0.85))
                                                .border_1()
                                                .border_color(theme.border)
                                                .child(
                                                    lucide_icon(if power_full {
                                                        LucideIcon::ShieldCheck
                                                    } else {
                                                        LucideIcon::Shield
                                                    })
                                                    .size(IconSize::Xs)
                                                    .color(if power_full {
                                                        rgb(ACCENT_EMERALD).into()
                                                    } else {
                                                        theme.muted_foreground
                                                    }),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.))
                                                        .text_color(theme.muted_foreground)
                                                        .child(power_label),
                                                ),
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .w(px(244.))
                                    .flex_shrink_0()
                                    .gap(px(8.))
                                    .child(
                                        button("black-now")
                                            .primary()
                                            .full_width(true)
                                            .size(ComponentSize::Lg)
                                            .label(match platform::GLOBAL_BLACKOUT_HOTKEY_LABEL {
                                                Some(hotkey) => format!("立即黑屏  {hotkey}"),
                                                None => "立即黑屏".to_string(),
                                            })
                                            .leading_icon(LucideIcon::Moon)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.enter_blackout(
                                                    "手动触发 · 立即进入 0 nit 保护".to_string(),
                                                    window,
                                                );
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        h_stack()
                                            .w_full()
                                            .spacing(px(8.))
                                            .child(
                                                div().flex_1().child(
                                                    button("pause-resume")
                                                        .secondary()
                                                        .full_width(true)
                                                        .size(ComponentSize::Sm)
                                                        .label(if self.state.is_paused() {
                                                            "继续"
                                                        } else {
                                                            "暂停"
                                                        })
                                                        .leading_icon(if self.state.is_paused() {
                                                            LucideIcon::Play
                                                        } else {
                                                            LucideIcon::Pause
                                                        })
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.set_automatic(
                                                                this.state.is_paused(),
                                                                cx,
                                                            );
                                                            cx.notify();
                                                        })),
                                                ),
                                            )
                                            .child(
                                                div().flex_1().child(
                                                    button("hide-to-tray")
                                                        .outline()
                                                        .full_width(true)
                                                        .size(ComponentSize::Sm)
                                                        .label(hide_label)
                                                        .leading_icon(LucideIcon::Minimize2)
                                                        .on_click(cx.listener(
                                                            |this, _, window, cx| {
                                                                platform::hide_window(window);
                                                                this.last_event = if platform::SUPPORTS_ADMIN_LOCK_SERVICE {
                                                                    "窗口已收起到系统托盘 · 后台监测继续".to_string()
                                                                } else {
                                                                    "窗口已收起到顶部菜单栏 · 后台监测继续".to_string()
                                                                };
                                                                cx.notify();
                                                            },
                                                        )),
                                                ),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        progress_bar(progress.clamp(0.0, 1.0) * 100.0)
                            .animated("countdown-progress")
                            .size(ComponentSize::Xs)
                            .color(accent),
                    ),
            )
    }

    fn render_mode_banner(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let emerald: Hsla = rgb(ACCENT_EMERALD).into();
        let amber: Hsla = rgb(ACCENT_AMBER).into();

        if !platform::SUPPORTS_ADMIN_LOCK_SERVICE {
            let hotkey = platform::GLOBAL_BLACKOUT_HOTKEY_LABEL.unwrap_or("⌃⌘W");
            return div()
                .w_full()
                .rounded(theme.radius_xl)
                .bg(theme.surface)
                .border_1()
                .border_color(emerald.opacity(0.24))
                .px(px(18.))
                .py(px(13.))
                .child(
                    v_stack()
                        .spacing(px(8.))
                        .child(
                            h_stack()
                                .w_full()
                                .justify_between()
                                .child(
                                    h_stack()
                                        .spacing(px(8.))
                                        .child(
                                            lucide_icon(LucideIcon::ShieldCheck)
                                                .size(IconSize::Sm)
                                                .color(emerald),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child("macOS 原生模式 · 零权限运行"),
                                        ),
                                )
                                .child(
                                    h_stack()
                                        .spacing(px(6.))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(theme.muted_foreground)
                                                .child("全局黑屏快捷键"),
                                        )
                                        .child(
                                            kbd(hotkey)
                                                .text_color(emerald)
                                                .border_color(emerald.opacity(0.35)),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(6.))
                                .child(self.capability_chip("Metal EDR 0 nit", true, theme))
                                .child(self.capability_chip("IOKit 视频防黑屏", true, theme))
                                .child(self.capability_chip("无需管理员／辅助功能权限", true, theme)),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(17.))
                                .text_color(theme.muted_foreground)
                                .child(format!(
                                    "macOS 禁止第三方窗口覆盖系统锁屏（⌃⌘Q）；离席时直接按 {hotkey} 即可进入 0 nit 黑屏，任意键鼠立即唤醒。"
                                )),
                        ),
                );
        }

        if self.is_full_admin_mode() {
            let service_ok = self.lock_service_status.is_active();
            return div()
                .w_full()
                .rounded(theme.radius_xl)
                .bg(theme.surface)
                .border_1()
                .border_color(emerald.opacity(0.24))
                .px(px(18.))
                .py(px(12.))
                .child(
                    h_stack()
                        .w_full()
                        .justify_between()
                        .spacing(px(14.))
                        .child(
                            v_stack()
                                .flex_1()
                                .min_w_0()
                                .spacing(px(4.))
                                .child(
                                    h_stack()
                                        .spacing(px(8.))
                                        .child(
                                            lucide_icon(LucideIcon::ShieldCheck)
                                                .size(IconSize::Sm)
                                                .color(emerald),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child("管理员完整模式（永久）"),
                                        )
                                        .child(
                                            badge(if service_ok {
                                                "锁屏服务运行中"
                                            } else {
                                                "锁屏服务未运行"
                                            })
                                            .color(if service_ok {
                                                BadgeColor::Green
                                            } else {
                                                BadgeColor::Amber
                                            })
                                            .pill(true)
                                            .dot(true),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.muted_foreground)
                                        .child(
                                            "桌面与 Win+L 锁屏 0 nit HDR 保护、窗口化视频防黑屏均已就绪，无残留标准进程。",
                                        ),
                                ),
                        )
                        .child(confirm_button(&self.downgrade_confirm)),
                );
        }

        let upgrade_label = if self.elevated {
            "启用永久管理员模式"
        } else {
            "升级到管理员模式"
        };
        div()
            .w_full()
            .rounded(theme.radius_xl)
            .bg(theme.surface)
            .border_1()
            .border_color(amber.opacity(0.26))
            .px(px(18.))
            .py(px(13.))
            .child(
                h_stack()
                    .w_full()
                    .justify_between()
                    .spacing(px(16.))
                    .child(
                        v_stack()
                            .flex_1()
                            .min_w_0()
                            .spacing(px(7.))
                            .child(
                                h_stack()
                                    .spacing(px(8.))
                                    .child(
                                        lucide_icon(LucideIcon::Shield)
                                            .size(IconSize::Sm)
                                            .color(amber),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child("标准模式 · 无需管理员权限"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(self.capability_chip("桌面 0 nit HDR", true, theme))
                                    .child(self.capability_chip("全屏防黑屏", true, theme))
                                    .child(self.capability_chip("Win+L 锁屏保护", false, theme))
                                    .child(self.capability_chip("窗口化视频防黑屏", false, theme)),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .line_height(px(17.))
                                    .text_color(theme.muted_foreground)
                                    .child(
                                        "通过一次 UAC 授权永久切换：自动安装锁屏服务、迁移开机自启并清理当前标准进程。",
                                    ),
                            ),
                    )
                    .child(
                        button("upgrade-admin")
                            .primary()
                            .size(ComponentSize::Md)
                            .label(upgrade_label)
                            .leading_icon(LucideIcon::ShieldCheck)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.upgrade_to_admin_mode();
                                cx.notify();
                            })),
                    ),
            )
    }

    fn render_preferences_card(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let selected_seconds = self.config.timeout_ms / 1_000;
        let mut timeout_options = vec![60u32, 180, 300, 600];
        if !timeout_options.contains(&selected_seconds) {
            timeout_options.push(selected_seconds);
            timeout_options.sort_unstable();
        }
        let selected_key: SharedString = selected_seconds.to_string().into();

        let timeout_picker = segmented_control("timeout-segmented", selected_key)
            .size(ComponentSize::Sm)
            .items(timeout_options.into_iter().map(|seconds| {
                SegmentedItem::new(seconds.to_string(), format_timeout_label(seconds))
            }))
            .on_change(cx.listener(|this, value: &SharedString, _, cx| {
                if let Ok(seconds) = value.parse::<u32>() {
                    this.set_timeout_seconds(seconds);
                    cx.notify();
                }
            }));

        let mut rows = v_stack()
            .spacing(px(0.))
            .divided()
            .child(
                setting_row("无操作阈值")
                    .py(px(10.))
                    .description(if platform::SUPPORTS_ADMIN_LOCK_SERVICE {
                        "无键鼠活动后自动进入 0 nit 保护（桌面与锁屏共用）"
                    } else {
                        "无键鼠活动后自动进入 Metal EDR 0 nit 保护"
                    })
                    .control(timeout_picker),
            )
            .child(
                setting_row("自动黑屏")
                    .py(px(10.))
                    .description(if platform::SUPPORTS_ADMIN_LOCK_SERVICE {
                        "关闭后暂停自动倒计时（含锁屏保护），但仍可随时手动黑屏"
                    } else {
                        "关闭后暂停自动倒计时，仍可随时按 ⌃⌘W 手动黑屏"
                    })
                    .control(
                        toggle("automatic-protection", !self.state.is_paused()).on_change(
                            cx.listener(|this, enabled, _, cx| {
                                this.set_automatic(*enabled, cx);
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(
                setting_row("开机自动启动")
                    .py(px(10.))
                    .description(if !platform::SUPPORTS_ADMIN_LOCK_SERVICE {
                        "登录后自动驻留顶部菜单栏（LaunchAgents，无需管理员）"
                    } else if self.elevated {
                        "登录后静默以管理员权限驻留托盘（无 UAC 弹窗）"
                    } else {
                        "登录后静默驻留系统托盘（无需管理员权限）"
                    })
                    .control(toggle("launch-at-login", self.autostart_enabled).on_change(
                        cx.listener(|this, enabled, _, cx| {
                            this.set_autostart(*enabled);
                            cx.notify();
                        }),
                    )),
            );

        if platform::SUPPORTS_ADMIN_LOCK_SERVICE && self.elevated {
            rows = rows
                .child(
                    setting_row("Win+L 锁屏保护服务")
                        .py(px(10.))
                        .description(self.lock_service_status.description())
                        .control(
                            toggle(
                                "lock-screen-protection",
                                self.lock_service_status.is_active(),
                            )
                            .on_change(cx.listener(|this, enabled, _, cx| {
                                this.set_lock_service_enabled(*enabled);
                                cx.notify();
                            })),
                        ),
                )
                .child(
                    setting_row("锁屏时保持显示信号")
                        .py(px(10.))
                        .description(
                            "将交流锁屏熄屏超时设为“从不”，用 0 nit 替代显示器休眠（关闭或卸载服务时自动恢复）",
                        )
                        .control(
                            toggle("keep-display-on-lock", self.config.keep_display_on_lock)
                                .on_change(cx.listener(|this, enabled, _, cx| {
                                    this.set_keep_display_on_lock(*enabled);
                                    cx.notify();
                                })),
                        ),
                );
        }

        div()
            .w_full()
            .rounded(theme.radius_xl)
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .child(
                div()
                    .w_full()
                    .px(px(18.))
                    .py(px(9.))
                    .bg(theme.surface_muted.opacity(0.45))
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        h_stack()
                            .spacing(px(7.))
                            .child(
                                lucide_icon(LucideIcon::SlidersHorizontal)
                                    .size(IconSize::Xs)
                                    .color(theme.primary),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted_foreground)
                                    .child("保护偏好"),
                            ),
                    ),
            )
            .child(rows)
    }

    fn render_output_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        h_stack()
            .w_full()
            .justify_between()
            .spacing(px(12.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .min_w_0()
                    .flex_1()
                    .px(px(12.))
                    .py(px(7.))
                    .rounded(theme.radius_lg)
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        lucide_icon(LucideIcon::Monitor)
                            .size(IconSize::Xs)
                            .color(theme.primary),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.muted_foreground)
                            .truncate()
                            .child(self.output_report.clone()),
                    ),
            )
            .child(
                button("exit")
                    .ghost()
                    .size(ComponentSize::Sm)
                    .label("退出 Nolux")
                    .leading_icon(LucideIcon::Power)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.quit_cleanly(cx);
                    })),
            )
    }
}

impl Render for Dashboard {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (status_label, eyebrow, countdown, badge_color, status_tone, accent) = self.status();
        let remaining_ms = {
            let (now, last_input) = self.input.peek_now_and_last_input();
            self.state.remaining_ms(now, last_input)
        };
        let progress = if self.state.is_active() {
            0.0
        } else {
            remaining_ms as f32 / self.state.timeout_ms().max(1) as f32
        };

        let (mode_badge_text, mode_badge_color) = if !platform::SUPPORTS_ADMIN_LOCK_SERVICE {
            ("macOS · ⌃⌘W", BadgeColor::Green)
        } else if self.is_full_admin_mode() {
            ("管理员模式", BadgeColor::Green)
        } else {
            ("标准模式", BadgeColor::Amber)
        };

        let is_monitoring = !self.state.is_paused()
            && !self.state.is_active()
            && self.suppression == Suppression::None;

        let display_count = self.display_layout.len().max(1);
        let title_bar = window_title_bar()
            .height(px(42.))
            .bg(theme.popover)
            .leading(
                h_stack()
                    .spacing(px(8.))
                    .child(
                        img(self.logo_image.clone())
                            .size(px(24.))
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child("Nolux"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.disabled_foreground)
                            .child("· 零光"),
                    ),
            )
            .trailing(
                h_stack()
                    .spacing(px(6.))
                    .child(
                        badge(mode_badge_text)
                            .color(mode_badge_color)
                            .pill(true),
                    )
                    .child(
                        badge(status_label)
                            .color(badge_color)
                            .pill(true)
                            .dot(true),
                    ),
            );

        let footer_hint = if let Some(hotkey) = platform::GLOBAL_BLACKOUT_HOTKEY_LABEL {
            key_hint(&[hotkey], "黑屏 · 任意键鼠唤醒").into_any_element()
        } else {
            h_stack()
                .spacing(px(5.))
                .child(
                    lucide_icon(LucideIcon::Mouse)
                        .size(IconSize::Xs)
                        .color(theme.disabled_foreground),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(theme.muted_foreground)
                        .child("关闭即驻留托盘 · 任意键鼠唤醒"),
                )
                .into_any_element()
        };

        let bottom_bar = status_bar()
            .height(px(30.))
            .bg(theme.popover)
            .left(
                status_indicator(status_tone)
                    .pulsing(is_monitoring)
                    .label(self.last_event.clone()),
            )
            .right(
                div()
                    .text_size(px(11.))
                    .text_color(theme.disabled_foreground)
                    .child(format!("{display_count} 块显示器")),
            )
            .right(footer_hint);

        div()
            .id("nolux-root")
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(platform::UI_FONT_FAMILY)
            .child(title_bar)
            .child(
                div()
                    .id("nolux-scroll-body")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .child(
                        container()
                            .max_width(MaxWidth::Custom(px(820.)))
                            .padding_x(px(22.))
                            .py(px(16.))
                            .child(
                                v_stack()
                                    .spacing(px(12.))
                                    .child(self.render_hero_stage(
                                        &theme,
                                        eyebrow,
                                        countdown,
                                        accent,
                                        progress,
                                        cx,
                                    ))
                                    .child(self.render_mode_banner(&theme, cx))
                                    .child(self.render_preferences_card(&theme, cx))
                                    .child(self.render_output_bar(&theme, cx)),
                            ),
                    ),
            )
            .child(bottom_bar)
    }
}

impl Drop for Dashboard {
    fn drop(&mut self) {
        self.blackout = None;
        self.instance_guard = None;
    }
}
