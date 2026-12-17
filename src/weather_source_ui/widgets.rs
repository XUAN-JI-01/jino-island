use super::*;

pub(crate) fn updated_at(at: i64) -> String {
    let stamp = (at > 0)
        .then(|| chrono::DateTime::from_timestamp(at, 0))
        .flatten();
    stamp
        .map(|utc| {
            utc.with_timezone(&chrono::Local)
                .format("%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| crate::tr!("未取得", "Unavailable").into())
}

fn badge(
    ui: &egui::Ui,
    origin: egui::Pos2,
    label: &str,
    font: f32,
    ink: Color32,
    paper: Color32,
) -> egui::Rect {
    let painter = ui.painter();
    let galley = painter.layout_no_wrap(label.to_owned(), egui::FontId::proportional(font), ink);
    let bounds = egui::Rect::from_min_size(origin, egui::vec2(galley.size().x+10.,22.));
    painter.rect_filled(bounds, 4, crate::paint::mix(paper, ink, 0.10));
    painter.galley(bounds.center()-galley.mesh_bounds.center().to_vec2(),galley,ink);
    bounds
}
fn mark(ui: &egui::Ui, bounds: egui::Rect, provider: Provider, paper: Color32, tint: Color32) {
    let painter = ui.painter();
    painter.rect_filled(bounds, 6, crate::paint::mix(paper, tint, 0.15));
    let center = bounds.center();
    let pen = egui::Stroke::new(1.3, tint);
    let point = |x: f32, y: f32| center + egui::vec2(x, y);
    if provider == Provider::OpenMeteo {
        painter.circle_stroke(center, 7.0, pen);
        painter.add(egui::Shape::ellipse_stroke(
            center,
            egui::vec2(3.0, 7.0),
            pen,
        ));
        painter.line_segment([point(-6.5, 0.), point(6.5, 0.)], pen);
    } else {
        let pin = egui::epaint::CubicBezierShape::from_points_stroke(
            [
                point(0., 8.),
                point(-16., -11.),
                point(16., -11.),
                point(0., 8.),
            ],
            true,
            Color32::TRANSPARENT,
            pen,
        );
        painter.add(pin);
        painter.circle_filled(point(0., -2.), 1.8, tint);
    }
}
pub(crate) fn provider_option(
    ui: &mut egui::Ui,
    provider: Provider,
    selected: bool,
    width: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 66.), egui::Sense::click());
    let global = provider == Provider::OpenMeteo;
    let ctx = ui.ctx();
    let accent = color(
        ctx,
        Color32::from_rgb(111, 174, 255),
        Color32::from_rgb(48, 113, 211),
    );
    let plain = color(ctx, Color32::from_rgb(37, 37, 41), Color32::WHITE);
    let surface = match (selected, response.hovered()) {
        (true, _) => crate::paint::mix(plain, accent, 0.10),
        (_, true) => color(
            ctx,
            Color32::from_rgb(45, 45, 50),
            Color32::from_rgb(246, 248, 252),
        ),
        _ => plain,
    };
    let stroke = if selected || response.has_focus() {
        accent
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke.color
    };
    ui.painter().rect(
        rect,
        9,
        surface,
        egui::Stroke::new(if selected { 1.3 } else { 1.0 }, stroke),
        egui::StrokeKind::Inside,
    );
    let marker = egui::Rect::from_min_size(rect.min + egui::vec2(10., 10.), egui::Vec2::splat(24.));
    let mint = color(
        ctx,
        Color32::from_rgb(111, 209, 177),
        Color32::from_rgb(29, 139, 105),
    );
    mark(
        ui,
        marker,
        provider,
        surface,
        if global { accent } else { mint },
    );
    let x = marker.right() + 8.;
    let title = provider.name();
    let name_font = egui::FontId::proportional(if width < 185. { 11.5 } else { 13. });
    let label=ui.painter().layout_no_wrap(title.to_owned(),name_font,ui.visuals().text_color());
    ui.painter().galley(egui::pos2(x,marker.center().y-label.mesh_bounds.center().y),label,ui.visuals().text_color());
    let weak = ui.visuals().weak_text_color();
    let badge_text = match (global, width < 210.) {
        (true, _) => crate::tr!("默认", "Default"),
        (false, true) => "Key",
        _ => crate::tr!("自备 Key", "Use own key"),
    };
    let key_ink = if global {
        weak
    } else {
        color(
            ctx,
            Color32::from_rgb(235, 194, 127),
            Color32::from_rgb(143, 93, 29),
        )
    };
    let key_width = ui
        .painter()
        .layout_no_wrap(
            badge_text.to_owned(),
            egui::FontId::proportional(9.),
            key_ink,
        )
        .size()
        .x
        + 10.;
    badge(
        ui,
        egui::pos2(rect.right() - 10. - key_width, marker.center().y-11.),
        badge_text,
        9.,
        key_ink,
        surface,
    );
    let (region, price, hint) = if global {
        (
            crate::tr!("海外", "Global"),
            crate::tr!("免费", "Free"),
            crate::tr!(
                "海外源，默认免费使用，无需 Key。",
                "Global source. Free by default, with no API key required."
            ),
        )
    } else {
        (crate::tr!("国内","China"),crate::tr!("免费额度","Free tier"),crate::tr!("和风天气支持岛上天气预警播报。自备 API Host 与 Key；有免费额度，超额可能收费。","QWeather offers precise data for China. Enter your API host and key. Usage beyond the free tier may be billed."))
    };
    let green = color(ctx, Color32::from_rgb(130,211,168), Color32::from_rgb(30,127,79));
    let origin=egui::pos2(if width < 218. { rect.left()+10. } else {x},rect.top()+38.);
    if global {
        let region_box=badge(ui,origin,region,10.,weak,surface);
        badge(ui,region_box.right_top()+egui::vec2(5.,0.),price,10.,green,surface);
    } else {
        let ink=color(ctx,Color32::from_rgb(255,191,101), Color32::from_rgb(155,79,8));
        let title=crate::tr!("支持天气预警播报","Weather alerts");
        let flag=badge(ui,origin,title,11.,ink,surface);
        let need=ui.painter().layout_no_wrap(price.to_owned(),egui::FontId::proportional(10.),green).size().x+24.;
        if flag.right()+need<rect.right(){
            badge(ui,flag.right_top()+egui::vec2(5.,0.),price,10.,green,surface);
        }
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            title,
        )
    });
    response.on_hover_text(hint)
}

