//! Task interactions are resolved against a stable display order before editing the list.
use super::*;
use crate::model::TodoItem;

enum Edit {
    Add,
    Edit(usize),
    Select,
    Alarm(usize),
    Dialog(usize),
    ClearAlarm(usize),
    Remove(usize),
    Toggle(usize),
    OtherDay(u8),
}
fn strip<'a>(
    c: &Card<'a>,
    x: f32,
    w: f32,
    id: &str,
    glass: bool,
    active: bool,
) -> (egui::Response, Card<'a>) {
    let surface = if active { c.clone() } else { c.faded(0.45) };
    if glass {
        paint::glass_capsule(
            &surface,
            x,
            96.,
            w,
            26.,
            id,
            if active { 0.16 } else { 0.05 },
            0.42,
        )
    } else {
        capsule(
            &surface,
            x,
            96.,
            w,
            26.,
            id,
            theme::BTN,
            if active { theme::BTN_HOVER } else { theme::BTN },
        )
    }
}
fn editor_slot(c: &Card, editing: bool) {
    c.fill(203., 36., 167., 20., 7., Color32::from_rgb(34, 34, 38));
    c.stroke(203., 36., 167., 20., 7., 1., paint::alpha(theme::BLUE, 0.7));
    if editing {
        paint::pencil(c, 212., 46., 9., theme::BLUE);
    } else {
        paint::plus(c, 212., 46., 5., theme::BLUE, Color32::BLACK);
    }
}
fn task_row(
    c: &Card,
    item: &TodoItem,
    index: usize,
    y: f32,
    today: &str,
    choosing: bool,
) -> Option<Edit> {
    let scheduled = item.scheduled_on(today);
    let checked = item.done_for(today);
    let hit = c.hit(
        202.,
        y - 10.,
        169.,
        20.,
        ("todo", index, item.text.as_str()),
    );
    let hover = c.hover_t(&hit).0;
    let check = c.ui.ctx().animate_bool_with_time(
        egui::Id::new(("todo-check", item.text.as_str())),
        checked,
        0.28,
    );
    let row = if scheduled { c.clone() } else { c.faded(0.45) };
    if hover > 0.01 {
        c.fill(
            202.,
            y - 10.,
            169.,
            20.,
            7.,
            Color32::from_white_alpha((12. * hover) as u8),
        );
    }
    if choosing {
        paint::pencil(c, 212., y, 10., theme::BLUE);
    } else {
        row.ring(
            212.,
            y,
            5.2,
            1.3,
            paint::alpha(Color32::from_gray(120), 1. - check),
        );
        if check > 0. {
            c.circle(
                212.,
                y,
                6. * anim::ease_out_cubic(check.min(1.) / 0.6).min(1.),
                theme::GREEN,
            );
            paint::check(
                c,
                212.,
                y,
                6.,
                smoothstep(0.3, 1., check),
                1.4,
                Color32::BLACK,
            );
        }
    }
    let tag = crate::model::repeat_tag(item.repeat);
    let available = if tag.is_empty() {
        104.
    } else {
        98. - c.text_w(&tag, size::TINY, W::Regular)
    };
    let width = row.text(
        223.,
        y + 3.8,
        &c.fit(&item.text, size::BODY, W::Regular, available),
        size::BODY,
        W::Regular,
        mix(Color32::from_gray(235), Color32::from_gray(110), check),
        H::Left,
    );
    if !tag.is_empty() {
        row.text(
            228. + width,
            y + 3.2,
            &tag,
            size::TINY,
            W::Regular,
            if scheduled { theme::BLUE } else { theme::GRAY },
            H::Left,
        );
    }
    if check > 0. {
        c.fill(
            223.,
            y + 0.2,
            width * smoothstep(0.2, 1., check),
            1.,
            0.5,
            Color32::from_gray(110),
        );
    }
    if hit.hovered() {
        let mut tip = item.text.clone();
        if item.is_repeating() {
            tip.push('\n');
            tip.push_str(&crate::model::repeat_label(item.repeat));
            if !scheduled {
                tip.push_str(crate::tr!(" · 今天不用做", " · Not due today"));
            }
        }
        if let Some(due) = item.reminder_text() {
            tip.push_str(&crate::tr!("\n提醒：{due}","\nReminder: {due}";));
        }
        hit.clone().on_hover_text(tip);
    }
    if choosing {
        c.text(
            366.,
            y + 3.8,
            crate::tr!("修改", "Edit"),
            size::TINY,
            W::Regular,
            theme::BLUE,
            H::Right,
        );
        return hit.clicked().then_some(Edit::Edit(index));
    }
    let delete = c
        .hit(353., y - 9., 17., 18., ("todo-delete", index))
        .on_hover_text(crate::tr!("删除待办", "Delete task"));
    paint::close(c, 361.5, y, 2.4, theme::GRAY);
    let alarm = c.hit(333., y - 9., 18., 18., ("todo-reminder", index));
    let ink = if alarm.hovered() || item.due.is_some() {
        theme::BLUE
    } else {
        theme::GRAY
    };
    c.ring(342., y, 4.7, 1.1, ink);
    c.path(&[(342., y - 2.5), (342., y), (344.3, y + 1.)], 1.1, ink);
    if alarm.hovered() {
        alarm.clone().on_hover_text(
            item.reminder_text()
                .map(|due| crate::tr!("提醒：{due} · 点击修改","Reminder: {due} · Click to edit";))
                .unwrap_or_else(|| {
                    crate::tr!(
                        "设置提醒与每周重复（可选）",
                        "Set a reminder and weekly repeat (optional)"
                    )
                    .into()
                }),
        );
    }
    let mut menu = None;
    hit.context_menu(|ui| {
        for (action, caption) in [
            (
                Edit::Dialog(index),
                crate::tr!("编辑与提醒…", "Edit task and reminder…"),
            ),
            (
                Edit::ClearAlarm(index),
                crate::tr!("取消提醒", "Remove reminder"),
            ),
        ] {
            if ui.button(caption).clicked() {
                menu = Some(action);
                ui.close_menu();
            }
        }
    });
    if delete.clicked() {
        Some(Edit::Remove(index))
    } else if alarm.clicked() {
        Some(Edit::Alarm(index))
    } else if menu.is_some() {
        menu
    } else if hit.clicked() && !scheduled {
        Some(Edit::OtherDay(item.repeat))
    } else if hit.clicked() && !hit.double_clicked() {
        Some(Edit::Toggle(index))
    } else {
        None
    }
}
impl App {
    pub(crate) fn toggle_task(&mut self, index: usize, today: &str) {
        let item = &mut self.todos.items[index];
        let celebrating = !item.done_for(today);
        item.toggle(today);
        self.todos.save();
        if celebrating {
            self.todo_pop.vel += 5.;
            self.react_face(75);
            self.pet.react(crate::extras::PetState::Happy);
        } else {
            self.react_face(crate::app::feedback::Action::Undo as usize);
        }
    }

