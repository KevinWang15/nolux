//! The "Eclipse Dial": Nolux's signature countdown visual, painted directly with GPUI paths.
//!
//! The remaining idle time is shown twice, in one coherent metaphor:
//! - an outer progress arc that drains clockwise from 12 o'clock, and
//! - a moon that slides across the sun; when the countdown reaches zero the eclipse becomes
//!   total, which is exactly the moment Nolux takes the displays to 0 nit.
//!
//! The corona brightens as the eclipse deepens (as it does in a real total eclipse), and
//! gently breathes while Nolux is actively monitoring.

use gpui::{
    canvas, point, prelude::*, px, Bounds, Hsla, IntoElement, LineCap, LineJoin, PathBuilder,
    PathStyle, Pixels, Point, StrokeOptions, Window,
};
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
pub(super) struct EclipseDial {
    /// Remaining fraction of the countdown in `0.0..=1.0` (`0.0` = total eclipse).
    pub fraction: f32,
    pub accent: Hsla,
    pub track: Hsla,
    pub tick: Hsla,
    pub face: Hsla,
    pub moon: Hsla,
    /// Breathing phase in `0.0..1.0`; ignored unless `live`.
    pub breathe_phase: f32,
    pub live: bool,
}

impl EclipseDial {
    pub fn render(self, diameter: f32) -> impl IntoElement {
        canvas(|_, _, _| {}, move |bounds, _, window, _| self.paint(bounds, window))
            .size(px(diameter))
            .flex_shrink_0()
    }

    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let center = bounds.center();
        let diameter = bounds.size.width.as_f32().min(bounds.size.height.as_f32());
        let r_outer = diameter * 0.5;
        let r_track = r_outer - 11.0;
        let r_sun = r_outer * 0.34;
        let r_moon = r_sun + 1.0;
        let fraction = self.fraction.clamp(0.0, 1.0);
        let depth = 1.0 - fraction;

        // Watch-face style minute ticks (60 minor, 12 major).
        let mut minor = stroke_builder(1.0, LineCap::Butt);
        let mut major = stroke_builder(1.6, LineCap::Round);
        for i in 0..60 {
            let theta = i as f32 / 60.0 * TAU;
            let (sin, cos) = theta.sin_cos();
            let is_major = i % 5 == 0;
            let (inner, builder) = if is_major {
                (r_outer - 6.5, &mut major)
            } else {
                (r_outer - 4.0, &mut minor)
            };
            builder.move_to(polar(center, inner, sin, cos));
            builder.line_to(polar(center, r_outer - 1.0, sin, cos));
        }
        paint(window, minor, self.tick.opacity(0.22));
        paint(window, major, self.tick.opacity(0.48));

        // Inner face darkens the area behind the sun so the corona reads clearly.
        fill_circle(window, center, r_track - 6.0, self.face);

        // Track + draining progress arc with a glowing leading bead.
        let mut track = stroke_builder(3.5, LineCap::Round);
        add_circle(&mut track, center, r_track);
        paint(window, track, self.track);

        if fraction > 0.002 {
            let mut arc = stroke_builder(3.5, LineCap::Round);
            add_arc(&mut arc, center, r_track, fraction);
            paint(window, arc, self.accent);

            let theta = fraction * TAU;
            let bead = polar(center, r_track, theta.sin(), theta.cos());
            fill_circle(window, bead, 7.0, self.accent.opacity(0.18));
            fill_circle(window, bead, 3.4, self.accent);
        }

        // Corona: soft stacked halo that strengthens as the eclipse deepens.
        let breathe = if self.live {
            0.86 + 0.14 * (self.breathe_phase * TAU).sin()
        } else {
            1.0
        };
        let corona = (0.28 + 0.72 * depth) * breathe;
        for (grow, alpha) in [(17.0, 0.045), (11.0, 0.08), (6.5, 0.13), (3.0, 0.2)] {
            fill_circle(window, center, r_sun + grow, self.accent.opacity(alpha * corona));
        }

        // Sun, then the moon sliding in from the lower-right (crescent stays upper-left,
        // matching the Nolux "Total Eclipse" logo).
        fill_circle(window, center, r_sun, self.accent);
        // Keep the moon inside the dark face at its furthest position (r_sun * 2.08 + 1 ≈ face).
        let offset = r_sun * 1.08 * fraction;
        let moon_center = point(
            center.x + px(offset * std::f32::consts::FRAC_1_SQRT_2),
            center.y + px(offset * std::f32::consts::FRAC_1_SQRT_2),
        );
        fill_circle(window, moon_center, r_moon, self.moon);

        // Diamond-ring limb glow appears only near totality.
        let ring_strength = ((depth - 0.82) / 0.18).clamp(0.0, 1.0);
        if ring_strength > 0.0 {
            let mut ring = stroke_builder(1.4, LineCap::Round);
            add_circle(&mut ring, moon_center, r_moon + 0.6);
            paint(window, ring, self.accent.opacity(0.75 * ring_strength * breathe));
        }
    }
}

fn polar(center: Point<Pixels>, radius: f32, sin: f32, cos: f32) -> Point<Pixels> {
    point(center.x + px(radius * sin), center.y - px(radius * cos))
}

fn stroke_builder(width: f32, cap: LineCap) -> PathBuilder {
    PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
        line_width: width,
        line_cap: cap,
        line_join: LineJoin::Round,
        ..Default::default()
    }))
}

fn add_circle(builder: &mut PathBuilder, center: Point<Pixels>, radius: f32) {
    let radii = point(px(radius), px(radius));
    builder.move_to(point(center.x + px(radius), center.y));
    builder.arc_to(radii, px(0.), false, true, point(center.x - px(radius), center.y));
    builder.arc_to(radii, px(0.), false, true, point(center.x + px(radius), center.y));
    builder.close();
}

/// Clockwise arc starting at 12 o'clock covering `fraction` of a full turn.
fn add_arc(builder: &mut PathBuilder, center: Point<Pixels>, radius: f32, fraction: f32) {
    if fraction >= 0.999 {
        add_circle(builder, center, radius);
        return;
    }
    let theta = fraction * TAU;
    let radii = point(px(radius), px(radius));
    builder.move_to(polar(center, radius, 0.0, 1.0));
    builder.arc_to(
        radii,
        px(0.),
        fraction > 0.5,
        true,
        polar(center, radius, theta.sin(), theta.cos()),
    );
}

fn fill_circle(window: &mut Window, center: Point<Pixels>, radius: f32, color: Hsla) {
    let mut builder = PathBuilder::fill();
    add_circle(&mut builder, center, radius);
    paint(window, builder, color);
}

fn paint(window: &mut Window, builder: PathBuilder, color: Hsla) {
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}
