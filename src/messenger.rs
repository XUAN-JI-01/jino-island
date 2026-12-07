//! The message-source catalog and the identity attached to an incoming notification.
use crate::{model::Settings, paint::Card};
use eframe::egui;
use std::collections::HashMap;
#[cfg(windows)]
pub(crate) mod desktop;
#[cfg(windows)]
mod qq;
#[cfg(windows)]
pub(crate) mod trust;
#[cfg(windows)]
pub mod windows;
#[cfg(windows)]
pub use windows::{Runtime, TaskbarEvent, ToastAccounts};

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
#[repr(u8)]
pub enum Messenger {
    Wechat,
    Qq,
    WeCom,
    Feishu,
    DingTalk,
}
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Capture {
    Taskbar,
    SystemToast,
}

pub struct Adapter {
    pub client: Messenger,
    pub name: &'static str,
    pub capture: Capture,
    pub notification_id: &'static str,
    pub aliases: &'static [&'static str],
    pub display_names: &'static [&'static str],
    pub process_names: &'static [&'static str],
    pub publishers: &'static [&'static str],
    pub keep_unidentified: bool,
    pub dismiss_unread: bool,
    pub icon_scale: f32,
    pub collapsed_icon_scale: f32,
    pub(crate) enabled: fn(&Settings) -> bool,
    pub(crate) tray_enabled: fn(&Settings) -> bool,
    pub(crate) paint_icon: fn(&Card<'_>, f32, f32),
    #[cfg(windows)]
    pub(crate) native: &'static windows::NativeAdapter,
}

