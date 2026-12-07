//! Jino's meal and end-of-shift reminders use the same pixel expressions as the resident capsule.
use crate::app::ShiftOccasion;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, PixmapMut, Transform};

pub(crate) fn draw(
    pixels: &mut [u8],
    width: usize,
    height: usize,
    scene: ShiftOccasion,
    seconds: f32,
    gaze: [f32; 2],
    reaction: f32,
    reduced_motion: bool,
) {
    let (Ok(w), Ok(h)) = (u32::try_from(width), u32::try_from(height)) else {
        return;
    };
    let Some(mut canvas) = PixmapMut::from_bytes(pixels, w, h) else {
        return;
    };
    canvas.fill(Color::TRANSPARENT);
    let scale = (w as f32/100.).min(h as f32/72.);
    let time = if reduced_motion || !seconds.is_finite() {0.} else {seconds};
    let pulse = if reduced_motion {0.} else {(time*1.7).sin()*1.2};
    let transform = Transform::from_row(scale,0.,0.,scale,(w as f32-100.*scale)/2.,(h as f32-72.*scale)/2.+pulse*scale);
    let mut capsule = |x:f32,y:f32,width:f32,height:f32,tone:u8| {
        let r = height.min(width)*0.5;
        let mut path = PathBuilder::new();
        path.move_to(x+r,y); path.line_to(x+width-r,y);
        path.quad_to(x+width,y,x+width,y+r); path.line_to(x+width,y+height-r);
        path.quad_to(x+width,y+height,x+width-r,y+height);path.line_to(x+r,y+height);
        path.quad_to(x,y+height,x,y+height-r);path.line_to(x,y+r);path.quad_to(x,y,x+r,y);path.close();
        let mut paint=Paint::default();paint.set_color_rgba8(tone,tone,tone,255);
        if let Some(shape)=path.finish(){canvas.fill_path(&shape,&paint,FillRule::Winding,transform,None);}
    };
    capsule(2.,29.,5.,14.,51);capsule(93.,29.,5.,14.,51);
    capsule(9.,11.,82.,50.,150);capsule(10.,12.,80.,48.,26);
    capsule(15.,17.,70.,38.,85);capsule(16.,18.,68.,36.,8);
    let lunch=scene==ShiftOccasion::Lunch;
    let face = match (lunch,reaction>0.1) {(true,true)=>4,(true,false)=>16,(false,true)=>22,(false,false)=>1};
    let gaze=if reduced_motion {[0.,0.]} else {gaze};
    let closed = !reduced_motion && time.rem_euclid(4.4)>4.22;
    let mut ink=Paint::default();
    if reaction>0.1 {ink.set_color_rgba8(255,if lunch {132} else {215},125,255)} else {ink.set_color_rgba8(246,247,248,255)}
    for (side,eye) in crate::dabai_face::expression(face).into_iter().enumerate() {
        let mut path=PathBuilder::new();
        let x=50.+gaze[0].clamp(-1.,1.)*2.;
        let y=36.+gaze[1].clamp(-1.,1.)*2.;
        let lid=if closed {0.16} else {1.};
        for i in 0..=crate::dabai_face::EYE_STEPS {
            let [dx,top,_]=eye.section(side,i);
            if i==0 {path.move_to(x+dx,y+top*lid);} else {path.line_to(x+dx,y+top*lid);}
        }
        for i in (0..=crate::dabai_face::EYE_STEPS).rev() {
            let [dx,_,bottom]=eye.section(side,i);
            path.line_to(x+dx,y+bottom*lid);
        }
        path.close();
        if let Some(outline)=path.finish(){canvas.fill_path(&outline,&ink,FillRule::Winding,transform,None);}
    }
    // tiny-skia paints premultiplied RGBA. The layered-window compositor
    // expects straight colors here and applies output opacity once at upload.
    for texel in canvas.data_mut().chunks_exact_mut(4) {
        let a = u32::from(texel[3]);
        if (1..255).contains(&a) {
            for c in &mut texel[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(
        scene: ShiftOccasion,
        time: f32,
        look: [f32; 2],
        reaction: f32,
        reduced: bool,
    ) -> Vec<u8> {
        let mut rgba = vec![0; 320 * 400 * 4];
        draw(&mut rgba, 320, 400, scene, time, look, reaction, reduced);
        rgba
    }

    #[test]
    fn portraits_have_a_transparent_silhouette_two_eyes_and_an_interactive_pose() {
        for (scene, file) in [
            (ShiftOccasion::Lunch, "lunch"),
            (ShiftOccasion::OffWork, "offwork"),
        ] {
            let idle = render(scene, 0., [0., 0.], 0., false);
            let look = render(scene, 0., [1., 0.], 0., false);
            let tap = render(scene, 0., [0., 0.], 1., false);
            assert_eq!(&idle[..4], &[0; 4]);
            let alpha = |x: usize, y: usize| idle[4 * (320 * y + x) + 3];
            assert_eq!(alpha(160,200),255);
            assert_eq!(alpha(0,0),0);
            assert!(idle.chunks_exact(4).any(|p|p[0]>230 && p[3]>240));
            assert_ne!(idle, look);
            assert_ne!(idle, tap);
            assert_eq!(
                render(scene, 0., [0., 0.], 0., true),
                render(scene, 5., [1., 1.], 0., true)
            );
            if let Some(out) = std::env::var_os("DABAI_SCENE_REVIEW_DIR") {
                let out = std::path::PathBuf::from(out);
                for (suffix, pixels) in [("idle", idle), ("tap", tap)] {
                    image::RgbaImage::from_raw(320, 400, pixels)
                        .unwrap()
                        .save(out.join(format!("{file}-{suffix}.png")))
                        .unwrap();
                }
            }
        }
    }
}
