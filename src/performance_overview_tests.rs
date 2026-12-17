use super::*;
use crate::{
    paint::Card,
    performance::{Reading, View},
};

#[cfg(windows)]
#[test]
#[ignore = "Captures the real expanded Windows card using this PC's counters"]
fn live_overview_at_desktop_scale() {
    use std::time::{Duration, Instant};
    let dir = std::path::PathBuf::from(std::env::var_os("DABAI_PERFORMANCE_REVIEW_DIR").unwrap());
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.app.set_page_visible(crate::app::PERFORMANCE_PAGE, true);
    let until = Instant::now() + Duration::from_secs(18);
    while Instant::now() < until {
        h.app.performance.tick(true, true, false, false, &h.ctx);
        std::thread::sleep(Duration::from_millis(220));
    }
    h.app.settings.skin = crate::model::Skin::Classic;
    h.app.settings.island_shape = crate::model::IslandShape::Pill;
    h.app.show_page(crate::app::PERFORMANCE_PAGE);
    let cursor = Some(H::local(202.0, 77.0));
    let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(crate::app::CANVAS_W, WIN_H));
    let window = Rect::from_min_size(Pos2::ZERO, Vec2::new(WIN_W, WIN_H));
    let mut pixels =
        crate::preview_raster::Raster::new(canvas.width() as usize, canvas.height() as usize);
    for f in 0..90 {
        h.t += 1.0 / 60.0;
        let local = chrono::Local::now();
        let env = Env {
            t: h.t,
            cursor,
            clock: local.format("%H:%M:%S").to_string(),
            today: local.format("%Y-%m-%d").to_string(),
            date: local.format("%-m月%-d日").to_string(),
            bt_ready: true,
            ..Default::default()
        };
        let raw = egui::RawInput {
            screen_rect: Some(canvas),
            time: Some(h.t),
            focused: true,
            ..Default::default()
        };
        let out = h.ctx.run(raw, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::new())
                .show(ctx, |ui| {
                    h.app.frame(ui, window, &env);
                });
        });
        pixels.update_textures(&out.textures_delta);
        if f == 89 {
            assert_eq!(h.app.debug_state(), (crate::app::PERFORMANCE_PAGE, true));
            assert!(h.app.performance.latest.cpu.is_some());
            let rect = h.app.island_rect(window, h.app.w.pos, h.app.h.pos);
            assert!((rect.width() - PW).abs() < 2.0);
            assert!(out
                .shapes
                .iter()
                .any(|item| matches!(&item.shape,egui::Shape::Text(t) if t.galley.text()=="显卡")));
            pixels.buf.fill([0.15, 0.17, 0.20, 1.0]);
            pixels.draw(
                &h.ctx.tessellate(out.shapes, out.pixels_per_point),
                out.pixels_per_point,
            );
            let mut bytes = Vec::new();
            pixels.to_rgba8(&mut bytes);
            let screen =
                image::RgbaImage::from_raw(pixels.w as u32, pixels.h as u32, bytes).unwrap();
            let crop = rect.expand(5.0).intersect(canvas);
            image::imageops::crop_imm(
                &screen,
                crop.left().floor() as u32,
                crop.top().floor() as u32,
                crop.width().ceil() as u32,
                crop.height().ceil() as u32,
            )
            .to_image()
            .save(dir.join("desktop-100.png"))
            .unwrap();
        }
        pixels.free_textures(&out.textures_delta);
    }
}

#[test]
fn overview_reads_all_five_metrics_without_a_sensor_connection() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut host = H::new();
    host.app.performance.view = Some(View::Overview);
    fill_performance_review(&mut host);
    let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(418.0, 275.0));
    let mut raster = crate::preview_raster::Raster::new(836, 550);
    let review = std::env::var_os("DABAI_PERFORMANCE_REVIEW_DIR").map(std::path::PathBuf::from);
    for frame in 0..4 {
        let raw = egui::RawInput {
            screen_rect: Some(bounds),
            time: Some(frame as f64 / 60.0),
            viewports: std::iter::once((
                egui::ViewportId::ROOT,
                egui::ViewportInfo {
                    native_pixels_per_point: Some(2.0),
                    ..Default::default()
                },
            ))
            .collect(),
            ..Default::default()
        };
        let output = host.ctx.run(raw, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::new())
                .show(ctx, |ui| {
                    host.app
                        .page_performance(&Card::new(ui, Pos2::ZERO, bounds));
                });
        });
        raster.update_textures(&output.textures_delta);
        if frame == 3 {
            let labels = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            for label in ["CPU", "显卡", "内存", "磁盘", "网络"] {
                assert!(labels.contains(&label), "{label}: {labels:?}");
            }
            if let Some(dest) = &review {
                std::fs::create_dir_all(dest).unwrap();
                raster.buf.fill([0.035, 0.042, 0.054, 1.0]);
                raster.draw(
                    &host.ctx.tessellate(output.shapes, output.pixels_per_point),
                    output.pixels_per_point,
                );
                let mut rgba = Vec::new();
                raster.to_rgba8(&mut rgba);
                let image = image::RgbaImage::from_raw(836, 550, rgba).unwrap();
                let height = (crate::performance_ui::OVERVIEW_H * 2.0) as u32 - 56;
                image::imageops::crop_imm(&image, 56, 56, 724, height)
                    .to_image()
                    .save(dest.join("overview.png"))
                    .unwrap();
            }
        }
        raster.free_textures(&output.textures_delta);
    }
}

