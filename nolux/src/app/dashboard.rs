//! The dashboard model: lifecycle, the 100 ms control loop, and user actions.
//!
//! The model owns domain state and platform handles. It never stores rendered text: user-visible
//! outcomes are recorded as [`Notice`]s / [`OutputStatus`] and localized by the view.

use super::labels::{OutputStatus, Phase, StatusSummary};
use super::notice::Notice;
use super::theme::dashboard_theme;
use crate::config::{parse_timeout_seconds, Config, MAX_TIMEOUT_SECONDS, MIN_TIMEOUT_SECONDS};
use crate::i18n::{self, Locale};
use crate::platform::{
    self, autostart, display_layout, AutostartMode, Blackout, DowngradeResult, ErrorKind,
    InputMonitor, InstanceGuard, LaunchOptions, LockServiceStatus, PlatformKind, PlatformResult,
    SessionLockWatcher, SuppressionMonitor, TrayCommand, TrayController, UpgradeResult,
};
use crate::state::{format_countdown, Action, SaverState, Suppression};
use gpui::components::{
    ButtonVariant, ComponentSize, ConfirmButtonEvent, ConfirmButtonState, InputEvent, InputState,
    Theme,
};
use gpui::icons::LucideIcon;
use gpui::{prelude::*, App, Context, Entity, Image, ImageFormat, Subscription, Task, Window};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) const TIMEOUT_PRESETS: [u32; 4] = [60, 180, 300, 600];
const TICK_INTERVAL: Duration = Duration::from_millis(100);
const DISPLAY_POLL_INTERVAL: Duration = Duration::from_millis(500);
const BLACKOUT_REFRESH_INTERVAL: Duration = Duration::from_millis(500);
const SERVICE_POLL_INTERVAL: Duration = Duration::from_secs(3);
const BLACKOUT_RETRY_DELAY: Duration = Duration::from_secs(10);
/// DisplayPort / USB-C docks can briefly report zero outputs or reset DXGI during hot-plug;
/// rebuild attempts (one per refresh interval) before giving up on the blackout.
const MAX_BLACKOUT_REBUILD_ATTEMPTS: u8 = 6;
const SMOKE_TEST_DURATION: Duration = Duration::from_secs(6);

pub(super) struct Dashboard {
    // Domain state
    pub(super) state: SaverState,
    pub(super) config: Config,
    pub(super) suppression: Suppression,
    pub(super) elevated: bool,
    pub(super) autostart_enabled: bool,
    pub(super) lock_service_status: LockServiceStatus,
    pub(super) display_layout: Vec<(i32, i32, i32, i32)>,

    // What the UI reports
    pub(super) notice: Notice,
    pub(super) output: OutputStatus,

    // Platform handles
    pub(super) monitor: SuppressionMonitor,
    pub(super) input: InputMonitor,
    blackout: Option<Blackout>,
    tray: Option<TrayController>,
    instance_guard: Option<InstanceGuard>,
    session_watcher: SessionLockWatcher,

    // Control-loop bookkeeping
    was_locked: bool,
    last_unlock_seq: u64,
    last_service_poll: Instant,
    last_black_refresh: Instant,
    last_display_poll: Instant,
    blackout_rebuild_attempts: u8,
    next_black_attempt: Option<Instant>,
    smoke_started: Option<Instant>,

    // View state
    pub(super) logo_image: Arc<Image>,
    pub(super) timeout_input: Entity<InputState>,
    pub(super) downgrade_confirm: Entity<ConfirmButtonState>,
    pub(super) measured_body_height: Rc<Cell<Option<f32>>>,
    pub(super) applied_window_height: Option<f32>,
    pub(super) preview_eclipse: bool,
    pub(super) language_menu_open: bool,
    pub(super) dial_visual: Option<f32>,
    pub(super) dial_last_frame: Option<Instant>,
    pub(super) ui_epoch: Instant,

