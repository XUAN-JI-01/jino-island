use super::*;
use model::Dock;

pub(super) fn round_rect_points(rect:Rect,requested:f32)->Vec<Pos2> {
    // Nine evenly spaced samples per quadrant. Opposite straight sections share angles.
    let radius=requested.min(rect.size().min_elem()*0.5).max(0.);
    let centered=rect.shrink(radius);
    let anchors=[centered.right_top(),centered.right_bottom(),centered.left_bottom(),centered.left_top()];
    let mut loop_points=Vec::with_capacity(37);
    for (j,corner) in anchors.into_iter().enumerate() {
        for i in 0..9 {
            let step=(j as i32*8+i)-8;
            let (s,c)=(step as f32*(std::f32::consts::FRAC_PI_2/8.)).sin_cos();
            loop_points.push(corner+egui::vec2(c,s)*radius);
        }
    }
    loop_points.push(loop_points[0]);
    loop_points
}

pub(super) fn pill_shadow(p:&egui::Painter,r:Rect,radius:f32,value:f32){
    if value<=0.01{return;}
    let layers=[(10.,0.035),(6.5,0.05),(3.5,0.07),(1.5,0.09)];
    for (scale,alpha) in layers {
        let grow=Vec2::splat(scale);
        let area=Rect::from_min_max(r.min-grow*egui::vec2(0.6,0.3),r.max+grow*egui::vec2(0.6,1.));
        p.rect_filled(area,radius+scale*0.8,Color32::from_black_alpha((value*alpha*255.) as u8));
    }
}

fn rounded_rows(frame:Rect,flare:f32,flare_h:f32,radius:f32)->Vec<(f32,f32,f32)> {
    let center=frame.center().y;
    let mut lower=shape::sections(frame,flare,flare_h,radius);
    lower.retain(|&(y,_,_)|y>center && y>=frame.bottom()-radius);
    let mut result=Vec::with_capacity(lower.len()*2);
    result.extend(lower.iter().rev().map(|&(y,l,r)|(2.*center-y,l,r)));
    result.append(&mut lower);
    result
}

