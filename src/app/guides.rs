use super::*;
use model::Dock;

fn rim_color(mix:f32,alpha:f32)->Color32 {
    let [r,g,b]=[CENTER_TINT.0,CENTER_TINT.1,CENTER_TINT.2].map(|v|lerp(255.,v,mix)as u8);
    Color32::from_rgba_unmultiplied(r,g,b,(255.*alpha.clamp(0.,1.))as u8)
}
fn gradient_rule(p:&egui::Painter,start:Pos2,axis:Vec2,length:f32,a:f32,w:f32,mix:f32) {
    for j in 0..12 {
        let u=j as f32/12.;
        let v=(j+1) as f32/12.;
        let strength=(1.-(u+v)/2.).powf(1.3)*a;
        if strength<0.004{continue;}
        let pts=[start+axis*(length*u),start+axis*(length*v)];
        p.line_segment(pts,egui::Stroke::new(w+2.,Color32::from_black_alpha((40.*strength)as u8)));
        if mix>0.01{p.line_segment(pts,egui::Stroke::new(w+3.,rim_color(1.,0.10*strength*mix)));}
        p.line_segment(pts,egui::Stroke::new(w,rim_color(mix,0.8*strength)));
    }
}
fn sweep(p:&egui::Painter,path:&[Pos2],body:Rect,side:bool,t:f32) {
    let radius=(if side{body.height()}else{body.width()})*0.5;
    let wave=anim::ease_out_cubic(t)*(radius+12.);
    for segment in path.windows(2){
        let [a,b]=[segment[0],segment[1]];
        let center=a.lerp(b,0.5)-body.center();
        let dist=if side{center.y.abs()}else{center.x.abs()};
        let alpha=(-((dist-wave)/18.).powi(2)).exp()*(1.-t).powf(1.2);
        if alpha<0.01{continue;}
        for (width,mix,strength) in [(6.,1.,0.30),(1.8,0.45,0.95)] {
            p.line_segment([a,b],egui::Stroke::new(width,rim_color(mix,strength*alpha)));
        }
    }
}
impl App {
    pub(super) fn cancel_position_move(&mut self,start:PositionDrag) {
        self.settings.display_id=start.original_display;
        (self.settings.dock,self.settings.island_offset)=start.original;
        self.drag_glide.take();
        self.pull=Default::default();
        (self.drag_stretch.target,self.seam_guide,self.center_guide)=(0.,0.,0.);
        self.center_locked=false;
        self.crossed_at=f64::NEG_INFINITY;
        self.hover_lock=true;
    }
    pub(super) fn settle_drag(&mut self,animate:bool,seam:f32,dt:f32) {
        let held=self.position_drag.is_some();
        self.seam_guide=anim::approach(self.seam_guide,seam,24.,dt);
        self.drag_lift.target=f32::from(held);
        for spring in [&mut self.drag_lift,&mut self.drag_stretch] {
            if animate {spring.step(dt);}else{spring.snap(0.);}
        }
        if let Some(s)=&mut self.drag_glide {
            s.step(dt);
            if !held&&s.settled(model::ISLAND_OFFSET_MAX as f32){self.drag_glide=None;}
        }
        let target=if held { self.drag_glide.map_or(0.,|spring|1.-smoothstep(1.5,CENTER_GUIDE_RANGE,spring.pos.abs())) }else{0.};
        self.center_guide=anim::approach(self.center_guide,target,if held{18.}else{5.},dt);
        let lit=f32::from(self.center_locked&&(held||self.center_guide>0.05));
        self.center_lock_a=anim::approach(self.center_lock_a,lit,16.,dt);
        if !held&&self.center_guide<0.002{self.center_locked=false;}
    }
    pub fn placement_offset(&self)->f32 {
        match &self.drag_glide { None=>self.settings.island_offset_ratio(), Some(axis)=>(axis.pos/model::ISLAND_OFFSET_MAX as f32).clamp(-1.,1.) }
    }
    pub(super) fn drag_scale(&self)->(f32,f32) {
        let h=self.drag_lift.pos.max(0.);
        let s=self.drag_stretch.pos.max(0.);
        let transition=1.-smoothstep(0.,0.12,(self.t-self.crossed_at)as f32);
        let along=1.+LIFT_SCALE.0*h+s;
        let normal=(1.+LIFT_SCALE.1*h-s/2.)*(1.-0.22*transition);
        match self.dock(){Dock::Left|Dock::Right=>(normal,along),_=>(along,normal)}
    }

    pub(super) fn paint_center_rim(&self,p:&egui::Painter,body:Rect,panel:Rect,flare:f32,h:f32,radius:f32,screen:Option<Rect>)->Option<Rect> {
        let age=((self.t-self.center_lock_at)/CENTER_SWEEP)as f32;
        let moving=(0.0..1.0).contains(&age);
        let vis=self.center_guide;
        if (!moving&&vis<0.004)||body.size().min_elem()<10.{return None;}
        let dock=self.dock();
        let pill=self.settings.island_shape==model::IslandShape::Pill||self.floating_lens();
        let path=|spread:f32|{
            let outer=body.expand(spread);
            if pill {round_rect_points(outer,radius+spread)}
            else {shape::outline_docked(outer,dock,flare,h,radius+spread)}
        };
        let points=path(0.5);
        let lock=self.center_lock_a;
        let mut bounds=body.expand(8.);
        if vis>0.004 {
            let wave=0.5+0.5*(self.t*std::f64::consts::TAU/1.6).sin() as f32;
            let strength=vis*lerp(0.32,lerp(0.78,1.,wave),lock);
            if lock>0.01{p.add(egui::Shape::line(path(2.),egui::Stroke::new(5.,rim_color(1.,0.22*strength*lock))));}
            if let Some(screen)=screen{bounds=bounds.union(self.draw_center_axis(p,panel,screen,vis,lock));}
            // egui consumes its path. Clone only during the short sweep which also needs it.
            if !moving {
                p.add(egui::Shape::line(points,egui::Stroke::new(lerp(1.,1.6,lock),rim_color(lock,0.95*strength))));
                return Some(bounds);
            }
            p.add(egui::Shape::line(points.clone(),egui::Stroke::new(lerp(1.,1.6,lock),rim_color(lock,0.95*strength))));
        }
        if moving{sweep(p,&points,body,dock.is_side(),age);}
        Some(bounds)
    }

    fn draw_center_axis(&self,p:&egui::Painter,panel:Rect,screen:Rect,vis:f32,lock:f32)->Rect {
        let (edge,out)=match self.dock(){Dock::Top=>(panel.center_bottom(),Vec2::Y),Dock::Bottom=>(panel.center_top(),-Vec2::Y),
            Dock::Left=>(panel.right_center(),Vec2::X),Dock::Right=>(panel.left_center(),-Vec2::X)};
        let (along,span,guard)=if self.side(){(Vec2::Y,screen.height(),crate::side_dock::SIDE_HALF_EXTENT)}
            else{(Vec2::X,screen.width(),crate::display_layout::horizontal_half_extent(self.horizontal_width))};
        let offset=self.placement_offset()*(span*0.5-guard).max(0.);
        let mark=edge+out*6.;
        let axis=mark-along*offset;
        let length=lerp(24.,32.,lock);
        gradient_rule(p,axis,out,length,vis*lerp(0.4,0.7,lock),lerp(1.,1.3,lock),lock*0.7);
        if offset.abs()>0.5 {gradient_rule(p,mark,out,8.,vis*0.65*(1.-lock),1.,0.);}
        Rect::from_two_pos(mark,axis+out*length).expand(6.)
    }
}
