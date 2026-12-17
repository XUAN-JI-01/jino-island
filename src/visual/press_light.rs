//! The pointer lights the surface below it and the facing rims nearby.
//! Pressing increases the same light without changing interaction targets.
use super::*;
use egui::{Context,Id,LayerId,Mesh,Shape,Vec2};

#[derive(Clone,Copy)]
struct Source {
    origin:Pos2,
    target:Rect,
    power:f32,
    updated:f64,
    exit:Option<(f64,f32)>,
    pass:u64,
}

#[derive(Clone,Copy)]
struct Face { index:usize, rect:Rect, radius:f32 }

// Home tiles are material surfaces even when they are read-only. They
// participate in lighting without adding a response or intercepting a drag.
#[derive(Default,Clone)]
struct CardFaces {
    pass:u64,
    rects:Vec<Rect>,
    content:Vec<Rect>,
    actions:Vec<Rect>,
}
fn card_id(ctx:&Context,layer:LayerId)->Id{
    Id::new(("card-material",ctx.viewport_id(),layer))
}
pub(crate) fn card_face(c:&crate::paint::Card,b:Rect){
    if !c.live {return;}
    let ctx=c.ui.ctx();
    let rect=c.rect(b.left(),b.top(),b.width(),b.height());
    if !rect.intersects(c.painter.clip_rect()){return;}
    register(ctx,c.painter.layer_id(),|list|list.rects.push(rect));
}
fn register(ctx:&Context,layer:LayerId,record:impl FnOnce(&mut CardFaces)){
    let pass=ctx.cumulative_pass_nr();
    let id=card_id(ctx,layer);
    ctx.data_mut(|d|{
        let list=d.get_temp_mut_or_default::<CardFaces>(id);
        if list.pass!=pass{
            list.rects.clear();
            list.content.clear();
            list.actions.clear();
            list.pass=pass;
        }
        record(list);
    });
}

// Content can still respond to drags, tooltips and taps. Its bounds
// must not turn into a virtual button or reflect another button's light.
pub(crate) fn content(r:egui::Response)->egui::Response{
    register(&r.ctx,r.layer_id,|list|list.content.push(r.interact_rect));
    r
}

// Empty-inbox actions remain visible without making them clickable.
pub(crate) fn action(r:&egui::Response){
    register(&r.ctx,r.layer_id,|list|list.actions.push(r.interact_rect));
}

const HOVER:f32=0.66;
const FADE:f32=0.18;

impl Source {
    fn advance(previous:Option<Self>,hit:Option<(Pos2,Rect)>,down:bool,now:f64,pass:u64)->Option<Self>{
        let previous=previous.filter(|s|pass.saturating_sub(s.pass)<=1);
        if let Some((origin,target))=hit{
            // Show feedback on the first pointer frame, even before a
            // repaint timer runs. Retargeting never restarts the ramp.
            let aim=if down{1.}else{HOVER};
            let power=previous.map_or(if down{0.72}else{0.40},|old|{
                let elapsed=(now-old.updated).max(0.) as f32;
                let k=if down{48.}else{32.};
                let value=aim+(old.power.max(0.40)-aim)*(-elapsed*k).exp();
                if (value-aim).abs()<0.004{aim}else{value}
            });
            return Some(Self{origin,target,power,updated:now,exit:None,pass});
        }
        let mut old=previous?;
        let (left,initial)=*old.exit.get_or_insert((now,old.power));
        let elapsed=(now-left) as f32;
        if elapsed>=FADE{return None;}
        old.power=initial*falloff(elapsed,FADE);
        old.updated=now;
        old.pass=pass;
        Some(old)
    }
}

fn falloff(dist:f32,reach:f32)->f32{
    let x=(1.-dist/reach).clamp(0.,1.);
    x*x*(3.-2.*x)
}

fn incident(normal:Vec2,point:Pos2,source:Pos2,reach:f32)->f32{
    let delta=source-point;
    let distance=delta.length().max(0.01);
    let facing=normal.dot(delta/distance).max(0.);
    falloff(distance,reach).powf(0.70)*facing.sqrt()
}

