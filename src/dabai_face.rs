//! Jino's LED face is drawn at the destination scale, from the resident bar to Home.
use crate::{
    anim::{hash01, smoothstep},
    paint::Card,
};
use eframe::egui::{vec2, Color32, Mesh, Painter, Pos2, Rect, Shape, Vec2};

use std::time::Duration;



pub(crate) const ANGRY: usize = 6;
pub(crate) const DIZZY: usize = 30;
pub(crate) const BORED: usize = 31;

pub(crate) const NAMES: [&str; 68] = [
    "平静",
    "开心",
    "脸红",
    "眨眼",
    "心动",
    "注意",
    "生气",
    "哭泣",
    "担心",
    "惊喜",
    "思考",
    "灵感",
    "专注",
    "听歌",
    "打盹",
    "飞吻",
    "调皮",
    "用力",
    "害羞",
    "得意",
    "抱心",
    "受挫",
    "庆祝",
    "饼干",
    "礼物",
    "收到消息",
    "侧耳倾听",
    "搬运文件",
    "专注冲刺",
    "充电中",
    "晕乎乎",
    "无聊", "扫描", "满格", "碰碰拳",
    "侧耳听", "灵光一闪", "眨眼致意", "笑弯了眼", "好奇打量", "哈欠", "收到啦", "偷瞄",
    "轻声", "正常音量", "大音量", "静音", "大写开启", "小写输入", "数字键开启", "数字键关闭", "网络接通", "网络断开", "电池供电", "切换输入法", "设备连上", "设备断开", "收到邮件",
    "抿水微笑", "伸展舒眉", "期待开饭", "下班雀跃", "放松呼吸", "凝神倾听", "探头张望", "斟酌", "会心一笑", "目光追随",
];

/// Two tiny LEDs share a gaze target and blink without polling at animation
/// rate while the strip is resting. The motion fits inside the native hit rect.
pub(crate) fn strip_eyes(painter:&Painter, panel:Rect, cursor:Option<Pos2>, side:bool, time:f64, motion:bool, ink:Color32)->Duration {
    let short=panel.width().min(panel.height());
    let unit=(short/5.).clamp(0.5,1.4);
    let cycle=(time.max(0.)/3.3).floor() as u64;
    let phase=(time.max(0.)%3.3) as f32;
    let duration=0.12+0.13*hash01(cycle+47);
    let first=0.8+0.7*hash01(cycle+13);
    let second=hash01(cycle+36)>0.68;
    let pulse=|start:f32|(1.-((phase-start)/duration*2.-1.).abs()).clamp(0.,1.);
    let blink=if motion {pulse(first).max(if second {pulse(first+duration+0.13)}else{0.})}else{0.};
    let major=if side {panel.height()}else{panel.width()};
    let direction=cursor.map(|p|if side {p.y-panel.center().y}else{p.x-panel.center().x});
    let target=(2.*hash01(cycle+39)-1.)*3.0;
    let old=(2.*hash01(cycle.saturating_sub(1)+39)-1.)*3.0;
    let look=direction.filter(|d|d.abs()<major*3.).map(|d|(d/(major*0.75)).clamp(-1.,1.)*3.)
        .unwrap_or_else(||old+(target-old)*smoothstep(0.,0.38,phase));
    let look=if motion {look*unit}else{0.};
    let thickness=(unit*(2.6-1.65*blink)).max(0.75);
    for dx in [-4.,4.] {
        let axis=(dx*unit+look).clamp(-major*0.4,major*0.4);
        let (offset,size)=if side {(vec2(0.,axis),vec2(thickness,unit*2.5))}else{(vec2(axis,0.),vec2(unit*2.5,thickness))};
        painter.rect_filled(Rect::from_center_size(panel.center()+offset,size),0.,ink);
    }
    if !motion {return Duration::MAX;}
    let mut next=3.3-phase;
    for (start,end) in [(0.,0.38),(first,first+duration),
        (if second {first+duration+0.13}else{3.3},if second {first+2.*duration+0.13}else{3.3})] {
        if phase<start {next=next.min(start-phase);} else if phase<end {next=next.min(1./30.);}
    }
    Duration::from_secs_f32(next.max(0.01))
}

