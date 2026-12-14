use super::*;
const fn rgb(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}
pub(super) const SUN: Color32 = rgb(0xffc448);
pub(super) const SUN_LIGHT: Color32 = rgb(0xffe078);
pub(super) const MOON: Color32 = rgb(0xf6ecc4);
pub(super) const NIGHT: Color32 = rgb(0x96a0ff);
pub(super) const RAIN: Color32 = rgb(0x60aaff);
pub(super) const WARN: Color32 = rgb(0xffa64d);
const SUN_CORE: Color32 = rgb(0xffa82c);
const CLOUD: Color32 = rgb(0xeef2fa);
const CLOUD_SHADE: Color32 = rgb(0xa0aec8);
const STORM: Color32 = rgb(0xb8c0d6);
const STORM_SHADE: Color32 = rgb(0x6e7692);
const SNOW: Color32 = rgb(0xdeeeff);
const FOG: Color32 = rgb(0xe4eaf4);
const BOLT: Color32 = rgb(0xffd040);

pub(crate) fn light_tone(color: Color32, p: &crate::skin_paint::Palette) -> Color32 {
    let background: u16 = p.paper.iter().map(|&v| v as u16).sum();
    if background > 384 && color.a() > 0 {
        let [r, g, b, a] = color.to_array();
        let premultiplied = |channel: u8| ((u16::from(channel) * u16::from(a) + 127) / 255) as u8;
        let hues = [
            (SUN, 0xffb224),
            (SUN_CORE, 0xff921c),
            (SUN_LIGHT, 0xffca40),
            (MOON, 0xf4b034),
            (CLOUD, 0xc8d4e6),
            (CLOUD_SHADE, 0x889abc),
            (FOG, 0x8494b0),
            (STORM, 0xa4b0c8),
            (STORM_SHADE, 0x6e7a98),
            (RAIN, 0x2e90fa),
            (SNOW, 0x5caaee),
            (BOLT, 0xffb012),
            (NIGHT, 0xf4b034),
            (Color32::WHITE, 0xffffff),
        ];
        let is_match = |ink: Color32| {
            r.abs_diff(premultiplied(ink.r()))
                .max(g.abs_diff(premultiplied(ink.g())))
                .max(b.abs_diff(premultiplied(ink.b())))
                <= premultiplied(6).max(1)
        };
        if let Some((_, v)) = hues.into_iter().find(|&(ink, _)| is_match(ink)) {
            let v = rgb(v);
            return Color32::from_rgba_premultiplied(
                premultiplied(v.r()),
                premultiplied(v.g()),
                premultiplied(v.b()),
                a,
            );
        }
    }
    crate::skin_paint::map_color(color, p)
}
pub(super) fn toned(c: &Card, draw: impl FnOnce()) {
    let ctx = c.ui.ctx();
    let layer = c.painter.layer_id();
    let mark = crate::skin_paint::shape_count(ctx, layer);
    draw();
    crate::skin_paint::tone_since(ctx, layer, mark, light_tone);
}

