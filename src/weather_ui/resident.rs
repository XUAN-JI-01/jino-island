use super::*;
use crate::bar_layout::{Layout, WEATHER, WEATHER_WIDTH};

impl App {
    pub(crate) fn weather_pill(&self) -> Option<&weather::Snapshot> {
        (self.settings.show_weather && self.module_on(WEATHER_PAGE) && !self.effective_minimal())
            .then(|| self.weather.snapshot.as_ref())
            .flatten()
    }
    pub(crate) fn weather_pill_extra(&self, ctx: &egui::Context) -> Option<f32> {
        let size = theme::size::PILL_CLOCK;
        let text = temp_text(self.weather_pill()?.temp);
        let width = ctx.fonts(|fonts| {
            let measure = |s: &str| {
                fonts
                    .layout_no_wrap(s.to_owned(), theme::font(size, W::Bold), theme::WHITE)
                    .mesh_bounds
                    .width()
            };
            match text.strip_prefix('-') {
                Some(digits) => measure(digits) + measure("-") + size * 0.07,
                None => measure(&text),
            }
        });
        Some(PILL_ICON + PILL_GAP + 2. + width.ceil() - WEATHER_WIDTH)
    }
    fn weather_tooltip(&self, report: &weather::Snapshot) -> String {
        crate::tr!("{} · {}\n更新于 {} · {}","{} · {}\nUpdated {} · {}";report.place,report.description(),weather::clock(report.at),self.weather_source.displayed.name())
    }
    fn open_forecast_from(&mut self, response: egui::Response, tip: String) {
        if crate::quota_ui::bar_tooltip(response, tip).clicked() {
            self.weather.solar_open = false;
            self.show_page(WEATHER_PAGE);
        }
    }
    pub(crate) fn draw_pill_weather(&mut self, c: &Card, x: f32, layout: &Layout) {
        let Some(report) = self.weather_pill() else {
            return;
        };
        self.paint_pill_weather(c, x, layout, report);
        let tip = self.weather_tooltip(report);
        let width = layout.widths[WEATHER];
        self.open_forecast_from(c.hit(x - width * 0.5, 1., width, 28., "weather-pill"), tip);
    }
    pub(crate) fn draw_side_weather(&mut self, c: &Card, cx: f32, cy: f32) {
        let Some(report) = self.weather_pill() else {
            return;
        };
        self.paint_side_weather(c, cx, cy, report);
        let tip = self.weather_tooltip(report);
        self.open_forecast_from(c.hit(cx - 17., cy - 19., 34., 38., "weather-side"), tip);
    }
    fn weather_ink(&self, report: &weather::Snapshot) -> Color32 {
        if self.weather_is_stale(report) {
            theme::GRAY
        } else {
            theme::WHITE
        }
    }
    pub(crate) fn paint_side_weather(
        &self,
        c: &Card,
        cx: f32,
        cy: f32,
        report: &weather::Snapshot,
    ) {
        icon(
            c,
            cx,
            cy - 8.,
            PILL_ICON,
            weather::kind(report.code, report.day),
        );
        paint_temp(
            &c.rolling(("resident-weather", &report.place)),
            cx,
            cy + 14.,
            &temp_text(report.temp),
            10.5,
            W::Bold,
            self.weather_ink(report),
            H::Center,
        );
    }
    pub(crate) fn paint_pill_weather(
        &self,
        c: &Card,
        x: f32,
        layout: &Layout,
        report: &weather::Snapshot,
    ) {
        let frame = c.faded(layout.pet_clearance(WEATHER));
        let lead = x - layout.widths[WEATHER] * 0.5;
        let size = theme::size::PILL_CLOCK;
        let text = temp_text(report.temp);
        let center = 21. + temp_ink(&frame, &text, size, W::Bold).1;
        icon(
            &frame,
            lead + PILL_ICON / 2.,
            center,
            PILL_ICON,
            weather::kind(report.code, report.day),
        );
        paint_temp(
            &frame.rolling(("resident-weather", &report.place)),
            lead + PILL_ICON + PILL_GAP,
            21.,
            &text,
            size,
            W::Bold,
            self.weather_ink(report),
            H::Left,
        );
    }
}
