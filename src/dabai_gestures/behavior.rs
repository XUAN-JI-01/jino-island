use eframe::egui::{Pos2, Rect, Vec2};

const BORED_AFTER: f64 = 35.;
const NAP_AFTER: f64 = 80.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Surface {
    Resident,
    Home,
    Payroll,
}

#[derive(Default)]
struct Stroke {
    anchor: Option<(Pos2, f64)>,
    direction: Vec2,
    first_leg: f64,
    reversals: u8,
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    const START: f64 = 1.;

    fn point(state: &mut Behavior, time: f64, local: f32, desktop: i32, down: bool) {
        let rect = Rect::from_center_size(pos2(2., 15.), vec2(48., 28.));
        state.observe(
            time,
            Surface::Resident,
            rect,
            Some(pos2(local, 15.)),
            Some((desktop, -235)),
            1.,
            down,
        );
    }

    #[test]
    fn detects_nearby_alternating_strokes_at_both_host_sample_rates() {
        for dt in [0.024, 0.080] {
            let mut behavior = Behavior::default();
            for (i, x) in [-19, -19, 19, -19, 19, -19].into_iter().enumerate() {
                point(
                    &mut behavior,
                    START + dt * i as f64,
                    x as f32,
                    x - 1200,
                    false,
                );
            }
            assert_eq!(
                behavior.reaction_face(START + dt * 5.),
                Some(crate::dabai_face::DIZZY)
            );
            assert_eq!(behavior.reaction_face(4.), None);
        }
    }

    #[test]
    fn steady_pass_jitter_drag_and_a_moving_window_are_quiet() {
        for (path, step, down, fixed) in [
            (vec![-32, -20, -5, 10, 25, 39], 0.040, false, false),
            (vec![-4, 4, -4, 4, -4, 4], 0.024, false, false),
            (vec![270, 312, 270, 312, 270, 312], 0.060, false, false),
            (vec![-18, 18, -18, 18, -18, 18], 0.040, true, false),
            (vec![-18, 18, -18, 18, -18, 18], 0.040, false, true),
        ] {
            let mut b = Behavior::default();
            for (i, x) in path.iter().enumerate() {
                point(
                    &mut b,
                    START + i as f64 * step,
                    *x as f32,
                    if fixed { -927 } else { *x - 927 },
                    down,
                );
            }
            assert!(b.reaction_face(START + 5. * step).is_none());
        }
    }

    #[test]
    fn a_slow_deliberate_stroke_across_both_cheeks_blushes() {
        let mut behavior = Behavior::default();
        for (i, x) in [-18, -18, 18, -18].into_iter().enumerate() {
            point(&mut behavior, START + i as f64 * 0.32, x as f32, x, false);
        }
        assert_eq!(behavior.reaction_face(2.), Some(18));
        assert!(behavior.reaction_face(4.).is_none());
    }

    #[test]
    fn taps_escalate_only_in_a_burst_and_quiet_faces_wake_on_nearby_motion() {
        let mut b = Behavior::default();
        assert_eq!(b.tap(1., Surface::Resident, false, false), 3);
        assert_eq!(b.tap(1.2, Surface::Resident, true, false), 20);
        b.tap(1.38, Surface::Resident, false, false);
        assert_eq!(
            b.tap(1.52, Surface::Resident, true, false),
            crate::dabai_face::ANGRY
        );
        b.suspend();
        assert_eq!(b.reaction_face(2.), Some(crate::dabai_face::ANGRY));
        assert_ne!(
            b.tap(2., Surface::Home, false, false),
            crate::dabai_face::ANGRY
        );
        point(&mut b, 5., 100., 100, false);
        assert_eq!(b.idle_face(40.), Some(crate::dabai_face::BORED));
        assert_eq!(b.idle_face(86.), Some(14));
        point(&mut b, 86., 8., 8, false);
        assert_eq!(b.reaction_face(86.), Some(1));
        assert_eq!(b.idle_face(86.), None);
        b.reduce_motion();
        assert_eq!(b.idle_face(200.), None);
    }
}

impl Stroke {
    fn motion(&mut self, point: Pos2, now: f64) -> bool {
        let Some((anchor, start)) = self.anchor else {
            self.anchor = Some((point, now));
            return false;
        };
        let dt = now - start;
        if !(0.0..=0.17).contains(&dt) {
            *self = Self {
                anchor: Some((point, now)),
                ..Default::default()
            };
            return false;
        }
        let travel = point - anchor;
        let distance = travel.length();
        if dt < 0.010 || distance < 14. {
            return false;
        }
        self.anchor = Some((point, now));
        let heading = travel / distance;
        if distance < 210. * dt as f32 || distance > 180. {
            self.reversals = 0;
            self.direction = Vec2::ZERO;
            return false;
        }
        let agreement = self.direction.dot(heading);
        if self.direction == Vec2::ZERO || now - self.first_leg > 0.70 || agreement.abs() < 0.55 {
            self.first_leg = now;
            self.reversals = 0;
        } else if agreement < -0.73 {
            self.reversals += 1;
        }
        self.direction = heading;
        self.reversals >= 3
    }
}

#[derive(Clone, Copy)]
struct Sample {
    surface: Surface,
    local: Pos2,
    desktop: Pos2,
    scale: f32,
    near: bool,
}

#[derive(Default)]
struct Caress {
    last_side: i8,
    crossed_at: f64,
    crossings: u8,
}

