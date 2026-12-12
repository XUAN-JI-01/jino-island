use crate::anim::{self, Spring};
use eframe::egui::{Pos2, Rect, Vec2};
use std::cell::Cell;
use std::time::Duration;

mod behavior;
pub(crate) use behavior::{Behavior, Surface};

/// The native window already samples the desktop cursor for drag and hover.
/// Reuse that sample without generating input events over other applications.
pub(crate) struct FramePointer {
    position: Option<Pos2>,
    pub(crate) sense_gestures: bool,
    pub(crate) watch: Cell<Option<GazeWatch>>,
    pub(crate) moving: Cell<bool>,
    pub(crate) blinking: Cell<bool>,
    pub(crate) face_visible: bool,
    pub(crate) next_blink: Cell<Duration>,
}

impl FramePointer {
    pub(crate) fn new(position: Option<Pos2>) -> Self {
        Self { position, sense_gestures: false, watch: Cell::new(None), moving: Cell::new(false),
            blinking: Cell::new(false), face_visible: true, next_blink: Cell::new(Duration::MAX) }
    }
}

/// Offset from the visible face in logical window points. Keeping the offset
/// relative makes cropped windows and monitors with negative origins equivalent.
#[derive(Clone, Copy)]
pub struct GazeWatch {
    delta: Vec2,
    reach: f32,
    near_bounds: Vec2,
    sense_gestures: bool,
    pub(crate) direction: Vec2,
}

impl GazeWatch {
    pub(crate) fn at(rect: Rect, cursor: Pos2) -> Self {
        let delta = cursor - rect.center();
        let reach = (rect.width() * 0.48).max(1.);
        Self { delta, reach, near_bounds: rect.size() * 0.5 + Vec2::new(24.,18.),
            sense_gestures: false, direction: Self::direction(delta, reach) }
    }

    fn direction(delta: Vec2, reach: f32) -> Vec2 {
        delta / (delta.length_sq() + reach * reach).sqrt()
    }

    pub(crate) fn moved_by(self, logical_delta: Vec2) -> bool {
        // Less than a fraction of a displayed pixel. Radial motion far away
        // usually leaves the eyes exactly where they were.
        (Self::direction(self.delta + logical_delta, self.reach) - self.direction).length_sq() > 0.025_f32.powi(2)
            || self.senses_near(logical_delta) && logical_delta.length_sq() >= 9.
    }

    pub fn senses_near(self, logical_delta: Vec2) -> bool {
        let distance = (self.delta + logical_delta).abs();
        self.sense_gestures && distance.x <= self.near_bounds.x && distance.y <= self.near_bounds.y
    }
}

pub(crate) fn look_at(c: &crate::paint::Card<'_>, rect: Rect) -> Vec2 {
    if !c.live || !c.painter.clip_rect().intersects(rect) || c.painter.opacity() < 0.01 {
        return Vec2::ZERO;
    }
    let cursor = match c.face_pointer {
        Some(frame) => frame.position,
        None => c.ui.input(|i| i.pointer.hover_pos()),
    };
    let Some(cursor) = cursor else { return Vec2::ZERO };
    let mut target = GazeWatch::at(rect, cursor);
    if let Some(frame) = c.face_pointer {
        target.sense_gestures = frame.sense_gestures;
        frame.watch.set(Some(target));
    }
    target.direction
}

pub(crate) fn repaint_motion(c: &crate::paint::Card<'_>) {
    if let Some(frame) = c.face_pointer { frame.moving.set(true); }
    c.ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
}

/// Pair releases on this particular portrait. The framework's click count is
/// global, and can upgrade a fresh double tap to a triple after an earlier tap.
pub(crate) fn paired_tap(ctx: &eframe::egui::Context, widget: eframe::egui::Id) -> bool {
    use eframe::egui::{PointerButton, Pos2};
    let key = widget.with("last-portrait-tap");
    let (time, pos) = ctx.input(|i| {
        let pos = i.pointer.button_clicked(PointerButton::Primary).then(|| i.pointer.interact_pos()).flatten();
        (i.time, pos)
    });
    let (delay, distance) = ctx.options(|o| (o.input_options.max_double_click_delay, o.input_options.max_click_dist));
    ctx.data_mut(|data| {
        let previous = data.get_temp::<(f64, Pos2)>(key);
        data.remove::<(f64, Pos2)>(key);
        let Some(pos) = pos else { return false; };
        if previous.is_some_and(|(at, point)| time > at && time - at <= delay &&
            pos.distance_sq(point) <= distance * distance) {
            true
        } else {
            data.insert_temp(key, (time, pos));
            false
        }
    })
}

// Expression indices are shared with the gallery and the resident capsule.
const GREETINGS: [usize; 14] = [1, 2, 3, 4, 10, 18, 19, 32, 33, 34, 35, 37, 39, 42];
const GREETING_COOLDOWN: f64 = 1.4;

#[derive(Default)]
pub(super) struct Greeting {
    near: bool,
    last: Option<(usize, f64)>,
}

impl Greeting {
    pub(super) fn enter_or_leave(&mut self, near: bool, now: f64) {
        if near
            && !self.near
            && self
                .last
                .is_none_or(|(_, at)| now - at >= GREETING_COOLDOWN)
        {
            let previous = self.last.map(|(i, _)| i);
            let count = GREETINGS.len() - usize::from(previous.is_some());
            let sample = anim::hash01((now * 1000.0).round() as u64);
            let mut index = ((sample * count as f32) as usize).min(count - 1);
            if previous.is_some_and(|old| index >= old) {
                index += 1;
            }
            self.last = Some((index, now));
        }
        self.near = near;
    }

