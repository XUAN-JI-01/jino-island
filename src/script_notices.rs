//! Script-generated notices for builds that opt into the local script SDK.
use crate::{
    app::{App, Env, BAR_H},
    extras::{Alert, AlertSource},
    paint::{Card, H},
    theme::{self, size, W},
};
use eframe::egui;
use std::collections::VecDeque;

pub(crate) const DETAIL_HEIGHT: f32 = 204.0;
const BADGES: usize = 3;
const PER_APP: usize = 4;
const TOTAL: usize = 64;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Notice {
    pub(crate) source: String,
    pub(crate) name: String,
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) body: String,
}

impl Notice {
    fn key_is(&self, source: &str, id: &str) -> bool {
        self.source == source && self.id == id
    }
    fn redact(&mut self) {
        self.body = String::new();
        self.title = String::new();
    }
    fn caption(&self) -> &str {
        if self.title.is_empty() {
            crate::tr!("收到新通知", "New notification")
        } else {
            &self.title
        }
    }
}

#[derive(Default)]
pub(crate) struct Inbox {
    unread: VecDeque<Notice>,
    opened: Option<Notice>,
    locked: bool,
}
impl Inbox {
    pub(crate) fn len(&self) -> usize {
        self.unread.len()
    }
    pub(crate) fn reading(&self) -> bool {
        self.opened.is_some()
    }
    fn compact(&self) -> [Option<&Notice>; BADGES] {
        let mut entries = [None; BADGES];
        let mut count = 0;
        for item in &self.unread {
            if entries[..count]
                .iter()
                .flatten()
                .any(|other: &&Notice| other.source == item.source)
            {
                continue;
            }
            entries[count] = Some(item);
            count += 1;
            if count == BADGES {
                break;
            }
        }
        entries
    }
    pub(crate) fn badge_count(&self) -> usize {
        self.compact().iter().flatten().count()
    }
    fn present(&self, source: &str, id: &str) -> bool {
        self.unread
            .iter()
            .chain(&self.opened)
            .any(|n| n.key_is(source, id))
    }
    fn push(&mut self, value: Notice) -> Option<Notice> {
        let overflow = self
            .unread
            .iter()
            .enumerate()
            .filter(|(_, n)| n.source == value.source)
            .map(|(i, _)| i)
            .nth(PER_APP - 1)
            .or_else(|| (self.unread.len() == TOTAL).then_some(TOTAL - 1));
        let expired = overflow.and_then(|i| self.unread.remove(i));
        self.unread.push_front(value);
        expired
    }
}

