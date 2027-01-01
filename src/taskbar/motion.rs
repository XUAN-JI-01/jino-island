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
    hide: Option<(f64, f32)>,
    waking: bool,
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
    // Edge hiding has a timed exit. A fold is a resize, with its own spring.
    fn reveal(&mut self, now: f64, expanded: bool, hidden: bool, motion: bool) -> bool {
        if hidden && motion && self.time.is_some() {
            let (start, from) = *self.hide.get_or_insert((now, self.x));
            let t = ((now - start) / 0.32).clamp(0., 1.) as f32;
            self.time = Some(now);
            self.goal = 0.;
            self.x = from * (1. - t * t * t);
            self.v = 0.;
            self.waking = false;
            return t < 1. && from > 0.;
        }
        if self.hide.take().is_some() {
            self.waking = true;
        }
        if self.waking && expanded && motion {
            let damp = 19.31963 * 0.5;
            self.waking = self.integrate(1., now, true, damp, (180. - damp * damp).sqrt());
            return self.waking;
        }
        self.waking = false;
        self.fold(if expanded { 1. } else { 0. }, now, motion)
    }
    pub(super) fn advance(
        &mut self,
        ctx: &egui::Context,
        expanded: bool,
        hidden: bool,
        motion: bool,
    ) -> f32 {
        if self.reveal(ctx.input(|i| i.time), expanded, hidden, motion) {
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
    if !l.magnify{return weights;}
    let start = app_start(l);
    let end = start + l.slots as f32 * l.pitch;
    // Ease across the boundary of the app strip, leaving the clock and
    // status icons out of the magnification wave.
    let outside = (start - focus).max(focus - end).max(0.);
    let u = (1. - outside / (0.6 * l.pitch)).clamp(0., 1.);
    if u <= 0. {
        return weights;
    }
    let radius = (if l.liquid { 1.8 } else { 2.4 }) * l.icon();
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
}
impl Stretch {
    pub(super) fn room(l: Layout, available: f32) -> Vec2 {
        // Only the fold spring needs horizontal overshoot space.
        vec2((available - l.width).clamp(0., 16.), 78. * l.zoom)
    }
    #[cfg(test)]
    fn new(l: Layout, focus: f32, strength: f32) -> Self {
        let strength = strength.clamp(0., 1.);
        Self::map(l, targets(&l, focus).map(|v| v * strength))
    }
    fn map(l: Layout, mut weights: Weights) -> Self {
        let n = l.slots;
        let unit = l.icon();
        let mut before = [0.; MAX_SLOTS];
        // Redistribute area inside the app strip. Keep the gap constant even
        // when there are only a few apps or the user has increased spacing.
        let mean = weights[..n].iter().sum::<f32>() / n.max(1) as f32;
        // With only one or two apps use free space inside each cell.
        // Their centres and hit boundaries remain stationary.
        if n <= 2 {
            let spare = ((l.pitch - 4. * l.zoom) / unit - 1.).clamp(0., l.gain());
            for v in &mut weights[..n] {
                *v *= spare;
            }
            return Self {
                weights,
                before,
                start: app_start(&l),
                pitch: l.pitch,
                slots: n,
                unit,
            };
        }
        let mut give = 0.;
        let mut take = 0.;
        for v in &mut weights[..n] {
            *v = ((*v - mean) * l.gain()).max(if l.native_dock {-0.36}else{-0.10});
            give += (-*v).max(0.);
            take += v.max(0.);
        }
        let ratio = if take > 0. { (give / take).min(1.) } else { 0. };
        let mut sum = 0.;
        for (i, v) in weights[..n].iter_mut().enumerate() {
            if *v > 0. {
                *v *= ratio;
            }
            before[i] = sum;
            sum += *v;
        }
        Self {
            weights,
            before,
            start: app_start(&l),
            pitch: l.pitch,
            slots: n,
            unit,
        }
    }
    pub(super) fn lens(&self, slot: usize) -> f32 {
        self.weights[slot]
    }
    pub(super) fn local(&self, x: f32) -> f32 {
        if self.slots <= 2 || x <= self.start || x >= self.start + self.slots as f32 * self.pitch {
            return x;
        }
        let pos = (x - self.start) / self.pitch;
        let i = (pos as usize).min(self.slots - 1);
        x + (self.before[i] + (pos - i as f32) * self.weights[i]) * self.unit
    }
    pub(super) fn rect(&self, b: Rect, l: Layout, bottom: bool) -> Rect {
        let top = if bottom {
            b.bottom() - l.height
        } else {
            b.top()
        };
        Rect::from_min_size(
            pos2(b.center().x - 0.5 * l.width, top),
            vec2(l.width, l.height),
        )
        .intersect(b)
    }
    fn center(&self, i: usize) -> f32 {
        self.local(self.start + (i as f32 + 0.5) * self.pitch)
    }

    // Separate disconnected peaks. A fast jump must not lift empty slots
    // between the old and new targets.
    pub(super) fn contour(
        &self,
        bottom: bool,
        liquid: bool,
        wave: Option<(usize, f32)>,
    ) -> crate::app::Contour {
        let mut profile = crate::app::Contour::default();
        if self.slots == 0 {
            return profile;
        }
        if liquid {
            let mut i = 0;
            while i < self.slots {
                if self.weights[i] < 0.004 {
                    i += 1;
                    continue;
                }
                let first = i;
                let (mut mass, mut moment, mut peak) = (0., 0., 0f32);
                while i < self.slots && self.weights[i] >= 0.004 {
                    let w = self.weights[i];
                    mass += w * w * w;
                    moment += self.center(i) * w * w * w;
                    peak = peak.max(w);
                    i += 1;
                }
                let mid = moment / mass;
                let mut ridge = [mid, 1., 1.25 * self.unit, 0.4 * self.unit * (1. + peak)];
                let mut height = 0f32;
                for k in first..i {
                    let v = self.weights[k];
                    let d = (self.center(k) - mid).abs() + 0.36 * self.unit * (1. + v);
                    let need = self.unit * v / crate::app::Contour::falloff(d, ridge).max(0.01);
                    height = height.max(need);
                }
                ridge[1] = height.min(1.2 * self.unit * peak);
                if height > 0. && ridge[1] > profile.0[1][1] {
                    profile.0[1] = ridge;
                    if ridge[1] > profile.0[0][1] {
                        profile.0.swap(0, 1);
                    }
                }
            }
        }
        let (slot, amp) = wave.unwrap_or_default();
        if profile.0[0][1] > 0. || amp.abs() > 0.001 {
            profile.0[2] = [
                self.center(slot.min(self.slots - 1)),
                amp * self.unit,
                self.pitch,
                if bottom { 1. } else { -1. },
            ];
        }
        profile
    }
}

// Four nested bands per source keep transparent desktop gaps clickable.
// Do not merge distant peaks into a single transparent input rectangle.
pub(super) fn cover(profile: crate::app::Contour, b: Rect, out: &mut [Option<Rect>]) {
    if !profile.active() {
        return;
    }
    let bottom = profile.0[2][3] > 0.;
    let total = profile.0[0][1] + profile.0[2][1].abs();
    let r = b.height() * 0.5;
    for (source, chunk) in profile.0.iter().zip(out.chunks_mut(4)) {
        let [x, a, width, _] = *source;
        if a == 0. || width <= 0. {
            continue;
        }
        let lo = (x - width * 3.).max(r);
        let hi = (x + width * 3.).min(b.width() - r);
        if hi <= lo {
            continue;
        }
        let mut u = lo;
        while u < hi {
            let end = (u + 4.).min(hi);
            let height = profile.height((u + end) * 0.5, b.width(), r);
            if height > 0.04 {
                let band = ((height / total * 4.) as usize).min(3);
                let h = total * (band + 1) as f32 * 0.25 + 1.;
                let y = if bottom { b.top() - h } else { b.bottom() - 1. };
                let rect =
                    Rect::from_min_size(pos2(b.left() + u - 1., y), vec2(end - u + 2., h + 1.));
                chunk[band] = Some(chunk[band].map_or(rect, |old| old.union(rect)));
            }
            u = end;
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Drag {
    pub(super) from: usize,
    pub(super) to: usize,
    grab: f32,
    pub(super) x: f32,
}
impl Drag {
    pub(super) fn new(from: usize, x: f32, press: f32) -> Self {
        Self {
            from,
            to: from,
            grab: press - x,
            x,
        }
    }
    pub(super) fn track(&mut self, pointer: f32, first: usize, last: usize, l: Layout) {
        let x = pointer - self.grab;
        let center = |index: usize| app_start(&l) + l.pitch * (0.5 + (index - first) as f32);
        let inset = 0.3 * l.icon();
        let bound = x.clamp(center(first), center(last));
        self.x = bound + inset * ((x - bound) / inset).tanh();
        while self.to < last && self.x > center(self.to + 1) - inset {
            self.to += 1;
        }
        while self.to > first && self.x < center(self.to - 1) + inset {
            self.to -= 1;
        }
    }
    pub(super) fn destination(self, index: usize) -> usize {
        if index == self.from {
            self.to
        } else if index > self.from && index <= self.to {
            index - 1
        } else if index < self.from && index >= self.to {
            index + 1
        } else {
            index
        }
    }
}

// Keep visual positions keyed to the application while its slot changes.
// When the order is committed, the animated position survives the new index.
#[derive(Default)]
pub(super) struct Sorting {
    items: Vec<(egui::Id, Spring)>,
    moving: bool,
}
impl Sorting {
    pub(super) fn begin(&mut self) {
        self.moving = false;
    }
    pub(super) fn position(
        &mut self,
        id: egui::Id,
        rest: f32,
        goal: f32,
        held: bool,
        now: f64,
        enabled: bool,
    ) -> f32 {
        let i = self.items.iter().position(|v| v.0 == id);
        if i.is_none() && rest == goal && !held {
            return rest;
        }
        let i = i.unwrap_or_else(|| {
            self.items.push((
                id,
                Spring {
                    x: rest,
                    goal: rest,
                    time: Some(now),
                    ..Default::default()
                },
            ));
            self.items.len() - 1
        });
        let s = &mut self.items[i].1;
        let damp = 21.06561 * 0.5;
        self.moving |= s.integrate(
            goal,
            now,
            enabled && !held,
            damp,
            (150. - damp * damp).sqrt(),
        );
        if (s.x - goal).abs() < 0.3 && s.v.abs() < 3. {
            s.x = goal;
            s.v = 0.;
        }
        s.x
    }
    pub(super) fn finish(&mut self, ctx: &egui::Context, dragging: bool) {
        if !dragging && !self.moving {
            self.items.clear();
        }
        if self.moving || dragging {
            ctx.request_repaint();
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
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
    // Normalised plate displacement. Every sample shares one clock.
    pub(super) fn amplitude(self, now: f64) -> f32 {
        if !self.running(now) {
            return 0.;
        }
        let t = (now - self.start) as f32;
        let tail = ((0.44 - t) / 0.13).clamp(0., 1.);
        0.33 * (-6.75 * t).exp()
            * ((430_f32 - 6.75 * 6.75).sqrt() * t).sin()
            * tail
            * tail
            * (3. - 2. * tail)
    }
    pub(super) fn running(self, now: f64) -> bool {
        (0.0..0.44).contains(&(now - self.start))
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
fn click_and_body_sample_the_same_wave_at_every_refresh_rate() {
    let wave = Wave {
        slot: 4,
        id: egui::Id::new("test"),
        start: 1.,
    };
    let l = Layout::new(&Preferences::default(), 9, 1800.);
    let map = Stretch::new(l, 0., 0.);
    for hz in [60., 120., 144., 165., 240., 360.] {
        let mut peak = 0f32;
        for i in 1..=hz as usize {
            let t = 1. + i as f64 / hz;
            let a = wave.amplitude(t);
            let c = map.contour(true, true, Some((4, a)));
            let p = c.wave(map.center(4));
            if a.abs() > 0.001 {
                assert!((p - a * map.unit).abs() < 0.001);
                assert!((c.wave(map.center(3)) - p * 0.45 * (-1f32).exp()).abs() < 0.001);
                assert!((c.wave(map.center(5)) - c.wave(map.center(3))).abs() < 0.001);
                assert!(p * c.wave(map.center(6)) < 0.);
            }
            peak = peak.max(p);
            if !wave.running(t) {
                assert_eq!(p, 0.);
            }
        }
        assert!(peak > 6. && peak < 10.);
    }
}
#[test]
fn edge_hide_and_wake_do_not_restart_at_reversal() {
    let mut s = Spring::default();
    s.reveal(0., true, false, true);
    s.reveal(1., false, true, true);
    s.reveal(1.16, false, true, true);
    assert!((s.x - 0.875).abs() < 0.001);
    s.reveal(1.16, true, false, true);
    assert!((s.x - 0.875).abs() < 0.001);
    for i in 1..200 {
        s.reveal(1.16 + i as f64 / 144., true, false, true);
    }
    assert_eq!(s.x, 1.);
    s.reveal(3., false, true, false);
    assert_eq!(s.x, 0.);
}

#[derive(Default)]
pub(super) struct Hover {
    last: Option<f64>,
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
        for (w, t) in self.weights.iter_mut().zip(target) {
            follow(w, t);
        }
        moving
    }
    pub(super) fn advance(
        &mut self,
        ctx: &egui::Context,
        l: Layout,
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
        Stretch::map(l, self.weights)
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
                    let map = Stretch::new(l, center, step);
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
                        assert!((frame.width() - l.width).abs() < 0.01);
                        assert_eq!(map.local(l.width), l.width);
                        assert_eq!(map.local(l.left), l.left);
                        assert!(map.local(l.width) <= frame.width() + 0.01);
                        for x in 0..l.width as usize {
                            assert!(map.local(x as f32 + 1.) >= map.local(x as f32) + 0.90);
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
                let stretch = Stretch::new(layout, layout.width * 0.5, amount.x);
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
        let axis = app_start(&l) + l.pitch * 0.5;
        let w = targets(&l, axis);
        assert_eq!(w[0], 1.);
        if l.slots == 1 {
            // Pagination leaves no visible neighbour on the narrowest layout.
            assert_eq!(&w[1..], &[0.; MAX_SLOTS - 1]);
        } else {
            assert!(w[1] > 0. && w[1] < 1.);
        }
        let s = Stretch::new(l, axis, 1.);
        let start = app_start(&l);
        for i in 0..l.slots {
            let left = start + i as f32 * l.pitch;
            assert!(
                (s.local(left + l.pitch)
                    - s.local(left)
                    - l.pitch
                    - if l.slots > 2 { s.unit * s.lens(i) } else { 0. })
                .abs()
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
    }
}

#[test]
fn fixed_ends_and_split_crests_survive_motion() {
    for liquid in [true, false] {
        for count in [1, 2, 5, 9, 14, 60] {
            for size in [80, 100, 140] {
                let mut l = Layout::new(
                    &Preferences {
                        size,
                        ..Default::default()
                    },
                    count,
                    1700.,
                );
                l.liquid = liquid;
                let origin = app_start(&l);
                for tick in 0..=l.slots * 4 {
                    let map = Stretch::new(l, origin + l.pitch * tick as f32 / 4., 1.);
                    let sum = map.weights[..l.slots].iter().sum::<f32>();
                    if l.slots > 2 {
                        assert!(sum.abs() < 0.0001);
                    } else {
                        assert!(sum >= 0.);
                    }
                    assert_eq!(map.local(l.clock_x), l.clock_x);
                    for x in l.keys {
                        assert_eq!(map.local(x), x);
                    }
                    for i in 0..l.slots {
                        assert!(map.lens(i) >= -0.1001 && map.lens(i) <= l.gain());
                    }
                }
            }
        }
    }
    let mut l = Layout::new(&Preferences::default(), 10, 1800.);
    l.liquid = true;
    let mut weights = [0.; MAX_SLOTS];
    weights[1] = 0.5;
    weights[8] = 0.5;
    let map = Stretch::map(l, weights);
    for bottom in [false, true] {
        let c = map.contour(bottom, true, None);
        let b = Rect::from_min_size(pos2(0., 50.), vec2(l.width, l.height));
        let mut boxes = [None; 12];
        cover(c, b, &mut boxes);
        assert!(c.active());
        let h = |x| c.height(x, l.width, l.height * 0.5);
        assert!(h(map.center(1)) > 5. && h(map.center(8)) > 5.);
        assert!(h((map.center(1) + map.center(8)) * 0.5) < 0.01);
        for i in 0..l.width as i32 {
            let x = i as f32;
            let y = if bottom {
                b.top() - h(x)
            } else {
                b.bottom() + h(x)
            };
            if h(x) > 0.75 {
                assert!(boxes.iter().flatten().any(|r| r.contains(pos2(x, y))));
            }
        }
    }
}
#[test]
fn drag_hysteresis_reversal_and_release_preserve_the_anchor() {
    let l = Layout::new(&Preferences::default(), 7, 1800.);
    let center = |i: f32| app_start(&l) + (i + 0.5) * l.pitch;
    let mut d = Drag::new(1, center(1.), center(1.) + 6.);
    d.track(center(2.) + 5., 0, 6, l);
    assert_eq!(d.to, 2);
    d.track(center(2.) - 6., 0, 6, l);
    assert_eq!(d.to, 2);
    d.track(center(5.) + 6., 0, 6, l);
    assert_eq!(d.to, 5);
    assert_eq!(
        (0..7).map(|i| d.destination(i)).collect::<Vec<_>>(),
        [0, 5, 1, 2, 3, 4, 6]
    );
    d.track(center(3.) + 6., 0, 6, l);
    assert_eq!(d.to, 3);
    let id = egui::Id::new(4);
    let mut s = Sorting::default();
    assert_eq!(s.position(id, center(1.), d.x, true, 0., true), center(3.));
    assert_eq!(
        s.position(id, center(1.), center(1.), false, 0., true),
        center(3.)
    );
    for i in 1..=180 {
        s.position(id, center(1.), center(1.), false, i as f64 / 144., true);
    }
    assert_eq!(s.items[0].1.x, center(1.));
}
