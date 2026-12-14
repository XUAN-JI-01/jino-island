use super::{egui, App, Card};
use crate::app::PW;

pub(super) const CLOCK: usize = 100;
pub(super) const HEIGHT: f32 = 95.;
const COLUMN_GAP: f32 = 6.;
const ROW_GAP: f32 = 5.;

pub(crate) struct Layout {
    pub(crate) width: f32,
    pub(super) clock: egui::Vec2,
    pub(super) clock_at: egui::Pos2,
    pub(super) clock_page: Option<usize>,
    pub(super) tiles: Vec<Tile>,
    pub(crate) pages: usize,
}

pub(super) struct Tile {
    pub id: usize,
    pub x: f32,
    pub y: f32,
    pub size: egui::Vec2,
    pub page: usize,
}

pub(super) struct Resize {
    pub id: usize,
    initial: egui::Vec2,
    horizontal: SnapAxis,
    vertical: SnapAxis,
}

#[derive(Default)]
struct SnapAxis {
    stops: Vec<f32>,
    locked: Option<f32>,
}

impl SnapAxis {
    fn apply(&mut self, raw: f32) -> f32 {
        if let Some(value) = self.locked {
            if (raw-value).abs() <= 8. { return value; }
        }
        self.locked = self.stops.iter().copied().filter(|&value| (raw-value).abs() <= 4.)
            .min_by(|a,b| (raw-a).abs().total_cmp(&(raw-b).abs()));
        self.locked.unwrap_or(raw)
    }
}

impl Layout {
    pub(super) fn tile_rect(&self, id: usize) -> Option<egui::Rect> {
        if id == CLOCK { return Some(egui::Rect::from_min_size(self.clock_at, self.clock)); }
        self.tiles.iter().find(|tile| tile.id==id)
            .map(|tile| egui::Rect::from_min_size(egui::pos2(tile.x,tile.y), tile.size))
    }

    fn start_resize(&self, id:usize, page:usize, rect:egui::Rect) -> Resize {
        let mut horizontal = SnapAxis::default();
        let mut vertical = SnapAxis::default();
        let mut add = |other:egui::Rect| {
            // Width changes move the following columns. Only stationary edges can anchor a drag.
            // In a column of its own, a tile can also match the width of a peer.
            horizontal.stops.push(other.width());
            if other.left() <= rect.left() + 0.5 {
                horizontal.stops.push(other.right()-rect.left());
            }
            // A row below the handle moves with it, so its top cannot be a stable target.
            if (other.left()-rect.left()).abs()>0.5 || other.bottom() <= rect.top() {
                vertical.stops.extend([other.top()-rect.top(), other.bottom()-rect.top()]);
            }
        };
        for tile in self.tiles.iter().filter(|tile|tile.page==page && tile.id!=id) {
            add(egui::Rect::from_min_size(egui::pos2(tile.x,tile.y),tile.size));
        }
        if id!=CLOCK && self.clock_page.is_none_or(|p|p==page) { add(egui::Rect::from_min_size(self.clock_at,self.clock)); }
        vertical.stops.push(HEIGHT-rect.top());
        let min=limit(id, egui::Vec2::ZERO);
        let max=limit(id, egui::Vec2::INFINITY);
        horizontal.stops.retain(|&v|(min.x..=max.x).contains(&v));
        vertical.stops.retain(|&v|(min.y..=max.y).contains(&v));
        Resize {id, initial:rect.size(), horizontal, vertical}
    }
}

pub(super) fn limit(id: usize, size: egui::Vec2) -> egui::Vec2 {
    let (min_w, max_w, min_h) = if id == CLOCK { (84., 240., 68.) } else { (82., 280., 36.) };
    egui::vec2(size.x.clamp(min_w, max_w), size.y.clamp(min_h, HEIGHT))
}

