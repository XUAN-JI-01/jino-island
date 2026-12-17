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

mod atlas;
mod eye_regions;
mod motion;
mod transition;
pub(crate) fn morph_seconds(id:usize)->f64 {transition::duration(id)}
use motion::Lights;
pub(crate) use atlas::*;

/// The strip uses the same eye cells, rotated into the side dock when needed.
pub(crate) fn strip_eyes(painter:&Painter, panel:Rect, cursor:Option<Pos2>, side:bool, time:f64, motion:bool, ink:Color32)->Duration {
    let (short,major)=(panel.width().min(panel.height()),panel.width().max(panel.height()));
    let cycle=(time.max(0.)/3.3).floor() as u64;
    let phase=(time.max(0.)%3.3) as f32;
    let duration=0.12+0.13*hash01(cycle+47);
    let first=0.8+0.7*hash01(cycle+13);
    let second=hash01(cycle+36)>0.68;
    let pulse=|start:f32|(1.-((phase-start)/duration*2.-1.).abs()).clamp(0.,1.);
    let lid=|delay| if motion {pulse(first+delay).max(if second {pulse(first+duration+0.13+delay)}else{0.})}else{0.};
    let target=cursor.map(|p|crate::dabai_gestures::GazeWatch::at(panel,p).direction)
        .map(|v| if side {vec2(v.y,v.x)}else{v})
        .unwrap_or_else(|| if motion {idle_glance(time)} else {Vec2::ZERO});
    let eyes=CellPose::new(0,target,[lid(0.),lid(0.025)],0.,0.);
    let lights=Lights::new(0,motion.then_some(time));
    let pitch=((short-1.95).max(short*0.69)/5.).min(major/15.);
    let mut mesh=Mesh::default();
    for y in 2..=6 {
        for x in 0..15 {
            let pixel=lights.pixel(&eyes,x,y,false);
            if pixel.a()==0 {continue;}
            let (along,across)=((x as f32-7.)*pitch,(y as f32-4.)*pitch);
            let along=along*1.55;
            let offset=if side {vec2(across,along)} else {vec2(along,across)};
            mesh.add_colored_rect(Rect::from_center_size(panel.center()+offset,if side{vec2(pitch,1.5*pitch)}else{vec2(1.5*pitch,pitch)}),
                ink);
        }
    }
    painter.add(Shape::mesh(mesh));
    if !motion {return Duration::MAX;}
    let mut next=3.3-phase;
    for (start,end) in [(0.,0.38),(first,first+duration+0.025),
        (if second {first+duration+0.13}else{3.3},if second {first+2.*duration+0.155}else{3.3})] {
        if phase<start {next=next.min(start-phase);} else if phase<end {next=next.min(1./30.);}
    }
    let next=Duration::from_secs_f32(next.max(0.01)).min(motion::wake(0,time));
    if cursor.is_none() {next.min(glance_wake(time))} else {next}
}

struct LidFrame {
    amount: f32,
    active: bool,
    next: Duration,
}

/// Sample wall time, so a late frame or a long absence never queues missed blinks.
fn blink_clock(time: f64, napping: bool) -> LidFrame {
    lid_clock(time, napping, false)
}

fn lid_clock(time: f64, napping: bool, music: bool) -> LidFrame {
    let (period, attack, hold, release) = if napping {
        (14.0, 0.18, 0.14, 0.26)
    } else if music {
        (6.4, 0.10, 0.055, 0.16)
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
    let second = !music && !napping && hash01(cycle.wrapping_add(123)) > 0.83 && phase >= start + end;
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
    other_blink: Option<f32>,
    peek: f32,
    time: Option<f64>,
}

#[derive(Clone, Copy)]
pub(crate) struct MatrixPose {
    pub from: usize,
    pub to: usize,
    pub mix: f32,
    pub blink: [f32;2],
    pub press: f32,
    pub peek: f32,
    pub gaze: Vec2,
    pub time: Option<f64>,
}

/// A pose animates the light inside an eye's own rectangle. Its bounds and all
/// surrounding artwork use atlas coordinates throughout the gesture.
struct CellPose {
    pattern: &'static [&'static [u8; 15]; 10],
    eyes: [[u8;4];2],
    shift: (i8,i8),
    gaze: Vec2,

    lids: [f32;2],
    peek: f32,
}

