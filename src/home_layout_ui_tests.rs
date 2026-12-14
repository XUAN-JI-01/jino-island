use super::*;

const CLOCK: usize = 100;
const IDS: [usize; 10] = [8, 1, 4, 0, 2, 9, 3, 6, 7, 10];

fn fixture(display: f32, offset: f32, ids: &[usize]) -> H {
    let mut h = H::new();
    h.home_display = Some((display, offset));
    h.preview_textures = Some(Default::default());
    h.app.settings.visible_pages.fill(true);
    // This fixture exercises drag and resize on the free layout.
    h.app.settings.dabai.atmosphere.overview = Some(false);
    h.app.settings.dabai.home_widgets = ids.to_vec();
    h.app.weather.snapshot = Some(crate::weather::Snapshot {
        place: "杭州".into(),
        temp: 19.,
        day: true,
        code: 2,
        ..Default::default()
    });
    h.media = crate::smtc::NowPlaying {
        title: "沿途的风".into(),
        artist: "演示曲目".into(),
        duration: 213.,
        position: 66.,
        playing: true,
        ..Default::default()
    };
    h.app.show_page(8);
    h.app.choose_tab(&crate::dabai::Tab::Home);
    h.app.forced_open_until = 100.;
    for _ in 0..70 {
        h.frame(vec![]);
    }
    h
}

fn widget(h: &H, id: usize) -> Option<Rect> {
    h.ctx
        .read_response(egui::Id::new(("card", true, ("home-widget", id))))
        .map(|r| r.rect)
}

fn drag(h: &mut H, from: Pos2, to: Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    h.hover(from, 0.1);
    h.frame(vec![button(from, true)]);
    h.hover(to, 0.25);
    h.frame(vec![button(to, false)]);
    h.hover(to, 0.15);
}

fn check_visible(h: &H) {
    let (w, x) = h.home_display.unwrap();
    let viewport = Rect::from_min_size(
        Pos2::new(x.max(0.), 0.),
        Vec2::new((x + w).min(h.backing_width) - x.max(0.), WIN_H),
    );
    let gear = h
        .ctx
        .read_response(egui::Id::new(("card", true, "desk-settings")))
        .unwrap()
        .rect;
    assert!(
        viewport.contains_rect(gear),
        "settings {gear:?} outside {viewport:?}"
    );
    let mut visible = vec![];
    for id in IDS.iter().copied().chain([CLOCK]) {
        if let Some(tile) = widget(h, id) {
            assert!(
                viewport.contains_rect(tile) && h.hit.expand(1.).contains_rect(tile),
                "id {id} tile {tile:?} outside {viewport:?} or hit area {:?}",
                h.hit
            );
            assert!(
                visible.iter().all(|r: &Rect| !r.intersects(tile)),
                "overlap {id} at {tile:?} with {visible:?}"
            );
            visible.push(tile);
        }
    }
    assert!(!visible.is_empty());
}

#[test]
fn home_native_width_and_panning_keep_both_ends_interactive() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (w, x) in [(1536., -180.), (495., 70.)] {
        let mut h = fixture(w, x, &IDS);
        for &id in &IDS {
            h.app.settings.dabai.home_tile_sizes.insert(id, [175, 80]);
        }
        for _ in 0..48 {
            h.frame(vec![]);
        }
        if w > 640. {
            assert!(h.backing_width > WIN_W && h.app.expanded_width() > WIN_W);
        }
        let mut visited = std::collections::BTreeSet::new();
        for _ in 0..IDS.len() + 1 {
            check_visible(&h);
            visited.extend(IDS.iter().copied().filter(|&id| widget(&h, id).is_some()));
            let Some(pan) = h.ctx.read_response(egui::Id::new(("card", true, ("home-pan", 1i32)))) else { break };
            h.click(pan.rect.center());
            for _ in 0..3 {
                h.frame(vec![]);
            }
        }
        assert!(
            visited.len() == IDS.len(),
            "{visited:?}"
        );
    }
}

