use super::{App, Env};
use crate::bar_layout::ResidentItem;
use eframe::egui::{self, Pos2, Rect};

pub(super) struct Drag {
    slot: usize,
    item: ResidentItem,
    origin: Pos2,
    moved: bool,
}

impl App {
    pub(crate) fn horizontal_resident_slot_at(&self, layout: &crate::bar_layout::Layout, pos: Pos2, panel: Rect) -> Option<usize> {
        let x = (pos.x - panel.center().x) / self.resident_fit().max(0.01);
        layout.x.iter().enumerate().filter_map(|(slot, center)| {
            let distance = (x - (*center)?).abs();
            (distance <= layout.widths[slot] * 0.5 + 2.).then_some((slot, distance))
        }).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(slot, _)| slot)
    }

    fn resident_drop_slot(&self, pos: Pos2, panel: Rect) -> Option<usize> {
        if !panel.contains(pos) { return None; }
        if self.side() { self.side_resident_slot_at(pos, panel) }
        else { self.horizontal_resident_slot_at(&self.resident.current(), pos, panel) }
    }

    pub(super) fn handle_resident_sort(&mut self, ctx: &egui::Context, env: &Env, panel: Rect, ready: bool) -> bool {
        let alt = env.resident_alt_down || ctx.input(|i| i.modifiers.alt);
        let mut drag = self.resident_sort.take();
        if !ready || env.cancel_position_drag || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return drag.is_some();
        }
        if !alt && drag.is_none() { return false; }
        let cursor = env.cursor.or_else(|| ctx.pointer_interact_pos());
        let target = cursor.and_then(|p| self.resident_drop_slot(p, panel));
        if drag.is_none() {
            if let (Some(slot), Some(origin)) = (target, cursor) {
                if ctx.input(|i| i.pointer.primary_pressed()) {
                    drag = self.resident_item_for_slot(slot).map(|item| Drag { slot, item, origin, moved: false });
                }
            }
        }
        let Some(mut drag) = drag else {
            if alt && target.is_some() { ctx.set_cursor_icon(egui::CursorIcon::Grab); }
            return alt && target.is_some();
        };
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        self.hover_since = None;
        self.resident_press = None;
        drag.moved |= cursor.is_some_and(|p| p.distance_sq(drag.origin) >= 36.);
        // A live account or device can disappear mid-gesture. Never move its replacement.
        if self.resident_item_for_slot(drag.slot).as_ref() != Some(&drag.item) { return true; }
        let down = env.primary_down.unwrap_or_else(|| ctx.input(|i| i.pointer.primary_down()));
        if !down || ctx.input(|i| i.pointer.primary_released()) {
            if let Some(to) = target.filter(|to| drag.moved && *to != drag.slot) {
                if self.move_visible_resident_slot(drag.slot, to) {
                    ctx.request_repaint();
                }
            }
            return true;
        }
        if let (Some(to), Some(pos)) = (target.filter(|to| drag.moved && *to != drag.slot), cursor) {
            let marker = if self.side() {
                Rect::from_center_size(pos, egui::vec2(12., 2.))
            } else {
                let layout = self.resident.current();
                let x = layout.x[to].unwrap_or_default();
                let after = x > layout.x[drag.slot].unwrap_or_default();
                let edge = x + layout.widths[to] * if after { 0.5 } else { -0.5 };
                Rect::from_center_size(egui::pos2(panel.center().x + self.resident_fit()*edge, panel.center().y), egui::vec2(2., 15.))
            };
            ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, "resident-sort-marker".into()))
                .rect_filled(marker.intersect(panel), 1., crate::settings_theme::accent(ctx));
        }
        self.resident_sort = Some(drag);
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
        true
    }
}
