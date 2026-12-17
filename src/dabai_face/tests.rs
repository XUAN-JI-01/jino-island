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
    for face in GALLERY {
        let img=render_face(face,Gesture::default());
        if let Some(out)=std::env::var_os("CAPSULE_DESK_SHOTS") {
            let small=render(vec2(47.,30.),1.,face,face,1.,FaceStyle::Eyes {dark:false},Gesture::default());
            small.save(std::path::Path::new(&out).join(format!("jino-small-{face}.png"))).unwrap();
            render(vec2(100.,49.),1.,face,face,1.,FaceStyle::Eyes {dark:false},Gesture::default())
                .save(std::path::Path::new(&out).join(format!("jino-home-eyes-{face}.png"))).unwrap();
        }
        assert!(gallery.insert(NAMES[face]),"duplicate gallery entry {}",NAMES[face]);
        assert_ne!(img,render_face(face,Gesture{look:vec2(1.,-1.),..Default::default()}),"{}",NAMES[face]);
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
        let mut rendered=std::collections::HashSet::new();
        for face in [0,43,44,45,46,47,48,49,50,54,ENGLISH,USB_IN,USB_OUT,PRINTING,PRINTED,PRINT_CANCEL] {
            let frame=render(vec2(39.,24.),1.,face,face,1.,FaceStyle::Eyes{dark},Gesture::default());
            assert!(rendered.insert(frame.into_raw()),"ambiguous control glyph: {}",NAMES[face]);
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
    for size in [vec2(39.,24.), vec2(47.,30.), vec2(210.,98.)] {
        for ppp in [1.,1.25,1.5,2.] {
            for dark in [false,true] {
                let img=render(size,ppp,0,0,1.,FaceStyle::Eyes {dark},Gesture::default());
                let lit=|x,y| img.get_pixel(x,y)[3]>200;
                let (w,h)=img.dimensions();
                let (x,y)=(0..h).flat_map(|y|(0..w/2).map(move|x|(x,y)))
                    .find(|&(x,y)|lit(x,y)).expect("left eye must be visible");
                let cols=runs((0..w).map(|i|lit(i,y)));
                let rows=runs((0..h).map(|i|lit(x,i)));
                if size==vec2(47.,30.) && ppp==1. { assert_eq!(rows,[2;5]); }
                assert_eq!(cols.len(),4,"two separate columns in each eye at {size:?} × {ppp}");
                assert_eq!(rows.len(),5,"five separated rows at {size:?} × {ppp}");
                assert!(cols.iter().chain(&rows).all(|width|*width==rows[0]));
            }
        }
    }
}

#[test]
fn gaze_and_eyelids_only_change_eye_cells_in_every_source_drawing() {
    for id in GALLERY {
        let rest=CellPose::new(id,Vec2::ZERO,[0.;2],0.,0.);
        for moved in [
            CellPose::new(id,vec2(-1.,0.55),[0.;2],0.,0.),
            CellPose::new(id,vec2(0.8,-1.),[0.83,0.56],0.65,0.),
            CellPose::new(id,Vec2::ZERO,[1.;2],0.,1.),
        ] {
            for y in 0..10 {
                for x in 0..15 {
                    let shifted=moved.eyes.iter().any(|&[l,t,r,b]| {
                        let (dx,dy)=moved.shift;
                        (l..=r).contains(&((x as i8-dx) as u8)) && (t..=b).contains(&((y as i8-dy) as u8))
                    });
                    if rest.pattern[y][x]>b'1' || !shifted && !rest.eyes.iter().any(|&[l,t,r,b]|
                        (l..=r).contains(&(x as u8)) && (t..=b).contains(&(y as u8))) {
                        assert_eq!(rest.pixel(x,y,false),moved.pixel(x,y,false),"{} ({x},{y})",NAMES[id]);
                    }
                }
            }
        }
    }
    let rest=CellPose::new(0,Vec2::ZERO,[0.;2],0.,0.);
    let right=CellPose::new(0,vec2(1.,0.),[0.;2],0.,0.);
    assert_eq!(right.shift,(1,0));
    for y in 0..10 {for x in 0..15 {
        let c=right.pixel(x,y,false);
        assert!(c.a()==0 || (c.r()==c.g() && c.g()==c.b()));
    }}
    let closing=CellPose::new(0,Vec2::ZERO,[0.78,0.53],0.,0.);
    assert!(closing.pixel(3,3,false).a()<closing.pixel(9,3,false).a());
    assert_eq!(closing.pixel(3,4,false),rest.pixel(3,4,false));
}

#[test]
fn resident_dot_preview_for_each_direction_and_lid_phase() {
    let Some(path)=std::env::var_os("JINO_GAZE_SHOTS") else {return;};
    let path=std::path::PathBuf::from(path);
    std::fs::create_dir_all(&path).unwrap();
    for id in [0,13,20,PRINT_CANCEL] {
        for step in 0..84 {
            let t=step as f64*0.06;
            let gaze=vec2(((t*std::f64::consts::TAU/4.98).sin()*0.95) as f32,
                ((t*std::f64::consts::TAU/4.98).sin()*0.24) as f32);
            let phase=t+(id%8) as f64*0.42;
            let gesture=Gesture{look:gaze,time:Some(t),blink:blink_clock(phase,false).amount,
                other_blink:Some(blink_clock(phase-0.026,false).amount),..Default::default()};
            render(vec2(47.,30.),3.,id,id,1.,FaceStyle::Eyes{dark:false},gesture)
                .save(path.join(format!("face-{id}-{step:02}.png"))).unwrap();
        }
        for (name,look) in [("left",vec2(-1.,0.)),("center",Vec2::ZERO),("right",vec2(1.,0.))] {
            render(vec2(47.,30.),1.,id,id,1.,FaceStyle::Eyes{dark:false},Gesture{look,..Default::default()})
                .save(path.join(format!("face-{id}-{name}.png"))).unwrap();
        }
    }
}

#[test]
fn expression_actions_use_solid_cells_through_each_transition() {
    use std::collections::HashSet;
    for (from,to) in [(0,6),(6,4),(4,7),(7,13),(13,0)] {
        let mut snapshots=HashSet::new();
        for n in 0..31 {
            let pose=MatrixPose{from,to,mix:n as f32/30.,blink:[0.;2],press:0.,peek:0.,gaze:Vec2::ZERO,time:Some(f64::from(n)*0.04)};
            let mut image=Vec::new();
            pose.dots(Rect::from_min_size(Pos2::ZERO,vec2(60.,40.)),1.,1.,false,|r,c|{
                assert_eq!(c.a(),255);
                assert!((r.width()-r.height()).abs()<0.00001);
                image.push((r.min.x as i32,r.min.y as i32,c.to_array()));
            });
            assert!(!image.is_empty());
            snapshots.insert(image);
        }
        assert!(snapshots.len()>=7,"{} -> {}",NAMES[from],NAMES[to]);
    }
    for id in [0,4,6,7,13,18,22,32] {
        let p=CellPose::new(id,Vec2::ZERO,[0.;2],0.,0.);
        let mut frames=HashSet::new();
        for i in 0..50 {
            let action=Lights::new(id,Some(f64::from(i)*0.06));
            let pixels=(0..150).map(|i|action.pixel(&p,i%15,i/15,false).to_array()).collect::<Vec<_>>();
            assert!(pixels.iter().all(|p|p[3]==0||p[3]==255));
            frames.insert(pixels);
        }
        assert!(frames.len()>1,"{}",NAMES[id]);
    }
}

#[test]
fn expression_sequence_preview() {
    let Some(path)=std::env::var_os("JINO_ACTION_SHOTS") else{return;};
    let path=std::path::PathBuf::from(path);
    std::fs::create_dir_all(&path).unwrap();
    for (from,to) in [(0,0),(0,6),(6,4),(4,7),(7,13)] {
        for i in 0..64 {
            let t=f64::from(i)*0.06;
            let mix=(t as f32/1.1).clamp(0.,1.);
            let lids=blink_clock(t,false);
            let gesture=Gesture{time:Some(t),blink:lids.amount,other_blink:Some(blink_clock(t-0.026,false).amount),..Default::default()};
            render(vec2(47.,30.),3.,from,to,mix,FaceStyle::Eyes{dark:false},gesture)
                .save(path.join(format!("action-{to}-{i:02}.png"))).unwrap();
        }
    }
}

#[test]
fn every_gallery_pair_has_a_solid_intermediate_pose_and_exact_endpoints() {
    let pose=|from,to,mix|MatrixPose{from,to,mix,blink:[0.;2],gaze:Vec2::ZERO,press:0.,peek:0.,time:None};
    let rest:Vec<_>=GALLERY.iter().map(|&id|pose(id,id,1.).colors(false)).collect();
    for (i,&from) in GALLERY.iter().enumerate(){for (j,&to) in GALLERY.iter().enumerate(){
        if i==j {continue;}
        assert_eq!(pose(from,to,0.).colors(false),rest[i]);
        assert_eq!(pose(from,to,1.).colors(false),rest[j]);
        let mut distinct=false;
        for phase in [0.15,0.31,0.45,0.60,0.78,0.9]{
            let frame=pose(from,to,phase).colors(false);
            assert!(frame.iter().any(|c|c.a()==255) && frame.iter().all(|c|matches!(c.a(),0|255)));
            distinct|=frame!=rest[i] && frame!=rest[j];
        }
        assert!(distinct,"{} to {}",NAMES[from],NAMES[to]);
    }}
}
#[test]
fn gallery_motion_sheet() {
    let Some(dir)=std::env::var_os("JINO_ALL_SHOTS") else{return;};
    let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
    for (i,&to) in GALLERY.iter().enumerate(){
        let from=GALLERY[(i+GALLERY.len()-1)%GALLERY.len()];
        let mut img=image::RgbaImage::new(15*48,10);
        for n in 0..48 {
            let time=f64::from(n)/18.;
            let mix=crate::anim::smoothstep(0.,1.,(time/morph_seconds(to)) as f32);
            let pose=MatrixPose{from,to,mix,blink:[0.;2],gaze:Vec2::ZERO,press:0.,peek:0.,time:Some(time)};
            for (j,color) in pose.colors(false).into_iter().enumerate(){
                img.put_pixel(n*15+(j%15) as u32,(j/15) as u32,image::Rgba(color.to_array()));
            }
        }
        img.save(dir.join(format!("{from}-{to}.png"))).unwrap();
    }
}

#[test]
fn every_face_retains_two_visible_eyes_during_gaze_and_blinks() {
    let mut unique=std::collections::HashSet::new();
    for id in GALLERY {
        let index=atlas::PATTERN_IDS[id];
        assert!(unique.insert(atlas::PATTERNS[index]), "{}", NAMES[id]);
        for gaze in [Vec2::ZERO,vec2(-1.,0.8),vec2(1.,-1.),vec2(0.,1.),vec2(-1.,0.)] {
            for lid in [0.,0.45,0.75,1.] {
                let pose=CellPose::new(id,gaze,[lid,lid],0.,0.);
                for [l,t,r,b] in pose.eyes {
                    let count=(t..=b).flat_map(|y| (l..=r).map(move |x|(x,y)))
                        .filter(|&(x,y)|pose.pixel((x as i8+pose.shift.0) as usize,(y as i8+pose.shift.1) as usize,false).a()==255).count();
                    assert!(count>0, "{} {gaze:?} lid {lid}",NAMES[id]);
                }
            }
        }
    }
}

#[test]
fn music_resident_quiet_holds_and_fixed_headphones() {
    let mut pet = crate::pet::Pet::default();
    let mut last_cue = -100.;
    let mut active = false;
    let mut cues = 0;
    let mut blinks = 0;
    let mut blinking = false;
    let colors = |g: Gesture| MatrixPose {
        from: 0, to: 13, mix: 1., blink: [g.blink, g.other_blink.unwrap_or(0.)],
        gaze: g.look, press: 0., peek: 0., time: g.time,
    }.colors(false);
    let base = colors(Gesture::default());
    let gold = Color32::from_rgb(255,219,98);
    for frame in 0..(240 * 30) {
        let t = f64::from(frame) / 30.;
        pet.step(crate::pet::PetState::Music, 1./30., true);
        let g = listening_gesture(Gesture { other_blink: Some(0.), ..Default::default() }, pet.music_eyes().unwrap());
        let pixels = colors(g);
        for (before, after) in base.iter().zip(pixels.iter()) {
            assert_eq!(*before == gold, *after == gold, "headphones changed at {t}");
        }
        let changed = pixels != base;
        if changed && !active {
            assert!(t - last_cue >= 16., "too many eye cues at {t}");
            last_cue = t;
            cues += 1;
        }
        active = changed;
        let lid = lid_clock(t, false, true);
        if lid.active && !blinking { blinks += 1; }
        blinking = lid.active;
    }
    assert_eq!(cues, 12);
    assert!((37..=38).contains(&blinks));
}

#[test]
fn capsule_grid_is_even_and_solid_at_fractional_dpi() {
    for ppp in [1., 1.25, 1.5, 1.75, 2.] {
        for x in [0., 0.37, 0.9] {
            let b = Rect::from_min_size(Pos2::new(x, x), vec2(47.,30.));
            let g = DotGrid::fit(b, 47./57., ppp).unwrap();
            assert!(g.side >= 2.);
            for row in 0..10 {
                for col in 0..15 {
                    let r = g.cell(col,row);
                    assert!(b.expand(0.001).contains_rect(r));
                    assert!((r.width()*ppp-g.side).abs()<0.001);
                    let v = (r.min - g.cell(0,0).min)*ppp;
                    assert!((v-vec2(col as f32,row as f32)*g.pitch).length()<0.001);
                }
            }
        }
    }
}

#[test]
fn compact_lights_keep_uniform_gaps_and_safe_margins() {
    for scale in [1.,1.1,1.25,1.5,1.75,2.] {
        let size=vec2(42.,27.);
        let g=DotGrid::fit(Rect::from_min_size(Pos2::ZERO,size),42./57.,scale).unwrap();
        for i in 1..10 {
            let gap=(g.cell(2,i).top()-g.cell(2,i-1).bottom())*scale;
            assert!((gap-0.7).abs()<0.001);
        }
        assert!(g.cell(14,9).bottom()<=size.y+0.001);
        if let Some(path)=std::env::var_os("CAPSULE_DESK_SHOTS"){
            for face in [0,13,20,PRINT_CANCEL] {
                render(size,scale,face,face,1.,FaceStyle::Eyes{dark:false},Gesture::default())
                  .save(std::path::Path::new(&path).join(format!("led-{face}-{}.png",(scale*100.).round() as i32))).unwrap();
            }
        }
    }
}

#[test]
fn payroll_lattice_keeps_both_eyes_at_fractional_dpi() {
    for scale in [1., 1.25, 1.5, 2.] {
        for height in [14., 17.] {
            let size = vec2(28., height);
            let bounds = Rect::from_min_size(pos2(0.37, 0.23), size);
            let grid = DotGrid::compact(bounds, scale);
            for row in 0..10 {
                for col in 0..15 {
                    let cell = grid.cell(col, row);
                    assert!(bounds.contains_rect(cell));
                    if row > 0 {
                        let delta = cell.center().y - grid.cell(col, row-1).center().y;
                        assert!((delta * scale - grid.pitch).abs() < 0.001);
                    }
                }
            }
            for face in [0, 14, 22] {
                for blink in [0., 0.5, 1.] {
                    let img = render(size, scale, face, face, 1., FaceStyle::Progress,
                        Gesture { blink, ..Default::default() });
                    for half in [false,true] {
                        assert!(img.enumerate_pixels().any(|(x,_,p)|
                            (x < img.width()/2) == half && p[3] > 135 && p[0] < 100));
                    }
                }
            }
        }
    }
}
