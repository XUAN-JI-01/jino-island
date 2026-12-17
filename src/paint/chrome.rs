use super::{mix, Card};
use crate::theme;
use eframe::egui::{Color32, Response};
use std::{f32::consts::PI, hash::Hash};
pub(crate) fn chrome_mark(c: &Card) -> usize {
    crate::skin_paint::shape_count(c.ui.ctx(), c.painter.layer_id())
}
pub(crate) fn chrome_since(c: &Card, first: usize) {
    crate::skin_paint::tone_since(
        c.ui.ctx(),
        c.painter.layer_id(),
        first,
        crate::skin_paint::keep_glass_chrome,
    );
}
fn marked(c: &Card, draw: impl FnOnce()) {
    let first = chrome_mark(c);
    draw();
    chrome_since(c, first);
}
fn white(level: f32, base: f32, range: f32) -> Color32 {
    Color32::from_white_alpha((base + range * level.clamp(0., 1.)) as u8)
}
pub(crate) fn glass_chip(c: &Card, x: f32, y: f32, w: f32, h: f32, r: f32, light: f32) {
    if w.min(h) < 2. {
        return;
    }
    let radius = r.min(w.min(h) / 2.);
    marked(c, || {
        c.fill(x, y, w, h, radius, white(light, 10., 30.));
        c.vgrad(
            x,
            y,
            w,
            h,
            radius,
            white(light, 22., 24.),
            Color32::TRANSPARENT,
        );
        let inset = 0.8 * radius;
        if h >= 8. {
            c.fill(
                x + inset,
                y + h - 1.,
                (w - 2. * inset).max(1.),
                1.,
                0.5,
                Color32::from_black_alpha(28),
            );
        }
        c.stroke(
            x + 0.75,
            y + 0.75,
            w - 1.5,
            h - 1.5,
            (radius - 0.75).max(0.),
            1.5,
            white(light, 120., 60.),
        );
    });
}
pub(crate) fn glass_disc(c: &Card, x: f32, y: f32, r: f32, light: f32) {
    if r < 2. {
        return;
    }
    marked(c, || {
        c.circle(x, y, r, white(light, 10., 28.));
        c.arc(
            x,
            y,
            r - 0.8,
            1.12 * PI,
            1.88 * PI,
            1.1,
            white(light, 26., 30.),
        );
        c.ring(x, y, (r - 0.75).max(0.5), 1.5, white(light, 110., 60.));
    });
}
pub(crate) fn glass_groove(c: &Card, x: f32, y: f32, w: f32, h: f32) {
    if w < 2. || h < 1.5 {
        return;
    }
    let radius = h / 2.;
    let trim = (radius * 0.9).min(w * 0.4);
    let edge = |dy: f32, col| c.fill(x + trim, y + dy, (w - 2. * trim).max(1.), 1., 0.5, col);
    marked(c, || {
        c.fill(x, y, w, h, radius, Color32::from_black_alpha(46));
        if h >= 6. {
            edge(0., Color32::from_black_alpha(56));
        }
        edge(h - 1., Color32::from_white_alpha(26));
    });
}
enum Fill {
    Solid(Color32, Color32),
    Frosted(f32, f32),
    Gpu,
}
struct Bounds {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}
fn button<'u>(c: &Card<'u>, b: Bounds, id: impl Hash, fill: Fill) -> (Response, Card<'u>) {
    let response = c.hit(b.x, b.y, b.w, b.h, id);
    let (hover, press) = c.hover_t(&response);
    let scale = match fill {
        Fill::Gpu => {
            let default = 1. + 0.14 * press;
            #[cfg(all(windows, feature = "sdk-material"))]
            {
                crate::material::control_scale(c.ui.ctx(), response.id).unwrap_or(default)
            }
            #[cfg(not(all(windows, feature = "sdk-material")))]
            {
                default
            }
        }
        _ => 1. + 0.025 * hover - 0.085 * press,
    };
    let inner = c.scaled(b.x + b.w / 2., b.y + b.h / 2., scale);
    match fill {
        Fill::Gpu if hover > 0.01 => marked(c, || {
            inner.fill(b.x, b.y, b.w, b.h, b.h / 2., white(hover, 12., 16.))
        }),
        Fill::Gpu => {}
        Fill::Frosted(level, boost) => {
            glass_chip(&inner, b.x, b.y, b.w, b.h, b.h / 2., level + hover * boost)
        }
        Fill::Solid(normal, lit) => {
            inner.fill(b.x, b.y, b.w, b.h, b.h / 2., mix(normal, lit, hover))
        }
    }
    crate::visual::control_light(&inner,inner.rect(b.x,b.y,b.w,b.h),b.h*0.5);
    (response, inner)
}
pub fn capsule<'u>(
    c: &Card<'u>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    id: impl Hash,
    base: Color32,
    hover: Color32,
) -> (Response, Card<'u>) {
    button(c, Bounds { x, y, w, h }, id, Fill::Solid(base, hover))
}
pub(crate) fn glass_capsule<'u>(
    c: &Card<'u>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    id: &str,
    level: f32,
    boost: f32,
) -> (Response, Card<'u>) {
    button(c, Bounds { x, y, w, h }, id, Fill::Frosted(level, boost))
}
pub(crate) fn material_capsule<'u>(
    c: &Card<'u>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    id: &str,
    base: Color32,
    hover: Color32,
    glass: Option<(bool, f32, f32)>,
    #[cfg(all(windows, feature = "sdk-material"))] role: crate::material::ControlRole,
) -> (Response, Card<'u>) {
    let fill = match glass {
        Some((true, _, _)) if c.live => Fill::Gpu,
        Some((_, level, boost)) => Fill::Frosted(level, boost),
        None => Fill::Solid(base, hover),
    };
    let (response, inner) = button(c, Bounds { x, y, w, h }, id, fill);
    #[cfg(all(windows, feature = "sdk-material"))]
    {
        let surface = match glass {
            Some((true, _, _)) if c.live => Some(c),
            None => Some(&inner),
            _ => None,
        };
        if let Some(canvas) = surface {
            canvas.material_control(&response, canvas.rect(x, y, w, h), h / 2., role);
        }
    }
    (response, inner)
}
pub fn close(c: &Card, x: f32, y: f32, r: f32, ink: Color32) {
    for dy in [-r, r] {
        c.seg((x - r, y + dy), (x + r, y - dy), 1.2, ink);
    }
}
fn arrow(c: &Card, x: f32, y: f32, dir: f32, hover: f32) {
    let center = x + dir * (0.6 + 0.8 * hover);
    let left = center - dir * 2.025;
    let right = center + dir * 1.215;
    c.path(
        &[(left, y - 2.7), (right, y), (left, y + 2.7)],
        1.6,
        Color32::WHITE,
    );
}
pub fn chevron(c: &Card, x: f32, y: f32, dir: f32, hover: f32, press: f32) {
    let button = c.scaled(x, y, 1. - 0.08 * press);
    if hover > 0.001 { button.circle(x,y,9.,Color32::from_white_alpha((hover*38.) as u8)); }
    let button = button.faded(0.65+0.35*hover);
    arrow(&button, x, y, dir, hover);
}
pub(crate) fn chevron_glass(c: &Card, x: f32, y: f32, dir: f32, hover: f32, scale: f32, gpu: bool) {
    let button = c.scaled(x, y, scale);
    if !gpu {
        glass_disc(&button, x, y, 12., 0.18 + 0.82 * hover);
    }
    arrow(&button, x, y, dir, hover);
}
