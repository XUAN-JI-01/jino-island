//! Editing uses a layout-only draft. Saving unrelated settings cannot commit it.
use super::*;
use dashboard::{widget_tab, WIDGETS};
use std::collections::BTreeMap;
type Sizes = BTreeMap<usize, [u16; 2]>;
type Positions = BTreeMap<usize, [u16; 3]>;
pub(super) struct Draft {
    pub(super) widgets: Vec<usize>,
    pub(super) sizes: Sizes,
    pub(super) positions: Positions,
    pub(super) overview: bool,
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
        let overview = self.overview_mode();
        let prefs = &self.settings.dabai;
        let h = &mut self.dabai.home;
        h.moving = None;
        h.resizing = None;
        h.edit = Some(Draft {
            widgets: prefs.home_widgets.clone(),
            sizes: prefs.home_tile_sizes.clone(),
            positions: prefs.home_tile_positions.clone(),
            overview,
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
            prefs.home_widgets = d.widgets;
            prefs.home_tile_sizes = d.sizes;
            prefs.home_tile_positions = d.positions;
            prefs.atmosphere.overview = Some(d.overview);
            if d.overview && board.pending.is_some() {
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
        let overview = d.overview;
        let picker = d.picker;
        let mut toggle = None;
        if picker && overview {
            self.board_picker(c);
        } else if picker {
            let w = (self.expanded_width() - 40.).min(430.);
            let l = 209.5 - w * 0.5;
            let width = (w - 15.) / 4.;
            for (i, &id) in WIDGETS.iter().enumerate() {
                let tab = widget_tab(id);
                let active = d.widgets.contains(&id);
                let available = self.widget_enabled(id);
                let title = self.tab_name(&tab);
                let x = l + (i % 4) as f32 * (width + 5.);
                let y = 35. + (i / 4) as f32 * 29.;
                let ink = if available {
                    self.tab_color(&tab)
                } else {
                    theme::GRAY
                };
                let r = c.hit(x, y, width, 25., ("pick-home", id));
                let hover = r.hovered();
                let alpha = if active {
                    0.20
                } else if hover {
                    0.16
                } else {
                    0.065
                };
                c.fill(x, y, width, 25., 8., crate::paint::alpha(ink, alpha));
                crate::desk_ui::icon(c, self.tab_icon(&tab), x + 6., y + 6., 13., ink);
                c.centered_text(
                    x + 23.,
                    y + 12.5,
                    &c.fit(title, 11., W::Semibold, (width - 42.).max(12.)),
                    11.,
                    W::Semibold,
                    if available { theme::WHITE } else { theme::GRAY },
                    H::Left,
                );
                let (a, b) = (x + width - 11., y + 12.5);
                if active {
                    c.seg((a - 3.5, b), (a - 1., b + 2.5), 1.7, ink);
                    c.seg((a - 1., b + 2.5), (a + 4., b - 3.), 1.7, ink);
                } else if available {
                    c.seg((a - 3., b), (a + 3., b), 1.3, theme::GRAY);
                    c.seg((a, b - 3.), (a, b + 3.), 1.3, theme::GRAY);
                }
                if available || active {
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(title)
                        .clicked()
                    {
                        toggle = Some(id);
                    }
                } else {
                    r.on_hover_text(crate::tr!(
                        "请先在设置中开启此功能",
                        "Enable this module in Settings first"
                    ));
                }
            }
        }
        if let Some(id) = toggle {
            self.toggle_widget(id);
        }
        let y = if overview { 185. } else { 173. };
        let mut commands = vec![("home-layout", crate::tr!("取消", "Cancel"), 55.)];
        if picker {
            commands.push(("home-picker", crate::tr!("返回布局", "Layout"), 94.));
        } else if overview {
            commands.push(("home-picker", crate::tr!("＋ 组件", "＋ Add"), 69.));
            commands.push(("board-undo", crate::tr!("撤销", "Undo"), 54.));
            commands.push(("home-mode", crate::tr!("自由排列", "Widgets"), 84.));
        } else {
            commands.extend([
                ("home-picker", crate::tr!("＋ 组件", "＋ Add"), 70.),
                ("home-align", crate::tr!("对齐", "Align"), 55.),
                ("home-mode", crate::tr!("概览", "Overview"), 68.),
            ]);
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
                    "home-mode" => self.dabai.home.edit.as_mut().unwrap().overview = !overview,
                    "board-undo" => {
                        let e = &mut self.dabai.home.board;
                        if let Some(last) = e.undo.pop() {
                            e.pending = Some(last);
                            e.selected = None;
                            e.error = false;
                        }
                    }
                    _ => {
                        self.dabai.home.edit.as_mut().unwrap().positions.clear();
                        self.dabai.home.scroll = 0.;
                    }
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
