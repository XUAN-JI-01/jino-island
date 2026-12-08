use super::dashboard::{AGENT, CLIPBOARD, CONTROLS, MESSAGES};
use super::*;
use crate::app::{
    BLUETOOTH_PAGE, CALENDAR_PAGE, Env, FOCUS_PAGE, MAIL_PAGE, MUSIC_PAGE, PAYROLL_PAGE,
    PERFORMANCE_PAGE, QUOTA_PAGE, SHELF_PAGE, TODO_PAGE, WATER_PAGE, WEATHER_PAGE,
};
use crate::paint::{alpha, mix};

pub(super) fn boundary(c: &Card, rect: egui::Rect, tint: Color32, hover: f32) {
    let [x, y, w, h] = [rect.left(), rect.top(), rect.width(), rect.height()];
    let ink = mix(theme::WHITE, tint, 0.34);
    c.fill(x, y, w, h, 9., alpha(tint, 0.048 + hover * 0.055));
    c.stroke(
        x + 0.5,
        y + 0.5,
        w - 1.,
        h - 1.,
        9.,
        0.9,
        alpha(ink, 0.39 + hover * 0.24),
    );
}

pub(super) struct Placement {
    bounds: egui::Rect,
    footer: bool,
    pub actions: egui::Pos2,
    pub buttons: usize,
}

impl Placement {
    pub fn new(page: usize, bounds: egui::Rect) -> Self {
        let w = bounds.width();
        let footer = bounds.height() >= 76.;
        let buttons = match (page, footer, w) {
            (MUSIC_PAGE, true, _) => 3,
            (MUSIC_PAGE, false, w) if w >= 120. => 2,
            (
                FOCUS_PAGE | WEATHER_PAGE | WATER_PAGE | TODO_PAGE | SHELF_PAGE | PERFORMANCE_PAGE
                | MUSIC_PAGE | CONTROLS,
                _,
                _,
            ) => 1,
            _ => 0,
        };
        let actions = if footer {
            egui::pos2(bounds.left() + 7., bounds.bottom() - 26.)
        } else {
            egui::pos2(
                bounds.right() - 4. - 20. * buttons as f32,
                bounds.top() + 1.,
            )
        };
        Self {
            bounds,
            footer,
            actions,
            buttons,
        }
    }
}

pub(super) struct Readout {
    value: String,
    detail: String,
    progress: Option<f32>,
    metric: bool,
}

impl Readout {
    pub fn description(&self) -> String {
        if self.detail.is_empty() {
            self.value.clone()
        } else {
            format!("{}\n{}", self.value, self.detail)
        }
    }

    pub fn draw(
        &self,
        c: &Card,
        layout: &Placement,
        title: &str,
        icon: &str,
        tint: Color32,
    ) -> bool {
        let b = layout.bounds;
        let x = b.left() + 9.;
        let content_width = b.width() - 18.;
        let title_right = if layout.footer || layout.buttons == 0 {
            b.right() - 7.
        } else {
            layout.actions.x - 2.
        };
        crate::desk_ui::icon(c, icon, x, b.top() + 5., 11., tint);
        let label = c.fit(title, 9.5, W::Regular, (title_right - x - 15.).max(1.));
        c.centered_text(
            x + 15.,
            b.top() + 10.5,
            &label,
            9.5,
            W::Regular,
            theme::GRAY,
            H::Left,
        );

        let stacked = b.height() >= 55.;
        let y = b.top()
            + if stacked {
                29.
            } else {
                (b.height() * 0.65).max(23.)
            };
        let size = match (self.metric, stacked) {
            (true, true) => 17.,
            (true, false) => 14.,
            (false, true) => 14.,
            (false, false) => 12.,
        };
        // A tall tile can spend a second line on a long title before the controls.
        let mut rows = if !self.metric
            && b.height() >= 90.
            && c.text_w(&self.value, size, W::Semibold) > content_width
        {
            c.wrap(&self.value, size, W::Semibold, content_width, 2)
        } else {
            vec![c.fit(&self.value, size, W::Semibold, content_width)]
        };
        let shortened = rows.iter().map(String::len).sum::<usize>() < self.value.len();
        if shortened && rows.len() == 2 {
            let last = &mut rows[1];
            if !last.ends_with('…') {
                *last = c.fit(
                    last,
                    size,
                    W::Semibold,
                    (content_width - c.text_w("…", size, W::Semibold)).max(1.),
                );
                if !last.ends_with('…') {
                    last.push('…');
                }
            }
        }
        let value = rows.first().map_or("", String::as_str);
        c.centered_text(x, y, value, size, W::Semibold, theme::WHITE, H::Left);
        let second = rows.get(1);
        if let Some(line) = second {
            c.centered_text(x, y + 16., line, size, W::Semibold, theme::WHITE, H::Left);
        }
        let mut truncated = shortened || rows.last().is_some_and(|r| r.ends_with('…'));
        if !self.detail.is_empty() {
            let detail_y = if second.is_some() {
                y + 31.
            } else if stacked {
                y + 16.
            } else {
                y + 1.
            };
            let detail_x = if stacked {
                x
            } else {
                x + c.text_w(value, size, W::Semibold) + 5.
            };
            let room = b.right() - 9. - detail_x;
            if room >= 24. && (stacked || !truncated) {
                let detail = c.fit(&self.detail, 10., W::Regular, room);
                c.centered_text(
                    detail_x,
                    detail_y,
                    &detail,
                    10.,
                    W::Regular,
                    theme::GRAY,
                    H::Left,
                );
                truncated |= detail != self.detail;
            } else {
                truncated = true;
            }
        }
        if let Some(progress) = self.progress.filter(|_| b.height() >= 42.) {
            let width = b.width() - 26.;
            let y = b.bottom() - 5.;
            c.fill(x, y, width, 2., 1., Color32::from_white_alpha(42));
            let fraction = progress.clamp(0., 1.);
            if fraction > 0. {
                c.fill(x, y, width * fraction, 2., 1., tint);
            }
        }
        truncated
    }
}