// Position and surface normal around all four quarter arcs and the straight
// segments. The light lobes are computed from normals, not the control index.
fn perimeter(rect:Rect,r:f32,mut sample:impl FnMut(Pos2,Vec2)){
    use std::f32::consts::FRAC_PI_2;
    let span=(rect.size()*0.5-Vec2::splat(r)).max(Vec2::ZERO);
    let corners=[vec2(span.x,-span.y),span,vec2(-span.x,span.y),-span];
    for i in 0..4{
        let center=rect.center()+corners[i];
        for j in 0..12{
            let angle=(i as f32-1.+j as f32/12.)*FRAC_PI_2;
            let n=vec2(angle.cos(),angle.sin());
            sample(center+n*r,n);
        }
        let angle=i as f32*FRAC_PI_2;
        let n=vec2(angle.cos(),angle.sin());
        let side=corners[(i+1)%4]-corners[i];
        let steps=(side.length()/4.).ceil() as usize;
        for j in 0..steps{sample(center+n*r+side*(j as f32/steps as f32),n);}
    }
}

fn bounce(face:Face,source:Pos2,reach:f32,power:f32,lit:bool,light:bool)->Option<Shape>{
    let mut mesh=Mesh::default();
    let rect=face.rect;
    let radius=face.radius;
    let tone=if light{Color32::from_gray(56)}else{Color32::WHITE};
    let rim=if light{Color32::from_gray(82)}else{Color32::WHITE};
    // Keep the fan inside the inner rounded rectangle, even on a press
    // against the corner of a resized calendar or weather card.
    let wide=rect.width()>rect.height()*1.75;
    let focus=rect.shrink((radius*0.86).min(8.)).clamp(rect.center()
        +(source-rect.center())*if wide{0.90}else{0.64}-Vec2::splat(0.10*radius));
    let max_depth=(radius*0.86).min(7.);
    let mut brightest=0f32;
    // Sample a radial field in screen space. A single triangle fan with
    // a bright vertex in the middle produces visible diagonal creases.
    let rings=if lit{10}else{1};
    // One allocation per buffer instead of repeated growth as the
    // perimeter is sampled. The fan uses a fixed number of radial bands.
    let samples=48+2*(((rect.width()-2.*radius)/4.).ceil() as usize+((rect.height()-2.*radius)/4.).ceil() as usize);
    mesh.vertices.reserve_exact(samples*(6+rings));
    mesh.indices.reserve_exact(6*samples*(5+rings));
    let falloff_radius=(rect.size().length()*0.43).clamp(21.,99.);
    // Sample the same field through the rim and the body. Restarting
    // a gradient at the inner contour leaves a dark band near the pointer.
    let field=|p:Pos2|0.18*(-2.6*p.distance_sq(focus)/falloff_radius.powi(2)).exp();
    perimeter(rect,radius,|point,n|{
        // A soft key above the surface and a weaker return on the far edge.
        let key=(0.5+0.5*n.dot(vec2(-0.5,-0.866))).clamp(0.,1.);
        let a=if lit {
            let near=falloff(point.distance(source),reach.min(rect.size().length()*0.62+9.));
            let ambient=0.12+0.57*key.powi(3)+0.26*(1.-key).powi(5);
            ambient*((if wide{0.08}else{0.23})+0.53*near)+0.47*near
        }
            else {incident(n,point,source,reach)};
        brightest=brightest.max(a);
        let intensity=a*power;
        let tint=|c,v|crate::paint::alpha(c,intensity*v);
        let inside=point-n*max_depth;
        let fill=if lit{field(inside)}else{0.};
        let shoulder=if lit{a*0.17+fill*0.62}else{a*0.14};
        let inner=if lit{fill+a*0.018}else{a*0.014};
        // The outer skirt is very narrow, keeping the gap between controls
        // dark. The inner lobe fades across the glass under text and icons.
        for (pos,ink) in [
            (point+n*1.65,Color32::TRANSPARENT),
            (point+n*0.5,tint(tone,0.13)),
            (point,tint(rim,0.84)),
            (point-n*0.72,tint(rim,0.48)),
            (point-n*1.55,crate::paint::alpha(tone,power*shoulder)),
            (inside,crate::paint::alpha(tone,power*inner)),
        ] {mesh.colored_vertex(pos,ink);}
        for j in 1..=rings {
            let t=j as f32/rings as f32;
            let pos=if lit{inside.lerp(focus,t)}else{inside-n*0.01};
            let opacity=if lit{power*(field(pos)+a*0.018*falloff(t,0.30))}else{0.};
            mesh.colored_vertex(pos,crate::paint::alpha(tone,opacity));
        }
    });
    if brightest<0.02{return None;}
    let count=mesh.vertices.len() as u32;
    let stride=6+rings as u32;
    for i in (0..count).step_by(stride as usize){
        let j=(i+stride)%count;
        for k in 0..stride-1 {
            mesh.add_triangle(i+k,j+k,i+k+1);
            mesh.add_triangle(i+k+1,j+k,j+k+1);
        }
    }
    Some(Shape::mesh(mesh))
}