struct LidFrame {
    amount: f32,
    active: bool,
    next: Duration,
}

/// Sample wall time, so a late frame or a long absence never queues missed blinks.
fn blink_clock(time: f64, napping: bool) -> LidFrame {
    let (period, attack, hold, release) = if napping {
        (14.0, 0.18, 0.14, 0.26)
    } else {
        (4.4, 0.085, 0.055, 0.155)
    };
    let onset = |cycle: u64| {
        let offset = f64::from(hash01(cycle.wrapping_add(11)));
        if napping { 2.0 + 2.5 * offset } else { 1.05 + 1.35 * offset }
    };
    let time = time.max(0.);
    let cycle = (time / period).floor() as u64;
    let phase = time.rem_euclid(period);
    let end = attack + hold + release;
    let start = onset(cycle);
    let second = !napping && hash01(cycle.wrapping_add(123)) > 0.83 && phase >= start + end;
    let elapsed = phase - start - if second { 0.45 } else { 0. };
    let active = (0.0..end).contains(&elapsed);
    let (amount, delay) = if elapsed < 0. {
        (0., -elapsed)
    } else if elapsed < attack {
        (smoothstep(0., attack as f32, elapsed as f32), (attack - elapsed).min(0.025))
    } else if elapsed < attack + hold {
        (1., attack + hold - elapsed)
    } else if active {
        (1. - smoothstep((attack + hold) as f32, end as f32, elapsed as f32), (end - elapsed).min(0.025))
    } else {
        (0., period - phase + onset(cycle.wrapping_add(1)))
    };
    LidFrame { amount: if second { amount * 0.86 } else { amount }, active, next: Duration::from_secs_f64(delay.max(0.001)) }
}

#[derive(Clone, Copy, Default)]
struct Gesture {
    look: Vec2,
    press: f32,
    blink: f32,
    peek: f32,
    listening: Option<crate::pet::MusicEyes>,
}

// Each row is a five-bit LED scanline. Unlit cells always show the background.
type Glyph = [u8; 5];
const OPEN: Glyph = [0b01100; 5];
const TALL: Glyph = [0b01110; 5];
const SHORT: Glyph = [0, 0b01100, 0b01100, 0b01100, 0];
const DOT: Glyph = [0, 0, 0b01100, 0b01100, 0];
const SMILE: Glyph = [0, 0b00100, 0b01010, 0b10001, 0];
const GRIN: Glyph = [0b01110, 0b11011, 0b10001, 0, 0];
const CLOSED: Glyph = [0, 0, 0b11111, 0, 0];
const SLEEP: Glyph = [0, 0, 0, 0b10001, 0b01110];
const HEART: Glyph = [0b01010, 0b11111, 0b11111, 0b01110, 0b00100];
const SPARK: Glyph = [0b00100, 0b01110, 0b11111, 0b01110, 0b00100];
const ROUND: Glyph = [0b01110, 0b10001, 0b10001, 0b10001, 0b01110];
const WINK: Glyph = [0b00010, 0b00100, 0b01000, 0b00100, 0b00010];
const LOWER: Glyph = [0, 0, 0b01110, 0b01110, 0b01110];
const SOFT: Glyph = [0, 0b01110, 0b01110, 0b01110, 0];
const LEVEL: Glyph = [0, 0b11111, 0b01110, 0, 0];
const SQUINT: Glyph = [0, 0b11000, 0b01110, 0b00111, 0];
const ANGRY_LID: Glyph = [0b10000, 0b01000, 0b00110, 0b00110, 0];
const DROOP: Glyph = [0, 0b00001, 0b00110, 0b01100, 0b01100];
const PEEK: Glyph = [0, 0b01110, 0b01100, 0b01100, 0];
const GLANCE: Glyph = [0b01100, 0b01100, 0b00110, 0b00110, 0];
const TEAR: Glyph = [0, 0b01111, 0b00010, 0b00010, 0b00010];
const DIZZY_EYE: Glyph = [0b11111, 0b10001, 0b10101, 0b10001, 0b11111];
const ARC: Glyph = [0, 0, 0b01110, 0b10001, 0];
const LOW_LID: Glyph = [0, 0, 0b11111, 0b00110, 0];

