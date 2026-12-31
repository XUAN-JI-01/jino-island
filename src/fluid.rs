//! Per-vertex illumination on the optional tinted material. State is advanced once per frame;
//! evaluating another vertex only needs a few spatial weights and a premultiplied color sum.
use eframe::egui::{Color32, ColorImage};

pub const NEUTRAL: [f32; 3] = [0.62, 0.66, 0.74];
const TINT_FADE: f64 = 0.45;
type Point = (f32, f32);

#[derive(Default)]
struct Light {
    target: Option<Point>,
    center: Point,
    strength: f32,
    target_strength: f32,
    tracking: bool,
}
impl Light {
    fn follow(&mut self, point: Option<Point>, brightness: f32, reset_strength: bool) {
        if self.target.is_none() {
            if let Some(first) = point {
                self.center = first;
                if reset_strength {
                    self.strength = 0.;
                }
            }
        }
        self.target = point;
        self.target_strength = if point.is_some() {
            brightness.clamp(0., 1.)
        } else {
            0.
        };
    }
    fn step(&mut self, dt: f32, follow_speed: f32, fade_speed: f32) {
        self.tracking = false;
        if let Some((x, y)) = self.target {
            let shift = (x - self.center.0, y - self.center.1);
            self.tracking = shift.0.abs() + shift.1.abs() > 0.35;
            let fraction = (dt * follow_speed).clamp(0., 1.);
            self.center.0 += fraction * shift.0;
            self.center.1 += fraction * shift.1;
        }
        self.strength += (self.target_strength - self.strength) * (dt * fade_speed).clamp(0., 1.);
        if self.strength < 0.003 {
            self.strength = 0.;
        }
    }
    fn animating(&self) -> bool {
        self.tracking || (self.target_strength - self.strength).abs() > 0.004
    }
}
struct Tint {
    color: [f32; 3],
    begin: [f32; 3],
    end: [f32; 3],
    since: f64,
}
impl Default for Tint {
    fn default() -> Self {
        Self {
            color: NEUTRAL,
            begin: NEUTRAL,
            end: NEUTRAL,
            since: f64::NEG_INFINITY,
        }
    }
}
impl Tint {
    fn update(&mut self, now: f64) {
        let remaining = 1. - ((now - self.since) / TINT_FADE).clamp(0., 1.) as f32;
        let blend = 1. - remaining * remaining * remaining;
        self.color = std::array::from_fn(|i| self.begin[i] + (self.end[i] - self.begin[i]) * blend);
    }
    fn target(&mut self, t: f64, color: [f32; 3]) {
        if color != self.end {
            self.begin = self.color;
            self.end = color;
            self.since = t;
        }
    }
}
#[derive(Default)]
pub struct Fluid {
    t: f64,
    tint: Tint,
    pointer: Light,
    playhead: Light,
}
impl Fluid {
    pub fn new() -> Self {
        Self::default()
    }
    // A sibling viewport shares the artwork tint without inheriting the
    // coordinates of a pointer or playback head on the island.
    pub(crate) fn current_tint(&self) -> [f32; 3] { self.tint.color }
    pub(crate) fn still(tint: [f32; 3]) -> Self {
        let mut fluid = Self::default();
        fluid.tint.color = tint;
        fluid
    }
    pub fn neutral() -> [f32; 3] {
        NEUTRAL
    }
    pub fn advance(&mut self, t: f64, dt: f32) {
        self.t = t;
        self.tint.update(t);
        let fade = if self.pointer.target.is_some() {
            5.5
        } else {
            6.5
        };
        self.pointer.step(dt, 15., fade);
        self.playhead.step(dt, 18., 6.);
    }
    pub fn set_cursor(&mut self, position: Option<Point>) {
        self.pointer.follow(position, 1., false);
    }
    pub fn set_seek(&mut self, position: Option<Point>, intensity: f32) {
        self.playhead.follow(position, intensity, true);
    }
    pub fn set_tint(&mut self, color: [f32; 3]) {
        self.tint.target(self.t, color);
    }
    pub fn tint_color(&self, white: f32) -> Color32 {
        let mix = white.clamp(0., 1.);
        let [r, g, b] = self.tint.color.map(|c| ((c + (1. - c) * mix) * 255.) as u8);
        Color32::from_rgb(r, g, b)
    }
    pub fn animating(&self) -> bool {
        self.t - self.tint.since < TINT_FADE
            || self.pointer.animating()
            || self.playhead.animating()
    }
    pub fn glass_alpha(expansion: f32) -> (f32, f32) {
        let t = expansion.clamp(0., 1.);
        (0.52 + 0.36 * t, 0.52 - 0.18 * t)
    }
    pub fn gray_at(expansion: f32, v: f32) -> f32 {
        let t = expansion.clamp(0., 1.);
        (54. - 18. * t - v.clamp(0., 1.) * (4. + 10. * t)).clamp(18., 80.)
    }