fn matches_face(a:Rect,b:Rect)->bool{
    let overlap=a.intersect(b);
    overlap.is_positive() && overlap.area()>=a.area().max(b.area())*0.60
}

pub(crate) fn paint(ctx:&Context,layer:LayerId,first:usize,panel:Rect,scope:Id,cursor:Option<Pos2>,enabled:bool,light:bool){
    let id=Id::new(("press-reflection",ctx.viewport_id(),scope));
    let frame=ctx.cumulative_pass_nr();
    let stored=ctx.data(|d|d.get_temp::<Source>(id));
    let clear=||{
        if stored.is_some(){ctx.data_mut(|d|d.remove::<Source>(id));}
    };
    if !enabled{clear();return;}
    let (now,down)=ctx.input(|i|(i.time,i.pointer.primary_down() || i.pointer.primary_pressed()));
    let pos=cursor.filter(|p|panel.contains(*p));
    if pos.is_some_and(|p|ctx.layer_id_at(p)!=Some(layer)){clear();return;}
    if pos.is_none() && stored.is_none(){return;}
    let CardFaces{rects:tiles,content,actions,..}={let key=card_id(ctx,layer);ctx.data(|d|d.get_temp::<CardFaces>(key))}
        .filter(|v|v.pass==frame).unwrap_or_default();
    // Current-pass bounds also work on first entry and for read-only
    // home tiles. Prefer a nested control to the tile behind it.
    let mut controls=ctx.visible_button_rects(layer);
    controls.extend(actions);
    controls.retain(|r|!content.contains(r) && r.width().min(r.height())>=10. && r.height()<=panel.height()*0.76
        && r.area()<=panel.area()*0.70 && panel.contains(r.center()));
    let hit=pos.and_then(|p|controls.iter().chain(&tiles)
        .filter(|r|r.contains(p)).min_by(|a,b|a.area().total_cmp(&b.area()))
        .map(|&target|(p,target)));
    let Some(source)=Source::advance(stored,hit,down,now,frame) else{clear();return;};
    if !panel.contains(source.origin){clear();return;}
    ctx.data_mut(|d|d.insert_temp(id,source));
    let power=source.power;
    let aim=if down{1.}else{HOVER};
    if source.exit.is_some() || power!=aim{ctx.request_repaint();}
    let on_card=tiles.iter().any(|r|r.contains(source.origin));
    let reach=if on_card {(source.target.size().length()*0.61).clamp(86.,152.)}
        else{(source.target.width().min(source.target.height())*2.3).clamp(82.,120.)};
    let mut surfaces=Vec::<Face>::new();
    ctx.graphics(|g|{
        let Some(list)=g.get(layer) else{return};
        for (index,item) in list.all_entries().enumerate().skip(first){
            let (r,corner)=match &item.shape {
                Shape::Rect(s) if s.fill.a()>5 && s.brush.is_none() =>(s.rect,s.corner_radius.nw as f32),
                Shape::Circle(c) if c.fill.a()>5 =>(Rect::from_center_size(c.center,Vec2::splat(c.radius*2.)),c.radius),
                _=>continue,
            };
            let short=r.width().min(r.height());
            let tile=tiles.contains(&r);
            if short<14. || corner<4. || (!tile && (r.width()>203. || r.height()>152.)) || !panel.contains(r.center())
                || r.distance_to_pos(source.origin)>reach || !item.clip_rect.intersects(r) || (!tile && !item.clip_rect.contains(r.center()))
                || surfaces.iter().any(|s|s.rect==r) {continue;}
            // An illustration, album art or empty-state icon has no
            // control behind it. Do not outline decorative shapes.
            if !tile && !controls.iter().any(|b|matches_face(*b,r)){continue;}
            surfaces.push(Face{index,rect:r,radius:corner.min(short*0.5)});
        }
    });
    // Borderless toolbar icons, text buttons and native egui controls:
    // match the real hit area and avoid a second rim around filled buttons.
    let mut virtuals=0;
    for r in controls{
        if r.distance_to_pos(source.origin)>reach {continue;}
        if surfaces.iter().any(|s|matches_face(s.rect,r)){continue;}
        let radius=(r.height().min(r.width())*0.5).min(12.);
        surfaces.push(Face{index:usize::MAX-virtuals,rect:r,radius});
        virtuals+=1;
    }
    let active=surfaces.iter().filter(|s|s.rect.expand(2.).contains(source.origin))
        .min_by(|a,b|{
            let score=|f:&Face| (f.rect.size()-source.target.size()).length()+f.rect.center().distance(source.target.center());
            score(a).total_cmp(&score(b))
        }).copied();
    let Some(active)=active else{return};
    if active.rect.area()>source.target.area()*4.5 && !tiles.contains(&active.rect){return;}
    let mut shapes=Vec::new();
    let mut bare=Vec::new();
    for face in surfaces{
        let lit=face.index==active.index;
        if !lit && (active.rect.contains(face.rect.center()) || face.rect.contains(active.rect.center())){continue;}
        let plain=face.index>usize::MAX-virtuals;
        // Inner glyphs and gauges already sit on a lit tile. Reflect
        // once on its outer contour instead of outlining the contents.
        if !lit && tiles.iter().any(|r|*r!=face.rect && r.contains(face.rect.center())){continue;}
        let strength=if plain{power*if lit{0.65}else{0.27}}else{power};
        if let Some(mesh)=bounce(face,source.origin,reach,strength,lit,light){
            if plain {bare.push(mesh);} else {shapes.push((face.index,mesh));}
        }
    }
    #[cfg(test)]
    {
        let mark=Id::new("press-reflection-qa");
        ctx.data_mut(|d|{
            d.insert_temp(mark,(frame,shapes.len()+bare.len()));
            d.insert_temp(Id::new("lit-face-qa"),(frame,active.rect));
            d.insert_temp(Id::new("hover-light-qa"),(frame,source.origin,power));
        });
    }
    if !bare.is_empty(){ctx.layer_painter(layer).with_clip_rect(panel).extend(bare);}
    ctx.graphics_mut(|g|{
        if let Some(list)=g.get_mut(layer) {
            for (index,mesh) in shapes{
                list.mutate_shape(egui::layers::ShapeIdx(index),|item|{
                    let paint=std::mem::replace(&mut item.shape,Shape::Noop);
                    item.shape=Shape::Vec(vec![paint,mesh]);
                });
            }
        }
    });
}