impl App {
    pub(super) fn paint_body(&self,p:&egui::Painter,area:Rect,flare:f32,height:f32,radius:f32,feather:f32,pill:bool) {
        let skin=self.effective_skin();
        let dock=self.dock();
        if skin==model::Skin::Fluid {
            let (map,frame)=shape::EdgeMap::of(area,if pill{Dock::Top}else{dock});
            let rows=if pill{rounded_rows(frame,flare,height,radius)}else{shape::sections(frame,flare,height,radius)};
            let k=self.progress().clamp(0.,1.);
            let mut mesh=shape::shade_mesh(frame,rows,feather,&|x,y|{
                let pt=map.apply(egui::pos2(x,y))-area.min;
                self.fluid.compose(pt.x,pt.y,area.width(),area.height(),k)
            });
            if !pill&&dock!=Dock::Top {for vertex in &mut mesh.vertices{vertex.pos=map.apply(vertex.pos);}}
            p.add(egui::Shape::mesh(mesh));return;
        }
        let glass=skin==model::Skin::Liquid||skin.is_glass();
        if pill {
            let cap=radius.min(area.size().min_elem()*0.5);
            if !glass && area.width()>56. && area.height()>20. && self.h.vel.abs()>12. && bar::animations_enabled() {
                let (map,frame)=shape::EdgeMap::of(area,dock);
                let half=frame.width()*0.5;
                let phase=self.progress().clamp(0.,1.);
                let mut mesh=egui::Mesh::default();
                let color=self.glass_fill();
                let steps=(frame.width()*0.6).ceil().clamp(56.,340.) as u32;
                for i in 0..=steps {
                    let x=frame.left()+frame.width()*i as f32/steps as f32;
                    let d=(x-frame.center().x).abs();
                    let end=(d-half+cap).max(0.);
                    let inset=cap-(cap*cap-end*end).max(0.).sqrt();
                    let from=frame.top()+inset;
                    let wave=crate::visual::recoil(phase,self.h.vel,d/half);
                    let bend=(wave.abs()*if wave>0.{3.8}else{1.7})*(1.-(d/half).powi(6));
                    let to=(frame.bottom()-inset-bend).max(from);
                    for (y,ink) in [(from-feather,Color32::TRANSPARENT),(from,color),(to,color),(to+feather,Color32::TRANSPARENT)]{
                        mesh.colored_vertex(map.apply(egui::pos2(x,y)),ink);
                    }
                    if i>0{for j in 0..3{let a=i*4+j;mesh.add_triangle(a-4,a-3,a);mesh.add_triangle(a-3,a+1,a);}}
                }
                p.add(egui::Shape::mesh(mesh));
            }else{p.rect_filled(area,cap,self.glass_fill());}
            if !glass||area.height()<10.{return;}
            if skin==model::Skin::GlassDark {
                let rows=rounded_rows(area,0.,0.,cap);
                let mut mesh=egui::Mesh::default();
                mesh.vertices.reserve(rows.len()*2);
                mesh.indices.reserve(rows.len().saturating_sub(1)*6);
                for (i,(y,x0,x1)) in rows.into_iter().enumerate(){
                    let alpha=(13.*(1.-(y-area.top())/area.height())).round() as u8;
                    for (x,a) in [(x0,alpha),(x1,alpha/2)] {mesh.colored_vertex(egui::pos2(x,y),Color32::from_white_alpha(a));}
                    if i!=0{let v=i as u32*2;mesh.indices.extend_from_slice(&[v-2,v-1,v,v,v-1,v+1]);}
                }
                p.add(egui::Shape::mesh(mesh));
            }
            p.rect_stroke(area,cap,egui::Stroke::new(1.,self.glass_rim()),egui::StrokeKind::Inside);
            return;
        }
        shape::fill_docked(p,area,dock,flare,height,radius,self.glass_fill(),feather);
        if !glass{return;}
        let sheen=match skin{model::Skin::Liquid=>31,model::Skin::GlassDark=>13,_=>15};
        let span=if dock==Dock::Top{area.height()}else{area.width()};
        shape::fill_gradient_docked(p,area,dock,flare,height,radius,Color32::from_white_alpha(sheen),Color32::TRANSPARENT,(span*0.6).min(64.),feather);
        let (narrow,wide)=if dock==Dock::Top{(area.height(),area.width())}else{(area.width(),area.height())};
        if narrow<10.||wide<20.{return;}
        let mut rim=area.shrink(0.5);
        match dock{Dock::Top=>rim.min.y=area.min.y,Dock::Bottom=>rim.max.y=area.max.y,Dock::Left=>rim.min.x=area.min.x,Dock::Right=>rim.max.x=area.max.x}
        p.add(egui::Shape::line(shape::outline_docked(rim,dock,flare,height,(radius-0.5).max(0.)),egui::Stroke::new(1.,self.glass_rim())));
    }

    pub(super) fn paint_lift_halo(&self,p:&egui::Painter,r:Rect,flare:f32,h:f32,rad:f32,amount:f32){
        if r.size().min_elem()<10.{return;}
        let rounded=self.settings.island_shape==model::IslandShape::Pill || self.floating_lens();
        for (spread,width,a) in [(2.,4.,22.),(0.5,1.2,90.)]{
            let outline=egui::Stroke::new(width,Color32::from_white_alpha((amount*a)as u8));
            let outer=r.expand(spread);
            if rounded {
                p.rect_stroke(outer,rad.min(r.size().min_elem()/2.)+spread,outline,egui::StrokeKind::Middle);
            }else{
                p.add(egui::Shape::line(shape::outline_docked(outer,self.dock(),flare,h,rad+spread),outline));
            }
        }
    }
    pub(crate) fn glass_controls_ready(&self)->bool {
        #[cfg(all(windows,feature="sdk-material"))]
        {
            let m=&self.material_appearance;
            self.open && self.reveal>=0.6 && self.progress()>=0.985 && m.glass_foreground && m.controls && m.ready
        }
        #[cfg(not(all(windows,feature="sdk-material")))]
        {false}
    }
    pub(crate) fn glass_control_scale(&self,response:&egui::Response,press:f32)->f32{
        #[cfg(all(windows,feature="sdk-material"))]
        if let Some(value)=self.glass_controls_ready().then(||crate::material::control_scale(&response.ctx,response.id)).flatten(){return value;}
        #[cfg(not(all(windows,feature="sdk-material")))]
        let _=response;
        1.+press*0.14
    }

