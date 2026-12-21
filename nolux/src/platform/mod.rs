#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(target_os = "windows")]
pub use windows::*;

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
    Error(String),
}

impl LockServiceStatus {
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Running)
    }

    pub fn description(&self) -> &'static str {
        match self {
            Self::Running => "后台系统服务运行中：Win+L 锁屏及登录界面均自动提供 0 nit 保护",
            Self::Stopped => "锁屏服务已安装但未运行：开启即可重新启动",
            Self::NeedsPathUpdate => "程序路径已变动：开启即可更新路径并重启锁屏服务",
            Self::NotInstalled => "未安装锁屏保护服务：开启即可安装并启动",
            Self::Error(_) => "无法查询锁屏保护服务状态",
        }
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
    Failed(String),
}

pub enum DowngradeResult {
    /// Cleanly relaunched standard-user process; caller should quit.
    Relaunched,
    /// Service removed and config reverted, but relaunch failed.
    RevertedNeedsManualRestart(String),
    /// Downgrade aborted before switching.
    Failed(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RefreshError {
    /// A blackout surface window was externally hidden or closed.
    ExternallyClosed(String),
    /// The GPU/display surface was lost (e.g. monitor hotplug or DXGI device reset) and should be rebuilt.
    SurfaceLost(String),
}

pub struct LaunchOptions {
    pub autostart: bool,
    pub smoke_test: bool,
    pub instance_guard: Option<InstanceGuard>,
    pub initial_notice: Option<String>,
}