    pub(super) reveal_task: Option<Task<()>>,
    _tick_task: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Dashboard {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>, options: LaunchOptions) -> Self {
        let smoke_test = options.smoke_test;
        let config = Config::load();
        let t = i18n::t();

        let timeout_input = cx.new(|cx| {
            InputState::new(cx)
                .default_value((config.timeout_ms / 1_000).to_string())
                .placeholder(t.timeout_placeholder)
                .suffix(t.timeout_unit)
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
            ConfirmButtonState::new(t.downgrade_idle, t.downgrade_confirm, cx)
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

        let display_sub = cx.observe_window_display(window, |this, window, cx| {
            this.reconcile_display_layout(window, cx);
            cx.notify();
        });

        let elevated = platform::is_process_elevated();
        let mut state = SaverState::new(config.timeout_ms);
        state.set_paused(smoke_test || config.paused);
        let input = InputMonitor::new();
        let session_watcher = SessionLockWatcher::start();

        let mut notice = options.launch_notice.map(Notice::from).unwrap_or_else(|| {
            if smoke_test {
                Notice::SmokeTest
            } else if platform::KIND == PlatformKind::MacOs {
                Notice::ReadyMac
            } else if elevated {
                Notice::ReadyAdmin
            } else {
                Notice::ReadyStandard
            }
        });
        if let Some(warning) = input.startup_warning() {
            notice = Notice::Failed(warning);
        }
        let autostart_enabled = match autostart::refresh_if_enabled(config.admin_mode) {
            Ok(mode) => mode != AutostartMode::None,
            Err(error) => {
                notice = Notice::Failed(error);
                autostart::is_enabled()
            }
        };

        Self {
            was_locked: session_watcher.is_locked(),
            last_unlock_seq: session_watcher.unlock_seq(),
            lock_service_status: platform::query_lock_service_status(),
            state,
            suppression: Suppression::None,
            elevated,
            autostart_enabled,
            display_layout: display_layout(),
            notice,
            output: OutputStatus::Idle,
            monitor: SuppressionMonitor::new(),
            input,
            blackout: None,
            tray: None,
            instance_guard: options.instance_guard,
            session_watcher,
            last_service_poll: Instant::now(),
            last_black_refresh: Instant::now(),
            last_display_poll: Instant::now(),
            blackout_rebuild_attempts: 0,
            next_black_attempt: None,
            smoke_started: smoke_test.then(Instant::now),
            logo_image: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../assets/nolux.png").to_vec(),
            )),
            timeout_input,
            downgrade_confirm,
            measured_body_height: Rc::new(Cell::new(None)),
            applied_window_height: None,
            preview_eclipse: false,
            language_menu_open: false,
            dial_visual: None,
            dial_last_frame: None,
            ui_epoch: Instant::now(),
            reveal_task: None,
            _tick_task: Self::spawn_tick_loop(window, cx),
            _subscriptions: vec![timeout_sub, downgrade_sub, display_sub],
            config,
        }
    }

    pub(super) fn attach_tray(&mut self, tray: PlatformResult<TrayController>) {
        match tray {
            Ok(tray) => self.tray = Some(tray),
            Err(error) => self.notice = Notice::Failed(error),
        }
    }

