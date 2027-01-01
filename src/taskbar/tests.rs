use super::*;

fn pin(path: &str) -> Shortcut {
    Shortcut {
        label: "app".into(),
        target: path.into(),
    }
}
fn win(handle: isize, path: &str) -> Window {
    Window {
        path: path.into(),
        handle,
        pid: handle as u32,
    }
}
#[test]
fn upgrade_is_opt_in_and_preserves_home_order() {
    let mut old: crate::dabai::Preferences =
        serde_json::from_str(r#"{"home_apps":[{"label":"编辑器","target":"C:/test.exe"}]}"#)
            .unwrap();
    assert!(!old.taskbar.enabled);
    old.taskbar.enabled = true;
    old.taskbar.size = 2;
    old.taskbar.fold = true;
    let bytes = serde_json::to_vec(&old).unwrap();
    assert_eq!(
        serde_json::from_slice::<crate::dabai::Preferences>(&bytes).unwrap(),
        old
    );
}
#[test]
fn matching_groups_windows_without_moving_their_launcher() {
    let pins = [pin("D:/tools/my.lnk"), pin("D:/other/paint.exe")];
    let links = HashMap::from([(pins[0].target.clone(), PathBuf::from(r"D:\paint.exe"))]);
    let a = win(8, "d:/PAINT.exe");
    let b = win(4, "d:/paint.exe");
    let c = win(7, "D:/first.exe");
    let d = win(9, "D:/second.exe");
    let old = group(
        &pins,
        vec![c.clone(), a.clone(), d.clone(), b.clone()],
        &links,
        true,
        &[],
    );
    assert_eq!(old.len(), 4);
    assert_eq!(old[0].windows, vec![b, a]);
    assert!(old[1].windows.is_empty());
    let next = group(&pins, vec![d.clone(), c], &links, true, &old);
    assert_eq!(next[2].app, old[2].app);
    assert_eq!(group(&pins, vec![d], &links, false, &old).len(), 2);
}
#[test]
fn compact_and_wide_layouts_have_a_whole_number_of_slots() {
    for size in [0,80,85,100,110,115,140,255] {
        for clock in [false, true] {
            for width in [208., 238., 299., 320., 480., 810., 1720., 3840.] {
                for count in 0..70 {
                    let l = Layout::new(
                        &Preferences {
                            clock,
                            size,
                            ..Default::default()
                        },
                        count,
                        width,
                    );
                    assert!(l.width <= width + 0.001);
                    assert!(l.slots <= 32);
                    assert_eq!(l.overflow, l.slots < count);
                    assert!(l.slots > 0 || count == 0);
                    let icon_end =
                        l.left + l.pitch * l.slots as f32 + if l.overflow { 42.*l.zoom } else { 0. };
                    assert!(icon_end <= l.width - l.right + 0.001);
                }
            }
        }
    }
    assert_eq!(clock_text("00:07:55", true), "12:07");
    assert_eq!(clock_text("23:12:10", false), "23:12");
}
#[test]
fn dock_hits_and_drag_reorder_dispatch_only_the_intended_action() {
    use egui::{Event, PointerButton as Button};
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    egui_extras::install_image_loaders(&ctx);
    let pins = [pin("A"), pin("B")];
    let mut state = Runtime {
        items: group(&pins, vec![win(1, "B")], &Links::new(), true, &[]),
        ..Default::default()
    };
    let layout = Layout::new(&Preferences::default(), 2, 800.);
    let b = Rect::from_min_size(pos2(0., 0.), vec2(layout.width, layout.height));
    let mut frame = |x: f32, button: Option<(Button, bool)>| {
        let pos = pos2(x, b.center().y);
        let mut events = vec![Event::PointerMoved(pos)];
        if let Some((button, pressed)) = button {
            events.push(Event::PointerButton {
                button,
                pressed,
                pos,
                modifiers: Default::default(),
            });
        }
        let mut action = None;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(b),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        action = state.draw(
                            ui,
                            b,
                            layout,
                            view::paint_capsule(
                                ui,
                                b,
                                Look::new(crate::model::Skin::Classic, true),
                            ),
                            1,
                            "09:41",
                            false,
                            true,
                        );
                    });
            },
        );
        action
    };
    let a=layout.left+layout.pitch*0.5;
    let b=a+layout.pitch;
    let keys=layout.keys;
    assert_eq!(keys[1],0.);
    assert!((keys[2]-keys[0]-52.*layout.zoom).abs()<0.01);
    frame(keys[0],None);
    for (x, button, want) in [
        (keys[0],Button::Primary,Action::Start),
        (keys[2],Button::Primary,Action::Search),(a,Button::Primary,Action::Launch(0)),
        (b,Button::Secondary,Action::Menu(1)),(keys[3],Button::Primary,Action::Files),
        (keys[4],Button::Primary,Action::Tray),(keys[5],Button::Primary,Action::Input),
        (keys[6],Button::Primary,Action::Performance),(keys[7],Button::Primary,Action::Music),
        (layout.clock_x,Button::Primary,Action::Time),(keys[8],Button::Primary,Action::Notifications),
        (keys[0],Button::Secondary,Action::Settings),
    ] {
        assert!(x>0.);
        frame(x,None);frame(x,Some((button,true)));
        assert_eq!(frame(x,Some((button,false))),Some(want));
    }
    // A rapid second release on the same app cannot immediately undo restoration.
    for (x, want) in [(b,Some(Action::Launch(1))), (b,None), (a,Some(Action::Launch(0)))] {
        frame(x,None);frame(x,Some((Button::Primary,true)));
        assert_eq!(frame(x,Some((Button::Primary,false))),want);
    }
    frame(a,None);frame(a,Some((Button::Primary,true)));frame(b,None);
    assert_eq!(frame(b,Some((Button::Primary,false))),Some(Action::Move(0,1)));
}