impl CellPose {
    fn new(id:usize, gaze:Vec2, blink:[f32;2], press:f32, peek:f32)->Self {
        let index=atlas::PATTERN_IDS.get(id).copied().unwrap_or(0);
        let squeeze=0.60*press.clamp(0.,1.);
        let eyes=eye_regions::EYES[index];
        let pattern=&atlas::PATTERNS[index];
        // Move the pair as one rigid drawing. Refuse any step that
        // would enter a decoration, leave the grid, or erase another feature.
        let step=|v:f32|if v.abs()>0.48 {v.signum() as i8}else{0};
        let (dx,dy)=(step(gaze.x),step(gaze.y));
        let shift=[(dx,dy),(dx,0),(0,dy)].into_iter().find(|&(sx,sy)|{
            (sx,sy)!=(0,0) && eyes.iter().all(|&[l,t,r,b]| {
                (t..=b).all(|y|(l..=r).all(|x|{
                    let (a,b2)=((x as i8+sx) as usize,(y as i8+sy) as usize);
                    a<15 && b2<10 && (pattern[b2][a]==b'0' ||
                        (a>=l as usize && a<=r as usize && b2>=t as usize && b2<=b as usize && pattern[b2][a]==b'1'))
                }))
            })
        }).unwrap_or_default();
        Self {pattern,eyes,shift,gaze,
            lids:blink.map(|b| b+squeeze*(1.-b)), peek:if id==14 {peek}else{0.}}
    }

    fn pixel(&self, x:usize, y:usize, dark:bool)->Color32 {
        let cell=self.pattern[y][x];
        let white=if dark {Color32::from_gray(32)} else {Color32::WHITE};
        if cell > b'1' {
            let rgb = match cell {
                b'2'=>[255,219,98], b'3'=>[255,84,84], b'4'=>[141,218,247],
                b'5'=>[255,164,201], b'6'=>[99,230,139], _=>return Color32::TRANSPARENT,
            };
            let [r,g,b]=if dark {rgb.map(|v|(v as f32*0.50) as u8)}else{rgb};
            return Color32::from_rgb(r,g,b);
        }
        let (dx,dy)=self.shift;
        let old=(x as u8,y as u8);
        let x=(x as i8-dx) as usize;
        let y=(y as i8-dy) as usize;
        let lit=self.pattern.get(y).is_some_and(|row|row.get(x)==Some(&b'1'));
        for (i,&[left,top,right,bottom]) in self.eyes.iter().enumerate() {
            let (x,y)=(x as u8,y as u8);
            if x<left || x>right || y<top || y>bottom {continue;}
            let white=if self.shift==(0,0) && self.gaze.length_sq()>0.22 {
                let light=(if i==0 {self.gaze.x}else{-self.gaze.x}) + self.gaze.y*0.3;
                Color32::from_gray(if dark {(38.+light*6.) as u8}else{(239.-light*12.) as u8})
            }else{white};
            let mut on=lit;
            let lid=self.lids[i].clamp(0.,1.);
            let height=f32::from(bottom-top);
            if lid>0. {
                // Project the entire contour onto the remaining rows. Cropping
                // instead breaks the cap of an O-shaped eye during a blink.
                let seam=(f32::from(top)+height*0.60).round();
                let upper=(f32::from(top)+(seam-f32::from(top))*lid).round();
                let lower=(f32::from(bottom)-(f32::from(bottom)-seam)*lid*lid).round();
                on = (top..=bottom).any(|source| {
                    let target=(upper+f32::from(source-top)*(lower-upper)/height.max(1.)).round();
                    target==f32::from(y) && self.pattern[source as usize][x as usize]==b'1'
                });
                if lid>0.82 && f32::from(y)==seam {on=true;}
            }
            if self.peek>0.55 && y==top && x==right {on=true;}
            return if on {white} else {Color32::TRANSPARENT};
        }
        let was_eye=self.eyes.iter().any(|&[l,t,r,b]|(l..=r).contains(&old.0)&&(t..=b).contains(&old.1));
        if cell==b'1' && !was_eye {white} else {Color32::TRANSPARENT}
    }
}

