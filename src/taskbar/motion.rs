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
        self.x.clamp(-0.08, 1.09)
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
    let size=vec2(68.,12.)*(1.-k)+b.size()*k+
        vec2(100.,24.)*t.min(0.)+vec2(170.,60.)*(t-1.).max(0.);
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

// One monotone map for every slot boundary, separator, hit target and popup.
// The focus is measured against the resting dock so growth cannot feed back
// into the cursor measurement. Its derivative tapers to zero at the shoulders.
#[derive(Default, Clone, Copy)]
pub(super) struct Stretch {
    focus: f32,
    spread: f32,
    pad: f32,
    rise: f32,
    reach: f32,
}
impl Stretch {
    pub(super) fn room(l: Layout, available: f32) -> Vec2 {
        vec2((available - l.width).clamp(0., 106. * l.zoom), 78. * l.zoom)
    }
    fn new(l: Layout, room: Vec2, focus: f32, strength: f32) -> Self {
        let side = room.x * 0.5 * (strength*0.93).clamp(0.,1.);
        Self {
            focus: focus.clamp(0., l.width),
            spread: side * 0.93,
            pad: side * 0.07,
            rise: 2.*l.zoom*(strength*0.93).clamp(-0.08,1.),
            reach: l.pitch * 2.45,
        }
    }
    fn offset(self, x: f32) -> f32 {
        if self.spread == 0. {
            return 0.;
        }
        let u = ((x - self.focus) / self.reach).clamp(-1., 1.);
        self.spread * u * (1.5 - 0.5 * u * u)
    }
    pub(super) fn local(self, x: f32) -> f32 {
        x + self.offset(x) - self.offset(0.) + self.pad
    }
    pub(super) fn rect(self, b: Rect, l: Layout, bottom: bool) -> Rect {
        let x = b.center().x - l.width * 0.5;
        let h = l.height + self.rise;
        let top = if bottom { b.bottom() - h } else { b.top() };
        Rect::from_min_max(
            pos2(x + self.offset(0.) - self.pad, top),
            pos2(x + l.width + self.offset(l.width) + self.pad, top + h),
        )
        .intersect(b)
    }
}

#[derive(Default)]
pub(super) struct Hover {
    amount: Spring,
    axis: Spring,
}
impl Hover {
    pub(super) fn advance(
        &mut self,
        ctx: &egui::Context,
        l: Layout,
        room: Vec2,
        cursor: Option<f32>,
        keep: bool,
        enabled: bool,
    ) -> Stretch {
        let now = ctx.input(|i| i.time);
        let target = if cursor.is_some() || keep { 1. } else { 0. };
        let focus = cursor.unwrap_or(self.axis.x);
        let track = enabled && self.amount.x > 0.001;
        let sliding = self.axis.update(focus, now, track && cursor.is_some());
        let moving = self.amount.update(target, now, enabled);
        if sliding || moving {
            ctx.request_repaint();
        }
        if !enabled {
            return Stretch::default();
        }
        Stretch::new(l, room, self.axis.x, self.amount.x)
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
fn opening_and_closing_have_two_sided_settling(){
    let b=Rect::from_min_size(pos2(0.,0.),vec2(502.,60.));
    for hz in [60.,120.,144.] {
        let mut spring=Spring::default();
        spring.update(0.,0.,true);
        for (i,target) in [1.,0.].into_iter().enumerate(){
            let mut crossed=false;
            let mut returned=false;
            let nominal=bounds(b,target,true);
            for n in 1..=hz as usize {
                spring.update(target,i as f64+n as f64/hz,true);
                let r=bounds(b,spring.x,true);
                assert!((r.bottom()-b.bottom()).abs()<0.001 && r.height()>=10.);
                let diff=(r.width()-nominal.width())*(target*2.-1.);
                if diff>2. {crossed=true;}
                if crossed && diff<0. {returned=true;}
            }
            assert!(crossed && returned);
            assert!((spring.x-target).abs()<0.001);
        }
    }
}
