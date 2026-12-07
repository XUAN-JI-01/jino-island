use super::*;
use crate::extras::{settings_control_row, settings_hint};
use crate::settings_theme::color;
use egui::{Align2, CursorIcon, FontId, Rect, Response, Sense, Ui};
use weather::Position;

fn labels(ui: &Ui, rect: Rect, start: f32, end: f32, title: &str, region: &str, ink: Color32) {
    let clip = Rect::from_min_max(
        rect.left_top() + egui::vec2(start, 0.),
        egui::pos2(end.max(rect.left() + start + 1.), rect.bottom()),
    );
    let out = ui
        .painter()
        .with_clip_rect(ui.painter().clip_rect().intersect(clip));
    let x = rect.left() + start;
    out.text(
        egui::pos2(x, rect.center().y - 7.5),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(13.5),
        ink,
    );
    out.text(
        egui::pos2(x, rect.center().y + 9.),
        Align2::LEFT_CENTER,
        region,
        FontId::proportional(11.),
        ui.visuals().weak_text_color(),
    );
}
pub(crate) fn city_row(
    ui: &mut Ui,
    selected: bool,
    removable: bool,
    title: &str,
    detail: &str,
    cached: Option<&weather::Snapshot>,
    accent: Color32,
) -> (bool, bool) {
    let (rect, body) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 48.), Sense::click());
    let body = body.on_hover_cursor(CursorIcon::PointingHand);
    let ctx = ui.ctx();
    let dot = rect.left_center() + egui::vec2(18., 0.);
    let delete_center = rect.right_center() - egui::vec2(18., 0.);
    let remove = removable.then(|| {
        ui.interact(
            Rect::from_center_size(delete_center, egui::Vec2::splat(26.)),
            body.id.with("remove"),
            Sense::click(),
        )
        .on_hover_text(crate::tr!("删除这个城市", "Remove this city"))
    });
    let over = body.hovered() && !remove.as_ref().is_some_and(Response::hovered);
    let style = ui.visuals();
    let fade = ctx.animate_bool_with_time(body.id.with("selected"), selected, 0.18);
    let hover = ctx.animate_bool_with_time(body.id, over, 0.12);
    let base = color(ctx, Color32::from_rgb(35, 35, 38), Color32::WHITE);
    let paper = paint::mix(
        paint::mix(base, style.widgets.hovered.weak_bg_fill, hover),
        paint::mix(base, accent, 0.14),
        fade,
    );
    let painter = ui.painter();
    painter.rect(
        rect,
        10,
        paper,
        (1., paint::alpha(accent, fade)),
        egui::StrokeKind::Inside,
    );
    let weak = style.weak_text_color();
    painter.circle_stroke(dot, 7., (1.4, paint::mix(weak, accent, fade)));
    if fade > 0. {
        painter.circle_filled(dot, 3.8 * fade, accent);
    }
    let card = Card::new(ui, rect.min, rect);
    let start = crate::skin_paint::shape_count(ctx, card.painter.layer_id());
    match cached {
        Some(report) => icon(&card, 48., 24., 22., weather::kind(report.code, report.day)),
        None if removable => card.circle(48., 24., 2.5, weak),
        None => location_glyph(&card, 48., 25., weak, paper),
    }
    if !style.dark_mode {
        let end = crate::skin_paint::shape_count(ctx, card.painter.layer_id());
        crate::skin_paint::recolor_layer(
            ctx,
            card.painter.layer_id(),
            &[(start, end)],
            &crate::skin_paint::GLASS_LIGHT,
        );
    }
    let right = rect.right() - if removable { 40. } else { 16. };
    let temp = cached.map_or(0., |report| {
        painter
            .text(
                egui::pos2(right, rect.center().y),
                Align2::RIGHT_CENTER,
                temp_text(report.temp),
                FontId::proportional(15.),
                style.text_color(),
            )
            .width()
    });
    labels(
        ui,
        rect,
        68.,
        right - 12. - temp,
        title,
        detail,
        if selected { accent } else { style.text_color() },
    );
    let deleted = remove.is_some_and(|button| {
        let danger = color(
            ctx,
            Color32::from_rgb(255, 110, 110),
            Color32::from_rgb(205, 55, 55),
        );
        let t = ctx.animate_bool_with_time(button.id, button.hovered(), 0.12);
        painter.circle_filled(delete_center, 12., paint::alpha(danger, 0.18 * t));
        let stroke = (1.5, paint::mix(weak, danger, t));
        for dy in [-4., 4.] {
            let arm = egui::vec2(4., dy);
            painter.line_segment([delete_center - arm, delete_center + arm], stroke);
        }
        button.clicked()
    });
    (body.clicked() && !deleted, deleted)
}
pub(crate) fn city_option(ui: &mut Ui, place: &Position, chosen: bool, saved: bool) -> Response {
    let (r, row) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().max(220.), 44.),
        Sense::click(),
    );
    let row = row.on_hover_cursor(CursorIcon::PointingHand);
    let weak = ui.visuals().weak_text_color();
    let accent = color(
        ui.ctx(),
        Color32::from_rgb(96, 164, 255),
        Color32::from_rgb(34, 108, 220),
    );
    let amount = ui.ctx().animate_bool_with_time(row.id, row.hovered(), 0.10);
    let background = if chosen {
        paint::alpha(accent, 0.16)
    } else {
        color(
            ui.ctx(),
            Color32::from_white_alpha((14. * amount) as u8),
            Color32::from_black_alpha((10. * amount) as u8),
        )
    };
    ui.painter()
        .rect_filled(r.shrink2(egui::vec2(2., 1.)), 8, background);
    let card = Card::new(ui, r.min, r);
    location_glyph(
        &card,
        18.,
        22.5,
        if chosen { accent } else { weak },
        ui.visuals().window_fill(),
    );
    let right = r.right() - 12.;
    let tag = if chosen {
        Some(("✓", accent))
    } else if saved {
        Some((crate::tr!("已添加", "Added"), weak))
    } else {
        None
    };
    let tag_width = tag.map_or(0., |(text, ink)| {
        ui.painter()
            .text(
                egui::pos2(right, r.center().y),
                Align2::RIGHT_CENTER,
                text,
                FontId::proportional(12.),
                ink,
            )
            .width()
    });
    labels(
        ui,
        r,
        32.,
        right - 8. - tag_width,
        &place.label,
        &place.region,
        if chosen {
            accent
        } else {
            ui.visuals().text_color()
        },
    );
    row
}
impl App {
    pub(crate) fn weather_city_picker(&mut self, ui: &mut Ui) -> bool {
        let popup = egui::Id::new("weather-city-options");
        let state = &mut self.weather;
        let mut enter = false;
        let anchor = settings_control_row(ui, crate::tr!("城市名称", "City name"), 80., |ui| {
            ui.horizontal(|ui| {
                let editor = egui::TextEdit::singleline(&mut state.city_input)
                    .id_salt("weather-city-input")
                    .vertical_align(egui::Align::Center)
                    .margin(egui::vec2(10., 7.))
                    .hint_text(crate::tr!("输入城市名称搜索", "Search by city name"));
                let input = ui.add_sized([(ui.available_width() - 38.).max(48.), 32.], editor);
                let arrow = ui
                    .add_sized([30., 32.], egui::Button::new("⌄"))
                    .on_hover_text(crate::tr!("选择具体地区", "Choose an area"));
                enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.is_enabled() {
                    if arrow.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(popup));
                    } else if input.changed()
                        || input.clicked()
                        || (enter && state.draft_city().is_none())
                    {
                        ui.memory_mut(|m| m.open_popup(popup));
                    }
                }
                input.union(arrow)
            })
            .inner
        });
        if !ui.is_enabled() {
            return false;
        }
        let composing = ui.ctx().viewport(|v| v.ime_composing);
        if !composing {
            state.cities.update(&state.city_input, self.t);
        }
        let enough = state.city_input.trim().chars().nth(1).is_some();
        if enough && state.cities.pending() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        let choice = egui::popup::popup_below_widget(
            ui,
            popup,
            &anchor,
            egui::popup::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                if !enough {
                    settings_hint(
                        ui,
                        crate::tr!(
                            "输入至少两个字，搜索城市或地区",
                            "Type at least two characters to search for a city or area"
                        ),
                    );
                } else if let Some(message) = &state.cities.error {
                    settings_hint(ui, message);
                    if ui.button(crate::tr!("重新搜索", "Search again")).clicked() {
                        state.cities.retry();
                    }
                } else if state.cities.pending() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(crate::tr!("正在搜索城市…", "Searching for cities…"));
                    });
                } else if state.cities.results.is_empty() {
                    settings_hint(
                        ui,
                        crate::tr!(
                            "未找到城市，试试去掉「市」「县」或用英文名",
                            "No cities found. Try a shorter name or the English name."
                        ),
                    );
                } else {
                    return egui::ScrollArea::vertical()
                        .max_height(232.)
                        .show(ui, |ui| {
                            let mut selected = None;
                            for location in &state.cities.results {
                                let row = city_option(
                                    ui,
                                    location,
                                    state.selected_city.as_ref() == Some(location),
                                    self.settings.weather_saved.contains(location),
                                );
                                if row.clicked() {
                                    selected = Some(location.clone());
                                }
                            }
                            selected
                        })
                        .inner;
                }
                None
            },
        )
        .flatten();
        if let Some(chosen) = choice {
            state.city_input.clone_from(&chosen.label);
            state.selected_city = Some(chosen);
            ui.memory_mut(|m| m.close_popup());
        }
        if let Some(p) = state.picked_city() {
            settings_hint(
                ui,
                &crate::tr!("已选择：{} · {}","Selected: {} · {}";p.label,p.region),
            );
            enter && !composing
        } else {
            settings_hint(
                ui,
                crate::tr!(
                    "输入中英文城市名，从下拉列表选择具体地区，再点「添加」。",
                    "Enter a city name in Chinese or English, choose an area, then click Add."
                ),
            );
            false
        }
    }
}
