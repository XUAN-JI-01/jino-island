use super::{logo, quota, theme, Account, Card, Color32, Provider, Snapshot, H, W};
use std::f32::consts::{FRAC_PI_2, TAU};

#[derive(Clone, Copy, PartialEq)]
enum Dial {
    Default,
    Codex,
}
struct Meter<'a, 'b> {
    card: &'a Card<'b>,
    x: f32,
    y: f32,
    side: f32,
    brand: Dial,
}
impl Meter<'_, '_> {
    fn tracks(&self, colors: [Color32; 2], values: impl ExactSizeIterator<Item = f32>) {
        let available = values.len();
        if available == 0 && self.brand == Dial::Default {
            return;
        }
        let compact = self.side < 35.;
        let stroke = match (compact, self.brand, available) {
            (true, _, _) => crate::paint::RESIDENT_RING_STROKE,
            (_, Dial::Codex, _) => 5.5,
            (_, _, 2..) => 6.5,
            _ => (self.side * 0.102).clamp(3., 6.5),
        };
        let gap = match (compact, self.brand) {
            (true, Dial::Default) => 1.5,
            (true, Dial::Codex) => 0.9,
            (false, Dial::Default) => 3.,
            _ => 3.5,
        };
        let inset = if !compact && self.brand == Dial::Default {
            1.0
        } else {
            0.0
        };
        let count = available.max(usize::from(self.brand == Dial::Codex)).min(2);
        for (index, (color, left)) in colors
            .into_iter()
            .zip(values.chain(std::iter::once(0.)))
            .take(count)
            .enumerate()
        {
            let radius = (self.side - stroke) * 0.5 - inset - index as f32 * (stroke + gap);
            let dim = if self.brand == Dial::Codex {
                Color32::from_gray(87)
            } else {
                crate::paint::mix(color, Color32::BLACK, 0.8)
            };
            let full = left >= 100.;
            self.card.ring_centered(
                self.x,
                self.y,
                radius,
                stroke,
                if full { color } else { dim },
            );
            if !full && left > 0. {
                let start = -FRAC_PI_2;
                let end = start + TAU * left / 100.;
                self.card
                    .arc(self.x, self.y, radius, start, end, stroke, color);
                for angle in [start, end] {
                    let (sin, cos) = angle.sin_cos();
                    self.card.circle(
                        self.x + cos * radius,
                        self.y + sin * radius,
                        stroke * 0.5,
                        color,
                    );
                }
            }
        }
    }
}
pub(super) fn quota_rings(
    c: &Card,
    x: f32,
    y: f32,
    size: f32,
    colors: [Color32; 2],
    values: impl ExactSizeIterator<Item = f32>,
) {
    Meter {
        card: c,
        x,
        y,
        side: size,
        brand: Dial::Default,
    }
    .tracks(colors, values);
}
pub(super) fn codex_ring_colors(base: Color32) -> [Color32; 2] {
    [
        base,
        crate::paint::mix(base, Color32::from_rgb(135, 245, 202), 0.81),
    ]
}
pub(super) fn codex_rings(
    c: &Card,
    x: f32,
    y: f32,
    size: f32,
    windows: &[&quota::Window],
    colors: [Color32; 2],
) {
    Meter {
        card: c,
        x,
        y,
        side: size,
        brand: Dial::Codex,
    }
    .tracks(colors, windows.iter().map(|w| w.remaining));
    if size < 35. {
        logo(
            c,
            Provider::Codex,
            x,
            y,
            if windows.len() > 1 { 9. } else { 11. },
        );
    } else if windows.is_empty() {
        let dash = size * 0.1;
        c.seg((x - dash, y), (x + dash, y), 2., theme::GRAY);
    }
}
pub(super) fn ring(
    c: &Card,
    a: &Account,
    snapshot: Option<&Snapshot>,
    x: f32,
    y: f32,
    size: f32,
    colors: [Color32; 2],
) {
    let windows = snapshot.map(Snapshot::rings).unwrap_or_default();
    if a.provider == Provider::Codex {
        codex_rings(c, x, y, size, &windows, colors);
        return;
    }
    quota_rings(c, x, y, size, colors, windows.iter().map(|w| w.remaining));
    let compact = size < 35.;
    let dual = windows.len() > 1;
    let badge = match (a.provider, compact, dual, windows.len()) {
        (Provider::ZCode | Provider::Antigravity, true, _, 0) => Some(size - 3.),
        (Provider::ZCode | Provider::Antigravity, false, _, 0) => Some(size * 0.72),
        (_, true, true, _) => Some(10.),
        (_, true, false, _) => Some(12.),
        (_, false, true, _) => Some(24.),
        (Provider::Kiro, false, false, _) => Some(34.),
        _ => None,
    };
    if let Some(side) = badge {
        logo(c, a.provider, x, y, side);
        return;
    }
    let Some(first) = windows.first() else {
        c.centered_text(x, y, "—", 24., W::Semibold, theme::DIM, H::Center);
        return;
    };
    let value = if a.provider == Provider::Antigravity {
        first.value_text().trim_end_matches('%').to_owned()
    } else {
        format!("{:.0}", first.remaining)
    };
    let points = if value.len() > 2 { 22. } else { 28. };
    let digits = c.text_w(&value, points, W::Bold);
    let pct = c.text_w("%", 11., W::Semibold);
    let gap = 2.;
    let left = x - (digits + gap + pct) * 0.5;
    c.centered_text(left, y, &value, points, W::Bold, theme::WHITE, H::Left);
    c.centered_text(
        left + digits + gap,
        y + 3.,
        "%",
        11.,
        W::Semibold,
        theme::GRAY,
        H::Left,
    );
}

