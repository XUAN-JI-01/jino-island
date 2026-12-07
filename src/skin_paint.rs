//! Apply capsule palettes to untextured foreground shapes after a page has drawn its contents.
mod colors;
pub(crate) use colors::keep_glass_chrome;
pub use colors::{map_color, Palette, CREAM, GLASS_DARK, GLASS_LIGHT, GLASS_LIGHT_READABLE};
use eframe::egui::{self, Color32};
use eframe::epaint::{shape_transform::adjust_colors, ColorMode, Shape};
use std::{
    cell::RefCell,
    sync::{Arc, Mutex, MutexGuard},
};

static MONOCHROME: Mutex<Vec<egui::TextureId>> = Mutex::new(Vec::new());
fn textures() -> MutexGuard<'static, Vec<egui::TextureId>> {
    MONOCHROME.lock().unwrap_or_else(|p| p.into_inner())
}
pub fn mark_monochrome(id: egui::TextureId) {
    let mut set = textures();
    if !set.contains(&id) {
        set.push(id);
    }
}
pub fn mark_colored(id: egui::TextureId) {
    let mut set = textures();
    if let Some(i) = set.iter().position(|&old| old == id) {
        set.swap_remove(i);
    }
}
pub type Tone = fn(Color32, &Palette) -> Color32;
pub fn recolor(shape: &mut Shape, p: &Palette) {
    paint(shape, p, map_color)
}
// Monochrome toolbar textures carry UVs in [-3,-2]. Font quads use [-1,0].
// Both are decoded by the island renderer before sampling their original atlas.
fn toolbar_ink(mesh: &egui::epaint::Mesh) -> bool {
    mesh.vertices.first().is_some_and(|v| v.uv.x <= -2.)
}
fn paint(shape: &mut Shape, palette: &Palette, tone: Tone) {
    let selected = *palette;
    let adjust = move |color: &mut Color32| {
        if *color != Color32::PLACEHOLDER {
            *color = tone(*color, &selected);
        }
    };
    match shape {
        Shape::Callback(_) => {}
        Shape::Mesh(mesh) if toolbar_ink(mesh) => {}
        Shape::Vec(group) => {
            for item in group {
                paint(item, palette, tone);
            }
        }
        Shape::Mesh(mesh)
            if mesh.texture_id != egui::TextureId::default()
                && !textures().contains(&mesh.texture_id) => {}
        Shape::Rect(boxed)
            if boxed
                .brush
                .as_ref()
                .is_some_and(|b| !textures().contains(&b.fill_texture_id)) =>
        {
            adjust(&mut boxed.stroke.color)
        }
        other => adjust_colors(other, adjust),
    }
}
fn swatch(shape: &Shape) -> Option<egui::Rect> {
    let (color, bounds) = match shape {
        Shape::Rect(s) if s.brush.is_none() => (s.fill, s.rect),
        Shape::Circle(s) => (
            s.fill,
            egui::Rect::from_center_size(s.center, egui::Vec2::splat(2. * s.radius)),
        ),
        Shape::Mesh(s) if s.texture_id == egui::TextureId::default() => {
            (s.vertices.first()?.color, s.calc_bounds())
        }
        Shape::Path(s) if s.closed => (s.fill, shape.visual_bounding_rect()),
        _ => return None,
    };
    if color.a() < 180 || !bounds.is_positive() {
        return None;
    }
    let (lo, hi) = colors::range(colors::raw(color));
    (hi - lo > 0.3 && hi > 0.45).then_some(bounds)
}
fn foreground(shape: &Shape) -> Option<Color32> {
    match shape {
        Shape::Rect(s) => Some(s.fill),
        Shape::Circle(s) => Some(if s.fill.a() == 0 {
            s.stroke.color
        } else {
            s.fill
        }),
        Shape::Path(s) if s.fill.a() != 0 => Some(s.fill),
        Shape::Path(s) => match s.stroke.color {
            ColorMode::Solid(c) => Some(c),
            _ => None,
        },
        Shape::LineSegment { stroke, .. } => Some(stroke.color),
        Shape::Mesh(s) if s.texture_id == egui::TextureId::default() => {
            s.vertices.first().map(|v| v.color)
        }
        Shape::Text(s) => Some(
            s.galley
                .rows
                .iter()
                .find_map(|r| r.visuals.mesh.vertices.first().map(|v| v.color))
                .unwrap_or(s.fallback_color),
        ),
        _ => None,
    }
}
fn near_white(shape: &Shape) -> bool {
    let Some(c) = foreground(shape).filter(|c| c.a() >= 90) else {
        return false;
    };
    let rgb = colors::raw(c);
    let (lo, hi) = colors::range(rgb);
    hi - lo < 0.12 && colors::luma(rgb) > 0.8
}
#[derive(Clone)]
struct Span {
    layer: egui::LayerId,
    first: usize,
    end: usize,
    tone: Tone,
}
#[derive(Clone, Default)]
struct Tones {
    pass: u64,
    items: Arc<Vec<Span>>,
}
impl Tones {
    fn lookup(&self, layer: egui::LayerId, index: usize) -> Option<Tone> {
        self.items
            .iter()
            .rev()
            .find(|s| s.layer == layer && (s.first..s.end).contains(&index))
            .map(|s| s.tone)
    }
}
fn pass_tones(ctx: &egui::Context) -> Option<Tones> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Tones>(egui::Id::new("dabai-illustration-tones")))
        .filter(|v| v.pass == pass)
}
pub fn tone_since(ctx: &egui::Context, layer: egui::LayerId, first: usize, tone: Tone) {
    let end = shape_count(ctx, layer);
    if end <= first {
        return;
    }
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let pass_data =
            d.get_temp_mut_or_default::<Tones>(egui::Id::new("dabai-illustration-tones"));
        let spans = Arc::make_mut(&mut pass_data.items);
        if pass_data.pass != pass {
            spans.clear();
            pass_data.pass = pass;
        }
        spans.push(Span {
            layer,
            first,
            end,
            tone,
        });
    });
}
thread_local! {static SWATCHES:RefCell<Vec<egui::Rect>>=const{RefCell::new(Vec::new())};}
pub fn recolor_layer(
    ctx: &egui::Context,
    layer: egui::LayerId,
    ranges: &[(usize, usize)],
    palette: &Palette,
) {
    let span = pass_tones(ctx);
    let (light, first, last) = (
        colors::light(palette),
        ranges.iter().map(|r| r.0).min().unwrap_or(0),
        ranges.iter().map(|r| r.1).max().unwrap_or(0),
    );
    if first >= last {
        return;
    }
    // Walk in paint order so a white glyph sees only the swatches that actually precede it.
    SWATCHES.with_borrow_mut(|swatches| {
        swatches.clear();
        ctx.graphics_mut(|layers| {
            let list = layers.entry(layer);
            for i in first..last.min(list.next_idx().0) {
                if !ranges.iter().any(|&(a, b)| (a..b).contains(&i)) {
                    continue;
                }
                list.mutate_shape(egui::layers::ShapeIdx(i), |entry| {
                    let shape = &mut entry.shape;
                    let covers = if light { swatch(shape) } else { None };
                    if let Some(custom) = span.as_ref().and_then(|t| t.lookup(layer, i)) {
                        paint(shape, palette, custom);
                    } else {
                        let preserve = !swatches.is_empty() && near_white(shape) && {
                            let at = shape.visual_bounding_rect().center();
                            swatches.iter().any(|r| r.contains(at))
                        };
                        if !preserve {
                            recolor(shape, palette);
                        }
                    }
                    if let Some(r) = covers {
                        swatches.push(r);
                    }
                });
            }
        });
        swatches.clear();
        if swatches.capacity() > 256 {
            swatches.shrink_to(64);
        }
    });
}
pub fn shape_count(ctx: &egui::Context, layer: egui::LayerId) -> usize {
    ctx.graphics_mut(|g| g.entry(layer).next_idx().0)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutrals_swap_lightness_and_keep_alpha() {
        assert_eq!(
            map_color(Color32::WHITE, &CREAM),
            Color32::from_rgb(46, 32, 22)
        );
        assert_eq!(
            map_color(Color32::BLACK, &CREAM),
            Color32::from_rgb(255, 243, 228)
        );
        let faint = map_color(Color32::from_white_alpha(40), &CREAM);
        assert_eq!(faint.a(), 40, "半透明高光保留透明度");
        assert!(faint.r() <= 8, "半透明的白仍按白处理：{faint:?}");
        let gray = map_color(Color32::from_rgb(142, 142, 153), &CREAM).to_srgba_unmultiplied();
        assert!(gray[0] > 46 && gray[0] < 255, "灰阶落在纸色与墨色之间");
        assert_eq!(
            map_color(Color32::TRANSPARENT, &CREAM),
            Color32::TRANSPARENT
        );
        // 毛玻璃浅色：深色卡片带上通透感，文字仍不透明
        assert!(map_color(Color32::from_rgb(22, 22, 24), &GLASS_LIGHT).a() < 230);
        assert_eq!(map_color(Color32::WHITE, &GLASS_LIGHT).a(), 255);
    }

    #[test]
    fn blue_accents_take_the_skin_color_and_other_hues_darken() {
        let blue = map_color(Color32::from_rgb(62, 172, 248), &CREAM);
        assert_eq!(
            blue,
            Color32::from_rgb(240, 138, 36),
            "强调蓝换成奶油皮肤的橙色"
        );
        let deep = map_color(Color32::from_rgb(15, 38, 64), &CREAM).to_srgba_unmultiplied();
        assert!(deep[0] > 200, "深蓝底色变成浅橙底：{deep:?}");
        let brand = map_color(Color32::from_rgb(40, 126, 255), &CREAM).to_srgba_unmultiplied();
        assert!(
            brand[2] > brand[0],
            "用户选的品牌蓝不能被换成橙色：{brand:?}"
        );
        let red = map_color(Color32::from_rgb(242, 48, 70), &CREAM).to_srgba_unmultiplied();
        assert!(red[0] > red[1] && red[0] > 150, "红色保留色相：{red:?}");
        let f = |c: [u8; 4]| {
            [
                c[0] as f32 / 255.0,
                c[1] as f32 / 255.0,
                c[2] as f32 / 255.0,
            ]
        };
        let paper = [255.0 / 255.0, 243.0 / 255.0, 228.0 / 255.0];
        for bright in [
            Color32::from_rgb(253, 104, 92),
            Color32::from_rgb(255, 196, 61),
            Color32::from_rgb(118, 196, 151),
            Color32::from_rgb(48, 209, 88),
        ] {
            let m = map_color(bright, &CREAM).to_srgba_unmultiplied();
            assert!(
                crate::glass::contrast(f(m), paper) >= 2.95,
                "浅亮彩色在浅底上要加深到可读：{bright:?} -> {m:?}"
            );
        }
        let save = map_color(Color32::from_rgb(82, 162, 255), &CREAM);
        assert_eq!(
            save,
            Color32::from_rgb(240, 138, 36),
            "界面按钮蓝跟随奶油主题色"
        );
        let faded_red = map_color(Color32::from_rgb(253, 104, 92).gamma_multiply(0.6), &CREAM)
            .to_srgba_unmultiplied();
        let fr = [
            faded_red[0] as f32 / 255.0,
            faded_red[1] as f32 / 255.0,
            faded_red[2] as f32 / 255.0,
        ];
        let seen = [
            paper[0] + (fr[0] - paper[0]) * faded_red[3] as f32 / 255.0,
            paper[1] + (fr[1] - paper[1]) * faded_red[3] as f32 / 255.0,
            paper[2] + (fr[2] - paper[2]) * faded_red[3] as f32 / 255.0,
        ];
        assert!(
            crate::glass::contrast(seen, paper) >= 2.9,
            "半透明的彩色字也要可读：{faded_red:?}"
        );
        // 深色彩色底块（选中态）变成浅色淡彩，墨色文字压在上面清晰可读
        let chip = map_color(Color32::from_rgb(30, 58, 110), &GLASS_LIGHT).to_srgba_unmultiplied();
        assert!(
            chip[0] > 180 && chip[2] > chip[0],
            "深色选中底块变为浅淡蓝：{chip:?}"
        );
        let ink = [22.0 / 255.0, 22.0 / 255.0, 26.0 / 255.0];
        assert!(crate::glass::contrast(f(chip), ink) >= 7.0);
    }

    #[test]
    fn dark_glass_brightens_gray_text_and_keeps_white_and_accents() {
        assert_eq!(map_color(Color32::WHITE, &GLASS_DARK), Color32::WHITE);
        let gray = map_color(Color32::from_rgb(142, 142, 153), &GLASS_DARK).to_srgba_unmultiplied();
        assert!(gray[0] > 165, "灰色文字提亮：{gray:?}");
        assert_eq!(
            map_color(Color32::from_rgb(62, 172, 248), &GLASS_DARK),
            Color32::from_rgb(62, 172, 248),
            "强调色不变"
        );
        assert!(
            map_color(Color32::from_rgb(22, 22, 24), &GLASS_DARK).a() < 160,
            "卡片底带通透感"
        );
    }

    #[test]
    fn fading_text_keeps_its_fade_after_recoloring() {
        // 切页时旧页面的文字按透明度淡出；换色后必须仍是半透明，不能和新页面叠在一起。
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            let mut faded = painter.clone();
            faded.multiply_opacity(0.25);
            faded.text(
                egui::Pos2::ZERO,
                egui::Align2::LEFT_TOP,
                "淡出",
                egui::FontId::proportional(14.0),
                Color32::WHITE,
            );
            recolor_layer(ctx, egui::LayerId::background(), &[(0, 1)], &CREAM);
            let shapes: Vec<_> = ctx.graphics_mut(|g| {
                g.entry(egui::LayerId::background())
                    .all_entries()
                    .cloned()
                    .collect()
            });
            let Shape::Text(t) = &shapes[0].shape else {
                panic!()
            };
            let color = t
                .galley
                .rows
                .iter()
                .flat_map(|r| r.visuals.mesh.vertices.iter())
                .next()
                .unwrap()
                .color;
            assert_eq!(color.a(), 64, "淡出透明度要保留：{color:?}");
            assert!(color.r() <= 13, "淡出的白字换成同样淡出的墨色：{color:?}");
            assert!(
                t.override_text_color.is_none(),
                "不能用统一颜色覆盖整段文字"
            );
        });
    }

    #[test]
    fn monochrome_icons_follow_the_text_color() {
        let id = egui::TextureId::User(4242);
        mark_monochrome(id);
        let mut shape = Shape::image(
            id,
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(10.0)),
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        recolor(&mut shape, &CREAM);
        let tint = match &shape {
            Shape::Rect(r) => r.fill,
            Shape::Mesh(m) => m.vertices[0].color,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            tint,
            Color32::from_rgb(46, 32, 22),
            "白色标识在浅底上变成墨色"
        );
    }

    #[test]
    fn white_marks_on_colored_buttons_stay_white() {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let layer = egui::LayerId::background();
            let painter = ctx.layer_painter(layer);
            painter.rect_filled(
                egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(60.0, 24.0)),
                12.0,
                Color32::from_rgb(82, 162, 255),
            );
            painter.text(
                egui::pos2(30.0, 12.0),
                egui::Align2::CENTER_CENTER,
                "保存",
                egui::FontId::proportional(12.0),
                Color32::WHITE,
            );
            painter.text(
                egui::pos2(120.0, 12.0),
                egui::Align2::CENTER_CENTER,
                "取消",
                egui::FontId::proportional(12.0),
                Color32::WHITE,
            );
            recolor_layer(ctx, layer, &[(0, 3)], &CREAM);
            let shapes: Vec<_> =
                ctx.graphics_mut(|g| g.entry(layer).all_entries().cloned().collect());
            let first = |s: &Shape| match s {
                Shape::Text(t) => {
                    t.galley
                        .rows
                        .iter()
                        .flat_map(|r| r.visuals.mesh.vertices.first())
                        .next()
                        .unwrap()
                        .color
                }
                _ => panic!(),
            };
            assert_eq!(
                first(&shapes[1].shape),
                Color32::WHITE,
                "彩色按钮上的白字保持白色"
            );
            assert_eq!(
                first(&shapes[2].shape),
                Color32::from_rgb(46, 32, 22),
                "普通白字换成墨色"
            );
            let Shape::Rect(r) = &shapes[0].shape else {
                panic!()
            };
            assert_eq!(
                r.fill,
                Color32::from_rgb(240, 138, 36),
                "按钮本身换成主题色"
            );
        });
    }

    #[test]
    fn textured_meshes_are_left_alone() {
        let mut image = egui::Mesh::with_texture(egui::TextureId::User(7));
        image.vertices.push(eframe::epaint::Vertex {
            pos: egui::Pos2::ZERO,
            uv: egui::Pos2::ZERO,
            color: Color32::WHITE,
        });
        let mut shape = Shape::mesh(image);
        recolor(&mut shape, &CREAM);
        let Shape::Mesh(mesh) = shape else {
            unreachable!()
        };
        assert_eq!(mesh.vertices[0].color, Color32::WHITE);
    }
}
