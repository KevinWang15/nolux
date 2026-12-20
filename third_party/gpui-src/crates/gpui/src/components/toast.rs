//! Floating [`Toast`] notifications supporting both **In-Window Overlay** ([`ToastHost`])
//! and **Native OS Window** ([`NativeToastManager`], backed by non-activating [`WindowKind::PopUp`]
//! OS notification windows anchored to any display corner).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use crate::icons::{Icon, IconSize, LucideIcon};
use crate::{
    Animation, AnimationExt, AnyWindowHandle, App, Bounds, ClickEvent, Context, DisplayId,
    ElementId, Entity, FontWeight, Hsla, IntoElement, Pixels, Point, Render, RenderOnce,
    SharedString, Size, StyleRefinement, Styled, Window, WindowBackgroundAppearance, WindowBounds,
    WindowCornerPreference, WindowDecorations, WindowKind, WindowOptions, deferred, div,
    ease_out_quint, point, prelude::*, px, size, transparent_black,
};

use super::theme::{ANIM_NORMAL, ActiveTheme, Theme};

mod drag;
pub use drag::draggable_toast;

/// Screen or window corner where toast notifications appear.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ToastPosition {
    /// Bottom-right corner (default).
    #[default]
    BottomRight,
    /// Top-right corner.
    TopRight,
    /// Bottom-left corner.
    BottomLeft,
    /// Top-left corner.
    TopLeft,
}

impl ToastPosition {
    /// Human-readable label for settings & playground pickers.
    pub const fn label(self) -> &'static str {
        match self {
            Self::BottomRight => "Bottom Right",
            Self::TopRight => "Top Right",
            Self::BottomLeft => "Bottom Left",
            Self::TopLeft => "Top Left",
        }
    }
}

/// Semantic variant for a [`Toast`] notification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToastVariant {
    /// Neutral informational toast.
    #[default]
    Info,
    /// Emerald success toast.
    Success,
    /// Amber warning toast.
    Warning,
    /// Red error toast.
    Destructive,
    /// In-progress busy toast with an animated spinning loader (never auto-dismissed until replaced).
    Busy,
}

/// Optional inline action button rendered inside a [`Toast`] or native OS toast popup.
#[derive(Clone)]
pub struct ToastAction {
    /// Action button label (e.g. `"Undo"` or `"Open Settings"`).
    pub label: SharedString,
    /// Callback invoked when the user clicks the action button.
    pub on_click: Rc<dyn Fn(&mut Window, &mut App) + 'static>,
}

impl std::fmt::Debug for ToastAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToastAction")
            .field("label", &self.label)
            .finish()
    }
}

/// Data model for a single toast notification.
#[derive(Clone, Debug)]
pub struct ToastItem {
    /// Unique identifier for dismissing this toast.
    pub id: u64,
    /// Semantic variant.
    pub variant: ToastVariant,
    /// Short notification title.
    pub title: SharedString,
    /// Optional detail body text.
    pub description: Option<SharedString>,
    /// Optional inline action button.
    pub action: Option<ToastAction>,
    /// Allow dragging this card out of its stack. Disabled by default.
    pub draggable: bool,
}

impl ToastItem {
    /// Creates a new toast item.
    pub fn new(id: u64, title: impl Into<SharedString>) -> Self {
        Self {
            id,
            variant: ToastVariant::Info,
            title: title.into(),
            description: None,
            action: None,
            draggable: false,
        }
    }

    /// Enables dragging in both a [`ToastHost`] and a [`NativeToastManager`].
    pub fn draggable(mut self, draggable: bool) -> Self {
        self.draggable = draggable;
        self
    }

    /// Sets the semantic variant.
    pub fn variant(mut self, variant: ToastVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Sets the variant to [`ToastVariant::Info`].
    pub fn info(self) -> Self {
        self.variant(ToastVariant::Info)
    }

    /// Sets the variant to [`ToastVariant::Success`].
    pub fn success(self) -> Self {
        self.variant(ToastVariant::Success)
    }

    /// Sets the variant to [`ToastVariant::Warning`].
    pub fn warning(self) -> Self {
        self.variant(ToastVariant::Warning)
    }

    /// Sets the variant to [`ToastVariant::Destructive`].
    pub fn destructive(self) -> Self {
        self.variant(ToastVariant::Destructive)
    }

    /// Sets the variant to [`ToastVariant::Busy`] (spinning progress indicator).
    pub fn busy(self) -> Self {
        self.variant(ToastVariant::Busy)
    }

    /// Sets optional description text.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Attaches an inline action button (e.g. `"Undo"` or `"Settings…"`).
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        on_click: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some(ToastAction {
            label: label.into(),
            on_click: Rc::new(on_click),
        });
        self
    }
}

pub(super) fn toast_accent(variant: ToastVariant, theme: &Theme) -> (Hsla, LucideIcon, bool) {
    match variant {
        ToastVariant::Info => (theme.info, LucideIcon::Info, false),
        ToastVariant::Success => (theme.success, LucideIcon::CircleCheck, false),
        ToastVariant::Warning => (theme.warning, LucideIcon::TriangleExclamationPoint, false),
        ToastVariant::Destructive => (theme.destructive, LucideIcon::CircleX, false),
        ToastVariant::Busy => (theme.primary, LucideIcon::LoaderCircle, true),
    }
}