impl Caress {
    fn across(&mut self, local: Pos2, rect: Rect, now: f64) -> bool {
        let delta = local - rect.center();
        if !rect.contains(local) || delta.y.abs() > rect.height() * 0.36 {
            *self = Self::default();
            return false;
        }
        let cheek = (rect.width() * 0.2).clamp(7., 20.);
        let side = if delta.x <= -cheek {
            -1
        } else if delta.x >= cheek {
            1
        } else {
            return false;
        };
        if side == self.last_side {
            return false;
        }
        let duration = now - self.crossed_at;
        self.crossings = if self.last_side != 0 && (0.22..=0.85).contains(&duration) {
            self.crossings + 1
        } else {
            0
        };
        self.last_side = side;
        self.crossed_at = now;
        if self.crossings >= 2 {
            self.crossings = 0;
            true
        } else {
            false
        }
    }
}

#[derive(Default)]
pub(crate) struct Behavior {
    last: Option<Sample>,
    stroke: Stroke,
    caress: Caress,
    attention: Option<f64>,
    reaction: Option<(usize, f64)>,
    shake_ready: f64,
    tap_times: [Option<f64>; 4],
    tap_surface: Option<Surface>,
    greetings: usize,
}

impl Behavior {
    pub(crate) fn reaction_face(&self, now: f64) -> Option<usize> {
        self.reaction
            .filter(|(_, until)| now < *until)
            .map(|(face, _)| face)
    }

    pub(crate) fn idle_face(&self, now: f64) -> Option<usize> {
        let quiet = now - self.attention?;
        if quiet >= NAP_AFTER {
            Some(14)
        } else if quiet >= NAP_AFTER - 10. {
            Some(40)
        } else if quiet >= BORED_AFTER {
            Some(crate::dabai_face::BORED)
        } else {
            None
        }
    }

    /// Hidden surfaces retain recent reactions. They never accumulate strokes.
    pub(crate) fn suspend(&mut self) {
        self.last = None;
        self.stroke = Stroke::default();
        self.caress = Caress::default();
    }

    pub(crate) fn reduce_motion(&mut self) {
        self.suspend();
        self.attention = None;
        if self
            .reaction
            .is_some_and(|(face, _)| face == crate::dabai_face::DIZZY)
        {
            self.reaction = None;
        }
    }

    pub(crate) fn tap(
        &mut self,
        now: f64,
        surface: Surface,
        double: bool,
        sleeping: bool,
    ) -> usize {
        if self.tap_surface != Some(surface) || self.tap_times[3].is_some_and(|at| now - at > 0.34)
        {
            self.tap_times = [None; 4];
        }
        self.tap_surface = Some(surface);
        self.tap_times.rotate_left(1);
        self.tap_times[3] = Some(now);
        let dense = self.tap_times[0].is_some_and(|at| now - at <= 0.90);
        let asleep = sleeping || self.idle_face(now) == Some(14);
        self.attention = Some(now);
        self.stroke = Stroke::default();
        self.caress = Caress::default();
        let face = if dense {
            crate::dabai_face::ANGRY
        } else if double {
            20
        } else if asleep {
            1
        } else {
            let smiles = [3, 37, 36, 16, 38, 41, 19];
            let face = smiles[self.greetings % smiles.len()];
            self.greetings = self.greetings.wrapping_add(1);
            face
        };
        self.reaction = Some((face, now + if dense { 2.1 } else { 3.0 }));
        face
    }

    /// Use desktop travel for speed and canvas coordinates for the hit target.
    /// A window that passes underneath a stationary cursor cannot shake the face.
    pub(crate) fn observe(
        &mut self,
        now: f64,
        surface: Surface,
        bounds: Rect,
        local: Option<Pos2>,
        desktop: Option<(i32, i32)>,
        scale: f32,
        button_down: bool,
    ) {
        let attention = *self.attention.get_or_insert(now);
        let Some(local) = local else {
            self.suspend();
            return;
        };
        let desktop = desktop.map_or(local, |(x, y)| {
            Pos2::new(x as f32 / scale, y as f32 / scale)
        });
        let near = bounds.expand2(Vec2::new(24., 18.)).contains(local);
        let sample = Sample {
            surface,
            local,
            desktop,
            scale,
            near,
        };
        let previous = self.last.replace(sample);
        if !near || button_down {
            self.stroke = Stroke::default();
            self.caress = Caress::default();
            return;
        }
        let Some(prev) = previous.filter(|p| p.surface == surface && p.scale == scale) else {
            self.stroke = Stroke::default();
            self.caress = Caress::default();
            return;
        };
        let travel = desktop - prev.desktop;
        let window_motion = ((local - prev.local) - travel).length_sq() > 4.;
        if window_motion {
            self.stroke = Stroke::default();
            self.caress = Caress::default();
            return;
        }
        if travel.length_sq() >= 1. {
            if now - attention >= NAP_AFTER && self.reaction_face(now).is_none() {
                self.reaction = Some((1, now + 1.3));
            }
            self.attention = Some(now);
        }
        if !prev.near {
            self.stroke = Stroke::default();
            self.caress = Caress::default();
        }
        if now >= self.shake_ready && self.stroke.motion(desktop, now) {
            self.stroke = Stroke::default();
            self.shake_ready = now + 2.8;
            if self.reaction_face(now) != Some(crate::dabai_face::ANGRY) {
                self.reaction = Some((crate::dabai_face::DIZZY, now + 2.2));
            }
        } else if self.caress.across(local, bounds, now) && self.reaction_face(now).is_none() {
            self.reaction = Some((18, now + 1.8));
        }
    }
}
