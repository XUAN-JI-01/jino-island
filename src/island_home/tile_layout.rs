use super::{egui, App, Card};
use crate::app::PW;

pub(super) const CLOCK: usize = 100;
const HEIGHT: f32 = 95.;
const COLUMN_GAP: f32 = 6.;
const ROW_GAP: f32 = 5.;

pub(crate) struct Layout {
    pub(crate) width: f32,
    pub(super) clock: egui::Vec2,
    pub(super) tiles: Vec<Tile>,
    pub(super) pages: usize,
}

pub(super) struct Tile {
    pub id: usize,
    pub x: f32,
    pub y: f32,
    pub size: egui::Vec2,
    pub page: usize,
}

fn limit(id: usize, size: egui::Vec2) -> egui::Vec2 {
    let (min_w, max_w, min_h) = if id == CLOCK { (84., 240., 68.) } else { (82., 280., 36.) };
    egui::vec2(size.x.clamp(min_w, max_w), size.y.clamp(min_h, HEIGHT))
}

impl App {
    pub(crate) fn home_tile_layout(&self, available: f32) -> Layout {
        let prefs = &self.settings.dabai;
        let mut tiles = Vec::<Tile>::with_capacity(7);
        for &id in &prefs.home_widgets {
            if super::dashboard::WIDGETS.contains(&id) && self.module_on(id) && !tiles.iter().any(|tile| tile.id == id) {
                tiles.push(Tile { id, x: 0., y: 0., size: egui::Vec2::ZERO, page: 0 });
            }
        }
        let size_for = |id, default| prefs.home_tile_sizes.get(&id)
            .map_or(default, |&[w, h]| limit(id, egui::vec2(f32::from(w), f32::from(h))));
        let clock = size_for(CLOCK, egui::vec2(122., HEIGHT));
        let count = tiles.len();
        let columns = count.div_ceil(2).max(1);
        let default_width = PW + count.saturating_sub(4).div_ceil(2) as f32 * 99.;
        let default_cell = (default_width - 169. - (columns - 1) as f32 * COLUMN_GAP) / columns as f32;
        let first_x = clock.x + 7.;
        let room = available - 40. - first_x;
        let mut index = 0;
        let mut x = 0.;
        let mut page = 0;
        let mut widest: f32 = 0.;
        while index < count {
            let start = index;
            let mut col_width: f32 = 0.;
            let mut y = 0.;
            while index < count {
                let tile = &mut tiles[index];
                let mut size = size_for(tile.id, egui::vec2(default_cell, 45.));
                if y + size.y > HEIGHT { break; }
                size.x = size.x.min(room);
                tile.y = y;
                tile.size = size;
                col_width = col_width.max(size.x);
                y += size.y + ROW_GAP;
                index += 1;
            }
            if x > 0. && x + col_width > room + 0.01 {
                x = 0.;
                page += 1;
            }
            for tile in &mut tiles[start..index] {
                tile.x = first_x + x;
                tile.page = page;
            }
            widest = widest.max(x + col_width);
            x += col_width + COLUMN_GAP;
        }
        Layout { width: (40. + first_x + widest).max(PW), clock, tiles, pages: page + 1 }
    }

    pub(super) fn resize_home_tile(&mut self, c: &Card, id: usize, x: f32, y: f32, size: egui::Vec2) {
        if !c.live { return; }
        let (right, bottom) = (x + size.x, y + size.y);
        let grip = c.hit_drag(right - 15., bottom - 15., 15., 15., ("home-resize", id))
            .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
        let over_tile = c.ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| c.rect(x, y, size.x, size.y).contains(p));
        if over_tile || grip.dragged() {
            for offset in [4., 7.] {
                c.seg((right - offset - 3., bottom - 3.), (right - 3., bottom - offset - 3.), 1., crate::theme::GRAY);
            }
        }
        let pointer = c.ui.input(|i| (i.pointer.press_origin(), i.pointer.interact_pos()));
        if grip.drag_started() {
            self.dabai.home.resizing = Some((id, size));
        }
        if let Some((active, initial)) = self.dabai.home.resizing {
            if active != id { return; }
            if let (Some(start), Some(now)) = pointer {
                let desired = limit(id, initial + (now - start) / c.s);
                let value = [desired.x.round() as u16, desired.y.round() as u16];
                self.settings.dabai.home_tile_sizes.insert(id, value);
            }
            self.forced_open_until = self.forced_open_until.max(self.t + 0.5);
            c.ui.ctx().request_repaint();
            if grip.drag_stopped() || !c.ui.input(|i| i.pointer.primary_down()) {
                self.settings.save();
                self.dabai.home.resizing = None;
            }
        }
    }
}
