use super::{
    tile_layout::{Layout, CLOCK, HEIGHT},
    App, Card,
};
use eframe::egui::{self, Pos2, Rect, Vec2};
use std::collections::BTreeMap;

const GAP: f32 = 5.;
const HOME_MAX_WIDTH: f32 = 840.;

pub(super) struct Move {
    pub(super) id: usize,
    page: usize,
    offset: Vec2,
    target: Pos2,
    width: f32,
    visible: f32,
}

#[derive(Clone, Copy)]
struct Slot {
    id: usize,
    page: usize,
    rect: Rect,
}

fn bounded(point: Pos2, size: Vec2, width: f32) -> Pos2 {
    egui::pos2(
        point.x.clamp(0., (width - size.x).max(0.)),
        point.y.clamp(0., (HEIGHT - size.y).max(0.)),
    )
}

fn snap(point: Pos2, size: Vec2, width: f32, neighbours: &[Slot], page: usize, id: usize) -> Pos2 {
    let choose = |current: f32, choices: &[f32]| {
        choices
            .iter()
            .copied()
            .filter(|stop| (current - stop).abs() < 5.)
            .min_by(|a, b| (current - a).abs().total_cmp(&(current - b).abs()))
            .unwrap_or(current)
    };
    let mut xs = vec![0., width - size.x, (width - size.x) * 0.5];
    let mut ys = vec![0., HEIGHT - size.y, (HEIGHT - size.y) * 0.5];
    for s in neighbours.iter().filter(|s| s.id != id && s.page == page) {
        let r = s.rect;
        xs.extend([
            r.left(),
            r.center().x - size.x * 0.5,
            r.right() - size.x,
            r.right() + GAP,
            r.left() - GAP - size.x,
        ]);
        ys.extend([
            r.top(),
            r.center().y - size.y * 0.5,
            r.bottom() - size.y,
            r.bottom() + GAP,
            r.top() - GAP - size.y,
        ]);
    }
    bounded(
        egui::pos2(choose(point.x, &xs), choose(point.y, &ys)),
        size,
        width,
    )
}

fn clear(rect: Rect, page: usize, occupied: &[Slot]) -> bool {
    occupied
        .iter()
        .all(|s| s.page != page || !s.rect.expand(GAP - 0.25).intersects(rect))
}

/// Only displaced tiles need a search. Candidate edges cover every free rectangle
/// between the board boundary and stationary neighbours.
fn nearest(slot: Slot, width: f32, occupied: &[Slot]) -> Slot {
    let size = slot.rect.size();
    let last = occupied
        .iter()
        .map(|s| s.page)
        .max()
        .unwrap_or(0)
        .max(slot.page);
    for page in slot.page..=last + 1 {
        let mut xs = vec![0., slot.rect.left(), width - size.x];
        let mut ys = vec![0., slot.rect.top(), HEIGHT - size.y];
        for r in occupied.iter().filter(|s| s.page == page).map(|s| s.rect) {
            xs.extend([r.right() + GAP, r.left() - GAP - size.x]);
            ys.extend([r.bottom() + GAP, r.top() - GAP - size.y]);
        }
        let mut best = None;
        let mut distance = f32::INFINITY;
        for &x in &xs {
            for &y in &ys {
                let at = egui::pos2(x, y);
                if bounded(at, size, width) != at {
                    continue;
                }
                let rect = Rect::from_min_size(at, size);
                let score = at.distance_sq(slot.rect.min);
                if score < distance && clear(rect, page, occupied) {
                    best = Some(Slot { rect, page, ..slot });
                    distance = score;
                }
            }
        }
        if let Some(result) = best {
            return result;
        }
    }
    unreachable!("a new empty page always fits one bounded tile")
}

impl Layout {
    fn slots(&self, current: usize) -> Vec<Slot> {
        std::iter::once(Slot {
            id: CLOCK,
            page: self.clock_page.unwrap_or(current),
            rect: Rect::from_min_size(self.clock_at, self.clock),
        })
        .chain(self.tiles.iter().map(|t| Slot {
            id: t.id,
            page: t.page,
            rect: Rect::from_min_size(egui::pos2(t.x, t.y), t.size),
        }))
        .collect()
    }

