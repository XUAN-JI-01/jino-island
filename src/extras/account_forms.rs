use super::{
    settings_apply_style, settings_color, settings_control_row, settings_modal_frame,
    settings_modal_title,
};
use eframe::egui::{self, Color32, Response, Ui};

pub(super) fn modal(
    id: egui::Id,
    ctx: &egui::Context,
    width: f32,
    title: &str,
    body: impl FnOnce(&mut Ui),
) -> bool {
    let dialog = egui::Modal::new(id)
        .frame(settings_modal_frame(ctx))
        .backdrop_color(Color32::from_black_alpha(110))
        .show(ctx, |ui| {
            ui.set_width(width);
            settings_apply_style(ui);
            let exit = settings_modal_title(ui, title);
            body(ui);
            exit
        });
    dialog.inner || dialog.should_close()
}
pub(super) fn input(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    hint: &str,
    visibility: Option<&mut bool>,
) -> Response {
    settings_control_row(ui, label, 56., |ui| {
        let width = (ui.available_width() - if visibility.is_some() { 56. } else { 0. }).max(50.);
        let mask = visibility.as_ref().is_some_and(|show| !**show);
        let response = ui.add_sized(
            [width, 30.],
            egui::TextEdit::singleline(value)
                .vertical_align(egui::Align::Center)
                .password(mask)
                .hint_text(hint),
        );
        if let Some(show) = visibility {
            let text = if *show {
                crate::tr!("隐藏", "Hide")
            } else {
                crate::tr!("显示", "Show")
            };
            if ui.add_sized([48., 30.], egui::Button::new(text)).clicked() {
                *show = !*show;
            }
        }
        response
    })
}
pub(super) fn status(ui: &mut Ui, text: &str, error: bool) {
    if text.is_empty() {
        return;
    }
    let ink = if error {
        settings_color(
            ui.ctx(),
            Color32::from_rgb(255, 125, 125),
            Color32::from_rgb(184, 34, 34),
        )
    } else {
        crate::settings_theme::Brush::SecondaryText.get(ui.ctx())
    };
    ui.add(egui::Label::new(egui::RichText::new(text).size(12.).color(ink)).wrap());
}
pub(super) fn mail_tabs(ui: &mut Ui, tab: &mut usize) {
    ui.horizontal(|ui| {
        for (index, label) in [
            (6, crate::tr!("通知来源", "Notification Sources")),
            (7, crate::tr!("邮箱账户", "Mail Accounts")),
        ] {
            if ui.selectable_label(index == *tab, label).clicked() {
                *tab = index;
            }
        }
    });
    ui.add_space(5.);
}