/// Single elevated notification card.
#[derive(IntoElement)]
pub struct Toast {
    id: ElementId,
    item: ToastItem,
    style: StyleRefinement,
    on_dismiss: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
}

impl Toast {
    /// Creates a renderable [`Toast`] from `item`.
    pub fn new(id: impl Into<ElementId>, item: ToastItem) -> Self {
        Self {
            id: id.into(),
            item,
            style: StyleRefinement::default(),
            on_dismiss: None,
        }
    }

    /// Registers a dismiss click handler.
    pub fn on_dismiss(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_dismiss = Some(Box::new(handler));
        self
    }
}

impl Styled for Toast {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Toast {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (accent, icon, spinning) = toast_accent(self.item.variant, &theme);

        let anim_id = (self.id.clone(), "toast-enter");
        let draggable = self.item.draggable;
        let drag_id = (self.id.clone(), "toast-drag");
        let icon_el = if spinning {
            Icon::new(icon).size(IconSize::Lg).color(accent).spin()
        } else {
            Icon::new(icon).size(IconSize::Lg).color(accent)
        };
        let mut el = div()
            .id(self.id.clone())
            .when(!draggable, |el| el.occlude())
            .flex()
            .flex_row()
            .items_start()
            .gap(px(12.))
            .w(px(340.))
            .p(px(14.))
            .rounded(theme.radius_lg)
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .when(theme.elevation_shadows, |el| el.shadow_lg())
            .child(div().pt(px(1.)).child(icon_el))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.popover_foreground)
                            .child(self.item.title),
                    )
                    .when_some(self.item.description, |el, desc| {
                        el.child(
                            div()
                                .text_size(px(12.5))
                                .text_color(theme.muted_foreground)
                                .child(desc),
                        )
                    })
                    .when_some(self.item.action, |el, action| {
                        let hover_bg = theme.primary_soft;
                        let action_fg = theme.primary;
                        let cb = action.on_click;
                        el.child(
                            div().pt(px(4.)).child(
                                div()
                                    .id((self.id.clone(), "toast-action"))
                                    .flex()
                                    .items_center()
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(theme.radius_sm)
                                    .bg(theme.primary_soft.opacity(0.75))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(action_fg)
                                    .cursor_pointer()
                                    .on_mouse_down(crate::MouseButton::Left, |_, w, _| {
                                        w.prevent_default()
                                    })
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_click(move |_, window, cx| cb(window, cx))
                                    .child(action.label),
                            ),
                        )
                    }),
            )
            .when_some(self.on_dismiss, |el, handler| {
                el.child(
                    super::focus::tab_stop(div().id((self.id, "close")), true, &theme)
                        .flex()
                        .items_center()
                        .justify_center()
                        .p(px(4.))
                        .rounded(theme.radius_sm)
                        .cursor_pointer()
                        .on_mouse_down(crate::MouseButton::Left, |_, w, _| w.prevent_default())
                        .hover(|s| s.bg(theme.surface_hover))
                        .on_click(move |ev, window, cx| handler(ev, window, cx))
                        .child(
                            Icon::new(LucideIcon::X)
                                .size(IconSize::Sm)
                                .color(theme.muted_foreground),
                        ),
                )
            });
        crate::Refineable::refine(el.style(), &self.style);
        let card = el.with_animation(
            anim_id,
            Animation::new(ANIM_NORMAL).with_easing(ease_out_quint()),
            |el, delta| el.opacity(delta).mr(px(-24.0 * (1.0 - delta))),
        );
        if draggable {
            draggable_toast(drag_id, card).into_any_element()
        } else {
            card.into_any_element()
        }
    }
}

const STACK_PRIORITY: usize = 60;

/// Floating in-window notification stack rendered in a deferred overlay layer.
///
/// To present toast notifications as dedicated OS-level desktop popups instead, see
/// [`NativeToastManager`].
#[derive(IntoElement)]
pub struct ToastHost {
    toasts: Vec<ToastItem>,
    position: ToastPosition,
    style: StyleRefinement,
    on_dismiss: Option<Rc<dyn Fn(&u64, &mut Window, &mut App) + 'static>>,
}

/// Convenience constructor for [`ToastHost::new`].
pub fn toast_host(toasts: Vec<ToastItem>) -> ToastHost {
    ToastHost::new(toasts)
}

impl ToastHost {
    /// Creates a floating in-window stack for `toasts`.
    pub fn new(toasts: Vec<ToastItem>) -> Self {
        Self {
            toasts,
            position: ToastPosition::BottomRight,
            style: StyleRefinement::default(),
            on_dismiss: None,
        }
    }

    /// Sets the viewport corner where the toast stack anchors (default [`ToastPosition::BottomRight`]).
    pub fn position(mut self, position: ToastPosition) -> Self {
        self.position = position;
        self
    }