    fn arrange(
        &mut self,
        width: f32,
        saved: &BTreeMap<usize, [u16; 3]>,
        moving: Option<&Move>,
        resizing: Option<usize>,
    ) {
        let mut slots = self.slots(0);
        let count = slots.len();
        for s in &mut slots {
            let mut pos = s.rect.min;
            s.page = 0;
            if let Some(&[_, x, y]) = saved.get(&s.id) {
                pos = egui::pos2(f32::from(x), f32::from(y));
            }
            if let Some(m) = moving.filter(|m| m.id == s.id) {
                s.page = m.page;
                pos = m.target;
            }
            s.rect = Rect::from_min_size(bounded(pos, s.rect.size(), width), s.rect.size());
        }
        let priority = moving.map(|m| m.id).or(resizing);
        slots.sort_by_key(|s| (Some(s.id) != priority, !saved.contains_key(&s.id)));
        let mut placed = Vec::with_capacity(count);
        let mut displaced = Vec::new();
        for s in slots {
            if clear(s.rect, s.page, &placed) {
                placed.push(s);
            } else {
                displaced.push(s);
            }
        }
        for s in displaced {
            let fit = nearest(s, width, &placed);
            placed.push(fit);
        }
        if moving.is_none() {
            let mut pages: Vec<_> = placed.iter().map(|s| s.page).collect();
            pages.sort_unstable();
            pages.dedup();
            for slot in &mut placed {
                slot.page = pages
                    .binary_search(&slot.page)
                    .expect("page came from placed slots");
            }
        }
        for s in &placed {
            if s.id == CLOCK {
                self.clock_at = s.rect.min;
                self.clock_page = Some(s.page);
            } else if let Some(tile) = self.tiles.iter_mut().find(|t| t.id == s.id) {
                tile.x = s.rect.left();
                tile.y = s.rect.top();
                tile.page = s.page;
            }
        }
        self.pages = placed.iter().map(|s| s.page).max().unwrap_or(0) + 1;
    }
}

impl App {
    pub(crate) fn preferred_home_width(&self) -> f32 {
        if self.overview_mode() {
            return crate::app::PW;
        }
        if let Some(drag) = &self.dabai.home.moving {
            return drag.visible;
        }
        // A manual move can make the content wider, but must not recenter the
        // native window under the pointer on release. Keep overflow pannable.
        self.automatic_tile_layout(f32::INFINITY)
            .width
            .min(HOME_MAX_WIDTH)
    }

    pub(crate) fn home_tile_layout(&self, available: f32) -> Layout {
        let mut layout = self.automatic_tile_layout(available);
        let state = &self.dabai.home;
        let saved = self.home_positions();
        if !saved.is_empty() || state.moving.is_some() {
            let board = (available - 40.).max(1.);
            for tile in &mut layout.tiles {
                if let Some(&[w, h]) = self.home_sizes().get(&tile.id) {
                    tile.size =
                        super::tile_layout::limit(tile.id, egui::vec2(f32::from(w), f32::from(h)));
                    tile.size.x = tile.size.x.min(board);
                }
            }
            if let Some(&[w, h]) = self.home_sizes().get(&CLOCK) {
                layout.clock =
                    super::tile_layout::limit(CLOCK, egui::vec2(f32::from(w), f32::from(h)));
                layout.clock.x = layout.clock.x.min(board);
            }
            let packed;
            let positions = if state.moving.is_some() && saved.values().any(|v| v[0] != 0) {
                packed = BTreeMap::new();
                &packed
            } else {
                saved
            };
            layout.arrange(
                board,
                positions,
                state.moving.as_ref(),
                state.resizing.as_ref().map(|r| r.id),
            );
        }
        layout
    }