impl App {
    pub(super) fn automatic_tile_layout(&self, available: f32) -> Layout {
        let widgets=self.home_widgets();
        let sizes=self.home_sizes();
        let mut tiles = Vec::<Tile>::with_capacity(widgets.len().min(super::dashboard::WIDGETS.len()));
        for &id in widgets {
            if super::dashboard::WIDGETS.contains(&id) && self.widget_enabled(id) && !tiles.iter().any(|tile| tile.id == id) {
                tiles.push(Tile { id, x: 0., y: 0., size: egui::Vec2::ZERO, page: 0 });
            }
        }
        let size_for = |id, default| sizes.get(&id)
            .map_or(default, |&[w, h]| limit(id, egui::vec2(f32::from(w), f32::from(h))));
        let mut clock = size_for(CLOCK, egui::vec2(122., HEIGHT));
        clock.x=clock.x.min((available-40.-7.-82.).max(56.));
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
            // A saved tile is always authoritative. Other tiles use the full
            // column width, and a lone tile may use the otherwise empty row.
            for tile in &mut tiles[start..index] {
                if !sizes.contains_key(&tile.id) {
                    tile.size.x = col_width;
                    if index == start + 1 {
                        tile.size.y = HEIGHT;
                    }
                }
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
        Layout { width: (40. + first_x + widest).max(PW), clock, clock_at:egui::Pos2::ZERO, clock_page:None, tiles, pages: page + 1 }
    }

    pub(super) fn draw_home_alignment(&self, c:&Card, left:f32, top:f32, layout:&Layout, page:usize) {
        let Some(drag)=&self.dabai.home.resizing else {return};
        let Some(rect)=layout.tile_rect(drag.id) else {return};
        let ink=self.tab_color(&crate::dabai::Tab::Home);
        let right=left+rect.right();
        let bottom=top+rect.bottom();
        if drag.horizontal.locked.is_some() {
            let mut start = rect.top();
            let mut end = rect.bottom();
            let peers = std::iter::once((CLOCK,egui::Rect::from_min_size(layout.clock_at,layout.clock)))
                .chain(layout.tiles.iter().filter(|tile|tile.page==page).map(|tile|
                    (tile.id,egui::Rect::from_min_size(egui::pos2(tile.x,tile.y),tile.size))));
            for (_, other) in peers.filter(|(id,_)| *id!=drag.id) {
                if (other.right()-rect.right()).abs()<0.6 {
                    start=start.min(other.top()); end=end.max(other.bottom());
                } else if (other.width()-rect.width()).abs()<0.6 {
                    let peer_edge=left+other.right();
                    c.seg((peer_edge,top+other.top()),(peer_edge,top+other.bottom()),1.,ink);
                }
            }
            c.seg((right,top+start),(right,top+end),1.,ink);
        }
        if drag.vertical.locked.is_some() {
            let edge=layout.tiles.iter().filter(|tile|tile.page==page).map(|tile|tile.x+tile.size.x).fold(layout.clock.x,f32::max);
            c.seg((left,bottom),(left+edge,bottom),1.,ink);
        }
    }

    pub(super) fn resize_home_tile(&mut self, c: &Card, id: usize, left: f32, top: f32, layout:&Layout, page:usize) {
        if !c.live { return; }
        let Some(rect) = layout.tile_rect(id) else {return};
        let (x,y,size) = (left+rect.left(), top+rect.top(), rect.size());
        let (right, bottom) = (x + size.x, y + size.y);
        let grip = c.hit_drag(right - 15., bottom - 15., 15., 15., ("home-resize", id))
            .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
        let over_tile = c.ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| c.rect(x, y, size.x, size.y).contains(p));
        if self.editing_home() || over_tile || grip.dragged() {
            for offset in [4., 7.] {
                c.seg((right - offset - 3., bottom - 3.), (right - 3., bottom - offset - 3.), 1., crate::theme::GRAY);
            }
        }
        let pointer = c.ui.input(|i| (i.pointer.press_origin(), i.pointer.interact_pos()));
        if grip.drag_started() {
            self.dabai.home.resizing = Some(layout.start_resize(id, page, rect));
        }
        if let Some(drag) = self.dabai.home.resizing.as_mut() {
            if drag.id != id { return; }
            if let (Some(start), Some(now)) = pointer {
                let delta = (now - start) / c.s;
                let raw = limit(id, drag.initial + delta);
                let width = if delta.x.abs()>0.5 {drag.horizontal.apply(raw.x)} else {drag.horizontal.locked=None;raw.x};
                let height = if delta.y.abs()>0.5 {drag.vertical.apply(raw.y)} else {drag.vertical.locked=None;raw.y};
                let value = [width.round() as u16, height.round() as u16];
                if let Some(d)=self.dabai.home.edit.as_mut(){d.sizes.insert(id,value);}else{self.settings.dabai.home_tile_sizes.insert(id, value);}
            }
            self.forced_open_until = self.forced_open_until.max(self.t + 0.5);
            c.ui.ctx().request_repaint();
            if grip.drag_stopped() || !c.ui.input(|i| i.pointer.primary_down()) {
                if self.dabai.home.edit.is_none(){self.settings.save();}
                self.dabai.home.resizing = None;
            }
        }
    }
}