#[test]
fn home_body_drag_moves_on_both_axes_persists_and_keeps_controls() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = fixture(1536., -150., &[8, 1, 4, 0]);
    let before = widget(&h, 8).unwrap();
    let start = before.min + Vec2::new(18., 12.);
    drag(&mut h, start, start + Vec2::new(22., 19.));
    let after = widget(&h, 8).unwrap();
    assert!(
        (after.left() - before.left() - 22.).abs() < 2.
            && (after.top() - before.top() - 19.).abs() < 2.,
        "before {before:?}, after {after:?}"
    );
    assert_eq!(h.app.desk.view, crate::capsule_desk::View::Home);
    check_visible(&h);
    let saved = crate::model::Settings::load().dabai;
    assert_eq!(
        saved.home_tile_positions,
        h.app.settings.dabai.home_tile_positions
    );
    assert!(saved.home_tile_positions.contains_key(&CLOCK) && saved.home_tile_sizes.is_empty());
    h.app.settings.dabai = saved;
    h.app.choose_tab(&crate::dabai::Tab::Page(8));
    h.app.choose_tab(&crate::dabai::Tab::Home);
    for _ in 0..40 {
        h.frame(vec![]);
    }
    assert_eq!(widget(&h, 8).unwrap(), after);
    let action = egui::Id::new(("card", true, ("home-action", 8usize, 0usize)));
    let pos = h.ctx.read_response(action).unwrap().rect.center();
    h.click(pos);
    assert_eq!(h.app.desk.view, crate::capsule_desk::View::Home);
    h.click(after.center());
    assert_eq!(h.app.desk.view, crate::capsule_desk::View::Original);
    assert_eq!(h.app.page(), crate::app::WEATHER_PAGE);
}

#[test]
fn home_drag_to_pan_and_escape_without_saving() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = fixture(495., 70., &IDS);
    let start = widget(&h, 8).unwrap().min + Vec2::new(18., 12.);
    let gear = h
        .ctx
        .read_response(egui::Id::new(("card", true, "desk-settings")))
        .unwrap()
        .rect;
    let edge = Pos2::new(gear.center().x + 12., start.y + 14.);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    h.hover(start, 0.1);
    h.frame(vec![button(start, true)]);
    h.hover(edge, 0.65);
    h.frame(vec![button(edge, false)]);
    for _ in 0..6 {
        h.frame(vec![]);
    }
    let saved = h.app.settings.dabai.home_tile_positions.clone();
    assert_eq!(saved[&8][0], 0, "all widgets use a single scrollable canvas");
    assert!(saved[&8][1] > 129, "tile should follow the pointer during pan: {saved:?}");
    assert_eq!(crate::model::Settings::load().dabai.home_tile_positions, saved);
    let next = widget(&h, 8).unwrap().min + Vec2::new(18., 12.);
    h.hover(next, 0.1);
    h.frame(vec![button(next, true)]);
    let changed = next - Vec2::new(30., 8.);
    h.hover(changed, 0.12);
    h.frame(vec![egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }]);
    h.frame(vec![button(changed, false)]);
    assert_eq!(h.app.settings.dabai.home_tile_positions, saved);
}

#[test]
#[ignore = "Export wide and narrow Home screenshots from the actual renderer"]
fn home_layout_release_gallery() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::path::PathBuf::from(std::env::var_os("CAPSULE_DESK_SHOTS").unwrap());
    for (name, w, x) in [
        ("home-wide", 1536., -150.),
        ("home-paged", 495., 70.),
        ("home-moved", 1536., -150.),
    ] {
        let mut h = fixture(
            w,
            x,
            if name == "home-moved" {
                &[8, 1, 4, 0]
            } else {
                &IDS[..]
            },
        );
        if name == "home-moved" {
            let start = widget(&h, CLOCK).unwrap().left_bottom() + Vec2::new(16., -19.);
            drag(&mut h, start, start + Vec2::new(257., 0.));
        } else {
            for &id in &[8, 1, 0] {
                h.app.settings.dabai.home_tile_sizes.insert(id, [170, 45]);
            }
        }
        h.cursor = None;
        h.frame(vec![egui::Event::PointerGone]);
        for _ in 0..60 {
            h.frame(vec![]);
        }
        check_visible(&h);
        let ppp = h.ctx.pixels_per_point();
        let rw = ((h.backing_width + 320.) * ppp).round() as usize;
        let rh = (WIN_H * ppp).round() as usize;
        let mut raster = crate::preview_raster::Raster::new(rw, rh);
        raster.update_textures(&h.preview_textures.take().unwrap());
        raster.buf.fill([0.035, 0.055, 0.083, 1.]);
        raster.draw(&h.ctx.tessellate(h.shapes, ppp), ppp);
        let mut pixels = Vec::new();
        raster.to_rgba8(&mut pixels);
        let img = image::RgbaImage::from_raw(rw as u32, rh as u32, pixels).unwrap();
        let clip = h.hit.expand(5.).intersect(Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(rw as f32 / ppp, rh as f32 / ppp),
        ));
        image::imageops::crop_imm(
            &img,
            (clip.left() * ppp) as u32,
            (clip.top() * ppp) as u32,
            (clip.width() * ppp) as u32,
            (clip.height() * ppp) as u32,
        )
        .to_image()
        .save(dir.join(format!("{name}.png")))
        .unwrap();
    }
}