    pub(crate) fn home_canvas(&self, view: f32) -> (Layout, f32) {
        let auto = self.automatic_tile_layout(f32::INFINITY);
        let mut width = self
            .dabai
            .home
            .moving
            .as_ref()
            .map_or(view.max(auto.width), |m| m.width);
        for (id, [_, x, _]) in self.home_positions() {
            if let Some(rect) = auto.tile_rect(*id) {
                width = width.max(40. + f32::from(*x) + rect.width());
            }
        }
        let mut layout = self.home_tile_layout(width);
        if layout.pages > 1
            && self.home_positions().values().any(|p| p[0] != 0)
            && self.dabai.home.moving.is_none()
            && self.dabai.home.resizing.is_none()
        {
            // A legacy multi-page arrangement can strand the clock in a column of its own.
            // Pack all tiles on the same row without rewriting saved positions.
            layout = auto;
        }
        if layout.pages > 1 {
            // One pass with sufficient spare room even when a saved clock is in the middle.
            width +=
                layout.tiles.iter().map(|t| t.size.x + GAP).sum::<f32>() + layout.clock.x + GAP;
            layout = self.home_tile_layout(width);
        }
        let extent = layout
            .slots(0)
            .iter()
            .map(|s| s.rect.right() + 40.)
            .fold(view, f32::max);
        (layout, extent)
    }

    pub(super) fn move_guides(&self, c: &Card, left: f32, top: f32, layout: &Layout) {
        let Some(m) = &self.dabai.home.moving else {
            return;
        };
        let Some(r) = layout.tile_rect(m.id) else {
            return;
        };
        let ink = egui::Color32::from_rgb(67, 222, 231);
        for s in layout.slots(0).iter().filter(|s| s.id != m.id) {
            let other = s.rect;
            for (x, x2) in [
                (r.left(), other.left()),
                (r.right(), other.right()),
                (r.center().x, other.center().x),
            ] {
                if (x - x2).abs() < 0.55 {
                    c.seg(
                        (left + x, top + r.top().min(other.top())),
                        (left + x, top + r.bottom().max(other.bottom())),
                        0.85,
                        ink,
                    );
                    break;
                }
            }
            for (y, y2) in [
                (r.top(), other.top()),
                (r.bottom(), other.bottom()),
                (r.center().y, other.center().y),
            ] {
                if (y - y2).abs() < 0.55 {
                    c.seg(
                        (left + r.left().min(other.left()), top + y),
                        (left + r.right().max(other.right()), top + y),
                        0.85,
                        ink,
                    );
                    break;
                }
            }
        }
    }

    pub(super) fn move_home_tile(
        &mut self,
        c: &Card,
        id: usize,
        hit: &egui::Response,
        layout: &Layout,
        left: f32,
        page: usize,
        width: f32,
    ) {
        if !c.live {
            return;
        }
        let pointer = c.ui.input(|i| {
            (
                i.pointer.press_origin(),
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.key_pressed(egui::Key::Escape),
            )
        });
        let Some(rect) = layout.tile_rect(id) else {
            return;
        };
        let origin = egui::vec2(left, 37.);
        if hit.drag_started() && self.dabai.home.resizing.is_none() {
            if let Some(start) = pointer.0 {
                self.dabai.home.moving = Some(Move {
                    id,
                    page,
                    offset: c.to_local(start) - origin - rect.min,
                    target: rect.min,
                    width,
                    visible: self.expanded_width(),
                });
            }
        }
        let Some(drag) = self.dabai.home.moving.as_mut().filter(|m| m.id == id) else {
            return;
        };
        if pointer.3 {
            self.dabai.home.moving = None;
            return;
        }
        if let Some(p) = pointer.1 {
            let board = width - 40.;
            let local = c.to_local(p) - origin;
            drag.target = snap(
                local - drag.offset,
                rect.size(),
                board,
                &layout.slots(page),
                drag.page,
                id,
            );
        }
        self.forced_open_until = self.forced_open_until.max(self.t + 0.5);
        c.ui.ctx().request_repaint();
        if hit.drag_stopped() || !pointer.2 {
            let (after, _) = self.home_canvas(width);
            let positions = if let Some(d) = &mut self.dabai.home.edit {
                &mut d.positions
            } else {
                &mut self.settings.dabai.home_tile_positions
            };
            for s in after.slots(page) {
                positions.insert(
                    s.id,
                    [
                        s.page as u16,
                        s.rect.left().round() as u16,
                        s.rect.top().round() as u16,
                    ],
                );
            }
            self.dabai.home.moving = None;
            if !self.editing_home() {
                self.settings.save();
            }
        }
    }
}
