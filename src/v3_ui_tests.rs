#[test]
fn capsule_desk_gestures_reach_every_live_portrait_without_taking_its_clicks() {
    use crate::{app::PAYROLL_PAGE,dabai_gestures::Surface};
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    if !crate::bar_layout::animations_enabled() {return;}
    for surface in [Surface::Resident,Surface::Home,Surface::Payroll] {
        let mut h=H::new();
        h.app.settings.pet=true;
        h.app.settings.skin=crate::model::Skin::Classic;
        h.app.settings.island_shape=crate::model::IslandShape::Pill;
        let id=match surface {
            Surface::Resident=>("card",true,"dabai-pet-touch"),
            Surface::Home=>{
                h.app.show_page(1);
                h.app.choose_tab(&crate::dabai::Tab::Home);
                ("card-drag",true,"home-dabai")
            }
            Surface::Payroll=>{
                h.app.settings.visible_pages[PAYROLL_PAGE]=true;
                h.app.settings.dabai.payroll.monthly=7200.;
                h.app.show_page(PAYROLL_PAGE);
                ("card",true,"payroll-dabai")
            }
        };
        if surface!=Surface::Resident { h.app.forced_open_until=20.; }
        for _ in 0..72 {h.frame(Vec::new());}
        let center=h.ctx.read_response(egui::Id::new(id)).unwrap().rect.center();
        for dx in [-17.,-17.,17.,-17.,17.,-17.] {
            let point=center+egui::vec2(dx,0.);
            h.cursor=Some(point);
            h.frame(vec![egui::Event::PointerMoved(point)]);
        }
        assert_eq!(h.app.dabai.gestures.reaction_face(h.t),Some(crate::dabai_face::DIZZY),"{id:?}");
        assert!(!h.app.dragging_position());
        // A resident click opens Home. Subsequent clicks belong to the Home
        // portrait at its new location once the card finishes expanding.
        let tap_at=if surface==Surface::Resident {
            h.click(center);
            assert!(h.app.open && h.app.desk.view==View::Home);
            h.app.forced_open_until=h.t+5.;
            for _ in 0..70 {h.frame(Vec::new());}
            h.ctx.read_response(egui::Id::new(("card-drag",true,"home-dabai"))).unwrap().rect.center()
        } else {center};
        for _ in 0..4 { h.click(tap_at); }
        assert_eq!(h.app.dabai.gestures.reaction_face(h.t),Some(crate::dabai_face::ANGRY),"{id:?}");
    }
}

#[test]
fn capsule_desk_v3_face_opens_home_and_launches_the_selected_app() {
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.preview_textures=Some(Default::default());
    h.app.settings.skin=crate::model::Skin::GlassDark;
    h.app.settings.pet=true;
    h.app.settings.dabai.home_enabled=true;
    h.app.settings.dabai.auto_edge=false;
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    for _ in 0..90 { h.frame(vec![]); }
    let pet_x=h.region.center().x+h.app.resident.position(crate::bar_layout::PET);
    h.hover(egui::pos2(pet_x,h.region.center().y),1.4);
    assert!(h.app.open);
    assert_eq!(h.app.desk.view,View::Home);
    let mut raster=crate::preview_raster::Raster::new(WIN_W as usize,WIN_H as usize);
    h.app.forced_open_until=h.t+6.0;
    capture(&mut h,&mut raster,"v3-home.png");
    h.click_text("计算器");
    assert!(h.cmds.iter().any(|cmd|matches!(cmd,crate::app::Cmd::Open(path) if path.ends_with("calc.exe"))));
    h.app.choose_tab(&crate::dabai::Tab::Controls);
    h.app.dabai.controls=crate::control_page::State::preview(true,false,&[
        ("internal","显示器 1 · 内置屏幕",Some(64),false),("desk","显示器 2 · 桌面显示器",Some(30),false),("projector","显示器 3 · 投影仪",Some(100),true),
    ],true);
    capture(&mut h,&mut raster,"v3-controls.png");
    for label in ["音量","亮度","WLAN","蓝牙","Clash Verge"] {
        assert!(h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains(label))),"missing {label}");
    }
    h.click_text("全部屏幕");
    capture(&mut h,&mut raster,"v3-controls-display-picker.png");
    h.click_text("显示器 2 · 桌面显示器");
    assert_eq!(h.app.settings.dabai.brightness_target.as_deref(),Some("desk"));
}

