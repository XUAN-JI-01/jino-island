//! Brand artwork and user-selected account colors use separate rendering roles.
use super::{egui, Accent, Account, Card, Color32, Config, Provider, RelayIcon};
use crate::model::Skin;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

fn swatch(choice: Accent, provider: Provider) -> Color32 {
    let rgb = match choice {
        Accent::Violet => 0x8e43ff,
        Accent::Orange => 0xff741a,
        Accent::Blue => 0x287eff,
        Accent::Cyan => 0x00d5f2,
        Accent::Pink => 0xff2b84,
        Accent::Gold => 0xffbe00,
        Accent::Green => 0x34dd91,
        Accent::Brand => match provider {
            Provider::Codex => 0x69a7f5,
            Provider::WorkBuddy => 0x2ec18f,
            Provider::Jimeng => 0x3ec3cd,
            Provider::DeepSeek => 0x4d6bfe,
            Provider::Claude => 0xff741a,
            Provider::OpenCodeGo | Provider::Kiro => 0x8e43ff,
            Provider::Glm | Provider::Kimi | Provider::ZCode | Provider::Doubao => 0x287eff,
            Provider::GrokBot => 0x34dd91,
            Provider::MiniMax => 0xff2b84,
            _ => 0x00d5f2,
        },
    };
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}
pub(crate) fn accent_colors(config: &Config, row: &Account) -> [Color32; 2] {
    let shade = swatch(
        config.colors.get(&row.id).copied().unwrap_or_default(),
        row.provider,
    );
    [shade, crate::paint::mix(shade, Color32::WHITE, 0.16)]
}
pub(super) fn color_picker(ui: &mut egui::Ui, provider: Provider, selected: &mut Accent) {
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::tr!("颜色", "Color"));
        if ui
            .selectable_label(*selected == Accent::Brand, crate::tr!("默认", "Default"))
            .on_hover_text(Accent::Brand.label())
            .clicked()
        {
            *selected = Accent::Brand;
        }
        for value in Accent::ALL.into_iter().filter(|v| *v != Accent::Brand) {
            let (bounds, r) = ui.allocate_exact_size(egui::vec2(22., 26.), egui::Sense::click());
            r.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::RadioButton,
                    true,
                    *selected == value,
                    value.label(),
                )
            });
            let active = r.has_focus() || *selected == value;
            ui.painter()
                .circle_filled(bounds.center(), 7., swatch(value, provider));
            if active {
                ui.painter().circle_stroke(
                    bounds.center(),
                    9.5,
                    egui::Stroke::new(1.5, ui.visuals().text_color()),
                );
            }
            if r.on_hover_text(value.label()).clicked() {
                *selected = value;
            }
        }
        ui.weak(selected.label());
    });
}
pub(super) fn keeps_brand_color(p: Provider) -> bool {
    matches!(
        p,
        Provider::Doubao
            | Provider::Jimeng
            | Provider::WorkBuddy
            | Provider::ZCode
            | Provider::MiniMax
            | Provider::Kiro
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mark {
    Provider(Provider),
    Relay(RelayIcon),
    Whale(Skin),
}
struct ImageSlot {
    mark: Mark,
    pixels: u32,
    seen: Instant,
    texture: egui::TextureHandle,
}
#[derive(Clone, Default)]
struct Images(VecDeque<std::sync::Arc<ImageSlot>>);
const CAPACITY: usize = 32;

impl Images {
    fn existing(&mut self, mark: Mark, pixels: u32, now: Instant) -> Option<egui::TextureHandle> {
        while self.0.len() > CAPACITY
            && self
                .0
                .front()
                .is_some_and(|s| now.saturating_duration_since(s.seen) > Duration::from_millis(750))
        {
            if let Some(old) = self.0.pop_front() {
                crate::skin_paint::mark_colored(old.texture.id());
            }
        }
        let i = self
            .0
            .iter()
            .position(|s| s.mark == mark && s.pixels == pixels)?;
        // Only one cache owns each slot under normal use. Update in place; no image copies.
        let mut slot = self.0.remove(i)?;
        let result = slot.texture.clone();
        if let Some(slot) = std::sync::Arc::get_mut(&mut slot) {
            slot.seen = now;
        }
        self.0.push_back(slot);
        Some(result)
    }
}
macro_rules! art {
    ($file:literal) => {
        include_bytes!(concat!("../../assets/ai-icons/", $file))
    };
}
fn svg(provider: Provider) -> &'static [u8] {
    use Provider::*;
    match provider {
        Codex => art!("codex.svg"),
        Claude => art!("claude.svg"),
        Kimi => art!("kimi.svg"),
        GrokBot => art!("grokbot.svg"),
        Gemini => art!("gemini.svg"),
        ZCode => art!("zcode.svg"),
        WorkBuddy => art!("workbuddy.svg"),
        DeepSeek => art!("deepseek.svg"),
        OpenCodeGo => art!("opencode.svg"),
        MiniMax => art!("minimax.svg"),
        Glm => art!("glm.svg"),
        Kiro => art!("kiro.svg"),
        Antigravity => art!("antigravity.svg"),
        _ => art!("api-key.svg"),
    }
}
fn relay_svg(kind: RelayIcon) -> &'static [u8] {
    match kind {
        RelayIcon::Plane => art!("relay-plane.svg"),
        RelayIcon::Layers => art!("relay-layers.svg"),
        RelayIcon::Link => art!("relay-link.svg"),
        RelayIcon::Bolt => art!("relay-bolt.svg"),
        RelayIcon::Box => art!("relay-box.svg"),
        RelayIcon::Arrows => art!("relay-arrows.svg"),
        RelayIcon::Key => art!("api-key.svg"),
    }
}
pub(super) fn deepseek_badge_svg(skin: Skin) -> String {
    let (base, edge) = match skin {
        Skin::GlassLight => ("#f5f7ff", "#dfe5fa"),
        Skin::Cream => ("#e9edff", "#dce2fc"),
        Skin::Classic => ("#e9edff", "#cfd7ff"),
        _ => ("#dce4fa", "#b8c9ec"),
    };
    let original = std::str::from_utf8(art!("deepseek.svg")).expect("compiled SVG");
    let outline = original
        .split_once('>')
        .and_then(|(_, s)| s.rsplit_once("</svg>"))
        .map(|(s, _)| s)
        .unwrap_or("");
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><circle cx="50" cy="50" r="48" fill="{base}" stroke="{edge}" stroke-width="3"/><g fill="#4d6bfe" fill-rule="evenodd" transform="translate(12.5,12.5) scale(3.125)">{outline}</g></svg>"##
    )
}
fn raster(mark: Mark, pixels: u32) -> Option<egui::ColorImage> {
    let svg_image = |bytes: &[u8]| {
        egui_extras::image::load_svg_bytes_with_size(
            bytes,
            Some(egui::load::SizeHint::Size(pixels, pixels)),
        )
        .ok()
    };
    let provider = match mark {
        Mark::Whale(skin) => return svg_image(deepseek_badge_svg(skin).as_bytes()),
        Mark::Relay(kind) => return svg_image(relay_svg(kind)),
        Mark::Provider(Provider::Doubao) => {
            let rgb = image::load_from_memory(art!("doubao.png"))
                .ok()?
                .resize_exact(pixels, pixels, image::imageops::Lanczos3)
                .to_rgba8();
            return Some(egui::ColorImage::from_rgba_unmultiplied(
                [pixels as usize; 2],
                rgb.as_raw(),
            ));
        }
        Mark::Provider(p) => p,
    };
    let mut image = svg_image(svg(provider))?;
    if !keeps_brand_color(provider) {
        let blue = provider == Provider::DeepSeek;
        for texel in &mut image.pixels {
            let coverage = texel.a();
            *texel = if blue {
                Color32::from_rgba_unmultiplied(77, 107, 254, coverage)
            } else {
                Color32::from_white_alpha(coverage)
            };
        }
    }
    Some(image)
}
fn texture(ctx: &egui::Context, mark: Mark, pixels: u32) -> Option<egui::TextureHandle> {
    if matches!(mark,Mark::Provider(Provider::Jimeng)){return super::jimeng_texture(ctx);}
    let id = egui::Id::new("usage-identities-v31");
    let now = Instant::now();
    let pixels = pixels.clamp(1, 1024);
    if let Some(hit) = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Images>(id)
            .existing(mark, pixels, now)
    }) {
        return Some(hit);
    }
    let handle = ctx.load_texture(
        format!("usage-{mark:?}-{pixels}"),
        raster(mark, pixels)?,
        egui::TextureOptions::LINEAR,
    );
    let tintable =
        matches!(mark,Mark::Provider(p) if !keeps_brand_color(p) && (!p.balance()||p.relay()));
    if tintable {
        crate::skin_paint::mark_monochrome(handle.id());
    } else {
        crate::skin_paint::mark_colored(handle.id());
    }
    let slot = ImageSlot {
        mark,
        pixels,
        seen: now,
        texture: handle.clone(),
    };
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Images>(id)
            .0
            .push_back(std::sync::Arc::new(slot))
    });
    Some(handle)
}
pub(super) fn logo_texture(
    ctx: &egui::Context,
    provider: Provider,
    pixels: u32,
) -> Option<egui::TextureHandle> {
    texture(ctx, Mark::Provider(provider), pixels)
}
pub(crate) fn relay_logo_texture(
    ctx: &egui::Context,
    provider: Provider,
    symbol: RelayIcon,
    pixels: u32,
) -> Option<egui::TextureHandle> {
    if symbol == RelayIcon::Key {
        return logo_texture(ctx, provider, pixels);
    }
    texture(ctx, Mark::Relay(symbol), pixels)
}
fn paint(card: &Card, mark: Mark, x: f32, y: f32, size: f32) {
    let ctx = card.ui.ctx();
    let scale = ctx.pixels_per_point();
    let side = size * card.s;
    let rect = super::resident_logo_rect(card.pos(x, y), side, scale);
    let pixels = (side * scale).round().max(1.) as u32;
    if let Some(asset) = texture(ctx, mark, pixels) {
        card.painter.image(
            asset.id(),
            rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );
    }
}
pub(super) fn logo(card: &Card, p: Provider, x: f32, y: f32, size: f32) {
    paint(card, Mark::Provider(p), x, y, size)
}
pub(super) fn deepseek_badge(card: &Card, skin: Skin, x: f32, y: f32, size: f32) {
    paint(card, Mark::Whale(skin), x, y, size)
}
pub(super) fn account_logo(card: &Card, p: Provider, symbol: RelayIcon, x: f32, y: f32, size: f32) {
    let mark = match symbol {
        RelayIcon::Key => Mark::Provider(p),
        other => Mark::Relay(other),
    };
    paint(card, mark, x, y, size)
}
