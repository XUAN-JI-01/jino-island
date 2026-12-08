use super::{estimate::clock_seconds, Preferences};
use crate::app::{App, Cmd, ShiftOccasion, PAYROLL_PAGE};
use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveTime, Offset, TimeZone};
use eframe::egui;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Weekly {
    days: [bool; 7],
    time: NaiveTime,
    following_day: bool,
}

impl Weekly {
    fn new(p: &Preferences, scene: ShiftOccasion) -> Option<Self> {
        if !p.days.contains(&true) {
            return None;
        }
        let (seconds, following_day) = match scene {
            ShiftOccasion::Lunch if p.lunch_reminder => (clock_seconds(&p.lunch_at)?, false),
            ShiftOccasion::OffWork if p.offwork_fireworks => {
                let (start, end) = (clock_seconds(&p.start)?, clock_seconds(&p.end)?);
                if start == end {
                    return None;
                }
                (end, end < start)
            }
            _ => return None,
        };
        Some(Self {
            days: p.days,
            time: NaiveTime::from_num_seconds_from_midnight_opt(seconds as u32, 0)?,
            following_day,
        })
    }

    fn next<T: TimeZone>(&self, now: &DateTime<T>, after: i64) -> Option<Due> {
        // Yesterday can own an overnight shift ending today. Include next week
        // for schedules with just one working day.
        let today = now.date_naive();
        let zone = now.timezone();
        let mut workday = today.pred_opt().unwrap_or(today);
        for _ in 0..10 {
            if self.days[workday.weekday().num_days_from_monday() as usize] {
                let end_day = if self.following_day {
                    workday.succ_opt()?
                } else {
                    workday
                };
                let wall = end_day.and_time(self.time);
                // The first occurrence wins on a clock rollback. If a spring
                // change skips this minute, use the next representable minute.
                let instant = (0..=180).find_map(|min| {
                    let candidate = wall.checked_add_signed(chrono::Duration::minutes(min))?;
                    zone.from_local_datetime(&candidate).earliest()
                });
                if let Some(when) = instant {
                    if when.timestamp() >= after {
                        return Some(Due {
                            workday,
                            at: when.timestamp(),
                        });
                    }
                }
            }
            workday = workday.checked_add_days(Days::new(1))?;
        }
        None
    }
}

#[derive(Clone, Copy)]
struct Due {
    workday: NaiveDate,
    at: i64,
}

#[derive(Default)]
struct Alarm {
    rule: Option<Weekly>,
    due: Option<Due>,
}

impl Alarm {
    fn poll<T: TimeZone>(
        &mut self,
        rule: Option<Weekly>,
        now: &DateTime<T>,
        rebase: bool,
        previous_lock: Option<i64>,
        locked: bool,
        last: &mut Option<NaiveDate>,
    ) -> bool {
        let Some(rule) = rule else {
            *self = Self::default();
            return false;
        };
        let ts = now.timestamp();
        if self.rule != Some(rule) || rebase {
            self.rule = Some(rule);
            self.due = rule.next(now, ts);
        }
        let Some(due) = self.due.filter(|due| due.at <= ts) else {
            return false;
        };
        self.due = rule.next(now, ts + 1);
        // Dates also guard against rolling the wall clock back across midnight.
        if last.is_some_and(|date| date >= due.workday) {
            return false;
        }
        *last = Some(due.workday);
        !locked && previous_lock.is_none_or(|lock| due.at < lock) && ts - due.at <= 90
    }
}

#[derive(Default)]
pub(super) struct Schedule {
    lunch: Alarm,
    close: Alarm,
    last_clock: Option<(i64, i32)>,
    locked_since: Option<i64>,
}

#[derive(Default, Debug, PartialEq)]
struct Tick {
    lunch: bool,
    close: bool,
    save: bool,
    next: Option<Duration>,
}

