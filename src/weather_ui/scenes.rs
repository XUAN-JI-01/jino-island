use super::*;
use std::time::Duration;
const NAMES: [(&str, &str); 13] = [
    ("晴空", "Sunlight"),
    ("星夜", "Starlight"),
    ("浮云", "Clouds"),
    ("阴天", "Overcast"),
    ("薄雾", "Haze"),
    ("小雨", "Drizzle"),
    ("骤雨", "Downpour"),
    ("雷雨", "Thunder"),
    ("雨夹雪", "Sleet"),
    ("小雪", "Flurries"),
    ("大雪", "Snowfall"),
    ("长风", "Gusts"),
    ("晚霞", "Sunset"),
];
fn symbol(scene: usize, day: bool) -> Kind {
    match scene {
        0 | 12 => Kind::Sun,
        1 => Kind::Moon,
        2 if day => Kind::Partly,
        2 => Kind::PartlyNight,
        3 => Kind::Cloud,
        4 => Kind::Fog,
        5 => Kind::Drizzle,
        6 => Kind::Rain,
        7 => Kind::Thunder,
        8..=10 => Kind::Snow,
        _ => Kind::Cloud,
    }
}
fn classify(code: u8, day: bool, wind: f32) -> usize {
    match code {
        95..=99 => 7,
        56 | 57 | 66 | 67 | 68 | 69 => 8,
        75 | 86 => 10,
        71..=79 | 85 => 9,
        63..=65 | 81..=82 => 6,
        51..=62 | 80 => 5,
        45 | 48 => 4,
        _ if wind > 36. => 11,
        3 => 3,
        1 | 2 => 2,
        _ => usize::from(!day),
    }
}
fn scene_art(c: &Card, index: usize, day: bool, t: f32, sample: bool, wind: f32, intensity: f32) {
    let c = &c.clipped(14., 28., 391., if sample { 143. } else { 72. });
    let rgb = Color32::from_rgb;
    let alpha = paint::alpha;
    let (a, b) = match index {
        12 => (rgb(255, 135, 74), rgb(198, 90, 165)),
        0 => (rgb(253, 191, 80), rgb(86, 196, 255)),
        7 => (rgb(94, 114, 198), rgb(173, 121, 252)),
        _ if !day => (rgb(76, 105, 225), rgb(113, 79, 203)),
        8..=10 => (rgb(98, 171, 252), rgb(176, 223, 242)),
        _ => (rgb(102, 143, 178), rgb(112, 192, 218)),
    };
    let gain = if sample { 1.0 } else { 0.38 };
    let visibility = |x: f32, y: f32| {
        let fade = |v: f32| (v / 16.).clamp(0., 1.);
        let edge = fade((y - 28.).min((if sample { 171. } else { 100. }) - y))
            * fade((x - 14.).min(405. - x));
        if !sample {
            return edge;
        }
        let panel = fade((x - 211.).abs() - 111.).max(fade(40. - y));
        let bottom = fade((x - 211.).abs() - 133.).max(fade(114. - y));
        edge * panel * bottom
    };
    let shade = |x: f32, y: f32, r: f32, ink: Color32| {
        let mut mesh = egui::Mesh::default();
        for j in 0..=10u32 {
            for i in 0..=24u32 {
                let u = 14. + 391. * i as f32 / 24.;
                let v = 28. + (if sample { 143. } else { 72. }) * j as f32 / 10.;
                let k = (1. - ((x - u).hypot(y - v) / r)).clamp(0., 1.);
                let edge = ((u - 14.).min(405. - u).min(v - 28.).min(if sample {
                    171. - v
                } else {
                    100. - v
                }) / 17.)
                    .clamp(0., 1.);
                mesh.colored_vertex(c.pos(u, v), ink.gamma_multiply(k * edge));
                if i > 0 && j > 0 {
                    let z = j * 25 + i;
                    mesh.add_triangle(z - 26, z - 25, z);
                    mesh.add_triangle(z - 26, z, z - 1);
                }
            }
        }
        c.painter.add(mesh);
    };
    shade(
        114. + 14. * (t * 0.42).sin(),
        72.,
        139.,
        alpha(a, gain * 0.43),
    );
    shade(298., 116., 146., alpha(b, gain * 0.35));
    if !day || index == 1 {
        for i in 0..27 {
            let n = i as f32;
            let x = 25. + (n * 117.9) % 365.;
            let y = 32. + (n * 61.7) % 99.;
            c.circle(
                x,
                y,
                0.65 + 0.25 * (n * 7.).cos(),
                alpha(
                    theme::WHITE,
                    visibility(x, y) * gain * (0.6 + 0.36 * (t * 1.8 + n).sin()),
                ),
            );
        }
    }
    if index == 0 || index == 12 {
        for j in 0..7 {
            let u = j as f32;
            let x = 64. + u * 17. + (t * 0.52 + u * 0.31).sin() * 12.;
            c.poly(
                &[
                    (x, 29.),
                    (x + 6., 29.),
                    (x - 51. + u * 9., 155.),
                    (x - 69. + u * 9., 155.),
                ],
                alpha(a, gain * 0.08),
            );
        }
    }
    if (2..=10).contains(&index) || index == 12 {
        for i in 0..7 {
            let u = i as f32;
            let x = (u * 132. + t * (6. + u + wind * 0.15)).rem_euclid(560.) - 70.;
            let y = if index == 4 || index == 12 {
                68. + u * 10.
            } else {
                34. + (u * 17.) % 32.
            };
            shade(
                x,
                y,
                46. + u * 3.,
                alpha(
                    if index == 12 { a } else { b },
                    gain * if index == 3 || index == 4 { 0.28 } else { 0.15 },
                ),
            );
            if index == 4 {
                c.seg(
                    (x - 67., y),
                    (x + 54., y),
                    4.,
                    alpha(theme::WHITE, 0.09 * gain),
                );
            }
        }
    }
    if index == 7 {
        let pulse = (t * 1.48).sin().max(0.).powi(26);
        c.glow(291., 56., 103., alpha(b, pulse * gain * 0.5));
        if sample {
            c.poly(
                &[
                    (310., 39.),
                    (292., 62.),
                    (300., 62.),
                    (284., 88.),
                    (310., 56.),
                    (301., 56.),
                ],
                alpha(theme::WHITE, 0.28 + pulse * 0.65),
            );
        }
    }
    if (5..=10).contains(&index) {
        let dense = matches!(index, 6 | 7 | 10);
        let count = ((if dense { 80. } else { 41. }) * intensity) as usize;
        for j in 0..count {
            let u = j as f32;
            let snow = index > 8 || index == 8 && j % 2 == 0;
            let layer = 0.5 + 0.5 * (u * 83.).sin();
            let fall = if snow {
                17. + 18. * layer
            } else {
                74. + 69. * layer
            };
            let y = (u * 57.59 + t * fall).rem_euclid(148.);
            let drift = (wind * 0.006 + 0.12).clamp(0.09, 0.5);
            let x = 18.
                + (u * 132.47 - y * drift + if snow { 8. * (t * 1.6 + u).sin() } else { 0. })
                    .rem_euclid(382.);
            let y = y + 27.;
            let ink = alpha(
                if snow { theme::WHITE } else { RAIN },
                visibility(x, y) * gain * (0.22 + layer * 0.45),
            );
            if snow {
                c.circle(x, y, 0.65 + layer * 1.05, ink);
            } else {
                let l = if dense { 9. } else { 4. };
                c.seg((x, y), (x - drift * l, y + l), 0.85, ink);
            }
        }
    }
    if index == 11 {
        for j in 0..10 {
            let n = j as f32;
            let x = (91. * n + t * (89. + n * 9.)).rem_euclid(540.) - 60.;
            let y = 38. + (n * 29.) % 104.;
            for i in 0..12 {
                let point = |u: f32| (x + 7. * u, y + 5. * (u * 0.43 + n + t).sin());
                c.seg(
                    point(i as f32),
                    point(i as f32 + 1.),
                    1.25,
                    alpha(
                        b,
                        visibility(x + 7. * i as f32, y)
                            * gain
                            * 0.57
                            * (i as f32 * PI / 12.).sin(),
                    ),
                );
            }
        }
    }
}
fn control(c: &Card, x: f32, y: f32, w: f32, label: &str, id: &'static str) -> bool {
    let r = c
        .hit(x - w * 0.5, y - 8., w, 16., id)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    c.fill(
        x - w * 0.5,
        y - 7.5,
        w,
        15.,
        7.5,
        paint::alpha(theme::CYAN, if r.hovered() { 0.28 } else { 0.13 }),
    );
    c.centered_text(x, y, label, 9.5, W::Semibold, theme::CYAN, H::Center);
    r.clicked()
}
impl App {
    pub(super) fn weather_motion(&self, c: &Card, env: &Env) -> bool {
        self.settings.dabai.atmosphere.forecast
            && self.open
            && self.page == WEATHER_PAGE
            && c.live
            && !self.weather.picker_open
            && !env.fullscreen_hidden
            && !env.screen_locked
            && crate::bar_layout::animations_enabled()
            && c.ui.ctx().style().animation_time > 0.
            && c.ui.is_rect_visible(c.rect(24., 34., 370., 120.))
    }
    pub(super) fn weather_scene(&mut self, c: &Card, env: &Env) -> bool {
        let motion = self.weather_motion(c, env);
        let t = if motion { (env.t % 3600.) as f32 } else { 0. };
        if let Some((mut i, start)) = self.atmosphere.tour {
            if env.t - start >= 5. && motion {
                i = (i + 1) % NAMES.len();
                self.atmosphere.tour = Some((i, env.t));
            }
            scene_art(c, i, i != 1, t, true, 16., 1.);
            icon_at(c, 143., 81., 60., symbol(i, i != 1), motion.then_some(t));
            c.centered_text(
                202.,
                65.,
                &crate::tr!("漫游  ·  {:02} / 13","Tour  ·  {:02} / 13";i+1),
                10.5,
                W::Regular,
                theme::GRAY,
                H::Left,
            );
            c.centered_text(
                202.,
                91.,
                if !crate::locale::is_english() {
                    NAMES[i].0
                } else {
                    NAMES[i].1
                },
                22.,
                W::Bold,
                theme::WHITE,
                H::Left,
            );
            for j in 0..13 {
                c.circle(
                    149.5 + j as f32 * 10.,
                    123.,
                    if i == j { 2.6 } else { 1.45 },
                    if i == j { theme::CYAN } else { theme::GRAY },
                );
            }
            if control(
                c,
                123.,
                147.,
                61.,
                crate::tr!("上一幕", "Previous"),
                "scene-prev",
            ) {
                self.atmosphere.tour = Some(((i + 12) % 13, env.t));
            }
            if control(
                c,
                296.,
                147.,
                61.,
                crate::tr!("下一幕", "Next"),
                "scene-next",
            ) {
                self.atmosphere.tour = Some(((i + 1) % 13, env.t));
            }
            if control(
                c,
                209.5,
                147.,
                83.,
                crate::tr!("退出漫游", "Exit tour"),
                "scene-exit",
            ) {
                self.atmosphere.tour = None;
            }
            if motion {
                c.ui.ctx().request_repaint_after(Duration::from_millis(40));
            }
            return true;
        }
        if self.weather.picker_open {
            return false;
        }
        if let Some(s) = self.weather.snapshot.as_ref().filter(|_| motion) {
            let now = chrono::Utc::now().timestamp();
            let wind = s.wind.unwrap_or_default();
            let mut index = classify(s.code, s.day, wind);
            let next = s
                .hours
                .iter()
                .find(|h| h.at > now && h.at - now < 5400)
                .map(|h| classify(h.code, h.day, wind));
            if index == 0
                && s.hours
                    .iter()
                    .any(|h| h.at > now && h.at - now < 3600 && !h.day)
            {
                index = 12;
            }
            let factor = if matches!(next, Some(6 | 7 | 10)) {
                1.24
            } else if matches!(next, Some(0 | 1)) {
                0.72
            } else {
                1.
            };
            scene_art(c, index, s.day, t, false, wind, factor);
            c.ui.ctx().request_repaint_after(Duration::from_millis(55));
        }
        if control(
            c,
            209.5,
            if self.weather.snapshot.is_some() {
                109.
            } else {
                64.
            },
            44.,
            crate::tr!("漫游", "Tour"),
            "weather-tour",
        ) {
            self.atmosphere.tour = Some((0, env.t));
        }
        false
    }
}
#[test]
fn thirteen_unique_scenes_and_weather_mapping() {
    assert_eq!(NAMES.len(), 13);
    for (code, day, scene) in [
        (0, true, 0),
        (0, false, 1),
        (45, true, 4),
        (68, false, 8),
        (95, true, 7),
        (86, true, 10),
    ] {
        assert_eq!(classify(code, day, 0.), scene);
    }
    assert_eq!(classify(1, true, 45.), 11);
}
