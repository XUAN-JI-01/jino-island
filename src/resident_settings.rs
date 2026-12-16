//! Reorder the same grouped status items used by the capsule, including saved hidden items.
use crate::{
    app::App,
    bar_layout::*,
    paint::{self, Card, H},
    resident_date::ResidentDay,
    theme::{self, W},
};
use eframe::egui::{self, Color32, Rect};
mod components;
mod idle;
mod order;
mod surface;
use components::Samples;
use surface::Surface;
fn crossing(from: usize, to: usize, cursor: egui::Pos2, cell: Rect) -> bool {
    cell.contains(cursor)
        && match from.cmp(&to) {
            std::cmp::Ordering::Less => cursor.x >= cell.center().x,
            std::cmp::Ordering::Greater => cursor.x <= cell.center().x,
            std::cmp::Ordering::Equal => false,
        }
}
impl App {
    pub(crate) fn resident_order_settings(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(crate::tr!("常驻顺序", "Status item order"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let name = crate::tr!("恢复默认", "Reset");
                let response = crate::visual::action_button(ui, 80., name, None);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name));
                if response.clicked() {
                    self.settings.resident_order.clear();
                    self.settings.save();
                    ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                }
            });
        });
        ui.add_space(12.);
        let mut order = self.editable_resident_order();
        let samples = Samples::read(self);
        let (items, width) = samples.items(self, ui.ctx(), &order);
        let list_id = ui.id();
        let available = ui.available_width();
        let surface_width = ((width+if self.new_year(){72.}else{0.}) * 0.75 + 28.).max(available);
        let scrolling = surface_width > available + 0.5;
        let mut strip = |ui: &mut egui::Ui| {
            let surface = Surface::new(self, ui, width, surface_width);
            let painter_id = ui.layer_id();
            let shapes_start = crate::skin_paint::shape_count(ui.ctx(), painter_id);
            let mut canvas = Card::new(ui, surface.body.min, surface.stage);
            canvas.s = surface.scale;
            let payload = egui::DragAndDrop::payload::<ResidentItem>(ui.ctx());
            let dragging = payload
                .as_deref()
                .and_then(|item| order.iter().position(|row| row == item));
            let cursor = ui.ctx().pointer_interact_pos();
            let held = ui.input(|i| i.pointer.primary_down());
            if scrolling && dragging.is_some() {
                if let Some(point) = cursor {
                    surface.reveal_edge(ui, point);
                }
            }
            let mut change = None;
            for item in &items {
                let key = &item.key;
                let Some(idx) = order.iter().position(|row| row == key) else {
                    continue;
                };
                let left = item.left;
                let right = left + item.width;
                let cell = canvas.rect(left - 5., 1., item.width + 10., 28.);
                let id = match key {
                    ResidentItem::Builtin(slot) => list_id.with(("resident-icon", slot)),
                    _ => list_id.with(("resident-source", key)),
                };
                let hit = ui
                    .interact(cell, id, egui::Sense::click_and_drag())
                    .on_hover_cursor(egui::CursorIcon::Grab);
                if hit.drag_started() {
                    hit.dnd_set_drag_payload(key.clone());
                }
                if let (Some(from), Some(pointer)) = (dragging, cursor) {
                    if held && surface.view.contains(pointer) && crossing(from, idx, pointer, cell)
                    {
                        change = Some((from, idx));
                    }
                }
                let is_dragged = dragging == Some(idx);
                let mut shift = 0.;
                if is_dragged {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    if let Some(p) = cursor {
                        shift = surface.slot_offset(p, left, right, width);
                    }
                } else if hit.hovered() {
                    ui.painter()
                        .rect_filled(cell, 6., Color32::from_white_alpha(18));
                }
                let (active, name) = (item.active, &item.name);
                let visual = canvas
                    .shifted(shift, 0.)
                    .faded(if active || is_dragged { 1. } else { 0.38 })
                    .ghost();
                samples.draw(self, &visual, item);
                if is_dragged {
                    let anchor = egui::pos2(cell.center().x, surface.body.bottom() + 6.);
                    ui.painter().line_segment(
                        [anchor, anchor + egui::vec2(0., 6.)],
                        egui::Stroke::new(2., theme::BLUE),
                    );
                }
                if hit.has_focus() {
                    let direction = ui.input(|i| {
                        if i.key_pressed(egui::Key::ArrowLeft) {
                            -1
                        } else if i.key_pressed(egui::Key::ArrowRight) {
                            1
                        } else {
                            0
                        }
                    });
                    if direction != 0 {
                        let target = idx.saturating_add_signed(direction).min(order.len() - 1);
                        if target != idx {
                            change = Some((idx, target));
                        }
                    }
                }
                hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
                hit.on_hover_text(name);
            }
            if let Some(colors) = self.skin_palette().filter(|_| !self.new_year()) {
                let end = crate::skin_paint::shape_count(ui.ctx(), painter_id);
                crate::skin_paint::recolor_layer(
                    ui.ctx(),
                    painter_id,
                    &[(shapes_start, end)],
                    &colors,
                );
            }
            if let Some((from, to)) = change {
                let item = order.remove(from);
                order.insert(to, item);
                self.settings.resident_order.clone_from(&order);
                if !held {
                    self.settings.save();
                }
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            }
            if dragging.is_some() && ui.input(|i| i.pointer.any_released()) {
                self.settings.save();
            }
            ui.painter().text(
                egui::pos2(surface.view.center().x, surface.stage.bottom() - 22.),
                egui::Align2::CENTER_CENTER,
                crate::tr!(
                    "在此拖动组件排序 · 在桌面胶囊上按住 Alt 拖动",
                    "Drag to reorder here · Alt-drag on the desktop capsule"
                ),
                theme::font(11., W::Regular),
                Color32::from_gray(160),
            );
        };
        if scrolling {
            egui::ScrollArea::horizontal()
                .id_salt("resident-strip")
                .drag_to_scroll(false)
                .show(ui, strip);
        } else {
            strip(ui);
        }
        ui.add_space(8.);
        ui.label(
            egui::RichText::new(crate::tr!(
                "灰色图标为暂未显示的组件；位置会保留。",
                "Hidden items appear gray and retain their position."
            ))
            .size(11.)
            .color(ui.visuals().weak_text_color()),
        );
    }
}