pub(super) fn tint(kind: Kind) -> Color32 {
    match kind {
        Kind::Sun | Kind::Partly => SUN,
        Kind::PartlyNight | Kind::Moon => NIGHT,
        Kind::Fog | Kind::Cloud => CLOUD_SHADE,
        Kind::Snow => SNOW,
        Kind::Thunder => rgb(0xb092ff),
        _ => RAIN,
    }
}
pub(super) fn hero_colors(kind: Kind) -> (Color32, Color32) {
    let (sky, base) = match kind {
        Kind::Sun | Kind::Partly => (0x4692ec, 0x265eba),
        Kind::PartlyNight | Kind::Moon => (0x2c3468, 0x141836),
        Kind::Cloud | Kind::Fog => (0x687a98, 0x3c4862),
        Kind::Snow => (0x7092c4, 0x425e8c),
        Kind::Thunder => (0x4c4278, 0x201c3c),
        _ => (0x466898, 0x24365a),
    };
    (rgb(sky), rgb(base))
}
pub(super) fn sun_at(c: &Card, x: f32, y: f32, r: f32, phase: f32, detail: bool) {
    let rays = if detail { 10 } else { 8 };
    for i in 0..rays {
        let theta = TAU * i as f32 / rays as f32 + phase;
        let (dy, dx) = theta.sin_cos();
        let tip = r * if detail && i % 2 == 1 { 0.88 } else { 1. };
        c.seg(
            (x + dx * r * 0.66, y + dy * r * 0.66),
            (x + dx * tip, y + dy * tip),
            (r * 0.13).max(0.75),
            SUN,
        );
    }
    if detail {
        c.glow(x, y, r * 0.81, paint::alpha(SUN, 0.22));
    }
    c.circle(x, y, r * 0.52, SUN_CORE);
    c.circle(x - r * 0.055, y - r * 0.075, r * 0.45, SUN);
    if detail {
        c.circle(x - r * 0.14, y - r * 0.18, r * 0.17, SUN_LIGHT);
    }
}
pub(super) fn sparkle(c: &Card, x: f32, y: f32, r: f32, color: Color32) {
    let points = [
        (x, y - r),
        (x + r * 0.2, y - r * 0.22),
        (x + r * 0.76, y),
        (x + r * 0.2, y + r * 0.22),
        (x, y + r),
        (x - r * 0.2, y + r * 0.22),
        (x - r * 0.76, y),
        (x - r * 0.2, y - r * 0.22),
    ];
    for i in 0..8 {
        c.poly(&[(x, y), points[i], points[(i + 1) % 8]], color);
    }
}
pub(super) fn moon_at(c: &Card, x: f32, y: f32, r: f32, time: f32, detail: bool) {
    // The crescent is the interval between two arcs with common tips.
    // The open side stays transparent over the real desktop.
    let mut mesh = egui::Mesh::default();
    let steps = if detail { 24 } else { 14 };
    let tilt = -0.65_f32;
    let (sine, cosine) = tilt.sin_cos();
    let point = |u: f32, v: f32| {
        c.pos(
            x + r * (u * cosine - v * sine),
            y + r * (u * sine + v * cosine),
        )
    };
    for row in 0..=steps {
        let angle = PI * row as f32 / steps as f32;
        let v = angle.cos() * 0.79;
        let arc = angle.sin();
        mesh.colored_vertex(point(-0.12 - arc * 0.69, v), MOON);
        mesh.colored_vertex(point(-0.12 - arc * 0.04, v), MOON);
        if row > 0 {
            let i = row * 2;
            mesh.indices
                .extend_from_slice(&[i - 2, i, i - 1, i - 1, i, i + 1]);
        }
    }
    c.painter.add(egui::Shape::mesh(mesh));
    sparkle(
        c,
        x + r * 0.46,
        y - r * 0.34,
        r * 0.22,
        paint::alpha(MOON, 0.8 + 0.2 * (time * 2.).cos()),
    );
    if detail {
        sparkle(c, x + r * 0.66, y + r * 0.03, r * 0.12, MOON);
    }
}
fn bank(c: &Card, x: f32, y: f32, r: f32, body: Color32, shadow: Color32) {
    for (dy, color) in [(0.105, shadow), (0., body)] {
        let row = y + r * dy;
        c.fill(
            x - r * 0.84,
            row - r * 0.09,
            r * 1.66,
            r * 0.50,
            r * 0.24,
            color,
        );
        for (dx, up, rad) in [
            (-0.45, 0.03, 0.32),
            (-0.05, -0.19, 0.43),
            (0.37, -0.04, 0.35),
        ] {
            c.circle(x + dx * r, row + up * r, rad * r, color);
        }
    }
}
fn flakes(c: &Card, x: f32, y: f32, r: f32, phase: f32, detail: bool) {
    for ray in 0..6 {
        let angle = phase + TAU * ray as f32 / 6.;
        let (v, u) = angle.sin_cos();
        let at = |s: f32, f: f32| (x + r * (s * u - f * v), y + r * (s * v + f * u));
        c.seg(at(0., 0.), at(1., 0.), (r * 0.10).max(0.75), SNOW);
        for sign in [-1., 1.] {
            c.seg(
                at(0.55, 0.),
                at(0.72, 0.19 * sign),
                (r * 0.09).max(0.6),
                SNOW,
            );
            if detail {
                c.seg(at(0.78, 0.), at(0.92, 0.13 * sign), r * 0.07, SNOW);
            }
        }
    }
}
fn falling(c: &Card, x: f32, y: f32, r: f32, count: usize, time: Option<f32>, drizzle: bool) {
    for i in 0..count {
        let phase = time.map_or(0.45, |t| (t * 1.05 + i as f32 * 0.31).fract());
        let x = x + (i as f32 - (count - 1) as f32 / 2.) * r * 0.42;
        let y = y + (phase - 0.45) * r * 0.38;
        let ink = paint::alpha(RAIN, 0.78 + 0.22 * (PI * phase).sin());
        if drizzle {
            paint::droplet(
                c,
                x,
                y + (i % 2) as f32 * r * 0.41,
                r * if i == 1 { 0.76 } else { 0.58 },
                ink,
            );
        } else {
            c.seg(
                (x + r * 0.08, y - r * 0.11),
                (x - r * 0.08, y + r * 0.20),
                (r * 0.13).max(0.75),
                ink,
            );
        }
    }
}
pub(crate) fn icon(c: &Card, x: f32, y: f32, size: f32, kind: Kind) {
    icon_at(c, x, y, size, kind, None)
}
pub(crate) fn icon_at(c: &Card, x: f32, y: f32, size: f32, kind: Kind, clock: Option<f32>) {
    if size>=11. && meteo(c,x,y,size,kind,clock){return;}
    let r = size * 0.5;
    let t = clock.unwrap_or(0.);
    let detail = size >= 22.;
    let wave = (t * 0.9).sin() * r * 0.03;
    toned(c, || match kind {
        Kind::Sun => sun_at(c, x, y, 0.92 * r, t * 0.25, detail),
        Kind::Moon => moon_at(c, x, y, r * 1.06, t, detail),
        Kind::Partly | Kind::PartlyNight => {
            let sx = x + r * 0.30;
            let sy = y - r * 0.29;
            if matches!(kind, Kind::Partly) {
                sun_at(c, sx, sy, 0.63 * r, t * 0.25, detail)
            } else {
                moon_at(c, sx, sy, 0.70 * r, t, detail)
            }
            bank(
                c,
                x - r * 0.12 + wave,
                y + r * 0.23,
                r * 0.92,
                CLOUD,
                CLOUD_SHADE,
            );
        }
        Kind::Cloud => {
            bank(
                c,
                x + r * 0.25 - wave,
                y - r * 0.18,
                r * 0.70,
                CLOUD_SHADE,
                STORM_SHADE,
            );
            bank(c, x - r * 0.1 + wave, y + r * 0.10, r, CLOUD, CLOUD_SHADE);
        }
        Kind::Fog => {
            for (i, w) in [0.62, 0.88, 0.71, 0.50].into_iter().enumerate() {
                let yy = y + r * (i as f32 * 0.30 - 0.46);
                let dx = (t * 0.75 + i as f32 * 1.4).sin() * r * 0.1;
                c.fill(
                    x + dx - r * w,
                    yy,
                    r * w * 2.,
                    r * 0.15,
                    (r * 0.08).max(0.5),
                    FOG,
                );
            }
        }
        Kind::Snow => flakes(c, x, y, r * 0.92, t * 0.34, detail),
        Kind::Drizzle => falling(c, x, y - r * 0.12, r, 3, clock, true),
        Kind::Rain | Kind::Shower => {
            let shower = matches!(kind, Kind::Shower);
            if shower {
                sun_at(c, x + r * 0.37, y - r * 0.40, r * 0.43, t * 0.25, false);
            }
            bank(c, x + wave, y - r * 0.17, r * 0.92, STORM, STORM_SHADE);
            falling(
                c,
                x,
                y + r * 0.51,
                r,
                if shower { 2 } else { 3 },
                clock,
                false,
            );
        }
        Kind::Thunder => {
            let points = [
                (-0.12, -0.92),
                (-0.60, 0.14),
                (-0.05, 0.10),
                (-0.24, 0.93),
                (0.65, -0.25),
                (0.12, -0.20),
                (0.42, -0.92),
            ];
            let at = |i: usize| (x + r * points[i].0, y + r * points[i].1);
            let opacity = if clock.is_some() {
                0.81 + 0.19 * (t * 2.8).cos().powi(6)
            } else {
                1.
            };
            for [a, b, d] in [[0, 1, 2], [0, 2, 5], [0, 5, 6], [2, 3, 4], [2, 4, 5]] {
                c.poly(&[at(a), at(b), at(d)], paint::alpha(BOLT, opacity));
            }
        }
    });
}
pub(super) fn location_glyph(c: &Card, x: f32, y: f32, ink: Color32, hole: Color32) {
    c.poly(&[(x, y + 4.3), (x - 3., y - 0.45), (x + 3., y - 0.45)], ink);
    c.circle(x, y - 1.6, 3.4, ink);
    c.circle(x, y - 1.6, 1.3, hole);
}