impl App {
    pub(super) fn home_readout(&self, page: usize, env: &Env) -> Readout {
        let (value, detail, progress, metric) = match page {
            WEATHER_PAGE => match &self.weather.snapshot {
                Some(r) => (
                    format!("{:.0}°", r.temp),
                    format!("{} · {}", r.description(), r.place),
                    None,
                    true,
                ),
                None => (
                    crate::tr!("等待天气更新", "Awaiting weather").into(),
                    String::new(),
                    None,
                    false,
                ),
            },
            FOCUS_PAGE => {
                let remaining = self.pomo.remaining.ceil().max(0.) as u32;
                let total = self.phase_secs(self.pomo.phase).max(1.);
                let state = if self.pomo.running {
                    self.pomo.phase.label()
                } else if self.pomo.remaining < total {
                    crate::tr!("已暂停", "Paused")
                } else {
                    crate::tr!("待开始", "Ready")
                };
                (
                    format!("{:02}:{:02}", remaining / 60, remaining % 60),
                    state.into(),
                    Some(1. - self.pomo.remaining / total),
                    true,
                )
            }
            MUSIC_PAGE => {
                let playing = !self.media.title.trim().is_empty();
                let title = if playing {
                    self.media.title.clone()
                } else {
                    crate::tr!("暂无歌曲", "No track").into()
                };
                let progress = (self.media.has_timeline() && self.media.duration > 0.)
                    .then(|| (self.media.position / self.media.duration) as f32);
                (title, self.media.artist.clone(), progress, false)
            }
            TODO_PAGE => {
                let (done, total) = self.todos.progress(&env.today);
                let next = self
                    .todos
                    .items
                    .iter()
                    .find(|t| t.scheduled_on(&env.today) && !t.done_for(&env.today));
                let text = next.map_or_else(
                    || crate::tr!("今天的待办已清空", "All caught up").into(),
                    |t| t.text.clone(),
                );
                let detail = if total > 0 {
                    format!("{done}/{total}")
                } else {
                    String::new()
                };
                (
                    text,
                    detail,
                    (total > 0).then(|| done as f32 / total as f32),
                    false,
                )
            }
            WATER_PAGE => (
                format!("{} ml", self.water.drunk_ml),
                format!("{:.0}%", self.water.percent()),
                Some(self.water.percent() as f32 / 100.),
                true,
            ),
            PERFORMANCE_PAGE => {
                let sample = &self.performance.latest;
                let cpu = sample.cpu.map_or_else(
                    || crate::tr!("等待读数", "Awaiting sample").into(),
                    |v| format!("CPU {v:.0}%"),
                );
                let memory = sample.memory.filter(|&(_,total)| total>0).map_or_else(String::new, |(used,total)|
                    crate::tr!("内存 {}%","RAM {}%";(100. * used as f64 / total as f64).round() as u64));
                (
                    cpu,
                    memory,
                    sample.cpu.map(|v| v / 100.),
                    sample.cpu.is_some(),
                )
            }
            SHELF_PAGE => {
                let name = self
                    .shelf
                    .items
                    .first()
                    .and_then(|p| p.file_name())
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                (
                    crate::tr!("{} 个文件","{} files";self.shelf.items.len()),
                    name,
                    None,
                    true,
                )
            }
            PAYROLL_PAGE => {
                let (value, detail) = self.payroll_home_readout();
                (value, detail, None, true)
            }
            CALENDAR_PAGE => (
                self.calendar.view.day.format("%m/%d").to_string(),
                crate::tr!("所选日期", "Selected date").into(),
                None,
                true,
            ),
            BLUETOOTH_PAGE => {
                let mut connected = self
                    .wireless_devices
                    .iter()
                    .filter(|device| device.connected);
                let first = connected.next();
                let n = usize::from(first.is_some()) + connected.count();
                let name = first.map_or_else(String::new, |d| {
                    self.settings.dabai.wireless_name(&d.id, &d.name).to_owned()
                });
                (crate::tr!("{} 台已连接","{} connected";n), name, None, true)
            }
            MAIL_PAGE => {
                let n = self.mail.accounts.len();
                (
                    crate::tr!("{} 个账号","{} accounts";n),
                    self.mail
                        .recent
                        .first()
                        .map_or_else(String::new, |item| item.subject.clone()),
                    None,
                    true,
                )
            }
            QUOTA_PAGE => {
                let index = self.quota.config.selected_index();
                if self.settings.dabai.jimeng_enabled
                    && (index.is_none() || self.dabai.jimeng.selected)
                {
                    let value = self
                        .dabai
                        .jimeng
                        .balance
                        .map(crate::jimeng::amount)
                        .unwrap_or_else(|| "—".into());
                    (value, crate::tr!("即梦", "Dreamina").into(), None, true)
                } else {
                    let account = index
                        .and_then(|i| self.quota.config.accounts.get(i))
                        .filter(|a| a.enabled);
                    let reading = account
                        .and_then(|a| self.quota.rows.get(&a.id))
                        .and_then(|r| r.as_ref().ok());
                    let amount = reading.and_then(|s| {
                        s.credits
                            .as_ref()
                            .map(|r| r.full())
                            .or_else(|| {
                                s.wallet.as_ref().map(|w| {
                                    let b = w.primary();
                                    b.full(b.total)
                                })
                            })
                            .or_else(|| s.windows.first().map(|w| w.value_text()))
                    });
                    let name =
                        account.map_or_else(String::new, |a| a.provider.display_name().to_owned());
                    let detail = if reading.is_some_and(|s| s.plan == "钱包截图") {
                        crate::tr!("钱包截图", "Wallet image").into()
                    } else if account.is_some_and(|a| self.quota.stale.contains_key(&a.id)) {
                        crate::tr!("上次读数", "Last reading").into()
                    } else {
                        name
                    };
                    (
                        amount.unwrap_or_else(|| {
                            if reading.is_some() {
                                crate::tr!("查看详情", "View details").into()
                            } else {
                                "—".into()
                            }
                        }),
                        detail,
                        None,
                        true,
                    )
                }
            }
            AGENT => (
                crate::tr!("{} 个会话","{} sessions";self.desk.sessions.len()),
                if self.desk.approvals.is_empty() {
                    String::new()
                } else {
                    crate::tr!("{} 项待确认","{} awaiting approval";self.desk.approvals.len())
                },
                None,
                true,
            ),
            MESSAGES => {
                let unread = self.desk.inbox.iter().filter(|m| m.unread).count();
                (
                    crate::tr!("{} 条未读","{} unread";unread),
                    self.desk
                        .inbox
                        .front()
                        .map_or_else(String::new, |m| m.source.clone()),
                    None,
                    true,
                )
            }
            CLIPBOARD => {
                let history = self.clipboard.lock();
                (
                    crate::tr!("{} 条记录","{} entries";history.items.len()),
                    String::new(),
                    None,
                    true,
                )
            }
            CONTROLS => match env.volume {
                Some((n, mute)) => (
                    format!("{}%", n),
                    if mute {
                        crate::tr!("静音", "Muted")
                    } else {
                        crate::tr!("系统音量", "System volume")
                    }
                    .into(),
                    Some(n as f32 / 100.),
                    true,
                ),
                None => (
                    "—".into(),
                    crate::tr!("系统音量", "System volume").into(),
                    None,
                    true,
                ),
            },
            _ => (String::new(), String::new(), None, false),
        };
        Readout {
            value,
            detail,
            progress,
            metric,
        }
    }
}
