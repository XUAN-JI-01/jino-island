//! Quiet edges, a paired pixel signature and a single selection colour.
use eframe::egui::{self, pos2, vec2, Color32, Painter, Pos2, Rect, StrokeKind};
pub(crate) const SIGNAL: Color32 = Color32::from_rgb(116, 211, 255);
pub(crate) const GROUP_RADIUS: u8 = 16;

pub(crate) fn glyph(ui: &egui::Ui, key: &str, b: Rect, ink: Color32) {
    let (name, svg) = crate::desk_icons::svg(key);
    let px = (b.width() * ui.ctx().pixels_per_point()).ceil() as u32;
    egui::Image::from_bytes(format!("bytes://desk/{name}-{px}.svg"), svg)
        .fit_to_exact_size(b.size())
        .tint(ink)
        .paint_at(ui, b);
}
pub(crate) fn eyes(p: &Painter, c: Pos2, ink: Color32, step: f32) {
    let mut mesh = egui::Mesh::default();
    for side in [-1., 1.] {
        for y in 0..5 {
            for x in 0..2 {
                let at = c + vec2(side * (2.5 + x as f32), y as f32 - 2.) * step;
                mesh.add_colored_rect(
                    Rect::from_center_size(at, egui::Vec2::splat(step * 0.89)),
                    ink,
                );
            }
        }
    }
    p.add(egui::Shape::mesh(mesh));
}
// Sample the perimeter only. No backdrop sampling, fill, or blur pass.
pub(crate) fn edge(p: &Painter, b: Rect, r: f32, dark: bool, power: f32) {
    let r = r.min(b.width().min(b.height()) * 0.5);
    let ink = if dark {
        Color32::from_rgb(200, 224, 255)
    } else {
        Color32::from_rgb(49, 82, 125)
    };
    let stroke = |k| crate::paint::alpha(ink, power * k);
    let line = 1. / p.pixels_per_point();
    p.rect_stroke(b, r, (line, stroke(0.42)), StrokeKind::Inside);
    if b.width() < b.height() || r < 5. {
        return;
    }
    for sign in [-1., 1.] {
        let center = pos2(b.center().x + sign * (b.width() * 0.5 - r), b.top() + r);
        let at = |n: i32| {
            let a = (n as f32 / 16. - 0.5) * std::f32::consts::PI;
            center + vec2(sign * a.cos(), a.sin()) * (r - line * 0.65)
        };
        let mut prev = at(0);
        for n in 1..=16 {
            let next = at(n);
            let k = 1. - ((n as f32 - 5.) / 6.).abs().min(1.);
            if k > 0. {
                p.line_segment([prev, next], (line, stroke(k * k * 0.64)));
            }
            prev = next;
        }
    }
}

/// Centre the visible glyphs, including mixed CJK and Latin runs. Space for a
/// colour sample is part of the same group, not a second left-aligned column.
pub(crate) fn action_button(ui: &mut egui::Ui, width: f32, label: &str, dot: Option<Color32>) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(width, 30.), egui::Sense::click());
    let style = ui.style().interact(&r);
    let p = ui.painter();
    p.rect(rect, rect.height() * 0.5, style.weak_bg_fill, style.bg_stroke, StrokeKind::Inside);
    let prefix = if dot.is_some() { 16. } else { 0. };
    let ink = ui.visuals().override_text_color.unwrap_or(style.text_color());
    let layout = |size| p.layout_no_wrap(label.to_owned(), egui::FontId::proportional(size), ink);
    let mut g = layout(12.5);
    let room = width - 9. - prefix;
    if g.mesh_bounds.width() > room {
        g = layout(12.5 * room / g.mesh_bounds.width());
    }
    let center = rect.center();
    if let Some(color) = dot {
        p.circle(center - vec2((g.mesh_bounds.width() + prefix) * 0.5 - 5., 0.), 4.7, color,
                 (0.75, Color32::from_white_alpha(95)));
    }
    p.galley(center + vec2(prefix * 0.5, 0.) - g.mesh_bounds.center().to_vec2(), g, ink);
    crate::extras::settings_focus_ring(ui, &r);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The same backdrop is used to judge glass in all three settings previews.
