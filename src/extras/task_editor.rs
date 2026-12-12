use super::{egui, parse_due, setting_button, size, theme, App, Card, Cmd, Rect, H, W};
use crate::app::TODO_PAGE;
use crate::model::{repeat_label, weekday_names, REPEAT_ALL};
use crate::task_picker::{PickerAction, ReminderPicker};

pub(crate) struct TaskDraft {
    index: usize,
    original: String,
    text: String,
    due: String,
    error: String,
    focused: bool,
    reminder_only: bool,
    pub(crate) repeat: u8,
    pub(crate) picker: ReminderPicker,
}
impl TaskDraft {
    fn toggle_every_day(&mut self) {
        self.repeat = if self.repeat == REPEAT_ALL {
            0
        } else {
            REPEAT_ALL
        };
    }
    fn reminder_label(&self) -> std::borrow::Cow<'_, str> {
        match (self.due.is_empty(), self.repeat) {
            (true, _) => crate::tr!("点击选择时间", "Choose a time").into(),
            (_, 0) => self.due.as_str().into(),
            _ => format!(
                "{} {}",
                repeat_label(self.repeat),
                self.due.get(11..16).unwrap_or(&self.due)
            )
            .into(),
        }
    }
    fn weekdays(&mut self, c: &Card, x: f32, y: f32, width: f32, height: f32, pitch: f32) {
        for (day, name) in weekday_names().iter().enumerate() {
            let bit = 1u8 << day;
            let selected = self.repeat & bit != 0;
            let left = x + pitch * day as f32;
            let (response, skin) = crate::paint::capsule(
                c,
                left,
                y,
                width,
                height,
                &format!("task-repeat-{day}"),
                if selected {
                    Color32::from_rgb(39, 94, 150)
                } else {
                    theme::BTN
                },
                theme::BTN_HOVER,
            );
            skin.centered_text(
                left + width / 2.,
                y + height / 2.,
                name,
                if height < 18. { 9.5 } else { 10.5 },
                W::Semibold,
                if selected { theme::WHITE } else { theme::GRAY },
                H::Center,
            );
            if response
                .on_hover_text(crate::tr!("每周{name}","Every {name}";))
                .clicked()
            {
                self.repeat ^= bit;
                self.error.clear();
            }
        }
    }
}
use egui::Color32;