    pub(super) fn face(&self) -> Option<usize> {
        self.last.filter(|_| self.near).map(|(i, _)| GREETINGS[i])
    }
}

fn morph_seconds(face:usize)->f64 {
    match face { 6=>1.12,13=>1.02,4=>0.92,7=>0.86,1|18|20|22=>0.50,_=>0.28 }
}

pub(super) struct Portrait {
    last_frame: Option<f64>,
    gaze: Vec2,
    press: Spring,
    from: usize,
    face: usize,
    changed_at: f64,
}

impl Default for Portrait {
    fn default() -> Self {
        Self {
            last_frame: None,
            gaze: Vec2::ZERO,
            press: Spring::new(0.0, 440.0, 0.68),
            from: 0,
            face: 0,
            changed_at: f64::NEG_INFINITY,
        }
    }
}

pub(super) struct Pose {
    pub from: usize,
    pub face: usize,
    pub mix: f32,
    pub gaze: Vec2,
    pub press: f32,
    pub moving: bool,
}

impl Portrait {
    pub(super) fn sample(
        &mut self,
        now: f64,
        face: usize,
        look: Vec2,
        down: bool,
        animate: bool,
    ) -> Pose {
        let previous_frame = self.last_frame.replace(now);
        let dt = previous_frame.map_or(1.0 / 60.0, |last| (now - last).clamp(0.0, 0.1) as f32);
        if previous_frame.is_none() || !animate {
            self.from = face;
            self.face = face;
            self.changed_at = f64::NEG_INFINITY;
        }
        if previous_frame.is_none() && animate && face==13 {self.from=0;self.changed_at=now;}
        // Finish an in-flight expression before picking up a second one. Rapid double
        // taps can change the requested face without snapping either eye mid-curve.
        if self.face != face && now - self.changed_at >= morph_seconds(self.face) {
            self.from = self.face;
            self.face = face;
            self.changed_at = now;
        }
        let mix = anim::smoothstep(0.0, 1.0, ((now - self.changed_at) / morph_seconds(self.face)) as f32);

        // Reduced motion keeps directional feedback but delivers it in one
        // frame, without the pursuit easing, squeeze spring or animated lids.
        let snapped = !animate && (self.gaze - look).length_sq() > 0.00006;
        self.gaze += (look - self.gaze) * (1.0 - (-12.0 * dt).exp());
        let tracking = (self.gaze - look).length_sq() > 0.00006;
        if !tracking || !animate {
            self.gaze = look;
        }
        if animate {
            self.press.target = if down { 1.0 } else { 0.0 };
            self.press.step(dt);
            if self.press.settled(1.0) {
                self.press.snap(self.press.target);
            }
        } else {
            self.press.snap(0.0);
        }
        Pose {
            from: self.from,
            face: self.face,
            mix,
            gaze: self.gaze,
            press: self.press.pos.clamp(-0.15, 1.0),
            moving: snapped || animate && (mix < 1.0 || tracking || !self.press.settled(1.0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dabai_greeting_requires_a_new_approach_and_avoids_immediate_repeats() {
        let mut greeting = Greeting::default();
        greeting.enter_or_leave(true, 1.0);
        let first = greeting.face().unwrap();
        greeting.enter_or_leave(false, 1.1);
        assert_eq!(greeting.face(), None);
        greeting.enter_or_leave(true, 1.2);
        assert_eq!(greeting.face(), Some(first));
        greeting.enter_or_leave(true, 16.0);
        assert_eq!(greeting.face(), Some(first));
        greeting.enter_or_leave(false, 16.1);
        greeting.enter_or_leave(true, 16.2);
        assert_ne!(greeting.face(), Some(first));
    }

    #[test]
    fn dabai_portrait_tracks_squashes_recovers_and_stops() {
        let mut face = Portrait::default();
        assert!(!face.sample(0.0, 0, Vec2::ZERO, false, true).moving);
        let right = Vec2::new(1.0, 0.5);
        let first = face.sample(0.02, 3, right, true, true);
        assert!(first.gaze.x > 0.0 && first.gaze.x < right.x && first.press > 0.0);
        assert_eq!((first.from, first.face, first.mix), (0, 3, 0.0));
        let next = face.sample(0.10, 20, right, true, true);
        assert!(next.mix > 0.0 && next.mix < 1.0 && next.face == 3);
        for frame in 7..91 {
            face.sample(frame as f64 / 60.0, 20, right, true, true);
        }
        let held = face.sample(1.52, 20, right, true, true);
        assert!(!held.moving && held.gaze == right && held.press == 1.0 && held.mix == 1.0);
        assert_eq!(held.face, 20);
        let mut recoil = false;
        for frame in 92..170 {
            recoil |= face
                .sample(frame as f64 / 60.0, 0, Vec2::ZERO, false, true)
                .press
                < 0.0;
        }
        let rest = face.sample(3.0, 0, Vec2::ZERO, false, true);
        assert!(recoil && !rest.moving && rest.gaze == Vec2::ZERO && rest.press == 0.0);
        let reduced = face.sample(3.1, 17, right, true, false);
        assert!(reduced.gaze == right && reduced.press == 0.0);
        assert!(!face.sample(3.2, 17, right, true, false).moving);
        assert_eq!((reduced.from, reduced.face, reduced.mix), (17, 17, 1.0));
    }
}
