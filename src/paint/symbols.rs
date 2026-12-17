//! Small vector signs are drawn on a shared local coordinate system. Stroke
//! widths remain in DIP even when an individual pictogram is resized.
use super::{alpha, Card, H};
use crate::theme::{self, W};
use eframe::egui::{self, Color32, Stroke};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
type Pt = (f32, f32);
struct Symbol<'a, 'ui> {
    c: &'a Card<'ui>,
    x: f32,
    y: f32,
    k: f32,
}
impl<'a, 'ui> Symbol<'a, 'ui> {
    fn at(c: &'a Card<'ui>, x: f32, y: f32, k: f32) -> Self {
        Self { c, x, y, k }
    }
    fn xy(&self, p: Pt) -> Pt {
        (self.x + p.0 * self.k, self.y + p.1 * self.k)
    }
    fn fill<const N: usize>(&self, pts: [Pt; N], ink: Color32) {
        self.c.poly(&pts.map(|p| self.xy(p)), ink);
    }
    fn line<const N: usize>(&self, pts: [Pt; N], width: f32, ink: Color32) {
        self.c.path(&pts.map(|p| self.xy(p)), width, ink);
    }
    fn segment(&self, a: Pt, b: Pt, width: f32, ink: Color32) {
        self.c.seg(self.xy(a), self.xy(b), width, ink);
    }
    fn dot(&self, p: Pt, r: f32, ink: Color32) {
        let (x, y) = self.xy(p);
        self.c.circle(x, y, self.k * r, ink);
    }
    fn tile(&self, origin: Pt, size: Pt, r: f32, ink: Color32) {
        let (x, y) = self.xy(origin);
        self.c
            .fill(x, y, size.0 * self.k, size.1 * self.k, r * self.k, ink);
    }
}
pub fn battery(c: &Card, x: f32, y: f32, pct: Option<u8>, charging: bool, k: f32) {
    let level = f32::from(pct.unwrap_or(100)) / 100.;
    let ink = match (charging, level < 0.2) {
        (true, _) => theme::CHARGE,
        (_, true) => theme::RED,
        _ => Color32::from_rgb(220, 220, 224),
    };
    let radius = 8.2 * k;
    let width = 2.6 * k;
    c.ring(x, y, radius, width, alpha(ink, 0.22));
    if level < 0.999 {
        c.arc(
            x,
            y,
            radius,
            -FRAC_PI_2,
            TAU * level.max(0.02) - FRAC_PI_2,
            width,
            ink,
        );
    } else {
        c.ring(x, y, radius, width, ink);
    }
    let icon = Symbol::at(c, x, y, k);
    match pct.filter(|_| !charging) {
        Some(n) => c.rolling("resident-computer-battery").text(
            x,
            y + k * 2.4,
            &n.to_string(),
            k * 6.6,
            W::Bold,
            ink,
            H::Center,
        ),
        None => {
            for sign in [-1., 1.] {
                icon.fill(
                    [
                        (sign * 1.6, -sign * 5.),
                        (-sign * 3.2, sign * 0.9),
                        (sign * 0.3, sign * 0.9),
                    ],
                    ink,
                );
            }
            0.
        }
    };
}
pub fn play_pause(c: &Card, cx: f32, cy: f32, size: f32, t: f32, ink: Color32) {
    let width = size * 0.86;
    let (left, right) = (-width / 2., width / 2.);
    let h = size / 2.;
    let offset = width * 0.08 * (1. - t);
    let origin = Symbol::at(c, cx, cy, 1.);
    if t == 0. {
        origin.fill(
            [
                (left + offset, -h),
                (right + offset, 0.),
                (left + offset, h),
            ],
            ink,
        );
        return;
    }
    let interpolated = |x: f32, y: f32, end_x: f32, end_y: f32| {
        (
            (x + offset) * (1. - t) + end_x * t,
            y * (1. - t) + end_y * t,
        )
    };
    let inner = width * 0.16;
    for (from, to) in [
        (
            [(left, -h), (0., -h / 2.), (0., h / 2.), (left, h)],
            [(left, -h), (-inner, -h), (-inner, h), (left, h)],
        ),
        (
            [(0., -h / 2.), (right, -0.01), (right, 0.01), (0., h / 2.)],
            [(inner, -h), (right, -h), (right, h), (inner, h)],
        ),
    ] {
        origin.fill(
            std::array::from_fn::<_, 4, _>(|i| {
                interpolated(from[i].0, from[i].1, to[i].0, to[i].1)
            }),
            ink,
        );
    }
}
pub fn skip(c: &Card, x: f32, y: f32, dir: f32, ink: Color32) {
    for offset in [-4.3, 4.3] {
        let s = Symbol::at(c, x + offset, y, 1.);
        s.fill([(-4.6 * dir, -6.), (4.6 * dir, 0.), (-4.6 * dir, 6.)], ink);
    }
}
pub fn playback_bars(c: &Card, x: f32, y: f32, time: f64, playing: bool, ink: Color32) {
    wave(c,x,y,time,playing,ink,false)
}
pub fn wave_ink(n:f32,time:f64,moving:bool)->Color32{
    let phase=n*0.69-if moving{(time%30.) as f32*std::f32::consts::TAU/3.}else{0.};
    let component=|a:f32|(174.+81.*(phase+a).cos()) as u8;
    Color32::from_rgb(component(2.1),component(0.),component(-2.1))
}
pub fn wave(c:&Card,x:f32,y:f32,time:f64,playing:bool,ink:Color32,flow:bool){
    let s = Symbol::at(c, x, y, 1.);
    for col in 0..5 {
        let n = col as f32;
        let ink=if flow {
            let moving=playing && crate::bar_layout::animations_enabled() && c.ui.style().animation_time>0.;
            wave_ink(n,time,moving)
        } else {ink};
        let h = if playing {
            7.5 + 4. * ((time as f32) * (5. + n * 0.7) + n * 1.6).sin()
        } else {
            3.5
        };
        s.tile((n * 3.9 - 7.8, -h / 2.), (1.9, h), 0.95, ink);
    }
}
pub fn speaker(c: &Card, x: f32, y: f32, muted: bool, ink: Color32) {
    let s = Symbol::at(c, x, y, 1.);
    s.tile((-7., -2.8), (4., 5.6), 0.8, ink);
    s.fill([(-4., -2.8), (0.5, -6.), (0.5, 6.), (-4., 2.8)], ink);
    if muted {
        for n in [-1., 1.] {
            s.segment((4., 2.7 * n), (9., -2.7 * n), 1.4, ink);
        }
    } else {
        for (r, fade) in [(5.4, 1.), (8.5, 0.6)] {
            c.arc(x - 0.8, y, r, -0.7, 0.7, 1.4, alpha(ink, fade));
        }
    }
}
pub fn note(c: &Card, x: f32, y: f32, size: f32, ink: Color32) {
    let s = Symbol::at(c, x, y, size);
    for (hx, hy, stem, top) in [(-0.24, 0.28, -0.11, -0.30), (0.26, 0.18, 0.39, -0.42)] {
        s.dot((hx, hy), 0.14, ink);
        s.segment((stem, hy), (stem, top), 1.6, ink);
    }
    let a = -0.11 * size - 0.8;
    let b = 0.39 * size + 0.8;
    Symbol::at(c, x, y, 1.).fill(
        [
            (a, -0.30 * size),
            (b, -0.42 * size),
            (b, -0.30 * size),
            (a, -0.18 * size),
        ],
        ink,
    );
}
pub(crate) fn page_shortcut_icon(c: &Card, page: usize, x: f32, y: f32, ink: Color32) {
    use crate::app::{
        BLUETOOTH_PAGE, CALENDAR_PAGE, FOCUS_PAGE, MAIL_PAGE, MUSIC_PAGE, PERFORMANCE_PAGE,
        QUOTA_PAGE, SHELF_PAGE, TODO_PAGE, WATER_PAGE, WEATHER_PAGE,
    };
    let key = match page {
        MUSIC_PAGE => "music-2",
        FOCUS_PAGE => "timer",
        WATER_PAGE => "heart-pulse",
        SHELF_PAGE => "folder-input",
        TODO_PAGE => "list-checks",
        MAIL_PAGE => "mail",
        QUOTA_PAGE => "gauge",
        CALENDAR_PAGE => "calendar-days",
        WEATHER_PAGE => "cloud-sun",
        PERFORMANCE_PAGE => "activity",
        BLUETOOTH_PAGE => "bluetooth",
        _ => "panels-top-left",
    };
    crate::desk_ui::icon(c, key, x - 6., y - 6., 12., ink);
}
pub fn stopwatch(c: &Card, x: f32, y: f32, r: f32, hand: f32, ink: Color32) {
    let s = Symbol::at(c, x, y, 1.);
    c.ring(x, y + 2., r, 3., ink);
    s.tile((-6.8, -r - 6.), (13.6, 3.6), 1.6, ink);
    s.tile((-1.8, -r - 3.), (3.6, 4.), 1., ink);
    let polar = |angle: f32, dist: f32| (dist * angle.sin(), 2. - dist * angle.cos());
    s.segment(polar(0.78, r + 2.5), polar(0.78, r + 6.), 3.4, ink);
    s.segment((0., 2.), polar(hand, 0.62 * r), 3., ink);
    s.dot((0., 2.), 2., ink);
}
pub fn reset(c: &Card, x: f32, y: f32, spin: f32, ink: Color32) {
    let theta = spin - 1.1;
    let (sc, cc) = theta.sin_cos();
    let radius = 5.6;
    c.arc(x, y, radius, theta, theta + 5., 1.8, ink);
    let s = Symbol::at(c, x + radius * cc, y + radius * sc, 1.);
    s.fill(
        [(0., 3.4), (2.8, -0.6), (-2.8, -0.6)].map(|(n, t)| (n * cc + t * sc, n * sc - t * cc)),
        ink,
    );
}
pub fn coffee(c: &Card, x: f32, y: f32, ink: Color32) {
    c.stroke(x - 4.5, y - 2., 7.6, 6., 1.8, 1.1, ink);
    c.arc(x + 3.4, y + 1., 1.8, -FRAC_PI_2, FRAC_PI_2, 1.1, ink);
    let s = Symbol::at(c, x, y, 1.);
    for (anchor, top) in [(-2., -5.8), (0.6, -6.4)] {
        s.segment((anchor, top), (anchor, -3.8), 1., ink);
    }
}
pub fn target(c: &Card, x: f32, y: f32, ink: Color32) {
    for r in [2.4, 5.] {
        c.ring(x, y, r, 1.1, ink);
    }
    let s = Symbol::at(c, x, y, 1.);
    s.segment((0., 0.), (5.2, -5.2), 1.2, ink);
    s.fill([(4.4, -4.4), (5.6, -7.4), (7.4, -5.6)], ink);
}
pub fn chair(c: &Card, x: f32, y: f32, k: f32, ink: Color32) {
    let s = Symbol::at(c, x, y, k);
    let supports = [
        ((-9., -13.), (-7., 0.5), 5.),
        ((-7., 2.), (8.5, 2.), 4.6),
        ((-4., -4.5), (5., -4.5), 2.2),
        ((3.5, -4.5), (3.5, 0.), 2.2),
        ((0.5, 4.), (0.5, 10.), 2.6),
        ((-9., 11.), (10., 11.), 2.4),
    ];
    for (a, b, width) in supports {
        s.segment(a, b, width * k, ink);
        for end in [a, b] {
            s.dot(end, width / 2., ink);
        }
    }
    for leg in [-9., 10.] {
        s.dot((leg, 14.), 2., ink);
    }
}
pub fn droplet(c: &Card, x: f32, y: f32, size: f32, ink: Color32) {
    let radius = size * 0.34;
    let tangent = (radius / (size - radius)).clamp(-1., 1.).acos();
    let mut curve = [(x, y - size / 2.); 22];
    for (i, point) in curve[1..].iter_mut().enumerate() {
        let a = tangent + (TAU - 2. * tangent) * i as f32 / 20.;
        *point = (
            x + radius * a.sin(),
            y + size / 2. - radius * (1. + a.cos()),
        );
    }
    c.poly(&curve, ink);
}
pub(crate) fn bell_swing(elapsed: f64) -> f32 {
    let phase = (elapsed / 0.95) as f32;
    if !(0.0..1.).contains(&phase) {
        return 0.;
    }
    (phase * 2. * TAU).sin() * 0.48 * (1. - phase).sqrt()
}
pub fn bell(c: &Card, x: f32, y: f32, ink: Color32, angle: f32) {
    let (sin, cos) = angle.sin_cos();
    let swing = |(a, b): Pt| {
        (
            x + a * cos - (b + 5.) * sin,
            y - 5. + a * sin + (b + 5.) * cos,
        )
    };
    let mut curve = [(0., 0.); 17];
    for (i, p) in curve[..13].iter_mut().enumerate() {
        let a = i as f32 * PI / 12.;
        *p = (-3.4 * a.cos(), -0.6 - 3.4 * a.sin());
    }
    curve[13..].copy_from_slice(&[(3.6, 2.4), (4.6, 3.2), (-4.6, 3.2), (-3.6, 2.4)]);
    c.poly(&curve.map(swing), ink);
    let (px, py) = swing((0., 4.6));
    c.circle(px, py, 1.2, ink);
}
pub fn gear(c: &Card, x: f32, y: f32, ink: Color32) {
    let mut points = Vec::with_capacity(64);
    for tooth in 0..8 {
        for (step, r) in [7., 7., 5.6, 5.6, 5.6, 5.6, 7., 7.].iter().enumerate() {
            let a = TAU * (8 * tooth + step) as f32 / 64.;
            let (sn, cs) = a.sin_cos();
            points.push(c.pos(x + cs * r, y + sn * r));
        }
    }
    let stroke = Stroke::new(c.s * 1.2, ink);
    c.painter.add(egui::Shape::closed_line(points, stroke));
    c.painter.circle_stroke(c.pos(x, y), 2.3 * c.s, stroke);
}
pub fn sliders(c: &Card, x: f32, y: f32, ink: Color32) {
    let s = Symbol::at(c, x, y, 1.);
    for (y, knob) in [(-2.4, -2.), (2.4, 2.2)] {
        s.segment((-5., y), (5., y), 1.1, ink);
        s.dot((knob, y), 1.9, ink);
    }
}
pub fn plus(c: &Card, x: f32, y: f32, r: f32, fill: Color32, ink: Color32) {
    let s = Symbol::at(c, x, y, r);
    s.dot((0., 0.), 1., fill);
    s.segment((-0.5, 0.), (0.5, 0.), 1.3, ink);
    s.segment((0., -0.5), (0., 0.5), 1.3, ink);
}
pub fn pencil(c: &Card, x: f32, y: f32, size: f32, ink: Color32) {
    let s = Symbol::at(c, x, y, size);
    let a = (-0.30, 0.14);
    let b = (-0.12, 0.32);
    s.fill([a, (0.22, -0.38), (0.4, -0.2), b], ink);
    s.fill([(-0.4, 0.42), a, b], ink);
}
pub fn check(c: &Card, x: f32, y: f32, size: f32, t: f32, width: f32, ink: Color32) {
    if t <= 0. {
        return;
    }
    let s = Symbol::at(c, x, y, size);
    let lerp = |(ax, ay): Pt, (bx, by): Pt, k: f32| (ax + (bx - ax) * k, ay + (by - ay) * k);
    let [a, b, end] = [(-0.45, 0.02), (-0.12, 0.34), (0.48, -0.32)];
    if t <= 0.4 {
        s.line([a, lerp(a, b, t / 0.4)], width, ink);
    } else {
        s.line([a, b, lerp(b, end, ((t - 0.4) / 0.6).min(1.))], width, ink);
    }
}
pub fn checklist(c: &Card, x: f32, y: f32, size: f32, ink: Color32, plate: Color32) {
    let s = Symbol::at(c, x, y, size);
    s.tile((-0.5, -0.5), (1., 1.), 0.26, plate);
    for row in -1..=1 {
        let offset = 0.24 * row as f32;
        let (t, u) = s.xy((-0.17, offset));
        check(c, t, u, 0.2 * size, 1., 1.6, ink);
        s.segment((0.04, offset), (0.28, offset), 1.6, ink);
    }
}
pub fn tray(c: &Card, x: f32, y: f32, size: f32, drop: f32, ink: Color32, shade: Color32) {
    let s = Symbol::at(c, x, y, size / 30.);
    let top = drop - 13.;
    s.tile((-1.8, top), (3.6, 8.), 1., ink);
    s.fill([(-6., top + 6.5), (6., top + 6.5), (0., top + 12.5)], ink);
    s.fill([(-10., 1.), (10., 1.), (13.5, 8.5), (-13.5, 8.5)], shade);
    s.tile((-14., 8.), (28., 8.5), 1.8, ink);
    s.fill(
        std::array::from_fn::<_, 17, _>(|i| {
            let a = i as f32 * PI / 16.;
            (a.cos() * 4.6, 8. + a.sin() * 3.6)
        }),
        shade,
    );
}