/// Each interval has its own calibrated semicircle. The needle rotates from 0 to 100.
pub(super) fn period_gauge(c: &Card, window: &quota::Window, hue: Color32, index: usize, count: usize) {
    use crate::paint::{alpha, mix};
    let single = count == 1;
    let (cx, cy, radius) = if single { (86., 117., 35.) } else { (80. + index as f32 * 82., 118., 27.) };
    let pi = std::f32::consts::PI;
    let polar = |fraction: f32, r: f32| {
        let a = pi * (1. + fraction);
        (cx + r * a.cos(), cy + r * a.sin())
    };
    let current = (window.remaining / 100.).clamp(0., 1.);
    for band in 0..4 {
        let from = band as f32 / 4.;
        let to = from + 0.25;
        let tone = mix(hue, theme::WHITE, 0.12 * band as f32);
        c.arc(cx, cy, radius, pi*(1.+from)+0.026, pi*(1.+to)-0.026, 6., alpha(tone,0.32));
        if current > from + 0.018 {
            c.arc(cx,cy,radius,pi*(1.+from)+0.026,pi*(1.+current.min(to))-0.026,6.,tone);
        }
    }
    for n in 0..=8 {
        let t=n as f32/8.;
        c.seg(polar(t, radius-5.), polar(t, radius-if n%2==0 {9.} else {7.}), 0.9, theme::GRAY);
    }
    let tip=polar(current,radius-5.);
    let (dx,dy)=(tip.0-cx,tip.1-cy);
    let norm=dx.hypot(dy).max(1.);
    let (nx,ny)=(-dy/norm*1.7,dx/norm*1.7);
    c.poly(&[(cx+nx,cy+ny),tip,(cx-nx,cy-ny)], theme::WHITE);
    c.circle(cx,cy,2.6,hue);
    let value=window.value_text();
    if single {
        let font=24.*(75./c.text_w(&value,24.,W::Semibold).max(1.)).min(1.);
        c.centered_text(131.,90.,&value,font,W::Semibold,hue,H::Left);
        c.centered_text(131.,113.,&c.fit(&window.display_label(),11.,W::Regular,75.),11.,W::Regular,theme::WHITE,H::Left);
    } else {
        c.centered_text(cx,78.,&c.fit(&window.display_label(),9.5,W::Regular,73.),9.5,W::Regular,theme::GRAY,H::Center);
        let font=14.*(70./c.text_w(&value,14.,W::Semibold).max(1.)).min(1.);
        c.centered_text(cx,128.,&value,font,W::Semibold,hue,H::Center);
    }
}
