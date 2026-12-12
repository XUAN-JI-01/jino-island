//! Local calendar edits are committed before the editor dismisses its draft.
use crate::{
    app::{App, Cmd, CALENDAR_PAGE},
    local_calendar::{self, Draft},
    paint::Card,
    theme::{self, W},
};
use chrono::Local;
use eframe::egui;

mod form;
mod import;
mod picker;
pub(crate) use picker::Picker;

impl App {
    pub(crate) fn open_calendar_editor(&mut self, uid: Option<&str>) {
        let calendar = &self.calendar;
        let existing = uid.and_then(|id| calendar.local.iter().find(|entry| entry.event.uid == id));
        let draft = existing.map_or_else(
            || {
                let selected = if calendar.agenda {
                    Local::now().date_naive().max(calendar.view.month)
                } else {
                    calendar.view.day
                };
                Draft::new(selected)
            },
            Draft::edit,
        );
        self.show_page(CALENDAR_PAGE);
        self.calendar.draft = Some(draft);
    }
    fn clear_editor_alerts(&mut self, uid: &str) {
        let matches = |a: &crate::extras::Alert| {
            a.meeting
                .as_ref()
                .is_some_and(|(event, _)| event.uid == uid)
        };
        self.alerts.retain(|a| !matches(a));
        if self.notice.as_ref().is_some_and(matches) {
            self.notice = None;
        }
    }
    pub(crate) fn save_calendar_editor(&mut self) {
        let Some(draft) = self.calendar.draft.as_mut() else {
            return;
        };
        if !self.calendar.local_error.is_empty() {
            draft.error.clone_from(&self.calendar.local_error);
            return;
        }
        let value = match draft.entry() {
            Ok(value) => value,
            Err(message) => {
                draft.error = message;
                return;
            }
        };
        let event = value.event.clone();
        let entries = &mut self.calendar.local;
        let prior = entries.iter().position(|row| row.event.uid == event.uid);
        let index = prior.unwrap_or(entries.len());
        let reset = prior.is_some_and(|i| {
            entries[i].event.start != event.start || entries[i].reminder != value.reminder
        });
        let previous = if prior.is_some() {
            Some(std::mem::replace(&mut entries[index], value))
        } else {
            entries.push(value);
            None
        };
        if let Err(problem) = local_calendar::save(entries) {
            if let Some(original) = previous {
                entries[index] = original;
            } else {
                entries.pop();
            }
            draft.error = problem;
            return;
        }
        if reset {
            if let Some(previous) = previous {
                self.mail
                    .fired
                    .remove(&crate::calendar::dedupe_key(&previous.event));
            }
            self.mail.fired.remove(&crate::calendar::dedupe_key(&event));
        }
        self.feedback(crate::app::feedback::Action::Save);
        self.clear_editor_alerts(&event.uid);
        self.calendar.draft = None;
        self.open_calendar(Some(event));
    }
    fn delete_calendar_editor(&mut self) {
        let Some(draft) = &mut self.calendar.draft else {
            return;
        };
        if !self.calendar.local_error.is_empty() {
            draft.error.clone_from(&self.calendar.local_error);
            return;
        }
        let Some(index) = self
            .calendar
            .local
            .iter()
            .position(|e| Some(&e.event.uid) == draft.uid.as_ref())
        else {
            return;
        };
        let old = self.calendar.local.remove(index);
        if let Err(message) = local_calendar::save(&self.calendar.local) {
            self.calendar.local.insert(index, old);
            draft.error = message;
            return;
        }
        self.mail
            .fired
            .remove(&crate::calendar::dedupe_key(&old.event));
        self.feedback(crate::app::feedback::Action::Delete);
        self.clear_editor_alerts(&old.event.uid);
        self.calendar.draft = None;
        self.calendar.view.focus = None;
    }
    pub(crate) fn draw_calendar_editor(&mut self, card: &Card) {
        let surface = form::Surface::new(self.glassy(), self.glass_controls_ready());
        let day = self.calendar.view.day;
        let Some(draft) = &mut self.calendar.draft else {
            return;
        };
        if let Some(mut picker) = draft.picker.take() {
            if picker.display(card, draft) {
                draft.picker = Some(picker);
            }
            card.ui
                .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            return;
        }
        match form::display(card, draft, day, self.hold_slot, &surface) {
            form::Action::Stay => {}
            form::Action::Close => self.calendar.draft = None,
            form::Action::Save => self.save_calendar_editor(),
            form::Action::Delete => self.delete_calendar_editor(),
        }
    }
    pub(crate) fn calendar_editor_inputs(
        &mut self,
        ui: &mut egui::Ui,
        origin: egui::Pos2,
        cmds: &mut Vec<Cmd>,
    ) {
        let Some(draft) = self.calendar.draft.as_mut().filter(|d| d.picker.is_none()) else {
            return;
        };
        let mut field = |content: &mut String, id: &str, x, y, w| {
            let box_rect = egui::Rect::from_min_size(origin + egui::vec2(x, y), egui::vec2(w, 19.));
            let input = egui::TextEdit::singleline(content)
                .font(theme::font(11., W::Regular))
                .id(egui::Id::new(id))
                .text_color(theme::WHITE)
                .margin(egui::Margin::ZERO)
                .frame(false);
            ui.put(box_rect, input)
        };
        let name = field(&mut draft.title, "calendar-local-title", 92., 41., 272.);
        for (text, id, y) in [
            (&mut draft.start_date, "calendar-local-start-date", 74.),
            (&mut draft.end_date, "calendar-local-end-date", 106.),
        ] {
            field(text, id, 92., y, 86.);
        }
        if !draft.all_day {
            for (text, id, y) in [
                (&mut draft.start_time, "calendar-local-start-time", 74.),
                (&mut draft.end_time, "calendar-local-end-time", 106.),
            ] {
                field(text, id, 220., y, 36.);
            }
        }
        if draft.focused {
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.save_calendar_editor();
            }
        } else {
            draft.focused = true;
            name.request_focus();
            cmds.push(Cmd::Focus);
        }
    }
}
