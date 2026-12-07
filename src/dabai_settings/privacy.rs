use crate::{
    app::App,
    dabai::{IndicatorColors, IndicatorKind, Preferences},
    extras::{setting_row, setting_switch, settings_card, settings_label},
    settings_theme::Brush,
};
use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Sense, Stroke, Ui};

impl App {
    pub(crate) fn privacy_indicator_settings(&mut self, ui: &mut Ui) {
        let prefs = &mut self.settings.dabai;
        settings_label(ui, crate::tr!("消息", "Messages"));
        settings_card(ui, |ui| {
            indicator_row(ui, IndicatorKind::Unread, &mut prefs.unread_light, &mut prefs.indicator_colors);
        });
        settings_label(ui, crate::tr!("设备与位置", "Devices and location"));
        settings_card(ui, |ui| {
            setting_row(ui, crate::tr!("权限指示点", "Permission indicators"),
                crate::tr!("跟随 Windows 上报的使用状态。", "Show activity reported by Windows."),
                &mut prefs.privacy_lights);
            ui.add_enabled_ui(prefs.privacy_lights, |ui| {
                for (kind, enabled) in [
                    (IndicatorKind::Camera, &mut prefs.camera_light),
                    (IndicatorKind::Microphone, &mut prefs.mic_light),
                    (IndicatorKind::Location, &mut prefs.location_light),
                ] {
                    ui.separator();
                    indicator_row(ui, kind, enabled, &mut prefs.indicator_colors);
                }
            });
        });
        preview(ui, prefs);
    }
}

fn indicator_row(ui: &mut Ui, kind: IndicatorKind, enabled: &mut bool, colors: &mut IndicatorColors) {
    ui.push_id(kind, |ui| {
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                setting_switch(ui, enabled, kind.name());
                color_button(ui, kind, colors);
                let available = ui.available_size_before_wrap();
                let title_layout = if kind == IndicatorKind::Unread {
                    Layout::top_down(Align::Min)
                } else {
                    Layout::left_to_right(Align::Center)
                };
                ui.allocate_ui_with_layout(egui::vec2(available.x, 30.0), title_layout, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(kind.name());
                    if kind == IndicatorKind::Unread {
                        ui.label(egui::RichText::new(crate::tr!("有未读消息时提醒。", "Indicate unread messages."))
                            .size(12.0).color(Brush::SecondaryText.get(ui.ctx())));
                    }
                });
            });
        });
    });
}

fn color_button(ui: &mut Ui, kind: IndicatorKind, colors: &mut IndicatorColors) {
    use egui::widgets::color_picker::{color_picker_color32, Alpha};

    let mut color = colors.color(kind);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(85.0, 28.0), Sense::click());
    let popup_id = response.id.with("color");
    let response = response.on_hover_text(crate::tr!("设置{}颜色", "Change {} color"; kind.name()));
    let style = ui.style().interact(&response);
    ui.painter().rect(rect, 4.0, style.weak_bg_fill, style.bg_stroke, egui::StrokeKind::Inside);
    let center = egui::pos2(rect.left() + 12.0, rect.center().y);
    paint_dot(ui, center, color, 4.8);
    let custom;
    let name = if color == IndicatorColors::default().color(kind) {
        kind.default_color_name()
    } else {
        custom = format!("#{0:02X}{1:02X}{2:02X}", color.r(), color.g(), color.b());
        &custom
    };
    response.widget_info(|| {
        let label = crate::tr!("{}颜色，{}", "{} color, {}"; kind.name(), name);
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
    });
    ui.painter().text(egui::pos2(rect.left() + 23.0, center.y), Align2::LEFT_CENTER,
        name, FontId::proportional(12.0), style.text_color());
    crate::extras::settings_focus_ring(ui, &response);
    if response.clicked() {
        ui.memory_mut(|memory| memory.toggle_popup(popup_id));
    }
    if ui.is_enabled() {
        egui::popup::popup_below_widget(ui, popup_id, &response,
            egui::popup::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                ui.spacing_mut().slider_width = 205.0;
                if color_picker_color32(ui, &mut color, Alpha::Opaque) {
                    *colors.rgb_mut(kind) = [color.r(), color.g(), color.b()];
                    ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                }
            });
    } else if ui.memory(|m| m.is_popup_open(popup_id)) {
        ui.memory_mut(|m| m.close_popup());
    }
}

fn paint_dot(ui: &Ui, center: egui::Pos2, color: Color32, radius: f32) {
    ui.painter().circle(center, radius, color, Stroke::new(1.0, Brush::StrongControl.get(ui.ctx())));
}

fn preview(ui: &mut Ui, prefs: &Preferences) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(crate::tr!("灵动胶囊状态点预览", "Capsule indicator preview"))
            .size(12.0).color(Brush::SecondaryText.get(ui.ctx())));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if !prefs.unread_light && prefs.privacy_mask() == 0 {
                ui.label(egui::RichText::new(crate::tr!("全部关闭", "All off"))
                    .size(12.0).color(Brush::SecondaryText.get(ui.ctx())));
            }
            for kind in IndicatorKind::HORIZONTAL.into_iter().rev() {
                let enabled = match kind {
                    IndicatorKind::Unread => prefs.unread_light,
                    IndicatorKind::Camera => prefs.privacy_lights && prefs.camera_light,
                    IndicatorKind::Microphone => prefs.privacy_lights && prefs.mic_light,
                    IndicatorKind::Location => prefs.privacy_lights && prefs.location_light,
                };
                if enabled {
                    let (rect, response) = ui.allocate_exact_size(egui::vec2(12.0, 20.0), Sense::hover());
                    paint_dot(ui, rect.center(), prefs.indicator_colors.color(kind), 3.5);
                    response.on_hover_text(kind.name());
                }
            }
        });
    });
}
