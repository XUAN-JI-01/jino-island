use super::*;
use crate::preview_raster::Raster;
use eframe::egui::{self, pos2};
use image::RgbaImage;

fn render(size: Vec2, ppp: f32, from: usize, to: usize, mix: f32, style: FaceStyle, gesture: Gesture) -> RgbaImage {
    let ctx = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, size);
    let mut input = egui::RawInput { screen_rect: Some(rect), ..Default::default() };
    input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(ppp);
    let frame = ctx.run(input, |ctx| {
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("face")));
        draw(&painter, rect, from, to, mix, style, gesture);
    });
    rasterize(&ctx, frame, size, ppp)
}

fn rasterize(ctx: &egui::Context, frame: egui::FullOutput, size: Vec2, ppp: f32) -> RgbaImage {
    let primitives = ctx.tessellate(frame.shapes, ppp);
    for prim in &primitives {
        let egui::epaint::Primitive::Mesh(mesh) = &prim.primitive else { panic!("unexpected custom rendering") };
        assert_eq!(mesh.texture_id, egui::TextureId::default(), "a face must not sample a sprite sheet");
        assert!(mesh.is_valid() && mesh.vertices.iter().all(|v| v.pos.is_finite()));
    }
    let mut raster = Raster::new((size.x * ppp).round() as usize, (size.y * ppp).round() as usize);
    raster.update_textures(&frame.textures_delta);
    raster.draw(&primitives, ppp);
    RgbaImage::from_fn(raster.w as u32, raster.h as u32, |x, y| {
        let p = raster.buf[y as usize * raster.w + x as usize];
        let [r, g, b, a] = p.map(|v| (v.clamp(0., 1.) * 255.).round() as u8);
        image::Rgba(Color32::from_rgba_premultiplied(r, g, b, a).to_srgba_unmultiplied())
    })
}

fn solid_bounds(image: &RgbaImage) -> Rect {
    let mut bounds = Rect::NOTHING;
    for (x, y, pixel) in image.enumerate_pixels() {
        if pixel[3] >= 215 {
            bounds.extend_with(pos2(x as f32, y as f32));
        }
    }
    bounds
}

#[test]
fn standalone_eyes_keep_the_center_clear_in_both_palettes() {
    for dark in [false, true] {
        let img = render(vec2(114.,54.),1.,0,0,1.,FaceStyle::Eyes { dark },Gesture::default());
        assert_eq!(img.get_pixel(57,27)[3],0);
        let lit: Vec<_> = img.pixels().filter(|p|p[3]>230).collect();
        assert!(!lit.is_empty());
        assert!(lit.iter().all(|p|if dark {p[0]<60} else {p[0]>210}));
        if let Some(out) = std::env::var_os("CAPSULE_DESK_SHOTS") {
            img.save(std::path::Path::new(&out).join(format!("eyes-only-{dark}.png"))).unwrap();
        }
    }
}

#[test]
fn jino_pixel_expressions_keep_the_faceplate_and_respond_to_input() {
    let size=vec2(200.,108.);
    let render_face = |face,g| render(size,1.,face,face,1.,FaceStyle::Robot,g);
    let idle=render_face(0,Gesture::default());
    assert_eq!(idle.get_pixel(0,0)[3],0);
    assert!(idle.get_pixel(100,54)[0]<30 && idle.get_pixel(100,54)[3]>240);
    assert_ne!(idle,render_face(0,Gesture{blink:1.,..Default::default()}));
    assert_ne!(idle,render_face(0,Gesture{look:vec2(1.,-1.),..Default::default()}));
    let mut gallery=std::collections::HashSet::new();
    for face in 0..NAMES.len() {
        let img=render_face(face,Gesture::default());
        if let Some(out)=std::env::var_os("CAPSULE_DESK_SHOTS") {
            let small=render(vec2(47.,28.),1.,face,face,1.,FaceStyle::Eyes {dark:false},Gesture::default());
            small.save(std::path::Path::new(&out).join(format!("jino-small-{face}.png"))).unwrap();
            render(vec2(100.,49.),1.,face,face,1.,FaceStyle::Eyes {dark:false},Gesture::default())
                .save(std::path::Path::new(&out).join(format!("jino-home-eyes-{face}.png"))).unwrap();
        }
        assert!(gallery.insert(img.as_raw().clone()),"duplicate {}",NAMES[face]);
        if let Some(out)=std::env::var_os("CAPSULE_DESK_SHOTS") {
            img.save(std::path::Path::new(&out).join(format!("jino-face-{face}.png"))).unwrap();
        }
    }
}

