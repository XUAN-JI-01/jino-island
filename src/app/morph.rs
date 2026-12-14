use super::*;

/// A shape target is chosen once per input sample. The springs remain continuous
/// when a press becomes a drag, the pointer returns, or the active page resizes.
#[derive(Clone, Copy)]
enum Aim { Keep, Resident, Anticipate, Card }

impl App {
    fn hover_width(&self, resting: f32) -> f32 {
        if self.side() { return resting * SWELL.1; }
        let drawable = (self.horizontal_body_limit() - 2.).max(resting);
        (resting * SWELL.0).min(drawable)
    }

    pub(super) fn tune_morph(&mut self, opening: bool) {
        let soft_lens = bar::animations_enabled() && self.effective_skin() == model::Skin::Liquid;
        let axes = match (opening, soft_lens) {
            (false, false) if bar::animations_enabled() => [(540., 0.86),(580.,0.9)],
            (false, false) => [CLOSE; 2],
            (true, false) => [OPEN_W, OPEN_H],
            (false, true) => [(520., 0.79), (520., 0.80)],
            (true, true) => [(395., 0.64), (340., 0.67)],
        };
        for (spring, (rate, damping)) in [&mut self.w, &mut self.h].into_iter().zip(axes) {
            spring.tune(rate, damping);
        }
    }

    fn aim_for_hover(&mut self, requested: bool, time: f64, wait: f64, click: bool) -> Aim {
        if self.position_drag.is_some() {
            (self.open, self.hover_lock, self.music_volume_open) = (false, true, false);
            (self.hover_since, self.leave_since, self.forced_open_until) = (None, None, 0.);
            return Aim::Resident;
        }
        if requested {
            self.leave_since = None;
            let began = *self.hover_since.get_or_insert(time);
            if self.open { return Aim::Keep; }
            if !(self.drag_hot || click || time - began >= wait) {
                return if matches!(self.strip_wake, Some(StripWake::Resident)) { Aim::Resident } else { Aim::Anticipate };
            }
            if self.drag_hot {
                self.w.vel = self.w.vel.max(600.);
                self.h.vel = self.h.vel.max(260.);
            } else {
                self.open_context_page();
                self.desk.feedback.clear();
                self.desk.overflow = false;
            }
            self.open = true;
            return Aim::Card;
        }
        self.hover_since = None;
        if self.open {
            let departure = *self.leave_since.get_or_insert(time);
            if time - departure < LEAVE_DELAY { return Aim::Keep; }
            self.cancel_edit();
            self.confirm_clear = None;
            self.leave_since = None;
            self.open = false;
            self.music_volume_open = false;
        }
        Aim::Resident
    }

    fn animate_axes(&mut self, dt: f32, (bw, bh): (f32, f32), full: f32) {
        self.page_height.target = full;
        if self.open { self.h.target = full; }
        let old = [self.w.pos, self.h.pos];
        self.page_height.step(dt);
        self.h.step(dt);
        self.w.step(dt);
        let start_y = bh * SWELL.1;
        let expanded=self.expanded_width();
        let wide = !self.side() && self.position_drag.is_none() && bw > expanded + 1.;
        if wide && (self.open || self.h.pos > start_y + 0.5) {
            // When the resident row is longer than the card, both dimensions
            // share one phase. This prevents a tall, oversized intermediate frame.
            let phase = ((self.h.pos - start_y) / (full - start_y).max(1.)).clamp(0., 1.);
            let narrow = if self.open { self.hover_width(bw) } else { bw };
            self.w.pos = lerp(narrow, expanded, 1. - (1. - phase).powi(2));
            self.w.vel = 0.;
            self.w.target = if self.open { expanded } else { bw };
        }
        if !self.open {
            for ((axis, last), minimum) in [&mut self.w, &mut self.h].into_iter().zip(old).zip([bw, bh]) {
                if last >= minimum && axis.pos < minimum { axis.snap(minimum); }
            }
        }
        for dot in &mut self.dots { dot.step(dt); }
    }

    pub(super) fn morph(&mut self, want: bool, _inside: bool, t: f64, dt: f32, intent: f64, clicked: bool) {
        let resident = self.base_size();
        let before = matches!(self.strip_wake, Some(StripWake::Resident));
        let aim = self.aim_for_hover(want, t, intent, clicked);
        let full = self.expanded_height();
        match aim {
            Aim::Keep => { if self.open { self.w.target=self.expanded_width(); } }
            Aim::Card => {
                self.tune_morph(true);
                self.w.target = self.expanded_width();
            }
            Aim::Resident => {
                if !want || self.position_drag.is_some() || !before { self.tune_morph(false); }
                (self.w.target, self.h.target) = resident;
            }
            Aim::Anticipate => {
                let height_scale = if self.side() { SWELL.0 } else { SWELL.1 };
                self.w.tune(SWELL_K.0, SWELL_K.1);
                self.h.tune(SWELL_K.0, SWELL_K.1);
                (self.w.target, self.h.target) = (self.hover_width(resident.0), resident.1 * height_scale);
            }
        }
        self.animate_axes(dt, resident, full);
    }
}