#[test]
fn dock_capsule_keeps_full_semicircles_at_every_size() {
    let ctx = egui::Context::default();
    for height in [12., 28., 44., 54., 62., 70.] {
        let b = Rect::from_min_size(
            pos2(4., 4.),
            vec2(if height == 12. { 68. } else { 300. }, height),
        );
        let out = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    view::paint_capsule(
                        ui,
                        b,
                        Look::new(crate::model::Skin::Classic, true),
                    );
                });
        });
        assert!(
            out.shapes
                .iter()
                .any(|s| {
                    let egui::Shape::Mesh(m)=&s.shape else{return false;};
                    if m.vertices.len()<121 || !m.is_valid(){return false;}
                    let axis=b.shrink2(vec2(height*0.5,0.));
                    m.vertices[1..].iter().all(|v|{
                        let x=v.pos.x.clamp(axis.left(),axis.right());
                        let d=v.pos.distance(pos2(x,b.center().y));
                        let fringe=if v.color==Color32::TRANSPARENT{0.55}else{-0.55};
                        (d-height*0.5-fringe).abs()<0.002
                    })
                }),
            "capsule height {height}"
        );
    }
}

#[test]
fn dodge_requires_edge_intent_then_maintains_drag() {
    let mut d = motion::Dodge::default();
    let now = Instant::now();
    let step = |ms| now + Duration::from_millis(ms);
    assert!(!d.hide(now, false, false, false, false));
    assert!(d.hide(step(1), true, false, true, false));
    assert!(d.hide(step(2), true, true, true, false));
    assert!(!d.hide(step(104), true, true, true, false));
    assert!(!d.hide(step(204), true, false, false, true));
    assert!(!d.hide(step(304), true, false, false, false));
    assert!(d.hide(step(705), true, false, false, false));
    assert!(!d.hide(step(710), false, false, false, false));
}
#[test]
fn crop_tracks_the_visible_bounds_across_scaling_and_docking() {
    let b = Rect::from_min_size(pos2(0., 0.), vec2(620., 60.));
    for bottom in [false, true] {
        for i in 0..=40 {
            let t = i as f32 / 40.;
            let r = motion::bounds(b, t, bottom);
            let [l, y, x, h] = motion::pixels(r, b, 930, 90);
            assert!((l + x - 930).abs() <= 1 && x - l >= 102 && h - y >= 18);
            assert!(if bottom { h == 90 } else { y == 0 });
        }
    }
}

