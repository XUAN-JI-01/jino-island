//! A press lights the material under the finger and the facing edges of
//! adjacent controls. Work is limited to active presses and their release.
use super::*;
use egui::{Context,Id,LayerId,Mesh,Shape,Vec2};

#[derive(Clone,Copy)]
struct Source {
    origin:Pos2,
    target:Rect,
    start:f64,
    released:Option<f64>,
    pass:u64,
}

#[derive(Clone,Copy)]
struct Face { index:usize, rect:Rect, radius:f32 }

// Home tiles are material surfaces even when they are read-only. They
// participate in lighting without adding a response or intercepting a drag.
#[derive(Default,Clone)]
struct CardFaces { pass:u64, rects:Vec<Rect> }
fn card_id(ctx:&Context,layer:LayerId)->Id{
    Id::new(("card-material",ctx.viewport_id(),layer))
}
pub(crate) fn card_face(c:&crate::paint::Card,b:Rect){
    if !c.live {return;}
    let ctx=c.ui.ctx();
    let rect=c.rect(b.left(),b.top(),b.width(),b.height());
    if !rect.intersects(c.painter.clip_rect()){return;}
    let pass=ctx.cumulative_pass_nr();
    let id=card_id(ctx,c.painter.layer_id());
    ctx.data_mut(|d|{
        let list=d.get_temp_mut_or_default::<CardFaces>(id);
        if list.pass!=pass{list.rects.clear();list.pass=pass;}
        list.rects.push(rect);
    });
}

fn candidate(ctx:&Context,layer:LayerId,p:Pos2)->Option<Rect>{
    let hits=ctx.interaction_snapshot(|s|s.contains_pointer.iter().copied().collect::<Vec<_>>());
    hits.into_iter().filter_map(|id|ctx.read_response(id))
        .filter(|r|r.layer_id==layer && r.enabled() && r.interact_rect.contains(p)
            && (r.is_pointer_button_down_on() || r.clicked()) && (r.sense.senses_click() || r.sense.senses_drag())
            && r.interact_rect.is_positive())
        .map(|r|r.interact_rect).min_by(|a,b|a.area().total_cmp(&b.area()))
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
    let falloff_radius=(rect.size().length()*0.43).clamp(21.,99.);
    perimeter(rect,radius,|point,n|{
        // A soft key above the surface and a weaker return on the far edge.
        let key=(0.5+0.5*n.dot(vec2(-0.5,-0.866))).clamp(0.,1.);
        let a=if lit {
            (0.16+0.74*key.powi(3)+0.34*(1.-key).powi(5))
                *if wide{falloff(point.distance(source),reach)}else{0.63+0.37*falloff(point.distance(source),reach)}
        }
            else {incident(n,point,source,reach)};
        brightest=brightest.max(a);
        let intensity=a*power;
        let tint=|c,v|crate::paint::alpha(c,intensity*v);
        // The outer skirt is very narrow, keeping the gap between controls
        // dark. The inner lobe fades across the glass under text and icons.
        for (pos,ink) in [
            (point+n*1.65,Color32::TRANSPARENT),
            (point+n*0.5,tint(tone,0.13)),
            (point,tint(rim,0.84)),
            (point-n*0.72,tint(rim,0.48)),
            (point-n*1.55,tint(tone,if lit{0.21}else{0.14})),
            (point-n*max_depth,tint(tone,if lit{0.065}else{0.014})),
        ] {mesh.colored_vertex(pos,ink);}
        for j in 1..=rings {
            let t=j as f32/rings as f32;
            let pos=if lit{(point-n*max_depth).lerp(focus,t)}else{point-n*(max_depth+0.01)};
            let opacity=if lit{
                let dist=pos.distance(focus)/falloff_radius;
                let edge=t.min(0.24)/0.24;
                let blend=edge*edge*(3.-2.*edge);
                power*(a*0.065*(1.-blend)+0.18*(-2.6*dist*dist).exp()*blend)
            }else{0.};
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

pub(crate) fn paint(ctx:&Context,layer:LayerId,first:usize,panel:Rect,scope:Id,enabled:bool,light:bool){
    let id=Id::new(("press-reflection",ctx.viewport_id(),scope));
    let frame=ctx.cumulative_pass_nr();
    let (now,pressed,down,pos)=ctx.input(|i|(i.time,i.pointer.primary_pressed(),i.pointer.primary_down(),
        i.pointer.press_origin().or_else(||i.pointer.interact_pos())));
    let mut stored=ctx.data(|d|d.get_temp::<Source>(id));
    if !enabled{
        if stored.is_some(){ctx.data_mut(|d|d.remove::<Source>(id));}
        return;
    }
    if !pressed && stored.is_none(){return;}
    let tiles={let key=card_id(ctx,layer);ctx.data(|d|d.get_temp::<CardFaces>(key))}
        .filter(|v|v.pass==frame).map(|v|v.rects).unwrap_or_default();
    if pressed {
        stored=pos.filter(|p|panel.contains(*p)).and_then(|p|candidate(ctx,layer,p).filter(|r|r.area()<panel.area()*0.74).or_else(||{
            tiles.iter().copied().find(|r|r.contains(p) && ctx.layer_id_at(p)==Some(layer))
        }).map(|target|
            Source{origin:p,target,start:now,released:None,pass:frame}));
    }
    let Some(mut source)=stored else{
        if pressed {ctx.data_mut(|d|d.remove::<Source>(id));}
        return;
    };
    if !down {source.released.get_or_insert(now);}
    let age=(now-source.start) as f32;
    let release=source.released.map_or(0.,|t|(now-t.max(source.start+0.09)).max(0.) as f32);
    if frame.saturating_sub(source.pass)>1 || release>=0.31 || !panel.contains(source.origin) {
        ctx.data_mut(|d|d.remove::<Source>(id));
        return;
    }
    source.pass=frame;
    ctx.data_mut(|d|d.insert_temp(id,source));
    if age<0.125 || source.released.is_some(){ctx.request_repaint();}
    let power=(0.30+0.70*(1.-falloff(age,0.092)))*falloff(release,0.31);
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
            surfaces.push(Face{index,rect:r,radius:corner.min(short*0.5)});
        }
    });
    // Borderless toolbar icons, text buttons and native egui controls:
    // match the real hit area and avoid a second rim around filled buttons.
    let mut virtuals=0;
    for r in ctx.visible_button_rects(layer){
        if r.width().min(r.height())<10. || r.height()>panel.height()*0.76 || r.area()>panel.area()*0.70
            || !panel.contains(r.center()) || r.distance_to_pos(source.origin)>reach {continue;}
        if surfaces.iter().any(|s|{
            let overlap=s.rect.intersect(r);
            overlap.is_positive() && overlap.area()>=r.area().max(s.rect.area())*0.60
        }) {continue;}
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
        ctx.data_mut(|d|d.insert_temp(mark,(frame,shapes.len()+bare.len())));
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
