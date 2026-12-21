//! Status-bar notices.
//!
//! The dashboard records *what happened* as a [`Notice`] and renders it to text every frame,
//! so a language switch immediately re-translates the latest notice.

use super::labels::{for_platform, input_kind_text, suppression_text};
use crate::config::{MAX_TIMEOUT_SECONDS, MIN_TIMEOUT_SECONDS};
use crate::i18n::{self, fill};
use crate::platform::{self, LaunchNotice, PlatformError};
use crate::state::{InputKind, Suppression};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Notice {
    ReadyStandard,
    ReadyAdmin,
    ReadyMac,
    SmokeTest,
    Revealed,
    Restored,
    Hidden,
    BlackoutManual,
    BlackoutTray,
    BlackoutHotkey,
    BlackoutAuto { timeout_secs: u32 },
    HotkeyExit,
    Woke,
    Unlocked,
    Input(InputKind),
    Suppressed(Suppression),
    SuppressionCleared,
    DisplayAdded(usize),
    DisplayRemoved(usize),
    DisplayChanged(usize),
    BlackoutRebuilt(usize),
    BlackoutRebuilding(PlatformError),
    BlackoutDisplayFailed(PlatformError),
    BlackoutRetry,
    TimeoutSet(u32),
    TimeoutInvalid,
    TimeoutCancelled(u32),
    AutoResumed,
    AutoPaused,
    AutostartOn { elevated: bool },
    AutostartOff,
    AdminActive { autostart_migrated: bool },
    AdminHandoff,
    UacCancelled,
    LaunchElevationCancelled,
    LaunchElevationFailed(PlatformError),
    AlreadyStandard,
    Downgraded,
    DowngradeNeedsRestart(PlatformError),
    LockServiceStarted,
    LockServiceStopped,
    KeepDisplay(bool),
    LanguageChanged,
    Failed(PlatformError),
}

impl From<LaunchNotice> for Notice {
    fn from(notice: LaunchNotice) -> Self {
        match notice {
            LaunchNotice::Downgraded => Notice::Downgraded,
            LaunchNotice::ElevationCancelled => Notice::LaunchElevationCancelled,
            LaunchNotice::ElevationFailed(error) => Notice::LaunchElevationFailed(error),
            LaunchNotice::AdminModeActivated { autostart_migrated } => {
                Notice::AdminActive { autostart_migrated }
            }
        }
    }
}

impl Notice {
    pub fn text(&self) -> String {
        let t = i18n::t();
        let error = |error: &PlatformError| error.localized();
        match self {
            Notice::ReadyStandard => t.notice_ready_standard.into(),
            Notice::ReadyAdmin => t.notice_ready_admin.into(),
            Notice::ReadyMac => t.notice_ready_mac.into(),
            Notice::SmokeTest => t.notice_smoke_test.into(),
            Notice::Revealed => t.notice_revealed.into(),
            Notice::Restored => t.notice_restored.into(),
            Notice::Hidden => for_platform(t.notice_hidden_win, t.notice_hidden_mac).into(),
            Notice::BlackoutManual => t.notice_blackout_manual.into(),
            Notice::BlackoutTray => {
                for_platform(t.notice_blackout_tray_win, t.notice_blackout_tray_mac).into()
            }
            Notice::BlackoutHotkey => fill(
                t.notice_blackout_hotkey,
                &[("hotkey", &platform::GLOBAL_BLACKOUT_HOTKEY_LABEL.unwrap_or_default())],
            ),
            Notice::BlackoutAuto { timeout_secs } => fill(
                t.notice_blackout_auto,
                &[("duration", &i18n::duration(*timeout_secs))],
            ),
            Notice::HotkeyExit => t.notice_hotkey_exit.into(),
            Notice::Woke => t.notice_woke.into(),
            Notice::Unlocked => t.notice_unlocked.into(),
            Notice::Input(kind) => input_kind_text(*kind).into(),
            Notice::Suppressed(suppression) => suppression_text(*suppression)
                .unwrap_or(t.notice_suppression_cleared)
                .into(),
            Notice::SuppressionCleared => t.notice_suppression_cleared.into(),
            Notice::DisplayAdded(count) => {
                fill(t.notice_display_added, &[("displays", &i18n::displays(*count))])
            }
            Notice::DisplayRemoved(count) => {
                fill(t.notice_display_removed, &[("displays", &i18n::displays(*count))])
            }
            Notice::DisplayChanged(count) => {
                fill(t.notice_display_changed, &[("displays", &i18n::displays(*count))])
            }
            Notice::BlackoutRebuilt(count) => {
                fill(t.notice_blackout_rebuilt, &[("displays", &i18n::displays(*count))])
            }
            Notice::BlackoutRebuilding(e) => {
                fill(t.notice_blackout_rebuilding, &[("error", &error(e))])
            }
            Notice::BlackoutDisplayFailed(e) => {
                fill(t.notice_blackout_display_failed, &[("error", &error(e))])
            }
            Notice::BlackoutRetry => t.notice_blackout_retry.into(),
            Notice::TimeoutSet(secs) => {
                fill(t.notice_timeout_set, &[("duration", &i18n::duration(*secs))])
            }
            Notice::TimeoutInvalid => fill(
                t.notice_timeout_invalid,
                &[("min", &MIN_TIMEOUT_SECONDS), ("max", &MAX_TIMEOUT_SECONDS)],
            ),
            Notice::TimeoutCancelled(secs) => {
                fill(t.notice_timeout_cancelled, &[("duration", &i18n::duration(*secs))])
            }
            Notice::AutoResumed => t.notice_auto_resumed.into(),
            Notice::AutoPaused => {
                for_platform(t.notice_auto_paused_win, t.notice_auto_paused_mac).into()
            }
            Notice::AutostartOn { elevated } => match (platform::KIND, elevated) {
                (platform::PlatformKind::MacOs, _) => t.notice_autostart_on_mac.into(),
                (_, true) => t.notice_autostart_on_admin.into(),
                (_, false) => t.notice_autostart_on_standard.into(),
            },
            Notice::AutostartOff => t.notice_autostart_off.into(),
            Notice::AdminActive { autostart_migrated: true } => {
                t.notice_admin_active_migrated.into()
            }
            Notice::AdminActive { autostart_migrated: false } => t.notice_admin_active.into(),
            Notice::AdminHandoff => t.notice_admin_handoff.into(),
            Notice::UacCancelled => t.notice_uac_cancelled.into(),
            Notice::LaunchElevationCancelled => t.notice_launch_elevation_cancelled.into(),
            Notice::LaunchElevationFailed(e) => {
                fill(t.notice_launch_elevation_failed, &[("error", &error(e))])
            }
            Notice::AlreadyStandard => t.notice_already_standard.into(),
            Notice::Downgraded => t.notice_downgraded.into(),
            Notice::DowngradeNeedsRestart(e) => {
                fill(t.notice_downgrade_needs_restart, &[("error", &error(e))])
            }
            Notice::LockServiceStarted => t.notice_lock_service_started.into(),
            Notice::LockServiceStopped => t.notice_lock_service_stopped.into(),
            Notice::KeepDisplay(true) => t.notice_keep_display_on.into(),
            Notice::KeepDisplay(false) => t.notice_keep_display_off.into(),
            Notice::LanguageChanged => t.language_changed.into(),
            Notice::Failed(e) => error(e),
        }
    }
}