    fn spawn_tick_loop(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor().timer(TICK_INTERVAL).await;
            let alive = this.update_in(cx, |this, window, cx| {
                if this.handle_external_requests(window, cx) {
                    this.tick(window, cx);
                }
                if this
                    .smoke_started
                    .is_some_and(|started| started.elapsed() >= SMOKE_TEST_DURATION)
                {
                    this.quit_cleanly(cx);
                } else {
                    cx.notify();
                }
            });
            if alive.is_err() {
                break;
            }
        })
    }

    /// Handles single-instance, tray and hotkey requests. Returns `false` if the app is quitting.
    fn handle_external_requests(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(guard) = &self.instance_guard {
            if guard.is_shutdown_requested() {
                self.quit_cleanly(cx);
                return false;
            }
            if guard.take_reveal_requested() {
                self.reveal_dashboard(window, cx);
                self.notice = Notice::Revealed;
            }
        }

        if let Some(command) = self.tray.as_ref().and_then(TrayController::take_command) {
            match command {
                TrayCommand::Show => {
                    self.reveal_dashboard(window, cx);
                    self.notice = Notice::Restored;
                }
                TrayCommand::BlackNow => self.enter_blackout(Notice::BlackoutTray),
                TrayCommand::TogglePause => self.set_automatic(self.state.is_paused(), cx),
                TrayCommand::Quit => {
                    self.quit_cleanly(cx);
                    return false;
                }
            }
        }

        if self.input.take_blackout_hotkey() {
            if self.state.is_active() {
                self.exit_blackout();
                self.notice = Notice::HotkeyExit;
            } else {
                self.enter_blackout(Notice::BlackoutHotkey);
            }
        }
        true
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
        self.language_menu_open = false;
        platform::hide_window(window);
        self.notice = Notice::Hidden;
    }

    fn reveal_dashboard(&mut self, window: &mut Window, cx: &App) {
        if self.state.is_active() {
            self.exit_blackout();
        }
        self.sync_auto_height(window, cx);
        platform::show_window(window);
    }

    // ---------------------------------------------------------------------------------------
    // Control loop
    // ---------------------------------------------------------------------------------------

    fn tick(&mut self, window: &mut Window, cx: &App) {
        self.sync_auto_height(window, cx);
        if self.last_display_poll.elapsed() >= DISPLAY_POLL_INTERVAL {
            self.reconcile_display_layout(window, cx);
        }
        if !self.state.is_active()
            && platform::is_window_minimized(window)
            && platform::is_window_visible(window)
        {
            self.hide_to_tray(window);
        }
        if platform::SUPPORTS_ADMIN_LOCK_SERVICE
            && self.last_service_poll.elapsed() >= SERVICE_POLL_INTERVAL
        {
            self.refresh_lock_service_status();
        }

        let is_locked = self.session_watcher.is_locked();
        let unlock_seq = self.session_watcher.unlock_seq();
        self.monitor
            .set_polling_paused(is_locked || self.state.is_active() || self.state.is_paused());

        if is_locked {
            // The OS lock screen (and, on Windows, the lock-screen worker) owns the displays.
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
            self.restart_countdown();
            self.notice = Notice::Unlocked;
            return;
        }

        if self.state.is_active() && self.input.take_wake_requested() {
            self.exit_blackout();
            self.notice = Notice::Woke;
            return;
        }

        let (now, last_input, input_kind) = self.input.snapshot();
        if !self.state.is_active() {
            self.update_suppression();
        }

        let (action, input) = self.state.tick(now, last_input, self.suppression, input_kind);
        if let Some(kind) = input {
            self.notice = Notice::Input(kind);
        }
        match action {
            Action::EnterBlackout => {
                let retry_ready = self
                    .next_black_attempt
                    .is_none_or(|retry| Instant::now() >= retry);
                if retry_ready {
                    let timeout_secs = self.state.timeout_ms() / 1_000;
                    self.enter_blackout(Notice::BlackoutAuto { timeout_secs });
                } else {
                    self.state.mark_exited();
                }
            }
            Action::ExitBlackout => self.exit_blackout(),
            Action::None => {}
        }

        if self.state.is_active() {
            if self.last_black_refresh.elapsed() >= BLACKOUT_REFRESH_INTERVAL {
                self.refresh_blackout();
                self.last_black_refresh = Instant::now();
            } else if let Some(blackout) = &mut self.blackout {
                blackout.ensure_topmost();
            }
        }
    }

    fn update_suppression(&mut self) {
        let current = self.monitor.query();
        if current == self.suppression {
            return;
        }
        if current != Suppression::None {
            self.notice = Notice::Suppressed(current);
        } else if self.suppression != Suppression::None {
            self.notice = Notice::SuppressionCleared;
        }
        self.suppression = current;
    }

    fn refresh_lock_service_status(&mut self) {
        self.lock_service_status = platform::query_lock_service_status();
        self.last_service_poll = Instant::now();
    }

    /// Restarts the idle countdown from "now" (unless the screen is currently blacked out).
    fn restart_countdown(&mut self) {
        let (now, last_input) = self.input.peek_now_and_last_input();
        self.state.reset_idle(now, last_input);
    }

    // ---------------------------------------------------------------------------------------
    // Blackout lifecycle
    // ---------------------------------------------------------------------------------------

    pub(super) fn enter_blackout(&mut self, reason: Notice) {
        self.language_menu_open = false;
        if self.blackout.is_some() {
            return;
        }
        match Blackout::new() {
            Ok(blackout) => {
                self.adopt_blackout(blackout);
                self.notice = reason;
                self.last_display_poll = Instant::now();
                self.next_black_attempt = None;
            }
            Err(error) => {
                self.state.mark_exited();
                self.output = OutputStatus::Failed(error);
                self.notice = Notice::BlackoutRetry;
                self.next_black_attempt = Some(Instant::now() + BLACKOUT_RETRY_DELAY);
            }
        }
    }

    fn adopt_blackout(&mut self, blackout: Blackout) {
        self.output = OutputStatus::Active(blackout.report());
        self.blackout = Some(blackout);
        self.input.on_blackout_entered();
        let (now, last_input) = self.input.peek_now_and_last_input();
        self.state.mark_entered(now, last_input);
        self.display_layout = display_layout();
        self.blackout_rebuild_attempts = 0;
        self.last_black_refresh = Instant::now();
    }

    fn exit_blackout(&mut self) {
        self.blackout = None;
        self.blackout_rebuild_attempts = 0;
        self.input.on_blackout_exited();
        self.restart_countdown();
        self.last_black_refresh = Instant::now();
    }

    fn refresh_blackout(&mut self) {
        let Some(blackout) = &mut self.blackout else {
            self.rebuild_blackout();
            return;
        };
        match blackout.refresh() {
            Ok(()) => self.blackout_rebuild_attempts = 0,
            Err(error) if error.kind == ErrorKind::BlackoutPresent => self.rebuild_blackout(),
            Err(error) => {
                self.notice = Notice::Failed(error);
                self.exit_blackout();
            }
        }
    }

    fn rebuild_blackout(&mut self) {
        match Blackout::rebuild(self.blackout.take()) {
            Ok(blackout) => {
                self.adopt_blackout(blackout);
                self.notice = Notice::BlackoutRebuilt(self.display_layout.len().max(1));
            }
            Err(error) => {
                self.blackout_rebuild_attempts = self.blackout_rebuild_attempts.saturating_add(1);
                if self.blackout_rebuild_attempts < MAX_BLACKOUT_REBUILD_ATTEMPTS {
                    self.notice = Notice::BlackoutRebuilding(error);
                } else {
                    self.notice = Notice::BlackoutDisplayFailed(error);
                    self.exit_blackout();
                }
            }
        }
    }

    fn reconcile_display_layout(&mut self, window: &mut Window, cx: &App) {
        self.last_display_poll = Instant::now();
        let new_layout = display_layout();
        if new_layout == self.display_layout {
            return;
        }
        let previous_count = self.display_layout.len();
        let count = new_layout.len();
        self.display_layout = new_layout;

        // The work area may have changed; re-fit the window.
        self.invalidate_window_height();
        self.sync_auto_height(window, cx);

        if self.state.is_active() {
            self.rebuild_blackout();
        } else {
            self.output = OutputStatus::Idle;
            let shown = count.max(1);
            self.notice = match count.cmp(&previous_count) {
                std::cmp::Ordering::Greater => Notice::DisplayAdded(shown),
                std::cmp::Ordering::Less => Notice::DisplayRemoved(shown),
                std::cmp::Ordering::Equal => Notice::DisplayChanged(shown),
            };
        }
    }

    // ---------------------------------------------------------------------------------------
    // Idle threshold editing
    // ---------------------------------------------------------------------------------------

    pub(super) fn timeout_seconds(&self) -> u32 {
        self.config.timeout_ms / 1_000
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
                self.timeout_input
                    .update(cx, |input, cx| input.set_invalid(invalid, cx));
            }
            InputEvent::Submit(_) => self.commit_timeout_input(true, window, cx),
            InputEvent::Blur => self.commit_timeout_input(false, window, cx),
            InputEvent::Focus | InputEvent::AcceptSuggestion(_) | InputEvent::CommittedChange(_) => {
            }
        }
        cx.notify();
    }

    /// Applies the typed value. Invalid input stays in the field (marked invalid) only on an
    /// explicit submit; blur or an empty submit reverts to the saved value.
    pub(super) fn commit_timeout_input(
        &mut self,
        explicit_submit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.timeout_seconds();
        let raw = self.timeout_input.read(cx).value().trim().to_string();

        if let Some(seconds) = parse_timeout_seconds(&raw) {
            if seconds == current {
                self.sync_timeout_input(current, cx);
            } else {
                self.set_timeout_seconds(seconds, cx);
            }
        } else if raw.is_empty() || !explicit_submit {
            self.sync_timeout_input(current, cx);
        } else {
            self.timeout_input
                .update(cx, |input, cx| input.set_invalid(true, cx));
            if !self.state.is_active() {
                // The keystrokes just typed must not count against the user's countdown.
                self.restart_countdown();
            }
            self.notice = Notice::TimeoutInvalid;
            return;
        }
        if explicit_submit {
            window.blur(cx);
        }
    }

    pub(super) fn cancel_timeout_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.timeout_seconds();
        self.sync_timeout_input(current, cx);
        if !self.state.is_active() {
            self.restart_countdown();
        }
        self.notice = Notice::TimeoutCancelled(current);
        window.blur(cx);
    }

    fn sync_timeout_input(&self, seconds: u32, cx: &mut Context<Self>) {
        let formatted = seconds.to_string();
        self.timeout_input.update(cx, |input, cx| {
            if input.value() != formatted {
                input.set_value_silent(formatted, cx);
            }
            input.set_invalid(false, cx);
        });
    }

    /// A valid typed value that differs from the saved one (shows the apply button).
    pub(super) fn timeout_input_pending_value(&self, cx: &App) -> Option<u32> {
        let parsed = parse_timeout_seconds(self.timeout_input.read(cx).value())?;
        (parsed != self.timeout_seconds()).then_some(parsed)
    }

    pub(super) fn set_timeout_seconds(&mut self, seconds: u32, cx: &mut Context<Self>) {
        let seconds = seconds.clamp(MIN_TIMEOUT_SECONDS, MAX_TIMEOUT_SECONDS);
        self.config.timeout_ms = seconds.saturating_mul(1_000);
        self.config.save();
        self.state.set_timeout_ms(self.config.timeout_ms);
        if !self.state.is_active() {
            self.restart_countdown();
        }
        self.sync_timeout_input(seconds, cx);
        self.notice = Notice::TimeoutSet(seconds);
    }

    // ---------------------------------------------------------------------------------------
    // Preferences
    // ---------------------------------------------------------------------------------------

    pub(super) fn set_automatic(&mut self, automatic: bool, cx: &App) {
        self.state.set_paused(!automatic);
        if automatic {
            self.restart_countdown();
        }
        self.config.paused = !automatic;
        self.config.save();
        if let Some(tray) = &self.tray {
            tray.sync_state(!automatic, cx);
        }
        self.notice = if automatic {
            Notice::AutoResumed
        } else {
            Notice::AutoPaused
        };
    }

    pub(super) fn set_autostart(&mut self, enabled: bool) {
        self.notice = match autostart::set_enabled(enabled) {
            Ok(()) => {
                self.autostart_enabled = enabled;
                if enabled {
                    Notice::AutostartOn {
                        elevated: self.elevated,
                    }
                } else {
                    Notice::AutostartOff
                }
            }
            Err(error) => Notice::Failed(error),
        };
    }

    pub(super) fn set_lock_service_enabled(&mut self, enabled: bool) {
        let result = platform::set_lock_service_enabled(enabled);
        self.refresh_lock_service_status();
        self.notice = match result {
            Ok(()) if enabled => Notice::LockServiceStarted,
            Ok(()) => Notice::LockServiceStopped,
            Err(error) => Notice::Failed(error),
        };
    }

    pub(super) fn set_keep_display_on_lock(&mut self, enabled: bool) {
        self.config.keep_display_on_lock = enabled;
        self.config.save();
        self.notice = Notice::KeepDisplay(enabled);
    }

    /// Switches the UI language everywhere: dashboard, fonts, native window title, tray menu.
    pub(super) fn set_language(&mut self, locale: Locale, window: &mut Window, cx: &mut Context<Self>) {
        self.language_menu_open = false;
        if locale == i18n::locale() {
            return;
        }
        self.config.language = locale;
        self.config.save();
        i18n::set_locale(locale);
        let t = i18n::t();

        Theme::set_global(dashboard_theme(locale), cx);
        window.set_window_title(t.app_title);
        if let Some(tray) = &self.tray {
            tray.refresh_locale(self.state.is_paused(), cx);
        }
        self.timeout_input.update(cx, |input, cx| {
            input.set_placeholder(t.timeout_placeholder, cx);
            input.set_suffix(Some(t.timeout_unit.into()), cx);
        });
        self.downgrade_confirm.update(cx, |button, cx| {
            button.set_labels(t.downgrade_idle, t.downgrade_confirm, cx);
        });
        self.notice = Notice::LanguageChanged;
        window.refresh();
    }

    // ---------------------------------------------------------------------------------------
    // Privilege mode
    // ---------------------------------------------------------------------------------------

    pub(super) fn is_full_admin_mode(&self) -> bool {
        platform::SUPPORTS_ADMIN_LOCK_SERVICE && self.elevated && self.config.admin_mode
    }

    pub(super) fn upgrade_to_admin_mode(&mut self) {
        self.notice = match platform::upgrade_to_admin(&mut self.config) {
            UpgradeResult::CompletedInline { autostart_enabled } => {
                self.autostart_enabled = autostart_enabled;
                self.refresh_lock_service_status();
                Notice::AdminActive {
                    autostart_migrated: autostart_enabled,
                }
            }
            UpgradeResult::HandoffStarted => Notice::AdminHandoff,
            UpgradeResult::Cancelled => Notice::UacCancelled,
            UpgradeResult::Failed(error) => {
                self.refresh_lock_service_status();
                Notice::Failed(error)
            }
        };
    }

    fn downgrade_to_standard_mode(&mut self, cx: &mut Context<Self>) {
        if !self.elevated {
            self.config.admin_mode = false;
            self.config.save();
            self.notice = Notice::AlreadyStandard;
            return;
        }
        self.blackout = None;
        match platform::downgrade_to_standard(&mut self.config, &mut self.instance_guard) {
            DowngradeResult::Relaunched => self.quit_cleanly(cx),
            DowngradeResult::RevertedNeedsManualRestart(error) => {
                self.refresh_lock_service_status();
                self.notice = Notice::DowngradeNeedsRestart(error);
            }
            DowngradeResult::Failed(error) => self.notice = Notice::Failed(error),
        }
    }

    // ---------------------------------------------------------------------------------------
    // Derived state for the view
    // ---------------------------------------------------------------------------------------

    pub(super) fn is_monitoring(&self) -> bool {
        !self.state.is_paused() && !self.state.is_active() && self.suppression == Suppression::None
    }

    pub(super) fn remaining_ms(&self) -> u32 {
        let (now, last_input) = self.input.peek_now_and_last_input();
        self.state.remaining_ms(now, last_input)
    }

    pub(super) fn status(&self) -> StatusSummary {
        if self.state.is_active() {
            StatusSummary::new(Phase::Protecting, format_countdown(0))
        } else if self.state.is_paused() {
            // Frozen at the full threshold: resuming restarts the countdown from here.
            StatusSummary::new(Phase::Paused, format_countdown(self.state.timeout_ms()))
        } else if self.suppression != Suppression::None {
            StatusSummary::new(Phase::OnHold, "LOCK".to_string())
        } else {
            StatusSummary::new(Phase::Monitoring, format_countdown(self.remaining_ms()))
        }
    }
}

impl Drop for Dashboard {
    fn drop(&mut self) {
        self.blackout = None;
        self.instance_guard = None;
    }
}