    /// Registers a callback invoked with the dismissed toast's `id`.
    ///
    /// Accepts `cx.listener(|this, id, window, cx| ...)` directly.
    pub fn on_dismiss(mut self, handler: impl Fn(&u64, &mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }
}

impl Styled for ToastHost {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ToastHost {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        if self.toasts.is_empty() {
            return div().into_any_element();
        }
        let mut stack = div().absolute().flex().flex_col().gap(px(10.));
        stack = match self.position {
            ToastPosition::BottomRight => stack.bottom(px(20.)).right(px(20.)),
            ToastPosition::TopRight => stack.top(px(20.)).right(px(20.)),
            ToastPosition::BottomLeft => stack.bottom(px(20.)).left(px(20.)),
            ToastPosition::TopLeft => stack.top(px(20.)).left(px(20.)),
        };

        for item in self.toasts {
            let toast_id = item.id;
            let mut toast = Toast::new(("gpui-toast", toast_id as usize), item);
            if let Some(ref handler) = self.on_dismiss {
                let handler = handler.clone();
                toast = toast.on_dismiss(move |_, window, cx| handler(&toast_id, window, cx));
            }
            stack = stack.child(toast);
        }

        crate::Refineable::refine(stack.style(), &self.style);
        deferred(stack).priority(STACK_PRIORITY).into_any_element()
    }
}

// ============================================================================
// Native OS Window Toasts (`WindowKind::PopUp`)
// ============================================================================

const NATIVE_TOAST_WIDTH: f32 = 356.0;
const NATIVE_TOAST_SLOT_HEIGHT: f32 = 82.0;

struct ActiveNativeToast {
    id: u64,
    size: Size<Pixels>,
    display_id: Option<DisplayId>,
    window: AnyWindowHandle,
    stacked: bool,
    timer: Option<crate::Task<()>>,
}

/// Configuration for a custom native OS toast window hosted by [`NativeToastManager::push_view`].
#[derive(Clone, Copy, Debug)]
pub struct NativeToastOptions {
    /// Logical window size (including any outer shadow bleed padding).
    pub size: Size<Pixels>,
    /// Target display; `None` anchors to the primary display.
    pub display_id: Option<DisplayId>,
    /// Optional per-toast override for automatic dismissal (`None` uses the manager default,
    /// `Some(None)` keeps the toast persistent, `Some(Some(d))` dismisses after `d`).
    pub auto_dismiss: Option<Option<Duration>>,
    /// Allow dragging this popup out of the automatic stack. Disabled by default.
    pub draggable: bool,
}

impl NativeToastOptions {
    /// Creates options for a native toast window of `size` using the manager's defaults.
    pub fn new(size: Size<Pixels>) -> Self {
        Self {
            size,
            display_id: None,
            auto_dismiss: None,
            draggable: false,
        }
    }

    /// Enables dragging the custom view. Child controls can prevent the default press to opt out.
    pub fn draggable(mut self, draggable: bool) -> Self {
        self.draggable = draggable;
        self
    }

    /// Anchors the toast to a specific display.
    pub fn display_id(mut self, display_id: Option<DisplayId>) -> Self {
        self.display_id = display_id;
        self
    }

    /// Overrides the manager's auto-dismiss duration (`None` keeps the toast persistent).
    pub fn auto_dismiss(mut self, duration: Option<Duration>) -> Self {
        self.auto_dismiss = Some(duration);
        self
    }
}

/// Computes screen-space origins for a stack of native toast windows anchored to a display corner.
///
/// Bottom corners grow upwards from `visible_bounds.bottom() - margin`; top corners grow downwards
/// from `visible_bounds.top() + margin`.
fn compute_native_toast_origins(
    position: ToastPosition,
    visible_bounds: Bounds<Pixels>,
    margin: Pixels,
    gap: Pixels,
    sizes: &[Size<Pixels>],
) -> Vec<Point<Pixels>> {
    let mut origins = Vec::with_capacity(sizes.len());
    let mut cursor = px(0.);
    for &toast_size in sizes {
        let x = match position {
            ToastPosition::BottomRight | ToastPosition::TopRight => {
                visible_bounds.origin.x + visible_bounds.size.width - toast_size.width - margin
            }
            ToastPosition::BottomLeft | ToastPosition::TopLeft => visible_bounds.origin.x + margin,
        };
        let y = match position {
            ToastPosition::BottomRight | ToastPosition::BottomLeft => {
                visible_bounds.origin.y + visible_bounds.size.height
                    - margin
                    - toast_size.height
                    - cursor
            }
            ToastPosition::TopRight | ToastPosition::TopLeft => {
                visible_bounds.origin.y + margin + cursor
            }
        };
        origins.push(point(x, y));
        cursor += toast_size.height + gap;
    }
    origins
}

struct NativeToastManagerInner {
    position: ToastPosition,
    max_visible: usize,
    auto_dismiss: Option<Duration>,
    margin: Pixels,
    gap: Pixels,
    active: Vec<ActiveNativeToast>,
    on_dismiss: Option<Rc<dyn Fn(u64, &mut App) + 'static>>,
}

/// Manages floating native OS notification windows ([`WindowKind::PopUp`]) anchored to a
/// screen corner.
///
/// Each toast opens in its own compact, non-focus-stealing OS popup window so:
/// - Toasts float above all desktop windows even outside a small parent app window.
/// - Zero invisible transparent capture area blocks mouse clicks to underlying windows.
/// - Works cleanly on composited (macOS, Windows, Wayland, X11) and non-composited desktops alike.
/// - Live-syncs with global [`Theme`] changes via `cx.refresh_windows()`.
#[derive(Clone)]
pub struct NativeToastManager {
    inner: Rc<RefCell<NativeToastManagerInner>>,
}

impl Default for NativeToastManager {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeToastManager {
    /// Creates a new [`NativeToastManager`] defaulting to bottom-right, max 4 simultaneous
    /// OS popups, and a 5-second auto-dismiss timer.
    pub fn new() -> Self {
        Self {
            inner: Rc::new(RefCell::new(NativeToastManagerInner {
                position: ToastPosition::BottomRight,
                max_visible: 4,
                auto_dismiss: Some(Duration::from_secs(5)),
                margin: px(20.),
                gap: px(4.),
                active: Vec::new(),
                on_dismiss: None,
            })),
        }
    }