impl Messenger {
    pub const ALL: [Self; 5] = [
        Self::Wechat,
        Self::Qq,
        Self::WeCom,
        Self::Feishu,
        Self::DingTalk,
    ];
    pub const OFFICE: [Self; 3] = [Self::WeCom, Self::Feishu, Self::DingTalk];
    const fn catalog_entry(
        self,
        id: &'static str,
        labels: &'static [&'static str],
        aliases: &'static [&'static str],
        binaries: &'static [&'static str],
        companies: &'static [&'static str],
        enabled: fn(&Settings) -> bool,
        paint: fn(&Card<'_>, f32, f32),
    ) -> Adapter {
        let qq = matches!(self, Self::Qq);
        let wechat = matches!(self, Self::Wechat);
        Adapter {
            client: self,
            name: labels[0],
            capture: if qq {
                Capture::SystemToast
            } else {
                Capture::Taskbar
            },
            notification_id: id,
            aliases,
            display_names: labels,
            process_names: binaries,
            publishers: companies,
            keep_unidentified: !wechat,
            dismiss_unread: !wechat,
            icon_scale: if qq { 1.12 } else { 1.0 },
            collapsed_icon_scale: if qq { 0.92 } else { 0.85 },
            enabled,
            tray_enabled: if wechat {
                |s| s.wechat_tray_open
            } else {
                |_| true
            },
            paint_icon: paint,
            #[cfg(windows)]
            native: match self {
                Self::Wechat => &crate::wechat::ADAPTER,
                Self::Qq => &qq::ADAPTER,
                Self::WeCom => &desktop::WECOM,
                Self::Feishu => &desktop::FEISHU,
                Self::DingTalk => &desktop::DINGTALK,
            },
        }
    }
    pub fn adapter(self) -> &'static Adapter {
        &CLIENTS[self as usize]
    }
    pub fn name(self) -> &'static str {
        self.adapter().name
    }
    pub fn enabled(self, s: &Settings) -> bool {
        s.notifications && (self.adapter().enabled)(s)
    }
    pub fn from_notification_id(id: &str) -> Option<Self> {
        let id = id.trim();
        CLIENTS
            .iter()
            .find(|entry| {
                entry.notification_id.eq_ignore_ascii_case(id) || matches_name(id, entry.aliases)
            })
            .map(|entry| entry.client)
    }
}
const CLIENTS: [Adapter; 5] = [
    Messenger::Wechat.catalog_entry(
        "WeChat",
        &["微信", "WeChat", "Weixin"],
        &["Weixin", "Tencent.WeChat", "Tencent.Weixin"],
        &["Weixin.exe", "WeChat.exe"],
        &["tencent"],
        |s| s.wechat_notifications,
        wechat_icon,
    ),
    Messenger::Qq.catalog_entry(
        "QQ",
        &["QQ"],
        &[],
        &["QQ.exe"],
        &["tencent"],
        |s| s.dabai.inbox_qq.unwrap_or(s.read_notifications),
        qq_icon,
    ),
    Messenger::WeCom.catalog_entry(
        "WXWork",
        &["企业微信", "WXWork"],
        &["WeCom", "WeWork", "Tencent.WeWork"],
        &["WXWork.exe"],
        &["tencent"],
        |s| s.wecom_notifications,
        |c, x, y| office_icon(c, x, y, crate::calendar::Provider::WeCom),
    ),
    Messenger::Feishu.catalog_entry(
        "Feishu",
        &["飞书", "Feishu", "Lark"],
        &["com.electron.Feishu", "Lark"],
        &["Feishu.exe", "Lark.exe"],
        &[
            "beijing feishu technology",
            "bytedance",
            "lark technologies",
        ],
        |s| s.feishu_notifications,
        |c, x, y| office_icon(c, x, y, crate::calendar::Provider::Feishu),
    ),
    Messenger::DingTalk.catalog_entry(
        "DingTalk",
        &["钉钉", "DingTalk"],
        &[],
        &["DingTalk.exe"],
        &["alibaba", "dingtalk"],
        |s| s.dingtalk_notifications,
        |c, x, y| office_icon(c, x, y, crate::calendar::Provider::DingTalk),
    ),
];
fn matches_name(value: &str, names: &[&str]) -> bool {
    names
        .iter()
        .any(|name| value.trim().eq_ignore_ascii_case(name))
}
pub fn taskbar_client(app: &str, id: &str) -> Option<Messenger> {
    let source = Messenger::from_notification_id(id).or_else(|| {
        CLIENTS
            .iter()
            .find(|a| matches_name(app, a.display_names))
            .map(|a| a.client)
    })?;
    (source.adapter().capture == Capture::Taskbar).then_some(source)
}
pub fn toast_suppression(s: &Settings) -> u8 {
    let mut bits = 1u8 << (Messenger::Wechat as u8);
    for client in Messenger::OFFICE {
        if (client.adapter().enabled)(s) {
            bits |= 1 << (client as u8);
        }
    }
    bits
}
pub fn suppresses_toast(app: &str, id: &str, mask: u8) -> bool {
    match taskbar_client(app, id) {
        Some(client) => mask & (1 << client as u8) != 0,
        None => false,
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum NotificationFilter {
    All,
    Selected,
    Only(Messenger),
}
impl NotificationFilter {
    pub fn for_settings(s: &Settings) -> Self {
        match (s.read_notifications, s.qq_only) {
            (false, _) => Self::Selected,
            (true, true) => Self::Only(Messenger::Qq),
            _ => Self::All,
        }
    }
    pub fn active(s: &Settings) -> Option<Self> {
        use crate::message_source::Source;
        let needed = s.read_notifications
            || Source::all().any(|source| source != Source::Mail && source.enabled(s));
        (s.notifications && needed).then(|| Self::for_settings(s))
    }
    pub fn allows(self, id: &str) -> bool {
        match self {
            Self::Selected => crate::message_source::Source::identify(id, id).is_some(),
            Self::Only(expected) => Messenger::from_notification_id(id) == Some(expected),
            Self::All => true,
        }
    }
    pub(crate) fn includes(self, app: &str, id: &str, mask: u16) -> bool {
        let source = crate::message_source::Source::identify(app, id);
        if let Some(source) = source {
            let bit = source.bit();
            if mask & bit == 0 {
                return false;
            }
        }
        match self {
            Self::Selected => source.is_some(),
            Self::Only(client) => Messenger::from_notification_id(id) == Some(client),
            Self::All => true,
        }
    }
}
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct Unread {
    pub source: Messenger,
    pub pid: u32,
    pub window: isize,
}
impl Unread {
    pub fn of(source: Messenger) -> Self {
        Self {
            source,
            pid: 0,
            window: 0,
        }
    }
    pub fn unidentified(self) -> bool {
        self.pid == 0 && self.source.adapter().keep_unidentified
    }
    pub fn viewed_by(self, source: Messenger, pid: u32) -> bool {
        if source != self.source {
            return false;
        }
        match (pid, self.pid) {
            (0, _) | (_, 0) => !source.adapter().keep_unidentified,
            (foreground, owner) => foreground == owner,
        }
    }
}
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Target {
    pub unread: Unread,
    pub(crate) started: u64,
}
#[derive(Debug, Eq, PartialEq)]
pub enum OpenError {
    Exited,
    Unidentified,
    Unavailable,
    Busy,
    Failed(String),
}
impl OpenError {
    pub fn message(&self, client: Messenger) -> String {
        let app = client.name();
        match self {
            Self::Busy => "正在打开消息客户端，请稍后".to_owned(),
            Self::Unavailable => format!("{app} 窗口暂时无法打开"),
            Self::Exited => format!("{app} 账号已退出"),
            Self::Unidentified => format!("暂时无法确认此 {app} 消息的账号"),
            Self::Failed(detail) => detail.to_owned(),
        }
    }
}
#[derive(Clone, Copy)]
struct Sample {
    owner: Target,
    first: i64,
    latest: i64,
}
pub(crate) struct AccountHistory {
    client: Messenger,
    interval: Option<Sample>,
    targets: HashMap<u32, (i64, Option<Target>)>,
}
impl AccountHistory {
    pub(crate) fn new(client: Messenger) -> Self {
        Self {
            client,
            interval: None,
            targets: HashMap::new(),
        }
    }
    pub(crate) fn observe(&mut self, time: i64, accounts: Option<Vec<Target>>) {
        let owner = accounts.as_deref().and_then(|items| match items {
            [one] if one.unread.source == self.client => Some(*one),
            _ => None,
        });
        self.interval = owner.map(|owner| {
            let ongoing = self.interval.filter(|s| {
                s.owner == owner && time > s.latest && time.abs_diff(s.latest) <= 30_000_000
            });
            Sample {
                owner,
                first: ongoing.map_or(time, |s| s.first),
                latest: time,
            }
        });
    }
    pub(crate) fn target(
        &mut self,
        id: u32,
        created: i64,
        ready: impl FnOnce(Target) -> bool,
    ) -> Option<Target> {
        let span = self.interval.filter(|s| s.first < s.latest);
        // A previously unknown owner stays unknown for this delivered notification.
        let candidate = match self.targets.get(&id) {
            Some(&(timestamp, old)) if timestamp == created => {
                old.filter(|account| span.is_some_and(|s| s.owner == *account))
            }
            _ => span
                .filter(|s| created > s.first && created <= s.latest)
                .map(|s| s.owner),
        };
        let owner = candidate.filter(|item| ready(*item));
        self.targets.insert(id, (created, owner));
        owner
    }
    pub(crate) fn retain(&mut self, exists: impl Fn(u32, i64) -> bool) {
        self.targets.retain(|id, (ts, _)| exists(*id, *ts));
    }
}
fn office_icon(c: &Card, x: f32, y: f32, provider: crate::calendar::Provider) {
    crate::calendar_ui::source_icon(
        c,
        crate::calendar_ui::Source::Calendar(Some(provider)),
        x - 10.,
        y - 10.,
        20.,
    );
}
fn wechat_icon(canvas: &Card, x: f32, y: f32) {
    use egui::Color32;
    let bubble =
        |left: f32, top: f32, width: f32, height: f32, points: [(f32, f32); 3], color: Color32| {
            canvas.fill(left, top, width, height, height / 2., color);
            canvas.poly(&points, color);
            for position in [0.32, 0.67] {
                canvas.circle(
                    left + width * position,
                    top + height * 0.39,
                    0.85,
                    Color32::from_gray(24),
                );
            }
        };
    bubble(
        x - 10.,
        y - 7.,
        14.,
        11.,
        [(x - 8., y + 1.), (x - 8., y + 6.), (x - 3., y + 2.)],
        Color32::from_rgb(70, 203, 123),
    );
    bubble(
        x - 2.,
        y - 2.,
        13.,
        10.,
        [(x + 5., y + 6.), (x + 9., y + 10.), (x + 8., y + 5.)],
        Color32::from_rgb(145, 235, 165),
    );
}
fn qq_icon(c: &Card, x: f32, y: f32) {
    let bounds = c.rect(x - 9.5, y - 9.5, 19., 19.);
    egui::Image::new(egui::include_image!("../assets/qq-client.png")).paint_at(c.ui, bounds);
}
#[cfg(test)]
mod tests;