impl App {
    pub(crate) fn open_task_dialog(&mut self, index: usize) {
        self.begin_task_edit(index, false);
    }
    pub(crate) fn open_task_reminder(&mut self, index: usize) {
        self.begin_task_edit(index, true);
    }
    fn begin_task_edit(&mut self, index: usize, reminder_only: bool) {
        self.todo_choosing = false;
        let Some(item) = self.todos.items.get(index) else {
            return;
        };
        let mut picker = ReminderPicker::new(item.due.as_deref());
        if reminder_only {
            picker.show();
        }
        let draft = TaskDraft {
            index,
            original: item.text.clone(),
            text: item.text.clone(),
            due: item.due.as_deref().unwrap_or("").to_owned(),
            error: String::new(),
            focused: false,
            repeat: item.repeat,
            picker,
            reminder_only,
        };
        self.show_page(TODO_PAGE);
        self.task_dialog = Some(draft);
    }
    pub(crate) fn draw_task_editor(&mut self, c: &Card) {
        let Some(d) = self.task_dialog.as_mut() else {
            return;
        };
        if d.picker.open {
            self.reminder_picker(c);
            return;
        }
        let reminder = d.reminder_only;
        let heading = if reminder {
            crate::tr!("设置提醒", "Set Reminder")
        } else {
            crate::tr!("编辑待办", "Edit Task")
        };
        let name = if reminder {
            crate::tr!("待办", "Task")
        } else {
            crate::tr!("内容", "Task")
        };
        c.text(
            15.,
            25.,
            heading,
            size::TITLE,
            W::Bold,
            theme::WHITE,
            H::Left,
        );
        for (label, y) in [
            (name, 48.),
            (crate::tr!("提醒", "Alert"), 72.),
            (crate::tr!("重复", "Repeat"), 95.),
        ] {
            c.text(43., y, label, 10.5, W::Regular, theme::GRAY, H::Left);
        }
        c.fill(91., 33., 275., 20., 6., theme::CARD);
        if reminder {
            c.text(
                97.,
                47.,
                &c.fit(&d.text, 11.5, W::Regular, 260.),
                11.5,
                W::Regular,
                theme::WHITE,
                H::Left,
            );
        }
        if setting_button(
            c,
            91.,
            58.,
            275.,
            &d.reminder_label(),
            false,
            "task-select-reminder",
        ) {
            d.picker.show();
        }
        d.weekdays(c, 91., 81., 25., 19., 28.);
        let quick = if d.repeat == REPEAT_ALL {
            crate::tr!("不重复", "No Repeat")
        } else {
            crate::tr!("每天", "Daily")
        };
        if setting_button(c, 289., 81., 77., quick, false, "task-repeat-all") {
            d.toggle_every_day();
        }
        let summary = if d.error.is_empty() {
            if d.repeat == 0 {
                crate::tr!("只做一次", "Once").to_owned()
            } else {
                repeat_label(d.repeat)
            }
        } else {
            d.error.clone()
        };
        c.text(
            43.,
            117.,
            &c.fit(
                &summary,
                10.5,
                W::Regular,
                if reminder { 140. } else { 154. },
            ),
            10.5,
            if d.error.is_empty() {
                W::Regular
            } else {
                W::Semibold
            },
            if d.error.is_empty() {
                theme::GRAY
            } else {
                theme::RED
            },
            H::Left,
        );
        if reminder {
            let existing = self
                .todos
                .items
                .get(d.index)
                .is_some_and(|t| t.due.is_some());
            let clear = match (existing, d.repeat) {
                (true, _) => crate::tr!("取消提醒", "Clear Alert"),
                (_, 0) => crate::tr!("暂不提醒", "Skip"),
                _ => crate::tr!("只设重复", "Repeat Only"),
            };
            if setting_button(c, 188., 104., 88., clear, false, "task-reminder-skip") {
                d.due.clear();
                self.save_task_editor();
                return;
            }
            if setting_button(
                c,
                286.,
                104.,
                80.,
                crate::tr!("选择时间", "Pick Time"),
                true,
                "task-save",
            ) {
                d.picker.show();
            }
        } else {
            if setting_button(
                c,
                202.,
                104.,
                74.,
                crate::tr!("取消", "Cancel"),
                false,
                "task-cancel",
            ) {
                self.task_dialog = None;
                return;
            }
            if setting_button(
                c,
                286.,
                104.,
                80.,
                crate::tr!("保存", "Save"),
                true,
                "task-save",
            ) {
                self.save_task_editor();
            }
        }
    }
    pub(crate) fn task_editor_inputs(
        &mut self,
        ui: &mut egui::Ui,
        origin: egui::Pos2,
        commands: &mut Vec<Cmd>,
    ) {
        let Some(d) = self
            .task_dialog
            .as_mut()
            .filter(|d| !d.reminder_only && !d.picker.open)
        else {
            return;
        };
        let box_rect = Rect::from_min_size(origin + egui::vec2(97., 35.), egui::vec2(260., 17.));
        let edit = egui::TextEdit::singleline(&mut d.text)
            .font(theme::font(11.5, W::Regular))
            .frame(false)
            .id(egui::Id::new("task-name-edit"))
            .vertical_align(egui::Align::Center);
        let response = ui.put(box_rect, edit);
        if !std::mem::replace(&mut d.focused, true) {
            response.request_focus();
            commands.push(Cmd::Focus);
        } else if ui.input(|state| state.key_pressed(egui::Key::Enter)) {
            self.save_task_editor();
        }
    }
    fn reminder_picker(&mut self, c: &Card) {
        let Some(d) = &mut self.task_dialog else {
            return;
        };
        let removable = self
            .todos
            .items
            .get(d.index)
            .is_some_and(|task| task.due.is_some());
        let en = crate::locale::is_english();
        let title = crate::tr!("待办", "Task");
        let second = if en {
            20. + c.text_w(title, size::TITLE, W::Bold)
        } else {
            44.
        };
        c.text(15., 25., title, size::TITLE, W::Bold, theme::WHITE, H::Left);
        c.text(
            second,
            25.,
            crate::tr!("清单", "List"),
            size::TITLE,
            W::Bold,
            theme::GREEN,
            H::Left,
        );
        let (done, total) = self.todos.progress(&self.today);
        c.text(
            42.,
            61.,
            &format!("{done}/{total}"),
            29.,
            W::Bold,
            theme::WHITE,
            H::Left,
        );
        d.picker.repeat_note = Some(if d.repeat == 0 {
            String::new()
        } else {
            crate::tr!("{} · 到点提醒","{} · Alert at start";repeat_label(d.repeat))
        });
        let action = d.picker.draw(c, &d.text, removable);
        if std::mem::take(&mut d.picker.focus) {
            self.pending.push(Cmd::Focus);
        }
        d.weekdays(
            c,
            41.,
            84.,
            if en { 24. } else { 17. },
            16.,
            if en { 26.5 } else { 19.5 },
        );
        let Some(action) = action else {
            return;
        };
        d.picker.open = false;
        match action {
            PickerAction::Cancel => {
                if d.reminder_only {
                    self.task_dialog = None;
                }
                return;
            }
            PickerAction::Skip => d.due.clear(),
            PickerAction::Save => d.due = d.picker.due(),
        }
        if d.reminder_only {
            self.save_task_editor();
        }
    }
    fn save_task_editor(&mut self) {
        let Some(d) = self.task_dialog.as_mut() else {
            return;
        };
        let text = d.text.trim();
        if text.is_empty() {
            d.error = crate::tr!("请填写任务内容", "Enter a task.").into();
            return;
        }
        let due = if d.due.trim().is_empty() {
            None
        } else {
            let Some(valid) = parse_due(&d.due, &self.today) else {
                d.error = crate::tr!(
                    "时间格式应为 18:30 或完整日期时间",
                    "Use 18:30 or a full date and time."
                )
                .into();
                return;
            };
            Some(valid)
        };
        let Some(item) = self
            .todos
            .items
            .get_mut(d.index)
            .filter(|item| item.text == d.original)
        else {
            d.error = crate::tr!(
                "任务已变化，请取消后重新打开",
                "This task changed. Close and reopen it."
            )
            .into();
            return;
        };
        if std::mem::replace(&mut item.repeat, d.repeat) != d.repeat {
            item.done_on = None;
        }
        item.text = text.into();
        item.due = due;
        item.reminded_on = None;
        item.reminded = false;
        self.todos.save();
        self.feedback(crate::app::feedback::Action::Save);
        self.task_dialog = None;
        self.say(crate::tr!("待办已保存", "Task saved"));
    }
}