#[test]
fn hovering_apps_keeps_unread_badges_on_the_visible_surface() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    egui_extras::install_image_loaders(&ctx);
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut pins = [
        r"explorer.exe",
        r"System32\notepad.exe",
        r"System32\calc.exe",
        r"System32\mstsc.exe",
        r"System32\taskmgr.exe",
    ]
    .map(|name| pin(&format!(r"{system}\{name}")));
    for (app,name) in pins.iter_mut().zip(["文件资源管理器","记事本","计算器","远程桌面","任务管理器"]){
        app.label=name.into();
    }
    let scale=1.5;
    ctx.set_pixels_per_point(scale);
    let mut state = Runtime {
        items: group(
            &pins,
            vec![
                win(3, &pins[2].target.to_string_lossy()),
                win(4, &pins[1].target.to_string_lossy()),
            ],
            &Links::new(),
            true,
            &[],
        ),
        badges: vec![0, 0, 3, 0, 0],
        status: Status {
            date: "2026-12-17".into(),
            wave:([255;3],false),
            language:Some(4),playing:true,notices:2,
            battery: Some(84),
            mic: Some(false),
            ..Default::default()
        },
        ..Default::default()
    };
    let dir = std::env::var_os("CAPSULE_DESK_SHOTS").map(PathBuf::from);
    let mut profile=Preferences::default();
    if std::env::var_os("JINO_NATIVE_DOCK_SHOTS").is_some(){
        profile.native_dock=true;
        profile.buttons.fill(false);
        for i in [0,12,14]{profile.buttons[i]=true;}
        state.status.volume=Some((60,false));
        state.status.network=Some(true);
    }
    let mut l = Layout::with_power(&profile, 5, 1800., true);
    l.liquid=true;
    let room = motion::Stretch::room(l, 1920.);
    let canvas = Rect::from_min_size(pos2(0., 0.), vec2(l.width, l.height) + room);
    let mut hover = motion::Hover::default();
    let mut b = canvas;
    let mut raster = crate::preview_raster::Raster::new((canvas.width()*scale).ceil() as usize, (canvas.height()*scale).ceil() as usize);
    for f in 0..85 {
        let x = if (10..58).contains(&f) {
            l.left + 2.5 * l.pitch
        } else if f>=65 {
            26.
        } else {
            -12.
        };
        let px = x + room.x * 0.5;
        state.local_pointer=Some(pos2(px,b.center().y));
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(canvas),
                time: Some(f as f64 / 60.),
                events: vec![egui::Event::PointerMoved(pos2(px, b.center().y))],
                ..Default::default()
            },
            |ctx| {
                l.stretch = hover.advance(ctx, l, (x >= 0.).then_some(x), false, true);
                b = l.stretch.rect(canvas, l, true);
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let mut surface=Look::new(crate::model::Skin::Liquid,true);
                        surface.contour=state.profile(ui,l);
                        let colors=view::paint_capsule(ui,b,surface);
                        let _ = state.draw(ui, b, l, colors, 3, "09:41", false, true);
                    });
            },
        );
        let badge = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == egui::Color32::from_rgb(238, 55, 59) => {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("missing unread count");
        assert!(canvas.contains_rect(badge) && (b.contains_rect(badge) || state.lift_rect.is_some_and(|r|r.contains_rect(badge))));
        if f == 32 || f == 54 { assert!((b.width()-l.width).abs()<0.01 && l.stretch.lens(2)>0.2); }
        if let Some(dir) = &dir {
            raster.update_textures(&out.textures_delta);
            if [9, 13, 19, 32, 40, 54, 62, 82].contains(&f) {
                raster.buf.fill([0.20, 0.24, 0.32, 1.]);
                raster.draw(
                    &ctx.tessellate(out.shapes, out.pixels_per_point),
                    out.pixels_per_point,
                );
                let mut rgba = Vec::new();
                raster.to_rgba8(&mut rgba);
                image::save_buffer(
                    dir.join(format!("dock-lift-{f}.png")),
                    &rgba,
                    raster.w as u32,
                    raster.h as u32,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
            raster.free_textures(&out.textures_delta);
        }
    }
    if std::env::var_os("JINO_DOCK_FILM").is_some(){
        let dir=dir.unwrap();
        let mut spring=motion::Spring::default();
        let mut hover=motion::Hover::default();
        state.badges.fill(0);
        // Drive both egui and the native-coordinate path, including a
        // reversal and a stationary frame before folding back to the handle.
        state.tooltip=None;
        for f in 0..222 {
            let now=(f+90) as f64/60.;
            let open=(6..176).contains(&f);
            let sweep=|first:f32,len:f32|{
                let t=((f as f32-first)/len).clamp(0.,1.);
                t*t*(3.-2.*t)
            };
            let focus=l.left+l.pitch*(0.5+4.*sweep(43.,52.)-2.*sweep(102.,31.));
            let point=pos2(room.x*0.5+focus,canvas.bottom()-l.height*0.5);
            let hovering=(32..148).contains(&f);
            let event=if hovering{egui::Event::PointerMoved(point)}else{egui::Event::PointerGone};
            let mut events=vec![event];
            if f==133 || f==139 {
                events.push(egui::Event::PointerButton{pos:point,button:egui::PointerButton::Primary,pressed:f==133,modifiers:Default::default()});
            }
            spring.fold(if open{1.}else{0.},now,true);
            state.reveal=spring.value();
            let out=ctx.run(egui::RawInput{screen_rect:Some(canvas),time:Some(now),events,..Default::default()},|ctx|{
                l.stretch=hover.advance(ctx,l,hovering.then_some(focus),false,true);
                let b=l.stretch.rect(canvas,l,true);
                let handle=motion::visible(canvas,b,state.reveal,true);
                state.local_pointer=hovering.then_some(point);
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx,|ui|{
                    let mut surface=Look::new(crate::model::Skin::Liquid,true);
                    if open && state.reveal>=0.99 {surface.contour=state.profile(ui,l);}
                    let colors=view::paint_capsule(ui,handle,surface);
                    let action=state.draw_transition(ui,b,handle,l,colors,3,"09:41",false,open);
                    if f==139 {assert_eq!(action,Some(Action::Launch(2)));}
                    else {assert!(action.is_none());}
                    if f==143 {assert!(surface.contour.0[2][1]>0.);}

                });
            });
            raster.update_textures(&out.textures_delta);
            raster.buf.fill([0.24,0.31,0.47,1.]);
            raster.draw(&ctx.tessellate(out.shapes,out.pixels_per_point),out.pixels_per_point);
            let mut rgba=Vec::new();
            raster.to_rgba8(&mut rgba);
            image::save_buffer(dir.join(format!("dock-open-{f:03}.png")),&rgba,raster.w as u32,raster.h as u32,image::ColorType::Rgba8).unwrap();
            raster.free_textures(&out.textures_delta);
        }
    }
}

