use eframe::egui::{Galley, Rect};
use std::sync::Arc;

// Egui aligns the font metrics of fallback faces. The ink can still sit several
// pixels apart, especially when a Hangul fallback shares a row with Latin text.
// Offset complete runs, keeping punctuation, descenders and digit advances intact.
fn group(c: char) -> usize {
    match c {
        '\u{3400}'..='\u{9fff}' | '\u{3040}'..='\u{30ff}' | '\u{20000}'..='\u{323af}' => 0,
        '\u{ac00}'..='\u{d7a3}' | '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' => 1,
        '0'..='9' | '%' => 2,
        'A'..='Z' | 'a'..='z' | '(' | ')' | '[' | ']' | '/' | '-' | '+' => 3,
        ':' | '：' | '·' => 4,
        '\u{a000}'..='\u{a4cf}' => 5,
        _ => 6,
    }
}
pub(crate) fn align_ink(mut g: Arc<Galley>) -> Arc<Galley> {
    if g.text().is_ascii() && !g.text().as_bytes().iter().any(u8::is_ascii_digit) {
        return g;
    }
    let mut changed = false;
    for n in 0..g.rows.len() {
        let row = &g.rows[n];
        let mut bounds = [(f32::INFINITY, f32::NEG_INFINITY); 6];
        let mut visible = 0;
        let mut mask = 0u8;
        for glyph in &row.glyphs {
            if glyph.uv_rect.is_nothing() {
                continue;
            }
            visible += 1;
            let idx = group(glyph.chr);
            if idx >= 6 {
                continue;
            }
            mask |= 1 << idx;
            if matches!(glyph.chr, '(' | ')' | '[' | ']' | '/' | '+' | '-' | '%') {
                continue;
            }
            let top = glyph.pos.y + glyph.uv_rect.offset.y;
            bounds[idx].0 = bounds[idx].0.min(top);
            bounds[idx].1 = bounds[idx].1.max(top + glyph.uv_rect.size.y);
        }
        if mask.count_ones() < 2 || visible * 4 != row.visuals.glyph_vertex_range.len() {
            continue;
        }
        let centers = bounds.map(|(top, bottom)| (top + bottom) * 0.5);
        let Some(target) = [0, 1, 2, 3, 5]
            .into_iter()
            .map(|i| centers[i])
            .find(|c| c.is_finite())
        else {
            continue;
        };
        let ppp = g.pixels_per_point;
        let delta = centers.map(|y| {
            if y.is_finite() {
                ((target - y) * ppp).round() / ppp
            } else {
                0.
            }
        });
        if delta.iter().all(|v| *v == 0.) {
            continue;
        }
        let row = &mut Arc::make_mut(&mut g).rows[n];
        let mut vi = row.visuals.glyph_vertex_range.start;
        let mut previous = 0.;
        for glyph in &mut row.glyphs {
            if glyph.uv_rect.is_nothing() {
                continue;
            }
            let k = group(glyph.chr);
            let dy = if matches!(glyph.chr, '.' | ',' | '%' | '\'') {
                previous
            } else if k == 3 && !centers[3].is_finite() {
                0.
            } else {
                delta.get(k).copied().unwrap_or(0.)
            };
            previous = dy;
            glyph.pos.y += dy;
            for vertex in &mut row.visuals.mesh.vertices[vi..vi + 4] {
                vertex.pos.y += dy;
            }
            vi += 4;
        }
        row.visuals.mesh_bounds = row.visuals.mesh.calc_bounds();
        changed = true;
    }
    if changed {
        Arc::make_mut(&mut g).mesh_bounds = g
            .rows
            .iter()
            .map(|r| r.visuals.mesh_bounds)
            .fold(Rect::NOTHING, Rect::union);
    }
    g
}

#[test]
fn island_122_baseline_across_dpi() {
    use eframe::egui::{self, Color32};
    for scale in [1., 1.25, 1.5, 2.] {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        ctx.set_pixels_per_point(scale);
        let _ = ctx.run(Default::default(), |ctx| {
            for text in [
                "作曲 : 刘葛吾",
                "条件 09:41",
                "조건 (LOVE OPTIONS)",
                "第 3 段 · 09:41 / 56%",
            ] {
                let job = crate::paint::status_text(text, 12., Color32::WHITE);
                let g = align_ink(ctx.fonts(|f| f.layout_job(job)));
                let mut bounds = [(f32::INFINITY, f32::NEG_INFINITY); 6];
                for glyph in &g.rows[0].glyphs {
                    let k = group(glyph.chr);
                    if k >= 6
                        || glyph.uv_rect.is_nothing()
                        || matches!(glyph.chr, '(' | ')' | '/' | '%')
                    {
                        continue;
                    }
                    let y = glyph.pos.y + glyph.uv_rect.offset.y;
                    bounds[k].0 = bounds[k].0.min(y);
                    bounds[k].1 = bounds[k].1.max(y + glyph.uv_rect.size.y);
                }
                let mut values = bounds
                    .into_iter()
                    .map(|(a, b)| (a + b) * 0.5)
                    .filter(|v| v.is_finite());
                let center = values.next().unwrap();
                for y in values {
                    assert!(
                        (y - center).abs() * g.pixels_per_point <= 1.1,
                        "{text} {scale} {y} {center}"
                    );
                }
            }
        });
    }
}