pub(super) fn fill_performance_review(host: &mut H) {
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let gb = 1024_u64.pow(3);
    for i in 0..60_u32 {
        let wave = |phase: f32| ((i as f32 * 0.31 + phase).sin() + 1.0) * 0.5;
        let mut reading = Reading {
            cpu: Some(43.0 + wave(0.1) * 36.0),
            gpu: Some(2.0 + wave(1.7) * 5.0),
            cpu_mhz: Some(4240.0),
            memory: Some((
                ((20.1 + wave(0.3) as f64 * 0.3) * gb as f64) as u64,
                32 * gb,
            )),
            video_memory: Some((6 * gb, 8 * gb)),
            gpu_name: "GeForce RTX 4060".into(),
            memory_cache: Some(8*gb),
            memory_kernel: Some(gb),
            cpu_kernel: Some(10.),
            gpu_engines: vec![("3D", 4.), ("Copy", 1.), ("Video encode", 0.)],
            shared_memory: Some((gb/2, 16*gb)),
            by_memory: vec![crate::performance::Process{name:"演示编辑器".into(),memory:gb/2,..Default::default()}],
            by_cpu: vec![crate::performance::Process{name:"演示编辑器".into(),cpu:7.2,..Default::default()}],
            cores: (0..16).map(|core| wave(core as f32) * 95.0).collect(),
            disk: [
                Some(20_000.0 + 44_000.0 * wave(1.0)),
                Some(200_000.0 + 706_000.0 * wave(2.0)),
            ],
            network: [
                Some(14_000.0 + 18_000.0 * wave(2.6)),
                Some(20_000.0 + 52_000.0 * wave(3.0)),
            ],
            disk_active: Some(1.0),
            link_speed: Some(1_000_000_000),
            ..Default::default()
        };
        if i == 59 {
            reading.cpu = Some(76.0);
            reading.gpu = Some(3.0);
            reading.memory = Some((20_900 * 1024 * 1024, 32 * gb));
            reading.disk = [Some(44_700.0), Some(706_000.0)];
            reading.network = [Some(17_900.0), Some(52_300.0)];
            host.app.performance.latest = reading.clone();
        }
        host.app
            .performance
            .history
            .push_back((now - Duration::from_secs((59 - i).into()), reading));
    }
}

#[test]
#[ignore = "Render the expanded cards using isolated demonstration data"]
fn expanded_readings_gallery() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::path::PathBuf::from(std::env::var_os("CAPSULE_DESK_SHOTS").unwrap());
    let mut raster=feature_raster();
    for (name,page,view) in [
        ("performance",crate::app::PERFORMANCE_PAGE,View::Overview),
        ("cpu",crate::app::PERFORMANCE_PAGE,View::Cpu), ("gpu",crate::app::PERFORMANCE_PAGE,View::Gpu),
        ("memory",crate::app::PERFORMANCE_PAGE,View::Memory), ("water",2,View::Overview), ("movement",2,View::Overview),
        ("codex",6,View::Overview)
    ] {
        let mut h=H::new();
        h.app.settings.visible_pages.fill(true);
        h.app.settings.skin=crate::model::Skin::Classic;
        h.app.settings.settings_theme=crate::settings_theme::SettingsTheme::Dark;
        if page==crate::app::PERFORMANCE_PAGE {
            fill_performance_review(&mut h);
            h.app.performance.view=Some(view);
        } else if page==2 {
            h.app.today = "2026-11-04".into();
            h.app.water.start_day = h.app.today.clone();
            h.app.water.hours[7]=250;
            h.app.water.hours[9]=350;
            h.app.water.drunk_ml=600;
            h.app.water.goal_ml=2000;
            h.app.sit_mode=name=="movement";
            h.app.settings.sit_remind=false;
        } else {
            h.quota_accounts(1);
            h.app.quota_event(crate::quota::Event{id:"preview-0".into(),result:Ok(crate::quota::Snapshot{
                windows:vec![crate::quota::Window{label:"本周".into(),remaining:44.,seconds:Some(604800),reset:None,amount:None}],
                plan:"Plus".into(),at:chrono::Utc::now().timestamp(),..Default::default()
            })});
        }
        h.app.show_page(page);
        h.app.forced_open_until=100.;
        shoot_feature(&mut h,&mut raster,&dir,name,80,None,"2026-11-04");
    }
}
