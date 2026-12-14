use super::dashboard::{widget_tab, WIDGETS};
use super::*;
use crate::extras::{settings_card, settings_hint, settings_label};
use egui::{vec2, Rect};

impl App {
    fn swap_preview(&mut self) {
        let h = &mut self.dabai.home;
        std::mem::swap(&mut h.moving, &mut h.preview_move);
        std::mem::swap(&mut h.resizing, &mut h.preview_size);
    }
    fn preview_board(&mut self, ui: &mut egui::Ui, overview: bool) {
        let now = chrono::Local::now();
        let env = crate::app::Env {
            date: now.format("%m月%d日").to_string(),
            today: now.format("%Y-%m-%d").to_string(),
            clock: now.format("%H:%M").to_string(),
            ..Default::default()
        };
        self.swap_preview();
        let hold = self.forced_open_until;
        let (layout, extent) = self.home_canvas(self.preferred_home_width());
        let (width, height) = if overview {
            (419., 152.)
        } else {
            (extent, tile_layout::HEIGHT + 24.)
        };
        let avail = ui.available_width();
        let scale = ((avail - 18.) / width).clamp(0.80, 1.20);
        egui::ScrollArea::horizontal()
            .id_salt(("home-preview", overview))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let (back, _) = ui.allocate_exact_size(
                    vec2((width * scale + 16.).max(avail), height * scale + 16.),
                    egui::Sense::hover(),
                );
                ui.painter()
                    .rect_filled(back, 10., Color32::from_rgb(18, 24, 34));
                let rect =
                    Rect::from_center_size(back.center(), vec2(width * scale, height * scale));
                ui.painter().rect_filled(rect, 18., Color32::BLACK);
                let origin = rect.min - vec2(0., if overview { 26. } else { 25. }) * scale;
                let c = Card::new(ui, origin, rect.intersect(ui.clip_rect())).scaled(0., 0., scale);
                if overview {
                    self.overview(&c.ghost(), &env, &mut Vec::new());
                    return;
                }
                for id in
                    std::iter::once(tile_layout::CLOCK).chain(layout.tiles.iter().map(|t| t.id))
                {
                    let Some(tile) = layout.tile_rect(id) else {
                        continue;
                    };
                    let bounds = tile.translate(vec2(20., 37.));
                    let hit = c
                        .movable_tile(bounds, ("preview-widget", id))
                        .on_hover_cursor(egui::CursorIcon::Grab);
                    let (x, y, w, h) =
                        (bounds.left(), bounds.top(), bounds.width(), bounds.height());
                    let crop = c.clipped(x, y, w, h);
                    let tab = if id == tile_layout::CLOCK {
                        crate::dabai::Tab::Home
                    } else {
                        widget_tab(id)
                    };
                    let ink = self.tab_color(&tab);
                    tile_content::boundary(
                        &c,
                        bounds,
                        ink,
                        if hit.hovered() || hit.dragged() {
                            1.
                        } else {
                            0.
                        },
                    );
                    if id == tile_layout::CLOCK {
                        let scale = ((h - 38.).max(1.) / 104.).min(w / 220.).min(0.54);
                        let face = crop
                            .ghost()
                            .shifted(x + w / 2. - 209.5, y + (h - 28.) / 2. - 89.)
                            .scaled(209.5, 89., scale);
                        self.home_portrait(&face, 209.5);
                        c.centered_text(
                            x + w / 2.,
                            y + h - 18.,
                            &env.clock,
                            16.,
                            W::Semibold,
                            theme::WHITE,
                            H::Center,
                        );
                    } else {
                        let placement = tile_content::Placement::new(id, bounds);
                        self.home_readout(id, &env).draw(
                            &crop.ghost(),
                            &placement,
                            self.tab_name(&tab),
                            self.tab_icon(&tab),
                            ink,
                        );
                    }
                    self.move_home_tile(&c, id, &hit, &layout, 20., 0, extent);
                    self.resize_home_tile(&c, id, 20., 37., &layout, 0);
                    if hit.dragged() || hit.drag_stopped() || self.dabai.home.resizing.is_some() {
                        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                    }
                }
            });
        self.forced_open_until = hold;
        self.swap_preview();
    }
    pub(super) fn home_widgets_settings(&mut self, ui: &mut egui::Ui) {
        settings_label(ui, crate::tr!("首页布局", "Home layout"));
        settings_card(ui, |ui| {
            if self.editing_home() {
                settings_hint(ui, "请先在首页保存或取消正在编辑的布局。");
                return;
            }
            let mut overview = self.overview_mode();
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut overview, true, crate::tr!("信息概览", "Overview"));
                ui.selectable_value(&mut overview, false, crate::tr!("自由排列", "Custom"));
                if !overview
                    && ui
                        .button(crate::tr!("恢复默认首页", "Restore overview"))
                        .on_hover_text("切回信息概览，保留自由排列的位置和尺寸")
                        .clicked()
                {
                    overview = true;
                }
            });
            if overview != self.overview_mode() {
                self.switch_home_layout(overview);
                self.dabai.home.preview_move = None;
                self.dabai.home.preview_size = None;
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            }
            ui.add_space(6.);
            self.preview_board(ui, overview);
            if overview {
                settings_hint(
                    ui,
                    crate::tr!(
                        "固定显示控制、时钟、日历和设备。切换到自由排列可编辑组件。",
                        "Fixed controls, clock, calendar and devices. Choose Custom to edit tiles."
                    ),
                );
            } else {
                settings_hint(
                    ui,
                    crate::tr!(
                        "拖动预览中的组件，拖右下角调整大小。松手自动保存。",
                        "Drag widgets or resize from the bottom right. Saved on release."
                    ),
                );
                ui.collapsing(
                    crate::tr!("添加或移除组件", "Add or remove widgets"),
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for id in WIDGETS {
                                let active = self.settings.dabai.home_widgets.contains(&id);
                                let enabled = self.widget_enabled(id);
                                let title = self.tab_name(&widget_tab(id));
                                let label = format!("{}  {title}", if active { "−" } else { "+" });
                                let btn = ui
                                    .add_enabled(
                                        enabled || active,
                                        egui::Button::new(label).selected(active),
                                    )
                                    .on_disabled_hover_text("请先在设置中启用此功能");
                                if btn.clicked() {
                                    if active {
                                        self.settings.dabai.home_widgets.retain(|p| *p != id)
                                    } else {
                                        self.settings.dabai.home_widgets.push(id)
                                    }
                                    changed = true;
                                }
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .button(crate::tr!("恢复默认尺寸", "Reset sizes"))
                                .clicked()
                            {
                                self.settings.dabai.home_tile_sizes.clear();
                                changed = true
                            }
                            if ui.button(crate::tr!("自动排列", "Auto arrange")).clicked() {
                                self.settings.dabai.home_tile_positions.clear();
                                changed = true
                            }
                        });
                    },
                );
            }
            if changed {
                self.settings.dabai.atmosphere.overview = Some(false);
                self.dabai.home.scroll = 0.;
                self.settings.save();
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                ui.ctx().request_repaint();
            }
        });
    }
}
