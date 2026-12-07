//! Date and time wheels shared by task reminders and the calendar editor.
use crate::paint::{capsule, Card, H};
use crate::theme::{self, W};
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, Timelike};
use eframe::egui::{self, Color32};

#[derive(Clone, Copy, Default)]
pub(crate) struct WheelInput {
    wheel_px: f32,
    drag_px: f32,
    event_time: f64,
}

fn drain(pixels: &mut f32, delta: f32, per_step: f32) -> i64 {
    if !delta.is_finite() || per_step <= 0. {
        return 0;
    }
    *pixels += delta;
    let steps = (*pixels / per_step).trunc();
    *pixels -= steps * per_step;
    steps as i64
}

impl WheelInput {
    pub fn steps(&mut self, c: &Card, response: &egui::Response, row_height: f32) -> (i64, i64) {
        let mut scroll = 0;
        if response.hovered() {
            scroll = c.ui.ctx().input_mut(|input| {
                let delta = input.events.iter().fold(0., |total, event| match event {
                    egui::Event::MouseWheel {
                        unit,
                        delta,
                        modifiers,
                    } if !modifiers.command && !modifiers.ctrl => {
                        let per_unit = match unit {
                            egui::MouseWheelUnit::Point => 1.,
                            _ => 40.,
                        };
                        total - delta.y * per_unit
                    }
                    _ => total,
                });
                if delta == 0. {
                    return 0;
                }
                if input.time - self.event_time > 0.25 || delta * self.wheel_px < 0. {
                    self.wheel_px = 0.;
                }
                self.event_time = input.time;
                input.raw_scroll_delta = egui::Vec2::ZERO;
                input.smooth_scroll_delta = egui::Vec2::ZERO;
                drain(&mut self.wheel_px, delta, 40.)
            });
        }
        if response.drag_started() {
            self.drag_px = 0.;
        }
        let dragged = if response.dragged() {
            drain(
                &mut self.drag_px,
                -response.drag_delta().y / c.s,
                row_height,
            )
        } else {
            0
        };
        (scroll, dragged)
    }
}

pub(crate) enum PickerAction {
    Save,
    Skip,
    Cancel,
}
pub(crate) struct ReminderPicker {
    pub open: bool,
    pub focus: bool,
    pub repeat_note: Option<String>,
    origin: NaiveDate,
    positions: [i64; 3],
    wheels: [WheelInput; 3],
    invalid: bool,
}

