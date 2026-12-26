//! The GPUI dashboard.
//!
//! - [`dashboard`]: the `Dashboard` model — lifecycle, the 100 ms control loop and user actions.
//! - [`view`]: rendering (pure function of the model plus the active locale).
//! - [`window_fit`]: content-fitted, flash-free window geometry.
//! - [`notice`], [`labels`]: localized presentation of domain and platform values.
//! - [`eclipse`], [`theme`]: the signature countdown dial and the color palette.

mod dashboard;
mod eclipse;
mod labels;
mod notice;
mod theme;
mod view;
mod window_fit;

use self::dashboard::Dashboard;
use self::theme::dashboard_theme;
use crate::i18n;
use crate::platform::{self, LaunchOptions, PlatformSession, TrayController};
use gpui::components::{init_components, Theme};
use gpui::icons::LucideAssetSource;
use gpui::{
    point, prelude::*, px, size, App, Bounds, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowCornerPreference, WindowOptions,
};
use gpui_platform::application;
use std::cell::RefCell;
use std::rc::Rc;

pub(super) const WINDOW_WIDTH: f32 = 820.0;
pub(super) const TITLE_BAR_HEIGHT: f32 = 42.0;
pub(super) const STATUS_BAR_HEIGHT: f32 = 30.0;
/// `visible_bounds()` already excludes the taskbar / Dock / menu bar, so only a small
/// breathing margin is needed before clamping on compact displays.
const SCREEN_VERTICAL_MARGIN: f32 = 8.0;

/// A close first guess so the offscreen measurement pass rarely needs a second resize.
fn estimated_initial_height() -> f32 {
    if platform::SUPPORTS_ADMIN_LOCK_SERVICE && platform::is_process_elevated() {
        734.0
    } else {
        642.0
    }
}

pub fn run(options: LaunchOptions) -> Result<(), String> {
    let _platform_session = PlatformSession::init().map_err(|error| error.localized())?;

    let autostart = options.autostart;
    let smoke_test = options.smoke_test;
    let options_cell = Rc::new(RefCell::new(Some(options)));
    let startup_error = Rc::new(RefCell::new(None));
    let startup_error_in_app = Rc::clone(&startup_error);

    application()
        .with_assets(LucideAssetSource::new())
        .run(move |cx: &mut App| {
            init_components(cx);
            Theme::set_global(dashboard_theme(i18n::locale()), cx);

            let options_for_view = Rc::clone(&options_cell);
            let initial_height = estimated_initial_height();
            let bounds = Bounds::centered(None, size(px(WINDOW_WIDTH), px(initial_height)), cx);
            // Always open hidden first so GPUI completes its synchronous initial layout/measure
            // pass offscreen, letting us resize and re-center to the exact content height before
            // the window is ever revealed (zero resize flash).
            let dashboard_window = match cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some(i18n::t().app_title.into()),
                        appears_transparent: true,
                        traffic_light_position: Some(point(px(14.), px(15.))),
                    }),
                    window_background: WindowBackgroundAppearance::Opaque,
                    window_corner_preference: WindowCornerPreference::Round,
                    hide_window_border: cfg!(target_os = "windows"),
                    is_resizable: false,
                    is_minimizable: true,
                    window_min_size: None,
                    app_id: Some("Nolux".to_string()),
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                move |window, cx| {
                    let opts = options_for_view.borrow_mut().take().unwrap_or(LaunchOptions {
                        autostart,
                        smoke_test,
                        instance_guard: None,
                        launch_notice: None,
                    });
                    let dashboard = cx.new(|cx| Dashboard::new(window, cx, opts));
                    window.on_window_should_close(cx, move |window, _cx| {
                        if smoke_test {
                            true
                        } else {
                            platform::hide_window(window);
                            false
                        }
                    });
                    dashboard
                },
            ) {
                Ok(window) => window,
                Err(error) => {
                    *startup_error_in_app.borrow_mut() = Some(error.to_string());
                    cx.quit();
                    return;
                }
            };

            let initially_paused = dashboard_window
                .read_with(cx, |this, _| this.state.is_paused())
                .unwrap_or(false);
            let tray = TrayController::install(cx, initially_paused);
            let _ = dashboard_window.update(cx, |this, window, cx| {
                this.attach_tray(tray);
                this.prepare_initial_geometry_and_reveal(!autostart, initial_height, window, cx);
            });

            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
        });

    if let Some(error) = startup_error.borrow_mut().take() {
        return Err(error);
    }
    Ok(())
}
