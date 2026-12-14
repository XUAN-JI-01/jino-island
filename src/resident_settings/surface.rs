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
        let dark = ui.visuals().dark_mode;
        let back = if festive {
            Color32::from_rgb(59, 10, 23)
        } else if dark {
            Color32::from_rgb(19, 25, 36)
        } else {
            Color32::from_rgb(224, 231, 240)
        };
        painter.rect_filled(stage, 10., back);
        let glass = app.effective_skin();
        if !festive && glass == crate::model::Skin::Liquid {
            let mut mesh = egui::Mesh::default();
            let canvas = stage.shrink2(egui::vec2(12., 2.));
            let colors = [
                (0., [30, 43, 59]),
                (0.44, [76, 109, 129]),
                (0.73, [54, 76, 85]),
                (1., [33, 41, 54]),
            ];
            for (i, (position, [r, g, b])) in colors.into_iter().enumerate() {
                let x = canvas.left() + position * canvas.width();
                let col = Color32::from_rgb(r, g, b);
                mesh.colored_vertex(egui::pos2(x, canvas.top()), col);
                mesh.colored_vertex(egui::pos2(x, canvas.bottom()), col);
                if i > 0 {
                    let next = i as u32 * 2;
                    mesh.add_triangle(next - 2, next - 1, next);
                    mesh.add_triangle(next, next - 1, next + 1);
                }
            }
            painter.add(egui::Shape::mesh(mesh));
        }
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