pub(crate) fn preview_stage(ui: &egui::Ui, stage: Rect, festive: bool, glass: bool) {
    let p = ui.painter_at(stage);
    let dark = ui.visuals().dark_mode;
    let ground = match (festive, dark) {
        (true, _) => Color32::from_rgb(59,10,23),
        (_,true) => Color32::from_rgb(19,25,36),
        _ => Color32::from_rgb(224,231,240),
    };
    p.rect_filled(stage,10.,ground);
    if !festive && glass {
        let mut mesh=egui::Mesh::default();
        let colors = if dark {[[76,109,129],[54,76,85]]} else {[[141,184,218],[164,208,206]]};
        for (i,(t,col)) in [(0.,ground),(0.43,Color32::from_rgb(colors[0][0],colors[0][1],colors[0][2])),
          (0.72,Color32::from_rgb(colors[1][0],colors[1][1],colors[1][2])),(1.,ground)].into_iter().enumerate() {
            let x=stage.left()+10.+t*(stage.width()-20.);
            mesh.colored_vertex(pos2(x,stage.top()),col);
            mesh.colored_vertex(pos2(x,stage.bottom()),col);
            if i>0 {let n=i as u32*2; mesh.add_triangle(n-2,n-1,n);mesh.add_triangle(n,n-1,n+1);}
        }
        p.add(egui::Shape::mesh(mesh));
    }
}

