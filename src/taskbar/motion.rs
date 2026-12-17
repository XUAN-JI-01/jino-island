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
        self.integrate(target,now,enabled,17.,19.)
    }
    pub(super) fn fold(&mut self, target: f32, now: f64, enabled: bool) -> bool {
        self.integrate(target, now, enabled, 8.6, 9.7)
    }
    fn integrate(&mut self,target:f32,now:f64,enabled:bool,decay:f32,frequency:f32)->bool {
        let changed=self.goal!=target;
        self.goal=target;
        let Some(last) = self.time.replace(now) else {
            self.x = target;
            return false;
        };
        // An edge wake can follow hundreds of milliseconds asleep. That time
        // belongs to the stationary frame, never debit it to a brand new goal.
        let elapsed=(now-last).max(0.);
        let dt=if changed && elapsed>0.024 {1./90.}else{elapsed.min(1./30.) as f32};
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
    pub(super) fn value(self)->f32{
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
        let fresh = || (id, Spring { time: Some(now - 1. / 90.), ..Default::default() });
        if i == self.items.len() {
            self.items.push(fresh());
        } else if self.items[i].0 != id {
            self.items[i] = fresh();
        }
        let spring = &mut self.items[i].1;
        if !enabled {
            *spring = Spring { time: Some(now), ..Default::default() };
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
        if n == 0 { assert!(x > 0. && x < 0.1); }
        if n == 8 { assert!(x > 0.8); }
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
        if target==0. {
            let now=ui.input(|i|i.time);
            ui.ctx().data_mut(|d|d.insert_temp(id,Spring{time:Some(now),..Default::default()}));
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
    frame(b,t,bottom,170.)
}
pub(super) fn visible(canvas:Rect,b:Rect,t:f32,bottom:bool)->Rect{
    // Keep the rebound continuously inside the work area on crowded screens.
    let room=2.*(b.left()-canvas.left()).min(canvas.right()-b.right()).max(0.);
    frame(b,t,bottom,(room/0.09).min(170.)).intersect(canvas)
}
fn frame(b: Rect, t: f32, bottom: bool, shoulder:f32) -> Rect {
    // Match both tangents at the two spring crossings. Linear clamping
    // made wide docks appear to collide with an invisible wall at t=1.
    let axis=|small:f32,large:f32,lo:f32,hi:f32|{
        let span=(large-small).max(0.);
        let a=lo.min(span);
        let b=hi.min(span);
        if t<=0.{return small+t*a;}
        if t>=1.{return large+(t-1.)*b;}
        // The spring already eases the motion. Match its rebound tangents
        // near each end without multiplying velocity through the middle.
        let edge=0.115;
        // Integral of smoothstep, with zero acceleration discontinuity
        // where the straight segment meets either rebound.
        let ramp=|x:f32|{let u=x/edge;edge*u*u*u*(1.-0.5*u)};
        let slope=(span-edge*(a+b)*0.5)/(1.-edge);
        if t<edge{return small+a*t+(slope-a)*ramp(t);}
        let u=1.-t;
        if u<edge{return large-b*u-(slope-b)*ramp(u);}
        small+slope*t+(a-slope)*edge*0.5
    };
    let size=vec2(axis(68_f32.min(b.width()),b.width(),100.,shoulder),axis(12.,b.height(),24.,60.));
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
        (((r.center().x - b.left()) * scale - 0.5 * width as f32).round() as i32).clamp(0, w - width)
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
        vec2((available - l.width).clamp(0., 106. * l.zoom+16.), 78. * l.zoom)
    }
    fn new(l: Layout, room: Vec2, focus: f32, strength: f32) -> Self {
        // Leave room for the fold spring while the hover spring is also at
        // its peak. Otherwise the native canvas cuts off both ends mid-flight.
        let reserve=(room.x*0.40).min(16.);
        let side = (room.x-reserve) * 0.5 * (strength*0.93).clamp(0.,1.);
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
        spring.fold(0.,0.,true);
        for (i,target) in [1.,0.].into_iter().enumerate(){
            let mut crossed=false;
            let mut returned=false;
            let nominal=bounds(b,target,true);
            for n in 1..=hz as usize {
                spring.fold(target,i as f64+n as f64/hz,true);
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


#[test]
fn idle_wake_does_not_spend_sleep_time_on_motion(){
    for start in [0.,1.] {
        let mut s=Spring::default();
        s.fold(start,0.,true);
        s.fold(1.-start,3.,true);
        assert!((s.x-start).abs()<0.03);
        let previous=s.x;
        let speed=s.v;
        s.fold(start,3.,true);
        assert!((previous-s.x).abs()<0.0001 && (speed-s.v).abs()<0.0001);
    }
}

#[test]
fn folding_crossings_have_continuous_speed(){
    let b=Rect::from_min_size(pos2(0.,10.),vec2(1216.,64.));
    for bottom in [true,false]{
        for t in [0.0f32,1.]{
            let size=|dt:f32|bounds(b,t+dt,bottom).size();
            let diff=(size(0.001)-size(0.))-(size(0.)-size(-0.001));
            assert!(diff.length()<0.008,"{diff:?}");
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
fn dock_reveal_is_continuous_with_hover_and_quick_reversal(){
    for hz in [60.,90.,120.,144.,165.] {
        for available in [510.,1024.,1440.,2560.]{
            let layout=Layout::new(&Preferences::default(),9,available);
            let room=Stretch::room(layout,available);
            let canvas=Rect::from_min_size(egui::Pos2::ZERO,vec2(layout.width,layout.height)+room);
            let mut spring=Spring::default();
            let mut amount=Spring::default();
            spring.fold(0.,0.,true);amount.update(0.,0.,true);
            let mut last=68.;
            for n in 1..=(2.5*hz) as i32{
                let time=n as f64/hz;
                let goal=if time<0.105 || (0.17..1.25).contains(&time){1.}else{0.};
                spring.fold(goal,time,true);
                amount.update(goal,time,true);
                let stretch=Stretch::new(layout,room,layout.width*0.5,amount.x);
                for bottom in [true,false]{
                    let b=stretch.rect(canvas,layout,bottom);
                    let vis=visible(canvas,b,spring.x,bottom);
                    assert!(vis.width()<=canvas.width()+0.01 && vis.height()>9.);
                    assert!((vis.center().x-canvas.center().x).abs()<0.01);
                    assert!((if bottom{canvas.bottom()-vis.bottom()}else{vis.top()}).abs()<0.001);
                    if bottom {
                        let step=(vis.width()-last).abs();
                        assert!(step*(hz as f32)<8.2*canvas.width(),"{hz}: {step} in {canvas:?}");
                        last=vis.width();
                    }
                }
            }
            assert_eq!(last,68.);
        }
    }
}
