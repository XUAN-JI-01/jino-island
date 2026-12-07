//! Derive the runtime presentation from persisted selections.
use super::{island_size_value, Language, Settings, ISLAND_OFFSET_MAX};
use chrono::{NaiveTime, Timelike};
use std::fmt::Write;

impl Settings {
    pub fn avoids_top_bar(&self) -> bool {
        self.avoid_top_bar && !self.top_bar_on_top
    }
    pub fn island_scale(&self) -> f32 {
        island_size_value(self.island_size) as f32 / 100.
    }
    pub fn island_offset_ratio(&self) -> f32 {
        (self.island_offset as f32 / ISLAND_OFFSET_MAX as f32).clamp(-1., 1.)
    }
    pub(crate) fn performance_visible_metrics(&self) -> u16 {
        let hidden = if self.performance_temperature {
            0
        } else {
            crate::performance::Metric::TEMPERATURE_MASK
        };
        self.performance_metrics & !hidden
    }
    pub fn clock_text(&self, clock: &str) -> String {
        let Some(time) = ["%H:%M:%S", "%H:%M"]
            .into_iter()
            .find_map(|pattern| NaiveTime::parse_from_str(clock, pattern).ok())
        else {
            return if self.clock_seconds {
                "--:--:--"
            } else {
                "--:--"
            }
            .to_owned();
        };
        let english = self.language == Language::English;
        let h = time.hour();
        let simple = if h >= 12 {
            ("下午", "PM")
        } else {
            ("上午", "AM")
        };
        let mut out = String::with_capacity(24);
        if self.clock_period == 2 {
            const NAMES: [(&str, &str); 6] = [
                ("凌晨", "Early morning"),
                ("上午", "Morning"),
                ("中午", "Noon"),
                ("下午", "Afternoon"),
                ("傍晚", "Evening"),
                ("晚上", "Night"),
            ];
            let thresholds = [6, 11, 13, 17, 19];
            let (zh, en) = NAMES[thresholds.partition_point(|edge| h >= *edge)];
            out.push_str(if english { en } else { zh });
            out.push(' ');
        } else if self.clock_period == 1 && !english {
            out.push_str(simple.0);
            out.push(' ');
        }
        if self.clock_12h {
            let _ = write!(out, "{}", time.hour12().1);
        } else {
            let _ = write!(out, "{h:02}");
        }
        let _ = write!(out, ":{:02}", time.minute());
        if self.clock_seconds {
            let _ = write!(out, ":{:02}", time.second());
        }
        if self.clock_period == 1 && english {
            out.push(' ');
            out.push_str(simple.1);
        }
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn six_time_ranges_and_twelve_hour_boundaries_keep_their_language() {
        let mut s = Settings::default();
        s.clock_period = 2;
        s.clock_seconds = true;
        s.clock_12h = true;
        s.language = Language::English;
        for (input, output) in [
            ("00:03", "Early morning 12:03:00"),
            ("06:00", "Morning 6:00:00"),
            ("11:59", "Noon 11:59:00"),
            ("12:04", "Noon 12:04:00"),
            ("13:00", "Afternoon 1:00:00"),
            ("17:48", "Evening 5:48:00"),
            ("19:22", "Night 7:22:00"),
        ] {
            assert_eq!(s.clock_text(input), output);
        }
        s.clock_period = 1;
        assert_eq!(s.clock_text("14:18:35"), "2:18:35 PM");
        assert_eq!(s.clock_text("invalid"), "--:--:--");
        s.clock_12h = false;
        s.clock_seconds = false;
        s.clock_period = 0;
        assert_eq!(s.clock_text("08:02"), "08:02");
    }
}
