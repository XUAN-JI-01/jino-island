//! Quiet edges, a paired pixel signature and a single selection colour.
use eframe::egui::{self, pos2, vec2, Color32, Painter, Pos2, Rect, StrokeKind};
pub(crate) const SIGNAL: Color32 = Color32::from_rgb(116, 211, 255);
pub(crate) const GROUP_RADIUS: u8 = 16;

pub(crate) fn glyph(ui: &egui::Ui, key: &str, b: Rect, ink: Color32) {
    let (name, svg) = crate::desk_icons::svg(key);
    let px = (b.width() * ui.ctx().pixels_per_point()).ceil() as u32;
    egui::Image::from_bytes(format!("bytes://desk/{name}-{px}.svg"), svg)
        .fit_to_exact_size(b.size())
        .tint(ink)
        .paint_at(ui, b);
}
pub(crate) fn eyes(p: &Painter, c: Pos2, ink: Color32, step: f32) {
    let mut mesh = egui::Mesh::default();
    for side in [-1., 1.] {
        for y in 0..5 {
            for x in 0..2 {
                let at = c + vec2(side * (2.5 + x as f32), y as f32 - 2.) * step;
                mesh.add_colored_rect(
                    Rect::from_center_size(at, egui::Vec2::splat(step * 0.89)),
                    ink,
                );
            }
        }
    }
    p.add(egui::Shape::mesh(mesh));
}
// Sample the perimeter only. No backdrop sampling, fill, or blur pass.
pub(crate) fn edge(p: &Painter, b: Rect, r: f32, dark: bool, power: f32) {
    let r = r.min(b.width().min(b.height()) * 0.5);
    let ink = if dark {
        Color32::from_rgb(200, 224, 255)
    } else {
        Color32::from_rgb(49, 82, 125)
    };
    let stroke = |k| crate::paint::alpha(ink, power * k);
    let line = 1. / p.pixels_per_point();
    p.rect_stroke(b, r, (line, stroke(0.42)), StrokeKind::Inside);
    if b.width() < b.height() || r < 5. {
        return;
    }
    for sign in [-1., 1.] {
        let center = pos2(b.center().x + sign * (b.width() * 0.5 - r), b.top() + r);
        let at = |n: i32| {
            let a = (n as f32 / 16. - 0.5) * std::f32::consts::PI;
            center + vec2(sign * a.cos(), a.sin()) * (r - line * 0.65)
        };
        let mut prev = at(0);
        for n in 1..=16 {
            let next = at(n);
            let k = 1. - ((n as f32 - 5.) / 6.).abs().min(1.);
            if k > 0. {
                p.line_segment([prev, next], (line, stroke(k * k * 0.64)));
            }
            prev = next;
        }
    }
}

/// Centre the visible glyphs, including mixed CJK and Latin runs. Space for a
/// colour sample is part of the same group, not a second left-aligned column.
pub(crate) fn action_button(ui: &mut egui::Ui, width: f32, label: &str, dot: Option<Color32>) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(width, 30.), egui::Sense::click());
    let style = ui.style().interact(&r);
    let p = ui.painter();
    p.rect(rect, rect.height() * 0.5, style.weak_bg_fill, style.bg_stroke, StrokeKind::Inside);
    let prefix = if dot.is_some() { 16. } else { 0. };
    let ink = ui.visuals().override_text_color.unwrap_or(style.text_color());
    let layout = |size| p.layout_no_wrap(label.to_owned(), egui::FontId::proportional(size), ink);
    let mut g = layout(12.5);
    let room = width - 9. - prefix;
    if g.mesh_bounds.width() > room {
        g = layout(12.5 * room / g.mesh_bounds.width());
    }
    let center = rect.center();
    if let Some(color) = dot {
        p.circle(center - vec2((g.mesh_bounds.width() + prefix) * 0.5 - 5., 0.), 4.7, color,
                 (0.75, Color32::from_white_alpha(95)));
    }
    p.galley(center + vec2(prefix * 0.5, 0.) - g.mesh_bounds.center().to_vec2(), g, ink);
    crate::extras::settings_focus_ring(ui, &r);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}