const fn mirror(mut eye: Glyph) -> Glyph {
    let mut row = 0;
    while row < 5 {
        eye[row] = eye[row].reverse_bits() >> 3;
        row += 1;
    }
    eye
}

fn expression(face: usize) -> [Glyph; 2] {
    // The first three poses follow the original Jino sheet: two vertical LEDs,
    // a pair of smiling arches and one open eye beside a wink.
    match face {
        1 => [SMILE; 2], 2 => [SMILE, ARC], 3 => [OPEN, WINK],
        4 => [HEART; 2], 5 => [OPEN, ROUND], 6 => [ANGRY_LID, mirror(ANGRY_LID)],
        7 => [TEAR, mirror(TEAR)], 8 => [DROOP, mirror(DROOP)], 9 => [ROUND; 2],
        10 => [mirror(GLANCE), OPEN], 11 => [SPARK, OPEN], 12 => [SQUINT, mirror(SQUINT)],
        13 => [GRIN, SMILE], 14 => [SLEEP; 2], 15 => [WINK, HEART], 16 => [WINK, OPEN],
        17 => [mirror(WINK), WINK], 18 => [ARC, SLEEP], 19 => [LEVEL, SMILE],
        20 => [SMILE, HEART], 21 => [SLEEP, DROOP], 22 => [SPARK; 2], 23 => [ARC, SMILE],
        24 => [ROUND, SPARK], 25 => [SHORT, ROUND], 26 => [PEEK, OPEN],
        27 => [LOWER, SOFT], 28 => [ANGRY_LID, mirror(SQUINT)], 29 => [OPEN, SPARK],
        30 => [DIZZY_EYE; 2], 31 => [LOW_LID, CLOSED], 32 => [GLANCE, GLANCE],
        33 => [ROUND, TALL], 34 => [GRIN, mirror(WINK)], 35 => [OPEN, PEEK],
        36 => [SHORT, SPARK], 37 => [CLOSED, SMILE], 38 => [GRIN; 2],
        39 => [ROUND, SOFT], 40 => [SLEEP, DOT], 41 => [ARC; 2], 42 => [PEEK, DOT],
        43 => [mirror(PEEK), OPEN], 44 => [SOFT; 2], 45 => [mirror(WINK), mirror(SQUINT)],
        46 => [CLOSED; 2], 47 => [TALL; 2], 48 => [DOT; 2],
        49 => [OPEN, TALL], 50 => [SHORT, LOW_LID], 51 => [SMILE, GRIN],
        52 => [DROOP, SLEEP], 53 => [SHORT; 2], 54 => [SOFT, GLANCE],
        55 => [SMILE, SOFT], 56 => [DROOP, PEEK], 57 => [LOWER, DOT],
        58 => [ARC, SHORT], 59 => [GRIN, TALL], 60 => [ROUND, SMILE], 61 => [SPARK, GRIN],
        62 => [ARC, LOWER], 63 => [GLANCE, TALL], 64 => [mirror(GLANCE), ROUND],
        65 => [LEVEL, PEEK], 66 => [GRIN, ARC], 67 => [OPEN, GLANCE],
        _ => [OPEN; 2],
    }
}

#[derive(Clone, Copy)]
pub(crate) struct MatrixPose {
    pub from: usize,
    pub to: usize,
    pub mix: f32,
    pub blink: f32,
    pub press: f32,
    pub peek: f32,
    pub gaze: Vec2,
}

