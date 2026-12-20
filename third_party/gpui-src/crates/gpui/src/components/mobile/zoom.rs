use super::motion::measure;
use crate::components::{ActiveTheme, Button};
use crate::icons::LucideIcon;
use crate::{
    AnyElement, App, Bounds, ElementId, IntoElement, ParentElement, Pixels, Point, RenderOnce,
    TouchPhase, Window, div, prelude::*, px,
};

struct Zoom {
    scale: f32,
    offset: Point<Pixels>,
    pinch_center: Option<Point<Pixels>>,
}
impl Zoom {
    fn constrain(&mut self, b: Bounds<Pixels>) {
        let limit = b.size.map(|v| v * ((self.scale - 1.) * 0.5));
        self.offset.x = self.offset.x.clamp(-limit.width, limit.width);
        self.offset.y = self.offset.y.clamp(-limit.height, limit.height);
    }
    fn focus(&mut self, b: Bounds<Pixels>, p: Point<Pixels>, scale: f32) {
        // Keep the point under the fingers stationary while scaling.
        let anchor = p - b.center();
        self.offset = anchor - (anchor - self.offset) * (scale / self.scale);
        self.scale = scale;
        self.constrain(b);
    }
}

/// A clipped canvas for scalable children such as a full-size image or SVG.
/// Double tap or pinch to zoom, then pan with GPUI's normal scroll momentum.
/// Children lay out in the enlarged bounds, so text stays at its usual font size.
#[derive(IntoElement)]
pub struct ZoomableView {
    id: ElementId,
    max: f32,
    controls: bool,
    children: Vec<AnyElement>,
}
/// Initially fits the contents to the available space.
pub fn zoomable_view(id: impl Into<ElementId>) -> ZoomableView {
    ZoomableView {
        id: id.into(),
        max: 4.,
        controls: false,
        children: Vec::new(),
    }
}
impl ZoomableView {
    /// Maximum multiple of the fitted size.
    pub fn max_zoom(mut self, max: f32) -> Self {
        if max.is_finite() {
            self.max = max.max(1.);
        }
        self
    }
    /// Show zoom buttons for users without a pinch gesture.
    pub fn controls(mut self, visible: bool) -> Self {
        self.controls = visible;
        self
    }
}
impl ParentElement for ZoomableView {
    fn extend(&mut self, c: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(c)
    }
}
impl RenderOnce for ZoomableView {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let (bounds, probe) = measure(&self.id, w, cx);
        let state = w.use_keyed_state((self.id.clone(), "zoom"), cx, |_, _| Zoom {
            scale: 1.,
            offset: Point::default(),
            pinch_center: None,
        });
        let max = self.max;
        let (scale, offset) = state.update(cx, |z, _| {
            z.scale = z.scale.min(max);
            z.constrain(bounds);
            (z.scale, z.offset)
        });
        let size = bounds.size.map(|v| v * scale);
        let origin = bounds.size.map(|v| v * ((1. - scale) * 0.5));
        let pan = state.clone();
        let pinch = state.clone();
        let zoom = move |p: Point<Pixels>, factor: f32, cx: &mut App| {
            state.update(cx, |z, cx| {
                z.focus(bounds, p, (z.scale * factor).clamp(1., max));
                cx.notify();
            })
        };
        let tap = zoom.clone();
        let mut root = div()
            .id(self.id)
            .relative()
            .size_full()
            .overflow_hidden()
            .child(probe)
            .child(
                div()
                    .id("canvas")
                    .absolute()
                    .top(origin.height + offset.y)
                    .left(origin.width + offset.x)
                    .w(size.width)
                    .h(size.height)
                    .children(self.children)
                    .on_click(move |e, _, cx| {
                        if e.click_count() == 2 {
                            tap(e.position(), if scale > 1. { 1. / scale } else { 2. }, cx)
                        }
                    }),
            )
            .on_pinch(move |e, w, cx| {
                pinch.update(cx, |z, cx| {
                    // Translate with the midpoint before scaling. If only one
                    // finger moves, the image stays fixed under the other.
                    if e.phase == TouchPhase::Moved
                        && let Some(previous) = z.pinch_center
                    {
                        z.offset += e.position - previous;
                    }
                    z.pinch_center = matches!(e.phase, TouchPhase::Started | TouchPhase::Moved)
                        .then_some(e.position);
                    z.focus(
                        bounds,
                        e.position,
                        (z.scale * (1. + e.delta)).clamp(1., max),
                    );
                    cx.notify();
                });
                w.prevent_default();
                cx.stop_propagation();
            })
            .custom_scroll(
                pan.entity_id(),
                move |_, _| scale > 1.,
                move |e, w, cx| {
                    let delta = w.concurrent_scroll_delta(e, px(22.));
                    pan.update(cx, |z, cx| {
                        z.offset += delta;
                        z.constrain(bounds);
                        cx.notify();
                    });
                },
            );
        if self.controls {
            let t = cx.theme();
            let minus = zoom.clone();
            root = root.child(
                div()
                    .absolute()
                    .bottom(px(12.))
                    .right(px(12.))
                    .rounded(px(12.))
                    .bg(t.surface)
                    .shadow_sm()
                    .flex()
                    .items_center()
                    .text_size(px(13.))
                    .child(
                        Button::icon("out", LucideIcon::Minus)
                            .w(px(44.))
                            .h(px(44.))
                            .disabled(scale <= 1.)
                            .on_click(move |_, _, cx| minus(bounds.center(), 0.5, cx)),
                    )
                    .child(format!("{:.0}%", scale * 100.))
                    .child(
                        Button::icon("in", LucideIcon::Plus)
                            .w(px(44.))
                            .h(px(44.))
                            .disabled(scale >= max)
                            .on_click(move |_, _, cx| zoom(bounds.center(), 2., cx)),
                    ),
            );
        }
        root
    }
}
