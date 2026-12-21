//! Presentation mapping from domain and platform values to localized text.

use super::theme::{ACCENT_AMBER, ACCENT_EMERALD};
use crate::i18n::{self, fill};
use crate::platform::{self, LockServiceStatus, OutputReport, PlatformError, PlatformKind, PowerQueryStatus};
use crate::state::{InputKind, Suppression};
use gpui::components::{BadgeColor, StatusTone};
use gpui::{rgb, Hsla};

/// Picks the Windows or macOS variant of a message for the running backend.
pub(super) fn for_platform(windows: &'static str, macos: &'static str) -> &'static str {
    match platform::KIND {
        PlatformKind::Windows => windows,
        PlatformKind::MacOs => macos,
    }
}

pub(super) fn input_kind_text(kind: InputKind) -> &'static str {
    let t = i18n::t();
    match kind {
        InputKind::MouseMove => t.notice_input_mouse_move,
        InputKind::MouseButton => t.notice_input_mouse_button,
        InputKind::Keyboard => t.notice_input_keyboard,
        InputKind::Unknown => t.notice_input_other,
    }
}

pub(super) fn suppression_text(suppression: Suppression) -> Option<&'static str> {
    let t = i18n::t();
    match suppression {
        Suppression::None => None,
        Suppression::FullScreen => Some(t.suppression_fullscreen),
        Suppression::DirectXFullScreen => Some(t.suppression_directx),
        Suppression::Presentation => Some(t.suppression_presentation),
        Suppression::DisplayPowerRequest => Some(t.suppression_display_request),
    }
}

pub(super) fn lock_service_description(status: &LockServiceStatus) -> &'static str {
    let t = i18n::t();
    match status {
        LockServiceStatus::Running => t.service_desc_running,
        LockServiceStatus::Stopped => t.service_desc_stopped,
        LockServiceStatus::NeedsPathUpdate => t.service_desc_needs_path_update,
        LockServiceStatus::NotInstalled => t.service_desc_not_installed,
        LockServiceStatus::QueryFailed(_) => t.service_desc_query_failed,
    }
}

/// Power-request detection chip text and whether full detection is active.
pub(super) fn power_chip(status: PowerQueryStatus) -> (&'static str, bool) {
    let t = i18n::t();
    match status {
        PowerQueryStatus::Available => (for_platform(t.power_full_win, t.power_full_mac), true),
        PowerQueryStatus::NeedsAdministrator => (t.power_needs_admin, false),
        PowerQueryStatus::Unavailable => (t.power_unavailable, false),
        PowerQueryStatus::Unknown => (t.power_initializing, false),
    }
}

/// What the output bar reports about the blackout surfaces.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum OutputStatus {
    /// Not blacked out yet; color space is negotiated per display on entry.
    Idle,
    Active(OutputReport),
    Failed(PlatformError),
}

impl OutputStatus {
    pub fn text(&self) -> String {
        let t = i18n::t();
        match self {
            OutputStatus::Idle => for_platform(t.output_idle_win, t.output_idle_mac).into(),
            OutputStatus::Failed(error) => {
                fill(t.output_failed, &[("error", &error.localized())])
            }
            OutputStatus::Active(report) => match platform::KIND {
                PlatformKind::Windows => windows_report(report),
                PlatformKind::MacOs => macos_report(report),
            },
        }
    }
}

fn windows_report(report: &OutputReport) -> String {
    let t = i18n::t();
    if report.hdr == report.displays {
        fill(t.output_hdr_all, &[("displays", &i18n::displays(report.displays))])
    } else {
        fill(
            t.output_hdr_partial,
            &[("hdr", &report.hdr), ("total", &report.displays)],
        )
    }
}

fn macos_report(report: &OutputReport) -> String {
    let t = i18n::t();
    let total = report.displays;
    let displays = i18n::displays(total);
    let both = report.hdr_and_backlight_off;
    let template = if both == total {
        Some(t.output_edr_backlight)
    } else if report.backlight_off == total && report.hdr == 0 {
        Some(t.output_backlight)
    } else if report.hdr == total && report.backlight_off == 0 {
        Some(t.output_edr)
    } else if report.hdr == 0 && report.backlight_off == 0 {
        Some(t.output_overlay)
    } else {
        None
    };
    if let Some(template) = template {
        return fill(template, &[("displays", &displays)]);
    }

    let edr_only = report.hdr.saturating_sub(both);
    let overlay = total.saturating_sub(report.backlight_off + edr_only);
    let parts: Vec<String> = [
        (report.backlight_off, t.output_part_backlight),
        (edr_only, t.output_part_edr),
        (overlay, t.output_part_overlay),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, template)| fill(template, &[("n", &count)]))
    .collect();
    fill(t.output_mixed, &[("parts", &parts.join(" · "))])
}

/// The dashboard's overall state as shown in the title-bar badge and hero card.
pub(super) struct StatusSummary {
    pub label: &'static str,
    pub eyebrow: &'static str,
    pub countdown: String,
    pub badge_color: BadgeColor,
    pub tone: StatusTone,
    pub accent: Hsla,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Phase {
    Protecting,
    Paused,
    OnHold,
    Monitoring,
}

impl StatusSummary {
    pub fn new(phase: Phase, countdown: String) -> Self {
        let t = i18n::t();
        let (label, eyebrow, calm) = match phase {
            Phase::Protecting => (t.status_protecting, t.eyebrow_protecting, true),
            Phase::Paused => (t.status_paused, t.eyebrow_paused, false),
            Phase::OnHold => (t.status_on_hold, t.eyebrow_on_hold, false),
            Phase::Monitoring => (t.status_monitoring, t.eyebrow_monitoring, true),
        };
        let (badge_color, tone, accent) = if calm {
            (BadgeColor::Green, StatusTone::Success, rgb(ACCENT_EMERALD))
        } else {
            (BadgeColor::Amber, StatusTone::Warning, rgb(ACCENT_AMBER))
        };
        Self {
            label,
            eyebrow,
            countdown,
            badge_color,
            tone,
            accent: accent.into(),
        }
    }
}
