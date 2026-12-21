//! Typed platform failures.
//!
//! Platform code never formats user-facing text. It reports *what* failed as an [`ErrorKind`]
//! plus an optional untranslated technical `detail` (an OS error message or status code). The
//! message is localized only when it is shown, so switching languages re-renders it correctly
//! and diagnostic logs stay in a stable, locale-independent form.

use crate::i18n::{self, Catalog};
use std::fmt;

/// What failed. Some kinds only occur on one OS backend.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ErrorKind {
    // Any platform
    ExecutablePath,
    GraphicsInit,
    NoDisplays,
    BlackoutSurface,
    BlackoutPresent,
    BlackoutClosed,
    TrayInit,
    // Windows backend
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    ToolLaunch,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    AutostartTaskCreate,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    AutostartTaskDelete,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    AutostartTaskNeedsAdmin,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    AutostartRegistry,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    ServiceManager,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    ServiceQuery,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    ServiceInstall,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    ServiceStart,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    ServiceStartTimeout,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    ServiceRemove,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    ElevationRequest,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    StandardRelaunch,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    InputHooks,
    // macOS backend
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    AutostartAgent,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    LockServiceUnsupported,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    AdminUnsupported,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    HotkeyRegister,
}

impl ErrorKind {
    fn message(self, catalog: &Catalog) -> &'static str {
        match self {
            ErrorKind::ExecutablePath => catalog.error_executable_path,
            ErrorKind::ToolLaunch => catalog.error_tool_launch,
            ErrorKind::AutostartTaskCreate => catalog.error_autostart_task_create,
            ErrorKind::AutostartTaskDelete => catalog.error_autostart_task_delete,
            ErrorKind::AutostartTaskNeedsAdmin => catalog.error_autostart_task_needs_admin,
            ErrorKind::AutostartRegistry => catalog.error_autostart_registry,
            ErrorKind::AutostartAgent => catalog.error_autostart_agent,
            ErrorKind::ServiceManager => catalog.error_service_manager,
            ErrorKind::ServiceQuery => catalog.error_service_query,
            ErrorKind::ServiceInstall => catalog.error_service_install,
            ErrorKind::ServiceStart => catalog.error_service_start,
            ErrorKind::ServiceStartTimeout => catalog.error_service_start_timeout,
            ErrorKind::ServiceRemove => catalog.error_service_remove,
            ErrorKind::LockServiceUnsupported => catalog.error_lock_service_unsupported,
            ErrorKind::AdminUnsupported => catalog.error_admin_unsupported,
            ErrorKind::ElevationRequest => catalog.error_elevation_request,
            ErrorKind::StandardRelaunch => catalog.error_standard_relaunch,
            ErrorKind::GraphicsInit => catalog.error_graphics_init,
            ErrorKind::NoDisplays => catalog.error_no_displays,
            ErrorKind::BlackoutSurface => catalog.error_blackout_surface,
            ErrorKind::BlackoutPresent => catalog.error_blackout_present,
            ErrorKind::BlackoutClosed => catalog.error_blackout_closed,
            ErrorKind::TrayInit => catalog.error_tray_init,
            ErrorKind::InputHooks => catalog.error_input_hooks,
            ErrorKind::HotkeyRegister => catalog.error_hotkey_register,
        }
    }
}

/// A platform failure: what failed, plus optional untranslated technical detail.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlatformError {
    pub kind: ErrorKind,
    pub detail: Option<String>,
}

pub type PlatformResult<T> = Result<T, PlatformError>;

impl PlatformError {
    pub fn new(kind: ErrorKind) -> Self {
        Self { kind, detail: None }
    }

    pub fn with_detail(kind: ErrorKind, detail: impl fmt::Display) -> Self {
        let detail = detail.to_string();
        let detail = detail.trim();
        Self {
            kind,
            detail: (!detail.is_empty()).then(|| detail.to_string()),
        }
    }

    /// Returns a closure that wraps any displayable error as this kind (for `map_err`).
    pub fn wrap<E: fmt::Display>(kind: ErrorKind) -> impl FnOnce(E) -> Self {
        move |error| Self::with_detail(kind, error)
    }

    /// User-facing message in the active locale.
    pub fn localized(&self) -> String {
        self.localized_in(i18n::t())
    }

    pub fn localized_in(&self, catalog: &Catalog) -> String {
        let message = self.kind.message(catalog);
        match &self.detail {
            Some(detail) => format!("{message}{}{detail}", catalog.error_detail_separator),
            None => message.to_string(),
        }
    }
}

/// Locale-independent diagnostic form, used for log files.
impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.detail {
            Some(detail) => write!(f, "{:?}: {detail}", self.kind),
            None => write!(f, "{:?}", self.kind),
        }
    }
}

impl std::error::Error for PlatformError {}

/// The current executable path, as a typed error on failure.
pub fn current_exe() -> PlatformResult<std::path::PathBuf> {
    std::env::current_exe().map_err(PlatformError::wrap(ErrorKind::ExecutablePath))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Locale;

    #[test]
    fn localizes_message_and_appends_untranslated_detail() {
        let error = PlatformError::with_detail(ErrorKind::ServiceStart, "Access is denied. (0x5)");
        assert_eq!(
            error.localized_in(Locale::En.catalog()),
            "Couldn't start the lock-screen service: Access is denied. (0x5)"
        );
        assert_eq!(
            error.localized_in(Locale::Zh.catalog()),
            "启动锁屏保护服务失败：Access is denied. (0x5)"
        );
        assert_eq!(error.to_string(), "ServiceStart: Access is denied. (0x5)");
    }

    #[test]
    fn blank_detail_is_dropped() {
        let error = PlatformError::with_detail(ErrorKind::NoDisplays, "  ");
        assert_eq!(error.detail, None);
        assert_eq!(error.localized_in(Locale::En.catalog()), "No usable display found");
    }
}
