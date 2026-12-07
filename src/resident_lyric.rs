//! The album cover, lyric viewport and playback bars keep their places between lines.
use crate::{paint::Card, rtl_text, theme::{self, W}};
use eframe::egui::{self, Color32, Pos2};
use std::sync::Arc;

pub(crate) const TEXT_WIDTH: f32 = 144.0;
const GAP: f32 = 24.0;
const START_HOLD: f32 = 0.75;
const END_HOLD: f32 = 0.6;

pub(crate) struct Line {
    galley: Arc<egui::Galley>,
    rtl: bool,
    elapsed: f32,
    duration: Option<f32>,
}

impl Line {
    pub fn layout(ctx: &egui::Context, text: &str, ink: Color32, elapsed: f32, duration: Option<f32>) -> Self {
        let mut job = egui::text::LayoutJob::simple(
            rtl_text::display(text).into_owned(), theme::font(11.0, W::Semibold), ink, f32::INFINITY,
        );
        job.break_on_newline = false;
        Self { galley: ctx.fonts(|fonts| fonts.layout_job(job)), rtl: rtl_text::starts_rtl(text), elapsed, duration }
    }

    pub fn paint(&self, card: &Card, left: f32, right: f32, height: f32, animate: bool) {
        let width = right - left;
        if width <= 0.0 { return; }
        let text = card.clipped(left, 0.0, width, height);
        let full = self.galley.size().x;
        if full <= 0.0 { return; }
        let y = height * 0.5 - self.galley.mesh_bounds.center().y;
        let origin = if full <= width {
            (width * 0.5 - self.galley.mesh_bounds.center().x).clamp(0.0, width - full)
        } else if self.rtl {
            width - full
        } else {
            0.0
        };
        let offset = travel(full, width, self.elapsed, self.duration, animate);
        for start in [-offset, full + GAP - offset] {
            let x = origin + if self.rtl { -start } else { start };
            if x + full > 0.0 && x < width {
                let pos = text.pos(left + x, y);
                if (text.s - 1.0).abs() < 0.001 {
                    text.painter.galley(pos, self.galley.clone(), theme::WHITE);
                } else {
                    let mut shape = egui::Shape::galley(Pos2::ZERO, self.galley.clone(), theme::WHITE);
                    shape.transform(egui::emath::TSTransform::new(pos.to_vec2(), text.s));
                    text.painter.add(shape);
                }
            }
            if full <= width || !animate { break; }
        }
    }
}

fn travel(full: f32, width: f32, elapsed: f32, duration: Option<f32>, animate: bool) -> f32 {
    let overflow = full - width;
    if overflow <= 0.0 { return 0.0; }
    if !animate {
        // With Windows animation effects off, show successive still excerpts.
        // An overlap wider than a character keeps words at the crop readable.
        let step = (width - 16.0).max(1.0);
        let pages = (overflow / step).ceil() + 1.0;
        let dwell = duration.map_or(3.0, |secs| (secs / pages).clamp(1.0, 3.0));
        return ((elapsed.max(0.0) / dwell).floor() % pages * step).min(overflow);
    }
    // Give ordinary timed lines time to reach the last word before the next cue.
    let speed = duration.map_or(32.0, |secs| {
        (overflow / (secs - START_HOLD - END_HOLD).max(0.5)).clamp(32.0, 64.0)
    });
    let stride = full + GAP;
    let cycle = START_HOLD + stride / speed + END_HOLD;
    let moving = (elapsed.max(0.0) % cycle - START_HOLD).max(0.0) * speed;
    if moving < overflow { moving } else { (moving - END_HOLD * speed).max(overflow) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marquee_holds_both_ends_and_rejoins_the_next_copy() {
        let (full, width) = (280.0, 144.0);
        let at = |t| travel(full, width, t, None, true);
        assert_eq!(at(0.5), 0.0);
        assert!((at(2.0) - 40.0).abs() < 0.01);
        assert_eq!(at(5.2), full - width);
        let cycle = START_HOLD + (full + GAP) / 32.0 + END_HOLD;
        assert!((full + GAP - at(cycle - 0.01)).abs() < 0.4);
        assert_eq!(at(cycle), 0.0);
        assert_eq!(travel(70.0, width, 2.0, None, true), 0.0);
        assert_eq!(travel(full, width, 2.0, None, false), 0.0);
        assert_eq!(travel(full, width, 3.0, None, false), 128.0);
        assert_eq!(travel(full, width, 5.9, None, false), 128.0);
        assert_eq!(travel(full, width, 6.0, None, false), full - width);
        assert!(!rtl_text::starts_rtl("Love سلام"));
        assert!(rtl_text::starts_rtl("12 — سلام"));
    }
}
