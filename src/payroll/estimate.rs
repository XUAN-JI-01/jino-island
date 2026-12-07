use super::{PayNotice, Payday, Preferences, ShiftBreak, Summary};
use chrono::{DateTime, Datelike, Days, Months, NaiveDate, Utc};

const DAY: i64 = 86_400;
const END_REMINDER_SECONDS: i64 = 120;
const INVALID_DATE: &str = "超出可计算的日期范围";

pub(super) fn clock_seconds(value: &str) -> Option<i64> {
    let (hour, minute) = value.split_once(':')?;
    if [hour, minute]
        .iter()
        .any(|s| s.len() != 2 || !s.bytes().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let hour: i64 = hour.parse().ok()?;
    let minute: i64 = minute.parse().ok()?;
    (hour < 24 && minute < 60).then_some((hour * 60 + minute) * 60)
}

struct Schedule {
    start: i64,
    end: i64,
    breaks: Vec<ShiftBreak>,
    paid_seconds: i64,
}

impl Schedule {
    fn from_settings(prefs: &Preferences) -> Result<Self, &'static str> {
        const BAD_HOURS: &str = "请设置不同的上班与下班时间";
        const BAD_BREAK: &str = "请检查工资设置中的休息时段，休息须在班次内且不能重叠";
        let start = clock_seconds(&prefs.start).ok_or(BAD_HOURS)?;
        let end = clock_seconds(&prefs.end).ok_or(BAD_HOURS)?;
        if end == start {
            return Err(BAD_HOURS);
        }
        // All intervals share one axis beginning at the opening date's midnight.
        let overnight = end < start;
        let in_shift_day = |clock| {
            if overnight && clock < start {
                clock + DAY
            } else {
                clock
            }
        };
        let end = in_shift_day(end);
        let mut breaks = Vec::new();
        for item in prefs.breaks.iter().take(4) {
            let from = in_shift_day(clock_seconds(&item.from).ok_or(BAD_BREAK)?);
            let to = in_shift_day(clock_seconds(&item.to).ok_or(BAD_BREAK)?);
            if from < start || from >= to || to > end {
                return Err(BAD_BREAK);
            }
            breaks.push(ShiftBreak {
                from,
                to,
                paid: item.paid,
            });
        }
        breaks.sort_by_key(|item| item.from);
        if breaks.windows(2).any(|pair| pair[1].from < pair[0].to) {
            return Err(BAD_BREAK);
        }
        let unpaid: i64 = breaks
            .iter()
            .filter(|item| !item.paid)
            .map(|item| item.to - item.from)
            .sum();
        let paid_seconds = end - start - unpaid;
        if paid_seconds == 0 {
            return Err("每个班次至少需要一段计薪时间");
        }
        if !prefs.days.iter().any(|&day| day) {
            return Err("请在工资设置中选择工作日");
        }
        Ok(Self {
            start,
            end,
            breaks,
            paid_seconds,
        })
    }

    fn earnings_seconds(&self, time: i64) -> i64 {
        let cursor = time.clamp(self.start, self.end);
        let unpaid: i64 = self
            .breaks
            .iter()
            .filter(|item| !item.paid)
            .map(|item| (cursor - item.from).clamp(0, item.to - item.from))
            .sum();
        cursor - self.start - unpaid
    }
}

// A setting such as "31st" refers to the last date that exists in shorter months.
fn billing_date(first: NaiveDate, day: u8) -> Option<NaiveDate> {
    let last = first.checked_add_months(Months::new(1))?.pred_opt()?;
    first.with_day(u32::from(day).clamp(1, last.day()))
}

impl Preferences {
    fn works_on(&self, date: NaiveDate) -> bool {
        self.days[date.weekday().num_days_from_monday() as usize]
    }

