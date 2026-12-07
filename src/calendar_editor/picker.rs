use crate::{
    local_calendar::Draft,
    paint::{self, Card, H},
    task_picker::WheelInput,
    theme::{self, W},
};
use chrono::{Datelike, Local, Months, NaiveDate, NaiveTime, Timelike};
use eframe::egui::{self, Color32};

pub(super) const SELECTED: Color32 = Color32::from_rgb(28, 65, 100);
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Field {
    StartDate,
    EndDate,
    StartTime,
    EndTime,
}
impl Field {
    fn date(self) -> bool {
        matches!(self, Self::StartDate | Self::EndDate)
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::StartDate => crate::tr!("开始日期", "Start date"),
            Self::EndDate => crate::tr!("结束日期", "End date"),
            Self::StartTime => crate::tr!("开始时间", "Start time"),
            Self::EndTime => crate::tr!("结束时间", "End time"),
        }
    }
    fn value(self, draft: &mut Draft) -> &mut String {
        match self {
            Self::StartDate => &mut draft.start_date,
            Self::EndDate => &mut draft.end_date,
            Self::StartTime => &mut draft.start_time,
            Self::EndTime => &mut draft.end_time,
        }
    }
    pub(super) fn trigger(self, c: &Card, draft: &mut Draft, anchor: NaiveDate, y: f32) {
        let (left, width) = if self.date() {
            (180., 26.)
        } else {
            (258., 22.)
        };
        let response = c
            .hit(left, y, width, 23., ("calendar-choose-field", self))
            .on_hover_text(self.label());
        let cx = left + width * 0.5;
        let cy = y + 11.5;
        let ink = if response.hovered() {
            c.fill(left + 2., y + 2., width - 4., 19., 5., theme::BTN_HOVER);
            theme::WHITE
        } else {
            theme::GRAY
        };
        if self.date() {
            c.stroke(cx - 4.5, cy - 3.5, 9., 8., 1.5, 1., ink);
            c.seg((cx - 4., cy - 0.8), (cx + 4., cy - 0.8), 1., ink);
            for dx in [-2., 2.] {
                c.seg((cx + dx, cy - 5.), (cx + dx, cy - 2.5), 1., ink);
            }
        } else {
            c.ring(cx, cy, 4.6, 1., ink);
            c.path(&[(cx, cy - 2.8), (cx, cy), (cx + 2.3, cy + 1.2)], 1., ink);
        }
        if response.clicked() {
            let current = self.value(draft).trim();
            let mode = if self.date() {
                let chosen = NaiveDate::parse_from_str(current, "%Y-%m-%d").unwrap_or(anchor);
                Mode::Month(crate::calendar::month_start(chosen))
            } else {
                let t = NaiveTime::parse_from_str(current, "%H:%M")
                    .unwrap_or_else(|_| Local::now().time());
                Mode::Clock {
                    hour: t.hour(),
                    minute: t.minute(),
                    motion: Default::default(),
                }
            };
            draft.picker = Some(Picker { field: self, mode });
        }
    }
}
pub(crate) struct Picker {
    field: Field,
    mode: Mode,
}
enum Mode {
    Month(NaiveDate),
    Clock {
        hour: u32,
        minute: u32,
        motion: [WheelInput; 2],
    },
}
enum Decision {
    Wait,
    Cancel,
    Write(String),
}
fn button(c: &Card, center: (f32, f32), width: f32, id: &str, text: &str, primary: bool) -> bool {
    let (x, y) = center;
    let bg = if primary { SELECTED } else { theme::BTN };
    let (r, c) = paint::capsule(
        c,
        x - width / 2.,
        y - 10.5,
        width,
        21.,
        id,
        bg,
        theme::BTN_HOVER,
    );
    c.centered_text(x, y, text, 10., W::Regular, theme::WHITE, H::Center);
    r.clicked()
}
fn month_grid(c: &Card, month: &mut NaiveDate, field: &str) -> Decision {
    if button(
        c,
        (338., 49.5),
        64.,
        "calendar-date-cancel",
        crate::tr!("取消", "Cancel"),
        false,
    ) {
        return Decision::Cancel;
    }
    if button(
        c,
        (240.5, 49.5),
        53.,
        "calendar-date-today",
        crate::tr!("今天", "Today"),
        false,
    ) {
        return Decision::Write(Local::now().date_naive().to_string());
    }
    let change = if button(c, (56., 49.5), 26., "calendar-date-prev", "‹", false) {
        month.checked_sub_months(Months::new(1))
    } else if button(c, (177., 49.5), 26., "calendar-date-next", "›", false) {
        month.checked_add_months(Months::new(1))
    } else {
        None
    };
    if let Some(value) = change {
        *month = value;
    }
    c.centered_text(
        116.5,
        49.5,
        &month.format(crate::tr!("%Y年%-m月", "%b %Y")).to_string(),
        11.,
        W::Semibold,
        theme::WHITE,
        H::Center,
    );
    let weekdays = if crate::locale::is_english() {
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    } else {
        ["一", "二", "三", "四", "五", "六", "日"]
    };
    for (col, name) in weekdays.iter().enumerate() {
        c.centered_text(
            65.5 + 47. * col as f32,
            74.,
            name,
            9.,
            W::Regular,
            theme::GRAY,
            H::Center,
        );
    }
    let chosen = NaiveDate::parse_from_str(field.trim(), "%Y-%m-%d").ok();
    let first = month.weekday().num_days_from_monday();
    for day in 1..=31 {
        let Some(date) = month.with_day(day) else {
            break;
        };
        let index = first + day - 1;
        let x = 43. + 47. * (index % 7) as f32;
        let y = 87. + 20. * (index / 7) as f32;
        let selected = chosen == Some(date);
        let r = c.hit(x, y, 45., 19., ("calendar-day-option", date));
        let color = if selected {
            SELECTED
        } else if r.hovered() {
            theme::BTN_HOVER
        } else {
            theme::CARD
        };
        c.fill(x, y, 45., 19., 5., color);
        c.centered_text(
            x + 22.5,
            y + 9.5,
            &day.to_string(),
            10.,
            if selected { W::Semibold } else { W::Regular },
            theme::WHITE,
            H::Center,
        );
        if r.clicked() {
            return Decision::Write(date.to_string());
        }
    }
    Decision::Wait
}
fn wheel(c: &Card, center: f32, value: &mut u32, count: i64, input: &mut WheelInput, label: &str) {
    const CENTER_Y: f32 = 121.;
    const STEP: f32 = 21.;
    let r = c.hit_drag(
        center - 39.,
        CENTER_Y - 2.5 * STEP,
        78.,
        5. * STEP,
        ("calendar-time-wheel", count),
    );
    let (wheel, drag) = input.steps(c, &r, STEP);
    let mut change = (wheel % count) + (drag % count);
    if r.clicked() {
        if let Some(point) = r.interact_pointer_pos() {
            change += ((c.to_local(point).y - CENTER_Y) / STEP).round() as i64;
        }
    }
    if r.has_focus() {
        change += c.ui.input(|i| {
            i64::from(i.key_pressed(egui::Key::ArrowDown))
                - i64::from(i.key_pressed(egui::Key::ArrowUp))
        });
    }
    let selected = (i64::from(*value) + change).rem_euclid(count);
    *value = selected as u32;
    c.centered_text(center, 55., label, 10., W::Regular, theme::GRAY, H::Center);
    for (row, (size, color)) in [
        (10., theme::DIM),
        (12., theme::GRAY),
        (18., theme::WHITE),
        (12., theme::GRAY),
        (10., theme::DIM),
    ]
    .into_iter()
    .enumerate()
    {
        let offset = row as i64 - 2;
        let text = format!("{:02}", (selected + offset).rem_euclid(count));
        c.centered_text(
            center,
            CENTER_Y + offset as f32 * STEP,
            &text,
            size,
            if row == 2 { W::Semibold } else { W::Regular },
            color,
            H::Center,
        );
    }
}
impl Picker {
    pub(super) fn display(&mut self, c: &Card, draft: &mut Draft) -> bool {
        c.centered_text(
            43.,
            20.,
            self.field.label(),
            13.,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        let field = self.field.value(draft);
        let action = match &mut self.mode {
            Mode::Month(date) => month_grid(c, date, field),
            Mode::Clock {
                hour,
                minute,
                motion,
            } => {
                c.fill(111., 65., 192., 112., 10., theme::CARD);
                c.fill(120., 108., 174., 26., 6., SELECTED);
                c.centered_text(207., 121., ":", 16., W::Semibold, theme::WHITE, H::Center);
                wheel(
                    c,
                    163.,
                    hour,
                    24,
                    &mut motion[0],
                    crate::tr!("小时", "Hours"),
                );
                wheel(
                    c,
                    247.,
                    minute,
                    60,
                    &mut motion[1],
                    crate::tr!("分钟", "Minutes"),
                );
                if button(
                    c,
                    (256., 198.5),
                    64.,
                    "calendar-time-cancel",
                    crate::tr!("取消", "Cancel"),
                    false,
                ) {
                    Decision::Cancel
                } else if button(
                    c,
                    (334., 198.5),
                    72.,
                    "calendar-time-save",
                    crate::tr!("完成", "Done"),
                    true,
                ) {
                    Decision::Write(format!("{:02}:{:02}", *hour, *minute))
                } else {
                    Decision::Wait
                }
            }
        };
        match action {
            Decision::Wait => true,
            Decision::Cancel => false,
            Decision::Write(value) => {
                *field = value;
                draft.error.clear();
                false
            }
        }
    }
}