    /// Sets the display corner where OS toast windows stack.
    pub fn position(&self, position: ToastPosition) -> &Self {
        self.inner.borrow_mut().position = position;
        self
    }

    /// Returns the currently configured [`ToastPosition`].
    pub fn current_position(&self) -> ToastPosition {
        self.inner.borrow().position
    }

    /// Sets the maximum simultaneous OS toast windows before the oldest is evicted (default `4`).
    pub fn max_visible(&self, max: usize) -> &Self {
        self.inner.borrow_mut().max_visible = max.max(1);
        self
    }

    /// Configures automatic dismissal after `duration` (`None` keeps toasts open until manually dismissed).
    pub fn auto_dismiss(&self, duration: Option<Duration>) -> &Self {
        self.inner.borrow_mut().auto_dismiss = duration;
        self
    }

    /// Returns the currently configured auto-dismiss duration.
    pub fn auto_dismiss_duration(&self) -> Option<Duration> {
        self.inner.borrow().auto_dismiss
    }

    /// Sets outer screen-edge margin in logical pixels (default `20px`).
    pub fn margin(&self, margin: Pixels) -> &Self {
        self.inner.borrow_mut().margin = margin;
        self
    }

    /// Sets vertical spacing between stacked OS toast windows in logical pixels (default `10px`).
    pub fn gap(&self, gap: Pixels) -> &Self {
        self.inner.borrow_mut().gap = gap;
        self
    }

    /// Registers a callback invoked whenever an OS toast window is dismissed (by click or timer).
    pub fn on_dismiss(&self, handler: impl Fn(u64, &mut App) + 'static) -> &Self {
        self.inner.borrow_mut().on_dismiss = Some(Rc::new(handler));
        self
    }

    /// Returns the number of currently open OS toast windows.
    pub fn active_count(&self) -> usize {
        self.inner.borrow().active.len()
    }

    /// Returns whether an OS toast window with `id` is currently open.
    pub fn contains(&self, id: u64) -> bool {
        self.inner.borrow().active.iter().any(|t| t.id == id)
    }

    /// Returns the currently open toast IDs in creation order, including manually placed popups.
    pub fn active_ids(&self) -> Vec<u64> {
        self.inner.borrow().active.iter().map(|t| t.id).collect()
    }

