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
    goal: f32,
}
impl Spring {
    fn update(&mut self, target: f32, now: f64, enabled: bool) -> bool {
        self.integrate(target, now, enabled, 17., 19.)
    }
    pub(super) fn fold(&mut self, target: f32, now: f64, enabled: bool) -> bool {
        // Unit mass, stiffness 150 and damping 17. Evaluate the damped
        // oscillator directly so the result does not depend on substeps.
        self.integrate(target, now, enabled, 8.5, (150_f32 - 8.5 * 8.5).sqrt())
    }
    fn integrate(
        &mut self,
        target: f32,
        now: f64,
        enabled: bool,
        decay: f32,
        frequency: f32,
    ) -> bool {
        let changed = self.goal != target;
        self.goal = target;
        let Some(last) = self.time.replace(now) else {
            self.x = target;
            return false;
        };
        // An edge wake can follow hundreds of milliseconds asleep. That time
        // belongs to the stationary frame, never debit it to a brand new goal.
        let elapsed = (now - last).max(0.);
        let dt = if changed && elapsed > 0.024 {
            1. / 90.
        } else {
            elapsed.min(1. / 30.) as f32
        };
        if !enabled || ((self.x - target).abs() < 0.0002 && self.v.abs() < 0.005) {
            self.x = target;
            self.v = 0.;
            return false;
        }
        // Closed form of a damped oscillator. Preserve velocity on direction changes.
        let (s, c) = (frequency * dt).sin_cos();
        let envelope = (-decay * dt).exp();
        let delta = self.x - target;
        let b = (self.v + decay * delta) / frequency;
        let d = delta * c + b * s;
        self.x = target + envelope * d;
        self.v = envelope * (frequency * (b * c - delta * s) - decay * d);
        true
    }
    pub(super) fn advance(&mut self, ctx: &egui::Context, expanded: bool, motion: bool) -> f32 {
        if self.fold(
            if expanded { 1. } else { 0. },
            ctx.input(|i| i.time),
            motion,
        ) {
            ctx.request_repaint();
        }
        self.value()
    }
    pub(super) fn value(self) -> f32 {
        self.x.clamp(-0.08, 1.09)
    }
}
// Each dock owns one ordered set of springs. Avoid locking egui's
// shared state and scheduling a repaint separately for every icon.
#[derive(Default)]
pub(super) struct Lifts {
    items: Vec<(egui::Id, Spring)>,
    cursor: usize,
    moving: bool,
}
impl Lifts {
    pub(super) fn begin(&mut self) {
        self.cursor = 0;
        self.moving = false;
    }
    pub(super) fn sample(&mut self, id: egui::Id, target: f32, now: f64, enabled: bool) -> f32 {
        let i = self.cursor;
        self.cursor += 1;
        let fresh = || {
            (
                id,
                Spring {
                    time: Some(now - 1. / 90.),
                    ..Default::default()
                },
            )
        };
        if i == self.items.len() {
            self.items.push(fresh());
        } else if self.items[i].0 != id {
            self.items[i] = fresh();
        }
        let spring = &mut self.items[i].1;
        if !enabled {
            *spring = Spring {
                time: Some(now),
                ..Default::default()
            };
            return target;
        }
        if target == 0. && spring.x == 0. && spring.v == 0. && spring.goal == 0. {
            return 0.;
        }
        self.moving |= spring.update(target, now, true);
        spring.x
    }
    pub(super) fn finish(&mut self, ctx: &egui::Context) {
        self.items.truncate(self.cursor);
        if self.moving {
            ctx.request_repaint();
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }
}

#[test]
fn dock_lifts_reorder_and_release_without_stale_impulses() {
    let ctx = egui::Context::default();
    let mut lifts = Lifts::default();
    let a = egui::Id::new("a");
    let b = egui::Id::new("b");
    for n in 0..120 {
        let now = n as f64 / 60.;
        lifts.begin();
        let x = lifts.sample(a, if n < 8 { 1. } else { 0. }, now, true);
        assert!((-0.10..1.1).contains(&x));
        if n == 0 {
            assert!(x > 0. && x < 0.1);
        }
        if n == 8 {
            assert!(x > 0.8);
        }
        assert_eq!(lifts.sample(b, 0., now, true), 0.);
        lifts.finish(&ctx);
    }
    assert!(!lifts.moving);
    lifts.begin();
    assert_eq!(lifts.sample(a, 1., 3., false), 1.);
    lifts.finish(&ctx);
    assert_eq!(lifts.items.len(), 1);
    lifts.begin();
    assert!(lifts.sample(a, 1., 3.016, true) > 0.);
    lifts.begin();
    assert_eq!(lifts.sample(b, 0., 3.032, true), 0.);
}

pub(crate) fn lift(ui: &Ui, id: egui::Id, target: f32, animate: bool) -> f32 {
    if !animate {
        // Prime a resting icon while it is being revealed. The first
        // interactive frame must not jump straight to full magnification.
        if target == 0. {
            let now = ui.input(|i| i.time);
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    id,
                    Spring {
                        time: Some(now),
                        ..Default::default()
                    },
                )
            });
        }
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
    frame(b, t, bottom, 170.)
}
pub(super) fn visible(canvas: Rect, b: Rect, t: f32, bottom: bool) -> Rect {
    // Keep the rebound continuously inside the work area on crowded screens.
    let room = 2.
        * (b.left() - canvas.left())
            .min(canvas.right() - b.right())
            .max(0.);
    frame(b, t, bottom, (room / 0.09).min(170.)).intersect(canvas)
}
fn frame(b: Rect, t: f32, bottom: bool, shoulder: f32) -> Rect {
    // Match both tangents at the two spring crossings. Linear clamping
    // made wide docks appear to collide with an invisible wall at t=1.
    let axis = |small: f32, large: f32, lo: f32, hi: f32| {
        let span = (large - small).max(0.);
        let a = lo.min(span);
        let b = hi.min(span);
        if t <= 0. {
            return small + t * a;
        }
        if t >= 1. {
            return large + (t - 1.) * b;
        }
        // The spring already eases the motion. Match its rebound tangents
        // near each end without multiplying velocity through the middle.
        let edge = 0.115;
        // Integral of smoothstep, with zero acceleration discontinuity
        // where the straight segment meets either rebound.
        let ramp = |x: f32| {
            let u = x / edge;
            edge * u * u * u * (1. - 0.5 * u)
        };
        let slope = (span - edge * (a + b) * 0.5) / (1. - edge);
        if t < edge {
            return small + a * t + (slope - a) * ramp(t);
        }
        let u = 1. - t;
        if u < edge {
            return large - b * u - (slope - b) * ramp(u);
        }
        small + slope * t + (a - slope) * edge * 0.5
    };
    let size = vec2(
        axis(68_f32.min(b.width()), b.width(), 100., shoulder),
        axis(12., b.height(), 24., 60.),
    );
    let top = if bottom { b.bottom() - size.y } else { b.top() };
    Rect::from_min_size(pos2(b.center().x - size.x * 0.5, top), size)
}
pub(super) fn pixels(r: Rect, b: Rect, w: i32, h: i32) -> [i32; 4] {
    // Round the span once. Rounding two half-pixel edges separately on
    // an odd-sized viewport can alternate the handle between 67 and 69 px.
    let scale = w as f32 / b.width();
    let width = ((r.width() * scale).round() as i32).clamp(0, w);
    let left = if (r.center().x - b.center().x).abs() < 0.001 {
        (w - width) / 2
    } else {
        (((r.center().x - b.left()) * scale - 0.5 * width as f32).round() as i32)
            .clamp(0, w - width)
    };
    let y = |y: f32| ((y - b.top()) * h as f32 / b.height()).round() as i32;
    [left, y(r.top()), left + width, y(r.bottom())]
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

// A pointer sweep changes targets, never the reference positions. Each slot
// follows its own target, so jumping from A to F cannot lift B..E in sequence.
const MAX_SLOTS: usize = 32;
type Weights = [f32; MAX_SLOTS];

fn gaussian(distance: f32, radius: f32) -> f32 {
    let x = distance / radius;
    let gain = (-2.4 * x * x).exp();
    if gain < 0.001 {
        0.
    } else {
        gain
    }
}
fn app_start(l: &Layout) -> f32 {
    l.left + if l.overflow { 21. * l.zoom } else { 0. }
}
fn targets(l: &Layout, focus: f32) -> Weights {
    let mut weights = [0.; MAX_SLOTS];
    let start = app_start(l);
    let end = start + l.slots as f32 * l.pitch;
    // Ease across the boundary of the app strip, leaving the clock and
    // status icons out of the magnification wave.
    let outside = (start - focus).max(focus - end).max(0.);
    let u = (1. - outside / (0.6 * l.pitch)).clamp(0., 1.);
    if u <= 0. {
        return weights;
    }
    let radius = (if l.overflow { 1.8 } else { 2.4 }) * 34. * l.zoom;
    for (i, weight) in weights[..l.slots].iter_mut().enumerate() {
        let center = start + (i as f32 + 0.5) * l.pitch;
        *weight = u * u * (3. - 2. * u) * gaussian(focus - center, radius);
    }
    weights
}

// Build one cumulative map for the whole frame. All controls, hit targets,
// previews and dividers read the very same edges, including during a reversal.
#[derive(Default, Clone, Copy)]
pub(super) struct Stretch {
    weights: Weights,
    before: Weights,
    start: f32,
    pitch: f32,
    slots: usize,
    unit: f32,
    extra: f32,
    pad: f32,
    rise: f32,
}
impl Stretch {
    pub(super) fn room(l: Layout, available: f32) -> Vec2 {
        vec2(
            (available - l.width).clamp(0., 106. * l.zoom + 16.),
            78. * l.zoom,
        )
    }
    #[cfg(test)]
    fn new(l: Layout, room: Vec2, focus: f32, strength: f32) -> Self {
        let strength = strength.clamp(0., 1.);
        Self::map(l, room, targets(&l, focus).map(|v| v * strength), strength)
    }
    fn map(l: Layout, room: Vec2, mut weights: Weights, amount: f32) -> Self {
        let free = room.x - (room.x * 0.40).min(16.);
        let pad = (3. * l.zoom).min(free * 0.1) * amount;
        let budget = (free - 2. * pad).max(0.);
        let preferred = 40. * l.zoom;
        let total = weights[..l.slots].iter().sum::<f32>();
        // Share the excess across the group on a crowded monitor. Never
        // shrink an existing button or let chrome escape past the last slot.
        let excess = (total - budget / preferred).max(0.) / l.slots.max(1) as f32;
        let mut before = [0.; MAX_SLOTS];
        let mut sum = 0.;
        for i in 0..l.slots {
            before[i] = sum;
            weights[i] = (weights[i] - excess).max(0.);
            sum += weights[i];
        }
        let unit = preferred.min(budget / sum.max(0.001));
        Self {
            weights,
            before,
            start: app_start(&l),
            pitch: l.pitch,
            slots: l.slots,
            unit,
            extra: sum * unit,
            pad,
            rise: 2. * l.zoom * amount,
        }
    }
    pub(super) fn lens(&self, slot: usize) -> f32 {
        self.weights[slot]
    }
    pub(super) fn local(&self, x: f32) -> f32 {
        if self.extra == 0. || x <= self.start {
            return x + self.pad;
        }
        let pos = (x - self.start) / self.pitch;
        let i = pos as usize;
        let shift = if i >= self.slots {
            self.extra
        } else {
            (self.before[i] + (pos - i as f32) * self.weights[i]) * self.unit
        };
        x + self.pad + shift
    }
    pub(super) fn rect(&self, b: Rect, l: Layout, bottom: bool) -> Rect {
        let half = 0.5 * (l.width + self.extra) + self.pad;
        let h = l.height + self.rise;
        let top = if bottom { b.bottom() - h } else { b.top() };
        Rect::from_min_max(
            pos2(b.center().x - half, top),
            pos2(b.center().x + half, top + h),
        )
        .intersect(b)
    }
}

// Each app follows the same reversible timeline as the plate. Phase is a
// function of its distance from the centre, so no queued timers can survive
// a direction change. The scale is settled by the first interactive frame.
pub(super) fn arrival(reveal: f32, slot: usize, slots: usize) -> f32 {
    let end = slots.saturating_sub(1).max(1) as f32;
    let depth = if slots > 1 {
        (2. * slot as f32 / end - 1.).abs()
    } else {
        0.
    };
    let u = ((reveal - 0.20 - 0.26 * depth) / 0.51).clamp(0., 1.);
    let eased = u * u * (3. - 2. * u);
    0.42 + 0.58 * eased + 1.6 * u * u * u * (1. - u) * (1. - u)
}

// The release impulse moves the artwork, never the button or the preview
// anchor. Propagate at a fixed time per neighbour, independent of frame rate.
#[derive(Clone, Copy)]
pub(super) struct Wave {
    pub(super) slot: usize,
    pub(super) id: egui::Id,
    pub(super) start: f64,
}
impl Wave {
    pub(super) fn lift(self, slot: usize, now: f64) -> f32 {
        let distance = self.slot.abs_diff(slot);
        if distance > 3 {
            return 0.;
        }
        let phase = ((now - self.start - 0.038 * distance as f64) / 0.28) as f32;
        if !(0.0..1.0).contains(&phase) {
            return 0.;
        }
        let t = phase * 0.28;
        let envelope = (-6.75 * t).exp();
        let recoil = ((430_f32 - 6.75 * 6.75).sqrt() * t).sin();
        let tail = ((1. - phase) / 0.36).clamp(0., 1.);
        [8.0, 4.3, 2.1, 0.85][distance] * envelope * recoil * tail * tail * (3. - 2. * tail)
    }
    pub(super) fn running(self, now: f64) -> bool {
        (0.0..0.394).contains(&(now - self.start))
    }
}

#[test]
fn icon_cascade_is_reversible_symmetric_and_settled_before_input() {
    for slots in 1..=32 {
        for i in 0..slots {
            let mut last = 0.;
            for n in 0..=100 {
                let t = n as f32 / 100.;
                let size = arrival(t, i, slots);
                assert!((size - arrival(t, slots - 1 - i, slots)).abs() < 0.00001);
                assert!(size >= last - 0.0001 && size <= 1.0001);
                if t >= 0.99 {
                    assert!((size - 1.).abs() < 0.0001);
                }
                last = size;
            }
        }
    }
    assert!(arrival(0.51, 2, 5) > arrival(0.51, 0, 5) + 0.3);
}

#[test]
fn click_wave_is_local_delayed_and_stops_on_all_refresh_rates() {
    let wave = Wave {
        slot: 4,
        id: egui::Id::new("test"),
        start: 1.,
    };
    for hz in [60., 120., 144., 165., 240., 360.] {
        let mut peak = [0f32; 5];
        let mut at = [0.; 5];
        for n in 0..hz as usize {
            let t = 1. + n as f64 / hz;
            for d in 0..5 {
                let lift = wave.lift(4 + d, t);
                assert_eq!(lift, wave.lift(4 - d, t));
                if !wave.running(t) {
                    assert_eq!(lift, 0.);
                }
                if lift > peak[d] {
                    peak[d] = lift;
                    at[d] = t;
                }
            }
        }
        assert!(peak[0] > 4. && peak[0] < 7. && peak[4] == 0.);
        for d in 1..4 {
            assert!(peak[d] < peak[d - 1]);
            assert!((at[d] - at[d - 1] - 0.038).abs() < 1. / hz);
        }
    }
}

#[derive(Default)]
pub(super) struct Hover {
    last: Option<f64>,
    amount: f32,
    weights: Weights,
    focus: Option<f32>,
}
impl Hover {
    fn step(&mut self, l: &Layout, now: f64, focus: Option<f32>) -> bool {
        let changed = self.focus != focus;
        self.focus = focus;
        let elapsed = self
            .last
            .replace(now)
            .map_or(1. / 90., |last| (now - last).max(0.) as f32);
        let dt = if changed && elapsed > 0.064 {
            1. / 90.
        } else {
            elapsed.min(0.064)
        };
        let target = focus.map_or([0.; MAX_SLOTS], |x| targets(l, x));
        // Frame-independent attack and release. A high-refresh screen gets
        // smaller steps at the same physical speed. Idle frames cost nothing.
        let keep = if focus.is_some() { 0.58_f32 } else { 0.80_f32 };
        let blend = 1. - keep.powf(dt * 60.);
        let mut moving = false;
        let mut follow = |current: &mut f32, goal: f32| {
            *current += (goal - *current) * blend;
            if (goal - *current).abs() < 0.001 {
                *current = goal;
            } else {
                moving = true;
            }
        };
        follow(&mut self.amount, if focus.is_some() { 1. } else { 0. });
        for (w, t) in self.weights.iter_mut().zip(target) {
            follow(w, t);
        }
        moving
    }
    pub(super) fn advance(
        &mut self,
        ctx: &egui::Context,
        l: Layout,
        room: Vec2,
        cursor: Option<f32>,
        keep: bool,
        enabled: bool,
    ) -> Stretch {
        if !enabled {
            *self = Self::default();
            return Stretch::default();
        }
        let focus = if keep { cursor.or(self.focus) } else { cursor };
        if self.step(&l, ctx.input(|i| i.time), focus) {
            ctx.request_repaint();
        }
        Stretch::map(l, room, self.weights, self.amount)
    }
}

#[test]
fn hover_map_keeps_endpoints_clips_and_slots_together() {
    for size in [80, 100, 140] {
        for available in [260., 650., 1600.] {
            let l = Layout::new(
                &Preferences {
                    size,
                    ..Default::default()
                },
                6,
                available,
            );
            let room = Stretch::room(l, available);
            let b = Rect::from_min_size(egui::Pos2::ZERO, vec2(l.width, l.height) + room);
            for center in [0., l.left, l.width * 0.5, l.width - l.right, l.width] {
                for step in [0., 0.3, 0.75, 1.] {
                    let map = Stretch::new(l, room, center, step);
                    for bottom in [false, true] {
                        let frame = map.rect(b, l, bottom);
                        assert!(b.contains_rect(frame));
                        assert!(
                            frame.width() + 0.01 >= l.width && frame.width() <= available + 0.01
                        );
                        assert!(
                            (if bottom {
                                b.bottom() - frame.bottom()
                            } else {
                                frame.top()
                            })
                            .abs()
                                < 0.01
                        );
                        if step > 0. && room.x > 1. {
                            assert!(frame.width() > l.width);
                        }
                        assert!(map.local(l.width) <= frame.width() + 0.01);
                        for x in 0..l.width as usize {
                            assert!(map.local(x as f32 + 1.) >= map.local(x as f32) + 0.99);
                        }
                        for scale in [1., 1.25, 1.5, 2.] {
                            let clip = pixels(
                                frame,
                                b,
                                (b.width() * scale).round() as i32,
                                (b.height() * scale).round() as i32,
                            );
                            assert!((clip[0] as f32 - frame.left() * scale).abs() <= 1.);
                            assert!((clip[3] as f32 - frame.bottom() * scale).abs() <= 1.);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn opening_and_closing_have_two_sided_settling() {
    let b = Rect::from_min_size(pos2(0., 0.), vec2(502., 60.));
    for hz in [60., 120., 144.] {
        let mut spring = Spring::default();
        spring.fold(0., 0., true);
        for (i, target) in [1., 0.].into_iter().enumerate() {
            let mut crossed = false;
            let mut returned = false;
            let nominal = bounds(b, target, true);
            for n in 1..=hz as usize {
                spring.fold(target, i as f64 + n as f64 / hz, true);
                let r = bounds(b, spring.x, true);
                assert!((r.bottom() - b.bottom()).abs() < 0.001 && r.height() >= 10.);
                let diff = (r.width() - nominal.width()) * (target * 2. - 1.);
                if diff > 2. {
                    crossed = true;
                }
                if crossed && diff < 0. {
                    returned = true;
                }
            }
            assert!(crossed && returned);
            assert!((spring.x - target).abs() < 0.001);
        }
    }
}

#[test]
fn idle_wake_does_not_spend_sleep_time_on_motion() {
    for start in [0., 1.] {
        let mut s = Spring::default();
        s.fold(start, 0., true);
        s.fold(1. - start, 3., true);
        assert!((s.x - start).abs() < 0.03);
        let previous = s.x;
        let speed = s.v;
        s.fold(start, 3., true);
        assert!((previous - s.x).abs() < 0.0001 && (speed - s.v).abs() < 0.0001);
    }
}

#[test]
fn folding_crossings_have_continuous_speed() {
    let b = Rect::from_min_size(pos2(0., 10.), vec2(1216., 64.));
    for bottom in [true, false] {
        for t in [0.0f32, 1.] {
            let size = |dt: f32| bounds(b, t + dt, bottom).size();
            let diff = (size(0.001) - size(0.)) - (size(0.) - size(-0.001));
            assert!(diff.length() < 0.008, "{diff:?}");
        }
    }
}

#[test]
fn folding_is_even_and_quiet_on_odd_windows() {
    let canvas = Rect::from_min_size(egui::Pos2::ZERO, vec2(841., 156.));
    let body = Rect::from_center_size(canvas.center(), vec2(721., 56.));
    for width in [67.8, 68., 68.2] {
        let r = Rect::from_center_size(canvas.center(), vec2(width, 12.));
        assert_eq!(pixels(r, canvas, 841, 156), [386, 72, 454, 84]);
    }
    for target in [0., 1.] {
        let mut spring = Spring::default();
        spring.fold(1. - target, 0., true);
        let mut previous = bounds(body, spring.x, true).width();
        for n in 1..=60 {
            spring.fold(target, n as f64 / 60., true);
            let width = bounds(body, spring.x, true).width();
            assert!((width - previous).abs() < 105.);
            previous = width;
        }
        assert_eq!(previous, bounds(body, target, true).width());
    }
}

#[test]
fn dock_reveal_is_continuous_with_hover_and_quick_reversal() {
    for hz in [60., 90., 120., 144., 165., 240., 360.] {
        for available in [510., 1024., 1440., 2560.] {
            let layout = Layout::new(&Preferences::default(), 9, available);
            let room = Stretch::room(layout, available);
            let canvas =
                Rect::from_min_size(egui::Pos2::ZERO, vec2(layout.width, layout.height) + room);
            let mut spring = Spring::default();
            let mut amount = Spring::default();
            spring.fold(0., 0., true);
            amount.update(0., 0., true);
            let mut last = 68.;
            for n in 1..=(2.5 * hz) as i32 {
                let time = n as f64 / hz;
                let goal = if time < 0.105 || (0.17..1.25).contains(&time) {
                    1.
                } else {
                    0.
                };
                spring.fold(goal, time, true);
                amount.update(goal, time, true);
                let stretch = Stretch::new(layout, room, layout.width * 0.5, amount.x);
                for bottom in [true, false] {
                    let b = stretch.rect(canvas, layout, bottom);
                    let vis = visible(canvas, b, spring.x, bottom);
                    assert!(vis.width() <= canvas.width() + 0.01 && vis.height() > 9.);
                    assert!((vis.center().x - canvas.center().x).abs() < 0.01);
                    assert!(
                        (if bottom {
                            canvas.bottom() - vis.bottom()
                        } else {
                            vis.top()
                        })
                        .abs()
                            < 0.001
                    );
                    if bottom {
                        let step = (vis.width() - last).abs();
                        assert!(
                            step * (hz as f32) < 8.2 * canvas.width(),
                            "{hz}: {step} in {canvas:?}"
                        );
                        last = vis.width();
                    }
                }
            }
            assert_eq!(last, 68.);
        }
    }
}

#[test]
fn lens_has_one_peak_and_preserves_slot_boundaries() {
    for radius in [1.8 * 34., 2.4 * 34.] {
        assert_eq!(gaussian(0., radius), 1.);
        assert!((gaussian(radius, radius) - 0.090718).abs() < 0.00001);
        let mut last = 1.;
        for n in 1..100 {
            let d = radius * n as f32 / 30.;
            let t = gaussian(d, radius);
            assert_eq!(gaussian(-d, radius), t);
            assert!(t <= last);
            last = t;
        }
        assert_eq!(last, 0.);
    }
    for available in [520., 1024., 1440., 1920., 2560.] {
        let l = Layout::new(&Preferences::default(), 8, available);
        let room = Stretch::room(l, available);
        let axis = app_start(&l) + l.pitch * 0.5;
        let w = targets(&l, axis);
        assert_eq!(w[0], 1.);
        if l.slots == 1 {
            // Pagination leaves no visible neighbour on the narrowest layout.
            assert_eq!(&w[1..], &[0.; MAX_SLOTS - 1]);
        } else {
            assert!(w[1] > 0. && w[1] < 1.);
        }
        let s = Stretch::new(l, room, axis, 1.);
        let start = app_start(&l);
        for i in 0..l.slots {
            let left = start + i as f32 * l.pitch;
            assert!(
                (s.local(left + l.pitch) - s.local(left) - l.pitch - s.unit * s.lens(i)).abs()
                    < 0.001
            );
        }
        if l.right > l.pitch {
            assert_eq!(targets(&l, l.width), [0.; MAX_SLOTS]);
        }
    }
}

#[test]
fn lens_sweep_skips_intermediate_apps_and_has_equal_response_over_time() {
    let l = Layout::new(&Preferences::default(), 9, 1800.);
    let x = |slot: f32| app_start(&l) + (slot + 0.5) * l.pitch;
    for hz in [60, 90, 120, 144, 165, 240, 360] {
        let mut hover = Hover::default();
        hover.step(&l, 0., None);
        for i in 1..=hz {
            let now = i as f64 / hz as f64;
            hover.step(&l, now, Some(x(0.)));
            let expected = 1. - 0.58_f32.powf(now as f32 * 60.);
            assert!((hover.weights[0] - expected).abs() <= 0.0011);
        }
        hover.step(&l, 1. + 1. / hz as f64, Some(x(8.)));
        assert!(hover.weights[0] > 0. && hover.weights[8] > 0.);
        assert_eq!(hover.weights[4], 0.);
        for i in 2..=hz {
            hover.step(&l, 1. + i as f64 / hz as f64, None);
        }
        assert_eq!(hover.weights, [0.; MAX_SLOTS]);
        assert_eq!(hover.amount, 0.);
    }
}