#[test]
fn capsule_desk_v301_home_face_on_glass_and_gestures() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.preview_textures = Some(Default::default());
    h.app.settings.skin = crate::model::Skin::GlassDark;
    h.app.settings.island_shape = crate::model::IslandShape::Pill;
    h.app.settings.dabai.auto_edge = false;
    h.app.show_page(1);
    h.app.choose_tab(&crate::dabai::Tab::Home);
    h.app.forced_open_until = 25.0;
    for _ in 0..75 { h.frame(Vec::new()); }
    let hit = h.ctx.read_response(egui::Id::new(("card-drag", true, "home-dabai"))).unwrap().rect;
    let mut painted = Rect::NOTHING;
    for item in &h.shapes {
        let bounds = item.shape.visual_bounding_rect();
        if !bounds.is_positive() || !hit.contains_rect(bounds) { continue; }
        assert!(!matches!(&item.shape, egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default()),
            "the portrait must scale as geometry");
        assert!(!matches!(&item.shape, egui::Shape::Rect(r) if r.rect.width() > 90.0 && r.rect.height() > 42.0),
            "the portrait must sit directly on the glass");
        painted = painted.union(bounds);
    }
    assert!(painted.width() > hit.width() * 0.50 && (painted.center().x - hit.center().x).abs() < hit.width() * 0.10,
        "the eyes should be large and centered, got {painted:?} within {hit:?}");
    let mut raster = crate::preview_raster::Raster::new(WIN_W as usize, WIN_H as usize);
    let save = |h: &mut H, raster: &mut crate::preview_raster::Raster, name: &str| {
        let Some(dir) = std::env::var_os("CAPSULE_DESK_SHOTS") else { return };
        raster.update_textures(&std::mem::take(h.preview_textures.as_mut().unwrap()));
        raster.buf.fill([0.0; 4]);
        raster.draw(&h.ctx.tessellate(h.shapes.clone(), 1.0), 1.0);
        let image = image::RgbaImage::from_raw(WIN_W as u32, WIN_H as u32, transparent_rgba(raster)).unwrap();
        let left = ((WIN_W - crate::app::PW) / 2.0 - 9.0) as u32;
        let shot = image::imageops::crop_imm(&image, left, 0, crate::app::PW as u32 + 18,
            h.app.expanded_height() as u32 + 12).to_image();
        shot.save(std::path::Path::new(&dir).join(name)).unwrap();
    };
    save(&mut h, &mut raster, "v301-home-idle.png");
    let point = hit.center() + egui::vec2(34.0, -5.0);
    h.hover(point, 0.35);
    let greeting = h.app.dabai.home.greeting_face().expect("approach the portrait");
    h.hover(point, 1.5);
    assert_eq!(h.app.dabai.home.greeting_face(), Some(greeting));
    h.hover(egui::pos2(hit.left() - 12.0, point.y), 0.25);
    assert_eq!(h.app.dabai.home.greeting_face(), None);
    h.hover(point, 0.35);
    h.click(point);
    assert_eq!(h.app.face_index(), 3, "one tap winks");
    h.hover(point, 0.5);
    save(&mut h, &mut raster, "v301-home-tap.png");
    // A new double tap after the earlier single still pairs its two releases.
    h.click(point);
    h.click(point);
    assert_eq!(h.app.face_index(), 20, "a double tap hugs the heart");
    h.hover(point, 0.5);
    save(&mut h, &mut raster, "v301-home-heart.png");
    let button = |pressed| egui::Event::PointerButton {
        pos: point, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
    };
    h.frame(vec![button(true)]);
    h.hover(point, 0.55);
    save(&mut h, &mut raster, "v301-home-press.png");
    h.frame(vec![button(false)]);
    assert!(h.app.open && !h.app.dragging_position());
    h.app.choose_tab(&crate::dabai::Tab::Controls);
    assert!(h.app.dabai.home.greeting_face().is_none());
}