    /// Updates the root view of an open native toast window in place.
    ///
    /// Returns `true` if a toast with `id` was found and updated.
    pub fn update_view<V: 'static>(
        &self,
        id: u64,
        cx: &mut App,
        update: impl FnOnce(&mut V, &mut Window, &mut Context<V>),
    ) -> bool {
        let handle = self
            .inner
            .borrow()
            .active
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.window);
        let Some(handle) = handle else {
            return false;
        };
        handle
            .update(cx, |root, window, cx| {
                if let Ok(entity) = root.downcast::<V>() {
                    entity.update(cx, |view, cx| update(view, window, cx));
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false)
    }

    /// Opens a dedicated native OS [`WindowKind::PopUp`] window displaying `item`.
    pub fn push(
        &self,
        item: ToastItem,
        display_id: Option<DisplayId>,
        cx: &mut App,
    ) -> anyhow::Result<u64> {
        let toast_id = item.id;
        let toast_w = px(NATIVE_TOAST_WIDTH + 16.0);
        let extra_h = if item.action.is_some() { 26.0 } else { 0.0 };
        let toast_h = px(NATIVE_TOAST_SLOT_HEIGHT + 12.0 + extra_h);
        let is_busy = item.variant == ToastVariant::Busy;

        let mut options = NativeToastOptions::new(size(toast_w, toast_h))
            .display_id(display_id)
            .draggable(item.draggable);
        if is_busy {
            options = options.auto_dismiss(None);
        }

        let manager = self.clone();
        self.push_view(
            toast_id,
            options,
            move |_window, cx| cx.new(|_| ToastWindowView { item, manager }),
            cx,
        )
    }

    /// Opens a dedicated native OS [`WindowKind::PopUp`] window hosting a custom GPUI view.
    ///
    /// The window floats above other desktop windows (`always_on_top: true`), does not steal
    /// OS focus (`non_activating: true`, `focus: false`), skips the taskbar, and automatically
    /// participates in stack reflow until dragged out of the stack.
    pub fn push_view<V: Render + 'static>(
        &self,
        toast_id: u64,
        options: NativeToastOptions,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
        cx: &mut App,
    ) -> anyhow::Result<u64> {
        // If at capacity, evict the oldest toast window before opening the new one.
        let evicted = {
            let mut inner = self.inner.borrow_mut();
            if inner.active.len() >= inner.max_visible {
                Some(inner.active.remove(0))
            } else {
                None
            }
        };
        if let Some(old) = evicted {
            let _ = old.window.update(cx, |_, window, _| window.remove_window());
            if old.stacked {
                self.reflow(cx);
            }
        }

        let display = options
            .display_id
            .and_then(|id| cx.find_display(id))
            .or_else(|| cx.primary_display());
        let resolved_display_id = display.as_ref().map(|d| d.id());
        let visible_bounds = display
            .as_ref()
            .map(|d| d.visible_bounds())
            .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(1280.), px(800.))));

        let (position, margin, gap, auto_dismiss, existing_sizes) = {
            let inner = self.inner.borrow();
            let sizes: Vec<Size<Pixels>> = inner
                .active
                .iter()
                .filter(|t| t.stacked && t.display_id == resolved_display_id)
                .map(|t| t.size)
                .collect();
            (
                inner.position,
                inner.margin,
                inner.gap,
                options.auto_dismiss.unwrap_or(inner.auto_dismiss),
                sizes,
            )
        };

        let mut all_sizes = existing_sizes;
        all_sizes.push(options.size);
        let origin =
            compute_native_toast_origins(position, visible_bounds, margin, gap, &all_sizes)
                .pop()
                .unwrap_or_else(|| {
                    point(
                        visible_bounds.origin.x + margin,
                        visible_bounds.origin.y + margin,
                    )
                });

        let window_options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, options.size))),
            titlebar: None,
            focus: false,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            display_id: resolved_display_id,
            window_background: WindowBackgroundAppearance::Transparent,
            window_decorations: Some(WindowDecorations::Client),
            always_on_top: true,
            skip_taskbar: true,
            non_activating: true,
            window_corner_preference: WindowCornerPreference::DoNotRound,
            hide_window_border: true,
            ..Default::default()
        };

        let manager_for_close = self.clone();
        let handle = cx.open_window(window_options, move |window, cx| {
            if options.draggable {
                window.root_frame = Some(
                    cx.new(|_| {
                        drag::popup_frame(manager_for_close.clone(), toast_id, auto_dismiss)
                    })
                    .into(),
                );
            }
            window.on_window_should_close(cx, move |_, cx| {
                manager_for_close.detach_entry(toast_id, cx);
                true
            });
            build(window, cx)
        })?;

        self.inner.borrow_mut().active.push(ActiveNativeToast {
            id: toast_id,
            size: options.size,
            display_id: resolved_display_id,
            window: handle.into(),
            stacked: true,
            timer: None,
        });

        self.schedule_dismiss(toast_id, auto_dismiss, cx);
        Ok(toast_id)
    }

    fn schedule_dismiss(&self, id: u64, delay: Option<Duration>, cx: &mut App) {
        let Some(delay) = delay else { return };
        let manager = Rc::downgrade(&self.inner);
        if let Some(toast) = self
            .inner
            .borrow_mut()
            .active
            .iter_mut()
            .find(|t| t.id == id)
        {
            toast.timer = Some(cx.spawn(async move |cx| {
                cx.background_executor().timer(delay).await;
                if let Some(inner) = manager.upgrade() {
                    cx.update(|cx| Self { inner }.dismiss(id, cx));
                }
            }));
        }
    }

    fn begin_drag(&self, id: u64, cx: &mut App) {
        let was_stacked = {
            let mut inner = self.inner.borrow_mut();
            let Some(toast) = inner.active.iter_mut().find(|t| t.id == id) else {
                return;
            };
            toast.timer = None;
            std::mem::replace(&mut toast.stacked, false)
        };
        if was_stacked {
            self.reflow(cx);
        }
    }

    /// Recalculates and updates the screen position of every automatically placed toast so
    /// the stack closes any gaps left by dismissed or evicted toasts.
    pub fn reflow(&self, cx: &mut App) {
        let (position, margin, gap, snapshot) = {
            let inner = self.inner.borrow();
            let snapshot: Vec<(Option<DisplayId>, Size<Pixels>, AnyWindowHandle)> = inner
                .active
                .iter()
                .filter(|t| t.stacked)
                .map(|t| (t.display_id, t.size, t.window))
                .collect();
            (inner.position, inner.margin, inner.gap, snapshot)
        };
        if snapshot.is_empty() {
            return;
        }
        let mut seen_displays: Vec<Option<DisplayId>> = Vec::new();
        for (display_id, _, _) in &snapshot {
            if !seen_displays.contains(display_id) {
                seen_displays.push(*display_id);
            }
        }
        for display_id in seen_displays {
            let Some(display) = display_id
                .and_then(|id| cx.find_display(id))
                .or_else(|| cx.primary_display())
            else {
                continue;
            };
            let group: Vec<(Size<Pixels>, AnyWindowHandle)> = snapshot
                .iter()
                .filter(|(d, _, _)| *d == display_id)
                .map(|(_, sz, handle)| (*sz, *handle))
                .collect();
            let sizes: Vec<Size<Pixels>> = group.iter().map(|(sz, _)| *sz).collect();
            let origins = compute_native_toast_origins(
                position,
                display.visible_bounds(),
                margin,
                gap,
                &sizes,
            );
            let display_origin = display.bounds().origin;
            for ((_, handle), origin) in group.into_iter().zip(origins) {
                let offset = origin - display_origin;
                let _ = handle.update(cx, |_, window, _| {
                    window.move_on_display(display.as_ref(), offset);
                });
            }
        }
    }

    /// Removes tracking for `id` without calling `remove_window()` on it (for handlers already
    /// closing the window directly), reflows remaining toasts, and invokes `on_dismiss`.
    pub fn detach(&self, id: u64, cx: &mut App) {
        self.detach_entry(id, cx);
    }

    fn detach_entry(&self, id: u64, cx: &mut App) -> Option<AnyWindowHandle> {
        let (entry, on_dismiss) = {
            let mut inner = self.inner.borrow_mut();
            let index = inner.active.iter().position(|t| t.id == id)?;
            (inner.active.remove(index), inner.on_dismiss.clone())
        };
        if entry.stacked {
            self.reflow(cx);
        }
        if let Some(cb) = on_dismiss {
            cx.defer(move |cx| cb(id, cx));
        }
        Some(entry.window)
    }

    /// Dismisses the native OS toast window matching `id` if it is still open.
    pub fn dismiss(&self, id: u64, cx: &mut App) {
        if let Some(handle) = self.detach_entry(id, cx) {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    }

    /// Closes every currently open native OS toast window.
    pub fn dismiss_all(&self, cx: &mut App) {
        let entries: Vec<ActiveNativeToast> = {
            let mut inner = self.inner.borrow_mut();
            std::mem::take(&mut inner.active)
        };
        for entry in entries {
            let _ = entry
                .window
                .update(cx, |_, window, _| window.remove_window());
        }
    }
}

