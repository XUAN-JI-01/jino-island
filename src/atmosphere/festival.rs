//! A single scalable skin. The resident row stays centered inside its two ornament slots.
use super::*;
pub(super) const WARM: [Color32; 3] = [
    Color32::from_rgb(105, 10, 28),
    Color32::from_rgb(248, 57, 30),
    Color32::from_rgb(255, 183, 62),
];
const LAMB: &[u8] = include_bytes!("../../assets/festival/lamb.svg");
const CLOUD: &[u8] = include_bytes!("../../assets/festival/cloud.svg");
const GOLD: Color32 = Color32::from_rgb(255, 218, 137);
fn art(p: &egui::Painter, lamb: bool, b: Rect) {
    let key = egui::Id::new(("new-year-art", lamb));
    let ctx = p.ctx();
    let image = ctx
        .data(|s| s.get_temp::<egui::TextureHandle>(key))
        .or_else(|| {
            let image = egui_extras::image::load_svg_bytes(if lamb { LAMB } else { CLOUD }).ok()?;
            let tex = ctx.load_texture(
                if lamb { "lantern-lamb" } else { "lucky-cloud" },
                image,
                egui::TextureOptions::LINEAR,
            );
            ctx.data_mut(|s| s.insert_temp(key, tex.clone()));
            Some(tex)
        });
    if let Some(image) = image {
        p.image(
            image.id(),
            b,
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color32::WHITE,
        );
    }
}
pub(super) fn silk(p: &egui::Painter, b: Rect, r: f32, glass: bool) {
    let r = r.min(b.width().min(b.height()) / 2.).max(0.);
    let detail = ((b.width() / 6.).ceil() as u32).clamp(28, 90);
    let mut mesh = egui::Mesh::default();
    let expanded = ((b.height() - 36.) / 92.).clamp(0., 1.);
    let rgb = Color32::from_rgb;
    for i in 0..=detail {
        let t = i as f32 / detail as f32;
        let x = t * b.width();
        let dx = (r - x.min(b.width() - x)).max(0.);
        let pad = (r - (r * r - dx * dx).max(0.).sqrt()).min(b.height() * 0.5);
        let mid = color(rgb(194, 16, 37), rgb(234, 48, 26), t);
        let top = color(rgb(247, 46, 37), rgb(255, 143, 40), t * t);
        let split = (0.15 + 0.82 * t * (2. - t)).min(0.96);
        for (j, (v, ink)) in [
            (0., top),
            (split, color(mid, top, 0.32)),
            (split, mid),
            (1., color(rgb(154, 6, 29), mid, t)),
        ]
        .into_iter()
        .enumerate()
        {
            let ink = color(ink, rgb(46, 5, 14), 0.12 + 0.71 * expanded);
            mesh.colored_vertex(
                pos2(b.left() + x, b.top() + pad + (b.height() - 2. * pad) * v),
                Color32::from_rgba_unmultiplied(
                    ink.r(),
                    ink.g(),
                    ink.b(),
                    if glass { 198 } else { 255 },
                ),
            );
            if i > 0 && j > 0 {
                let k = i * 4 + j as u32;
                mesh.add_triangle(k - 5, k - 4, k);
                mesh.add_triangle(k - 5, k, k - 1);
            }
        }
    }
    p.add(mesh);
    p.rect_stroke(
        b,
        r,
        egui::Stroke::new(if b.height() > 45. { 1.25 } else { 1. }, GOLD),
        egui::StrokeKind::Inside,
    );
}
pub(super) fn ornaments(p: &egui::Painter, b: Rect) {
    let s = b.height() - 2.;
    art(
        p,
        true,
        Rect::from_center_size(pos2(b.left() + s * 0.67, b.center().y), vec2(s, s)),
    );
    art(
        p,
        false,
        Rect::from_center_size(
            pos2(b.right() - s * 0.68, b.center().y + 1.),
            vec2(s * 1.02, s * 0.56),
        ),
    );
}
pub(super) enum Placement {
    Timer,
    Wide,
    Gutters,
}