impl Schedule {
    fn tick<T: TimeZone>(&mut self, p: &mut Preferences, now: DateTime<T>, locked: bool) -> Tick {
        let ts = now.timestamp();
        let offset = now.offset().fix().local_minus_utc();
        let rebase = self
            .last_clock
            .is_some_and(|(prev, old)| ts < prev || old != offset);
        self.last_clock = Some((ts, offset));
        if locked {
            self.locked_since.get_or_insert(ts);
        }
        let markers = (p.last_lunch, p.last_fireworks);
        let lunch = self.lunch.poll(
            Weekly::new(p, ShiftOccasion::Lunch),
            &now,
            rebase,
            self.locked_since,
            locked,
            &mut p.last_lunch,
        );
        let close = self.close.poll(
            Weekly::new(p, ShiftOccasion::OffWork),
            &now,
            rebase,
            self.locked_since,
            locked,
            &mut p.last_fireworks,
        );
        if !locked {
            self.locked_since = None;
        }
        let next = [self.lunch.due, self.close.due]
            .into_iter()
            .flatten()
            .map(|d| d.at)
            .min()
            .map(|at| {
                Duration::from_millis(
                    ((at - ts) * 1000 - now.timestamp_subsec_millis() as i64).clamp(1, 3_600_000)
                        as u64,
                )
            });
        Tick {
            lunch,
            close,
            save: markers != (p.last_lunch, p.last_fireworks),
            next,
        }
    }
}

impl App {
    pub(crate) fn tick_shift_scenes(&mut self, ctx: &egui::Context, locked: bool) {
        if !self.module_on(PAYROLL_PAGE)
            || !(self.settings.dabai.payroll.lunch_reminder
                || self.settings.dabai.payroll.offwork_fireworks)
        {
            self.payroll.scenes = Schedule::default();
            return;
        }
        let tick = self
            .payroll
            .scenes
            .tick(&mut self.settings.dabai.payroll, Local::now(), locked);
        if tick.save {
            self.settings.save();
        }
        if let Some(delay) = tick.next {
            ctx.request_repaint_after(delay);
        }
        if tick.lunch {
            self.queue_shift_scene(ctx, ShiftOccasion::Lunch, false);
        }
        if tick.close {
            self.queue_shift_scene(ctx, ShiftOccasion::OffWork, false);
        }
    }

