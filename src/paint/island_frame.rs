//! Geometry shared by the 419-point card, independent of DPI and page offsets.
use super::{alpha, Card, H};
use crate::theme::{self, W};
use eframe::egui::{self, Color32};
pub(crate) const MID: f32 = crate::app::PW / 2.;
pub(crate) const AXIS: f32 = 19.;
pub(crate) const LEAD: f32 = 25.;
pub(crate) const CAP: f32 = 46.;
pub(crate) const PIN: f32 = crate::app::PW - 36.;
pub(crate) const WAVE: f32 = PIN - 33.;
pub(crate) const AUX: f32 = WAVE - 36.;

impl Card<'_> {
    pub(crate) fn card_heading(&self, title: &str) {
        let size = 14.;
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
                theme::BTN
            },
            if confirm {
                Color32::from_rgb(174, 54, 69)
            } else {
                theme::BTN_HOVER
            },
        );
        let size = 10.5 * ((width - 9.) / b.text_w(label, 10.5, W::Semibold).max(1.)).min(1.);
        b.centered_text(
            x + width / 2.,
            AXIS,
            label,
            size,
            W::Semibold,
            if enabled { theme::WHITE } else { theme::DIM },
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
