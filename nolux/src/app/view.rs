//! Dashboard rendering: a pure function of the model and the active locale.

use super::dashboard::{Dashboard, TIMEOUT_PRESETS};
use super::eclipse::EclipseDial;
use super::labels::{for_platform, lock_service_description, power_chip, suppression_text, StatusSummary};
use super::theme::{ACCENT_AMBER, ACCENT_EMERALD};
use super::{STATUS_BAR_HEIGHT, TITLE_BAR_HEIGHT, WINDOW_WIDTH};
use crate::config::parse_timeout_seconds;
use crate::i18n::{self, fill, Locale};
use crate::platform;
use crate::state::Suppression;
use gpui::components::*;
use gpui::icons::{lucide_icon, IconSize, LucideIcon};
use gpui::{
    canvas, div, img, linear_color_stop, linear_gradient, prelude::*, px, rgb, Context, Focusable,
    FontWeight, Hsla, IntoElement, KeyDownEvent, MouseButton, Render, SharedString, Window,
};
use super::notice::Notice;
use std::time::Instant;

impl Dashboard {
    /// Builds the eclipse dial for this frame, easing the moon toward its target position so
    /// countdown resets, hover previews and state changes glide instead of jumping.
    fn eclipse_dial(
        &mut self,
        theme: &Theme,
        status: &StatusSummary,
        remaining_ms: u32,
        window: &mut Window,
    ) -> EclipseDial {
        let target = if self.state.is_active() || self.preview_eclipse {
            0.0
        } else if self.state.is_paused() {
            1.0
        } else {
            (remaining_ms as f32 / self.state.timeout_ms().max(1) as f32).clamp(0.0, 1.0)
        };

        let now = Instant::now();
        let visible = platform::is_window_visible(window);
        match (self.dial_visual, self.dial_last_frame) {
            (Some(current), Some(last)) if visible => {
                let dt = now.duration_since(last).as_secs_f32().min(0.5);
                let k = 1.0 - (-dt / 0.16).exp();
                let next = current + (target - current) * k;
                self.dial_visual = Some(next);
                // Only drive extra frames during visible transitions; steady countdown progress
                // is already redrawn by the 100 ms tick, and a hidden window never animates.
                if (target - next).abs() > 0.004 {
                    window.request_animation_frame();
                }
            }
            _ => self.dial_visual = Some(target),
        }
        self.dial_last_frame = Some(now);

        EclipseDial {
            fraction: self.dial_visual.unwrap_or(target),
            accent: status.accent,
            track: theme.border.opacity(0.9),
            tick: theme.muted_foreground,
            face: rgb(0x05_08_0c).into(),
            moon: rgb(0x03_05_08).into(),
            breathe_phase: (self.ui_epoch.elapsed().as_secs_f32() / 4.2).fract(),
            live: self.is_monitoring() && !self.preview_eclipse,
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

    /// The hero reason line: why Nolux is (or isn't) counting down right now.
    fn hero_reason(&self) -> &'static str {
        let t = i18n::t();
        if self.preview_eclipse && !self.state.is_active() {
            t.reason_preview
        } else if let Some(reason) = suppression_text(self.suppression) {
            reason
        } else if self.state.is_paused() {
            t.reason_paused
        } else if self.state.is_active() {
            t.reason_protecting
        } else {
            t.reason_idle
        }
    }

    /// Title-bar language picker: a compact button with a leading globe icon that opens a
    /// dropdown menu of every locale in its native name with a check next to the active one.
    fn render_language_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = i18n::locale();
        let trigger = Button::new("language-menu-trigger")
            .outline()
            .size(ComponentSize::Xs)
            .leading_icon(LucideIcon::Globe)
            .trailing_icon(LucideIcon::ChevronDown)
            .label(current.native_name())
            .selected(self.language_menu_open)
            .tooltip_text(i18n::t().language_menu_label)
            .on_click(cx.listener(|this, _, _, cx| {
                this.language_menu_open = !this.language_menu_open;
                cx.notify();
            }));

        dropdown_menu("language-menu", self.language_menu_open)
            .min_width(px(148.))
            .trigger(trigger)
            .entry(MenuEntry::Label(i18n::t().language_menu_label.into()))
            .entries(Locale::ALL.into_iter().map(|locale| {
                MenuEntry::checkbox_item(
                    locale.native_name(),
                    locale == current,
                    cx.listener(move |this, _, window, cx| {
                        this.set_language(locale, window, cx);
                        cx.notify();
                    }),
                )
            }))
            .on_close(cx.listener(|this, _, _, cx| {
                this.language_menu_open = false;
                cx.notify();
            }))
    }

