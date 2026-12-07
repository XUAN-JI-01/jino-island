use super::picker::{Field, SELECTED};
use crate::{
    local_calendar::Draft,
    paint::{self, Card, H},
    theme::{self, W},
};
use chrono::NaiveDate;
use eframe::egui::Color32;

const BLUE: Color32 = Color32::from_rgb(82, 162, 255);
pub(super) enum Action {
    Stay,
    Close,
    Save,
    Delete,
}
#[derive(Clone, Copy)]
enum Control {
    AllDay,
    Reminder(usize),
    Delete,
    Cancel,
    Save,
}
impl Control {
    fn id(self) -> &'static str {
        match self {
            Self::AllDay => "calendar-editor-all-day",
            Self::Delete => "calendar-editor-delete",
            Self::Cancel => "calendar-editor-cancel",
            Self::Save => "calendar-editor-save",
            Self::Reminder(i) => [
                "calendar-editor-reminder-0",
                "calendar-editor-reminder-1",
                "calendar-editor-reminder-2",
                "calendar-editor-reminder-3",
                "calendar-editor-reminder-4",
            ][i],
        }
    }
    #[cfg(all(windows, feature = "sdk-material"))]
    fn role(self) -> crate::material::ControlRole {
        use crate::material::ControlRole as R;
        match self {
            Self::AllDay => R::CalAllDay,
            Self::Reminder(_) => R::CalReminder,
            Self::Delete => R::CalDelete,
            Self::Cancel => R::CalCancel,
            Self::Save => R::CalSave,
        }
    }
}
pub(super) struct Surface {
    liquid: bool,
    native: bool,
}
impl Surface {
    pub(super) fn new(liquid: bool, native: bool) -> Self {
        Self { liquid, native }
    }
    fn button(
        &self,
        c: &Card,
        id: Control,
        at: (f32, f32),
        width: f32,
        text: &str,
        chosen: bool,
    ) -> bool {
        let (x, y) = at;
        let action = matches!(id, Control::Save | Control::Cancel | Control::Delete);
        let primary = matches!(id, Control::Save);
        let height = if action { 22. } else { 21. };
        let base = if primary {
            BLUE
        } else if chosen {
            SELECTED
        } else {
            theme::BTN
        };
        let hover = if primary {
            Color32::from_rgb(110, 180, 255)
        } else {
            theme::BTN_HOVER
        };
        let sheen = if primary || chosen {
            0.55
        } else if action {
            0.16
        } else {
            0.12
        };
        let (response, button) = paint::material_capsule(
            c,
            x,
            y,
            width,
            height,
            id.id(),
            base,
            hover,
            self.liquid.then_some((self.native, sheen, 0.42)),
            #[cfg(all(windows, feature = "sdk-material"))]
            id.role(),
        );
        if self.native && chosen {
            let layers = paint::chrome_mark(c);
            button.fill(
                x,
                y,
                width,
                height,
                height / 2.,
                Color32::from_white_alpha(28),
            );
            paint::chrome_since(c, layers);
        } else if primary && self.liquid {
            let (hover, _) = c.hover_t(&response);
            button.fill(
                x,
                y,
                width,
                height,
                height / 2.,
                paint::alpha(BLUE, 0.42 + 0.16 * hover),
            );
        }
        let size = match id {
            Control::Reminder(_) => 8.4,
            Control::Delete => 9.5,
            _ => 10.,
        };
        let ink = if matches!(id, Control::Delete) {
            theme::RED
        } else if self.liquid && chosen {
            BLUE
        } else {
            theme::WHITE
        };
        button.centered_text(
            x + width / 2.,
            y + height / 2.,
            text,
            size,
            if primary { W::Semibold } else { W::Regular },
            ink,
            H::Center,
        );
        response.clicked()
    }
}
fn reminder_text(value: Option<u32>, all_day: bool) -> &'static str {
    match value {
        None => crate::tr!("不提醒", "None"),
        Some(0) if all_day => crate::tr!("当天 09:00", "At 09:00"),
        Some(0) => crate::tr!("准时", "On time"),
        Some(5) => crate::tr!("提前5分", "5 min early"),
        Some(15) => crate::tr!("提前15分", "15 min early"),
        _ => crate::tr!("提前30分", "30 min early"),
    }
}
pub(super) fn display(
    c: &Card,
    d: &mut Draft,
    day: NaiveDate,
    pin: f32,
    surface: &Surface,
) -> Action {
    let title = if d.uid.is_some() {
        crate::tr!("编辑日程", "Edit event")
    } else {
        crate::tr!("新建日程", "New event")
    };
    c.centered_text(43., 20., title, 13., W::Semibold, theme::WHITE, H::Left);
    let storage = crate::tr!("仅保存在本机", "Saved on this device");
    for (y, opacity) in [(20., 1. - pin), (172., pin)] {
        if opacity > 0. {
            c.faded(opacity)
                .centered_text(370., y, storage, 9., W::Regular, theme::GRAY, H::Right);
        }
    }
    for (label, y) in [
        (crate::tr!("名称", "Title"), 49.),
        (crate::tr!("开始", "Start"), 82.),
        (crate::tr!("结束", "End"), 114.),
        (crate::tr!("提醒", "Alert"), 147.),
    ] {
        c.centered_text(43., y, label, 10., W::Regular, theme::GRAY, H::Left);
    }
    c.fill(86., 38., 284., 23., 6., theme::CARD);
    for y in [71., 103.] {
        c.fill(86., y, 120., 23., 6., theme::CARD);
        if !d.all_day {
            c.fill(214., y, 66., 23., 6., theme::CARD);
        }
    }
    let all_day = if d.all_day {
        crate::tr!("✓ 全天", "✓ All day")
    } else {
        crate::tr!("全天", "All day")
    };
    if surface.button(c, Control::AllDay, (294., 72.), 76., all_day, d.all_day) {
        d.all_day = !d.all_day;
        d.error.clear();
    }
    if d.all_day {
        c.centered_text(
            214.,
            114.,
            crate::tr!("包含结束当天", "Includes end date"),
            8.5,
            W::Regular,
            theme::GRAY,
            H::Left,
        );
    }
    for (date, clock, y) in [
        (Field::StartDate, Field::StartTime, 71.),
        (Field::EndDate, Field::EndTime, 103.),
    ] {
        date.trigger(c, d, day, y);
        if !d.all_day {
            clock.trigger(c, d, day, y);
        }
    }
    const OPTIONS: [Option<u32>; 5] = [None, Some(0), Some(5), Some(15), Some(30)];
    let (count, width, selected) = if d.all_day {
        (2, 126., d.reminder.map(|_| 0))
    } else {
        (5, 54., d.reminder)
    };
    for (index, &choice) in OPTIONS[..count].iter().enumerate() {
        let x = 86. + (width + 3.) * index as f32;
        if surface.button(
            c,
            Control::Reminder(index),
            (x, 136.),
            width,
            reminder_text(choice, d.all_day),
            choice == selected,
        ) {
            d.reminder = choice;
        }
    }
    let (hint, ink) = if d.error.is_empty() {
        (
            crate::tr!("日期 年-月-日 · 时间 时:分", "Date YYYY-MM-DD · Time HH:MM"),
            theme::GRAY,
        )
    } else {
        (d.error.as_str(), theme::RED)
    };
    let available = 284.
        - pin
            * if crate::locale::is_english() {
                92.
            } else {
                68.
            };
    c.centered_text(
        86.,
        172.,
        &c.fit(hint, 9., W::Regular, available),
        9.,
        W::Regular,
        ink,
        H::Left,
    );
    if d.uid.is_some() {
        let caption = if d.confirm_delete {
            crate::tr!("确认删除", "Confirm delete")
        } else {
            crate::tr!("删除日程", "Delete event")
        };
        if surface.button(c, Control::Delete, (43., 188.), 82., caption, false) {
            if d.confirm_delete {
                return Action::Delete;
            }
            d.confirm_delete = true;
        }
    }
    if surface.button(
        c,
        Control::Cancel,
        (224., 188.),
        64.,
        crate::tr!("取消", "Cancel"),
        false,
    ) {
        return Action::Close;
    }
    if surface.button(
        c,
        Control::Save,
        (298., 188.),
        72.,
        crate::tr!("保存到本机", "Save locally"),
        false,
    ) {
        return Action::Save;
    }
    Action::Stay
}