#[test]
fn old_shortcuts_seed_the_dock_only_once() {
    let mut old:crate::dabai::Preferences=serde_json::from_str(r#"{"taskbar":{"size":2},"home_apps":[{"label":"旧应用","target":"C:/a.exe"}]}"#).unwrap();
    old.taskbar.initialize(&old.home_apps);
    assert_eq!(old.taskbar.size,115);
    assert_eq!(old.taskbar.apps(),&old.home_apps);
    old.taskbar.apps().clear();
    old.home_apps.push(pin("B"));
    let mut new:crate::dabai::Preferences=serde_json::from_slice(&serde_json::to_vec(&old).unwrap()).unwrap();
    new.taskbar.initialize(&new.home_apps);
    assert!(new.taskbar.apps().is_empty());
    new.taskbar.apps().push(pin("C"));
    assert_eq!(new.home_apps,old.home_apps);
    assert_eq!(new.taskbar.apps(),&vec![pin("C")]);
}


#[test]
fn dock_spacing_and_preview_keep_whole_controls(){
    for width in [300.,720.,1440.,1920.]{
        for spacing in [2,4,17,40] {
            for count in [0,1,4,12,45]{
                let mut pref=Preferences{spacing,..Default::default()};
                pref.buttons=[true;15];
                let full=Layout::with_power(&pref,count,width,true);
                assert_eq!(full.keys[1],0.,"old launcher bit is ignored");
                let shot=full.fit(vec2(260.,84.));
                assert_eq!(shot.slots,full.slots);
                assert_eq!(shot.keys.map(|x|x>0.),full.keys.map(|x|x>0.));
                assert!(full.width<=width+0.01 && shot.width<=260.01 && shot.height<=84.01);
                assert!((full.width/full.height-shot.width/shot.height).abs()<0.001);
            }
        }
    }
}

#[test]
fn dock_particles_require_a_live_level_and_never_follow_expansion_or_battery(){
    use crate::visual::emission;
    let ctx=egui::Context::default();
    crate::theme::load_fonts(&ctx);
    egui_extras::install_image_loaders(&ctx);
    let mut state=Runtime::default();
    let layout=Layout::new(&Preferences{system:true,..Default::default()},0,1440.);
    let b=Rect::from_min_size(pos2(0.,0.),vec2(layout.width,layout.height));
    let mut sample=|frame:u32,live:bool,level:Option<(bool,u32)>|{
        state.status.battery=Some((frame%100) as u8);
        state.status.level=level;
        state.meter=level.map(|(k,v)|(k,v,Instant::now()));
        let _=ctx.run(egui::RawInput{screen_rect:Some(b),time:Some(frame as f64/60.),..Default::default()},|ctx|{
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx,|ui|{
                emission::configure(ctx,live);
                state.draw(ui,b,layout,(Color32::WHITE,Color32::LIGHT_BLUE),0,"09:41",false,live);
            });
        });
        emission::count(&ctx)
    };
    for f in 0..25{assert_eq!(sample(f,f>=12,None),0);}
    for f in 25..34{sample(f,true,Some((false,54)));}
    let volume=sample(34,true,Some((false,55)));
    assert!(volume>0);
    for f in 35..44{sample(f,true,Some((true,70)));}
    let light=sample(44,true,Some((true,69)));
    assert!(light>volume);
    assert_eq!(sample(45,false,Some((true,71))),light);
}

