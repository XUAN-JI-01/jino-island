use super::Card;
use eframe::egui::{self, Color32, Galley, Id, Pos2, Rect};
use std::{hash::Hash, sync::Arc, time::Duration};

pub(crate) fn progress(elapsed: f64) -> f32 {
    crate::anim::ease_out_cubic((elapsed / 0.24).clamp(0., 1.) as f32)
}

#[derive(Clone, Default)]
struct Digits {
    current: Arc<str>,
    previous: Option<Arc<str>>,
    changed: f64,
    seen: f64,
}

impl Digits {
    fn sample(&mut self, text: &str, time: f64, motion: bool) -> Option<(Arc<str>, f32)> {
        if !text.bytes().any(|ch| ch.is_ascii_digit()) {
            if !self.current.is_empty() { *self = Self::default(); }
            return None;
        }
        let continuous = time >= self.seen && time - self.seen <= 1.8;
        if &*self.current != text {
            let old = std::mem::replace(&mut self.current, Arc::from(text));
            self.previous = (!old.is_empty()).then_some(old);
            self.changed = time;
        }
        self.seen = time;
        let t = progress(time - self.changed);
        if !motion || !continuous || t >= 1.0 { self.previous = None; }
        self.previous.as_ref().map(|old| (old.clone(), t))
    }
}

// Index the units, tens, tenths, etc. within each numeric field. This keeps
// punctuation still through 9.9 → 10.0 and handles each part of a clock independently.
fn digit_places(text: &str) -> Vec<(usize, i32, char)> {
    let mut result = Vec::with_capacity(text.len());
    for (field, part) in text.split(':').enumerate() {
        let mut place = part.split('.').next().unwrap_or("").bytes().filter(u8::is_ascii_digit).count() as i32;
        for ch in part.chars().filter(char::is_ascii_digit) {
            place -= 1;
            result.push((field, place, ch));
        }
    }
    result
}

impl Card<'_> {
    pub(crate) fn rolling(&self, key: impl Hash) -> Self {
        let base = self.readout.unwrap_or_else(|| self.ui.id().with(("resident-readout", self.ui.ctx().viewport_id())));
        Self { readout: Some(base.with(key)), ..self.clone() }
    }

    pub(super) fn paint_readout(&self, origin: Pos2, galley: Arc<Galley>, ink: Color32) {
        let Some(key) = self.readout else { self.painter.galley(origin, galley, ink); return };
        let ctx = self.ui.ctx();
        let now = ctx.input(|i| i.time);
        let motion = ctx.style().animation_time > 0. && crate::bar_layout::animations_enabled();
        let transition = ctx.data_mut(|data| data.get_temp_mut_or_default::<Digits>(key).sample(galley.text(), now, motion));
        let Some((previous, t)) = transition else { self.painter.galley(origin, galley, ink); return };
        self.paint_digit_frame(origin, &galley, ink, &previous, t);
        ctx.request_repaint_after(Duration::from_millis(16));
    }

    fn paint_digit_frame(&self, origin: Pos2, galley: &Galley, ink: Color32, previous: &str, t: f32) {
        let old = digit_places(previous);
        let new = digit_places(galley.text());
        let mut positions = new.iter();
        let Some(row) = galley.rows.first() else { return };
        for glyph in &row.glyphs {
            let prior = glyph.chr.is_ascii_digit().then(|| positions.next()).flatten()
                .and_then(|(field, place, _)| old.iter().find(|(f, p, _)| f == field && p == place).map(|v| v.2));
            let format = &galley.job.sections[glyph.section_index as usize].format;
            let baseline = origin + glyph.pos.to_vec2();
            let rolling = glyph.chr.is_ascii_digit() && prior != Some(glyph.chr);
            let bounds = self.painter.clip_rect();
            let upper = (origin.y + galley.mesh_bounds.top().min(row.rect.top())).max(bounds.top());
            let lower = (origin.y + galley.mesh_bounds.bottom().max(row.rect.bottom())).min(bounds.bottom());
            if lower <= upper { continue; }
            let height = lower - upper;
            let clip = Rect::from_min_max(egui::pos2(self.painter.clip_rect().left(), upper),
                                          egui::pos2(self.painter.clip_rect().right(), lower));
            let painter = self.painter.with_clip_rect(clip);
            let draw = |ch: char, dy: f32| {
                let mut buf = [0u8;4];
                let single = painter.layout_no_wrap(ch.encode_utf8(&mut buf).into(), format.font_id.clone(), ink);
                let Some(g) = single.rows.first().and_then(|r| r.glyphs.first()) else { return };
                let dx = (glyph.advance_width - g.advance_width) * 0.5 - g.pos.x;
                painter.galley(baseline + egui::vec2(dx, dy-g.pos.y), single, ink);
            };
            if rolling {
                if let Some(ch) = prior { draw(ch, -height*t); }
                draw(glyph.chr, height*(1.-t));
            } else {
                draw(glyph.chr, 0.);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resident_digit_places_survive_decimal_and_clock_carries() {
        assert_eq!(digit_places("¥10.2k"), [(0,1,'1'),(0,0,'0'),(0,-1,'2')]);
        assert_eq!(digit_places("9:59"), [(0,0,'9'),(1,1,'5'),(1,0,'9')]);
    }
    #[test]
    fn resident_numbers_only_roll_after_a_visible_value_changes() {
        let mut s = Digits::default();
        assert!(s.sample("9",1.,true).is_none());
        assert_eq!(s.sample("10",1.1,true).unwrap().0.as_ref(),"9");
        assert!(s.sample("10",1.4,true).is_none());
        assert!(s.sample("11",6.,true).is_none());
        assert!(s.sample("12",6.1,false).is_none());
        assert!(s.sample("—",6.2,true).is_none());
        assert!(s.sample("30",6.3,true).is_none());
    }

    #[test]
    fn changed_digit_moves_up_while_neighbours_and_unit_stay_still() {
        let ctx=egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let positions=|phase| {
            let out=ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx,|ui| {
                    let card=Card::new(ui,Pos2::ZERO,ui.clip_rect());
                    let run=card.galley("13%",12.,crate::theme::W::Semibold,Color32::WHITE);
                    card.paint_digit_frame(egui::pos2(40.,40.), &run, Color32::WHITE, "12%", phase);
                });
            });
            out.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(v)=>Some((v.galley.text().to_owned(),v.pos)),
                _=>None,
            }).collect::<std::collections::HashMap<_,_>>()
        };
        let a=positions(0.15);
        let b=positions(0.75);
        for ch in ["1","%"] {assert_eq!(a[ch],b[ch]);}
        for ch in ["2","3"] {assert_eq!(a[ch].x,b[ch].x);assert!(a[ch].y>b[ch].y);}
        assert!(b["3"].y>b["2"].y);
    }
}