    fn shifts_in_cycle(&self, date: NaiveDate) -> Option<u8> {
        let (from, to) = if self.custom {
            (self.from.clamp(1, 31), self.to.clamp(1, 31))
        } else {
            (1, 31)
        };
        let mut month = date.with_day(1)?;
        if date < billing_date(month, from)? {
            month = month.checked_sub_months(Months::new(1))?;
        }
        let first = billing_date(month, from)?;
        let last_month = if to < from {
            month.checked_add_months(Months::new(1))?
        } else {
            month
        };
        // If both endpoints clamp to February's last day, that date is the
        // next cycle's opening day, and must be counted only in that cycle.
        let next_first = billing_date(month.checked_add_months(Months::new(1))?, from)?;
        let last = billing_date(last_month, to)?.min(next_first.pred_opt()?);
        if date > last {
            return Some(0);
        }
        let length = (last - first).num_days() as usize + 1;
        Some(
            first
                .iter_days()
                .take(length)
                .filter(|&day| self.works_on(day))
                .count() as u8,
        )
    }

    fn next_payday(&self, today: NaiveDate) -> Option<Payday> {
        if self.payday == 0 {
            return None;
        }
        let month = today.with_day(1)?;
        let mut date = billing_date(month, self.payday)?;
        if date < today {
            date = billing_date(month.checked_add_months(Months::new(1))?, self.payday)?;
        }
        let days = (date - today).num_days();
        Some(Payday {
            countdown: if days == 0 {
                "今天发薪".into()
            } else {
                format!("还有 {days} 天")
            },
        })
    }

    pub(super) fn calculate(&self, now: i64, offset: i32) -> Result<Summary, &'static str> {
        let local_seconds = now
            .checked_add(i64::from(offset) * 60)
            .ok_or(INVALID_DATE)?;
        let today = DateTime::<Utc>::from_timestamp(local_seconds, 0)
            .ok_or(INVALID_DATE)?
            .date_naive();
        let clock = local_seconds.rem_euclid(DAY);
        let midnight = now - clock;
        let payday = self.next_payday(today);
        if !self.monthly.is_finite() || self.monthly <= 0. {
            return Ok(Summary {
                phase: "setup".into(),
                summary: "请在工资设置中填写月薪".into(),
                payday,
                ..Summary::default()
            });
        }
        let plan = match Schedule::from_settings(self) {
            Ok(value) => value,
            Err(message) => {
                return Ok(Summary {
                    phase: "invalid".into(),
                    summary: message.into(),
                    payday,
                    ..Summary::default()
                })
            }
        };
        // An overnight shift belongs to its start date, including after it finishes.
        // Its result remains visible until today's scheduled shift begins or the date changes.
        let yesterday = today.pred_opt().ok_or(INVALID_DATE)?;
        let carry = plan.end >= DAY
            && self.works_on(yesterday)
            && (!self.works_on(today) || clock < plan.start);
        let (date, origin) = if carry {
            (yesterday, midnight - DAY)
        } else {
            (today, midnight)
        };
        let workday = self.works_on(date);
        let shift_start = origin + plan.start;
        let shift_end = origin + plan.end;
        let time = now - origin;
        let phase = if !workday {
            "day-off"
        } else if now < shift_start {
            "before"
        } else if now >= shift_end {
            "done"
        } else if let Some(item) = plan.breaks.iter().find(|b| (b.from..b.to).contains(&time)) {
            if item.paid {
                "paid-break"
            } else {
                "unpaid-break"
            }
        } else {
            "working"
        };
        let active = workday && (shift_start..shift_end).contains(&now);
        let shifts_per_cycle = self.shifts_in_cycle(date).ok_or(INVALID_DATE)?;
        let daily = if shifts_per_cycle == 0 {
            0.
        } else {
            self.monthly.min(10_000_000.) / f64::from(shifts_per_cycle)
        };
        let rate = daily / plan.paid_seconds as f64;
        let earned = if !workday {
            0.
        } else if now >= shift_end {
            daily
        } else {
            rate * plan.earnings_seconds(time) as f64
        };

