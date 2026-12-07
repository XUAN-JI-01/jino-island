use super::*;
pub(super) const PILL_ICON: f32 = 15.;
pub(super) const PILL_GAP: f32 = 3.;
pub(super) const PLACE_MAX: f32 = 84.;
pub(super) const SUN_SLIDE: f32 = 1.4;
pub(super) const TAP_FX: f32 = 0.38;
pub(super) const AMBIENT_SECS: f64 = 6.;
pub(super) fn temp_text(value: f32) -> String {
    format!("{}°", value.round() as i32)
}
pub(super) fn temp_ink(c: &Card, text: &str, size: f32, w: W) -> (f32, f32) {
    let zero = c.galley("0", size, w, theme::WHITE);
    let baseline = zero
        .rows
        .first()
        .and_then(|row| row.glyphs.first())
        .map_or(size * c.s, |glyph| glyph.pos.y);
    let span = |s: &str| c.galley(s, size, w, theme::WHITE).mesh_bounds.width() / c.s;
    let width = text.strip_prefix('-').map_or_else(
        || span(text),
        |digits| span(digits) + span("-") + 0.07 * size,
    );
    (width, (zero.mesh_bounds.center().y - baseline) / c.s)
}
pub(super) fn paint_temp(
    c: &Card,
    x: f32,
    base: f32,
    text: &str,
    size: f32,
    w: W,
    ink: Color32,
    align: H,
) -> f32 {
    let (width, mid) = temp_ink(c, text, size, w);
    let advance = match align {
        H::Left => 0.,
        H::Center => 0.5,
        H::Right => 1.,
    };
    let mut pen = x - advance * width;
    let digits = text.trim_start_matches('-');
    if digits.len() < text.len() {
        let bounds = c.galley("-", size, w, ink).mesh_bounds;
        let edge = 1. / c.ui.ctx().pixels_per_point();
        let dash = ((bounds.width() - edge) / c.s).max(1.);
        let height = ((bounds.height() - edge) / c.s).max(1.2);
        c.fill(
            pen,
            base + mid - height / 2.,
            dash,
            height,
            height * 0.30,
            ink,
        );
        pen += dash + size * 0.07;
    }
    let offset = c.galley(digits, size, w, ink).mesh_bounds.left() / c.s;
    c.text(pen - offset, base, digits, size, w, ink, H::Left);
    width
}
pub(super) fn place_width(c: &Card, place: &str) -> f32 {
    let label = c.fit(place, 10., W::Regular, PLACE_MAX);
    c.text_w(&label, 10., W::Regular)
}
pub(super) fn chevron_down(c: &Card, x: f32, y: f32, open: f32) {
    let height = 2. - 4. * open;
    let color = paint::mix(theme::GRAY, theme::WHITE, open);
    c.path(
        &[(x - 3., y - height), (x, y + height), (x + 3., y - height)],
        1.3,
        color,
    );
}
pub(super) fn ease_out(x: f32) -> f32 {
    let inverse = 1. - x.clamp(0., 1.);
    1. - inverse * inverse * inverse
}
pub(super) fn paint_tap(c: &Card, x: f32, y: f32, progress: f32, color: Color32) {
    let remaining = (1. - progress).clamp(0., 1.);
    c.ring(
        x,
        y,
        4. + 13. * ease_out(progress),
        0.3 + 1.1 * remaining,
        paint::alpha(color, 0.7 * remaining),
    );
    c.circle(
        x,
        y,
        3.2 * remaining.powi(3),
        paint::alpha(color, 0.85 * remaining),
    );
}
pub(super) fn ambient_clock(ctx: &egui::Context, id: egui::Id, active: bool, now: f64) -> f32 {
    let elapsed = ctx.data_mut(|d| {
        let state = d.get_temp_mut_or_insert_with(id, || (now, 0_f64));
        let (last, elapsed) = state;
        if active {
            *elapsed += (now - *last).clamp(0., 0.1);
        }
        *last = now;
        *elapsed
    });
    if active {
        ctx.request_repaint_after(std::time::Duration::from_secs_f32(1. / 30.));
    }
    elapsed as f32
}
pub(super) fn weather_now(env: &Env) -> i64 {
    use chrono::{Local, NaiveDate, NaiveTime, TimeZone};
    let event = NaiveDate::parse_from_str(&env.today, "%Y-%m-%d")
        .ok()
        .zip(NaiveTime::parse_from_str(&env.clock, "%H:%M:%S").ok())
        .and_then(|(date, hour)| Local.from_local_datetime(&date.and_time(hour)).earliest());
    event.map_or_else(|| chrono::Utc::now().timestamp(), |time| time.timestamp())
}