impl MatrixPose {
    /// Emits device-pixel-aligned squares. Aperture changes redistribute light
    /// between rows instead of stretching the individual LEDs into rectangles.
    pub(crate) fn dots(&self, side: usize, center: Pos2, unit: f32, ppp: f32, mut emit: impl FnMut(Rect, f32)) {
        let pitch = (3.25 * unit * ppp).ceil().max(2.);
        let gap = (0.16 * pitch).round().clamp(1., pitch - 1.);
        let size = pitch - gap;
        let blend = self.mix.clamp(0., 1.);
        let t = if side == 1 { ((blend - 0.08) / 0.92).clamp(0., 1.) } else { blend };
        let before = expression(self.from)[side];
        let after = expression(self.to)[side];
        let peek = if self.to == 14 { self.peek.clamp(0., 1.) } else { 0. };
        let press = self.press.clamp(-0.15, 1.);
        let aperture = (1. - self.blink.clamp(0., 1.)) * (1. - 0.40 * press);
        let rebound = if self.from == self.to { 0. } else { (blend * std::f32::consts::PI).sin() };
        let gaze = self.gaze.clamp(Vec2::splat(-1.), Vec2::splat(1.)) * 3.;
        let x = if side == 0 { -13. } else { 13. };
        let origin = (center + (gaze + vec2(x, press - 1.4 * rebound)) * unit) * ppp;
        let left = (origin.x - pitch * 2. - size * 0.5).round();
        let top = (origin.y - pitch * 2. - size * 0.5).round();
        let mut lights = [[0.0_f32; 5]; 5];
        for row in 0..5 {
            let y = ((row as f32 - 2.) * aperture + 2.).clamp(0., 4.);
            let lo = y.floor() as usize;
            let hi = (lo + 1).min(4);
            for col in 0..5 {
                let mask = 1 << (4 - col);
                let lit = |glyph: Glyph| f32::from(u8::from(glyph[row] & mask != 0));
                let target = lit(after) + (lit(OPEN) - lit(after)) * peek;
                let strength = lit(before) + (target - lit(before)) * t;
                lights[lo][col] = lights[lo][col].max(strength * (1. - y.fract()));
                lights[hi][col] = lights[hi][col].max(strength * y.fract());
            }
        }
        for (row, values) in lights.iter().enumerate() {
            for (col, &level) in values.iter().enumerate() {
                if level > 0.001 {
                    let min = Pos2::new(left + col as f32 * pitch, top + row as f32 * pitch) / ppp;
                    emit(Rect::from_min_size(min, Vec2::splat(size / ppp)), level);
                }
            }
        }
    }
}


#[derive(Clone, Copy)]
pub(crate) enum FaceStyle { Robot, Eyes { dark: bool } }

fn draw(painter: &Painter, rect: Rect, from: usize, to: usize, mix: f32, style: FaceStyle, gesture: Gesture) {
    if !rect.is_positive() || !painter.clip_rect().intersects(rect) { return; }
    let u = match style {
        FaceStyle::Robot => (rect.width()/94.).min(rect.height()/48.),
        FaceStyle::Eyes { .. } => (rect.width()/57.).min(rect.height()/27.),
    };
    let center = rect.center();
    let press = gesture.press.clamp(-0.15,1.);
    let part = |x:f32,y:f32,w:f32,h:f32| Rect::from_center_size(
        center+vec2(x,y)*u, vec2(w*(1.+0.045*press),h*(1.-0.085*press))*u);
    if matches!(style, FaceStyle::Robot) {
        for sign in [-1.,1.] {
            painter.rect_filled(part(43.*sign,0.,5.,13.),3.*u,Color32::from_gray(74));
        }
        painter.rect_filled(part(0.,0.,77.,43.),20.*u,Color32::from_gray(142));
        painter.rect_filled(part(0.,0.,74.,40.),19.*u,Color32::from_gray(20));
        painter.rect_filled(part(0.,0.,65.,32.),15.*u,Color32::from_gray(64));
        painter.rect_filled(part(0.,0.,63.,30.),14.*u,Color32::from_gray(8));
    }
    let (from,to,blend) = match gesture.listening {
        Some(m) if from == 13 && to == 13 => (m.from,m.to,m.amount),
        _ => (from,to,mix),
    };
    let blend = blend.clamp(0.,1.);
    let dark = matches!(style, FaceStyle::Eyes { dark:true });
    let color = |expression| match expression {
        4|15|20 if dark => Color32::from_rgb(148,36,63),
        22|24 if dark => Color32::from_rgb(115,78,6),
        7 if dark => Color32::from_rgb(17,89,114),
        4|15|20 => Color32::from_rgb(255,120,133),
        22|24 => Color32::from_rgb(255,219,98),
        7 => Color32::from_rgb(141,218,247),
        _ if dark => Color32::from_gray(32), _ => Color32::from_gray(246),
    };
    let colored=crate::paint::mix(color(from),color(to),blend);
    let pose = MatrixPose { from, to, mix: blend, blink: gesture.blink, press, peek: gesture.peek, gaze: gesture.look };
    for side in 0..2 {
        let mut mesh = Mesh::default();
        pose.dots(side, center, u, painter.ctx().pixels_per_point(), |rect, level| {
            mesh.add_colored_rect(rect, colored.gamma_multiply(level));
        });
        painter.add(Shape::mesh(mesh));
    }
}

