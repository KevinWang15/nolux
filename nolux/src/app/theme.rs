use crate::platform;
use gpui::components::Theme;
use gpui::{px, rgb, Hsla};

pub(super) const ACCENT_EMERALD: u32 = 0x66_d9_ad;
pub(super) const ACCENT_AMBER: u32 = 0xf0_b3_4a;

pub(super) fn dashboard_theme() -> Theme {
    let accent: Hsla = rgb(ACCENT_EMERALD).into();
    let mut theme = Theme::dark()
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
        .with_mono_font_family(platform::MONO_FONT_FAMILY);
    // Deep obsidian ink on luminous emerald-mint primary buttons for crisp WCAG AAA contrast.
    theme.primary_foreground = rgb(0x06_15_10).into();
    theme
}

pub(super) fn format_timeout_label(seconds: u32) -> String {
    if seconds < 60 {
        format!("{seconds} 秒")
    } else if seconds.is_multiple_of(60) {
        format!("{} 分钟", seconds / 60)
    } else {
        format!("{} 分 {} 秒", seconds / 60, seconds % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::format_timeout_label;

    #[test]
    fn formats_timeout_labels_clearly() {
        assert_eq!(format_timeout_label(30), "30 秒");
        assert_eq!(format_timeout_label(60), "1 分钟");
        assert_eq!(format_timeout_label(90), "1 分 30 秒");
        assert_eq!(format_timeout_label(300), "5 分钟");
    }
}
