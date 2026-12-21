//! Content-fitted window geometry.
//!
//! The dashboard window is not user-resizable: its height always equals the natural height of
//! the content. The body height is measured every frame (see `view.rs`), the first reveal happens
//! only after the window was sized offscreen (no resize flash), and later changes keep the
//! top-left corner anchored so the title bar never jumps under the cursor.

use super::dashboard::Dashboard;
use super::{SCREEN_VERTICAL_MARGIN, STATUS_BAR_HEIGHT, TITLE_BAR_HEIGHT, WINDOW_WIDTH};
use crate::platform;
use gpui::{point, px, size, App, Bounds, Context, Pixels, PlatformDisplay, Window};
use std::rc::Rc;
use std::time::Duration;

impl Dashboard {
    fn desired_window_height(&self, window: &Window, cx: &App) -> Option<f32> {
        let body_h = self.measured_body_height.get()?;
        if !body_h.is_finite() || body_h <= 0.0 {
            return None;
        }
        let natural_h = (TITLE_BAR_HEIGHT + body_h + STATUS_BAR_HEIGHT).ceil();
        let max_h = window
            .display(cx)
            .map(|d| (d.visible_bounds().size.height.as_f32() - SCREEN_VERTICAL_MARGIN).max(420.0))
            .unwrap_or(960.0);
        Some(natural_h.clamp(320.0, max_h))
    }

    fn centered_bounds_for_height(
        window: &Window,
        height: f32,
        cx: &App,
    ) -> Option<(Rc<dyn PlatformDisplay>, Bounds<Pixels>)> {
        let display = window.display(cx).or_else(|| cx.primary_display())?;
        let full = display.bounds();
        let vis = display.visible_bounds();
        let vis_local_x = (vis.origin.x - full.origin.x).as_f32().max(0.0);
        let vis_local_y = (vis.origin.y - full.origin.y).as_f32().max(0.0);
        let origin_x = vis_local_x + ((vis.size.width.as_f32() - WINDOW_WIDTH) * 0.5).max(0.0);
        let origin_y = vis_local_y + ((vis.size.height.as_f32() - height) * 0.5).max(0.0);
        Some((
            display,
            Bounds::new(
                point(px(origin_x.round()), px(origin_y.round())),
                size(px(WINDOW_WIDTH), px(height)),
            ),
        ))
    }

    fn apply_centered_bounds(window: &mut Window, height: f32, cx: &App) {
        if let Some((display, bounds)) = Self::centered_bounds_for_height(window, height, cx) {
            if !window.set_bounds_on_display(display.as_ref(), bounds, false) {
                window.resize(bounds.size);
                window.move_on_display(display.as_ref(), bounds.origin);
            }
        } else {
            window.resize(size(px(WINDOW_WIDTH), px(height)));
        }
    }

    fn apply_anchored_height(window: &mut Window, height: f32, cx: &App) {
        let target_size = size(px(WINDOW_WIDTH), px(height));
        let Some(display) = window.display(cx) else {
            window.resize(target_size);
            return;
        };
        let full = display.bounds();
        let vis = display.visible_bounds();
        let vis_local_y = (vis.origin.y - full.origin.y).as_f32().max(0.0);
        let vis_bottom = vis_local_y + vis.size.height.as_f32();
        let current = window.bounds();
        let mut origin_y = current.origin.y.as_f32();
        let overflowed = origin_y + height > vis_bottom;
        if overflowed {
            origin_y = (vis_bottom - height).max(vis_local_y);
        }

        if cfg!(target_os = "macos") {
            // macOS `setContentSize:` anchors the bottom-left corner, so explicitly
            // re-pin the top-left corner right after resizing so the title bar stays put.
            window.resize(target_size);
            window.move_on_display(display.as_ref(), point(current.origin.x, px(origin_y.round())));
        } else if overflowed {
            let bounds = Bounds::new(point(current.origin.x, px(origin_y.round())), target_size);
            if !window.set_bounds_on_display(display.as_ref(), bounds, false) {
                window.resize(target_size);
            }
        } else {
            // Windows `SetWindowPos(..., SWP_NOMOVE)` keeps top-left anchored natively.
            window.resize(target_size);
        }
    }

    /// Forces the next `sync_auto_height` to re-apply even if the height looks unchanged
    /// (e.g. after the display work area changed).
    pub(super) fn invalidate_window_height(&mut self) {
        self.applied_window_height = None;
    }

    pub(super) fn sync_auto_height(&mut self, window: &mut Window, cx: &App) {
        let Some(desired_h) = self.desired_window_height(window, cx) else {
            return;
        };
        if self
            .applied_window_height
            .is_some_and(|applied| (applied - desired_h).abs() < 1.0)
        {
            return;
        }
        self.applied_window_height = Some(desired_h);
        Self::apply_anchored_height(window, desired_h, cx);
    }

    /// Sizes the hidden window to its exact content height, then reveals it without any
    /// visible resize (or keeps it hidden in the tray when launched at login).
    pub(super) fn prepare_initial_geometry_and_reveal(
        &mut self,
        should_show: bool,
        fallback_height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let exact_h = self
            .desired_window_height(window, cx)
            .unwrap_or(fallback_height);
        self.applied_window_height = Some(exact_h);

        if !should_show {
            Self::apply_centered_bounds(window, exact_h, cx);
            return;
        }

        // Zero-flash startup reveal:
        // 1. Cloak the window in DWM (`DWMWA_CLOAK`) so Windows will not composite it yet.
        // 2. Atomically resize & re-center to the exact measured height while hidden/cloaked.
        // 3. On Windows, logically show while cloaked and force a synchronous paint at the
        //    exact final swapchain size; uncloak only after the final frame is presented.
        // 4. On macOS, let the offscreen frame settle first, then orderFront at final size.
        window.set_cloaked(true);
        Self::apply_centered_bounds(window, exact_h, cx);
        if cfg!(target_os = "windows") {
            window.show();
            window.refresh();
            window.paint_now();
        }

        let reveal_task = cx.spawn_in(window, async move |this, cx| {
            // Yield once so queued `SetWindowPos` / `ShowWindow` / `paint_now` (or AppKit
            // `setContentSize:` / `setFrameTopLeftPoint:`) have executed in FIFO order.
            let needs_second_pass = this
                .update_in(cx, |this, window, cx| {
                    let Some(updated_h) = this.desired_window_height(window, cx) else {
                        return false;
                    };
                    if this
                        .applied_window_height
                        .is_some_and(|applied| (applied - updated_h).abs() < 1.0)
                    {
                        return false;
                    }
                    this.applied_window_height = Some(updated_h);
                    Self::apply_centered_bounds(window, updated_h, cx);
                    if cfg!(target_os = "windows") {
                        window.refresh();
                        window.paint_now();
                    }
                    true
                })
                .unwrap_or(false);

            if cfg!(target_os = "windows") {
                // Give DWM one VSync (~16–24ms) to commit the painted DirectComposition visual
                // before uncloaking so the very first visible pixel is already at final size.
                let settle_ms = if needs_second_pass { 32 } else { 20 };
                cx.background_executor()
                    .timer(Duration::from_millis(settle_ms))
                    .await;
                let _ = this.update_in(cx, |_this, window, cx| {
                    window.set_cloaked(false);
                    cx.activate(true);
                });
            } else {
                if needs_second_pass {
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                }
                let _ = this.update_in(cx, |_this, window, cx| {
                    window.refresh();
                    platform::show_window(window);
                    cx.activate(true);
                });
            }
        });
        self.reveal_task = Some(reveal_task);
    }
}