    pub(super) fn draw_surface(&mut self,p:&egui::Painter,body:Rect,badge:Option<Rect>,flare:f32,h:f32,radius:f32,pill:bool,stage:f32,shadow:f32,feather:f32,glass:bool,env:&Env){
        let skin=self.effective_skin();
        let lift=self.drag_lift.pos.clamp(0.,1.2);
        if skin!=model::Skin::Liquid{
            let power=shadow*(smoothstep(0.1,0.9,stage)+0.9*lift);
            if pill{pill_shadow(p,body,radius,power);}else{shape::shadow_docked(p,body,self.dock(),flare,h,radius,power);}
        }
        if let Some(extra)=badge {
            let amount=self.messenger_appear();
            p.rect_filled(extra,extra.width()/2.,paint::alpha(self.island_overlay_fill(),amount));
            if glass{p.rect_stroke(extra,extra.width()/2.,egui::Stroke::new(1.,paint::alpha(self.glass_rim(),amount)),egui::StrokeKind::Inside);}
        }
        if self.glassy(){return;}
        if skin==model::Skin::Fluid{
            self.fluid_origin=body.min;
            let texture=self.music_artwork.as_ref().map(|entry|entry.1.id());
            if self.fluid_art!=texture||self.fluid_title!=self.media.title{
                let paint=match (&*self.media.title,self.music_artwork.as_ref()) {
                    ("",_)=>crate::fluid::Fluid::neutral(),
                    (_,Some((image,_)))=>crate::fluid::Fluid::tint_from_image(image),
                    (title,None)=>crate::fluid::Fluid::tint_from_title(title),
                };
                self.fluid.set_tint(paint);
                self.fluid_title.clone_from(&self.media.title);
                self.fluid_art=texture;
            }
            self.fluid.set_cursor(env.cursor.filter(|p|body.contains(*p)).map(|p|{let d=p-body.min;(d.x,d.y)}));
            if !self.open || self.page!=MUSIC_PAGE || self.media.title.is_empty(){self.fluid.set_seek(None,0.);}
            self.fluid.advance(env.t,self.dt);
        }
        self.paint_body(p,body,flare,h,radius,feather,pill);
    }
    pub(super) fn seams(&self,p:&egui::Painter,body:Rect,flare:f32,h:f32,radius:f32) {
        let lift=self.drag_lift.pos.clamp(0.,1.);
        if lift>0.01{self.paint_lift_halo(p,body,flare,h,radius,lift);}
        let arrival=1.-smoothstep(0.,0.12,(self.t-self.crossed_at)as f32);
        if self.seam_guide<=0.01&&arrival<=0.{return;}
        let (edge,out)=normal_axis(self.dock(),body);
        let a=edge+out*2.;
        let along=if self.side(){Vec2::Y}else{Vec2::X};
        let intensity=arrival.max(self.seam_guide);
        let delta=along*(lerp(6.,20.,intensity)*(1.-0.45*arrival));
        p.line_segment([a-delta,a+delta],egui::Stroke::new(2.5,Color32::from_white_alpha((210.*intensity)as u8)));
    }
}

fn normal_axis(d:Dock,r:Rect)->(Pos2,Vec2) {
    match d{Dock::Top=>(r.center_top(),Vec2::Y),Dock::Right=>(r.right_center(),-Vec2::X),Dock::Bottom=>(r.center_bottom(),-Vec2::Y),Dock::Left=>(r.left_center(),Vec2::X)}
}
