//! Countdown and two small vector gauges for the resident focus slot.
use crate::{
    app::{Phase, Pomo},
    paint::{self, Card, H},
    theme::{self, W},
};
use eframe::egui::{self, Color32};
use std::{f32::consts::TAU, sync::OnceLock};

pub(crate) const WIDTH: f32 = 68.;
pub(crate) const LYRIC_WIDTH: f32 = 60.;
type Point = (f32, f32);

fn silhouette() -> &'static [Point] {
    static CURVE: OnceLock<Vec<Point>> = OnceLock::new();
    CURVE.get_or_init(|| {
        let mut points = Vec::with_capacity(49);
        for n in 0..48 {
            let (sy, cx) = (TAU * n as f32 / 48.).sin_cos();
            let dimple = if sy < 0. {
                1.6 * (-sy).powi(5) * (-16. * cx * cx).exp()
            } else {
                0.
            };
            points.push((10.2 * cx * (1. - 0.075 * sy), 8.75 * sy + dimple + 0.35));
        }
        points.push(points[0]);
        points
    })
}

#[cfg(test)]
fn tomato_outline(x: f32, y: f32) -> Vec<Point> {
    silhouette().iter().map(|p| (p.0 + x, p.1 + y)).collect()
}

fn liquid(contour: &[Point], fraction: f32, phase: f32) -> Vec<Point> {
    if !(fraction > 0.) || contour.len() < 4 {
        return Vec::new();
    }
    if fraction >= 1. {
        return contour.to_vec();
    }
    let (top, bottom) = contour.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| {
        (lo.min(p.1), hi.max(p.1))
    });
    let surface = bottom - (bottom - top) * fraction;
    let cross = |a: Point, b: Point| (a.0 + (b.0 - a.0) * (surface - a.1) / (b.1 - a.1), surface);
    // Traverse from the first submerged vertex. The only edge not following
    // the fruit is the water line joining the exit and entry intersections.
    let Some(start) = contour.iter().position(|p| p.1 >= surface) else {
        return Vec::new();
    };
    let count = contour.len() - 1;
    let mut submerged = Vec::with_capacity(count + 9);
    let mut exit = None;
    for n in 0..count {
        let a = contour[(start + n) % count];
        let b = contour[(start + n + 1) % count];
        match (a.1 >= surface, b.1 >= surface) {
            (true, true) => submerged.push(a),
            (true, false) => {
                submerged.push(a);
                let edge = cross(a, b);
                submerged.push(edge);
                exit = Some(edge);
            }
            (false, true) => {
                let entry = cross(a, b);
                if let Some((x, _)) = exit.take() {
                    for step in 1..8 {
                        let k = step as f32 / 8.;
                        let amplitude = 0.9 * fraction * (1. - fraction);
                        let wave = (phase * 1.2 + 5.5 * k).sin() * (std::f32::consts::PI * k).sin();
                        submerged.push((
                            x + (entry.0 - x) * k,
                            (surface + wave * amplitude).clamp(top, bottom),
                        ));
                    }
                }
                submerged.push(entry);
            }
            _ => {}
        }
    }
    submerged
}

fn tomato(c: &Card, x: f32, y: f32, fraction: f32, phase: f32) {
    let to_screen = |p: Point| c.pos(x + 0.82 * p.0, y + 0.82 * p.1);
    let berry = silhouette();
    let rim = berry[..berry.len() - 1]
        .iter()
        .copied()
        .map(to_screen)
        .collect::<Vec<_>>();
    let ink = theme::RED_TOP;
    c.painter.add(egui::Shape::convex_polygon(
        rim,
        paint::mix(theme::CARD, ink, 0.11),
        egui::Stroke::new(c.s * 0.9, paint::mix(ink, theme::WHITE, 0.10)),
    ));
    let water = liquid(berry, fraction, phase);
    if water.len() > 2 {
        // Use a fan so a small dip in the water line remains visible.
        let mut mesh = egui::Mesh::default();
        let avg = water
            .iter()
            .fold((0., 0.), |(sx, sy), p| (sx + p.0, sy + p.1));
        mesh.colored_vertex(
            to_screen((avg.0 / water.len() as f32, avg.1 / water.len() as f32)),
            ink,
        );
        for &vertex in &water {
            mesh.colored_vertex(to_screen(vertex), ink);
        }
        for n in 0..water.len() {
            mesh.add_triangle(0, 1 + n as u32, 1 + ((n + 1) % water.len()) as u32);
        }
        c.painter.add(egui::Shape::mesh(mesh));
    }
    let stem = (x, y - 5.35);
    let tip = (x + 0.8 + 0.28 * (phase * 0.9).sin(), y - 8.6);
    c.seg(stem, tip, 0.95, theme::SOFT_GREEN);
    c.poly(
        &[(x - 4.3, y - 7.8), stem, (x - 1.8, y - 4.4)],
        theme::SOFT_GREEN,
    );
    c.poly(
        &[(x + 4.4, y - 7.4), stem, (x + 1.9, y - 4.2)],
        theme::SOFT_GREEN,
    );
}