pub(super) fn card_art(p: &egui::Painter, b: Rect, placement: Placement) {
    let mut ink = p.with_clip_rect(b.shrink(4.));
    let k = (b.width() / crate::app::PW)
        .min(b.height() / 206.)
        .clamp(0.2, 1.6);
    let fade = ((b.height() - 120.) / 65.).clamp(0., 1.);
    // Leave the bottom controls clear. Only the controls page has a wide footer.
    let (x, bottom, size, cloud, opacity) = match placement {
        Placement::Timer => (134., 30., 31., 46., 0.62),
        Placement::Wide => (48., 34., 47., 68., 0.38),
        Placement::Gutters => (19., 38., 22., 25., 0.48),
    };
    ink.multiply_opacity(opacity * fade);
    let y = b.bottom() - bottom * k;
    art(
        &ink,
        true,
        Rect::from_center_size(pos2(b.left() + x * k, y), vec2(size, size) * k),
    );
    art(
        &ink,
        false,
        Rect::from_center_size(pos2(b.right() - x * k, y), vec2(cloud, cloud * 0.545) * k),
    );
}
pub(super) fn preview(ui: &mut egui::Ui) {
    let w = ui.available_width();
    let (rect, _) =
        ui.allocate_exact_size(vec2(w, (w * 0.32).clamp(126., 200.)), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 12., Color32::from_rgb(66, 9, 21));
    let scale = (w / 495.).min(1.42);
    let cx = rect.center().x;
    let cy = rect.center().y;
    let panel = Rect::from_center_size(
        pos2(cx + 16. * scale, cy + 4. * scale),
        vec2(346., 58.) * scale,
    );
    for (x, y, s) in [
        (0.09, 0.24, 5.),
        (0.15, 0.84, 3.),
        (0.39, 0.13, 2.5),
        (0.84, 0.23, 3.),
        (0.94, 0.6, 5.),
        (0.72, 0.86, 4.),
        (0.51, 0.78, 2.),
    ] {
        let at = rect.min + vec2(x * w, y * rect.height());
        let d = s * scale;
        p.add(egui::Shape::convex_polygon(
            vec![
                at - vec2(d, 0.),
                at - vec2(0., d * 1.6),
                at + vec2(d, 0.),
                at + vec2(0., d * 1.6),
            ],
            GOLD,
            egui::Stroke::NONE,
        ));
    }
    silk(&p, panel, panel.height() * 0.5, false);
    art(
        &p,
        false,
        Rect::from_center_size(
            pos2(panel.right() - 8. * scale, cy + 17. * scale),
            vec2(74., 41.) * scale,
        ),
    );
    art(
        &p,
        true,
        Rect::from_center_size(
            pos2(panel.left() + 10. * scale, cy - 3. * scale),
            vec2(107., 107.) * scale,
        ),
    );
    let ink = Color32::from_rgb(255, 244, 206);
    let gap = 4. * scale;
    for sign in [-1., 1.] {
        for (ix, iy) in [(0, 0), (1, 0), (2, 0), (-1, 1), (3, 1), (-1, 2), (3, 2)] {
            let at = pos2(
                panel.center().x + sign * 27. * scale + (ix as f32 - 1.) * gap,
                panel.center().y + (iy as f32 - 1.) * gap,
            );
            p.rect_filled(Rect::from_center_size(at, vec2(gap, gap) * 0.86), 0., ink);
        }
    }
}
#[test]
fn market_123_art_decodes() {
    for data in [LAMB, CLOUD] {
        let image = egui_extras::image::load_svg_bytes(data).unwrap();
        let n = image.pixels.iter().filter(|p| p.a() > 200).count();
        assert!(n > image.pixels.len() / 8 && n < image.pixels.len() * 9 / 10);
    }
}
