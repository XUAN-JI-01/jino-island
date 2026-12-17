//! A finite pair of rim emitters. Positions depend on elapsed time, never
//! on frame count or pointer coordinates. No particle list is allocated per tick.
use super::*;
const END: f64 = 0.49;

#[derive(Clone, Copy, Default)]
struct Burst {
    direction: bool,
    start: Option<f64>,
    previous: Option<f64>,
}
impl Burst {
    fn tick(&mut self, open: bool, now: f64) {
        if self.direction != open {
            self.previous = self.start.replace(now);
            self.direction = open;
        }
        for start in [&mut self.start, &mut self.previous] {
            if start.is_some_and(|t| now < t || now - t > END) {
                *start = None;
            }
        }
    }
}

fn seed(i: u32) -> f32 {
    let n = i.wrapping_mul(747796405).wrapping_add(2891336453);
    let s = ((n >> ((n >> 28) + 4)) ^ n).wrapping_mul(277803737);
    ((s >> 22) ^ s) as f32 / u32::MAX as f32
}

fn sample(b:Rect, radius:f32, i:u32, age:f32, open:bool) -> Option<(Pos2,f32,f32)> {
    let age = age - 0.082 * seed(i * 7);
    let life = 0.255 + 0.148 * seed(i * 7 + 1);
    if age<=0. || age>=life {return None;}
    let t=age/life;
    let envelope=(t*std::f32::consts::PI).sin().max(0.);
    let opacity=envelope*(0.54+0.44*seed(i*7+2));
    let r=radius.min(b.size().min_elem()*0.5);
    let side=if i%2==0{-1.}else{1.};
    let top=if i%4<2{-1.}else{1.};
    // A short tangential impulse disperses into the corners when opening.
    // Reverse motion brings the droplets back to the perimeter as they fade.
    let phase=if open{1.-(1.-t).powi(2)}else{(1.-t).powi(2)};
    let angle=0.09+seed(i*7+3)*0.86+phase*0.54;
    let normal=vec2(side*angle.cos(),top*angle.sin());
    let center=b.center()+vec2(side*(b.width()*0.5-r),top*(b.height()*0.5-r));
    let inset=(2.1+phase*(2.+seed(i*7+4)*6.)).min(r*0.7);
    let mut pt=center+normal*(r-inset);
    let run=phase*(5.+seed(i*7+5)*23.);
    // Move into the straight section without leaving its rounded boundary.
    if angle>0.98 {pt.x-=side*run.min((b.width()*0.5-r).max(0.));}
    else {pt.y-=top*run.min((b.height()*0.5-r).max(0.));}
    let size=(0.60+0.86*seed(i*7+6))*(0.48+0.52*envelope);
    Some((pt,size.min(inset*0.48),opacity))
}

pub(crate) fn transition_particles(p:&Painter,b:Rect,r:f32,open:bool,enabled:bool) {
    let ctx=p.ctx();
    let key=egui::Id::new(("surface-emission",ctx.viewport_id(),p.layer_id()));
    let now=ctx.input(|input|input.time);
    let state=ctx.data_mut(|data|{
        let burst=data.get_temp_mut_or_insert_with(key,||Burst{direction:open,..Default::default()});
        if !enabled {*burst=Burst{direction:open,..Default::default()};}
        else {burst.tick(open,now);}
        *burst
    });
    if state.start.is_none(){return;}
    ctx.request_repaint();
    if ctx.viewport_id()!=egui::ViewportId::ROOT{ctx.request_repaint_of(egui::ViewportId::ROOT);}
    if b.size().min_elem()<13. || r<5. {return;}
    for (time,out,energy) in [(state.previous,!open,0.42),(state.start,open,1.)] {
        let Some(time)=time else{continue;};
        for i in 0..24 {
            let Some((pt,rad,intensity))=sample(b,r,i,(now-time) as f32,out) else{continue;};
            let strength=energy*intensity;
            let tint=if i%3==0{Color32::from_rgb(153,218,255)}else{Color32::from_rgb(238,250,255)};
            p.circle_filled(pt,rad*2.,crate::paint::alpha(tint,strength*0.15));
            p.circle_filled(pt,rad,crate::paint::alpha(tint,strength*0.92));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn particles_end_on_idle_and_can_reverse() {
        let mut b=Burst::default();
        b.tick(false,1.);assert!(b.start.is_none());
        b.tick(true,2.);b.tick(false,2.09);
        assert_eq!((b.previous,b.start),(Some(2.),Some(2.09)));
        b.tick(false,2.6);
        assert!(b.previous.is_none() && b.start.is_none());
        for extent in [vec2(68.,14.),vec2(700.,60.),vec2(419.,220.),vec2(34.,156.)] {
            let rect=Rect::from_min_size(Pos2::ZERO,extent);
            let r=(extent.min_elem()*0.5).min(22.);
            let core=rect.shrink(r);
            for i in 0..24 {
                for open in [true,false]{
                    assert!(sample(rect,r,i,0.,open).is_none());
                    assert!(sample(rect,r,i,END as f32,open).is_none());
                    assert!(sample(rect,r,i,0.14,open).is_some());
                    for j in 0..50 {
                        if let Some((pos,size,a))=sample(rect,r,i,j as f32/100.,open){
                            assert!(pos.distance(core.clamp(pos))+size*2.<=r+0.01);
                            assert!(a>0. && a<=1.);
                        }
                    }
                }
            }
        }
    }
}
