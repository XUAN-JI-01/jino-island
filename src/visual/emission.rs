//! Interaction feedback. Sample controls in their own coordinates; no window
//! boundary, pointer position, or open/close state is a particle source.
use super::*;
use crate::paint::Card;
use egui::{Context, Id, Ui};

fn key(ctx: &Context) -> Id {
    Id::new(("interaction-particles", ctx.viewport_id()))
}

pub(crate) fn configure(ctx: &Context, enabled: bool) {
    let id = key(ctx);
    ctx.data_mut(|d| d.insert_temp(id, enabled));
}

fn enabled(ctx: &Context) -> bool {
    let id = key(ctx);
    ctx.data(|d| d.get_temp::<bool>(id).unwrap_or(false))
}

fn repaint(ctx: &Context) {
    ctx.request_repaint();
    if ctx.viewport_id() != egui::ViewportId::ROOT {
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

fn noise(i: u32) -> f32 {
    let n = i.wrapping_mul(747796405).wrapping_add(2891336453);
    let s = ((n >> ((n >> 28) + 4)) ^ n).wrapping_mul(277803737);
    ((s >> 22) ^ s) as f32 / u32::MAX as f32
}

// A whole frame is submitted as one mesh. The elliptical falloff, soft
// shoulders and occasional diffraction spikes don't require texture uploads.
#[derive(Default)]
struct Light(egui::Mesh);

impl Light {
    fn soft(&mut self, center: Pos2, axis: egui::Vec2, cross: egui::Vec2, ink: Color32, alpha:f32) {
        if alpha<0.012 {return;}
        let base=self.0.vertices.len() as u32;
        self.0.colored_vertex(center,crate::paint::alpha(ink,alpha.min(1.)));
        for (i,d) in [axis,(axis+cross)*0.7071,cross,(cross-axis)*0.7071,-axis,
            -(axis+cross)*0.7071,-cross,(axis-cross)*0.7071].into_iter().enumerate() {
            self.0.colored_vertex(center+d,Color32::TRANSPARENT);
            let i=i as u32;
            self.0.add_triangle(base,base+1+i,base+1+(i+1)%8);
        }
    }

    fn spark(&mut self, center:Pos2, tangent:egui::Vec2, r:f32, stretch:f32, ink:Color32, alpha:f32, hot:bool){
        if alpha<0.028 || r<0.13 {return;}
        let a=tangent*r;
        let b=vec2(-a.y,a.x);
        if hot {
            self.soft(center,a*4.6,b*4.6,ink,alpha*0.27);
            self.soft(center,a*4.3,b*0.50,ink,alpha*0.85);
            self.soft(center,a*0.48,b*3.2,ink,alpha*0.80);
        }
        self.soft(center,a*stretch,b,ink,alpha);
    }

    fn submit(self, p:&Painter){
        if self.0.vertices.is_empty(){return;}
        #[cfg(test)]
        {
            let id=key(p.ctx()).with("painted");
            p.ctx().data_mut(|d| *d.get_temp_mut_or_default::<u64>(id)+=1);
        }
        p.add(egui::Shape::mesh(self.0));
    }
}

fn ease(v:f32)->f32{
    let v=v.clamp(0.,1.);
    v*v*(3.-2.*v)
}

fn pearl(n:u32,white:bool)->Color32{
    if white{
        [Color32::from_rgb(50,116,206),Color32::from_rgb(85,119,199),Color32::from_rgb(41,158,195)][(n%3) as usize]
    }else{
        [Color32::from_rgb(160,225,255),Color32::from_rgb(205,199,255),
         Color32::from_rgb(222,246,255),Color32::from_rgb(252,254,255)][(n%4) as usize]
    }
}
const LIFE: f64 = 0.42;

#[derive(Clone, Copy, Default)]
struct Pulse {
    start: f64,
    level: f32,
    direction: f32,
    speed:f32,
    salt: u32,
}

#[derive(Clone, Copy, Default)]
struct Trail {
    last: Option<(u64, f32)>,
    pulses: [Option<Pulse>; 5],
    sequence: u32,
    last_event:f64,
    started:f64,
    velocity:f32,
}

impl Trail {
    fn observe(&mut self, frame: u64, now: f64, value: f32, initial_event: bool) {
        let previous = self.last.replace((frame, value));
        let prior = previous.filter(|(f, _)| frame.saturating_sub(*f) <= 1);
        if prior.is_none() { self.pulses.fill(None); self.velocity=0.; }
        for sample in &mut self.pulses {
            if sample.is_some_and(|s| !(0.0..LIFE).contains(&(now - s.start))) {
                *sample = None;
            }
        }
        let direction = match prior {
            Some((_, old)) if old != value => (value - old).signum(),
            None if initial_event => 1.,
            _ => return,
        };
        let speed=prior.map_or(0.52,|(_,old)| {
            let dt=(now-self.last_event).clamp(1./240.,0.08) as f32;
            ((value-old).abs()/dt/2.65).min(1.)
        });
        if self.pulses[0].is_none() {self.started=now; self.velocity=0.;}
        let dt=(now-self.last_event).clamp(0.,0.08) as f32;
        self.velocity+=(speed*direction-self.velocity)*(1.-(-dt*16.).exp());
        self.last_event=now;
        // Merge fast updates, with a bounded trail even at 240 Hz.
        if let Some(head) = self.pulses[0].as_mut() {
            if now - head.start < 0.038 {
                head.level = value;
                head.direction = direction;
                head.speed=head.speed*0.4+speed*0.6;
                return;
            }
        }
        self.sequence = self.sequence.wrapping_add(1);
        self.pulses.rotate_right(1);
        self.pulses[0] = Some(Pulse {
            start: now, level: value, direction, speed, salt: self.sequence.wrapping_mul(103),
        });
    }
}

#[derive(Clone, Copy)]
enum Path {
    Bar { vertical: bool },
    Ring { compact: bool },
}

fn draw(p: &Painter, id: Id, bounds: Rect, path: Path, value: f32, edge: f32, event: bool) {
    let ctx = p.ctx();
    let frame = ctx.cumulative_pass_nr();
    let now = ctx.input(|i| i.time);
    let id = key(ctx).with(id);
    if !enabled(ctx) || !value.is_finite() || !bounds.is_positive() {
        ctx.data_mut(|d| d.remove::<Trail>(id));
        return;
    }
    let trail = ctx.data_mut(|d| {
        let state = d.get_temp_mut_or_default::<Trail>(id);
        state.observe(frame, now, value, event);
        *state
    });
    if trail.pulses[0].is_none() { return; }
    repaint(ctx);
    let radius = bounds.width().min(bounds.height()) * 0.5;
    let core = Rect::from_center_size(bounds.center(), (bounds.size() - egui::Vec2::splat(2. * radius)).max(egui::Vec2::ZERO));
    let p = p.with_clip_rect(bounds.intersect(p.clip_rect()));
    let mut light=Light::default();
    let limit=|v:Pos2| radius-v.distance(core.clamp(v));
    let mut border=|at:Pos2,side:egui::Vec2,up:egui::Vec2,span:f32,unit:f32,amount:f32|{
        // Narrow specular rim and a second, much softer lobe on the unfilled
        // side. Taper in the rounded ends without crossing the track.
        for i in 0..31 {
            let x=(i as f32-15.)/15.;
            let a=(1.-x*x)*amount;
            let c=at+side*(x*span*0.92);
            let cap=limit(c);
            if cap<=0. {continue;}
            let w=side*(span*0.123).min(cap);
            light.soft(c+up*cap.min(1.5*unit)*0.45,w,up*cap.min(12.*unit)*0.84,Color32::from_rgb(115,186,255),a*0.33);
            light.soft(c,w,up*cap.min(2.3*unit),Color32::from_rgb(242,253,255),a*0.85);
        }
    };
    if let Path::Bar{vertical}=path {
        let (up,side,len) = if vertical {(vec2(0.,-1.),vec2(1.,0.),bounds.height())}
            else {(vec2(1.,0.),vec2(0.,1.),bounds.width())};
        let u=radius/10.;
        let front=bounds.center()+up*((edge-0.5)*len);
        let head=trail.pulses[0].unwrap();
        let t=(now-head.start) as f32;
        let gain=(0.6+0.4*head.speed)*(1.-ease((t-0.045)/0.26));
        border(front,side,up,radius,u,gain*0.56);
    }
    let count=match path{
        Path::Ring{..}=>12,Path::Bar{..}=>17
    };
    for (index,s) in trail.pulses.iter().enumerate(){
        let Some(s)=s else{continue};
        let elapsed=(now-s.start) as f32;
        for i in 0..count {
            let n=s.salt.wrapping_add(i*17)&0x7fff_ffff;
            let seed=noise(n+2);
            let hot=seed>0.985;
            let life=0.17+0.19*noise(n+3);
            let t=(elapsed-0.044*noise(n+1))/life;
            if !(0.0..1.).contains(&t){continue;}
            let q=1.-(1.-t).powi(3);
            let gleam=(std::f32::consts::PI*(t*1.45+noise(n+9))).sin().powi(2);
            let fade=ease(t/0.14)*(1.-ease((t-0.28)/0.72));
            let alpha=fade*(0.52+0.48*gleam)*(0.65+seed*0.65)/(1.+index as f32*0.24);
            let phase=noise(n+4)*std::f32::consts::TAU;
            let a=2.*noise(n+5)-1.;
            let fast=0.48+s.speed*0.75;
            let lift=(0.08+noise(n+6).powi(2)*0.97)*fast;
            let direction=if noise(n+7)<0.23 {-s.direction}else{s.direction};
            let base=if index==0 {edge}else{edge+(s.level-edge)*0.46};
            let (pos,axis,unit,white)=match path {
                Path::Ring{compact}=>{
                    let origin=if compact{-90.+360.*base}else{122.+296.*base};
                    let theta=(origin+direction*lift*q*46.).to_radians();
                    let u=radius/19.;
                    let r=(13.2+a*(1.3+q*3.)+(phase+4.*t).sin()*q)*u;
                    (bounds.center()+vec2(theta.cos(),theta.sin())*r,vec2(-theta.sin(),theta.cos()),u,false)
                }
                Path::Bar{vertical}=>{
                    let (up,side,len)=if vertical{(vec2(0.,-1.),vec2(1.,0.),bounds.height())}
                        else{(vec2(1.,0.),vec2(0.,1.),bounds.width())};
                    let u=radius/10.;
                    let way=12.;
                    // Each strand curls off the moving wave in the same flow field.
                    let twist=phase+3.8*t+a*1.2;
                    let span=0.38+q*0.42;
                    let across=(a*span+0.20*q*twist.sin())*radius;
                    let dist=direction*(q*way*lift+1.+1.7*twist.cos()*q)*u;
                    let next=(base*len+dist).abs();
                    let along=len-(len-next).abs();
                    let point=bounds.center()+up*(along-len*0.5)+side*across;
                    let axis=(up+side*(0.52*twist.cos()*q)).normalized();
                    (point,axis,u,false)
                }
            };
            let size=unit*(0.62+0.58*seed.powi(2))*(1.-0.38*t);
            let streak=1.+(1.-q)*lift*1.64;
            let r=size.min(limit(pos)/if hot{4.6}else{streak});
            let ink=if hot && !white{Color32::WHITE}else{pearl(n,white)};
            light.spark(pos,axis,r,streak,ink,alpha*if white{0.68}else{1.},hot);
        }
    }
    light.submit(&p);
}

// The UI blends premultiplied sRGBA bytes. Keep RGB <= alpha, even
// over saturated wallpaper. Linear-light white conversion blows out the tint.
pub(crate) fn level_white(a:u8)->Color32{
    Color32::from_rgba_premultiplied(a,a,a,a)
}

// Split both strips at the exact level for a stable seam.
fn liquid(light:&mut Light,bounds:Rect,vertical:bool,fraction:f32,gain:f32) {
    let radius=bounds.width().min(bounds.height())*0.5;
    let length=bounds.width().max(bounds.height());
    let (up,side)=if vertical{(vec2(0.,-1.),vec2(1.,0.))}else{(vec2(1.,0.),vec2(0.,1.))};
    let origin=bounds.center()-up*length*0.5;
    let level=length*fraction;
    for (from,to,filled) in [(0.,level,true),(level,length,false)] {
        if to-from<0.01{continue;}
        let mut last:Option<u32>=None;
        for i in 0..=64 {
            let s=i as f32/64.;
            let t=0.5-0.5*(s*std::f32::consts::PI).cos();
            let y=from+(to-from)*t;
            let d=(y-level).abs()/radius;
            let cap=(radius-y.min(length-y)).max(0.);
            let width=(radius*radius-cap*cap).max(0.).sqrt();
            let first=light.0.vertices.len() as u32;
            for (j,x) in [-1.,-0.94,-0.6,0.,0.6,0.94,1.].into_iter().enumerate(){
                let p=origin+up*y+side*(width*x);
                let center=1.-x*x;
                let color=if filled{
                    // Pearl white at the surface, transitioning to smoked
                    // glass under it. A luminance floor protects the dark ink.
                    let f=(1.-(-d*1.13).exp())*(0.96-0.08*center);
                    level_white((255.-f*139.) as u8)
                }else{
                    let h=(-d*0.86).exp()*(0.73+0.27*center);
                    let v=if vertical{h}else{h*0.67};
                    level_white((20.+86.*v) as u8)
                };
                let a=if j==0 || j==6 {gain*0.70}else{gain};
                light.0.colored_vertex(p,crate::paint::alpha(color,a));
                if let Some(prev)=last {
                    if j>0 {
                        let (a,b)=(prev+j as u32,first+j as u32);
                        light.0.add_triangle(a-1,a,b-1);
                        light.0.add_triangle(b-1,a,b);
                    }
                }
            }
            last=Some(first);
        }
    }
}

// Particles have stable identities through reversals. They float on both
// sides of the front and lag behind the control as its speed increases.
fn suspend(p:&Painter,bounds:Rect,vertical:bool,trail:&Trail,level:f32,now:f64,gain:f32){
    let age=(now-trail.last_event) as f32;
    let elapsed=(now-trail.started) as f32;

    if gain<=0.{return;}
    let radius=bounds.width().min(bounds.height())*0.5;
    let length=bounds.width().max(bounds.height());
    let unit=radius/if vertical{19.}else{7.};
    let center=bounds.center();
    let (up,side)=if vertical{(vec2(0.,-1.),vec2(1.,0.))}else{(vec2(1.,0.),vec2(0.,1.))};
    let mut light=Light::default();
    liquid(&mut light,bounds,vertical,level,gain);
    let count=if vertical {84} else {29};
    let base=level*length;
    let velocity=trail.velocity*(-age*6.5).exp();
    for i in 0..count{
        let n:u32=i*23+191;
        let period=0.64+noise(n)*0.56;
        let cycle=elapsed/period+noise(n+1);
        let t=cycle.fract();
        let k=n.wrapping_add((cycle.floor() as u32).wrapping_mul(4567)) & 0x7fff_ffff;
        let phase=noise(k+2)*std::f32::consts::TAU;
        let size=noise(k+3);
        let span=if vertical{0.62}else{0.51};
        let drift=(phase+t*4.2).sin();
        let x=(noise(k+4)*1.77-0.885+drift*0.101)*radius;
        let r=(noise(k+5)*2.-1.)*span;
        let wake=velocity*(0.06+noise(k+6)*0.22);
        let offset=(r*r.abs()+(t-0.46)*0.28+0.04*drift-wake)*length;
        let mut y=base+offset;
        if y<0.{y=-y;}
        if y>length {y=length*2.-y;}
        let gap=(y-base).abs()/radius;
        let edge=(radius-y.min(length-y)).max(0.);
        let inset=radius-(x*x+edge*edge).sqrt();
        let point=center+side*x+up*(y-length*0.5);
        let fade=ease(t*5.)*ease((1.-t)*4.)*ease(inset/unit);
        // Protect both end labels on tall bars and the central readout
        // on short bars. The exclusion zones scale with the track.
        let fade=fade*if vertical{
            let d=(y.min(length-y)-radius).abs();
            0.10+0.90*ease((d/radius-0.26)/0.25)
        }else{ease(((y-length*0.5).abs()/unit-10.)*0.42)};
        let intensity=0.56+0.44*(phase+8.*t).sin().powi(2);
        let a=gain*fade*intensity*(0.62+0.47*size);
        let tint=if y<base && gap<0.32{Color32::from_gray(188)}else{Color32::WHITE};
        let r=((0.56+0.69*size*size)*unit).min(inset);
        if r>0. && a>0.02{
            if size>0.75 && inset>r*2.6 {light.soft(point,up*r*2.6,side*r*2.6,tint,a*0.20);}
            light.soft(point,up*r*(1.+0.2*velocity.abs()),side*r,tint,a);
        }
    }
    light.submit(p);
    let w=unit*0.56;
    p.rect_stroke(bounds,radius,egui::Stroke::new(w,crate::paint::alpha(Color32::WHITE,gain*0.68)),StrokeKind::Inside);
}

/// Home and control centre. Initial paint and passive hover set no impulse.
pub(crate) struct SliderState{
    trail:Trail,
    now:f64,
    pub(crate) gain:f32,
}
impl SliderState{
    pub(crate) fn paint(self,c:&Card,bounds:Rect,vertical:bool,fraction:f32){
        if bounds.is_positive(){
            suspend(&c.painter,bounds,vertical,&self.trail,fraction,self.now,self.gain);
        }
    }
}

pub(crate) fn slider_state(c:&Card,id:Id,fraction:f32)->Option<SliderState>{
    if !c.live {return None;}
    let ctx=c.ui.ctx();
    let memory=key(ctx).with(id);
    if !enabled(ctx) || !fraction.is_finite(){
        ctx.data_mut(|d|d.remove::<Trail>(memory));
        return None;
    }
    let now=ctx.input(|i|i.time);
    let frame=ctx.cumulative_pass_nr();
    let dragging=ctx.read_response(id).is_some_and(|r|r.dragged());
    let trail=ctx.data_mut(|d|{
        let state=d.get_temp_mut_or_default::<Trail>(memory);
        let last=state.last;
        state.observe(frame,now,fraction,false);
        if dragging && state.pulses[0].is_some() && last.is_some_and(|(_,n)|n==fraction) {
            state.velocity*=(-((now-state.last_event) as f32)*16.).exp();
            state.last_event=now;
            state.pulses[0].as_mut().unwrap().start=now;
        }
        *state
    });
    if trail.pulses[0].is_some() && now-trail.last_event<LIFE{
        repaint(ctx);
        let elapsed=(now-trail.started) as f32;
        let age=(now-trail.last_event) as f32;
        let gain=ease((elapsed+0.016)/0.095)*(1.-ease((age-0.065)/0.355));
        return Some(SliderState{trail,now,gain});
    }
    None
}

pub(crate) fn narrow(c: &Card, id: Id, bounds: Rect, vertical: bool, value: f32, edge: f32, event: bool) {
    if c.live {
        draw(&c.painter, id, bounds, Path::Bar { vertical }, value, edge, event);
    }
}

pub(crate) fn ring(ui: &Ui, center: Pos2, scale: f32, sun: bool, value: f32, edge: f32, event: bool) {
    draw(ui.painter(), ui.id().with(("level-ring", sun)),
        Rect::from_center_size(center, egui::Vec2::splat(38. * scale)), Path::Ring { compact: false }, value, edge, event);
}

pub(crate) fn volume_badge(c: &Card, center: Pos2, value: f32, fresh: bool) {
    if c.live {
        draw(&c.painter, Id::new("volume-badge"), Rect::from_center_size(center, egui::Vec2::splat(38. * c.s * 8.8 / 13.2)),
            Path::Ring { compact: true }, value, value, fresh);
    }
}

// Sample only on an explicit clear. Keep neither text, font coordinates,
// bitmap, nor references to the message/agent after this frame.
#[derive(Clone,Copy)]
struct Grain { local: Pos2, ink:Color32, opacity:f32 }

#[derive(Clone)]
struct Fragments {
    frame:u64,
    clip:Rect,
    grains:std::sync::Arc<[Grain]>,
    start:f64,
}

pub(crate) const CLEAR_TIME:f64=0.58;
const LIMIT:usize=2100;

pub(crate) fn start_clear(ui:&Ui, marker:usize, area:Rect)->bool {
    let ctx=ui.ctx();
    if !ui.is_enabled() || !enabled(ctx){return false;}
    let origin=ui.max_rect().min.to_vec2();
    let clip=area.intersect(ui.clip_rect());
    if !clip.is_positive(){return false;}
    let shapes=ctx.graphics(|g|g.get(ui.layer_id()).map(|s|
        s.all_entries().skip(marker).filter(|it|it.clip_rect.intersects(clip)).cloned().collect::<Vec<_>>()
    ).unwrap_or_default());
    let atlas=ctx.fonts(|f| f.texture_atlas());
    let atlas=atlas.lock();
    let font=atlas.image();
    let mut grains=Vec::new();
    let mut serial=0u32;
    let mut add=|pos:Pos2,ink:Color32,opacity:f32|{
        if !clip.contains(pos) || opacity<0.12{return;}
        let grain=Grain{local:pos-origin,ink,opacity};
        serial+=1;
        // Reservoir sampling gives the last visible line equal density.
        if grains.len()<LIMIT {grains.push(grain);}
        else {
            let i=(noise(serial)*serial as f32) as usize;
            if i<LIMIT {grains[i]=grain;}
        }
    };
    for shape in shapes {
        let bounds=shape.clip_rect.intersect(clip);
        match &shape.shape {
            egui::Shape::Text(txt)=>{
                for row in &txt.galley.rows {
                    for glyph in &row.glyphs {
                        let uv=glyph.uv_rect;
                        if uv.is_nothing(){continue;}
                        let top=txt.pos+glyph.pos.to_vec2()+uv.offset;
                        let rect=Rect::from_min_size(top,uv.size);
                        if !rect.intersects(bounds){continue;}
                        let w=uv.max[0].saturating_sub(uv.min[0]) as usize;
                        let h=uv.max[1].saturating_sub(uv.min[1]) as usize;
                        let stride=((w as f32 / uv.size.x.max(1.))*1.18).round().max(1.) as usize;
                        for y in (0..h).step_by(stride) {
                            for x in (0..w).step_by(stride) {
                                let u=uv.min[0] as usize+x;
                                let v=uv.min[1] as usize+y;
                                if u>=font.size[0] || v>=font.size[1]{continue;}
                                let alpha=font.pixels[v*font.size[0]+u];
                                let point=rect.lerp_inside(vec2((x as f32+0.5)/w as f32,(y as f32+0.5)/h as f32));
                                if bounds.contains(point){add(point,txt.override_text_color.unwrap_or(txt.fallback_color),alpha);}
                            }
                        }
                    }
                }
            }
            egui::Shape::Mesh(_) | egui::Shape::Circle(_) | egui::Shape::Path(_) | egui::Shape::Ellipse(_) | egui::Shape::Rect(_)=>{
                let r=shape.shape.visual_bounding_rect();
                if !r.intersects(bounds) || r.height()<3. || r.width()<3. || r.width()>44. || r.height()>36.{continue;}
                if matches!(&shape.shape,egui::Shape::Mesh(_)|egui::Shape::Rect(_)) {
                    // Break up the mark on a staggered grid, avoiding a
                    // hollow ring when the icon comes from a GPU texture.
                    let size=r.size()*0.5;
                    let corner=(size.x.min(size.y)*0.66).max(1.);
                    for i in 0..(r.area()*0.39).min(208.) as u32{
                        let point=r.lerp_inside(vec2(noise(i*2),noise(i*2+1)));
                        let d=((point-r.center()).abs()-size+egui::Vec2::splat(corner)).max(egui::Vec2::ZERO);
                        if d.length()<corner && bounds.contains(point){add(point,pearl(i,false),0.54);}
                    }
                    continue;
                }
                let ink=match &shape.shape {
                    egui::Shape::Circle(s)=>s.fill,
                    egui::Shape::Path(s)=>s.fill,
                    _=>Color32::from_rgb(175,221,255),
                };
                // Vector marks retain their actual outline. For texture icons
                // trace the footprint without ever reading private bitmaps.
                let mut trace=|a:Pos2,b:Pos2|{
                    let steps=(a.distance(b)/1.35).ceil().clamp(1.,38.) as usize;
                    for j in 0..steps {
                        let p=a.lerp(b,j as f32/steps as f32);
                        if bounds.contains(p){add(p,ink,0.80);}
                    }
                };
                if let egui::Shape::Path(s)=&shape.shape{
                    for pair in s.points.windows(2){trace(pair[0],pair[1]);}
                }else{
                    let at=|i:f32|{
                        let a=i*std::f32::consts::TAU/32.;
                        r.center()+vec2(a.cos()*r.width(),a.sin()*r.height())*0.46
                    };
                    for i in 0..32{trace(at(i as f32),at(i as f32+1.));}
                }
            }
            _=>{}
        }
    }
    drop(atlas);
    if grains.is_empty(){return false;}
    let memory=Fragments{frame:ctx.cumulative_pass_nr(),clip:clip.translate(-origin),
        grains:grains.into(),start:ctx.input(|i|i.time)};
    ctx.data_mut(|d|d.insert_temp(ui.id().with("list-fragments"),memory));
    repaint(ctx);
    true
}

pub(crate) fn clearing(ui:&Ui, occupied:bool)->bool {
    if !ui.is_enabled(){return false;}
    let ctx=ui.ctx();
    let id=ui.id().with("list-fragments");
    let frame=ctx.cumulative_pass_nr();
    let now=ctx.input(|i|i.time);
    let Some(mut burst)=ctx.data_mut(|d|{
        let old=d.get_temp::<Fragments>(id);
        d.remove::<Fragments>(id);
        old
    }) else{return false};
    let age=now-burst.start;
    if !enabled(ctx) || occupied || frame.saturating_sub(burst.frame)>1 || !(0.0..CLEAR_TIME).contains(&age){return false;}
    let origin=ui.max_rect().min.to_vec2();
    let clip=burst.clip.translate(origin).intersect(ui.clip_rect());
    let p=ui.painter().with_clip_rect(clip);
    let mut light=Light::default();
    for (j,grain) in burst.grains.iter().enumerate(){
        let n=j as u32*23;
        let base=grain.local+origin;
        let u=(base.x-clip.left())/clip.width().max(1.);
        let v=(base.y-clip.top())/clip.height().max(1.);
        // The front starts below the clear button, breaking the lines into
        // luminous fragments with a small delay between neighbouring rows.
        let delay=(1.-u)*0.108+v*0.055+noise(n)*0.040;
        let t=((age as f32-delay)/(0.245+noise(n+1)*0.128)).clamp(0.,1.);
        if t>=1.{continue;}
        let q=1.-(1.-t).powi(2);
        let whirl=(base.y*0.19+u*4.8-q*4.2).sin();
        let vx=14.+noise(n+2).powi(2)*61.;
        let vy=(noise(n+3)-0.65)*38.;
        let along=vec2(vx,vy+whirl*11.-t*17.);
        let pos=base+along*(q*(0.68+noise(n+4)*0.55));
        let hot=noise(n+6)>0.982 && t>0.04 && t<0.84;
        let soft=0.58+0.42*(noise(n+5)*6.28+t*6.4).sin().powi(2);
        let a=grain.opacity.sqrt()*(1.-ease((t-0.20)/0.8))*soft;
        let original=if grain.ink.a()<64{Color32::WHITE}else{grain.ink};
        let tint=if t<0.08{original}else if hot{Color32::WHITE}else{pearl(n/5,false)};
        let size=(1.1-0.62*t)*(0.69+0.57*noise(n+9));
        light.spark(pos,along.normalized(),size,1.+(1.-q)*0.78*ease(t*12.),tint,a,hot);
    }
    light.submit(&p);
    burst.frame=frame;
    ctx.data_mut(|d|d.insert_temp(id,burst));
    repaint(ctx);
    true
}

#[cfg(test)]
pub(crate) fn count(ctx: &Context) -> u64 {
    let id = key(ctx).with("painted");
    ctx.data(|d| d.get_temp::<u64>(id).unwrap_or_default())
}

#[test]
fn particles_end_on_idle_and_can_reverse() {
    let mut t = Trail::default();
    t.observe(1, 0., 0.4, false);
    t.observe(2, 0.1, 0.4, false);
    assert!(t.pulses[0].is_none());
    t.observe(3, 0.2, 0.6, false);
    assert_eq!(t.pulses[0].unwrap().direction, 1.);
    t.observe(4, 0.21, 0.3, false);
    assert_eq!(t.pulses[0].unwrap().direction, -1.);
    assert!(t.pulses[1].is_none());
    for f in 5..245 {
        t.observe(f, 0.22 + f as f64 / 240., f as f32 / 245., false);
    }
    assert_eq!(t.pulses.iter().flatten().count(), 5);
    t.observe(245, 2., 244. / 245., false);
    assert!(t.pulses.iter().all(Option::is_none));
    t.observe(260, 3., 0., false);
    assert!(t.pulses[0].is_none());
    t.observe(270, 4., 0.5, true);
    assert!(t.pulses[0].is_some());
}