#[test]
fn dock_uses_island_plate_and_never_overpaints_a_gpu_frame() {
    use crate::model::Skin;
    let ctx=egui::Context::default();
    for scale in [1., 1.25, 1.5, 2.] {
        for width in [256., 780.] {
            let b=Rect::from_min_size(pos2(6.,6.),vec2(width,59.25));
            let draw=|plate:Look, dock:bool| {
                let mut raw=egui::RawInput {
                    screen_rect:Some(b.expand(6.)),
                    ..Default::default()
                };
                raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point=Some(scale);
                ctx.run(raw,|ctx|{
                    assert_eq!(ctx.pixels_per_point(), scale);
                    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx,|ui|{
                        // Count only shapes emitted by the capsule. CentralPanel reserves
                        // its own transparent background even with Frame::NONE.
                        let count = || crate::skin_paint::shape_count(ctx, ui.layer_id());
                        let before = count();
                        if dock {view::paint_capsule(ui,b,plate);}
                        else {plate.paint(ui.painter(),b,b.height()*0.5);}
                        if plate.gpu_ready {
                            assert_eq!(count(), before, "a second layer would dim refraction");
                        } else {
                            assert!(count() > before, "missing base or recovery plate");
                        }
                    });
                }).shapes.into_iter().map(|s|s.shape)
                    .filter(|s|!matches!(s,egui::Shape::Noop)).collect::<Vec<_>>()
            };
            for dark in [false,true] {
                for skin in [Skin::Classic,Skin::Liquid,if dark {Skin::GlassDark}else{Skin::GlassLight}] {
                    let mut plate=Look::new(skin,dark).preview();
                    let island=draw(plate,false);
                    assert!(!island.is_empty());
                    assert_eq!(draw(plate,true),island);
                    if skin==Skin::Liquid {
                        plate.gpu_ready=true;
                        assert_eq!(draw(plate,true), draw(plate,false));
                        plate.gpu_ready=false;
                        assert_eq!(draw(plate,true),island);
                    }
                }
            }
        }
    }
}
