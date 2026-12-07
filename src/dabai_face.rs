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

pub(crate) const NAMES: [&str; 35] = [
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
    "收到来信",
    "侧耳倾听",
    "搬运文件",
    "专注冲刺",
    "充电中",
    "晕乎乎",
    "无聊", "扫描", "满格", "碰碰拳",
];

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

// Five columns per row on the faceplate LED matrix.
pub(crate) const LED: [[u8; 5]; 17] = [
    [6,6,6,6,6], [0,4,10,17,0], [0,0,0,31,0], [0,2,4,8,4],
    [10,31,31,14,4], [4,21,14,21,4], [16,8,4,2,0], [1,2,4,8,0],
    [14,17,17,17,14], [0,0,31,1,0], [14,17,5,4,4], [0,17,10,4,0],
    [10,4,10,17,0], [15,9,9,25,24], [31,17,21,17,31], [4,14,31,14,4],
    [0,4,14,4,0],
];
pub(crate) fn eye_pair(expression: usize) -> [usize; 2] {
    const PAIRS: [[usize;2];35] = [
        [0,0],[1,1],[1,3],[0,3],[4,4],[0,8],[6,7],[9,9],
        [7,6],[8,8],[9,0],[5,0],[9,2],[13,1],[2,2],[3,4],
        [3,0],[7,3],[11,11],[9,3],[4,1],[6,11],[5,5],[14,3],
        [15,1],[14,0],[0,7],[9,14],[6,0],[16,15],[12,12],[2,9],[0,14],[15,15],[3,7],
    ];
    PAIRS[expression.min(PAIRS.len()-1)]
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
    let press = gesture.press.clamp(0.,1.);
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
    let expression = if mix < 0.5 {from} else {to};
    let expression = if expression == 13 {
        gesture.listening.map_or(expression, |m| if m.amount < 0.5 {m.from} else {m.to})
    } else {expression};
    let dark = matches!(style, FaceStyle::Eyes { dark: true });
    let colored = match expression {
        4|15|20 if dark => Color32::from_rgb(148,36,63),
        11|22|24 if dark => Color32::from_rgb(115,78,6),
        7|29 if dark => Color32::from_rgb(17,89,114),
        4|15|20 => Color32::from_rgb(255,120,133), 11|22|24 => Color32::from_rgb(255,219,98),
        7|29 => Color32::from_rgb(141,218,247), _ if dark => Color32::from_gray(32), _ => Color32::from_gray(246),
    };
    let lift = 1. - 0.84 * gesture.blink.clamp(0.,1.);
    let delta = gesture.look.clamp(Vec2::splat(-1.),Vec2::splat(1.))*u*3.;
    let mut pixels = Mesh::default();
    for (side, glyph) in eye_pair(expression).into_iter().enumerate() {
        let glyph = if expression == 14 && gesture.peek > 0.45 {0} else {glyph};
        let x = if side == 0 {-13.} else {13.};
        for (row, bits) in LED[glyph].iter().enumerate() {
            for col in 0..5 {
                if bits & (1 << (4-col)) != 0 {
                    let dot = part(x+(col as f32-2.)*3.25,(row as f32-2.)*3.25*lift,2.85,2.85*lift);
                    pixels.add_colored_rect(dot.translate(delta),colored);
                }
            }
        }
    }
    painter.add(Shape::mesh(pixels));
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
