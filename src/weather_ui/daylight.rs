use super::*;

const HORIZON: f32 = 128.;
fn orbit(fraction: f32) -> (f32, f32) {
    (
        190. + 190. * fraction,
        HORIZON - 60. * (PI * fraction).sin(),
    )
}

fn heading(c: &Card, place: &str) {
    c.fill(34., 37., 76., 19., 9.5, Color32::from_white_alpha(14));
    c.path(&[(46., 42.5), (42.5, 46.5), (46., 50.5)], 1.4, theme::GRAY);
    c.text(
        51.,
        50.5,
        crate::tr!("返回天气", "Back to weather"),
        10.,
        W::Regular,
        theme::GRAY,
        H::Left,
    );
    let label = c.fit(place, 10., W::Regular, 150.);
    let span = c.text(384., 50.5, &label, 10., W::Regular, theme::GRAY, H::Right);
    location_glyph(c, 377. - span, 46., theme::GRAY, Color32::BLACK);
}
fn countdown(
    c: &Card,
    today: Option<&weather::SunTimes>,
    now: i64,
    rise: &str,
    set: &str,
) -> Option<usize> {
    let mut next = None;
    let (title, value, detail, baseline, ink) = match today {
        Some(sun) if now < sun.sunset => {
            let morning = now < sun.sunrise;
            let (title, event, index, label) = if morning {
                (
                    crate::tr!("距离日出", "Until sunrise"),
                    sun.sunrise,
                    0,
                    format!("{} {rise}", crate::tr!("日出", "Sunrise")),
                )
            } else {
                (
                    crate::tr!("距离日落", "Until sunset"),
                    sun.sunset,
                    2,
                    format!("{} {set}", crate::tr!("日落", "Sunset")),
                )
            };
            let minutes = (event - now + 59) / 60;
            let width = c.text_w(&label, 10.5, W::Semibold);
            c.fill(36., 133., width + 16., 19., 9.5, paint::alpha(SUN, 0.16));
            c.text(44., 147., &label, 10.5, W::Semibold, SUN, H::Left);
            next = Some(index);
            (
                title,
                format!("{:02}:{:02}", minutes / 60, minutes % 60),
                crate::tr!("小时 : 分钟", "Hours : minutes"),
                124.,
                theme::DIM,
            )
        }
        Some(_) => (
            crate::tr!("今日已日落", "Sun has set"),
            set.to_owned(),
            crate::tr!("白昼已经结束", "Daylight has ended"),
            128.,
            theme::DIM,
        ),
        None => (
            crate::tr!("日出时间", "Sunrise time"),
            rise.to_owned(),
            crate::tr!("日照进度待更新", "Waiting for daylight data"),
            132.,
            WARN,
        ),
    };
    c.text(40., 78., title, 10.5, W::Regular, theme::GRAY, H::Left);
    c.text(39., 111., &value, 30., W::Bold, theme::WHITE, H::Left);
    c.text(40., baseline, detail, 9.5, W::Regular, ink, H::Left);
    if let Some(progress) = today.and_then(|d| d.progress(now)) {
        c.text(
            40.,
            168.,
            &crate::tr!("日照已过 {:.0}%","{:.0}% of daylight elapsed";100.*progress),
            9.5,
            W::Regular,
            theme::DIM,
            H::Left,
        );
    }
    next
}
fn sky(c: &Card, shown: Option<f32>) {
    const N: usize = 48;
    let trail: [egui::Pos2; N + 1] = std::array::from_fn(|i| {
        let (x, y) = orbit(i as f32 / N as f32);
        c.pos(x, y)
    });
    let mut mesh = egui::Mesh::default();
    mesh.reserve_vertices(2 * trail.len());
    mesh.reserve_triangles(2 * N);
    let horizon = c.pos(0., HORIZON).y;
    for (i, top) in trail.iter().copied().enumerate() {
        let lit = shown.is_some_and(|t| t >= i as f32 / N as f32);
        mesh.colored_vertex(
            top,
            if lit {
                paint::alpha(SUN, 0.26)
            } else {
                Color32::from_white_alpha(4)
            },
        );
        mesh.colored_vertex(egui::pos2(top.x, horizon), Color32::TRANSPARENT);
        if i > 0 {
            let right = 2 * i as u32;
            mesh.indices.extend_from_slice(&[
                right - 2,
                right - 1,
                right,
                right,
                right - 1,
                right + 1,
            ]);
        }
    }
    c.painter.add(egui::Shape::mesh(mesh));
    c.painter.extend(egui::Shape::dashed_line(
        &trail,
        (1.2 * c.s, Color32::from_white_alpha(70)),
        3. * c.s,
        3. * c.s,
    ));
    if let Some(fraction) = shown.filter(|f| *f > 0.) {
        let endpoint = orbit(fraction);
        let last = c.pos(endpoint.0, endpoint.1);
        let mut points = Vec::with_capacity(trail.len());
        points.extend(trail.iter().take_while(|point| point.x < last.x).copied());
        points.push(last);
        c.painter.add(egui::Shape::line(points, (2. * c.s, SUN)));
    }
    c.seg(
        (180., HORIZON),
        (390., HORIZON),
        0.8,
        Color32::from_white_alpha(36),
    );
}
fn body(c: &Card, progress: Option<f32>, tonight: bool, time: f32, slide: f32) {
    let advance = ease_out(slide);
    let shown = progress.map(|p| p * advance);
    sky(c, shown);
    if let Some(p) = shown {
        let (x, y) = orbit(p);
        if slide < 0.4 {
            let k = slide / 0.4;
            c.ring(
                190.,
                HORIZON,
                3. + 9. * ease_out(k),
                0.2 + 1.2 * (1. - k),
                paint::alpha(SUN, 0.8 * (1. - k)),
            );
        }
        toned(c, || {
            for i in 1..7 {
                let tail = p - i as f32 * 0.028;
                if tail <= 0. {
                    break;
                }
                let (xx, yy) = orbit(tail);
                let alpha = 1. - i as f32 / 7.;
                c.circle(
                    xx,
                    yy,
                    0.4 + 2.2 * alpha,
                    paint::alpha(SUN_LIGHT, 0.75 * alpha * (1. - advance)),
                );
            }
            let bounce = 1. + 0.2 * (PI * ((slide - 0.82) / 0.18).clamp(0., 1.)).sin();
            c.glow(
                x,
                y,
                26. * (1. + 0.08 * (time * 2.2).sin()),
                paint::alpha(SUN, 0.22),
            );
            sun_at(c, x, y, 8. * bounce, time * 0.5, true);
        });
    } else if tonight {
        let panel = c.faded(advance);
        toned(&panel, || {
            for (i, (x, y, r)) in [
                (214., 82., 2.4),
                (246., 64., 1.6),
                (322., 60., 2.),
                (352., 86., 1.5),
                (300., 104., 1.3),
                (230., 112., 1.2),
            ]
            .into_iter()
            .enumerate()
            {
                sparkle(
                    &panel,
                    x,
                    y,
                    r,
                    paint::alpha(
                        MOON,
                        0.35 + 0.35 * (time * 1.8 + 1.3 * i as f32).sin().abs(),
                    ),
                );
            }
            let y = 102. - 10. * advance;
            panel.glow(285., y, 22., paint::alpha(NIGHT, 0.2));
            moon_at(&panel, 285., y, 10., time, false);
        });
    }
}
fn solar_day(c: &Card, sun: &weather::SunTimes, now: i64, current: bool, slide: f32) {
    let span = (sun.day_end - sun.day_start).max(1);
    let day = ((sun.sunset - sun.sunrise) / 60).max(0);
    let night = (span / 60 - day).max(0);
    c.text(
        40.,
        186.,
        &crate::tr!("白昼 {}小时{:02}分","Daylight {}h {:02}m";day/60,day%60),
        10.,
        W::Regular,
        theme::GRAY,
        H::Left,
    );
    c.text(
        384.,
        186.,
        &crate::tr!("夜晚 {}小时{:02}分","Night {}h {:02}m";night/60,night%60),
        10.,
        W::Regular,
        theme::DIM,
        H::Right,
    );
    let offset = |time: i64| 344. * ((time - sun.day_start) as f32 / span as f32).clamp(0., 1.);
    c.fill(40., 192., 344., 7., 3.5, Color32::from_rgb(38, 50, 92));
    let first = 40. + offset(sun.sunrise);
    let half = (40. + offset(sun.sunset) - first) * 0.5;
    if half > 0. {
        c.hgrad(
            first,
            192.,
            half,
            7.,
            0.,
            Color32::from_rgb(255, 140, 84),
            SUN_LIGHT,
        );
        c.hgrad(
            first + half,
            192.,
            half,
            7.,
            0.,
            SUN_LIGHT,
            Color32::from_rgb(255, 128, 92),
        );
    }
    c.text(40., 211., "0:00", 8.5, W::Regular, theme::DIM, H::Left);
    c.text(384., 211., "24:00", 8.5, W::Regular, theme::DIM, H::Right);
    if current {
        let x = 40. + offset(now) * ease_out(slide);
        c.circle(x, 195.5, 5.2, Color32::BLACK);
        c.circle(x, 195.5, 3.6, theme::WHITE);
        c.text(
            x.clamp(84., 336.),
            211.,
            &crate::tr!("现在 {}","Now {}";sun.clock(now)),
            8.5,
            W::Semibold,
            theme::WHITE,
            H::Center,
        );
    }
}
pub(super) fn paint_sun_times(
    c: &Card,
    report: &weather::Snapshot,
    now: i64,
    time: f32,
    slide: f32,
) {
    heading(c, &report.place);
    let times = report.sun_times.as_ref();
    let today = times.filter(|day| (day.day_start..day.day_end).contains(&now));
    let rise = report.sunrise.as_deref().unwrap_or("--:--");
    let set = report.sunset.as_deref().unwrap_or("--:--");
    let middle = times.map_or_else(|| "--:--".to_owned(), |day| day.clock(day.midpoint()));
    let target = countdown(c, today, now, rise, set);
    body(
        c,
        today.and_then(|sun| sun.progress(now)),
        today.is_some(),
        time,
        slide,
    );
    let labels = [
        (crate::tr!("日出", "Sunrise"), rise),
        (crate::tr!("白昼中点", "Solar noon"), middle.as_str()),
        (crate::tr!("日落", "Sunset"), set),
    ];
    for (index, (name, hour)) in labels.into_iter().enumerate() {
        let (x, y) = orbit(index as f32 / 2.);
        let tint = if target == Some(index) {
            SUN
        } else {
            theme::GRAY
        };
        if index == 1 {
            c.seg((x, y - 4.), (x, y + 2.), 1., Color32::from_white_alpha(60));
        } else {
            c.circle(x, y, 2.6, tint);
        }
        c.text(x, 144., name, 9.5, W::Regular, tint, H::Center);
        c.text(x, 158., hour, 11., W::Semibold, theme::WHITE, H::Center);
    }
    if let Some(times) = times {
        solar_day(c, times, now, today.is_some(), slide);
    }
}