impl App {
    pub(crate) fn receive_script_notice(&mut self, mut n: Notice) {
        if !self.settings.notifications || self.script_notices.present(&n.source, &n.id) {
            return;
        }
        if self.script_notices.locked || !self.settings.notification_preview {
            n.redact();
        }
        let alert = Alert {
            title: n.name.clone(),
            body: String::new(),
            page: usize::MAX,
            at: self.t,
            duration: 4.5,
            source: AlertSource::Script {
                source: n.source.clone(),
                id: n.id.clone(),
            },
            bluetooth: None,
            meeting: None,
            unread: None,
        };
        if let Some(old) = self.script_notices.push(n) {
            self.forget_script_alert(Some((&old.source, &old.id)));
        }
        self.enqueue_alert(alert, false);
    }
    fn forget_script_alert(&mut self, key: Option<(&str, &str)>) {
        let target = |a: &Alert| matches!(&a.source,AlertSource::Script{source,id} if key.is_none_or(|(s,i)|source==s && id==i));
        self.alerts.retain(|a| !target(a));
        if self.notice.as_ref().is_some_and(target) {
            self.notice = None
        }
        if self.hud_notice.as_ref().is_some_and(target) {
            self.hud_notice = None
        }
    }
    pub(crate) fn sync_script_notices(&mut self, ctx: &egui::Context, env: &Env) -> bool {
        self.script_notices.locked = env.screen_locked;
        if !self.settings.notifications {
            if self.script_notices.len() > 0 || self.script_notices.reading() {
                self.script_notices.unread.clear();
                self.script_notices.opened = None;
                self.forget_script_alert(None);
            }
            return false;
        }
        if self.script_notices.locked || !self.settings.notification_preview {
            for n in self
                .script_notices
                .unread
                .iter_mut()
                .chain(&mut self.script_notices.opened)
            {
                n.redact();
            }
        }
        if self.script_notices.reading()
            && (env.screen_locked
                || env.fullscreen_hidden
                || ctx
                    .input_mut(|state| state.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
        {
            self.script_notices.opened = None;
        }
        self.script_notices.reading()
    }
    fn read_script(&mut self, index: usize) {
        if let Some(n) = self.script_notices.unread.remove(index) {
            self.forget_script_alert(Some((&n.source, &n.id)));
            self.script_notices.opened = Some(n);
            self.reveal_unread();
        }
    }
    pub(crate) fn script_banner(&mut self, c: &Card, source: &str, id: &str) {
        let Some(idx) = self
            .script_notices
            .unread
            .iter()
            .position(|n| n.key_is(source, id))
        else {
            return;
        };
        let n = &self.script_notices.unread[idx];
        badge(c, n, 24., 24.);
        c.centered_text(
            42.,
            16.,
            &c.fit(&n.name, size::BODY, W::Semibold, 148.),
            size::BODY,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        c.centered_text(
            42.,
            31.,
            &c.fit(n.caption(), size::SMALL, W::Regular, 148.),
            size::SMALL,
            W::Regular,
            theme::GRAY,
            H::Left,
        );
        if !n.body.is_empty()
            && action(
                c,
                204.,
                10.,
                66.,
                crate::tr!("查看详情", "Details"),
                "script-notice-details",
            )
        {
            self.read_script(idx)
        } else if action(
            c,
            274.,
            10.,
            47.,
            crate::tr!("关闭", "Close"),
            "script-notice-dismiss",
        ) {
            self.notice = None;
        }
    }
    pub(crate) fn script_badges(
        &mut self,
        c: &Card,
        offset: usize,
        slot: f32,
        height: f32,
        scroll: f32,
        width: f32,
    ) {
        let frame_start = 2. + offset as f32 * slot - scroll;
        let clicked = self
            .script_notices
            .unread
            .iter()
            .enumerate()
            .find_map(|(i, n)| {
                let y = frame_start + slot * (i as f32 + 0.5);
                if y + slot < 0. || y - slot > height {
                    return None;
                }
                badge(c, n, width * 0.5, y);
                c.hit(
                    0.,
                    y - slot * 0.5,
                    width,
                    slot,
                    ("script-notice-row", &n.source, &n.id),
                )
                .on_hover_text(n.caption())
                .clicked()
                .then_some(i)
            });
        if let Some(i) = clicked {
            self.read_script(i)
        }
    }
    pub(crate) fn script_stack(
        &mut self,
        c: &Card,
        horizontal: bool,
        offset: usize,
        step: f32,
        length: f32,
    ) {
        let entries = self.script_notices.compact();
        let mut clicked = false;
        for (i, n) in entries.into_iter().flatten().enumerate() {
            let center = 16. + step * (offset + i) as f32;
            let (x, y) = if horizontal {
                (center, BAR_H * 0.5)
            } else {
                (16., center)
            };
            badge(c, n, x, y);
            let start = (center - step * 0.5).max(0.);
            let end = (center + step * 0.5).min(length);
            let id = ("script-source-badge", &n.source);
            let response = if horizontal {
                c.hit(start, 0., end - start, BAR_H, id)
            } else {
                c.hit(0., start, 32., end - start, id)
            };
            clicked |= response.on_hover_text(&n.name).clicked();
        }
        if clicked {
            if self.script_notices.len() == 1 {
                self.read_script(0)
            } else {
                self.reveal_unread();
            }
        }
    }
    pub(crate) fn script_detail(&mut self, c: &Card) {
        let Some(n) = self.script_notices.opened.as_ref() else {
            return;
        };
        badge(c, n, 24., 27.);
        let heading = format!("{} · {}", n.name, n.caption());
        c.centered_text(
            42.,
            27.,
            &c.fit(&heading, size::TITLE, W::Semibold, 303.),
            size::TITLE,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        if action(
            c,
            364.,
            15.,
            42.,
            crate::tr!("关闭", "Close"),
            "close-script-detail",
        ) {
            self.script_notices.opened = None;
            return;
        }
        c.fill(15., 46., 389., 144., 9., theme::CARD);
        let area = c.rect(27., 55., 365., 127.);
        let id = egui::Id::new(("script-text", &n.source, &n.id));
        let mut content = egui::Ui::new(
            c.ui.ctx().clone(),
            id,
            egui::UiBuilder::new()
                .max_rect(area)
                .layer_id(c.painter.layer_id())
                .style(c.ui.style().clone()),
        );
        content.set_clip_rect(area.intersect(c.painter.clip_rect()));
        let text = if !self.settings.notification_preview {
            crate::tr!("通知正文已隐藏", "Notification body is hidden")
        } else if n.body.is_empty() {
            crate::tr!("暂无详情", "No details available")
        } else {
            &n.body
        };
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut content, |ui| {
                let mut code = false;
                for line in text.lines().take(128) {
                    if line.trim_start().starts_with("```") {
                        code = !code;
                        continue;
                    }
                    let rich = if code {
                        egui::RichText::new(line).monospace()
                    } else if line.split_once(' ').is_some_and(|(s, _)| {
                        (1..=6).contains(&s.len()) && s.bytes().all(|b| b == b'#')
                    }) {
                        egui::RichText::new(line.trim_start_matches('#').trim_start()).strong()
                    } else if let Some(item) =
                        line.strip_prefix("- ").or_else(|| line.strip_prefix("* "))
                    {
                        egui::RichText::new(format!("•  {item}"))
                    } else {
                        egui::RichText::new(line)
                    };
                    ui.add(egui::Label::new(rich.color(theme::WHITE)).wrap());
                }
            });
    }
}

fn badge(c: &Card, n: &Notice, x: f32, y: f32) {
    c.circle(x, y, 9., theme::BTN);
    let first = n
        .name
        .chars()
        .find(|ch| ch.is_alphanumeric())
        .unwrap_or('·');
    c.centered_text(
        x,
        y,
        &first.to_string(),
        10.5,
        W::Bold,
        theme::WHITE,
        H::Center,
    );
    c.circle(x + 8., y - 7., 2.4, egui::Color32::from_rgb(255, 59, 48));
}
fn action(c: &Card, x: f32, y: f32, w: f32, label: &str, id: &'static str) -> bool {
    let r = c.hit(x, y, w, 24., id);
    let (hover, _) = c.hover_t(&r);
    c.fill(
        x,
        y,
        w,
        24.,
        12.,
        crate::paint::mix(theme::BTN, theme::BTN_HOVER, hover),
    );
    c.centered_text(
        x + w * 0.5,
        y + 12.,
        label,
        size::SMALL,
        W::Semibold,
        theme::WHITE,
        H::Center,
    );
    r.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn notice(source: &str, id: usize) -> Notice {
        Notice {
            source: source.into(),
            id: id.to_string(),
            name: "Local".into(),
            title: "完成".into(),
            body: "synthetic".into(),
        }
    }
    #[test]
    fn source_limits_are_independent_and_group_per_application() {
        let mut inbox = Inbox::default();
        inbox.push(notice("reader", 1));
        for id in 1..=6 {
            inbox.push(notice("writer", id));
        }
        assert_eq!((inbox.len(), inbox.badge_count()), (5, 2));
        assert!(inbox.present("reader", "1"));
        assert!(!inbox.present("writer", "2"));
        let mut latest = inbox.unread.pop_front().unwrap();
        latest.redact();
        assert!(latest.body.is_empty() && latest.title.is_empty());
    }
}
