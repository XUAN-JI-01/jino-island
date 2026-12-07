use super::notice_types::{bluetooth_hud_status, bluetooth_notice_content, network_hud_text};
use super::signals::{device_icon, messenger_icon, notice_icon};
use super::{
    size, theme, Alert, AlertSource, App, Card, Cmd, Color32, HealthReminder, Rect, SystemHud, H, W,
};
use super::{HUD_TRACK_W, HUD_TRACK_X, HUD_W, KEYBOARD_HUD_WIDTH};
use crate::app::{BAR_H, FOCUS_PAGE, TODO_PAGE};

fn fitted(
    c: &Card,
    x: f32,
    y: f32,
    width: f32,
    text: &str,
    points: f32,
    weight: W,
    color: Color32,
    align: H,
) {
    c.centered_text(
        x,
        y,
        &c.fit(text, points, weight, width),
        points,
        weight,
        color,
        align,
    );
}
fn two_lines(c: &Card, x: f32, width: f32, title: &str, message: &str) {
    fitted(
        c,
        x,
        14.,
        width,
        title,
        11.,
        W::Semibold,
        theme::WHITE,
        H::Left,
    );
    fitted(
        c,
        x,
        30.,
        width,
        message,
        10.5,
        W::Regular,
        theme::GRAY,
        H::Left,
    );
}
pub(super) fn notice_button(c: &Card, x: f32, y: f32, width: f32, label: &str, id: &str) -> bool {
    let Some(area) = c.edge_control(x, y, width, 20.) else {
        return false;
    };
    let (response, surface) = crate::paint::capsule(
        &area,
        x,
        y,
        width,
        20.,
        id,
        Color32::from_gray(35),
        theme::BTN_HOVER,
    );
    surface.centered_text(
        x + width * 0.5,
        y + 10.,
        label,
        10.5,
        W::Semibold,
        theme::WHITE,
        H::Center,
    );
    response.clicked()
}
fn meeting_action(c: &Card, x: f32, text: &str, key: &str, level: u8, hint: &str) -> bool {
    let (response, skin) = crate::paint::capsule(
        c,
        x,
        98.,
        72.,
        24.,
        key,
        Color32::from_gray(level),
        Color32::from_gray(level + 14),
    );
    skin.centered_text(
        x + 36.,
        110.,
        text,
        10.5,
        W::Semibold,
        theme::WHITE,
        H::Center,
    );
    if hint.is_empty() {
        response.clicked()
    } else {
        response.on_hover_text(hint).clicked()
    }
}
fn bluetooth_hud(c: &Card, notice: &Alert) {
    let (name, raw, battery) = bluetooth_notice_content(&notice.body);
    let state = bluetooth_hud_status(raw);
    let light = match (raw, battery) {
        ("已连接", _) => Color32::from_rgb(10, 132, 255),
        ("已断开", _) | (_, None) => Color32::from_gray(95),
        (_, Some(n)) => crate::bluetooth_ui::level_color(n),
    };
    c.circle(24., 24., 10.5, light);
    device_icon(
        c,
        notice
            .bluetooth
            .map_or(crate::bt::DeviceKind::Other, |b| b.0),
        17.,
        17.,
        14.,
    );
    let right = HUD_W - 14.;
    let until = if let Some(level) = battery {
        let label = format!("{level}%");
        let left = right - c.text_w(&label, 10.5, W::Semibold) - 22.;
        let edge = Color32::from_gray(175);
        c.stroke(left, 20., 15., 8., 2., 1., edge);
        c.fill(left + 15.5, 22.5, 2., 3., 1., edge);
        if level > 0 {
            c.fill(
                left + 2.,
                22.,
                11. * f32::from(level) / 100.,
                4.,
                1.,
                crate::bluetooth_ui::level_color(level),
            );
        }
        c.centered_text(
            right,
            24.,
            &label,
            10.5,
            W::Semibold,
            theme::WHITE,
            H::Right,
        );
        left - 8.
    } else {
        right
    };
    let label = if notice.body == "已断开连接" {
        notice.display_title()
    } else {
        name
    };
    fitted(
        c,
        41.,
        24.,
        (until - 46. - c.text_w(state, 10.5, W::Regular)).max(8.),
        label,
        11.,
        W::Semibold,
        theme::WHITE,
        H::Left,
    );
    c.centered_text(until, 24., state, 10.5, W::Regular, theme::GRAY, H::Right);
}
impl App {
    pub(crate) fn draw_notice(
        &mut self,
        card: &Card,
        panel: Rect,
        notice: &Alert,
        commands: &mut Vec<Cmd>,
    ) {
        let view = card.clipped(0., 0., panel.width(), panel.height());
        if let AlertSource::MailCode(account, uid) = &notice.source {
            self.draw_code(&view, account, *uid, commands);
            return;
        }
        if let Some(client) = notice.messenger() {
            messenger_icon(&view, 22., 22., client);
            view.circle(31., 14., 2.6, Color32::from_rgb(255, 72, 72));
            two_lines(
                &view,
                44.,
                154.,
                notice.display_title(),
                &notice.display_body(),
            );
            if notice_button(
                &view,
                206.,
                12.,
                52.,
                crate::tr!("查看", "View"),
                "messenger-view",
            ) {
                commands.push(Cmd::ViewMessenger(
                    notice.unread.unwrap_or_else(|| self.latest_unread(client)),
                ));
            }
            if notice_button(
                &view,
                265.,
                12.,
                52.,
                crate::tr!("关闭", "Dismiss"),
                "messenger-dismiss",
            ) {
                if let Some(unread) = notice.unread.filter(|_| client.adapter().dismiss_unread) {
                    self.discard_unread(unread);
                }
                self.dismiss_banner();
            }
        } else if notice.source != AlertSource::Internal {
            two_lines(&view, 16., 198., &notice.title, &notice.body);
            crate::paint::bell(
                &view,
                310.,
                22.,
                theme::GRAY,
                crate::paint::bell_swing(self.t - notice.at),
            );
            view.circle(314., 17.5, 2., Color32::from_rgb(255, 72, 72));
            if notice_button(
                &view,
                226.,
                12.,
                60.,
                crate::tr!("关闭", "Dismiss"),
                "external-dismiss",
            ) {
                self.dismiss_banner();
            }
        } else if let Some((event, _)) = &notice.meeting {
            self.meeting_banner(&view, notice, event);
        } else if let Some(hud) = notice.hud() {
            self.system_banner(&view, notice, hud, panel.height() / 2.);
        } else {
            self.reminder_banner(&view, notice);
        }
    }
    fn dismiss_banner(&mut self) {
        self.notice = None;
        self.notification_bell_until = 0.;
    }
    fn draw_code(&mut self, c: &Card, account: &str, uid: u32, commands: &mut Vec<Cmd>) {
        let Some(message) =
            self.mail
                .alert_code_item(account, uid, self.t, self.settings.mail_code_hide_seconds)
        else {
            return;
        };
        let value = message.code.as_deref().unwrap_or("");
        crate::paint::bell(c, 22., 30., theme::GRAY, 0.);
        fitted(
            c,
            135.,
            16.,
            126.,
            &message.from,
            11.,
            W::Regular,
            theme::GRAY,
            H::Center,
        );
        let font = (27. * 126. / c.text_w(value, 27., W::Bold).max(1.)).min(27.);
        c.centered_text(135., 39., value, font, W::Bold, theme::GREEN, H::Center);
        if notice_button(
            c,
            204.,
            20.,
            52.,
            crate::tr!("复制", "Copy"),
            &format!("mail-code-copy:{account}:{uid}"),
        ) {
            let copied = value.to_owned();
            self.notice = None;
            self.code_copied(&copied);
            commands.push(Cmd::Copy(copied));
        }
    }
    fn meeting_banner(&mut self, c: &Card, notice: &Alert, event: &crate::mail::Meeting) {
        let now = chrono::Local::now();
        let Some(start) = chrono::DateTime::from_timestamp(event.start, 0)
            .map(|u| u.with_timezone(&chrono::Local))
        else {
            return;
        };
        let seconds = event.start.saturating_sub(now.timestamp());
        let eta = if seconds > 0 {
            crate::tr!("{} 分钟后","In {} min";seconds.saturating_add(59)/60)
        } else {
            crate::tr!("正在开始", "Starting").to_owned()
        };
        let badge_width = c.text_w(&eta, 10.5, W::Semibold) + 16.;
        notice_icon(&c.scaled(34., 46., 36. / 28.), 34., 46., notice);
        c.centered_text(
            64.,
            33.,
            &start.format("%H:%M").to_string(),
            30.,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        c.fill(
            344. - badge_width,
            23.,
            badge_width,
            20.,
            10.,
            Color32::from_gray(28),
        );
        c.centered_text(
            344. - badge_width / 2.,
            33.,
            &eta,
            10.5,
            W::Semibold,
            theme::WHITE,
            H::Center,
        );
        let max_scroll = (c.text_w(&event.title, size::TITLE, W::Semibold) - 280.).max(0.);
        let offset = ((self.t - notice.at - 1.2) as f32 * 24.).clamp(0., max_scroll);
        c.clipped(64., 52., 280., 24.).centered_text(
            64. - offset,
            64.,
            &event.title,
            size::TITLE,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        c.seg((16., 84.), (344., 84.), 0.6, Color32::from_gray(36));
        let prefix = if now.date_naive() == start.date_naive() {
            crate::tr!("今天 · ", "Today · ")
        } else {
            ""
        };
        c.centered_text(
            16.,
            110.,
            &format!(
                "{prefix}{}",
                start.format(crate::tr!("%-m月%-d日", "%b %-d"))
            ),
            11.,
            W::Regular,
            Color32::from_gray(174),
            H::Left,
        );
        if meeting_action(
            c,
            188.,
            crate::tr!("关闭", "Dismiss"),
            "meeting-dismiss",
            32,
            crate::tr!(
                "关闭本次提醒，日程仍保留",
                "Dismiss this alert and keep the event"
            ),
        ) {
            self.notice = None;
        } else if meeting_action(
            c,
            272.,
            crate::tr!("查看", "View"),
            "meeting-action",
            42,
            "",
        ) {
            self.notice = None;
            self.open_calendar(Some(event.clone()));
        }
    }
    fn system_banner(&mut self, c: &Card, item: &Alert, hud: SystemHud, center: f32) {
        if item.keyboard_hud() {
            let y = BAR_H / 2.;
            notice_icon(c, 16., y, item);
            let name = if hud == SystemHud::InputLanguage {
                crate::tr!("输入语言", "Language")
            } else {
                item.display_title()
            };
            c.centered_text(33., y, name, 11., W::Semibold, theme::WHITE, H::Left);
            c.centered_text(
                KEYBOARD_HUD_WIDTH - 12.,
                y,
                &item.display_body(),
                11.,
                W::Semibold,
                if item.body == "已开启" {
                    theme::GREEN
                } else {
                    theme::GRAY
                },
                H::Right,
            );
            return;
        }
        if hud == SystemHud::Bluetooth {
            bluetooth_hud(&c.shifted(0., center - 24.), item);
            return;
        }
        let track = c.shifted(0., center - 19.);
        if hud == SystemHud::Volume {
            crate::paint::speaker(
                &track,
                25.,
                19.,
                self.volume_ui.is_some_and(|v| v.1),
                theme::WHITE,
            );
            self.draw_volume_hud(&track);
            return;
        }
        notice_icon(&track, 24., 19., item);
        let detail = item.display_body();
        let (name, state) = match hud {
            SystemHud::Network => {
                let (name, state) = item.body.split_once(" · ").unwrap_or(("网络", &item.body));
                (network_hud_text(name), network_hud_text(state))
            }
            SystemHud::OnBattery => (crate::tr!("电池供电", "On Battery"), detail.as_ref()),
            _ => (item.display_title(), detail.as_ref()),
        };
        fitted(
            &track,
            48.,
            19.,
            90.,
            name,
            11.,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        fitted(
            &track,
            HUD_W - 16.,
            19.,
            92.,
            state,
            10.5,
            W::Regular,
            if hud == SystemHud::Network && item.body.contains("已连接") {
                theme::GREEN
            } else {
                theme::GRAY
            },
            H::Right,
        );
    }
    fn reminder_banner(&mut self, c: &Card, item: &Alert) {
        let kind = item.health();
        notice_icon(c, 22., 22., item);
        two_lines(
            c,
            43.,
            if kind.is_some() { 125. } else { 195. },
            item.display_title(),
            &item.display_body(),
        );
        if let Some(kind) = kind {
            let (read, key, cta) = match kind {
                HealthReminder::Water => (
                    "water-confirm-read",
                    "water-confirm",
                    crate::tr!("喝一口", "Log Drink"),
                ),
                HealthReminder::Sit => (
                    "sit-confirm-read",
                    "sit-confirm",
                    crate::tr!("起身了", "Stood Up"),
                ),
            };
            let marked = notice_button(c, 181., 12., 62., crate::tr!("知道了", "Got it"), read);
            if notice_button(c, 250., 12., 68., cta, key) {
                self.notice = None;
                match kind {
                    HealthReminder::Water => self.drink_water(),
                    HealthReminder::Sit => self.stood_up(),
                };
            }
            if c.hit(0., 0., 175., 44., "health-notice-confirm").clicked() || marked {
                self.confirm_health_reminder(kind);
            }
            return;
        }
        let focus = item.page == FOCUS_PAGE;
        let low = item.title == "电量偏低";
        let cta = if focus {
            crate::tr!("开始", "Start")
        } else if low {
            crate::tr!("知道了", "Got it")
        } else {
            crate::tr!("查看", "View")
        };
        if !notice_button(c, 257., 12., 60., cta, "notice-action") {
            return;
        }
        self.notice = None;
        if low {
            return;
        }
        if focus {
            self.pomo.running = true;
            return;
        }
        if item.page >= 6 {
            self.settings_tab = 6;
            self.open_settings();
            return;
        }
        self.show_page(item.page);
        if item.page == TODO_PAGE {
            let order = self.todos.display_order(&self.today);
            if let Some(position) = order.iter().position(|&i| {
                let task = &self.todos.items[i];
                task.text == item.body && !task.done_for(&self.today)
            }) {
                self.todo_first = position.min(order.len().saturating_sub(3));
            }
        }
    }
    pub(crate) fn draw_volume_hud(&mut self, c: &Card) {
        let (volume, muted) = self.volume_ui.unwrap_or_default();
        let volume = volume.min(100);
        let speaker = c.hit(12., 9., 28., 22., "volume-mute");
        if speaker.clicked() && c.live {
            self.volume_ui = Some((volume, !muted));
            self.volume_quiet_until = self.t + 0.9;
            self.pending.push(Cmd::ToggleMute);
        }
        let slider = c.hit_drag(HUD_TRACK_X, 8., HUD_TRACK_W, 24., "volume-track");
        let requested = if slider.clicked() || slider.dragged() {
            slider
                .interact_pointer_pos()
                .map(|p| (c.to_local(p).x - HUD_TRACK_X) * 100. / HUD_TRACK_W)
        } else if slider.hovered() && c.live {
            let dy = c.ui.input(|i| i.raw_scroll_delta.y);
            (dy.abs() > 0.5).then_some(volume as f32 + dy / 30.)
        } else {
            None
        };
        if let Some(new) = requested.map(|v| v.clamp(0., 100.).round() as u32) {
            if self.volume_ui.map(|v| v.0) != Some(new) || muted {
                self.volume_ui = Some((new, false));
                self.volume_quiet_until = self.t + 0.9;
                self.pending.push(Cmd::SetVolume(new));
            }
        }
        let (level, mute) = self.volume_ui.unwrap_or((volume, muted));
        let down = slider.dragged()
            || slider.is_pointer_button_down_on()
            || speaker.is_pointer_button_down_on();
        let height = if down { 7. } else { 5. };
        let top = 19. - height / 2.;
        let target = if mute { 0. } else { level as f32 / 100. };
        self.volume_a =
            crate::anim::approach(self.volume_a, target, if down { 34. } else { 13. }, self.dt);
        c.fill(
            HUD_TRACK_X,
            top,
            HUD_TRACK_W,
            height,
            height / 2.,
            Color32::from_white_alpha(if down { 46 } else { 34 }),
        );
        if self.volume_a > 0. {
            let filled = (HUD_TRACK_W * self.volume_a).max(height);
            let color = if mute {
                Color32::from_gray(150)
            } else {
                theme::WHITE
            };
            c.fill(HUD_TRACK_X, top, filled, height, height / 2., color);
            c.fill(
                HUD_TRACK_X,
                top + 0.8,
                (filled - 1.2).max(0.),
                height * 0.4,
                height * 0.2,
                Color32::from_white_alpha(64),
            );
            if down {
                c.circle(
                    HUD_TRACK_X + filled - height / 2.,
                    19.,
                    height * 0.95,
                    color,
                );
            }
        }
        let caption = if mute {
            crate::tr!("静音", "Muted").into()
        } else {
            format!("{level}%")
        };
        c.centered_text(
            HUD_W - 26.,
            19.,
            &caption,
            10.5,
            if down { W::Semibold } else { W::Regular },
            if mute { theme::GRAY } else { theme::WHITE },
            H::Center,
        );
    }
}
