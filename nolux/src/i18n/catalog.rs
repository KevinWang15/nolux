//! The statically checked set of UI strings every locale must provide.
//!
//! Keys are grouped by surface. Values may contain named `{placeholders}` (see [`super::fill`]).
//! Keys suffixed `_win` / `_mac` are platform-specific variants of the same message.

macro_rules! catalog {
    ($( $key:ident ),* $(,)?) => {
        /// A complete set of UI strings for one locale.
        pub struct Catalog {
            $( pub $key: &'static str, )*
        }

        impl Catalog {
            /// All `(key, text)` pairs, used by translation consistency tests.
            #[cfg(test)]
            pub(crate) fn entries(&self) -> Vec<(&'static str, &'static str)> {
                vec![$( (stringify!($key), self.$key) ),*]
            }
        }
    };
}

catalog! {
    // Brand & window
    app_title,
    brand_subtitle,
    language_changed,
    language_menu_label,

    // Durations & counts
    duration_s,
    duration_m,
    duration_ms,
    duration_h,
    duration_hm,
    duration_hs,
    duration_hms,
    displays_one,
    displays_many,

    // Status (title-bar badge, hero eyebrow)
    status_protecting,
    status_paused,
    status_on_hold,
    status_monitoring,
    eyebrow_protecting,
    eyebrow_paused,
    eyebrow_on_hold,
    eyebrow_monitoring,
    mode_badge_admin,
    mode_badge_standard,

    // Hero reasons & power chip
    reason_paused,
    reason_protecting,
    reason_idle,
    reason_preview,
    suppression_fullscreen,
    suppression_directx,
    suppression_presentation,
    suppression_display_request,
    power_full_win,
    power_full_mac,
    power_needs_admin,
    power_unavailable,
    power_initializing,

    // Hero actions
    action_black_out,
    action_pause,
    action_resume,
    action_hide,
    action_quit,

    // Mode banner (macOS)
    mac_mode_title,
    mac_hotkey_label,
    chip_metal_edr,
    chip_iokit_guard,
    chip_no_permissions,
    mac_lock_note,

    // Mode banner (Windows)
    admin_mode_title,
    service_running_badge,
    service_stopped_badge,
    admin_mode_desc,
    downgrade_idle,
    downgrade_confirm,
    standard_mode_title,
    elevated_mode_title,
    chip_desktop_hdr,
    chip_fullscreen_guard,
    chip_lock_protection,
    chip_windowed_video,
    upgrade_desc,
    upgrade_action,
    enable_admin_action,

    // Preferences
    prefs_title,
    pref_timeout_title,
    pref_timeout_desc_win,
    pref_timeout_desc_mac,
    timeout_unit,
    timeout_placeholder,
    timeout_apply_tooltip,
    pref_auto_title,
    pref_auto_desc_win,
    pref_auto_desc_mac,
    pref_login_title,
    pref_login_desc_mac,
    pref_login_desc_admin,
    pref_login_desc_standard,
    pref_lock_service_title,
    service_desc_running,
    service_desc_stopped,
    service_desc_needs_path_update,
    service_desc_not_installed,
    service_desc_query_failed,
    pref_keep_display_title,
    pref_keep_display_desc,

    // Output bar
    output_idle_win,
    output_idle_mac,
    output_hdr_all,
    output_hdr_partial,
    output_edr_backlight,
    output_backlight,
    output_edr,
    output_overlay,
    output_mixed,
    output_part_backlight,
    output_part_edr,
    output_part_overlay,
    output_failed,

    // Status bar
    footer_hotkey_hint,
    footer_tray_hint,

    // Status-bar notices
    notice_ready_standard,
    notice_ready_admin,
    notice_ready_mac,
    notice_smoke_test,
    notice_revealed,
    notice_restored,
    notice_hidden_win,
    notice_hidden_mac,
    notice_blackout_manual,
    notice_blackout_tray_win,
    notice_blackout_tray_mac,
    notice_blackout_hotkey,
    notice_blackout_auto,
    notice_hotkey_exit,
    notice_woke,
    notice_unlocked,
    notice_input_mouse_move,
    notice_input_mouse_button,
    notice_input_keyboard,
    notice_input_other,
    notice_suppression_cleared,
    notice_display_added,
    notice_display_removed,
    notice_display_changed,
    notice_blackout_rebuilt,
    notice_blackout_rebuilding,
    notice_blackout_display_failed,
    notice_blackout_retry,
    notice_timeout_set,
    notice_timeout_invalid,
    notice_timeout_cancelled,
    notice_auto_resumed,
    notice_auto_paused_win,
    notice_auto_paused_mac,
    notice_autostart_on_admin,
    notice_autostart_on_standard,
    notice_autostart_on_mac,
    notice_autostart_off,
    notice_admin_active,
    notice_admin_active_migrated,
    notice_admin_handoff,
    notice_uac_cancelled,
    notice_launch_elevation_cancelled,
    notice_launch_elevation_failed,
    notice_already_standard,
    notice_downgraded,
    notice_downgrade_needs_restart,
    notice_lock_service_started,
    notice_lock_service_stopped,
    notice_keep_display_on,
    notice_keep_display_off,

    // Tray / menu bar
    tray_status_paused,
    tray_status_monitoring,
    tray_show,
    tray_black_out,
    tray_resume,
    tray_pause,
    tray_quit,

    // Native dialogs
    dialog_startup_failed,
    dialog_upgrade_needs_admin,
    dialog_service_install_failed,

    // Platform errors (shown as "<message><separator><detail>")
    error_detail_separator,
    error_executable_path,
    error_tool_launch,
    error_autostart_task_create,
    error_autostart_task_delete,
    error_autostart_task_needs_admin,
    error_autostart_registry,
    error_autostart_agent,
    error_service_manager,
    error_service_query,
    error_service_install,
    error_service_start,
    error_service_start_timeout,
    error_service_remove,
    error_lock_service_unsupported,
    error_admin_unsupported,
    error_elevation_request,
    error_standard_relaunch,
    error_graphics_init,
    error_no_displays,
    error_blackout_surface,
    error_blackout_present,
    error_blackout_closed,
    error_tray_init,
    error_input_hooks,
    error_hotkey_register,
}
