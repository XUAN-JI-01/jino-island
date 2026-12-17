//! A pair of premultiplied, low-pass filtered levels per launcher. Small shell
//! icons stay at native resolution until the final draw, never enlarged then reduced.
use super::*;
use egui::ColorImage;

#[derive(Default)]
pub(crate) struct Icons {
    // Settings preview and the live dock can have different monitor scales.
    levels: Vec<(usize, crate::icons::Cache)>,
}
impl Icons {
    pub(crate) fn retain(&mut self, paths: &[PathBuf]) {
        for (_, cache) in &mut self.levels {
            cache.retain(paths);
        }
    }
    pub(crate) fn paint(
        &mut self,
        ui: &Ui,
        path: &Path,
        rect: Rect,
        base: f32,
        rest: bool,
    ) -> bool {
        let scale = ui.painter().pixels_per_point();
        let px = (base * scale).round().clamp(8., 192.) as usize;
        if let Some(index) = self.levels.iter().position(|(s, _)| *s == px) {
            self.levels.swap(0, index);
        } else {
            self.levels.truncate(1);
            self.levels.insert(0, (px, Default::default()));
        }
        let Some(tex) = self.levels[0]
            .1
            .prepared(ui.ctx(), path, move |src| atlas(src, px))
        else {
            return false;
        };
        let [w, h] = tex.size();
        let side = w - h - 2;
        let (x, d) = if rect.width() * scale > px as f32 * 1.13 {
            (side + 2, h)
        } else {
            (0, side)
        };
        let uv = Rect::from_min_max(
            pos2(x as f32 / w as f32, 0.),
            pos2((x + d) as f32 / w as f32, d as f32 / h as f32),
        );
        // Stable texel centers at rest, continuous motion during spring travel.
        let target = if rest { snap(rect, scale) } else { rect };
        ui.painter().image(tex.id(), target, uv, Color32::WHITE);
        true
    }
}

fn snap(rect: Rect, scale: f32) -> Rect {
    let size = (rect.size() * scale).round();
    Rect::from_min_size(
        (rect.center() * scale - size * 0.5).round() / scale,
        size / scale,
    )
}

fn atlas(src: ColorImage, px: usize) -> ColorImage {
    use image::{
        imageops::{resize, FilterType},
        RgbaImage,
    };
    let [w, h] = src.size;
    let max = w.max(h);
    let small = px.min(max).max(1);
    let large = (px * 3).div_ceil(2).min(max).max(1);
    let mut out = ColorImage::new([small + 2 + large, large], Color32::TRANSPARENT);
    let source = RgbaImage::from_fn(w as u32, h as u32, |x, y| {
        image::Rgba(src.pixels[y as usize * w + x as usize].to_array())
    });
    for (offset, d) in [(0, small), (small + 2, large)] {
        let fit = |n: usize| ((n * d + max / 2) / max).max(1);
        let (x, y) = (fit(w), fit(h));
        let img = resize(&source, x as u32, y as u32, FilterType::Lanczos3);
        for (i, j, c) in img.enumerate_pixels() {
            let [r, g, b, a] = c.0;
            out[(offset + (d - x) / 2 + i as usize, (d - y) / 2 + j as usize)] =
                Color32::from_rgba_premultiplied(r.min(a), g.min(a), b.min(a), a);
        }
    }
    out
}
#[test]
fn alpha_edges_are_filtered_and_origins_follow_monitor_pixels() {
    let mut src = ColorImage::new([96, 96], Color32::TRANSPARENT);
    for y in 0..96 {
        for x in 0..=y {
            src[(x, y)] = Color32::WHITE;
        }
    }
    for k in [1., 1.25, 1.5, 1.75, 2.] {
        let rect = snap(
            Rect::from_center_size(pos2(102.5, 32.5), Vec2::splat(32.)),
            k,
        );
        assert_eq!(rect.min * k, (rect.min * k).round());
        assert_eq!(rect.max * k, (rect.max * k).round());
        let side = (k * 32.) as usize;
        let pair = atlas(src.clone(), side);
        assert!((1..side - 1).all(|i| (50..=225).contains(&pair[(i, i)].a())));
        assert!(pair
            .pixels
            .iter()
            .all(|c| c.r() <= c.a() && c.g() <= c.a() && c.b() <= c.a()));
    }
}
