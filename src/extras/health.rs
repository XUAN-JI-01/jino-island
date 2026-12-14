use super::{App, Env, HealthReminder, PetState, Phase};
use crate::app::WATER_PAGE;

// A half-open range can cross midnight. Equal endpoints represent the full or empty day
// according to which schedule they came from.
fn in_schedule(now: u32, start: u32, end: u32, all_day: bool) -> bool {
    use std::cmp::Ordering::*;
    match start.cmp(&end) {
        Equal => all_day,
        Less => (start..end).contains(&now),
        Greater => !(end..start).contains(&now),
    }
}

impl App {
    pub(crate) fn health_badges(&self) -> &'static [HealthReminder] {
        use HealthReminder::{Sit, Water};
        if self.fullscreen_hidden || !self.module_on(WATER_PAGE) {
            return &[];
        }
        let showing = self
            .notice
            .as_ref()
            .and_then(|a| a.health())
            .filter(|_| !self.open);
        let water =
            self.health_pending[Water as usize] && self.water.remind && showing != Some(Water);
        let sit =
            self.health_pending[Sit as usize] && self.settings.sit_remind && showing != Some(Sit);
        match (water, sit) {
            (true, true) => &HealthReminder::ALL,
            (true, false) => &[Water],
            (false, true) => &[Sit],
            (false, false) => &[],
        }
    }
    pub(crate) fn confirm_health_reminder(&mut self, kind: HealthReminder) {
        self.health_pending[kind as usize] = false;
        crate::model::save_health_pending(self.health_pending);
        let anchor = match kind {
            HealthReminder::Sit => &mut self.sit_start,
            HealthReminder::Water => &mut self.last_reminder,
        };
        *anchor = self.t;
        self.alerts.retain(|n| n.health() != Some(kind));
        for slot in [&mut self.notice, &mut self.hud_notice] {
            slot.take_if(|n| n.health() == Some(kind));
        }
    }
    pub(crate) fn phase_secs(&self, phase: Phase) -> f32 {
        if phase==Phase::Focus {
            if let Some(total)=self.atmosphere.quick.duration {return total;}
        }
        let minutes = if phase == Phase::Focus {
            self.settings.focus_minutes
        } else {
            self.settings.rest_minutes
        };
        60.0 * minutes as f32
    }
    pub(crate) fn sat_minutes(&self) -> u32 {
        ((self.t - self.sit_start) / 60.0) as u32
    }
    pub(crate) fn sit_due(&self) -> f64 {
        self.sit_start + f64::from(self.settings.sit_minutes) * 60.
    }
    pub(crate) fn stood_up(&mut self) {
        self.confirm_health_reminder(HealthReminder::Sit);
        self.pet.react(PetState::Happy);
        self.react_face(19);
        self.say(crate::tr!("久坐计时已重新开始", "Sitting timer reset"));
    }
    pub(crate) fn lunch_now(&self, env: &Env) -> bool {
        self.settings.lunch_rest
            && in_schedule(
                env.hour() as u32 * 60 + env.minute(),
                self.settings.lunch_start,
                self.settings.lunch_end,
                false,
            )
    }
    pub(crate) fn remind_window(&self, env: &Env) -> bool {
        !self.lunch_now(env) && self.water_hours(env.hour() as u32)
    }
    pub(crate) fn water_hours(&self, hour: u32) -> bool {
        in_schedule(
            hour,
            self.settings.water_start,
            self.settings.water_end,
            true,
        )
    }
    pub(crate) fn pet_state(&self) -> PetState {
        if let Some((reaction, _)) = self.pet.reaction {
            return reaction;
        }
        match () {
            _ if self.t < self.pet.waking_until => PetState::Waking,
            _ if self.pomo.running && self.pomo.phase == Phase::Focus => PetState::Focused,
            _ if self.pet.worried => PetState::Worried,
            _ if self.media.playing && self.media.is_music() => {
                if self.notice.is_none() && self.hud_notice.is_none() {
                    PetState::Music
                } else {
                    PetState::Awake
                }
            }
            _ if self.pet.hovered => PetState::Curious,
            _ => {
                let idle = self.idle_for();
                if idle >= 180. {
                    PetState::Sleeping
                } else if idle >= self.opts.pet_idle {
                    PetState::Dozing
                } else {
                    PetState::Awake
                }
            }
        }
    }
    pub(crate) fn drink_water(&mut self) {
        let previous = self.water.drunk_ml;
        let already_at_goal = self.water.percent() >= 100.;
        self.water
            .drink(self.settings.serving_ml, self.current_hour);
        let amount = self.water.drunk_ml.saturating_sub(previous);
        let reached = self.water.percent() >= 100.;
        self.last_drink = Some((amount, self.current_hour));
        self.confirm_health_reminder(HealthReminder::Water);
        self.pet.react(PetState::Satisfied);
        self.react_face(if reached { 20 } else { 23 });
        self.say(crate::tr!("已记录 {amount} ml","Logged {amount} mL";));
        if reached && !already_at_goal {
            self.alert(
                "今日饮水目标达成",
                crate::tr!("做得不错，继续保持", "Good work!"),
                WATER_PAGE,
                true,
            );
        }
    }
}

pub(crate) fn parse_due(value: &str, today: &str) -> Option<String> {
    use chrono::{Datelike, NaiveDateTime};
    let input = value.trim();
    let full = if input.len() == 5 {
        format!("{today} {input}")
    } else {
        input.to_owned()
    };
    let timestamp = NaiveDateTime::parse_from_str(&full, "%Y-%m-%d %H:%M").ok()?;
    if !(2000..=9999).contains(&timestamp.year()) {
        return None;
    }
    let normalized = timestamp.format("%Y-%m-%d %H:%M").to_string();
    (normalized == full).then_some(normalized)
}