    fn render_title_bar(
        &self,
        theme: &Theme,
        status: &StatusSummary,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = i18n::t();
        let mode_badge_text: SharedString = if !platform::SUPPORTS_ADMIN_LOCK_SERVICE {
            format!("macOS · {}", platform::GLOBAL_BLACKOUT_HOTKEY_LABEL.unwrap_or_default()).into()
        } else if self.is_full_admin_mode() {
            t.mode_badge_admin.into()
        } else {
            t.mode_badge_standard.into()
        };
        let mode_badge_color = if !platform::SUPPORTS_ADMIN_LOCK_SERVICE || self.is_full_admin_mode() {
            BadgeColor::Green
        } else {
            BadgeColor::Amber
        };

        window_title_bar()
            .height(px(TITLE_BAR_HEIGHT))
            .show_maximize(false)
            .bg(theme.popover)
            .leading(
                h_stack()
                    .spacing(px(8.))
                    .child(img(self.logo_image.clone()).size(px(24.)).flex_shrink_0())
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
                            .text_color(theme.muted_foreground)
                            .child(format!("· {}", t.brand_subtitle)),
                    ),
            )
            .trailing(
                h_stack()
                    .spacing(px(6.))
                    .child(self.render_language_menu(cx))
                    .child(
                        badge(mode_badge_text)
                            .color(mode_badge_color)
                            .pill(true),
                    )
                    .child(
                        badge(status.label)
                            .color(status.badge_color)
                            .pill(true)
                            .dot(true),
                    ),
            )
    }

    fn render_hero_stage(
        &self,
        theme: &Theme,
        status: &StatusSummary,
        dial: EclipseDial,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_monitoring = self.is_monitoring();
        let previewing = self.preview_eclipse && !self.state.is_active();
        let t = i18n::t();
        let reason = self.hero_reason();
        let eyebrow_icon = if self.state.is_active() || previewing {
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
        let (power_label, power_full) = power_chip(self.monitor.power_status());

        div()
            .w_full()
            .rounded(theme.radius_xl)
            .border_1()
            .border_color(status.accent.opacity(0.22))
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
                    .px(px(18.))
                    .py(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(18.))
                            .w_full()
                            .child(dial.render(124.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(3.))
                                    .child(
                                        h_stack()
                                            .spacing(px(6.))
                                            .child(
                                                lucide_icon(eyebrow_icon)
                                                    .size(IconSize::Xs)
                                                    .color(status.accent),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(theme.muted_foreground)
                                                    .child(status.eyebrow),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(48.))
                                            .line_height(px(52.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .font_features(tabular_numerals())
                                            .text_color(if self.state.is_paused() {
                                                status.accent.opacity(0.5)
                                            } else {
                                                status.accent
                                            })
                                            .child(status.countdown.clone()),
                                    )
                                    .child(
                                        // The reason changes with state, hover and locale; a fixed
                                        // two-line box keeps the hero (and window) height stable.
                                        div()
                                            .text_size(px(12.5))
                                            .line_height(px(18.))
                                            .fixed_lines(2)
                                            .text_ellipsis()
                                            .text_color(theme.foreground.opacity(0.86))
                                            .child(reason),
                                    )
                                    .child(
                                        h_stack().spacing(px(6.)).mt(px(1.)).child(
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
                                                        .truncate()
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
                                        // Hovering previews the total eclipse on the dial.
                                        div()
                                            .id("black-now-hover")
                                            .w_full()
                                            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                                if this.preview_eclipse != *hovered {
                                                    this.preview_eclipse = *hovered;
                                                    cx.notify();
                                                }
                                            }))
                                            .child(
                                                button("black-now")
                                                    .primary()
                                                    .full_width(true)
                                                    .size(ComponentSize::Lg)
                                                    .label(
                                                        match platform::GLOBAL_BLACKOUT_HOTKEY_LABEL {
                                                            Some(hotkey) => {
                                                                format!("{}  {hotkey}", t.action_black_out)
                                                            }
                                                            None => t.action_black_out.to_string(),
                                                        },
                                                    )
                                                    .leading_icon(LucideIcon::Moon)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.enter_blackout(Notice::BlackoutManual);
                                                        cx.notify();
                                                    })),
                                            ),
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
                                                            t.action_resume
                                                        } else {
                                                            t.action_pause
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
                                                        .label(t.action_hide)
                                                        .leading_icon(LucideIcon::Minimize2)
                                                        .on_click(cx.listener(
                                                            |this, _, window, cx| {
                                                                this.hide_to_tray(window);
                                                                cx.notify();
                                                            },
                                                        )),
                                                ),
                                            ),
                                    ),
                            ),
                    ),
            )
    }

    fn render_mode_banner(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::t();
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
                                                .child(t.mac_mode_title),
                                        ),
                                )
                                .child(
                                    h_stack()
                                        .spacing(px(6.))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(theme.muted_foreground)
                                                .child(t.mac_hotkey_label),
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
                                .child(self.capability_chip(t.chip_metal_edr, true, theme))
                                .child(self.capability_chip(t.chip_iokit_guard, true, theme))
                                .child(self.capability_chip(t.chip_no_permissions, true, theme)),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(17.))
                                .fixed_lines(2)
                                .text_ellipsis()
                                .text_color(theme.muted_foreground)
                                .child(fill(t.mac_lock_note, &[("hotkey", &hotkey)])),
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
                .py(px(10.))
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
                                                .child(t.admin_mode_title),
                                        )
                                        .child(
                                            badge(if service_ok {
                                                t.service_running_badge
                                            } else {
                                                t.service_stopped_badge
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
                                        .line_height(px(17.))
                                        .fixed_lines(1)
                                        .text_ellipsis()
                                        .text_color(theme.muted_foreground)
                                        .child(t.admin_mode_desc),
                                ),
                        )
                        .child(confirm_button(&self.downgrade_confirm)),
                );
        }

        let (mode_title, upgrade_label) = if self.elevated {
            (t.elevated_mode_title, t.enable_admin_action)
        } else {
            (t.standard_mode_title, t.upgrade_action)
        };
        div()
            .w_full()
            .rounded(theme.radius_xl)
            .bg(theme.surface)
            .border_1()
            .border_color(amber.opacity(0.26))
            .px(px(18.))
            .py(px(11.))
            .child(
                h_stack()
                    .w_full()
                    .justify_between()
                    .spacing(px(16.))
                    .child(
                        v_stack()
                            .flex_1()
                            .min_w_0()
                            .spacing(px(6.))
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
                                            .child(mode_title),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(self.capability_chip(t.chip_desktop_hdr, true, theme))
                                    .child(self.capability_chip(t.chip_fullscreen_guard, true, theme))
                                    .child(self.capability_chip(t.chip_lock_protection, false, theme))
                                    .child(self.capability_chip(t.chip_windowed_video, false, theme)),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .line_height(px(17.))
                                    .fixed_lines(2)
                                    .text_ellipsis()
                                    .text_color(theme.muted_foreground)
                                    .child(t.upgrade_desc),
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

    fn render_preferences_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = i18n::t();
        let selected_seconds = self.timeout_seconds();
        let is_custom_timeout = !TIMEOUT_PRESETS.contains(&selected_seconds);
        let selected_key: SharedString = selected_seconds.to_string().into();

        let timeout_picker = segmented_control("timeout-segmented", selected_key)
            .size(ComponentSize::Sm)
            .items(TIMEOUT_PRESETS.into_iter().map(|seconds| {
                SegmentedItem::new(seconds.to_string(), i18n::duration(seconds))
            }))
            .on_change(cx.listener(|this, value: &SharedString, window, cx| {
                if let Ok(seconds) = value.parse::<u32>() {
                    this.set_timeout_seconds(seconds, cx);
                    if this.timeout_input.read(cx).focus_handle(cx).is_focused(window) {
                        window.blur(cx);
                    }
                    cx.notify();
                }
            }));

        let input_focused = self
            .timeout_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let raw_input = self.timeout_input.read(cx).value().trim();
        let input_invalid = !raw_input.is_empty() && parse_timeout_seconds(raw_input).is_none();
        let pending_valid = self.timeout_input_pending_value(cx);
        let custom_accent: Hsla = rgb(ACCENT_EMERALD).into();

        let custom_seconds_control = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .flex_shrink_0()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.cancel_timeout_input(window, cx);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(
                input(&self.timeout_input)
                    .w(px(106.))
                    .font_features(tabular_numerals())
                    .when(
                        is_custom_timeout && !input_focused && !input_invalid,
                        |el| el.border_color(custom_accent.opacity(0.45)),
                    ),
            )
            .when(pending_valid.is_some(), |el| {
                el.child(
                    Button::icon("apply-custom-timeout", LucideIcon::Check)
                        .primary()
                        .size(ComponentSize::Sm)
                        .tooltip_text(t.timeout_apply_tooltip)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.commit_timeout_input(true, window, cx);
                            cx.notify();
                        })),
                )
            });

        let timeout_controls = h_stack()
            .spacing(px(8.))
            .flex_shrink_0()
            .child(timeout_picker)
            .child(custom_seconds_control);

        let mut rows = v_stack()
            .spacing(px(0.))
            .divided()
            .child(
                setting_row(t.pref_timeout_title)
                    .py(px(6.))
                    .description(for_platform(t.pref_timeout_desc_win, t.pref_timeout_desc_mac))
                    .control(timeout_controls),
            )
            .child(
                setting_row(t.pref_auto_title)
                    .py(px(6.))
                    .description(for_platform(t.pref_auto_desc_win, t.pref_auto_desc_mac))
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
                setting_row(t.pref_login_title)
                    .py(px(6.))
                    .description(if platform::KIND == platform::PlatformKind::MacOs {
                        t.pref_login_desc_mac
                    } else if self.elevated {
                        t.pref_login_desc_admin
                    } else {
                        t.pref_login_desc_standard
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
                    setting_row(t.pref_lock_service_title)
                        .py(px(6.))
                        .description(lock_service_description(&self.lock_service_status))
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
                    setting_row(t.pref_keep_display_title)
                        .py(px(6.))
                        .description(t.pref_keep_display_desc)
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
                    .py(px(8.))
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
                                    .child(t.prefs_title),
                            ),
                    ),
            )
            .child(rows)
    }

    fn render_output_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::t();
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
                            .child(self.output.text()),
                    ),
            )
            .child(
                button("exit")
                    .ghost()
                    .size(ComponentSize::Sm)
                    .label(t.action_quit)
                    .leading_icon(LucideIcon::Power)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.quit_cleanly(cx);
                    })),
            )
    }

    fn render_status_bar(&self, theme: &Theme, status: &StatusSummary) -> impl IntoElement {
        let t = i18n::t();
        let display_count = self.display_layout.len().max(1);
        let footer_hint = if let Some(hotkey) = platform::GLOBAL_BLACKOUT_HOTKEY_LABEL {
            key_hint(&[hotkey], t.footer_hotkey_hint).into_any_element()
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
                        .child(t.footer_tray_hint),
                )
                .into_any_element()
        };

        div()
            .w_full()
            .h(px(STATUS_BAR_HEIGHT))
            .px(px(14.))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(14.))
            .flex_shrink_0()
            .bg(theme.popover)
            .border_t_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        status_indicator(status.tone)
                            .pulsing(self.is_monitoring())
                            .label(self.notice.text())
                            .w_full()
                            .min_w_0(),
                    ),
            )
            .child(
                h_stack()
                    .spacing(px(12.))
                    .flex_shrink_0()
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .child(i18n::displays(display_count)),
                    )
                    .child(footer_hint),
            )
    }
}

impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let status = self.status();
        let dial = self.eclipse_dial(&theme, &status, self.remaining_ms(), window);

        let measured_body_height = self.measured_body_height.clone();

        div()
            .id("nolux-root")
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(platform::ui_font_family(i18n::locale()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if this.timeout_input.read(cx).focus_handle(cx).is_focused(window) {
                        window.blur(cx);
                    }
                }),
            )
            .child(self.render_title_bar(&theme, &status, cx))
            .child(
                div()
                    .id("nolux-scroll-body")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .child(
                                container()
                                    .max_width(MaxWidth::Custom(px(WINDOW_WIDTH)))
                                    .padding_x(px(20.))
                                    .py(px(10.))
                                    .child(
                                        v_stack()
                                            .spacing(px(10.))
                                            .child(self.render_hero_stage(
                                                &theme, &status, dial, cx,
                                            ))
                                            .child(self.render_mode_banner(&theme, cx))
                                            .child(self.render_preferences_card(
                                                &theme, window, cx,
                                            ))
                                            .child(self.render_output_bar(&theme, cx)),
                                    ),
                            )
                            .child(
                                canvas(
                                    move |bounds, _window, _cx| {
                                        measured_body_height
                                            .set(Some(bounds.size.height.as_f32()));
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .inset_0(),
                            ),
                    ),
            )
            .child(self.render_status_bar(&theme, &status))
    }
}