// Meteocons by Bas Milius, MIT. Keep the original vector painter as the
// fallback and for the very smallest resident symbols.
fn meteo(c:&Card,x:f32,y:f32,size:f32,kind:Kind,clock:Option<f32>)->bool{
    let (name,b):(&str,&[u8])=match kind {
        Kind::Sun=>("clear-day",include_bytes!("../../assets/weather/meteocons/clear-day.png")),
        Kind::Moon=>("clear-night",include_bytes!("../../assets/weather/meteocons/clear-night.png")),
        Kind::Partly=>("partly-cloudy-day",include_bytes!("../../assets/weather/meteocons/partly-cloudy-day.png")),
        Kind::PartlyNight=>("partly-cloudy-night",include_bytes!("../../assets/weather/meteocons/partly-cloudy-night.png")),
        Kind::Cloud=>("overcast",include_bytes!("../../assets/weather/meteocons/overcast.png")),
        Kind::Fog=>("fog",include_bytes!("../../assets/weather/meteocons/fog.png")),
        Kind::Drizzle=>("drizzle",include_bytes!("../../assets/weather/meteocons/drizzle.png")),
        Kind::Rain=>("rain",include_bytes!("../../assets/weather/meteocons/rain.png")),
        Kind::Shower=>("rain",include_bytes!("../../assets/weather/meteocons/rain.png")),
        Kind::Snow=>("snow",include_bytes!("../../assets/weather/meteocons/snow.png")),
        Kind::Thunder=>("thunderstorms-rain",include_bytes!("../../assets/weather/meteocons/thunderstorms-rain.png")),
    };
    let key=egui::Id::new(("meteocons",name));
    let ctx=c.ui.ctx();
    let tex=ctx.data(|d|d.get_temp::<egui::TextureHandle>(key)).or_else(||{
        let im=image::load_from_memory(b).ok()?.to_rgba8();
        let image=egui::ColorImage::from_rgba_unmultiplied([im.width()as usize,im.height()as usize],im.as_raw());
        let tex=ctx.load_texture(name,image,egui::TextureOptions::LINEAR);
        ctx.data_mut(|d|d.insert_temp(key,tex.clone()));
        Some(tex)
    });
    let Some(tex)=tex else{return false};
    let y=y+clock.unwrap_or(0.).sin()*size*0.018;
    c.painter.image(tex.id(),c.rect(x-size*0.5,y-size*0.5,size,size),egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.)),Color32::WHITE);
    true
}
