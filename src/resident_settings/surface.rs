use super::*;
pub(super) struct Surface {
    pub stage: Rect,
    pub view: Rect,
    pub body: Rect,
    pub scale: f32,
}
impl Surface {
    pub fn new(app: &App, ui: &mut egui::Ui, width: f32, strip: f32) -> Self {
        let (stage, _) = ui.allocate_exact_size(egui::vec2(strip, 100.), egui::Sense::hover());
        let view = stage.intersect(ui.clip_rect());
        let painter = ui.painter_at(stage);
        let festive = app.new_year();
        let glass=app.effective_skin();
        crate::visual::preview_stage(ui,stage,festive,glass==crate::model::Skin::Liquid);
        let pill = app.settings.island_shape == crate::model::IslandShape::Pill;
        let room = if festive { 72. } else { 0. };
        let scale = ((strip - 28.) / (width + room)).min(1.);
        let body = Rect::from_min_size(
            egui::pos2(
                stage.center().x - width * scale / 2.,
                stage.top() + if pill { 4. } else { 0. },
            ),
            egui::vec2(width, 30.) * scale,
        );
        if festive {
            app.preview_festival(&painter, body.expand2(egui::vec2(room * scale * 0.5, 0.)));
        } else if pill {
            painter.rect_filled(body, 15. * scale, app.preview_fill());
        } else {
            crate::shape::fill(
                &painter,
                body,
                8. * scale,
                10. * scale,
                12. * scale,
                app.preview_fill(),
                1. / ui.ctx().pixels_per_point(),
            );
        }
        if !festive && (glass == crate::model::Skin::Liquid || glass.is_glass()) {
            let outline = egui::Stroke::new(1., Color32::from_white_alpha(60));
            match pill {
                true => {
                    painter.rect_stroke(body, 15. * scale, outline, egui::StrokeKind::Inside);
                }
                false => {
                    let edge = Rect::from_min_max(
                        body.min + egui::vec2(0.5, 0.),
                        body.max - egui::Vec2::splat(0.5),
                    );
                    painter.add(egui::Shape::line(
                        crate::shape::outline(edge, 8. * scale, 10. * scale, 12. * scale - 0.5),
                        outline,
                    ));
                }
            }
        }
        Self {
            stage,
            view,
            body,
            scale,
        }
    }
    pub fn reveal_edge(&self, ui: &egui::Ui, p: egui::Pos2) {
        if !self.view.contains(p) {
            return;
        }
        let delta = if p.x - self.view.left() < 20. && self.stage.left() < self.view.left() {
            8.
        } else if self.view.right() - p.x < 20. && self.view.right() < self.stage.right() {
            -8.
        } else {
            return;
        };
        ui.scroll_with_delta_animation(egui::vec2(delta, 0.), egui::style::ScrollAnimation::none());
        ui.ctx().request_repaint();
    }
    pub fn slot_offset(&self, p: egui::Pos2, left: f32, right: f32, full: f32) -> f32 {
        ((p.x - self.body.left()) / self.scale - (left + right) / 2.).clamp(-left, full - right)
    }
}