#[test]
fn facing_edges_get_light_falloff_and_backfaces_stay_dark(){
    let p=pos2(0.,0.);
    assert_eq!(incident(vec2(1.,0.),pos2(20.,0.),p,80.),0.);
    assert!(incident(vec2(-1.,0.),pos2(20.,0.),p,80.)>incident(vec2(-1.,0.),pos2(54.,0.),p,80.));
    assert_eq!(incident(vec2(0.,-1.),pos2(0.,89.),p,80.),0.);
}

#[test]
fn hover_light_follows_motion_without_a_press_and_stops_after_exit(){
    let rect=Rect::from_min_size(pos2(0.,0.),vec2(80.,40.));
    let hit=|x|Some((pos2(x,20.),rect));
    let step=Source::advance;
    let enter=step(None,hit(10.),false,2.,1).unwrap();
    assert!(enter.power>0.);
    let moved=step(Some(enter),hit(70.),false,2.2,2).unwrap();
    assert_eq!((moved.origin.x,moved.power),(70.,HOVER));
    let held=step(Some(moved),hit(70.),true,2.35,3).unwrap();
    assert!(held.power>moved.power);
    let up=step(Some(held),hit(70.),false,2.55,4).unwrap();
    assert_eq!(up.power,HOVER);
    let left=step(Some(up),None,false,2.60,5);
    let dim=step(left,None,false,2.69,6).unwrap();
    assert!((dim.power-HOVER*0.5).abs()<0.001);
    assert!(step(Some(dim),None,false,2.79,7).is_none());
    assert!(step(Some(held),None,false,2.36,5).is_none());
}
