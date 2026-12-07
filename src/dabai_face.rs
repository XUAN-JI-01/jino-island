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

pub(crate) const NAMES: [&str; 58] = [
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

// The profile of one continuous LED eye. Both renderers use the same silhouette.
#[derive(Clone, Copy)]
pub(crate) struct Eye {
    width: f32,
    height: f32,
    arch: f32,
    tilt: f32,
    x: f32,
    y: f32,
    heart: f32,
}

impl Eye {
    const fn new(width:f32, height:f32, arch:f32) -> Self {
        Self {width,height,arch,tilt:0.,x:0.,y:0.,heart:0.}
    }
    const fn lean(mut self, tilt:f32) -> Self { self.tilt=tilt; self }
    const fn at(mut self, x:f32, y:f32) -> Self { self.x=x; self.y=y; self }
    const fn heart(mut self) -> Self { self.heart=1.; self }

    // Vertical sections of a rounded lid. Curving its centerline produces both
    // open eyes and closed smiles without changing the topology during a blink.
    pub(crate) fn section(self, side:usize, index:usize) -> [f32;3] {
        let t=index as f32*2./EYE_STEPS as f32-1.;
        let edge=(1.-t.powi(4)).max(0.).sqrt().sqrt();
        let center=self.y+self.tilt*t+self.arch*(t*t-0.45);
        let upper=(1.-self.heart)*(-self.height*0.5*edge)
            +self.heart*(-self.height*0.43*edge-(t.abs()*std::f32::consts::PI).sin()*self.height*0.32);
        let lower=(1.-self.heart)*(self.height*0.5*edge)
            +self.heart*(self.height*0.70*(1.-t.abs())-self.height*0.02*edge);
        [(if side==0 {-11.4} else {11.4})+self.x+t*self.width*0.5,center+upper,center+lower]
    }
}
pub(crate) const EYE_STEPS:usize=20;

pub(crate) fn expression(face:usize)->[Eye;2] {
    const OPEN:Eye=Eye::new(9.2,15.,0.);
    const WIDE:Eye=Eye::new(12.2,16.8,0.);
    const SMILE:Eye=Eye::new(15.,4.4,4.7);
    const REST:Eye=Eye::new(13.4,2.8,-0.5);
    const SOFT:Eye=Eye::new(11.7,8.6,0.5);
    const HEART:Eye=Eye::new(15.8,11.2,0.).heart();
    const FOCUS:Eye=Eye::new(12.5,6.3,0.);
    const WORRY:Eye=Eye::new(11.4,8.8,-1.2);
    let pair=|eye|[eye,eye];
    let brows=|eye:Eye,slope|[eye.lean(slope),eye.lean(-slope)];
    match face {
        1=>pair(SMILE), 2=>[SMILE.at(1.,1.),SOFT.lean(-1.5).at(1.,1.)],
        3=>[OPEN,REST.lean(-1.2)], 4=>pair(HEART), 5=>pair(WIDE.at(0.,-1.8)),
        6=>brows(FOCUS,4.0), 7=>brows(WORRY.at(0.,2.5),-3.0),
        8=>brows(WORRY,-2.2), 9=>pair(Eye::new(13.7,18.,0.)),
        10=>[SOFT.lean(-2.1).at(-2.6,-2.0),OPEN.at(-2.6,-2.8)],
        11=>[WIDE.at(0.,-2.5),OPEN.at(0.,-1.2)], 12=>brows(FOCUS,1.7),
        13=>[SMILE.at(0.,-1.),SMILE.at(0.,0.9)], 14=>pair(REST.at(0.,2.)),
        15=>[REST.lean(2.),HEART], 16=>[SMILE.lean(2.),OPEN.at(1.,0.)],
        17=>brows(Eye::new(13.,3.8,2.4),3.0), 18=>brows(SOFT.at(0.,2.),-1.6),
        19=>[FOCUS.lean(1.3),SMILE.lean(-1.)], 20=>[SMILE,HEART],
        21=>brows(Eye::new(13.,4.3,-2.3).at(0.,1.6),-2.6),
        22=>pair(Eye::new(16.2,5.5,6.2)), 23=>[SMILE.at(-1.,1.7),SOFT.at(-1.,2.4)],
        24=>[WIDE,SMILE.at(0.,1.)], 25=>[OPEN.at(1.,-1.),WIDE.at(1.,-2.6)],
        26=>[SOFT.lean(-1.6),OPEN.at(-1.5,-1.6)], 27=>brows(SOFT.at(0.,2.4),1.8),
        28=>brows(Eye::new(13.6,5.,0.).at(0.,-0.8),3.0),
        29=>pair(Eye::new(10.6,13.,1.0).at(0.,-0.8)),
        30=>[SMILE.lean(2.7).at(-1.,-2.),WORRY.lean(-2.7).at(1.,2.)],
        31=>[FOCUS.at(0.,2.),REST.at(0.,2.)], 32=>pair(FOCUS.at(-3.,0.)),
        33=>pair(WIDE), 34=>brows(SMILE.at(0.,-0.7),1.7),
        35=>[OPEN.at(-2.,-2.),SOFT.lean(-2.).at(-2.,0.)],
        36=>[OPEN.at(1.,-1.2),WIDE.at(1.,-0.7)],
        37=>[REST.lean(1.3),SMILE], 38=>pair(Eye::new(16.,3.8,6.0)),
        39=>[WIDE.at(2.,-1.8),SOFT.at(2.,0.3)], 40=>[REST.at(0.,2.2),SOFT.at(0.,2.)],
        41=>pair(SMILE.at(0.,1.6)), 42=>[SOFT.at(3.,1.),FOCUS.at(3.,1.)],
        // Volume: listen in, settle, recoil, then gently close both eyes on mute.
        43=>[SOFT.at(-1.8,1.2),OPEN.at(-1.8,-1.5)],
        44=>pair(SOFT.at(0.,-0.6)), 45=>brows(Eye::new(13.7,4.2,3.1),2.3),
        46=>pair(Eye::new(12.2,2.8,0.).at(0.,0.5)),
        47=>pair(Eye::new(8.4,18.,0.).at(0.,-1.5)),
        48=>pair(Eye::new(11.1,7.8,0.).at(0.,1.6)),
        49=>[OPEN,WIDE.at(0.,-1.)], 50=>[SOFT,FOCUS.at(0.,1.)],
        51=>pair(SMILE.at(0.,-1.3)), 52=>brows(WORRY.at(0.,1.),-3.7),
        53=>pair(SOFT.at(0.,1.5)), 54=>[SOFT.at(2.,0.),OPEN.at(2.,-1.)],
        55=>[SMILE,SOFT.at(0.,0.6)], 56=>[WORRY.lean(-2.),SOFT.at(1.,1.)],
        57=>[OPEN.at(-2.,1.6),SOFT.at(-2.,2.)],
        _=>pair(OPEN),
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
    let before=expression(from);
    let after=expression(to);
    let open=expression(0);
    let gaze=gesture.look.clamp(Vec2::splat(-1.),Vec2::splat(1.))*3.;
    let rebound=if from==to {0.} else {(blend*std::f32::consts::PI).sin()};
    let blink=(1.-0.88*gesture.blink.clamp(0.,1.))*(1.-0.19*press);
    let feather=(0.70/painter.ctx().pixels_per_point()).min(u);
    let uv=eframe::egui::epaint::WHITE_UV;
    for side in 0..2 {
        let mut mesh=Mesh::default();
        // The second eyelid follows a beat behind the first during a reaction.
        let delay=if side==1 {0.08} else {0.};
        let t=((blend-delay)/(1.-delay)).clamp(0.,1.);
        for i in 0..=EYE_STEPS {
            let prior=before[side].section(side,i);
            let next=after[side].section(side,i);
            let rest=open[side].section(side,i);
            let mut point=[0.;3];
            for k in 0..3 {
                let value=prior[k]+(next[k]-prior[k])*t;
                let peek=if to==14 {gesture.peek*0.45} else {0.};
                point[k]=value+(rest[k]-value)*peek;
            }
            let middle=(point[1]+point[2])*0.5;
            let x=center.x+(point[0]*(1.+0.04*press)+gaze.x)*u;
            let cy=center.y+(middle*blink+gaze.y-1.4*rebound)*u;
            let half=(point[2]-point[1])*0.5*u*blink;
            // Extend the feather at each outer edge so both compact and enlarged
            // silhouettes have a smooth outline without a ring or a backplate.
            let fringe_x=if i==0 {-feather} else if i==EYE_STEPS {feather} else {0.};
            for (px,y,color) in [(x+fringe_x,cy-half-feather,Color32::TRANSPARENT),
                (x,cy-half,colored),(x,cy+half,colored),(x+fringe_x,cy+half+feather,Color32::TRANSPARENT)] {
                mesh.vertices.push(eframe::egui::epaint::Vertex {pos:Pos2::new(px,y),uv,color});
            }
            if i>0 {
                let base=(i as u32-1)*4;
                for row in 0..3 {
                    let a=base+row;
                    mesh.indices.extend_from_slice(&[a,a+1,a+4,a+1,a+5,a+4]);
                }
            }
        }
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
