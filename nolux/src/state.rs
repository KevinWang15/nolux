//! Pure timing and suppression state machine, shared across Windows and macOS.

pub const DEFAULT_TIMEOUT_MS: u32 = 180_000;
/// Grace period after entering blackout during which accidental mouse/keyboard
/// activity is absorbed without waking the screen.
pub const BLACKOUT_WAKE_GRACE_MS: u32 = 500;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputKind {
    Unknown,
    MouseMove,
    MouseButton,
    Keyboard,
}

impl InputKind {
    pub fn reason(self) -> &'static str {
        match self {
            Self::MouseMove => "鼠标移动：倒计时已重置",
            Self::MouseButton => "鼠标按键／滚轮：倒计时已重置",
            Self::Keyboard => "键盘活动：倒计时已重置",
            Self::Unknown => "检测到输入活动：倒计时已重置",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Suppression {
    None,
    FullScreen,
    DirectXFullScreen,
    Presentation,
    DisplayPowerRequest,
}

impl Suppression {
    pub fn reason(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::FullScreen => Some("全屏应用正在运行：屏幕保护已暂缓"),
            Self::DirectXFullScreen => Some("全屏 DirectX 游戏／视频：屏幕保护已暂缓"),
            Self::Presentation => Some("Windows 演示模式已开启：屏幕保护已暂缓"),
            Self::DisplayPowerRequest => {
                Some("应用持有显示唤醒锁（常见于视频播放）：屏幕保护已暂缓")
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    None,
    EnterBlackout,
    ExitBlackout,
}

#[derive(Debug)]
pub struct SaverState {
    timeout_ms: u32,
    paused: bool,
    active: bool,
    initialized: bool,
    previous_last_input: u32,
    baseline_tick: u32,
    entered_tick: u32,
}

impl SaverState {
    pub fn new(timeout_ms: u32) -> Self {
        Self {
            timeout_ms: timeout_ms.max(1_000),
            paused: false,
            active: false,
            initialized: false,
            previous_last_input: 0,
            baseline_tick: 0,
            entered_tick: 0,
        }
    }

    pub fn timeout_ms(&self) -> u32 {
        self.timeout_ms
    }

    pub fn set_timeout_ms(&mut self, timeout_ms: u32) {
        self.timeout_ms = timeout_ms.max(1_000);
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Call after the blackout surfaces have actually been created so the
    /// post-entry wake grace window starts once the screen is black.
    pub fn mark_entered(&mut self, current_now: u32, current_last_input: u32) {
        self.active = true;
        self.previous_last_input = current_last_input;
        self.entered_tick = current_now;
        self.initialized = true;
    }

    pub fn mark_exited(&mut self) {
        self.active = false;
    }

    pub fn reset_idle(&mut self, current_now: u32, current_last_input: u32) {
        self.active = false;
        self.previous_last_input = current_last_input;
        self.baseline_tick = current_now;
        self.initialized = true;
    }

    fn effective_idle_ms(&self, now: u32, last_input: u32) -> u32 {
        let from_input = now.wrapping_sub(last_input);
        if self.initialized {
            from_input.min(now.wrapping_sub(self.baseline_tick))
        } else {
            0
        }
    }

    /// `now` and `last_input` are wrapping millisecond timestamps.
    pub fn tick(
        &mut self,
        now: u32,
        last_input: u32,
        suppression: Suppression,
        input_kind: InputKind,
    ) -> (Action, Option<&'static str>) {
        if !self.initialized {
            self.initialized = true;
            self.previous_last_input = last_input;
            self.baseline_tick = now;
            return (Action::None, None);
        }

        let input_changed = last_input != self.previous_last_input;
        self.previous_last_input = last_input;

        if input_changed {
            self.baseline_tick = last_input;
            if self.active {
                if now.wrapping_sub(self.entered_tick) < BLACKOUT_WAKE_GRACE_MS {
                    return (Action::None, None);
                }
                self.active = false;
                return (Action::ExitBlackout, Some(input_kind.reason()));
            }
            return (Action::None, Some(input_kind.reason()));
        }

        if self.active {
            return (Action::None, None);
        }

        let idle_ms = self.effective_idle_ms(now, last_input);
        if !self.paused && suppression == Suppression::None && idle_ms >= self.timeout_ms {
            self.active = true;
            self.entered_tick = now;
            return (Action::EnterBlackout, None);
        }
        (Action::None, None)
    }

    pub fn remaining_ms(&self, now: u32, last_input: u32) -> u32 {
        self.timeout_ms
            .saturating_sub(self.effective_idle_ms(now, last_input))
            .min(self.timeout_ms)
    }
}

pub fn format_countdown(remaining_ms: u32) -> String {
    // Round up so a newly reset three-minute timer displays 03:00, not 02:59.
    let total_seconds = remaining_ms.saturating_add(999) / 1_000;
    if total_seconds >= 3_600 {
        format!(
            "{:02}:{:02}:{:02}",
            total_seconds / 3_600,
            (total_seconds % 3_600) / 60,
            total_seconds % 60,
        )
    } else {
        format!("{:02}:{:02}", total_seconds / 60, total_seconds % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdown_rounds_up_and_formats() {
        assert_eq!(format_countdown(180_000), "03:00");
        assert_eq!(format_countdown(179_001), "03:00");
        assert_eq!(format_countdown(179_000), "02:59");
        assert_eq!(format_countdown(0), "00:00");
        assert_eq!(format_countdown(3_600_000), "01:00:00");
        assert_eq!(format_countdown(3_665_000), "01:01:05");
    }

    #[test]
    fn enters_after_three_minutes_without_input() {
        let mut s = SaverState::new(180_000);
        s.tick(1_000, 1_000, Suppression::None, InputKind::Unknown);
        let (action, _) = s.tick(181_000, 1_000, Suppression::None, InputKind::Unknown);
        assert_eq!(action, Action::EnterBlackout);
        assert!(s.is_active());
    }

    #[test]
    fn new_mouse_input_resets_before_timeout() {
        let mut s = SaverState::new(180_000);
        s.tick(1_000, 1_000, Suppression::None, InputKind::Unknown);
        let (_, reason) = s.tick(170_000, 169_900, Suppression::None, InputKind::MouseMove);
        assert_eq!(reason, Some("鼠标移动：倒计时已重置"));
        let (action, _) = s.tick(170_100, 169_900, Suppression::None, InputKind::Unknown);
        assert_eq!(action, Action::None);
        assert_eq!(s.remaining_ms(170_100, 169_900), 179_800);
    }

    #[test]
    fn input_exits_blackout_after_grace_and_resets() {
        let mut s = SaverState::new(1_000);
        s.tick(0, 0, Suppression::None, InputKind::Unknown);
        assert_eq!(
            s.tick(1_001, 0, Suppression::None, InputKind::Unknown).0,
            Action::EnterBlackout
        );
        // Accidental mouse movement 200ms after blackout is absorbed during the 0.5s grace window.
        assert_eq!(
            s.tick(1_200, 1_180, Suppression::None, InputKind::MouseMove).0,
            Action::None
        );
        assert!(s.is_active());
        // Still inside grace window at +499ms.
        assert_eq!(
            s.tick(1_500, 1_490, Suppression::None, InputKind::MouseMove).0,
            Action::None
        );
        assert!(s.is_active());
        // Once grace expires without NEW activity, earlier absorbed jitter must NOT trigger exit.
        assert_eq!(
            s.tick(1_501, 1_490, Suppression::None, InputKind::Unknown).0,
            Action::None
        );
        assert!(s.is_active());
        // Fresh input at or after +500ms exits cleanly.
        let (action, reason) = s.tick(1_550, 1_520, Suppression::None, InputKind::Keyboard);
        assert_eq!(action, Action::ExitBlackout);
        assert_eq!(reason, Some("键盘活动：倒计时已重置"));
        assert!(!s.is_active());
    }

    #[test]
    fn post_blackout_grace_handles_u32_wraparound() {
        let mut s = SaverState::new(1_000);
        let enter_now = u32::MAX - 200;
        s.mark_entered(enter_now, enter_now);
        // 300ms later (wrapped past u32::MAX): still inside 500ms grace.
        let during = enter_now.wrapping_add(300);
        assert_eq!(
            s.tick(during, during, Suppression::None, InputKind::MouseMove).0,
            Action::None
        );
        assert!(s.is_active());
        // 500ms later: fresh input exits cleanly.
        let after = enter_now.wrapping_add(BLACKOUT_WAKE_GRACE_MS);
        assert_eq!(
            s.tick(after, after, Suppression::None, InputKind::MouseMove).0,
            Action::ExitBlackout
        );
        assert!(!s.is_active());
    }

    #[test]
    fn fullscreen_and_power_request_suppress_entry() {
        for lock in [
            Suppression::FullScreen,
            Suppression::DirectXFullScreen,
            Suppression::Presentation,
            Suppression::DisplayPowerRequest,
        ] {
            let mut s = SaverState::new(1_000);
            s.tick(0, 0, Suppression::None, InputKind::Unknown);
            assert_eq!(s.tick(5_000, 0, lock, InputKind::Unknown).0, Action::None);
        }
    }

    #[test]
    fn pause_suppresses_entry() {
        let mut s = SaverState::new(1_000);
        s.set_paused(true);
        s.tick(0, 0, Suppression::None, InputKind::Unknown);
        assert_eq!(
            s.tick(100_000, 0, Suppression::None, InputKind::Unknown).0,
            Action::None
        );
    }

    #[test]
    fn tick_count_wraparound_is_safe() {
        let mut s = SaverState::new(180_000);
        s.tick(
            u32::MAX - 500,
            u32::MAX - 500,
            Suppression::None,
            InputKind::Unknown,
        );
        let now = 179_000; // 179.5 seconds later after u32 wraps.
        let (action, _) = s.tick(now, u32::MAX - 500, Suppression::None, InputKind::Unknown);
        assert_eq!(action, Action::None);
        assert!(s.remaining_ms(now, u32::MAX - 500) <= 1_000);
    }

    #[test]
    fn reset_idle_clears_active_and_rebaselines_last_input() {
        let mut s = SaverState::new(10_000);
        s.tick(0, 0, Suppression::None, InputKind::Unknown);
        assert_eq!(
            s.tick(10_000, 0, Suppression::None, InputKind::Unknown).0,
            Action::EnterBlackout
        );
        s.reset_idle(50_000, 0);
        assert!(!s.is_active());
        assert_eq!(
            s.tick(55_000, 0, Suppression::None, InputKind::Unknown).0,
            Action::None
        );
        assert_eq!(
            s.tick(60_000, 0, Suppression::None, InputKind::Unknown).0,
            Action::EnterBlackout
        );
    }

    #[test]
    fn stale_prelaunch_idle_does_not_immediately_blackout_on_startup() {
        let mut s = SaverState::new(180_000);
        // Boot uptime is 300s, GetLastInputInfo dwTime is still 0 (no input yet).
        assert_eq!(
            s.tick(300_000, 0, Suppression::None, InputKind::Unknown).0,
            Action::None
        );
        assert_eq!(
            s.tick(300_100, 0, Suppression::None, InputKind::Unknown).0,
            Action::None
        );
        assert!(s.remaining_ms(300_100, 0) >= 179_800);
        // Enters cleanly 180s after startup if still no input.
        assert_eq!(
            s.tick(480_000, 0, Suppression::None, InputKind::Unknown).0,
            Action::EnterBlackout
        );
    }
}
