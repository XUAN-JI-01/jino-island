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

fn candidate(ctx:&Context,layer:LayerId,p:Pos2)->Option<Rect>{
    let hits=ctx.interaction_snapshot(|s|s.contains_pointer.iter().copied().collect::<Vec<_>>());
    hits.into_iter().filter_map(|id|ctx.read_response(id))
        .filter(|r|r.layer_id==layer && r.enabled() && r.interact_rect.contains(p)
            && (r.is_pointer_button_down_on() || r.clicked()) && (r.sense.senses_click() || r.sense.senses_drag())
            && r.rect.width()<210. && r.rect.height()<160.)
        .map(|r|r.rect).min_by(|a,b|a.area().total_cmp(&b.area()))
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
    let focus=rect.center()+(source-rect.center())*0.64-Vec2::splat(0.10*radius);
    let max_depth=radius.min(7.);
    let mut brightest=0f32;
    perimeter(rect,radius,|point,n|{
        // A soft key above the surface and a weaker return on the far edge.
        let key=(0.5+0.5*n.dot(vec2(-0.5,-0.866))).clamp(0.,1.);
        let a=if lit {
            (0.16+0.74*key.powi(3)+0.34*(1.-key).powi(5))
                *(0.63+0.37*falloff(point.distance(source),reach))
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
            (point-n*max_depth,tint(tone,if lit{0.092}else{0.014})),
            (if lit{focus}else{point-n*(max_depth+0.01)},if lit{crate::paint::alpha(tone,power*0.21)}else{Color32::TRANSPARENT}),
        ] {mesh.colored_vertex(pos,ink);}
    });
    if brightest<0.02{return None;}
    let count=mesh.vertices.len() as u32;
    for i in (0..count).step_by(7){
        let j=(i+7)%count;
        for k in 0..6 {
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
    if pressed {
        stored=pos.filter(|p|panel.contains(*p)).and_then(|p|candidate(ctx,layer,p).map(|target|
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
    let reach=(source.target.width().min(source.target.height())*2.3).clamp(82.,120.);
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
            if short<14. || corner<4. || r.width()>203. || r.height()>152. || !panel.contains(r.center())
                || r.distance_to_pos(source.origin)>reach || !item.clip_rect.contains(r.center())
                || surfaces.iter().any(|s|s.rect==r) {continue;}
            surfaces.push(Face{index,rect:r,radius:corner.min(short*0.5)});
        }
    });
    let active=surfaces.iter().filter(|s|s.rect.expand(2.).contains(source.origin))
        .min_by(|a,b|{
            let score=|f:&Face| (f.rect.size()-source.target.size()).length()+f.rect.center().distance(source.target.center());
            score(a).total_cmp(&score(b))
        }).copied();
    let Some(active)=active else{return};
    if active.rect.area()>source.target.area()*4.5{return;}
    let mut shapes=Vec::new();
    for face in surfaces{
        let lit=face.index==active.index;
        if !lit && (active.rect.contains(face.rect.center()) || face.rect.contains(active.rect.center())){continue;}
        if let Some(mesh)=bounce(face,source.origin,reach,power,lit,light){shapes.push((face.index,mesh));}
    }
    #[cfg(test)]
    {
        let mark=Id::new("press-reflection-qa");
        ctx.data_mut(|d|d.insert_temp(mark,(frame,shapes.len())));
    }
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