#[test]
fn capsule_desk_dabai_face_schedules_only_visible_blink_frames() {
    let mut blinked = false;
    let mut asleep = 0;
    for n in 0..600 {
        let frame = blink_clock(n as f64 / 60., false);
        let lid = frame.amount;
        let next = frame.next.as_secs_f64();
        assert!((0.0..=1.).contains(&lid) && next.is_finite() && next > 0.);
        if lid > 0.95 {
            blinked = true;
        }
        if next > 0.25 {
            asleep += 1;
            assert_eq!(lid, 0.);
        }
    }
    assert!(blinked && asleep > 500);
}

#[test]
fn idle_blinks_survive_late_frames_and_long_uptimes() {
    for napping in [false, true] {
        let mut time = 86_400.0;
        let mut peaks = Vec::new();
        let mut peak = 0_f32;
        let mut frames = 0;
        while time < 86_580. {
            let frame = blink_clock(time, napping);
            if frame.active {
                peak = peak.max(frame.amount);
            } else if peak > 0. {
                peaks.push(peak);
                peak = 0.;
            }
            // An otherwise idle window can deliver each requested frame 32 ms late.
            time += frame.next.as_secs_f64() + 0.032;
            frames += 1;
        }
        if napping {
            assert!((12..=14).contains(&peaks.len()));
            assert!(peaks.iter().all(|p| *p > 0.98));
        } else {
            assert!((39..=42).contains(&peaks.iter().filter(|p| **p > 0.98).count()));
            assert!(peaks.iter().any(|p| (0.78..0.90).contains(p)), "occasional softer second blink");
        }
        assert!(frames < 520, "the face must sleep between gestures");
    }
}


#[test]
fn tap_animates_through_distinct_intermediate_eye_poses() {
    let pose = |mix, press| render(vec2(200.,108.),1.,0,20,mix,FaceStyle::Eyes { dark:false },
        Gesture { press, ..Default::default() });
    let frames: std::collections::HashSet<_> = [0.,0.25,0.50,0.75,1.].into_iter()
        .map(|t| pose(t,0.).into_raw()).collect();
    assert_eq!(frames.len(),5);
    assert_ne!(pose(0.5,0.),pose(0.5,1.));
}

#[test]
fn control_cues_keep_distinct_silhouettes_at_resident_size() {
    for dark in [false,true] {
        let mut silhouettes = std::collections::HashSet::new();
        for face in [0,5,6,7,8,10,12,14,25,28,29,40].into_iter().chain(43..NAMES.len()) {
            let frame=render(vec2(39.,24.),1.,face,face,1.,FaceStyle::Eyes{dark},Gesture::default());
            let silhouette:Vec<_>=frame.pixels().map(|p|p[3]>100).collect();
            assert!(silhouettes.insert(silhouette),"ambiguous resident glyph: {}",NAMES[face]);
        }
    }
}


#[test]
fn neutral_eyes_have_two_columns_of_five_separate_square_leds_at_each_dpi() {
    fn runs(values: impl Iterator<Item=bool>) -> Vec<usize> {
        let mut lengths=Vec::new();
        let mut width=0;
        for on in values.chain(std::iter::once(false)) {
            if on { width+=1; }
            else if width>0 { lengths.push(width); width=0; }
        }
        lengths
    }
    for size in [vec2(39.,24.), vec2(47.,28.), vec2(210.,98.)] {
        for ppp in [1.,1.25,1.5,2.] {
            for dark in [false,true] {
                let img=render(size,ppp,0,0,1.,FaceStyle::Eyes {dark},Gesture::default());
                let lit=|x,y| img.get_pixel(x,y)[3]>200;
                let (w,h)=img.dimensions();
                let (x,y)=(0..h).flat_map(|y|(0..w/2).map(move|x|(x,y)))
                    .find(|&(x,y)|lit(x,y)).expect("left eye must be visible");
                let cols=runs((0..w).map(|i|lit(i,y)));
                let rows=runs((0..h).map(|i|lit(x,i)));
                assert_eq!(cols.len(),4,"two separate columns in each eye at {size:?} × {ppp}");
                assert_eq!(rows.len(),5,"five separated rows at {size:?} × {ppp}");
                assert!(cols.iter().chain(&rows).all(|width|*width==rows[0]));
            }
        }
    }
}