pub(crate) fn tea(c: &Card, x: f32, y: f32, fill: f32, phase: f32) {
    let glaze = Color32::from_rgb(246, 241, 232);
    c.arc(x + 4.5, y + 0.8, 2.7, -1.75, 1.82, 1.12, glaze);
    c.fill(x - 5.6, y - 1.4, 9.9, 7.6, 2.8, glaze);
    c.fill(
        x - 4.6,
        y - 1.05,
        7.9,
        1.8,
        0.9,
        paint::mix(theme::CARD, Color32::from_rgb(226, 169, 85), fill),
    );
    c.seg((x - 6.1, y + 7.4), (x + 6.2, y + 7.4), 0.85, glaze);
    for offset in [-2.5_f32, 1.65] {
        let sway = (phase + offset).sin() * 0.55;
        c.path(
            &[
                (x + offset, y - 3.4),
                (x + offset + 0.6 + sway, y - 5.2),
                (x + offset - sway, y - 7.4),
            ],
            0.72,
            paint::alpha(glaze, 0.7),
        );
    }
}

/// Paint elapsed time inside the existing handle. Rest and focus share the card's phase colors.
pub(crate) fn strip_progress(painter: &egui::Painter, panel: egui::Rect, side: bool, pomo: &Pomo, total: f32) -> bool {
    if total <= 0. || (!pomo.running && pomo.remaining >= total) {
        return false;
    }
    let elapsed = (1. - pomo.remaining / total).clamp(0., 1.);
    let inner = panel.shrink(1. / painter.pixels_per_point());
    let mut fill = inner;
    if side {
        fill.max.y = inner.top() + inner.height() * elapsed;
    } else {
        fill.max.x = inner.left() + inner.width() * elapsed;
    }
    if fill.is_positive() {
        let ink = match pomo.phase { Phase::Focus => theme::RED_TOP, Phase::Rest => theme::SOFT_GREEN };
        painter.rect_filled(fill, fill.width().min(fill.height()) * 0.5, ink);
    }
    true
}

pub(crate) fn draw(c: &Card, cx: f32, cy: f32, t: f64, pomo: &Pomo, total: f32, compact: bool) {
    let slot = if compact { LYRIC_WIDTH } else { WIDTH };
    let icon_x = cx - slot * 0.5 + 12.;
    let phase = if pomo.running && crate::bar_layout::animations_enabled() {
        t as f32
    } else {
        0.
    };
    let fill = if total > 0. {
        (pomo.remaining / total).clamp(0., 1.)
    } else {
        0.
    };
    let ink = match pomo.phase {
        Phase::Focus => {
            tomato(c, icon_x, cy, fill, phase);
            theme::RED_TOP
        }
        _ => {
            tea(c, icon_x, cy, fill, phase);
            theme::SOFT_GREEN
        }
    };
    let remaining = pomo.remaining.max(0.).ceil() as u32;
    let time = format!("{:02}:{:02}", remaining / 60, remaining % 60);
    let font = if compact { 10. } else { 11. };
    c.rolling(("resident-focus-countdown", pomo.phase == Phase::Focus)).text(
        cx + slot * 0.5 - 20.,
        cy + 4.8,
        &time,
        font,
        W::Bold,
        ink,
        H::Center,
    );
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/focus_bar.rs"
));
