//! Quiet edges, a paired pixel signature and a single selection colour.
use eframe::egui::{self, pos2, vec2, Color32, Painter, Pos2, Rect, StrokeKind};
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

// A soft local reflection follows the pointer without changing button geometry.
pub(crate) fn bar_light(ui:&egui::Ui,p:&Painter,area:Rect,pointer:Option<Pos2>,color:Color32,motion:bool){
    bar_light_on(ui,p,area,pointer,color,motion,Default::default());
}
pub(crate) fn bar_light_on(ui:&egui::Ui,p:&Painter,area:Rect,pointer:Option<Pos2>,color:Color32,motion:bool,contour:crate::app::Contour){
    if area.size().min_elem()<=4. {return;}
    // The same strip, timing curve and mesh are used in both native windows.
    // Rotate the coordinate system for a side-docked island, not the texture.
    let vertical=area.height()>area.width();
    let local=|p:Pos2| if vertical {pos2(p.y,p.x)} else {p};
    let b=Rect::from_min_max(local(area.min),local(area.max));
    let id=ui.id().with(("bar-reflection",ui.ctx().viewport_id(),vertical));
    let amount=crate::taskbar::light_spring(ui,id.with("fade"),if pointer.is_some(){1.}else{0.},motion).clamp(0.,1.08);
    if amount<=0.002{return;}
    let x=ui.ctx().data_mut(|data|{
        if let Some(pos)=pointer {data.insert_temp(id,local(pos).x);}
        data.get_temp::<f32>(id).unwrap_or(b.center().x).clamp(b.left(),b.right())
    });
    let radius=b.height()*0.5;
    let mut mesh=egui::Mesh::default();
    let steps=48;
    for i in 0..=steps{
        let u=i as f32/steps as f32;
        let dx=(u*2.-1.)*radius*1.72;
        let px=(x+dx).clamp(b.left()+2.,b.right()-2.);
        let d=(px-b.center().x).abs()-(b.width()*0.5-radius);
        let h=((radius-1.).powi(2)-d.max(0.).powi(2)).max(0.).sqrt();
        let rise=if contour.active(){contour.height(px-b.left(),b.width(),radius)}else{0.};
        let power=(u*std::f32::consts::PI).sin().powi(3)*amount*0.39;
        for (j,(dy,a)) in [(-h,0.54),(-h*0.88,0.15),(0.,0.085),(h*0.89,0.17),(h,0.46)].iter().enumerate(){
            let t=if h>0. {0.5*(1.-contour.0[2][3]*dy/h)} else {0.};
            let warp=rise*contour.0[2][3]*t;
            mesh.colored_vertex(local(pos2(px,b.center().y+dy-warp)),crate::paint::alpha(color,power*a));
            if i>0 && j>0 {
                let n=mesh.vertices.len() as u32-1;
                mesh.add_triangle(n-6,n-1,n);
                mesh.add_triangle(n-6,n,n-5);
            }
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

// Hover illumination belongs to the resident strip. The card and every
// intermediate frame on its way back to the strip are deliberately excluded.
pub(crate) fn strip_can_glow(open:bool,progress:f32,expanded_message:bool,body:Rect)->bool{
    !open && !expanded_message && progress.abs()<0.075 && body.size().min_elem()<=46.
}
#[test]
fn island_light_stays_local_and_dim(){
    let b=Rect::from_min_size(Pos2::ZERO,vec2(240.,36.));
    assert!(strip_can_glow(false,0.,false,b));
    assert!(strip_can_glow(false,0.,false,Rect::from_min_size(Pos2::ZERO,vec2(12.,88.))));
    assert!(!strip_can_glow(true,0.,false,b));
    assert!(!strip_can_glow(false,0.15,false,b));
    assert!(!strip_can_glow(false,0.,true,b));
    assert!(!strip_can_glow(false,0.,false,Rect::from_min_size(Pos2::ZERO,vec2(419.,220.))));
}

pub(crate) mod emission;
pub(crate) mod press_light;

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
