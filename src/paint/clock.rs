use super::{numeric_width, Card, H, W};
use crate::theme;
use eframe::egui;
struct Time<'a> {
    digits: &'a str,
    period: &'a str,
    prefix: bool,
}
impl<'a> Time<'a> {
    fn parse(text: &'a str) -> Self {
        let (a, b) = text.rsplit_once(' ').unwrap_or(("", text));
        if matches!(b, "AM" | "PM") && !a.is_empty() {
            Self {
                digits: a,
                period: b,
                prefix: false,
            }
        } else {
            Self {
                digits: b,
                period: a,
                prefix: !a.is_empty(),
            }
        }
    }
    fn measure(&self, size: f32, mut width: impl FnMut(&str, f32, W) -> f32) -> (f32, f32) {
        let digits = width(self.digits, size, W::Bold);
        let label = if self.period.is_empty() {
            0.
        } else {
            4. + width(self.period, size * 0.72, W::Semibold)
        };
        (digits, label)
    }
    fn offsets(&self, digits: f32, period: f32) -> (f32, f32) {
        if self.prefix {
            (period, 0.)
        } else {
            (0., digits + 4.)
        }
    }
}
pub fn clock_width(c: &Card, value: &str, size: f32) -> f32 {
    let (a, b) = Time::parse(value).measure(size, |t, h, w| c.text_w(t, h, w));
    a + b
}
pub(crate) fn resident_clock_width(ctx: &egui::Context, value: &str) -> f32 {
    let (a, b) = Time::parse(value).measure(theme::size::PILL_CLOCK, |t, h, w| {
        numeric_width(ctx, t, h, w)
    });
    a + b
}
pub(crate) fn resident_clock(c: &Card, x: f32, y: f32, value: &str) {
    let reading = Time::parse(value);
    let size = theme::size::PILL_CLOCK;
    let (d, p) = reading.measure(size, |t, h, w| numeric_width(c.ui.ctx(), t, h, w));
    let (number, label) = reading.offsets(d, p);
    if !reading.period.is_empty() {
        c.centered_text(
            x + label,
            y,
            reading.period,
            0.72 * size,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
    }
    c.rolling("resident-clock").tabular_text(
        x + number,
        y,
        reading.digits,
        size,
        W::Bold,
        theme::WHITE,
        H::Left,
    );
}
pub fn clock(c: &Card, x: f32, y: f32, value: &str, size: f32) {
    let reading = Time::parse(value);
    if reading.period.is_empty() {
        c.text(x, y, reading.digits, size, W::Bold, theme::WHITE, H::Left);
        return;
    }
    let (d, p) = reading.measure(size, |t, h, w| c.text_w(t, h, w));
    let (number, label) = reading.offsets(d, p);
    let galley = c.galley(reading.digits, size, W::Bold, theme::WHITE);
    let asc = galley
        .rows
        .first()
        .and_then(|r| r.glyphs.first())
        .map_or(size * c.s, |g| g.pos.y);
    c.centered_text(
        x + label,
        y + (galley.mesh_bounds.center().y - asc) / c.s,
        reading.period,
        size * 0.72,
        W::Semibold,
        theme::WHITE,
        H::Left,
    );
    c.text(
        x + number,
        y,
        reading.digits,
        size,
        W::Bold,
        theme::WHITE,
        H::Left,
    );
}