/// Root GPUI view hosted inside a dedicated native OS [`WindowKind::PopUp`] toast window.
pub struct ToastWindowView {
    item: ToastItem,
    manager: NativeToastManager,
}

impl Render for ToastWindowView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (accent, icon, spinning) = toast_accent(self.item.variant, &theme);
        let toast_id = self.item.id;
        let manager = self.manager.clone();
        let hover_bg = theme.surface_hover;
        let icon_el = if spinning {
            Icon::new(icon).size(IconSize::Lg).color(accent).spin()
        } else {
            Icon::new(icon).size(IconSize::Lg).color(accent)
        };

        div()
            .id(("native-toast-win", toast_id as usize))
            .size_full()
            .px(px(8.))
            .pt(px(4.))
            .pb(px(8.))
            .bg(transparent_black())
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.))
                    .p(px(14.))
                    .rounded(theme.radius_lg)
                    .bg(theme.popover)
                    .border_1()
                    .border_color(theme.input_border)
                    .when(theme.elevation_shadows, |d| d.shadow_md())
                    .child(
                        // Left semantic accent stripe + icon
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(div().w(px(3.)).h(px(46.)).rounded_full().bg(accent))
                            .child(icon_el),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.popover_foreground)
                                    .truncate()
                                    .child(self.item.title.clone()),
                            )
                            .when_some(self.item.description.clone(), |el, desc| {
                                el.child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(theme.muted_foreground)
                                        .truncate()
                                        .child(desc),
                                )
                            })
                            .when_some(self.item.action.clone(), |el, action| {
                                let act_hover = theme.primary_soft;
                                let act_fg = theme.primary;
                                let cb = action.on_click;
                                el.child(
                                    div().pt(px(3.)).child(
                                        div()
                                            .id(("native-toast-action", toast_id as usize))
                                            .flex()
                                            .items_center()
                                            .px(px(8.))
                                            .py(px(2.))
                                            .rounded(theme.radius_sm)
                                            .bg(theme.primary_soft.opacity(0.75))
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(act_fg)
                                            .cursor_pointer()
                                            .on_mouse_down(crate::MouseButton::Left, |_, w, _| {
                                                w.prevent_default()
                                            })
                                            .hover(move |s| s.bg(act_hover))
                                            .on_click(move |_, window, cx| cb(window, cx))
                                            .child(action.label),
                                    ),
                                )
                            }),
                    )
                    .child(
                        super::focus::tab_stop(div().id("native-toast-close"), true, &theme)
                            .flex()
                            .items_center()
                            .justify_center()
                            .p(px(4.))
                            .rounded(theme.radius_sm)
                            .cursor_pointer()
                            .on_mouse_down(crate::MouseButton::Left, |_, w, _| w.prevent_default())
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(move |_, window, cx| {
                                // Detach tracking first, then close `window` directly to avoid
                                // re-entrantly borrowing this window handle through `cx`.
                                manager.detach_entry(toast_id, cx);
                                window.remove_window();
                            })
                            .child(
                                Icon::new(LucideIcon::X)
                                    .size(IconSize::Sm)
                                    .color(theme.muted_foreground),
                            ),
                    ),
            )
            .with_animation(
                ("native-toast-enter", toast_id as usize),
                Animation::new(ANIM_NORMAL).with_easing(ease_out_quint()),
                |el, delta| el.opacity(delta),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        MouseButton::Left, TestAppContext, VisualTestContext, components::init_components,
    };
    use std::cell::Cell;

    fn popup(manager: &NativeToastManager, id: u64, cx: &TestAppContext) -> VisualTestContext {
        let handle = manager
            .inner
            .borrow()
            .active
            .iter()
            .find(|t| t.id == id)
            .unwrap()
            .window;
        VisualTestContext::from_window(handle, cx)
    }

    #[gpui::test]
    fn native_toast_drag_frees_slot_and_preserves_clicks(cx: &mut TestAppContext) {
        struct Card(Rc<Cell<usize>>);
        impl Render for Card {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let clicks = self.0.clone();
                div()
                    .id("card")
                    .size_full()
                    .on_click(move |_, _, _| clicks.set(clicks.get() + 1))
            }
        }
        let clicks = Rc::new(Cell::new(0));
        let manager = NativeToastManager::new();
        manager.auto_dismiss(None);
        let push = |id, cx: &mut App| {
            manager
                .push_view(
                    id,
                    NativeToastOptions::new(size(px(300.), px(80.))).draggable(id != 1),
                    |_, cx| cx.new(|_| Card(clicks.clone())),
                    cx,
                )
                .unwrap();
        };
        cx.update(|cx| {
            init_components(cx);
            for id in 1..=3 {
                push(id, cx);
            }
        });
        cx.run_until_parked();
        let mut first = popup(&manager, 1, cx);
        let mut middle = popup(&manager, 2, cx);
        let mut last = popup(&manager, 3, cx);
        let origin = |v: &mut VisualTestContext| v.update(|w, _| w.bounds().origin);
        let slots = [origin(&mut first), origin(&mut middle), origin(&mut last)];
        let p = point(px(90.), px(35.));
        let delta = point(px(-440.), px(-60.));
        first.simulate_mouse_down(p, Left, Default::default());
        first.simulate_mouse_move(p + delta, Left, Default::default());
        first.simulate_mouse_up(p + delta, Left, Default::default());
        assert_eq!(origin(&mut first), slots[0], "fixed by default");
        middle.simulate_mouse_down(p, Left, Default::default());
        middle.simulate_mouse_move(p + point(px(2.), px(1.)), Left, Default::default());
        middle.simulate_mouse_up(p, Left, Default::default());
        assert_eq!(clicks.get(), 1);
        assert_eq!(origin(&mut last), slots[2]);

        middle.simulate_mouse_down(p, Left, Default::default());
        middle.simulate_mouse_move(p + delta, Left, Default::default());
        assert_eq!(origin(&mut middle), slots[1] + delta);
        assert_eq!(origin(&mut last), slots[1], "gap closes during drag");
        // The popup followed the pointer. Release over the same clickable content.
        middle.simulate_mouse_up(p, Left, Default::default());
        assert_eq!(clicks.get(), 1, "a drag must not activate the card");
        cx.update(|cx| {
            push(4, cx);
            assert!(manager.update_view::<Card>(2, cx, |_, _, cx| cx.notify()));
        });
        assert_eq!(origin(&mut popup(&manager, 4, cx)), slots[2]);
        cx.update(|cx| manager.dismiss(1, cx));
        assert_eq!(origin(&mut last), slots[0]);
        assert_eq!(origin(&mut middle), slots[1] + delta);
        assert_eq!(manager.active_ids(), vec![2, 3, 4]);
        middle.simulate_click(p, Default::default());
        assert_eq!(clicks.get(), 2);
        cx.update(|cx| manager.dismiss_all(cx));
        assert_eq!(cx.read(|cx| cx.windows().len()), 0);
    }

    #[gpui::test]
    fn in_window_toast_leaves_the_stack_and_tracks_the_grab_point(cx: &mut TestAppContext) {
        struct Cards;
        impl Render for Cards {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let card = |id: &'static str| {
                    draggable_toast(
                        id,
                        div()
                            .w(px(220.))
                            .h(px(60.))
                            .debug_selector(move || id.into()),
                    )
                };
                div().size_full().child(
                    div()
                        .absolute()
                        .bottom(px(15.))
                        .right(px(15.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(card("upper"))
                        .child(card("lower")),
                )
            }
        }
        let (_, v) = cx.add_window_view(|_, _| Cards);
        v.run_until_parked();
        let lower = v.debug_bounds("lower").unwrap();
        let upper = v.debug_bounds("upper").unwrap();
        let p = lower.origin + point(px(92.), px(40.));
        let q = point(px(180.), px(240.));
        v.simulate_mouse_down(p, Left, Default::default());
        v.simulate_mouse_move(q, Left, Default::default());
        v.simulate_mouse_up(q, Left, Default::default());
        assert_ne!(upper, lower);
        assert_eq!(v.debug_bounds("upper").unwrap(), lower);
        let moved = v.debug_bounds("lower").unwrap();
        assert_eq!(moved.origin, q - (p - lower.origin));
        assert_eq!(moved.size, lower.size);
        v.simulate_mouse_down(q, Left, Default::default());
        v.simulate_mouse_move(point(px(-100.), px(-200.)), Left, Default::default());
        v.simulate_mouse_up(Point::default(), Left, Default::default());
        assert_eq!(v.debug_bounds("lower").unwrap().origin, Point::default());
        assert_eq!(v.debug_bounds("upper").unwrap(), lower);
    }

    #[gpui::test]
    fn native_toast_action_and_close_keep_their_clicks(cx: &mut TestAppContext) {
        let manager = NativeToastManager::new();
        let clicks = Rc::new(Cell::new(0));
        let count = clicks.clone();
        cx.update(|cx| {
            init_components(cx);
            let item = ToastItem::new(1, "Saved")
                .draggable(true)
                .description("file.txt")
                .action("Show file", move |_, _| count.set(count.get() + 1));
            manager.push(item, None, cx).unwrap();
        });
        cx.run_until_parked();
        let mut toast = popup(&manager, 1, cx);
        let bounds = toast.update(|w, _| w.bounds());
        let action = point(px(100.), px(83.));
        toast.simulate_mouse_down(action, Left, Default::default());
        toast.simulate_mouse_move(point(px(110.), px(83.)), Left, Default::default());
        toast.simulate_mouse_up(action, Left, Default::default());
        assert_eq!(clicks.get(), 1);
        assert_eq!(bounds, toast.update(|w, _| w.bounds()));
        toast.simulate_click(point(px(338.), px(58.)), Default::default());
        assert!(!manager.contains(1));
    }

    #[gpui::test]
    fn native_toast_drag_pauses_timeout_and_clamps_to_work_area(cx: &mut TestAppContext) {
        let manager = NativeToastManager::new();
        cx.update(|cx| {
            init_components(cx);
            manager
                .push(ToastItem::new(1, "Saved").draggable(true), None, cx)
                .unwrap();
        });
        cx.run_until_parked();
        let mut toast = popup(&manager, 1, cx);
        let p = point(px(30.), px(40.));
        toast.simulate_mouse_down(p, Left, Default::default());
        toast.simulate_mouse_move(point(px(-3000.), px(-3000.)), Left, Default::default());
        assert_eq!(toast.update(|w, _| w.bounds().origin), Point::default());
        cx.background_executor.advance_clock(Duration::from_secs(6));
        assert!(manager.contains(1));
        toast.simulate_mouse_up(p, Left, Default::default());
        cx.background_executor.advance_clock(Duration::from_secs(4));
        assert!(manager.contains(1));
        cx.background_executor.advance_clock(Duration::from_secs(1));
        assert!(!manager.contains(1));
    }

    #[test]
    fn compute_native_toast_origins_grows_upwards_from_bottom_right_and_reflows() {
        let visible = Bounds::new(point(px(0.), px(0.)), size(px(1920.), px(1040.)));
        let margin = px(20.);
        let gap = px(10.);
        let sizes = vec![
            size(px(360.), px(80.)),
            size(px(360.), px(96.)),
            size(px(360.), px(80.)),
        ];

        let origins =
            compute_native_toast_origins(ToastPosition::BottomRight, visible, margin, gap, &sizes);
        // x = 1920 - 360 - 20 = 1540
        // y[0] = 1040 - 20 - 80 = 940
        // y[1] = 1040 - 20 - 96 - (80 + 10) = 834
        // y[2] = 1040 - 20 - 80 - (80 + 10 + 96 + 10) = 744
        assert_eq!(
            origins,
            vec![
                point(px(1540.), px(940.)),
                point(px(1540.), px(834.)),
                point(px(1540.), px(744.)),
            ]
        );

        // Dismissing the bottom toast shifts the remaining two down cleanly.
        let after_dismiss_bottom = compute_native_toast_origins(
            ToastPosition::BottomRight,
            visible,
            margin,
            gap,
            &sizes[1..],
        );
        assert_eq!(
            after_dismiss_bottom,
            vec![point(px(1540.), px(924.)), point(px(1540.), px(834.))]
        );
    }

    #[test]
    fn compute_native_toast_origins_respects_top_left_and_non_zero_display_origin() {
        let visible = Bounds::new(point(px(1920.), px(40.)), size(px(1280.), px(760.)));
        let origins = compute_native_toast_origins(
            ToastPosition::TopLeft,
            visible,
            px(16.),
            px(8.),
            &[size(px(300.), px(70.)), size(px(300.), px(90.))],
        );
        assert_eq!(
            origins,
            vec![point(px(1936.), px(56.)), point(px(1936.), px(134.))]
        );
    }
}
