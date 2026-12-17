use super::*;
use crate::extras::{settings_card, settings_hint, settings_label};
use egui::{vec2, Rect};

impl App {
    pub(super) fn finish_home_preview(&self,ui:&egui::Ui,start:usize){
        if let Some(colors)=self.skin_palette().filter(|_|!self.new_year()){
            let layer=ui.layer_id();
            let end=crate::skin_paint::shape_count(ui.ctx(),layer);
            crate::skin_paint::recolor_layer(ui.ctx(),layer,&[(start,end)],&colors);
        }
    }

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
                crate::visual::preview_stage(ui,back,self.new_year(),self.effective_skin()==crate::model::Skin::Liquid);
                let rect=Rect::from_center_size(back.center(),vec2(width*scale,height*scale));
                ui.painter().rect_filled(rect,18.,self.preview_fill());
                if self.glassy(){ui.painter().rect_stroke(rect,18.,egui::Stroke::new(1_f32,Color32::from_white_alpha(60)),egui::StrokeKind::Inside);}
                let first=crate::skin_paint::shape_count(ui.ctx(),ui.layer_id());
                let origin = rect.min - vec2(0., 26.) * scale;
                let c = Card::new(ui, origin, rect.intersect(ui.clip_rect())).scaled(0., 0., scale);
                self.overview_board(&c, &env, &mut Vec::new(), true);
                self.finish_home_preview(ui,first);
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
