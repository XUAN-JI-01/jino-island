//! Offline civil-date lookup for the calendar card.
use chrono::{Datelike, NaiveDate};

include!("../assets/calendar/lunar-index.rs");

pub(crate) struct LunarDate {
    pub(crate) label: String,
    pub(crate) solar_term: Option<&'static str>,
}

const TERMS: [(&str, &str); 24] = [
    ("小寒", "Minor Cold"),
    ("大寒", "Major Cold"),
    ("立春", "Start of Spring"),
    ("雨水", "Rain Water"),
    ("惊蛰", "Insects Awaken"),
    ("春分", "Spring Equinox"),
    ("清明", "Clear and Bright"),
    ("谷雨", "Grain Rain"),
    ("立夏", "Start of Summer"),
    ("小满", "Grain Buds"),
    ("芒种", "Grain in Ear"),
    ("夏至", "Summer Solstice"),
    ("小暑", "Minor Heat"),
    ("大暑", "Major Heat"),
    ("立秋", "Start of Autumn"),
    ("处暑", "End of Heat"),
    ("白露", "White Dew"),
    ("秋分", "Autumn Equinox"),
    ("寒露", "Cold Dew"),
    ("霜降", "First Frost"),
    ("立冬", "Start of Winter"),
    ("小雪", "Light Snow"),
    ("大雪", "Heavy Snow"),
    ("冬至", "Winter Solstice"),
];

fn month_day_label(month: i8, day: usize, english: bool) -> String {
    let number = usize::from(month.unsigned_abs());
    if english {
        let leap = if month < 0 { "Leap " } else { "" };
        return format!("{leap}{number}/{day}");
    }
    const MONTH: [&str; 13] = [
        "", "正", "二", "三", "四", "五", "六", "七", "八", "九", "十", "十一", "腊",
    ];
    const DIGIT: [&str; 10] = ["十", "一", "二", "三", "四", "五", "六", "七", "八", "九"];
    let tens = match day {
        1..=10 => "初",
        11..=19 => "十",
        20 => "二",
        21..=29 => "廿",
        30 => "三",
        _ => unreachable!("a lunar month has at most 30 days"),
    };
    let leap = if month < 0 { "闰" } else { "" };
    format!("{leap}{}月{tens}{}", MONTH[number], DIGIT[day % 10])
}

fn lookup(date: NaiveDate, english: bool) -> Option<LunarDate> {
    let year_index = usize::try_from(date.year() - 1901).ok()?;
    let terms = TERM_DAYS.get(year_index)?;
    let epoch = NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();
    let ordinal = date.signed_duration_since(epoch).num_days() as i32;
    let next = LUNATIONS.partition_point(|&(start, _)| start <= ordinal);
    let &(start, month) = LUNATIONS.get(next.checked_sub(1)?)?;
    let day = (ordinal - start + 1) as usize;

    let pair = 2 * date.month0() as usize;
    let solar_term = terms[pair..pair + 2]
        .iter()
        .position(|&term_day| u32::from(term_day) == date.day())
        .map(|offset| {
            let (zh, en) = TERMS[pair + offset];
            if english {
                en
            } else {
                zh
            }
        });
    Some(LunarDate {
        label: month_day_label(month, day, english),
        solar_term,
    })
}

pub(crate) fn for_date(date: NaiveDate) -> Option<LunarDate> {
    lookup(date, crate::locale::is_english())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lunar_calendar_handles_year_boundaries_and_repeated_months_in_both_languages() {
        let cases = [
            ("1901-01-01", "十一月十一", "11/11"),
            ("2025-07-24", "六月三十", "6/30"),
            ("2025-07-25", "闰六月初一", "Leap 6/1"),
            ("2026-02-16", "腊月廿九", "12/29"),
            ("2026-02-17", "正月初一", "1/1"),
            ("2033-12-22", "闰十一月初一", "Leap 11/1"),
            ("2100-12-31", "腊月初一", "12/1"),
        ];
        for (iso, zh, en) in cases {
            let date = iso.parse().unwrap();
            assert_eq!(lookup(date, false).unwrap().label, zh);
            assert_eq!(lookup(date, true).unwrap().label, en);
        }
        for iso in ["1900-12-31", "2101-01-01"] {
            assert!(lookup(iso.parse().unwrap(), false).is_none());
        }
    }

    #[test]
    fn lunar_calendar_picks_solar_terms_on_their_civil_dates() {
        for (iso, zh, en) in [
            ("2026-01-05", Some("小寒"), Some("Minor Cold")),
            ("2026-11-21", None, None),
            ("2026-11-22", Some("小雪"), Some("Light Snow")),
            ("2026-11-23", None, None),
        ] {
            let date = iso.parse().unwrap();
            assert_eq!(lookup(date, false).unwrap().solar_term, zh);
            assert_eq!(lookup(date, true).unwrap().solar_term, en);
        }
    }
}
