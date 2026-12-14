use super::*;
use crate::extras::{settings_card, settings_hint, settings_label};
use egui::{vec2, Rect};

impl App {
    fn preview_board(&mut self, ui: &mut egui::Ui) {
        let now = chrono::Local::now();
        let env = crate::app::Env {
            date: now.format("%m月%d日").to_string(),
            today: now.format("%Y-%m-%d").to_string(),
            clock: now.format("%H:%M").to_string(),
            ..Default::default()
        };
        let (width, height) = (419., 152.);
        let avail = ui.available_width();
        let scale = ((avail - 18.) / width).clamp(0.80, 1.20);
        egui::ScrollArea::horizontal()
            .id_salt("home-preview")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let (back, _) = ui.allocate_exact_size(
                    vec2((width * scale + 16.).max(avail), height * scale + 16.),
                    egui::Sense::hover(),
                );
                ui.painter()
                    .rect_filled(back, 10., Color32::from_rgb(18, 24, 34));
                let rect =
                    Rect::from_center_size(back.center(), vec2(width * scale, height * scale));
                ui.painter().rect_filled(rect, 18., Color32::BLACK);
                let origin = rect.min - vec2(0., 26.) * scale;
                let c = Card::new(ui, origin, rect.intersect(ui.clip_rect())).scaled(0., 0., scale);
                self.overview_board(&c, &env, &mut Vec::new(), true);
            });
    }
    pub(super) fn home_widgets_settings(&mut self, ui: &mut egui::Ui) {
        settings_label(ui, crate::tr!("首页布局", "Home layout"));
        settings_card(ui, |ui| {
            if self.editing_home() {
                settings_hint(ui, "请先在首页保存或取消正在编辑的布局。");
                return;
            }
            self.preview_board(ui);
            self.board_settings(ui);
        });
    }
}
