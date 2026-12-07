use super::{
    settings_color, settings_fluent_icon, settings_groups, settings_navigation,
    settings_tab_module, App, Brush,
};
use eframe::egui::{self, Color32, Rect, Ui};
type Group = (&'static str, usize, usize, &'static str);
fn sidebar_item(ui: &mut Ui, tab: usize, name: &str, selected: bool, height: f32) -> egui::Response {
    let width = ui.available_width();
    let (row, hit) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    hit.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), selected, name)
    });
    let ctx = ui.ctx();
    let colors = crate::settings_theme::windows_colors(ctx);
    let contrast = colors.contrast;
    let (ink, background) = match (contrast, selected, hit.hovered()) {
        (Some(c), true, _) => (c.on_highlight, Some(c.highlight)),
        (Some(c), false, hover) => (c.text, hover.then_some(c.surface)),
        (_, true, _) => (
            settings_color(ctx, Color32::WHITE, Color32::from_rgb(30, 34, 41)),
            Some(settings_color(
                ctx,
                Color32::from_rgb(43, 43, 46),
                Color32::from_rgb(214, 221, 232),
            )),
        ),
        (_, false, hover) => (
            settings_color(ctx, Color32::from_gray(229), Color32::from_gray(48)),
            hover.then(|| {
                settings_color(
                    ctx,
                    Color32::from_rgb(30, 30, 33),
                    Color32::from_rgb(225, 230, 238),
                )
            }),
        ),
    };
    let painter = ui.painter();
    if let Some(fill) = background {
        painter.rect_filled(row, 4., fill);
    }
    let cy = row.center().y;
    if selected {
        let bar = Rect::from_center_size(egui::pos2(row.left() + 2., cy), egui::vec2(3., 16.));
        painter.rect_filled(
            bar,
            1.5,
            contrast.map_or_else(|| crate::settings_theme::accent(ctx), |c| c.on_highlight),
        );
    }
    let icon = Rect::from_center_size(egui::pos2(row.left() + 21., cy), egui::Vec2::splat(20.));
    let text = row.shrink2(egui::vec2(5., 0.));
    let glyph = settings_navigation::glyph_for_tab(tab);
    if let Some(font) = contrast.and_then(|_| settings_navigation::symbol_font(ui, glyph, 18.)) {
        painter.text(icon.center(), egui::Align2::CENTER_CENTER, glyph, font, ink);
    } else {
        egui::Image::new(settings_fluent_icon(tab)).paint_at(ui, icon);
    }
    painter.with_clip_rect(text).text(
        egui::pos2(row.left() + 40., cy),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(14.),
        ink,
    );
    settings_navigation::focus_ring(ui, &hit);
    hit
}
impl App {
    pub(super) fn settings_group_visible(&self, first: usize, last: usize) -> bool {
        (first..=last).any(|route| {
            !settings_tab_module(route)
                .is_some_and(|page| self.settings.hidden_settings_pages[page])
        })
    }
    fn native_nav(&mut self, ui: &mut Ui, group: &Group, h: f32, gap: f32) {
        let &(label, first, last, _) = group;
        if !self.settings_group_visible(first, last) {
            return;
        }
        let selected = (first..=last).contains(&self.settings_tab);
        if sidebar_item(ui, first, label, selected, h).clicked() {
            settings_navigation::dismiss_search(ui.ctx());
            if !selected {
                self.settings_tab = first;
            }
        }
        ui.add_space(gap);
    }
    pub(super) fn settings_sidebar(&mut self, ctx: &egui::Context) {
        let width = (ctx.screen_rect().width() * 0.23).clamp(150., 224.);
        let fill = settings_color(
            ctx,
            Color32::from_rgb(29, 29, 32),
            Color32::from_rgb(237, 239, 243),
        );
        egui::SidePanel::left("settings-sidebar")
            .resizable(false)
            .exact_width(width)
            .frame(
                egui::Frame::new()
                    .fill(fill)
                    .inner_margin(egui::Margin::symmetric(10, 12)),
            )
            .show(ctx, |ui| {
                crate::settings_theme::paint_sidebar(ui);
                ui.add_space(2.);
                let all = settings_groups();
                let enabled = all
                    .iter()
                    .filter(|(_, begin, end, _)| self.settings_group_visible(*begin, *end))
                    .count();
                let line = (ui.available_height() - 106.) / enabled.max(1) as f32;
                let height = (line - 6.).clamp(20., 36.);
                let gap = (line - 3. - height).clamp(0., 3.);
                let above_footer =
                    (ui.available_height() - height - gap - ui.spacing().item_spacing.y - 17.)
                        .max(0.);
                egui::ScrollArea::vertical()
                    .id_salt("settings-sidebar-scroll")
                    .auto_shrink([false, false])
                    .max_height(above_footer)
                    .show(ui, |ui| {
                        let heading = |ui: &mut Ui, name: &str, leading| {
                            ui.add_space(leading);
                            ui.label(
                                egui::RichText::new(name)
                                    .size(11.)
                                    .color(Brush::SecondaryText.get(ui.ctx())),
                            );
                            ui.add_space(3.);
                        };
                        for (section, padding) in [(&all[..5], 2.), (&all[5..8], 8.)] {
                            heading(ui, section[0].3, padding);
                            for group in section {
                                self.native_nav(ui, group, height, gap);
                            }
                        }
                        let features = &all[8..all.len() - 1];
                        heading(ui, features[0].3, 8.);
                        let mut seen = 0u32;
                        let mut feature = |app: &mut App, ui: &mut Ui, page: usize| {
                            let Some(&mapping) = crate::app::PAGE_SETTINGS_TABS.get(page) else {
                                return;
                            };
                            for group in features.iter().filter(|(_, first, last, _)| {
                                (*first..=*last).contains(&mapping)
                                    || (*first == 6 && page == crate::app::MAIL_PAGE)
                            }) {
                                let bit = 1u32 << group.1;
                                if seen & bit == 0 {
                                    seen |= bit;
                                    app.native_nav(ui, group, height, gap);
                                }
                            }
                        };
                        for page in self.settings.page_order {
                            feature(self, ui, page);
                        }
                    });
                ui.add_space(4.);
                ui.painter().hline(
                    ui.max_rect().x_range().shrink(4.),
                    ui.cursor().top(),
                    egui::Stroke::new(
                        1.,
                        settings_color(
                            ctx,
                            Color32::from_rgb(46, 46, 51),
                            Color32::from_rgb(218, 222, 229),
                        ),
                    ),
                );
                ui.add_space(9.);
                self.native_nav(ui, all.last().unwrap(), height, gap);
            });
    }
}