impl MatrixPose {
    fn colors(&self,dark:bool)->transition::Frame {
        let pose=|id|{
            let (glance,lids)=self.time.map_or((Vec2::ZERO,[0.;2]),|t|transition::idle(id,t));
            let gaze=if self.gaze.length_sq()<0.16 {self.gaze+glance}else{self.gaze};
            CellPose::new(id,gaze,[self.blink[0].max(lids[0]),self.blink[1].max(lids[1])],self.press,self.peek)
        };
        let t=self.mix.clamp(0.,1.);
        if self.from==self.to || t==0. || t==1. {
            let id=if t==0. {self.from}else{self.to};
            let p=pose(id);
            let lights=Lights::new(id,self.time);
            let mut frame = std::array::from_fn(|i| lights.pixel(&p,i%15,i/15,dark));
            if let Some(time) = self.time {
                motion::accessories(&mut frame, id, time, dark);
            }
            return frame;
        }
        transition::frame(&pose(self.from),&Lights::new(self.from,self.time),
            &pose(self.to),&Lights::new(self.to,self.time),t,dark)
    }
    pub(crate) fn dots(&self, bounds:Rect, unit:f32, ppp:f32, dark:bool, mut emit:impl FnMut(Rect,Color32)) {
        // Work in physical pixels. Round the grid origin once, never individual cells.
        let Some(grid) = DotGrid::fit(bounds, unit, ppp) else {return};
        let frame=self.colors(dark);
        for row in 0..10 {
            for col in 0..15 {
                let color=frame[row*15+col];
                if color.a()==0 {continue;}
                let dot = grid.cell(col, row);
                if dot.is_positive(){emit(dot,color);}

            }
        }
    }
}

struct DotGrid {
    origin: Pos2,
    pitch: f32,
    side: f32,
    ppp: f32,
}

impl DotGrid {
    fn fit(bounds: Rect, unit: f32, ppp: f32) -> Option<Self> {
        let min = (bounds.min * ppp).ceil();
        let max = (bounds.max * ppp).floor();
        let space = max - min;
        let target = (3.75 * unit * ppp).round().max(1.);
        // Use the same lattice for resident, notice and preview faces. A 0.7 px
        // optical gap keeps small LEDs distinct without wasting a full column.
        let available=((space.x + 0.7)/15.).min((space.y + 0.7)/10.);
        let pitch=target.min(if available < 3. && space.x>=40. && space.y>=26. { available } else { available.floor() });
        if pitch < 1. {return None;}
        let side = (pitch - 0.7).max(1.);
        let extent = vec2(14., 9.) * pitch + Vec2::splat(side);
        let origin = min + (space - extent) * 0.5;
        let origin=if pitch.fract()==0. {
            ((origin+Vec2::splat(0.15)).round()-Vec2::splat(0.15)).clamp(min,max-extent)
        } else { origin };
        Some(Self {origin, pitch, side, ppp})
    }
    // The payroll capsule has less than two physical pixels per cell at 100%.
    // Retain fractional pitch and integrate coverage, with a smaller optical gap.
    fn compact(bounds: Rect, ppp: f32) -> Self {
        let pitch = (bounds.width() / 15.).min(bounds.height() / 10.) * ppp;
        let side = pitch - (pitch * 0.12).min(0.55);
        let extent = vec2(14., 9.) * pitch + Vec2::splat(side);
        Self { origin: bounds.center() * ppp - extent * 0.5, pitch, side, ppp }
    }

    fn cell(&self, col: usize, row: usize) -> Rect {
        let at = self.origin + vec2(col as f32, row as f32) * self.pitch;
        Rect::from_min_size(at / self.ppp, Vec2::splat(self.side / self.ppp))
    }
}

/// Shared by resident, status, music and message capsules.
pub(crate) fn capsule_rect(c: &Card<'_>, cx: f32) -> Rect {
    c.rect(cx - 21., 1.5, 42., 27.)
}

#[derive(Clone, Copy)]
pub(crate) enum FaceStyle { Robot, Eyes { dark: bool }, Progress }