    pub fn compose(&self, x: f32, y: f32, width: f32, height: f32, expansion: f32) -> Color32 {
        let t = expansion.clamp(0., 1.);
        let u = (x / width.max(1.)).clamp(0., 1.);
        let v = (y / height.max(1.)).clamp(0., 1.);
        let (top, bottom) = Self::glass_alpha(t);
        let base_coverage = top + (bottom - top) * v.powf(1.3);
        let gradient = (-((u / 0.32).powi(2))).exp();
        let tint_alpha = 0.22 * (0.22 + 0.78 * gradient) * (0.55 + 0.45 * t);
        let glow = if self.pointer.strength > 0.003 {
            let dx = (x - self.pointer.center.0) / 152.;
            let dy = (y - self.pointer.center.1) / 100.;
            0.12 * self.pointer.strength * (-1.5 * (dx * dx + dy * dy)).exp()
        } else {
            0.
        };
        let trail = if self.playhead.strength > 0.003 {
            let dx = x - self.playhead.center.0;
            let tail = if dx < 0. {
                (-dx / 96.).powf(1.3)
            } else {
                1.6 * (dx / 16.).powi(2)
            };
            let height = (y - self.playhead.center.1) / 30.;
            0.065 * self.playhead.strength * (-tail - 1.6 * height * height).exp()
        } else {
            0.
        };
        let keep = |a| if a > 0.0005 { a } else { 0. };
        let trail = keep(trail);
        let mask = 1. - trail;
        let glow = keep(glow);
        let white_weight = glow * mask;
        let mask = mask * (1. - glow);
        let color_weight = trail + tint_alpha * mask;
        let base_weight = base_coverage * (1. - tint_alpha) * mask;
        let alpha = base_weight + color_weight + white_weight;
        let gray = Self::gray_at(t, v) / 255.;
        let [r, g, b] = self
            .tint
            .color
            .map(|c| ((white_weight + color_weight * c + base_weight * gray) * 255. / alpha) as u8);
        Color32::from_rgba_unmultiplied(r, g, b, (255. * alpha) as u8)
    }

    pub fn tint_from_image(image: &ColorImage) -> [f32; 3] {
        let [w, h] = image.size;
        if w == 0 || h == 0 || image.pixels.is_empty() {
            return NEUTRAL;
        }
        let stride = (w.min(h) / 16).max(1);
        let mut color = [0.; 3];
        let mut total = 0.;
        for row in image.pixels.chunks(w).take(h).step_by(stride) {
            for p in row.iter().step_by(stride) {
                let channels = [p.r(), p.g(), p.b()].map(|c| f32::from(c) / 255.);
                let high = channels.into_iter().fold(0.0, f32::max);
                let low = channels.into_iter().fold(1.0, f32::min);
                let saturation = if high > 0.001 {
                    (high - low) / high
                } else {
                    0.
                };
                let weight = (0.25 + saturation) * (0.3 + high);
                for (sum, channel) in color.iter_mut().zip(channels) {
                    *sum += channel * weight;
                }
                total += weight;
            }
        }
        if total == 0. {
            NEUTRAL
        } else {
            normalize(color.map(|c| c / total))
        }
    }
    pub fn tint_from_title(title: &str) -> [f32; 3] {
        if title.trim().is_empty() {
            return NEUTRAL;
        }
        // Persist the FNV-1a hue of titles without cover art so their tint survives an upgrade.
        let id = title.as_bytes().iter().fold(0x811c9dc5u32, |acc, &b| {
            (acc ^ u32::from(b)).wrapping_mul(0x01000193)
        });
        let sector = (id % 360) as f32 / 60.;
        let channels = [5., 3., 1.].map(|offset| {
            let k = (sector + offset) % 6.;
            0.92 * (1. - 0.30 * f32::min(k, 4. - k).clamp(0., 1.))
        });
        normalize(channels)
    }
}
fn normalize(color: [f32; 3]) -> [f32; 3] {
    let gain = 0.9 / color.into_iter().fold(0.001, f32::max);
    color.map(|v| (v * gain).min(1.0))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/compat_v305/fluid.rs"));