fn light_profile(bounds:egui::Vec2, press:f32) -> (f32,f32,f32) {
    let width=(bounds.x*0.19).clamp(20.,48.).min(bounds.y*0.95+6.)*(1.-0.18*press);
    let height=width.min(bounds.y*0.48+4.);
    (width,height,8.+4.*press)
}
#[test]
fn island_light_stays_local_and_dim() {
    for (w,h) in [(126.,30.),(419.,30.),(419.,248.),(36.,206.)] {
        let (x,y,a)=light_profile(egui::vec2(w,h),0.);
        assert!(x<=48. && y<=48. && a<=8.);
        let (u,v,b)=light_profile(egui::vec2(w,h),1.);
        assert!(u<=x && v<=y && b<=12.);
    }
}
// Bound the light field to the rounded silhouette. Pressing concentrates it,
// and a short exponentially damped trail follows a moving pointer.
pub(crate) fn pointer_light(p:&Painter,body:Rect,radius:f32,pointer:Option<Pos2>) {
    let ctx=p.ctx();
    let down=ctx.input(|i|i.pointer.primary_down());
    edge_light(p,body,radius,pointer,down);
    let b=body.shrink(1.25);
    if b.width().min(b.height())<6. {return;}
    let id=egui::Id::new(("island-light",p.layer_id(),ctx.viewport_id()));
    let motion=crate::bar_layout::animations_enabled() && ctx.style().animation_time>0.;
    let over=pointer.filter(|pt|b.contains(*pt));
    let (down,dt)=ctx.input(|i|(i.pointer.primary_down(),i.stable_dt.min(0.1)));
    let brightness=if motion {ctx.animate_bool_with_time(id.with("fade"),over.is_some(),0.165)} else {u8::from(over.is_some()) as f32};
    if brightness<0.005 {ctx.data_mut(|d|d.remove::<Pos2>(id));return;}
    let stored=ctx.data(|d|d.get_temp::<Pos2>(id));
    let target=over.or(stored).unwrap_or(b.center());
    let prev=stored.unwrap_or(target);
    let lag=if motion{prev.lerp(target,1.-(-dt*22.).exp())}else{target};
    ctx.data_mut(|d|d.insert_temp(id,lag));
    if lag.distance_sq(target)>0.3 {ctx.request_repaint();}
    let press=if motion {ctx.animate_bool_with_time(id.with("press"),down,0.105)} else {u8::from(down) as f32};
    let (extent,height,peak)=light_profile(b.size(),press);
    let lag=target+(lag-target)*(extent*0.45/(lag-target).length().max(0.001)).min(1.);
    let r=(radius-1.).clamp(0.,b.width().min(b.height())*0.5);
    let mut mesh=egui::Mesh::default();
    let left=(lag.x.min(target.x)-extent).max(b.left());
    let right=(lag.x.max(target.x)+extent).min(b.right());
    if left>=right{return;}
    for i in 0..=32 {
        let x=egui::lerp(left..=right,i as f32/32.);
        let dx=(r-(x-b.left()).min(b.right()-x)).max(0.);
        let inset=r-(r*r-dx*dx).max(0.).sqrt();
        for j in 0..=16 {
            let lo=(b.top()+inset).max(target.y.min(lag.y)-height);
            let hi=(b.bottom()-inset).min(target.y.max(lag.y)+height);
            let y=egui::lerp(lo..=hi.max(lo),j as f32/16.);
            let at=|pt:Pos2| (1.-((x-pt.x)/extent).powi(2)-((y-pt.y)/height).powi(2)).max(0.).powi(3);
            let energy=(0.82*at(target)+0.18*at(lag))*brightness;
            let alpha=(peak*energy).round() as u8;
            mesh.colored_vertex(pos2(x,y),Color32::from_rgba_unmultiplied(201,228,255,alpha));
            if i>0 && j>0 {let n=i*17+j;mesh.add_triangle(n-18,n-17,n);mesh.add_triangle(n-18,n,n-1);}
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

/// The reflected edge follows the cursor without increasing the luminance of the label.
/// Sample the true rounded outline, including fractional DPI and vertical controls.
pub(crate) fn edge_light(p:&Painter,b:Rect,r:f32,pointer:Option<Pos2>,pressed:bool){
    let Some(cursor)=pointer else{return;};
    if !b.is_positive() || !b.expand(21.).contains(cursor) || b.width().min(b.height())<3. ||
        crate::settings_theme::windows_colors(p.ctx()).contrast.is_some(){return;}
    let px=1./p.pixels_per_point();
    let b=b.shrink(px*0.8);
    if !b.is_positive(){return;}
    let r=(r-px*0.8).clamp(0.,b.width().min(b.height())*0.5);
    let centers=b.shrink(r);
    let reach=if pressed{19.}else{26.};
    let peak=if pressed{56.}else{36.};
    let mut mesh=egui::Mesh::default();
    let mut line=|pt:Pos2,n:egui::Vec2|{
        let d=cursor-pt;
        let fade=(1.-d.length_sq()/(reach*reach)).clamp(0.,1.).powi(2);
        let v=mesh.vertices.len() as u32;
        let hue=(peak*fade) as u8;
        for (depth,alpha) in [(-px,0),(0.,hue),(1.1*px,hue/3),(2.4*px,0)]{
            mesh.colored_vertex(pt-n*depth,Color32::from_rgba_unmultiplied(211,234,255,alpha));
        }
        if v>=4 {
            for i in v..v+3 {mesh.add_triangle(i-4,i-3,i);mesh.add_triangle(i,i-3,i+1);}
        }
    };
    let corners=[centers.right_top(),centers.right_bottom(),centers.left_bottom(),centers.left_top()];
    for j in 0..4{
        let origin=corners[j];
        let mut normal=egui::Vec2::ZERO;
        for n in 0..=12{
            let a=(j as f32-1.+n as f32/12.)*std::f32::consts::FRAC_PI_2;
            normal=vec2(a.cos(),a.sin());
            line(origin+normal*r,normal);
        }
        let next=corners[(j+1)%4];
        let count=(origin.distance(next)/6.).ceil().max(1.) as usize;
        for n in 1..=count{line(origin.lerp(next,n as f32/count as f32)+normal*r,normal);}
    }
    p.add(egui::Shape::mesh(mesh));
}
pub(crate) fn control_light(c:&crate::paint::Card,b:Rect,r:f32){
    if !c.live {return;}
    let (at,down)=c.ui.input(|i|(i.pointer.hover_pos(),i.pointer.primary_down()));
    edge_light(&c.painter,b,r*c.s,at,down);
}

/// One short travelling compression of the rim, with a smaller return wave.
pub(crate) fn recoil(phase:f32,velocity:f32,position:f32)->f32{
    let speed=(velocity.abs()/1120.).min(1.);
    let travel=if velocity<0.{1.-phase}else{phase};
    let distance=(position-travel.clamp(0.,1.))*5.5;
    let pulse=(-distance*distance).exp();
    let echo=(-((distance+1.55).powi(2))).exp();
    speed*(pulse-0.42*echo)
}
#[test]
fn water_rim_settles_and_reverses(){
    assert_eq!(recoil(1.,0.,0.5),0.);
    assert!(recoil(0.3,1200.,0.3)>recoil(0.3,1200.,0.95));
    assert!((recoil(0.3,1200.,0.4)-recoil(0.7,-1200.,0.4)).abs()<0.001);
    assert!(recoil(0.7,1000.,0.42)<0.);
}
