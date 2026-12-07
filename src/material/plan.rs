use std::time::{Duration, Instant};
#[derive(Default)]
pub(super) struct Cadence {
    pub(super) last_sample: Option<Instant>,
    active_until: Option<Instant>,
}
impl Cadence {
    pub(super) fn interval(&mut self, now: Instant, moving: bool) -> Duration {
        if moving || self.active_until.is_none() {
            self.active_until = now.checked_add(Duration::from_secs(8));
        }
        let hz = match (moving, self.active_until.is_some_and(|t| now < t)) {
            (true, _) => 60.,
            (false, true) => 12.,
            (false, false) => 1.,
        };
        Duration::from_secs_f64(1. / hz)
    }
    pub(super) fn remaining(&self, now: Instant, period: Duration) -> Duration {
        self.last_sample
            .and_then(|t| t.checked_add(period))
            .map(|due| due.saturating_duration_since(now))
            .unwrap_or_default()
    }
}

pub(super) struct Motion {
    pub(super) expansion: Option<f32>,
    pub(super) light: f32,
    pub(super) morph: f32,
}
impl Default for Motion {
    fn default() -> Self {
        Self {
            expansion: None,
            morph: 0.,
            light: 1.,
        }
    }
}
impl Motion {
    pub(super) fn sample_expansion(&mut self, position: f32, elapsed: f32) -> (f32, f32) {
        let previous = self.expansion.replace(position).unwrap_or(position);
        let velocity = (position - previous) / elapsed.max(0.001);
        let impulse = (0.30 * velocity.abs()).min(1.);
        self.morph = impulse.max(0.74 * self.morph);
        (velocity, self.morph)
    }
    pub(super) fn update_light(&mut self, brightness: f32, elapsed: f32) -> bool {
        let target = match brightness {
            b if b < 0.52 => 0.,
            b if b > 0.66 => 1.,
            _ => return false,
        };
        self.light += (target - self.light) * 6. * elapsed.clamp(0., 0.1);
        (self.light - target).abs() > 0.001
    }
}
pub(super) struct Interaction {
    pub(super) position: Option<eframe::egui::Pos2>,
    pub(super) hover: Option<eframe::egui::Pos2>,
    pub(super) active: bool,
}
impl Interaction {
    pub(super) fn locate(
        g: super::Geometry,
        global: Option<(i32, i32)>,
        previous: Option<eframe::egui::Pos2>,
        ctx: &eframe::egui::Context,
    ) -> Self {
        use eframe::egui::{pos2, vec2, Rect};
        let [x, y, w, h] = g.body;
        let bounds = Rect::from_min_size(pos2(x, y), vec2(w, h));
        let position = global.map(|p| {
            pos2(
                p.0 as f32 - g.screen.x as f32,
                p.1 as f32 - g.screen.y as f32,
            )
        });
        let hover = position.filter(|&location| bounds.contains(location));
        let active = hover != previous
            || hover.is_some()
                && ctx.input(|input| input.pointer.any_down() || input.pointer.any_released());
        Self {
            position,
            hover,
            active,
        }
    }
}
