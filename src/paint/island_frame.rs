//! Geometry shared by the 419-point card, independent of DPI and page offsets.
use super::{alpha, Card, H};
use crate::theme::{self, W};
use eframe::egui::{self, Color32};
// Body panels and the title row have different insets. The editor stores
// integer coordinates, so keep the default grid integral until drawing.
pub(crate) const PANEL_INSET: u16 = 17;
pub(crate) const PANEL_GAP: u16 = 6;
pub(crate) const PANEL_END: u16 = crate::app::PW as u16 - PANEL_INSET;
pub(crate) const PANEL_RADIUS: f32 = 12.;
pub(crate) const ACTION_RADIUS: f32 = 10.;

pub(crate) fn panel_column(index: usize, columns: usize) -> (f32, f32) {
    debug_assert!(index < columns);
    let step = (PANEL_END - PANEL_INSET + PANEL_GAP) as f32 / columns as f32;
    let edge = |i: usize| PANEL_INSET as f32 + i as f32 * step;
    let start = edge(index);
    (start, edge(index + 1) - PANEL_GAP as f32 - start)
}

pub(crate) const MID: f32 = crate::app::PW / 2.;
pub(crate) const AXIS: f32 = 19.;
pub(crate) const LEAD: f32 = 25.;
pub(crate) const CAP: f32 = 46.;
pub(crate) const END: f32 = crate::app::PW - LEAD;
pub(crate) const PIN: f32 = END - 12.;

pub(crate) const AUX: f32 = END - CAP * 0.5;
pub(crate) const BEFORE_PIN: f32 = END - 34. - CAP * 0.5;
pub(crate) const ACTION_FONT: f32 = 10.5;
pub(crate) const TITLE_FONT: f32 = 14.;

/// Layout the visible ink as a single group. Both bounds and gap are in
/// painter coordinates, independent of the font's line height and bearings.
pub(crate) fn stacked_ink(
    at: egui::Pos2, main: egui::Vec2, detail: egui::Vec2, gap: f32, align: egui::Align,
) -> [egui::Rect; 2] {
    let top = at.y - (main.y + gap + detail.y) * 0.5;
    let row = |y: f32, size: egui::Vec2| {
        let x = at.x - align.to_factor() * size.x;
        egui::Rect::from_min_size(egui::pos2(x, y), size)
    };
    [row(top, main), row(top + main.y + gap, detail)]
}

impl Card<'_> {
    pub(crate) fn control_label(&self, x: f32, y: f32, name: &str, caption: &str) {
        let title = self.galley(name, 11., W::Semibold, theme::WHITE);
        let detail = self.galley(caption, 10., W::Regular, theme::GRAY);
        let group = stacked_ink(self.pos(x, y), title.mesh_bounds.size(),
            detail.mesh_bounds.size(), 5. * self.s, egui::Align::Min);
        self.paint_readout(group[0].min - title.mesh_bounds.min.to_vec2(), title, theme::WHITE);
        self.paint_readout(group[1].min - detail.mesh_bounds.min.to_vec2(), detail, theme::GRAY);
    }

    pub(crate) fn card_heading(&self, title: &str) {
        let size = TITLE_FONT;
        let label = self.fit(title, size, W::Semibold, 132.);
        self.centered_text(
            MID,
            AXIS,
            &label,
            size,
            W::Semibold,
            theme::WHITE,
            H::Center,
        );
    }

    // Disabled actions retain their geometry and visual weight without a live hit area.
    pub(crate) fn card_action(
        &self,
        x: f32,
        width: f32,
        key: impl std::hash::Hash,
        label: &str,
        enabled: bool,
        confirm: bool,
    ) -> bool {
        self.card_action_response(x, width, key, label, enabled, confirm)
            .clicked()
            && enabled
    }

    pub(crate) fn card_action_response(
        &self,
        x: f32,
        width: f32,
        key: impl std::hash::Hash,
        label: &str,
        enabled: bool,
        confirm: bool,
    ) -> egui::Response {
        let c = if enabled { self.clone() } else { self.ghost() };
        let (r, b) = super::capsule(
            &c,
            x,
            AXIS - 10.,
            width,
            20.,
            key,
            if confirm {
                Color32::from_rgb(141, 44, 58)
            } else {
                Color32::TRANSPARENT
            },
            if confirm {
                Color32::from_rgb(174, 54, 69)
            } else {
                Color32::from_white_alpha(22)
            },
        );
        let size = ACTION_FONT
            * ((width - 8.) / b.text_w(label, ACTION_FONT, W::Semibold).max(1.)).min(1.);
        b.centered_text(
            x + width / 2.,
            AXIS,
            label,
            size,
            W::Semibold,
            if !enabled {
                theme::DIM
            } else if confirm || r.hovered() || r.has_focus() {
                theme::WHITE
            } else {
                alpha(theme::WHITE, 0.82)
            },
            H::Center,
        );
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
        if enabled {
            r.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            r
        }
    }

    pub(crate) fn capacity_ring(&self, x: f32, y: f32, r: f32, width: f32, t: f32, ink: Color32) {
        use std::f32::consts::{FRAC_PI_2, TAU};
        let v = t.clamp(0., 1.);
        self.ring_centered(x, y, r, width, alpha(ink, 0.21));
        if v >= 0.9999 {
            self.ring_centered(x, y, r, width, ink);
        } else if v > 0. {
            let start = -FRAC_PI_2;
            let end = start + TAU * v;
            self.arc(x, y, r, start, end, width, ink);
            for a in [start, end] {
                self.circle(x + a.cos() * r, y + a.sin() * r, width / 2., ink);
            }
        }
    }
}

#[test]
fn card_heading_centers_on_fixed_axis() {
    let ctx = egui::Context::default();
    theme::load_fonts(&ctx);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(crate::app::PW, 48.));
    for ppp in [1., 1.25, 1.5, 2.] {
        for label in ["中转站", "剪贴板", "AI 额度", "系统控制", "Weather"] {
            let mut raw = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            raw.viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(ppp);
            let out = ctx.run(raw, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        Card::new(ui, egui::Pos2::ZERO, screen).card_heading(label);
                    });
            });
            let mid = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos + t.galley.mesh_bounds.center().to_vec2())
                    }
                    _ => None,
                })
                .unwrap();
            assert!(
                (mid.x - MID).abs() * ppp <= 1.01 && (mid.y - AXIS).abs() * ppp <= 1.01,
                "{label} {mid:?} {ppp}x"
            );
        }
    }
}

#[test]
fn stacked_ink_centers_the_visible_pair_at_each_scale() {
    for scale in [1_f32, 1.25, 1.5, 2.] {
        let center = egui::pos2(60.5, 19.) * scale;
        for align in [egui::Align::Min, egui::Align::Center] {
            let [a, b] = stacked_ink(
                center, egui::vec2(24., 12.) * scale, egui::vec2(59., 9.) * scale,
                4. * scale, align,
            );
            assert!((a.union(b).center().y - center.y).abs() < 0.001);
            assert!((b.top() - a.bottom() - 4. * scale).abs() < 0.001);
            for r in [a, b] {
                let x = if align == egui::Align::Min { r.left() } else { r.center().x };
                assert!((x - center.x).abs() < 0.001);
            }
        }
    }
}