    pub(crate) fn page_todo(&mut self, c: &Card, env: &Env, _commands: &mut Vec<Cmd>) {
        let order = self.todos.display_order(&env.today);
        let count = order.len();
        let (done, total) = self.todos.progress(&env.today);
        if total > 0 {
            c.fill(42.,83.,131.,3.,1.5,theme::TRACK);
            if done > 0 { c.fill(42.,83.,131.*done as f32/total as f32,3.,1.5,theme::GREEN); }
        }
        let counter = c.scaled(60., 50., 1. + 0.25 * self.todo_pop.pos.abs().min(0.4));
        let width = counter.text(
            42.,
            61.,
            &done.to_string(),
            size::HERO,
            W::Bold,
            if done > 0 && done == total {
                theme::GREEN
            } else {
                theme::WHITE
            },
            H::Left,
        );
        counter.text(
            42. + width,
            61.,
            &format!("/{total}"),
            17.,
            W::Regular,
            theme::GRAY,
            H::Left,
        );
        let upcoming = order.iter().map(|&i| &self.todos.items[i])
            .find(|item| item.scheduled_on(&env.today) && !item.done_for(&env.today));
        let caption = upcoming.map_or_else(|| {
            if total == 0 { crate::tr!("今天没有待办", "Nothing due today").to_owned() }
            else { crate::tr!("今日清单已完成", "All done today").to_owned() }
        }, |item| crate::tr!("下一项 · {}", "Next · {}";item.text));
        c.text(
            42.,
            77.,
            &c.fit(&caption, size::SMALL, W::Regular, 135.),
            size::SMALL,
            W::Regular,
            theme::GRAY,
            H::Left,
        );
        let glass = self.glassy();
        let draft = self.editing.is_some() || self.adding;
        let can_edit = count > 0 && !draft;
        let (add, add_card) = strip(c, 41., 74., "t-add", glass, true);
        paint::plus(&add_card, 56., 109., 6.2, theme::WHITE, Color32::BLACK);
        add_card.text(
            67.,
            112.5,
            crate::tr!("加一个", "Add"),
            size::BODY,
            W::Regular,
            theme::WHITE,
            H::Left,
        );
        let (edit, edit_card) = strip(c, 121., 68., "t-edit", glass, can_edit);
        if self.todo_choosing {
            paint::close(&edit_card, 135., 109., 3.5, theme::WHITE);
        } else {
            paint::pencil(&edit_card, 135., 109., 11., theme::WHITE);
        }
        edit_card.text(
            145.,
            112.5,
            if self.todo_choosing {
                crate::tr!("取消", "Cancel")
            } else {
                crate::tr!("改一下", "Edit")
            },
            size::BODY,
            W::Regular,
            theme::WHITE,
            H::Left,
        );
        if glass {
            paint::glass_chip(c, 196., 31., 181., 93., 12., 0.05);
        } else {
        }
        let mut action = None;
        if count == 0 && !draft {
            paint::checklist(
                c,
                286.5,
                64.,
                32.,
                Color32::from_gray(150),
                Color32::from_rgb(52, 54, 58),
            );
            c.text(
                286.5,
                99.,
                crate::tr!("今天还没有安排", "No tasks today"),
                size::SMALL,
                W::Regular,
                theme::GRAY,
                H::Center,
            );
        } else {
            let offset = usize::from(draft);
            if draft {
                editor_slot(c, self.editing.is_some());
            }
            let mut shown = 0;
            let first = self.todo_first.min(count.saturating_sub(1));
            let shift=if draft {0.} else {c.scroll_lead("tasks",first,19.)};
            for (slot, &idx) in order[first..]
                .iter()
                .filter(|&&i| Some(i) != self.editing)
                .take(3 - offset)
                .enumerate()
            {
                let y = 46. + 22. * (slot + offset) as f32 + shift;
                if let Some(cmd) = task_row(
                    c,
                    &self.todos.items[idx],
                    idx,
                    y,
                    &env.today,
                    self.todo_choosing,
                ) {
                    action = Some(cmd);
                }
                shown += 1;
            }
            let outside = count > shown + usize::from(self.editing.is_some());
            if self.todo_choosing {
                c.text(
                    370.,
                    120.,
                    if outside {
                        crate::tr!("点选修改 · 滚轮查看", "Click to edit · Scroll to see more")
                    } else {
                        crate::tr!("点击要修改的事项", "Click a task to edit it")
                    },
                    size::TINY,
                    W::Regular,
                    theme::GRAY,
                    H::Right,
                );
            } else if outside {
                c.text(
                    370.,
                    120.,
                    &crate::tr!("共 {count} 项 · 滚轮查看","{count} total · Scroll for more";),
                    size::TINY,
                    W::Regular,
                    theme::DIM,
                    H::Right,
                );
            }
        }
        if add.clicked() {
            action = Some(Edit::Add);
        } else if can_edit && edit.clicked() {
            action = Some(if count == 1 {
                Edit::Edit(order[0])
            } else {
                Edit::Select
            });
        }
        if let Some(cmd) = action {
            self.apply_task_action(cmd, &env.today);
        }
    }
    fn apply_task_action(&mut self, action: Edit, today: &str) {
        match action {
 Edit::Add=>{self.adding=true;self.editing=None;self.todo_choosing=false;self.todo_first=0;self.todo_input_focused=false;self.buf.clear();}
 Edit::Edit(idx)=>{self.adding=false;self.editing=Some(idx);self.todo_choosing=false;self.todo_input_focused=false;self.buf.clone_from(&self.todos.items[idx].text);}
 Edit::Select=>{self.todo_choosing=!self.todo_choosing;if self.todo_choosing{self.pending.push(Cmd::Focus);}}
 Edit::Alarm(i)=>self.open_task_reminder(i),Edit::Dialog(i)=>self.open_task_dialog(i),
 Edit::ClearAlarm(i)=>{self.todos.items[i].due=None;self.todos.save();}
 Edit::Remove(i)=>{self.todos.items.remove(i);self.feedback(crate::app::feedback::Action::Delete);if let Some(edit)=self.editing.as_mut(){if *edit>i{*edit-=1;}}self.todo_first=self.todo_first.min(self.todos.items.len().saturating_sub(3));self.todos.save();}
 Edit::OtherDay(days)=>self.say(crate::tr!("{repeat}的待办，今天不用做","Not due today ({repeat})";repeat=crate::model::repeat_label(days))),
 Edit::Toggle(i)=>self.toggle_task(i,today),
 }
    }
}