        let next_start = (0..=7_u64)
            .find_map(|n| {
                let date = today.checked_add_days(Days::new(n))?;
                let start = midnight + n as i64 * DAY + plan.start;
                (self.works_on(date) && start > now).then_some(start)
            })
            .ok_or(INVALID_DATE)?;
        let mut next_boundary = (midnight + DAY).min(next_start);
        if active {
            next_boundary = if payday.is_some() {
                shift_end.min(midnight + DAY)
            } else {
                shift_end
            };
            for item in &plan.breaks {
                for boundary in [origin + item.from, origin + item.to] {
                    if boundary > now {
                        next_boundary = next_boundary.min(boundary);
                    }
                }
            }
        }
        let notice = if phase == "done" && now - shift_end < END_REMINDER_SECONDS {
            let id = format!("off-{date}");
            (id != self.last_notice).then_some(PayNotice { id })
        } else {
            None
        };
        Ok(Summary {
            phase: phase.into(),
            seconds: now,
            earned,
            daily,
            rate,
            active,
            shift_start,
            shift_end,
            shift_origin: origin,
            breaks: plan.breaks,
            next_start,
            next_boundary,
            shifts_per_cycle,
            payday,
            notice,
            ..Summary::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::Break;
    use super::*;

    fn utc(value: &str) -> i64 {
        DateTime::parse_from_rfc3339(value).unwrap().timestamp()
    }

    #[test]
    fn short_month_boundary_counts_each_shift_once() {
        let prefs = Preferences {
            monthly: 28_000.,
            days: [true; 7],
            custom: true,
            from: 31,
            to: 30,
            ..Preferences::default()
        };
        for (date, shifts) in [
            ("2027-02-27T10:00:00Z", 28),
            ("2027-02-28T10:00:00Z", 31),
            ("2028-02-28T10:00:00Z", 29),
            ("2028-02-29T10:00:00Z", 31),
        ] {
            let state = prefs.calculate(utc(date), 0).unwrap();
            assert_eq!(state.shifts_per_cycle, shifts, "{date}");
            assert_eq!(state.daily, prefs.monthly / f64::from(shifts));
        }
        let partial = Preferences {
            from: 1,
            to: 15,
            ..prefs
        };
        assert_eq!(
            partial
                .calculate(utc("2027-02-20T10:00:00Z"), 0)
                .unwrap()
                .daily,
            0.
        );
    }

    #[test]
    fn adjoining_night_breaks_and_midnight_refresh() {
        let mut prefs = Preferences {
            monthly: 12_000.,
            days: [true; 7],
            start: "22:00".into(),
            end: "06:00".into(),
            breaks: vec![
                Break {
                    from: "01:00".into(),
                    to: "02:00".into(),
                    paid: false,
                },
                Break {
                    from: "23:30".into(),
                    to: "01:00".into(),
                    paid: true,
                },
            ],
            ..Preferences::default()
        };
        let now = utc("2026-11-30T23:59:59Z");
        let split = utc("2026-12-01T01:00:00Z");
        let paid = prefs.calculate(now, 0).unwrap();
        assert_eq!(paid.phase, "paid-break");
        assert_eq!(paid.next_boundary, split);
        let unpaid = prefs.calculate(split, 0).unwrap();
        assert_eq!(unpaid.phase, "unpaid-break");
        assert_eq!(unpaid.shifts_per_cycle, 30);
        assert_eq!(unpaid.shift_start, utc("2026-11-30T22:00:00Z"));
        assert_eq!(
            unpaid.earned,
            prefs.calculate(split + 1200, 0).unwrap().earned
        );
        prefs.payday = 1;
        assert_eq!(prefs.calculate(now, 0).unwrap().next_boundary, now + 1);
        // A saved overlap has no unambiguous payment rule and needs correction.
        prefs.breaks[0].from = "00:59".into();
        assert_eq!(prefs.calculate(now, 0).unwrap().phase, "invalid");
    }

    #[test]
    fn previous_shift_notice_key_survives_an_update() {
        let mut prefs = Preferences {
            monthly: 6_000.,
            start: "20:00".into(),
            end: "04:00".into(),
            breaks: vec![],
            ..Preferences::default()
        };
        let end = utc("2026-11-28T04:00:00Z");
        let id = prefs.calculate(end + 119, 0).unwrap().notice.unwrap().id;
        assert_eq!(id, "off-2026-11-27");
        assert!(prefs.calculate(end + 120, 0).unwrap().notice.is_none());
        prefs.last_notice = id;
        assert!(prefs.calculate(end, 0).unwrap().notice.is_none());
    }
}
