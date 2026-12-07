use super::{
    output,
    stage::{Canvas, Picture, Pointer, Stage},
};
use daozai::app::{App, FOCUS_PAGE, MUSIC_PAGE, SHELF_PAGE, SIT_TITLE, TODO_PAGE, WATER_PAGE};
use eframe::egui::pos2;
use std::{fs, io, path::Path};

#[derive(Clone, Copy)]
enum Scene {
    Page(usize),
    Hover,
    Rest(u16),
    Charging,
    Settings(usize),
    Drink,
    Timer,
    Volume,
    Strip,
    Chat,
    DeskTime(u16),
    DeskPreferences,
    QuietHours,
}
// Indices are the stable gallery file names used by existing release/QA scripts.
const SCENES: [Scene; 23] = [
    Scene::Page(MUSIC_PAGE),
    Scene::Page(FOCUS_PAGE),
    Scene::Page(WATER_PAGE),
    Scene::Page(SHELF_PAGE),
    Scene::Page(TODO_PAGE),
    Scene::Hover,
    Scene::Rest(0),
    Scene::Rest(60),
    Scene::Rest(200),
    Scene::Drink,
    Scene::Charging,
    Scene::Settings(1),
    Scene::Settings(2),
    Scene::Settings(3),
    Scene::Timer,
    Scene::Volume,
    Scene::Strip,
    Scene::Chat,
    Scene::DeskTime(42),
    Scene::DeskTime(0),
    Scene::DeskPreferences,
    Scene::DeskTime(65),
    Scene::QuietHours,
];
impl Scene {
    fn enter(self, app: &mut App) {
        match self {
            Self::Page(id) => app.show_page(id),
            Self::Settings(id) => app.open_settings_category(id),
            Self::Drink => app.alert("补水提醒", "今天的目标还差一杯水", WATER_PAGE, false),
            Self::Timer => app.alert("专注计时", "休息片刻，给眼睛放个假", FOCUS_PAGE, false),
            Self::Volume => app.alert("系统音量", "音量 67%", MUSIC_PAGE, false),
            Self::Chat => {
                app.receive_notification("微信".into(), "Weixin".into(), "同事\n示例消息".into())
            }
            Self::Strip => app.settings.minimal = true,
            Self::DeskTime(0) => app.alert(SIT_TITLE, "已连续坐了 60 分钟", WATER_PAGE, false),
            Self::DeskTime(minutes) => app.show_sit_view(f64::from(minutes)),
            Self::DeskPreferences => {
                app.show_sit_view(42.);
                app.open_settings_category(1);
            }
            Self::QuietHours => {
                app.open_settings_category(1);
                app.show_health_time();
            }
            Self::Charging => app.alert("电源已连接", "电量 76%", MUSIC_PAGE, false),
            Self::Hover | Self::Rest(_) => {}
        }
    }
}

pub(crate) fn gallery(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let canvas = Canvas::GALLERY;
    for (index, scene) in SCENES.iter().copied().enumerate() {
        let mut stage = Stage::new(canvas, false);
        let mut photo = Picture::new(canvas);
        let point = match scene {
            Scene::Hover => Some(pos2(canvas.center(), 16.)),
            _ => None,
        };
        let idle = if let Scene::Rest(seconds) = scene {
            f64::from(seconds)
        } else {
            0.
        };
        for frame in 0..75 {
            if frame == 1 {
                scene.enter(&mut stage.app);
            }
            let pointer = Pointer {
                at: point,
                ..Default::default()
            };
            let output = stage.frame(frame, idle, &pointer, matches!(scene, Scene::Settings(3)));
            photo.capture(&stage.ctx, output, frame == 74);
        }
        output::png(
            &folder.join(format!("scene-{index}.png")),
            canvas,
            &photo.bytes,
        )?;
    }
    Ok(())
}
