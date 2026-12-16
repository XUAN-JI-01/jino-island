use super::*;
#[derive(Default)]
pub(super) struct Dodge {
    edge: Option<Instant>,
    exit: Option<Instant>,
    raised: bool,
}
impl Dodge {
    pub(super) fn waiting(&self) -> bool {
        self.edge.is_some() || self.exit.is_some()
    }
    pub(super) fn hide(
        &mut self,
        now: Instant,
        covered: bool,
        at_edge: bool,
        active: bool,
        engaged: bool,
    ) -> bool {
        if !covered {
            *self = Self::default();
            return false;
        }
        if at_edge {
            if now.duration_since(*self.edge.get_or_insert(now)) >= Duration::from_millis(95) {
                self.raised = true
            }
        } else {
            self.edge = None
        }
        if engaged {
            self.raised = true
        }
        if active || engaged {
            self.exit = None
        } else if self.raised
            && now.duration_since(*self.exit.get_or_insert(now)) >= Duration::from_millis(380)
        {
            self.raised = false;
            self.exit = None;
        }
        !self.raised
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Spring {
    x: f32,
    v: f32,
    time: Option<f64>,
}
impl Spring {
    fn update(&mut self, target: f32, now: f64, enabled: bool) -> bool {
        let Some(last) = self.time.replace(now) else {
            self.x = target;
            return false;
        };
        let dt = (now - last).clamp(0., 0.04) as f32;
        if !enabled || ((self.x - target).abs() < 0.001 && self.v.abs() < 0.02) {
            self.x = target;
            self.v = 0.;
            return false;
        }
        // Closed form of a damped oscillator. Preserve velocity on direction changes.
        let (s, c) = (19. * dt).sin_cos();
        let envelope = (-17. * dt).exp();
        let delta = self.x - target;
        let b = (self.v + 17. * delta) / 19.;
        let d = delta * c + b * s;
        self.x = target + envelope * d;
        self.v = envelope * (19. * (b * c - delta * s) - 17. * d);
        true
    }
    pub(super) fn advance(&mut self, ctx: &egui::Context, expanded: bool, motion: bool) -> f32 {
        if self.update(
            if expanded { 1. } else { 0. },
            ctx.input(|i| i.time),
            motion,
        ) {
            ctx.request_repaint();
        }
        self.x.clamp(0., 1.09)
    }
}
pub(super) fn lift(ui: &Ui, id: egui::Id, target: f32, animate: bool) -> f32 {
    if !animate {
        return target;
    }
    let now = ui.input(|i| i.time);
    let (x, moving) = ui.ctx().data_mut(|d| {
        let spring = d.get_temp_mut_or_default::<Spring>(id);
        let moving = spring.update(target, now, true);
        (spring.x, moving)
    });
    if moving {
        ui.ctx().request_repaint();
        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
    }
    x
}
pub(super) fn bounds(b: Rect, t: f32, bottom: bool) -> Rect {
    let k = t.clamp(0., 1.);
    let size = vec2(68., 12.) * (1. - k) + b.size() * k;
    let top = if bottom { b.bottom() - size.y } else { b.top() };
    Rect::from_min_size(pos2(b.center().x - size.x * 0.5, top), size)
}
pub(super) fn pixels(r: Rect, b: Rect, w: i32, h: i32) -> [i32; 4] {
    let x = |x: f32| ((x - b.left()) * w as f32 / b.width()).round() as i32;
    let y = |y: f32| ((y - b.top()) * h as f32 / b.height()).round() as i32;
    [x(r.left()), y(r.top()), x(r.right()), y(r.bottom())]
}

#[test]
fn hover_respects_different_refresh_rates_and_reduced_motion() {
    for hz in [60., 120., 144.] {
        let mut s = Spring::default();
        s.update(0., 0., true);
        let mut peak = 0f32;
        for i in 1..=(hz as usize / 2) {
            s.update(1., i as f64 / hz, true);
            peak = peak.max(s.x);
        }
        assert!(peak > 1.03 && peak < 1.10);
        assert!((s.x - 1.).abs() < 0.002);
        s.update(0., 0.51, true);
        assert!(s.x > 0.90 && s.x < 1.);
        s.update(0., 0.52, false);
        assert_eq!((s.x, s.v), (0., 0.));
    }
}