#[test]
fn capsule_desk_v3_jimeng_collapses_to_a_stable_device_pixel() {
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for scale in [1.0,1.25,1.5,2.0] {
        let mut h=H::new();
        h.ctx.set_pixels_per_point(scale);
        h.app.settings.dabai.jimeng_enabled=true;
        h.app.settings.dabai.jimeng_pinned=true;
        h.app.dabai.jimeng.last=Some(std::time::Instant::now());
        h.app.dabai.jimeng.balance=Some(1053.0);
        h.app.settings.dabai.auto_edge=false;
        for _ in 0..75 { h.frame(vec![]); }
        let logo=crate::quota_ui::jimeng_texture(&h.ctx).unwrap().id();
        let pixel=|h:&H|h.shapes.iter().find_map(|s|match &s.shape {
            egui::Shape::Mesh(m) if m.texture_id==logo=>Some((m.calc_bounds().left()*scale).round() as i32),
            _=>None,
        });
        let initial=pixel(&h).expect("resident icon");
        h.app.choose_tab(&crate::dabai::Tab::Home);
        h.app.open=true;
        h.app.forced_open_until=h.t+1.;
        for _ in 0..48 { h.frame(vec![]); }
        assert!(pixel(&h).is_none(),"resident icon should be hidden in Home");
        h.app.forced_open_until=0.;
        let mut samples=0;
        for _ in 0..120 {
            h.frame(vec![]);
            if let Some(left)=pixel(&h) {
                samples+=1;
                assert_eq!(left,initial,"icon shifted at scale {scale} after collapse");
            }
        }
        assert!(samples>20);
        let tie=(210.5+(18_f32*scale).round()/2.)/scale;
        let left=|x|crate::quota_ui::resident_logo_rect(egui::pos2(x,15.),18.,scale).left();
        assert_eq!(left(tie-0.0001),left(tie+0.0001),"half-pixel tie at {scale}");
    }
}

#[test]
fn capsule_desk_v3_avoidance_works_independently_of_idle_hiding() {
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.dabai.auto_edge=false;
    h.app.settings.browser_minimal=true;
    h.app.settings.island_lyrics=true;
    h.browser_at_top=Some(true);
    for _ in 0..80 {h.frame(vec![]);}
    assert!(h.app.effective_minimal());
    h.browser_at_top=Some(false);
    for _ in 0..80 {h.frame(vec![]);}
    assert!(!h.app.effective_minimal());
    assert!(crate::avoidance::same_app(r"\\?\D:\Apps\Editor.exe","d:/apps/EDITOR.EXE"));
    assert!(crate::avoidance::same_app(r"\\?\UNC\server\apps\Editor.exe",r"\\server\apps\EDITOR.EXE"));
    assert!(!crate::avoidance::same_app(r"C:\Editor.exe",r"D:\Editor.exe"));
}


#[test]
fn capsule_desk_v3_expression_gallery_reflows_its_actual_artwork() {
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    let mut counts=Vec::new();
    for width in [320.,640.,960.] {
        let draw=|h:&mut H|h.ctx.run(egui::RawInput{
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(width,4200.))),
            ..Default::default()
        },|ctx|{egui::CentralPanel::default().show(ctx,|ui|h.app.expression_gallery(ui));});
        let _=draw(&mut h);
        let output=draw(&mut h);
        let mut art = Vec::new();
        for item in &output.shapes {
            let tile = item.clip_rect;
            if !(30.0..=65.1).contains(&tile.width()) || (tile.aspect_ratio()-67./40.).abs() >= 0.10
                || !tile.intersects(item.shape.visual_bounding_rect()) {
                continue;
            }
            assert!(!matches!(&item.shape, egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default()));
            assert!(!matches!(&item.shape, egui::Shape::Rect(rect) if rect.brush.is_some()));
            if !art.contains(&tile) { art.push(tile); }
        }
        assert_eq!(art.len(),crate::dabai_face::GALLERY.len(),"faces at width {width}");
        let row:Vec<_>=art.iter().filter(|r|(r.center().y-art[0].center().y).abs()<2.).collect();
        assert!((width-row.last().unwrap().right()-row[0].left()).abs()<6.,"unequal outside margins at {width}");
        assert!(art.iter().all(|r|r.left()>0.&&r.right()<width));
        counts.push(row.len());
    }
    assert!(counts.windows(2).all(|w|w[1]>w[0]),"rendered columns {counts:?}");
}

#[test]
fn capsule_desk_v3_resident_credit_labels_show_only_significant_tenths() {
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.dabai.auto_edge=false;
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.skin=crate::model::Skin::GlassDark;
    h.app.settings.dabai.jimeng_enabled=true;
    h.app.settings.dabai.jimeng_pinned=true;
    h.app.dabai.jimeng.last=Some(std::time::Instant::now());
    h.preview_textures=Some(Default::default());
    let mut raster=crate::preview_raster::Raster::new(WIN_W as usize,WIN_H as usize);
    for (points,expected,shot) in [(994.0,"994","v3-points.png"),(994.5,"994.5",""),(1000.0,"1k",""),(3331.61,"3.3k","")] {
        h.app.dabai.jimeng.balance=Some(points);
        capture_at(&mut h,&mut raster,shot,None);
        let labels=h.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text()),_=>None}).collect::<Vec<_>>();
        assert!(labels.contains(&expected),"{points} did not paint {expected}");
        assert!(!labels.contains(&"994.0") && !labels.contains(&"1.0k"));
    }
}