impl ReminderPicker {
    pub fn new(due: Option<&str>) -> Self {
        let initial = due
            .and_then(|s| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").ok())
            .unwrap_or_else(|| Local::now().naive_local() + Duration::minutes(15));
        Self {
            origin: initial.date(),
            positions: [0, i64::from(initial.hour()), i64::from(initial.minute())],
            wheels: Default::default(),
            invalid: false,
            open: false,
            focus: false,
            repeat_note: None,
        }
    }
    pub fn show(&mut self) {
        self.open = true;
        self.focus = true;
    }
    pub fn due(&self) -> String {
        self.selected().format("%Y-%m-%d %H:%M").to_string()
    }
    fn date(&self, index: i64) -> Option<NaiveDate> {
        self.origin.checked_add_signed(Duration::try_days(index)?)
    }
    fn selected(&self) -> NaiveDateTime {
        let [day, hour, minute] = self.positions;
        self.date(day)
            .unwrap_or(self.origin)
            .and_hms_opt(hour.rem_euclid(24) as u32, minute.rem_euclid(60) as u32, 0)
            .unwrap()
    }
    fn adjust(&mut self, col: usize, steps: i64) {
        if steps == 0 {
            return;
        }
        let proposed = self.positions[col].saturating_add(steps);
        self.positions[col] = if col == 0 {
            let Some(date) = self.date(proposed) else {
                return;
            };
            (date.max(Local::now().date_naive()) - self.origin).num_days()
        } else {
            proposed
        };
        self.invalid = false;
    }
    fn label(&self, col: usize, index: i64) -> String {
        if col > 0 {
            return format!("{:02}", index.rem_euclid(if col == 1 { 24 } else { 60 }));
        }
        let today = Local::now().date_naive();
        let Some(date) = self.date(index) else {
            return String::new();
        };
        match (date - today).num_days() {
            ..0 => String::new(),
            0 => crate::tr!("今天", "Today").into(),
            1 => crate::tr!("明天", "Tomorrow").into(),
            2 => crate::tr!("后天", "In 2 days").into(),
            _ => date
                .format(if date.year() == today.year() {
                    "%m/%d"
                } else {
                    crate::tr!("%y/%m/%d", "%m/%d/%y")
                })
                .to_string(),
        }
    }
    fn column(&mut self, c: &Card, col: usize, x: f32, width: f32) {
        const MID: f32 = 77.;
        const SPACING: f32 = 18.;
        let resp = c.hit_drag(x, 51., width, 52., ("reminder-wheel", col));
        let (scrolled, dragged) = self.wheels[col].steps(c, &resp, SPACING);
        self.adjust(col, scrolled);
        self.adjust(col, dragged);
        if let Some(y) = resp
            .interact_pointer_pos()
            .filter(|_| resp.clicked())
            .map(|p| c.to_local(p).y - MID)
        {
            self.adjust(
                col,
                if y < -9. {
                    -1
                } else if y > 11. {
                    1
                } else {
                    0
                },
            );
        }
        let name = [
            crate::tr!("日期", "Date"),
            crate::tr!("小时", "Hour"),
            crate::tr!("分钟", "Minute"),
        ][col];
        resp.on_hover_text(crate::tr!("{name} · 滚轮、上下拖动或点选调整","{name} · Scroll, drag or click to adjust";name=name));
        let ctx = c.ui.ctx();
        let pos = ctx.animate_value_with_time(
            egui::Id::new(("reminder-wheel-position", col)),
            self.positions[col] as f32,
            if self.focus { 0. } else { 0.13 },
        );
        let clip = c.clipped(x, 51., width, 52.);
        let middle = pos.floor() as i64;
        for step in [-1, 0, 1, 2] {
            let index = middle.saturating_add(step);
            let offset = index as f32 - pos;
            let visible = (1. - 0.55 * offset.abs()).clamp(0., 1.);
            let text = self.label(col, index);
            if text.is_empty() {
                continue;
            }
            let weight = if visible > 0.7 {
                W::Semibold
            } else {
                W::Regular
            };
            let size = 9.5 + visible * if col == 0 { 4.5 } else { 8.5 };
            let fit = size * ((width - 4.) / c.text_w(&text, size, weight).max(1.)).min(1.);
            clip.centered_text(
                x + width / 2.,
                MID + offset * SPACING,
                &text,
                fit,
                weight,
                Color32::from_gray((85. + 170. * visible) as u8),
                H::Center,
            );
        }
    }
    pub fn draw(&mut self, c: &Card, title: &str, has_reminder: bool) -> Option<PickerAction> {
        c.fill(196., 31., 181., 99., 11., Color32::from_rgb(23, 23, 25));
        let title = c.fit(title, 9.5, W::Regular, 165.);
        c.text(204., 45., &title, 9.5, W::Regular, theme::GRAY, H::Left);
        c.fill(202., 65., 169., 24., 6., Color32::from_rgb(42, 42, 46));
        c.seg((269., 69.), (269., 85.), 0.5, Color32::from_gray(70));
        for y in [74.5, 80.] {
            c.circle(317., y, 0.9, theme::WHITE);
        }
        for (index, (left, width)) in [(204., 62.), (271., 38.), (325., 42.)]
            .into_iter()
            .enumerate()
        {
            self.column(c, index, left, width);
        }
        let repeat = self.repeat_note.as_deref();
        let (note, ink) = match (self.invalid, repeat) {
            (true, _) => (
                crate::tr!("请选择晚于当前的时间", "Choose a later time"),
                theme::RED,
            ),
            (false, Some(note)) if !note.is_empty() => (note, theme::BLUE),
            _ => (crate::tr!("已完成", "Done"), theme::GRAY),
        };
        let used = c.text(
            42.,
            79.,
            &c.fit(note, 9., W::Regular, 146.),
            9.,
            W::Regular,
            ink,
            H::Left,
        );
        if !self.invalid && repeat == Some("") {
            c.text(
                46. + used,
                79.,
                crate::tr!("· 下方可设每周重复", "· Repeat weekly"),
                9.,
                W::Regular,
                theme::DIM,
                H::Left,
            );
        }
        let (remove, body) = capsule(
            c,
            41.,
            105.,
            100.,
            22.,
            "task-reminder-skip",
            theme::BTN,
            theme::BTN_HOVER,
        );
        let label = if has_reminder {
            crate::tr!("取消提醒", "Remove reminder")
        } else {
            crate::tr!("暂不提醒", "No reminder")
        };
        body.centered_text(91., 116., label, 10., W::Regular, theme::GRAY, H::Center);
        c.centered_text(
            269.5,
            119.,
            crate::tr!("取消", "Cancel"),
            10.,
            W::Regular,
            theme::GRAY,
            H::Center,
        );
        let cancel = c.hit(248., 108., 43., 22., "task-reminder-cancel");
        let (done, body) = capsule(
            c,
            307.,
            108.,
            63.,
            20.,
            "task-reminder-save",
            Color32::from_rgb(10, 132, 255),
            Color32::from_rgb(35, 150, 255),
        );
        body.centered_text(
            338.5,
            118.,
            crate::tr!("完成", "Done"),
            10.,
            W::Semibold,
            theme::WHITE,
            H::Center,
        );
        if remove.clicked() {
            return Some(PickerAction::Skip);
        }
        if cancel.clicked() {
            return Some(PickerAction::Cancel);
        }
        if done.clicked() {
            self.invalid =
                repeat.is_none_or(str::is_empty) && self.selected() <= Local::now().naive_local();
            if !self.invalid {
                return Some(PickerAction::Save);
            }
        }
        None
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/task_picker.rs"
));
