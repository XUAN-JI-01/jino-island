//! Editing uses a layout-only draft. Saving unrelated settings cannot commit it.
use super::*;
use std::collections::BTreeMap;
type Sizes = BTreeMap<usize, [u16; 2]>;
type Positions = BTreeMap<usize, [u16; 3]>;
pub(super) struct Draft {
    pub(super) widgets: Vec<usize>,
    pub(super) sizes: Sizes,
    pub(super) positions: Positions,
    pub(super) picker: bool,
    scroll: f32,
}

impl App {
    pub(crate) fn editing_home(&self) -> bool {
        self.dabai.home.edit.is_some()
    }
    pub(super) fn home_widgets(&self) -> &[usize] {
        self.dabai
            .home
            .edit
            .as_ref()
            .map_or(&self.settings.dabai.home_widgets, |d| &d.widgets)
    }
    pub(super) fn home_sizes(&self) -> &Sizes {
        self.dabai
            .home
            .edit
            .as_ref()
            .map_or(&self.settings.dabai.home_tile_sizes, |d| &d.sizes)
    }
    pub(super) fn home_positions(&self) -> &Positions {
        self.dabai
            .home
            .edit
            .as_ref()
            .map_or(&self.settings.dabai.home_tile_positions, |d| &d.positions)
    }
    pub(super) fn start_layout(&mut self) {
        let prefs = &self.settings.dabai;
        let h = &mut self.dabai.home;
        h.moving = None;
        h.resizing = None;
        h.edit = Some(Draft {
            widgets: prefs.home_widgets.clone(),
            sizes: prefs.home_tile_sizes.clone(),
            positions: prefs.home_tile_positions.clone(),
            picker: false,
            scroll: h.scroll,
        });
    }
    pub(crate) fn finish_layout(&mut self, save: bool) {
        let h = &mut self.dabai.home;
        let Some(d) = h.edit.take() else {
            return;
        };
        h.moving = None;
        h.resizing = None;
        let board = std::mem::take(&mut h.board);
        h.scroll = d.scroll;
        h.leave_face(self.t);
        if save {
            let prefs = &mut self.settings.dabai;
            prefs.atmosphere.overview = Some(true);
            if board.pending.is_some() {
                prefs.atmosphere.board = board.pending;
            }
            h.scroll = 0.;
            self.settings.save();
        }
    }
    pub(crate) fn layout_escape(&mut self) {
        if let Some(d) = self.dabai.home.edit.as_mut() {
            if d.picker {
                d.picker = false;
                return;
            }
        }
        self.finish_layout(false);
    }
    pub(super) fn edit_button(&mut self, c: &Card, x: f32, y: f32) {
        let label = crate::tr!("自定义首页", "Customize Home");
        let r = c
            .hit(x - 15., y - 15., 30., 30., "home-layout")
            .on_hover_text(label)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, c.live, label));
        let ink = Color32::from_rgb(112, 215, 255);
        c.circle(
            x,
            y,
            13.,
            crate::paint::alpha(ink, if r.hovered() { 0.26 } else { 0.13 }),
        );
        // Pencil tip, shaft and cap.
        c.seg((x - 3., y + 3.), (x + 3., y - 3.), 3.7, ink);
        c.seg((x + 4., y - 4.), (x + 5.2, y - 5.2), 3.7, ink);
        c.seg((x - 3.5, y + 3.5), (x - 5.2, y + 5.2), 1.6, ink);
        c.seg((x - 6., y + 6.7), (x + 6., y + 6.7), 1.35, ink);
        if r.clicked() {
            self.start_layout();
        }
    }
    pub(super) fn edit_panel(&mut self, c: &Card) {
        let d = self.dabai.home.edit.as_ref().unwrap();
        let picker = d.picker;
        if picker {
            self.board_picker(c);
        }
        let y = 185.;
        let mut commands = vec![("home-layout", crate::tr!("取消", "Cancel"), 55.)];
        if picker {
            commands.push(("home-picker", crate::tr!("返回布局", "Layout"), 94.));
        } else {
            commands.push(("home-picker", crate::tr!("＋ 组件", "＋ Add"), 69.));
            commands.push(("board-undo", crate::tr!("撤销", "Undo"), 54.));
        }
        commands.push(("home-save", crate::tr!("保存", "Save"), 62.));
        let total = commands.iter().map(|t| t.2).sum::<f32>() + (commands.len() - 1) as f32 * 7.;
        let scale = ((self.expanded_width() - 30.) / total).min(1.);
        let mut x = 209.5 - total * scale * 0.5;
        for (id, title, w) in commands {
            let w = w * scale;
            let r = c
                .hit(x, y - 14., w, 28., id)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, c.live, title));
            let save = id == "home-save";
            let accent = Color32::from_rgb(67, 204, 255);
            let ink = if save {
                Color32::from_rgb(5, 24, 33)
            } else if id == "home-picker" {
                accent
            } else {
                theme::WHITE
            };
            c.fill(
                x,
                y - 14.,
                w,
                28.,
                14.,
                if save {
                    if r.hovered() {
                        Color32::from_rgb(140, 229, 255)
                    } else {
                        accent
                    }
                } else {
                    crate::paint::alpha(ink, if r.hovered() { 0.23 } else { 0.105 })
                },
            );
            c.centered_text(
                x + w * 0.5,
                y,
                title,
                12. * scale,
                W::Semibold,
                ink,
                H::Center,
            );
            x += w + 7. * scale;
            if r.clicked() {
                match id {
                    "home-layout" => self.finish_layout(false),
                    "home-save" => self.finish_layout(true),
                    "home-picker" => self.dabai.home.edit.as_mut().unwrap().picker = !picker,
                    "board-undo" => {
                        let e = &mut self.dabai.home.board;
                        if let Some(last) = e.undo.pop() {
                            e.pending = Some(last);
                            e.selected = None;
                            e.error = false;
                        }
                    }
                    _ => {}
                }
                break;
            }
        }
    }
    fn toggle_widget(&mut self, id: usize) {
        let h = &mut self.dabai.home;
        if let Some(d) = &mut h.edit {
            if d.widgets.contains(&id) {
                d.widgets.retain(|v| *v != id);
                d.positions.remove(&id);
            } else {
                d.widgets.push(id);
                h.scroll = f32::MAX;
            }
        }
    }
    pub(super) fn editor_tile(&mut self, c: &Card, id: usize, b: egui::Rect, ink: Color32) {
        let area = c.rect(b.left(), b.top(), b.width(), b.height());
        c.painter.rect_stroke(
            area,
            9. * c.s,
            egui::Stroke::new(c.s, crate::paint::alpha(ink, 0.60)),
            egui::StrokeKind::Inside,
        );
        if id == tile_layout::CLOCK {
            return;
        }
        let (x, y) = (b.right() - 11., b.top() + 10.);
        let r = c
            .hit(x - 10., y - 9., 20., 18., ("home-remove", id))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        c.circle(
            x,
            y,
            7.,
            if r.hovered() {
                Color32::from_rgb(255, 114, 98)
            } else {
                Color32::from_rgb(239, 241, 245)
            },
        );
        c.seg(
            (x - 3.5, y),
            (x + 3.5, y),
            1.8,
            Color32::from_rgb(20, 23, 26),
        );
        if r.clicked() {
            self.toggle_widget(id);
        }
    }
}
