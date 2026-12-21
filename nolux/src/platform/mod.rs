//! Platform abstraction.
//!
//! Each OS backend (`windows`, `macos`) exposes the same set of items (re-exported below), so the
//! application layer is written once against this module. Shared, OS-independent types live here.
//! Backends never produce user-facing text: failures are [`PlatformError`]s and status values
//! are plain enums, localized by the presentation layer.

mod error;

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "windows")]
pub mod windows;

pub use error::{current_exe, ErrorKind, PlatformError, PlatformResult};

#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(target_os = "windows")]
pub use windows::*;

/// Which OS family the running backend targets, for presentation choices
/// (e.g. "system tray" vs "menu bar") that are not capabilities.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlatformKind {
    Windows,
    MacOs,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AutostartMode {
    None,
    UserRun,
    ElevatedTask,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PowerQueryStatus {
    Unknown,
    Available,
    NeedsAdministrator,
    Unavailable,
}

impl PowerQueryStatus {
    pub const fn to_u8(self) -> u8 {
        match self {
            Self::Unknown => 0,
            Self::Available => 1,
            Self::NeedsAdministrator => 2,
            Self::Unavailable => 3,
        }
    }

    pub const fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Available,
            2 => Self::NeedsAdministrator,
            3 => Self::Unavailable,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LockServiceStatus {
    NotInstalled,
    Running,
    Stopped,
    NeedsPathUpdate,
    QueryFailed(PlatformError),
}

impl LockServiceStatus {
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Running)
    }
}

/// What the blackout surfaces achieved, per display.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OutputReport {
    pub displays: usize,
    /// Displays driven in a true HDR / EDR color space (HDR10 PQ on Windows, Metal EDR on macOS).
    pub hdr: usize,
    /// Displays whose hardware backlight was switched off (macOS built-in panels).
    pub backlight_off: usize,
    /// Displays that are both HDR / EDR and backlight-off.
    pub hdr_and_backlight_off: usize,
}

impl std::fmt::Display for OutputReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} display(s), {} HDR/EDR, {} backlight-off",
            self.displays, self.hdr, self.backlight_off
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrayCommand {
    Show,
    BlackNow,
    TogglePause,
    Quit,
}

pub enum UpgradeResult {
    /// Already elevated; finalized permanent admin mode in place.
    CompletedInline { autostart_enabled: bool },
    /// Spawned elevated replacement process; wait for shutdown handoff.
    HandoffStarted,
    /// User cancelled UAC; remain in standard mode.
    Cancelled,
    /// Upgrade failed before switching.
    Failed(PlatformError),
}

pub enum DowngradeResult {
    /// Cleanly relaunched standard-user process; caller should quit.
    Relaunched,
    /// Service removed and config reverted, but relaunch failed.
    RevertedNeedsManualRestart(PlatformError),
    /// Downgrade aborted before switching.
    Failed(PlatformError),
}

/// Something the launcher wants the dashboard to announce on startup.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LaunchNotice {
    Downgraded,
    ElevationCancelled,
    ElevationFailed(PlatformError),
    AdminModeActivated { autostart_migrated: bool },
}

pub struct LaunchOptions {
    pub autostart: bool,
    pub smoke_test: bool,
    pub instance_guard: Option<InstanceGuard>,
    pub launch_notice: Option<LaunchNotice>,
}