    pub(crate) fn queue_shift_scene(&mut self, ctx: &egui::Context, occasion: ShiftOccasion, preview: bool) {
        let reduced_motion =
            !crate::bar_layout::animations_enabled() || ctx.style().animation_time <= 0.;
        let scenes = &mut self.settings.dabai.scenes;
        let style = scenes.choose(occasion, preview.then_some(&mut self.payroll.preview_styles));
        let wages = (occasion == ShiftOccasion::OffWork && scenes.show_wages && self.settings.dabai.payroll.monthly > 0.)
            .then(|| std::sync::Arc::new(super::SceneWages(self.settings.dabai.payroll.clone())));
        if !preview && !matches!(occasion, ShiftOccasion::FocusComplete | ShiftOccasion::BreakComplete) { self.settings.save(); }
        self.pending.push(Cmd::ShowShiftScene {
            options: crate::app::SceneOptions { style, wages },
            occasion,
            reduced_motion,
        });
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{FixedOffset, Utc};

    fn at(iso: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(iso).unwrap()
    }
    fn both() -> Preferences {
        Preferences {
            lunch_reminder: true,
            offwork_fireworks: true,
            remind: false,
            ..Default::default()
        }
    }

    #[test]
    fn upgrade_preserves_old_payroll_and_new_reminders_are_opt_in() {
        let mut p: Preferences =
            serde_json::from_str(r#"{"monthly":7300.0,"start":"08:30","remind":false}"#).unwrap();
        assert_eq!(p.monthly, 7300.);
        assert_eq!(p.start, "08:30");
        assert!(!p.remind);
        assert!(!p.lunch_reminder && !p.offwork_fireworks);
        assert_eq!(p.lunch_at, "12:00");
        let result = Schedule::default().tick(&mut p, at("2026-12-03T12:00:00+08:00"), false);
        assert_eq!(result, Tick::default());
    }

    #[test]
    fn lunch_and_offwork_fire_once_without_salary_or_the_generic_notification() {
        let mut s = Schedule::default();
        let mut p = both();
        let noon = at("2026-12-03T12:00:00+08:00");
        let end = at("2026-12-03T18:00:00+08:00");
        let early = s.tick(&mut p, noon - chrono::Duration::milliseconds(275), false);
        assert_eq!(early.next, Some(Duration::from_millis(275)));
        assert!(!early.lunch && !early.close);
        let lunch = s.tick(&mut p, noon, false);
        assert!(lunch.lunch && lunch.save && !lunch.close);
        assert_eq!(p.monthly, 0.);
        let mut restarted = Schedule::default();
        assert!(!restarted.tick(&mut p, noon, false).lunch);
        let evening = restarted.tick(&mut p, end + chrono::Duration::seconds(17), false);
        assert!(evening.close && evening.save && !evening.lunch);
        assert!(
            !restarted
                .tick(&mut p, end + chrono::Duration::seconds(18), false)
                .close
        );
        assert!(!restarted.tick(&mut p, end, false).close);
        p.lunch_reminder = false;
        assert!(
            !restarted
                .tick(&mut p, at("2026-12-04T12:00:00+08:00"), false)
                .lunch
        );
        assert!(
            restarted
                .tick(&mut p, at("2026-12-04T18:00:00+08:00"), false)
                .close
        );
    }

    #[test]
    fn overnight_fireworks_belong_to_the_selected_shift_day() {
        let mut s = Schedule::default();
        let mut p = Preferences {
            days: [false, false, false, false, true, false, false],
            start: "20:00".into(),
            end: "04:00".into(),
            ..both()
        };
        assert!(!s.tick(&mut p, at("2026-12-04T19:00:00+08:00"), false).close);
        let sat = at("2026-12-05T04:00:00+08:00");
        assert!(s.tick(&mut p, sat, false).close);
        assert_eq!(
            p.last_fireworks,
            Some(NaiveDate::from_ymd_opt(2026, 12, 4).unwrap())
        );
        assert!(!s.tick(&mut p, at("2026-12-05T12:00:00+08:00"), false).lunch);
        assert!(!s.tick(&mut p, at("2026-12-06T04:00:00+08:00"), false).close);
    }

    #[test]
    fn lock_sleep_late_start_and_edited_durations_do_not_replay_a_missed_scene() {
        let noon = at("2026-12-03T12:00:00+08:00");
        let delta = chrono::Duration::seconds;
        let mut s = Schedule::default();
        let mut p = both();
        s.tick(&mut p, noon - delta(100), false);
        s.tick(&mut p, noon - delta(10), true);
        let unlock = s.tick(&mut p, noon + delta(3), false);
        assert!(!unlock.lunch && unlock.save);
        let mut clean = both();
        assert!(
            !Schedule::default()
                .tick(&mut clean, noon + delta(39), false)
                .lunch
        );
        let mut suspended = Schedule::default();
        suspended.tick(&mut clean, noon - delta(5), false);
        assert!(!suspended.tick(&mut clean, noon + delta(7200), false).lunch);
        let mut s = Schedule::default();
        let mut p = both();
        s.tick(&mut p, noon - delta(50), false);
        assert!(!s.tick(&mut p, noon, true).lunch);
        assert!(!s.tick(&mut p, noon + delta(1), false).lunch);
        p.start = "bad".into();
        p.lunch_at = "12:10".into();
        p.last_lunch = None;
        s.tick(&mut p, noon + delta(1), false);
        assert!(s.tick(&mut p, noon + delta(600), false).lunch);
        assert!(!s.tick(&mut p, at("2026-12-03T18:00:00+08:00"), false).close);
    }

    #[test]
    fn lunch_and_end_at_same_instant_are_independent() {
        let mut p = Preferences {
            end: "12:00".into(),
            ..both()
        };
        let result = Schedule::default().tick(&mut p, at("2026-12-03T12:00:00+08:00"), false);
        assert!(result.lunch && result.close && result.save);
        assert_eq!(p.last_lunch, p.last_fireworks);
    }

    #[test]
    fn spring_gap_and_fall_repeat_use_the_first_valid_local_minute_once() {
        let zone = chrono_tz::America::New_York;
        let mut p = Preferences {
            days: [true; 7],
            lunch_at: "02:30".into(),
            ..both()
        };
        let mut s = Schedule::default();
        let utc = |month, day, hour, minute| {
            Utc.with_ymd_and_hms(2027, month, day, hour, minute, 0)
                .single()
                .unwrap()
                .with_timezone(&zone)
        };
        s.tick(&mut p, utc(3, 14, 6, 10), false);
        assert!(s.tick(&mut p, utc(3, 14, 7, 0), false).lunch);
        p.lunch_at = "01:30".into();
        s.tick(&mut p, utc(11, 7, 4, 0), false);
        assert!(s.tick(&mut p, utc(11, 7, 5, 30), false).lunch);
        assert!(!s.tick(&mut p, utc(11, 7, 6, 30), false).lunch);
    }
}