pub(super) fn step(ui: &mut egui::Ui, number: u8, title: &str) {
    ui.add_space(4.);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(24.), egui::Sense::hover());
        let fill = color(
            ui.ctx(),
            Color32::from_rgb(28, 51, 36),
            Color32::from_rgb(227, 244, 232),
        );
        let ink = color(
            ui.ctx(),
            Color32::from_rgb(127, 214, 155),
            Color32::from_rgb(29, 122, 60),
        );
        ui.painter()
            .circle_filled(r.center(), r.height() / 2., fill);
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            number,
            egui::FontId::proportional(12.5),
            ink,
        );
        ui.add_space(4.);
        ui.strong(title);
    });
}
pub(super) fn step_hint(ui: &mut egui::Ui, id: u8, text: &str) {
    ui.indent(("qweather-step", id), |ui| settings_hint(ui, text));
}

impl State {
    pub(super) fn connection_status(&self, ui: &mut egui::Ui) {
        let (title, detail, dark, light, ink_dark, ink_light) = if self.testing.is_some() {
            (
                crate::tr!("正在测试连接", "Testing connection"),
                crate::tr!(
                    "正在检查城市搜索、实况和七日预报…",
                    "Checking city search, current conditions, and the seven-day forecast…"
                ),
                [29, 48, 70],
                [232, 241, 255],
                [139, 188, 255],
                [36, 100, 181],
            )
        } else if let Some(error) = self.test_error {
            (
                crate::tr!("连接测试失败", "Connection test failed"),
                error.text(),
                [69, 32, 35],
                [255, 235, 235],
                [255, 155, 155],
                [174, 46, 46],
            )
        } else {
            let texts = if self.tested.is_some() {
                (crate::tr!("连接测试通过","Connection test passed"),if self.hybrid {
                    crate::tr!("和风城市搜索和预警接口可用。选好城市并保存后，可开启预警播报。","QWeather city and alert checks passed. Save a city to enable alerts.")
                } else {crate::tr!("城市搜索、实况和七日预报可用。接下来选择城市，保存并启用。","City search, current conditions, and the seven-day forecast are available. Choose a city, then save and enable.")})
            } else if self.configured() {
                (
                    crate::tr!("QWeather 已启用", "QWeather is enabled"),
                    crate::tr!(
                        "凭据已安全保存，可直接添加或切换城市。",
                        "Credentials are saved securely. You can add or switch cities now."
                    ),
                )
            } else {
                return;
            };
            (
                texts.0,
                texts.1,
                [24, 60, 44],
                [228, 247, 237],
                [123, 225, 169],
                [25, 120, 76],
            )
        };
        let themed = |a: [u8; 3], b: [u8; 3]| {
            color(
                ui.ctx(),
                Color32::from_rgb(a[0], a[1], a[2]),
                Color32::from_rgb(b[0], b[1], b[2]),
            )
        };
        let ink = themed(ink_dark, ink_light);
        let paper = themed(dark, light);
        ui.add_space(7.);
        egui::Frame::new()
            .inner_margin(10)
            .corner_radius(8)
            .fill(paper)
            .stroke((1., ink.gamma_multiply(0.35)))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new(title).strong().color(ink).size(13.5));
                ui.add(egui::Label::new(RichText::new(detail).size(11.5)).wrap());
            });
    }
}