// Pixel coverage is computed in physical space. A plain mesh would snap a
// fractional pitch differently for every LED and merge adjacent rows.
fn paint_led(mesh: &mut Mesh, rect: Rect, color: Color32, scale: f32) {
    let axis = |lo:f32,hi:f32| {
        let (a,b) = (lo*scale, hi*scale);
        let (i,j) = (a.ceil(),b.floor());
        if i>j {return [(j,j+1.,b-a),(0.,0.,0.),(0.,0.,0.)];}
        [(i-1.,i,i-a),(i,j,1.),(j,j+1.,b-j)]
    };
    let columns=axis(rect.left(),rect.right());
    for (t,b,y) in axis(rect.top(),rect.bottom()) {
        if b<=t || y<0.005 { continue; }
        for (l,r,x) in columns {
            if r<=l || x<0.005 { continue; }
            let pixel=Rect::from_min_max(Pos2::new(l,t)/scale,Pos2::new(r,b)/scale);
            mesh.add_colored_rect(pixel,color.gamma_multiply(x*y));
        }
    }
}

fn draw(painter: &Painter, rect: Rect, from: usize, to: usize, mix: f32, style: FaceStyle, gesture: Gesture) {
    if !rect.is_positive() || !painter.clip_rect().intersects(rect) { return; }
    let u = match style {
        FaceStyle::Robot => (rect.width()/94.).min(rect.height()/48.),
        FaceStyle::Eyes { .. } | FaceStyle::Progress => (rect.width()/57.).min(rect.height()/27.),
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
    let blend = mix.clamp(0.,1.);
    let dark = matches!(style, FaceStyle::Eyes { dark:true });
    let pose = MatrixPose { from, to, mix: blend, blink: [gesture.blink, gesture.other_blink.unwrap_or(gesture.blink)], press, peek: gesture.peek, gaze: gesture.look, time:gesture.time };
    let mut mesh = Mesh::default();
    let bounds=if matches!(style,FaceStyle::Robot) {Rect::from_center_size(center,vec2(61.,28.)*u)}else{rect};
    if matches!(style, FaceStyle::Progress) {
        let ppp=painter.ctx().pixels_per_point();
        let grid = DotGrid::compact(bounds, ppp);
        for (i, color) in pose.colors(true).into_iter().enumerate() {
            if color.a() > 0 {
                paint_led(&mut mesh, grid.cell(i % 15, i / 15), color, ppp);
            }
        }
    } else {
        let scale=painter.ctx().pixels_per_point();
        pose.dots(bounds,u,scale,dark,|rect,color| paint_led(&mut mesh,rect,color,scale));
    }
    painter.add(Shape::mesh(mesh));
}

pub(crate) fn preview(painter: &Painter, rect: Rect, face: usize, entry: Option<(usize,f32)>, pointer: Option<Pos2>) {
    let ctx=painter.ctx();
    if !painter.clip_rect().intersects(rect){return;}
    let animated=crate::bar_layout::animations_enabled() && ctx.style().animation_time>0.;
    let time=ctx.input(|i| i.time);
    // Eight phase groups keep gallery wakeups bounded even with all tiles in view.
    let phase=time+(face%8) as f64*0.42;
    let lids=blink_clock(phase,face==14);
    let other=blink_clock(phase-0.026,face==14);
    let idle=if animated {idle_glance(phase)} else {Vec2::ZERO};
    let look=pointer.map_or(idle,|p|crate::dabai_gestures::GazeWatch::at(rect,p).direction);
    if animated {ctx.request_repaint_after(lids.next.min(other.next).min(glance_wake(phase)).min(motion::wake(face,time)));}
    let (from,mix)=entry.unwrap_or((face,1.));
    draw(painter,rect,from,face,mix,FaceStyle::Robot,Gesture {
        look,time:animated.then_some(time), blink:if animated {if face==14 {0.} else {lids.amount}} else {0.},
        other_blink:Some(if animated && face!=14 {other.amount} else {0.}),
        peek:if animated && face==14 {lids.amount}else{0.},..Default::default()
    });
}

fn idle_glance(time:f64)->Vec2 {
    let cycle=(time.max(0.)/3.6).floor() as u64;
    let phase=(time.max(0.)%3.6) as f32;
    let ease=smoothstep(0.,0.55,phase);
    let offset=|key|vec2((hash01(key)-0.5)*1.55,(hash01(key+71)-0.5)*0.8);
    let old=offset(cycle.saturating_sub(1));
    old+(offset(cycle)-old)*ease
}

fn glance_wake(time:f64)->Duration {
    let phase=time.rem_euclid(3.6);
    Duration::from_secs_f64(if phase<0.55 {1./25.}else{3.6-phase})
}

// Keep the headset, note and grid anchored. Only the eyes perform a short cue.
// The live player uses visible playback time, so a pause cannot queue gestures.
fn listening_gesture(mut g: Gesture, cue: crate::pet::MusicEyes) -> Gesture {
    use crate::pet_expressions::Expression::*;
    g.time = None;
    let amount = cue.strength();
    if amount == 0. { return g; }
    match cue.expression {
        Wink | Giggle => g.blink = g.blink.max(amount),
        ShyPeek | Smug => g.other_blink = Some(g.other_blink.unwrap_or(0.).max(amount)),
        Scan | Peek | SideGlance | Search => {
            if g.look.length_sq() < 0.01 {
                let side = if matches!(cue.expression, Scan | SideGlance) { -1. } else { 1. };
                g.look = vec2(side * 0.85 * amount, 0.);
            }
        }
        Delighted | Heart | Praised | Blush => g.time = Some(f64::from(cue.elapsed)),
    }
    g
}

fn scheduled_lids(c: &Card<'_>, time: f64, napping: bool, music: bool) -> Gesture {
    if !c.live || c.face_pointer.is_some_and(|frame| !frame.face_visible) {
        return Gesture::default();
    }
    let lids = lid_clock(time, napping, music);
    let other=lid_clock(time-0.026,napping,music);
    let wake=lids.next.min(other.next);
    if let Some(frame) = c.face_pointer {
        frame.blinking.set(frame.blinking.get() || lids.active || other.active);
        frame.next_blink.set(frame.next_blink.get().min(wake));
    } else {
        c.ui.ctx().request_repaint_after(wake);
    }
    if napping { Gesture { peek: lids.amount, ..Default::default() } }
    else { Gesture { blink: lids.amount, other_blink:Some(other.amount), ..Default::default() } }
}

/// Draw the same fixed-cell portrait in the compact progress indicator.
pub(crate) fn on_progress(c: &Card<'_>, rect: Rect, from: usize, to: usize, mix: f32, time: f64, gaze: Vec2) {
    if !c.painter.clip_rect().intersects(rect) || c.painter.opacity() <= 0.001 { return; }
    in_rect(c, rect, from, to, mix, time, FaceStyle::Progress, gaze, 0., None);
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
        let phase=t+(face%8) as f64*0.42;
        let look=if face!=13 && look.length_sq()<0.01 {
            if c.live && c.face_pointer.is_none_or(|frame|frame.face_visible) {
                c.ui.ctx().request_repaint_after(glance_wake(phase));
            }
            idle_glance(phase)
        } else {look};
        let lids = scheduled_lids(c, phase, face == 14 && (mix >= 1. || from == face), face == 13);
        let cue = listening.filter(|_| face == 13 && mix >= 1.);
        if c.live && c.face_pointer.is_none_or(|f|f.face_visible) {
            let after = match cue {
                Some(m) if m.elapsed < 0. => Duration::from_secs_f32(-m.elapsed),
                Some(m) if m.elapsed < 1.04 => Duration::from_millis(50),
                Some(_) => Duration::MAX,
                None => motion::wake(face,t),
            };
            if let Some(frame)=c.face_pointer{frame.next_blink.set(frame.next_blink.get().min(after));}
            else if after!=Duration::MAX {c.ui.ctx().request_repaint_after(after);}
        }
        let g = Gesture { look, press: press.clamp(-0.15, 1.), time:Some(t), ..lids };
        match cue { Some(m) => listening_gesture(g, m), None => g }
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
    in_rect(c, capsule_rect(c, cx), face, face, 1., t, FaceStyle::Eyes { dark: dark_ink }, Vec2::ZERO, 0., None);
}

#[cfg(test)]
mod tests;
