use super::*;

enum Measure {
    Feels,
    Humidity,
    Wind,
}
fn statistic(c: &Card, index: usize, kind: Measure, value: Option<String>) {
    let x = 212. + (index % 2) as f32 * 88.;
    let y = 38. + (index / 2) as f32 * 39.;
    let (cx, cy) = (x + 14., y + 17.);
    crate::paint::instrument_panel(c,[x,y,84.,34.],match kind {Measure::Feels=>WARN,Measure::Humidity=>RAIN,Measure::Wind=>theme::CYAN});
    let name = match kind {
        Measure::Feels => {
            c.stroke(cx - 2., cy - 7., 4., 10., 2., 1.2, WARN);
            c.circle(cx, cy + 3.6, 2.9, WARN);
            c.seg((cx, cy - 2.5), (cx, cy + 3.), 1.4, WARN);
            crate::tr!("体感", "Feels like")
        }
        Measure::Humidity => {
            paint::droplet(c, cx, cy, 11., RAIN);
            crate::tr!("湿度", "Humidity")
        }
        Measure::Wind => {
            for (dy, end, side) in [(-2.5, 2., -1.), (1.5, 4., 1.)] {
                c.seg((cx - 6., cy + dy), (cx + end, cy + dy), 1.3, theme::CYAN);
                c.arc(
                    cx + end,
                    cy + dy + 2. * side,
                    2.,
                    -side * FRAC_PI_2,
                    side * PI,
                    1.3,
                    theme::CYAN,
                );
            }
            crate::tr!("风速", "Wind")
        }
    };
    c.text(x + 27., y + 14., name, 9., W::Regular, theme::GRAY, H::Left);
    c.text(
        x + 27.,
        y + 28.5,
        &c.fit(value.as_deref().unwrap_or("—"), 11.5, W::Semibold, 53.),
        11.5,
        W::Semibold,
        theme::WHITE,
        H::Left,
    );
}
fn sun_tile(c: &Card, report: &weather::Snapshot, time: f32, hover: f32, press: f32) {
    let painter = c.scaled(342., 94., 1. - 0.05 * press);
    painter.fill(
        300.,
        77.,
        84.,
        34.,
        9.,
        paint::alpha(SUN, 0.13 + 0.07 * hover),
    );
    let cy = 95.5 - 2.4 * hover;
    painter
        .clipped(306., 81., 16., 14.5)
        .ring(314., cy, 4.2, 1.4, SUN);
    painter.seg((307.5, 95.5), (320.5, 95.5), 1.3, SUN);
    for phi in [-0.75 * PI, -0.5 * PI, -0.25 * PI] {
        let (dy, dx) = phi.sin_cos();
        painter.seg(
            (314. + 5.6 * dx, cy + 5.6 * dy),
            (314. + 7.2 * dx, cy + 7.2 * dy),
            1.1,
            SUN,
        );
    }
    let rise = crate::tr!("日出 {}","Sunrise {}";report.sunrise.as_deref().unwrap_or("--:--"));
    let set = crate::tr!("日落 {}","Sunset {}";report.sunset.as_deref().unwrap_or("--:--"));
    painter.text(327., 91.5, &rise, 9.5, W::Regular, theme::GRAY, H::Left);
    painter.text(327., 105., &set, 9.5, W::Semibold, theme::WHITE, H::Left);
    let right = 378. + (time * 3.).sin() * 1.2;
    painter.path(
        &[(right - 3., 90.), (right, 94.), (right - 3., 98.)],
        1.3,
        SUN,
    );
}
const DAYS: usize = weather::FORECAST_DAYS;
fn column(index: usize) -> f32 {
    24. + (index as f32 + 0.5) * 371. / DAYS as f32
}
fn temperature_band(c: &Card, days: &[weather::Day]) {
    if days.len() < 2 {
        return;
    }
    let min = days.iter().map(|v| v.low).fold(f32::INFINITY, f32::min);
    let max = days
        .iter()
        .map(|v| v.high)
        .fold(f32::NEG_INFINITY, f32::max);
    let y = |temp: f32| 202. - 12. * (temp - min) / (max - min).max(1.);
    let mut mesh = egui::Mesh::default();
    mesh.reserve_vertices(days.len() * 2);
    mesh.reserve_triangles((days.len() - 1) * 2);
    let fill = c.painter.add(egui::Shape::Noop);
    let mut prev = None;
    for (i, day) in days.iter().enumerate() {
        let x = column(i);
        let hi = (x, y(day.high));
        let lo = (x, y(day.low));
        mesh.colored_vertex(c.pos(hi.0, hi.1), paint::alpha(SUN, 0.26));
        mesh.colored_vertex(c.pos(lo.0, lo.1), paint::alpha(RAIN, 0.22));
        if i > 0 {
            let n = 2 * i as u32;
            mesh.indices
                .extend_from_slice(&[n - 2, n - 1, n, n - 1, n + 1, n]);
        }
        if let Some((last_high, last_low)) = prev {
            c.seg(last_high, hi, 1.5, SUN);
            c.seg(last_low, lo, 1.5, RAIN);
        }
        let radius = if i == 0 { 2.6 } else { 2. };
        c.circle(x, hi.1, radius, SUN);
        c.circle(x, lo.1, radius, RAIN);
        prev = Some((hi, lo));
    }
    c.painter.set(fill, egui::Shape::mesh(mesh));
}
fn week(c: &Card, days: &[weather::Day]) {
    let shown = &days[..days.len().min(DAYS)];
    c.seg(
        (24., 122.),
        (395., 122.),
        0.8,
        Color32::from_white_alpha(16),
    );
    c.fill(
        column(0) - 24.,
        125.,
        48.,
        94.,
        9.,
        Color32::from_white_alpha(9),
    );
    temperature_band(c, shown);
    for i in 0..DAYS {
        let x = column(i);
        let Some(day) = shown.get(i) else {
            c.text(x, 172., "—", 12., W::Regular, theme::DIM, H::Center);
            continue;
        };
        let (weight, ink) = if i == 0 {
            (W::Semibold, theme::WHITE)
        } else {
            (W::Regular, theme::GRAY)
        };
        c.text(x, 135., day.display_label(), 9.5, weight, ink, H::Center);
        let date = day.date.get(5..10).unwrap_or("--/--").replace('-', "/");
        c.text(x, 146., &date, 8.5, W::Regular, theme::DIM, H::Center);
        icon(c, x, 159., 17., weather::kind(day.code, true));
        if day.rain >= 20 {
            c.text(
                x,
                177.,
                &format!("{}%", day.rain),
                8.5,
                W::Semibold,
                RAIN,
                H::Center,
            );
        }
        for (baseline, value, size, weight, ink) in [
            (187., day.high, 11., W::Semibold, theme::WHITE),
            (216., day.low, 10., W::Regular, theme::GRAY),
        ] {
            paint_temp(
                c,
                x,
                baseline,
                &temp_text(value),
                size,
                weight,
                ink,
                H::Center,
            );
        }
    }
}
pub(super) fn paint_forecast(
    c: &Card,
    report: &weather::Snapshot,
    time: f32,
    hover: f32,
    press: f32,
) {
    let condition = weather::kind(report.code, report.day);
    c.glow(66., 72., 56., paint::alpha(tint(condition), 0.16));
    icon_at(c, 66., 72., 46., condition, Some(time));
    paint_temp(
        c,
        99.,
        82.,
        &temp_text(report.temp),
        34.,
        W::Bold,
        theme::WHITE,
        H::Left,
    );
    let text = c.fit(report.description(), 12., W::Semibold, 104.);
    let w = c.text(99., 100., &text, 12., W::Semibold, theme::WHITE, H::Left);
    if let Some((hi, lo)) = report.high.zip(report.low) {
        let range = format!("{hi:.0}° / {lo:.0}°");
        if w + c.text_w(&range, 10.5, W::Regular) <= 100. {
            c.text(
                105. + w,
                100.,
                &range,
                10.5,
                W::Regular,
                theme::GRAY,
                H::Left,
            );
        }
    }
    location_glyph(c, 103., 112., theme::DIM, Color32::BLACK);
    c.text(
        110.,
        116.,
        &c.fit(&report.place, 10., W::Regular, PLACE_MAX),
        10.,
        W::Regular,
        theme::GRAY,
        H::Left,
    );
    statistic(
        c,
        0,
        Measure::Feels,
        report.feels.map(|v| format!("{v:.0}°")),
    );
    statistic(
        c,
        1,
        Measure::Humidity,
        report.humidity.map(|v| format!("{v}%")),
    );
    statistic(
        c,
        2,
        Measure::Wind,
        report.wind.map(|v| format!("{v:.0} km/h")),
    );
    sun_tile(c, report, time, hover, press);
    week(c, &report.days);
}