pub(crate) fn preview(painter: &Painter, rect: Rect, face: usize, _dark_ink: bool, blink: f32, pointer: Option<Pos2>) {
    let look = pointer.map_or(Vec2::ZERO, |p| crate::dabai_gestures::GazeWatch::at(rect, p).direction);
    draw(painter, rect, face, face, 1., FaceStyle::Robot, Gesture { look, blink: blink.clamp(0., 1.), ..Default::default() });
}

fn scheduled_lids(c: &Card<'_>, time: f64, napping: bool) -> Gesture {
    if !c.live || c.face_pointer.is_some_and(|frame| !frame.face_visible) {
        return Gesture::default();
    }
    let lids = blink_clock(time, napping);
    if let Some(frame) = c.face_pointer {
        frame.blinking.set(frame.blinking.get() || lids.active);
        frame.next_blink.set(frame.next_blink.get().min(lids.next));
    } else {
        c.ui.ctx().request_repaint_after(lids.next);
    }
    if napping { Gesture { peek: lids.amount, ..Default::default() } }
    else { Gesture { blink: lids.amount, ..Default::default() } }
}

/// At just 38 points wide the eye pair is the character's identifying detail.
/// Translate it as one piece; only the shell squeezes or the lids blink.
pub(crate) fn on_progress(c: &Card<'_>, rect: Rect, from: usize, to: usize, mix: f32, time: f64, gaze: Vec2) {
    if !c.painter.clip_rect().intersects(rect) || c.painter.opacity() <= 0.001 { return; }
    in_rect(c, rect, from, to, mix, time, FaceStyle::Robot, gaze, 0., None);
}

pub(crate) fn in_rect(
    c: &Card<'_>,
    rect: Rect,
    from: usize,
    face: usize,
    mix: f32,
    t: f64,
    style: FaceStyle,
    look: Vec2,
    press: f32,
    listening: Option<crate::pet::MusicEyes>,
) {
    if !c.painter.clip_rect().intersects(rect) || c.painter.opacity() <= 0.001 {
        return;
    }
    let animated = crate::bar_layout::animations_enabled() && c.ui.style().animation_time > 0.;
    let look = look.clamp(Vec2::splat(-1.), Vec2::splat(1.));
    let gesture = if animated {
        let lids = scheduled_lids(c, t, face == 14 && (mix >= 1. || from == face));
        Gesture { look, press: press.clamp(-0.15, 1.), listening, ..lids }
    } else {
        Gesture { look, ..Default::default() }
    };
    let ctx = c.ui.ctx();
    let layer = c.painter.layer_id();
    let start = crate::skin_paint::shape_count(ctx, layer);
    draw(&c.painter, rect, from, face, if animated { mix } else { 1. }, style, gesture);
    // These inks are selected for the actual background. Applying the general
    // skin mapping a second time would turn graphite eyes back into paper.
    crate::skin_paint::tone_since(ctx, layer, start, |color, _| color);
}

pub(crate) fn paint(c: &Card<'_>, cx: f32, face: usize, t: f64, dark_ink: bool) {
    in_rect(c, c.rect(cx - 23.5, 1., 47., 28.), face, face, 1., t, FaceStyle::Eyes { dark: dark_ink }, Vec2::ZERO, 0., None);
}

#[cfg(test)]
mod tests;
