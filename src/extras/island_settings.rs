use super::{egui, theme, App, Card, Cmd, Color32, Rect, H, W};
pub(super) fn hhmm(m: u32) -> String {
    let (h, mins) = ((m / 60) % 24, m % 60);
    format!("{h:02}:{mins:02}")
}
pub(super) fn setting_button(
    c: &Card,
    x: f32,
    y: f32,
    width: f32,
    name: &str,
    active: bool,
    stable_id: &str,
) -> bool {
    let fill = if active {
        Color32::from_rgb(39, 94, 150)
    } else {
        theme::BTN
    };
    let (hit, skin) = crate::paint::capsule(c, x, y, width, 19., stable_id, fill, theme::BTN_HOVER);
    skin.centered_text(
        x + width / 2.,
        y + 9.5,
        name,
        10.5,
        W::Semibold,
        theme::WHITE,
        H::Center,
    );
    hit.clicked()
}
fn switch(c: &Card, x: f32, y: f32, value: bool, name: &str) -> bool {
    let hit = c.hit(x - 2., y - 2., 38., 24., name);
    let shade = crate::paint::mix(
        if value {
            theme::SIT_GREEN
        } else {
            Color32::from_gray(60)
        },
        theme::WHITE,
        0.08 * c.hover_t(&hit).0,
    );
    c.fill(x, y, 34., 20., 10., shade);
    c.circle(x + if value { 24. } else { 10. }, y + 10., 8., theme::WHITE);
    hit.clicked()
}
fn caption(c: &Card, x: f32, y: f32, text: &str) {
    c.text(x, y, text, 10.5, W::Regular, theme::GRAY, H::Left);
}
fn line_y(row: usize) -> f32 {
    38. + row as f32 * 22.
}
fn dividers(c: &Card) {
    for row in 1..4 {
        c.fill(
            44.,
            line_y(row) - 2.,
            326.,
            1.,
            0.5,
            Color32::from_rgb(28, 28, 31),
        );
    }
}
fn number_field(
    c: &Card,
    area: Rect,
    edit: egui::DragValue,
    id: impl std::hash::Hash,
) -> egui::Response {
    let frame = egui::UiBuilder::new()
        .max_rect(area)
        .style(c.ui.style().clone())
        .layer_id(c.ui.layer_id());
    let mut target = egui::Ui::new(c.ui.ctx().clone(), egui::Id::new(id), frame);
    target.set_clip_rect(c.painter.clip_rect());
    target.set_opacity(c.painter.opacity());
    if !c.live {
        target.disable();
    }
    target.spacing_mut().interact_size = area.size();
    target.spacing_mut().button_padding = egui::vec2(2., 1.);
    let style = target.style_mut();
    style.explanation_tooltips = false;
    style.drag_value_text_style = egui::TextStyle::Body;
    style
        .text_styles
        .insert(egui::TextStyle::Body, c.font(11., W::Bold));
    style.visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    let response = target.put(area, edit.update_while_editing(false));
    crate::quota_ui::bar_tooltip(
        response,
        crate::tr!("点击输入数值", "Click to enter a value").into(),
    )
}
fn step(c: &Card, right: f32, y: f32, edit: egui::DragValue, key: &str) -> (i32, egui::Response) {
    let left = right - 108.;
    let area = c.rect(left + 25., y, 58., 19.);
    let response = number_field(c, area, edit, ("health-number", key));
    let less = setting_button(c, left, y, 25., "−", false, &format!("{key}-minus"));
    let more = setting_button(c, right - 25., y, 25., "+", false, &format!("{key}-plus"));
    (i32::from(more) - i32::from(less), response)
}
impl App {
    fn focus_field(&mut self, r: &egui::Response) {
        self.settings_editing |= r.has_focus();
        if r.gained_focus() {
            self.pending.push(Cmd::Focus);
        }
    }
    fn health_time_page(&mut self, c: &Card) {
        dividers(c);
        let s = &mut self.settings;
        caption(
            c,
            44.,
            line_y(0) + 13.,
            crate::tr!("提醒时段", "Alert Hours"),
        );
        c.text(
            250.,
            line_y(0) + 13.,
            crate::tr!("至", "to"),
            10.5,
            W::Regular,
            theme::GRAY,
            H::Center,
        );
        let mut responses = Vec::with_capacity(4);
        for (i, (field, max)) in [(&mut s.water_start, 23), (&mut s.water_end, 24)]
            .into_iter()
            .enumerate()
        {
            let edit = egui::DragValue::new(field)
                .range(0..=max)
                .custom_formatter(|n, _| format!("{:02}:00", n as u32))
                .custom_parser(|raw| {
                    let input = raw.trim();
                    input
                        .strip_suffix(":00")
                        .or_else(|| input.strip_suffix("：00"))
                        .unwrap_or(input)
                        .parse::<u32>()
                        .ok()
                        .map(f64::from)
                });
            let (delta, hit) = step(
                c,
                if i == 0 { 238. } else { 370. },
                line_y(0),
                edit,
                &format!("hour-{i}"),
            );
            responses.push(hit);
            if delta != 0 {
                *field = (*field as i32 + delta).rem_euclid(24) as u32;
            }
        }
        let y = line_y(1);
        caption(c, 44., y + 13., crate::tr!("午休不提醒", "Pause at Lunch"));
        if switch(c, 336., y - 0.5, s.lunch_rest, "lunch-rest") {
            s.lunch_rest = !s.lunch_rest;
        }
        let lunch = if s.lunch_rest {
            c.clone()
        } else {
            c.faded(0.35).ghost()
        };
        caption(
            &lunch,
            44.,
            line_y(2) + 13.,
            crate::tr!("午休时间", "Lunch Break"),
        );
        lunch.text(
            250.,
            line_y(2) + 13.,
            crate::tr!("至", "to"),
            10.5,
            W::Regular,
            theme::GRAY,
            H::Center,
        );
        for (i, field) in [&mut s.lunch_start, &mut s.lunch_end]
            .into_iter()
            .enumerate()
        {
            let edit = egui::DragValue::new(&mut *field)
                .range(0..=1439)
                .custom_formatter(|n, _| hhmm(n as u32))
                .custom_parser(|raw| {
                    let (h, m) = raw.trim().split_once([':', '：'])?;
                    Some(f64::from(
                        h.parse::<u32>().ok()?.min(23) * 60 + m.parse::<u32>().ok()?.min(59),
                    ))
                });
            let (delta, hit) = step(
                &lunch,
                if i == 0 { 238. } else { 370. },
                line_y(2),
                edit,
                &format!("lunch-{i}"),
            );
            responses.push(hit);
            if delta != 0 {
                *field = (*field as i32 + 15 * delta).rem_euclid(1440) as u32;
            }
        }
        for hit in responses {
            self.focus_field(&hit);
        }
        caption(
            c,
            44.,
            line_y(3) + 13.,
            crate::tr!(
                "喝水和久坐提醒都只在提醒时段内、午休以外弹出",
                "Hydration and stand-up alerts pause during lunch."
            ),
        );
    }
    fn health_choices(&mut self, c: &Card) {
        dividers(c);
        let seated = self.sit_view_t.pos.clamp(0., 1.);
        if seated < 0.99 {
            let fading = c.faded(1. - seated);
            let w = if self.sit_mode {
                fading.ghost()
            } else {
                fading
            };
            let before = self.water.goal_ml;
            let mut liters = before as f32 / 1000.;
            caption(
                &w,
                44.,
                line_y(0) + 13.,
                crate::tr!("每日目标", "Daily Goal"),
            );
            let edit = egui::DragValue::new(&mut liters)
                .range(0.5..=6.)
                .speed(0.25)
                .suffix(" L")
                .min_decimals(1)
                .max_decimals(2);
            let (d, hit) = step(&w, 370., line_y(0), edit, "water-0");
            self.focus_field(&hit);
            self.water.goal_ml =
                ((liters * 1000.).round() as i32 + 250 * d).clamp(500, 6000) as u32;
            if before != self.water.goal_ml {
                self.water.save();
            }
            for (i, title, amount, unit, bounds, increment, id) in [
                (
                    1,
                    crate::tr!("每次记录", "Serving Size"),
                    &mut self.settings.serving_ml,
                    " ml",
                    50..=1000,
                    50,
                    "water-1",
                ),
                (
                    2,
                    crate::tr!("提醒间隔", "Interval"),
                    &mut self.settings.water_minutes,
                    crate::tr!(" 分钟", " min"),
                    5..=180,
                    5,
                    "water-2",
                ),
            ] {
                caption(&w, 44., line_y(i) + 13., title);
                let edit = egui::DragValue::new(&mut *amount)
                    .range(bounds.clone())
                    .suffix(unit)
                    .speed(increment);
                let (d, r) = step(&w, 370., line_y(i), edit, id);
                self.settings_editing |= r.has_focus();
                if r.gained_focus() {
                    self.pending.push(Cmd::Focus);
                }
                *amount =
                    (*amount as i32 + d * increment).clamp(*bounds.start(), *bounds.end()) as u32;
            }
        }
        if seated > 0.01 {
            let fading = c.faded(seated);
            let s = if self.sit_mode {
                fading
            } else {
                fading.ghost()
            };
            caption(
                &s,
                44.,
                line_y(0) + 13.,
                crate::tr!("坐满多久提醒", "Sitting Limit"),
            );
            let edit = egui::DragValue::new(&mut self.settings.sit_minutes)
                .range(15..=180)
                .speed(5.)
                .suffix(crate::tr!(" 分钟", " min"));
            let (delta, hit) = step(&s, 370., line_y(0), edit, "sit");
            self.settings.sit_minutes =
                (self.settings.sit_minutes as i32 + 5 * delta).clamp(15, 180) as u32;
            self.focus_field(&hit);
            caption(
                &s,
                44.,
                line_y(1) + 13.,
                crate::tr!(
                    "专注计时进行中不打扰，专注结束后再提醒",
                    "Alerts resume after the focus timer ends."
                ),
            );
            caption(
                &s,
                44.,
                line_y(2) + 13.,
                crate::tr!(
                    "提醒后常驻，点击确认或起身后重新计时",
                    "Dismiss the alert or stand up to reset the timer."
                ),
            );
        }
        let y = line_y(3);
        let hit = c
            .hit(40., y - 2., 334., 22., "health-time")
            .on_hover_text(crate::tr!(
                "设置提醒时段和午休免打扰",
                "Set alert hours and a quiet lunch break"
            ));
        let hover = c.hover_t(&hit).0;
        if hover > 0. {
            c.fill(
                40.,
                y - 2.,
                334.,
                22.,
                8.,
                Color32::from_white_alpha((14. * hover) as u8),
            );
        }
        caption(c, 44., y + 13., crate::tr!("提醒时段", "Alert Hours"));
        let s = &self.settings;
        let hours = format!("{:02}:00–{:02}:00", s.water_start, s.water_end);
        let summary = if s.lunch_rest {
            crate::tr!("{hours} · 午休 {}–{}","{hours} · Lunch break {}–{}";hhmm(s.lunch_start),hhmm(s.lunch_end))
        } else {
            hours
        };
        c.text(
            356.,
            y + 13.,
            &summary,
            10.5,
            W::Semibold,
            theme::WHITE,
            H::Right,
        );
        c.text(366., y + 13.5, "›", 14., W::Bold, theme::GRAY, H::Center);
        if hit.clicked() {
            self.health_time = true;
        }
    }
    fn island_focus_prefs(&mut self, c: &Card) {
        for (i, (minutes, limit, label)) in [
            (
                &mut self.settings.focus_minutes,
                180,
                crate::tr!("专注", "Focus"),
            ),
            (
                &mut self.settings.rest_minutes,
                60,
                crate::tr!("休息", "Break"),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 53. + 23. * i as f32;
            caption(c, 48., y + 13., label);
            let val = egui::DragValue::new(&mut *minutes)
                .range(1..=limit)
                .suffix(crate::tr!(" 分钟", " min"));
            let r = number_field(c, c.rect(168., y, 76., 19.), val, ("focus-duration", i));
            self.settings_editing |= r.has_focus();
            if r.gained_focus() {
                self.pending.push(Cmd::Focus);
            }
            if setting_button(c, 131., y, 27., "−", false, &format!("focus-minus-{i}")) {
                *minutes = minutes.saturating_sub(1).max(1);
            }
            if setting_button(c, 255., y, 27., "+", false, &format!("focus-plus-{i}")) {
                *minutes = minutes.saturating_add(1).min(limit);
            }
        }
        c.text(
            315.,
            93.,
            crate::tr!("下次生效", "Next session"),
            10.5,
            W::Regular,
            theme::GRAY,
            H::Center,
        );
    }
    pub(crate) fn page_settings(&mut self, c: &Card) {
        let snapshot = |s: &crate::model::Settings| {
            (
                [
                    s.pet,
                    s.minimal,
                    s.system_hud,
                    s.hide_fullscreen,
                    s.lunch_rest,
                    s.notifications,
                    s.system_notify,
                    s.sound,
                ],
                [
                    s.water_start,
                    s.water_end,
                    s.lunch_start,
                    s.lunch_end,
                    s.sit_minutes,
                    s.serving_ml,
                    s.water_minutes,
                    s.focus_minutes,
                    s.rest_minutes,
                ],
            )
        };
        let old = snapshot(&self.settings);
        self.settings_editing = false;
        let help = match self.settings_category {
            0 => crate::tr!("外观与系统", "Appearance and system"),
            2 => crate::tr!(
                "点击分钟数可直接输入，也可用加减微调",
                "Click a duration to type, or use + and −."
            ),
            _ => crate::tr!("通知", "Notifications"),
        };
        if self.settings_category != 1 {
            caption(c, 44., 44., help);
        }
        match self.settings_category {
            1 => {
                if self.health_time {
                    self.health_time_page(c)
                } else {
                    self.health_choices(c)
                }
            }
            2 => self.island_focus_prefs(c),
            0 => {
                let s = &self.settings;
                let entries = [
                    (crate::tr!("吉祥物", "Mascot"), s.pet),
                    (crate::tr!("灵动条", "Strip"), s.minimal),
                    (crate::tr!("系统提示", "System Alerts"), s.system_hud),
                    (
                        crate::tr!("全屏隐藏", "Hide in Full Screen"),
                        s.hide_fullscreen,
                    ),
                ];
                for (index, (name, on)) in entries.into_iter().enumerate() {
                    let label = format!(
                        "{name}  {}",
                        if on {
                            crate::tr!("开", "On")
                        } else {
                            crate::tr!("关", "Off")
                        }
                    );
                    if setting_button(
                        c,
                        42. + 169. * (index % 2) as f32,
                        57. + 27. * (index / 2) as f32,
                        158.,
                        &label,
                        on,
                        &format!("general-{index}"),
                    ) {
                        match index {
                            0 => self.set_pet(!on),
                            1 => self.set_minimal(!on),
                            2 => self.settings.system_hud = !on,
                            _ => self.settings.hide_fullscreen = !on,
                        }
                    }
                }
                caption(
                    c,
                    42.,
                    116.,
                    crate::tr!(
                        "开启后，灵动胶囊可收至灵动条。",
                        "Allow the capsule to collapse to a strip."
                    ),
                );
            }
            _ => {
                let s = &mut self.settings;
                let sound = s.system_notify && s.sound;
                let enabled = if s.notifications {
                    crate::tr!("提醒 · 开", "Alerts · On")
                } else {
                    crate::tr!("提醒 · 关", "Alerts · Off")
                };
                if setting_button(c, 43., 56., 152., enabled, s.notifications, "set-notice") {
                    s.notifications = !s.notifications;
                }
                if setting_button(
                    c,
                    212.,
                    56.,
                    153.,
                    if sound {
                        crate::tr!("声音 · 开", "Sound · On")
                    } else {
                        crate::tr!("声音 · 关", "Sound · Off")
                    },
                    sound,
                    "set-sound",
                ) {
                    s.sound = !sound;
                    s.system_notify |= s.sound;
                }
                let connect = if s.read_notifications {
                    crate::tr!("断开系统通知", "Disconnect Windows")
                } else {
                    crate::tr!("连接系统通知", "Connect Windows")
                };
                if setting_button(
                    c,
                    43.,
                    84.,
                    152.,
                    connect,
                    s.read_notifications,
                    "set-listener",
                ) {
                    self.pending.push(if s.read_notifications {
                        Cmd::DisconnectNotifications
                    } else {
                        Cmd::RequestNotifications
                    });
                }
                caption(
                    c,
                    210.,
                    97.,
                    &c.fit(&self.listener_status, 10.5, W::Regular, 170.),
                );
            }
        }
        if old != snapshot(&self.settings) {
            self.settings.save();
        }
    }
}
