use super::{theme, App, Card, Color32, H, W};
use crate::app::{Messenger, SIT_TITLE};
use std::borrow::Cow;
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AlertSource {
    Internal,
    External(String),
    Messenger(Messenger),
    MailCode(String, u32),
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SystemHud {
    Volume,
    CapsLock,
    NumLock,
    InputLanguage,
    Network,
    PowerConnected,
    OnBattery,
    Bluetooth,
    Peripheral,
    Music,
    FullPower,
}
const HUDS: [(SystemHud, &str, &str); 17] = [
    (SystemHud::Bluetooth, "蓝牙设备", "Bluetooth Device"),
    (SystemHud::Peripheral, "USB 已接入", "USB connected"),
    (SystemHud::Peripheral, "USB 已弹出", "USB removed"),
    (SystemHud::Peripheral, "正在打印", "Printing"),
    (SystemHud::Peripheral, "打印已取消", "Print canceled"),
    (SystemHud::Peripheral, "打印完成", "Print complete"),
    (SystemHud::Peripheral, "蓝牙已开启", "Bluetooth on"),
    (SystemHud::Peripheral, "蓝牙已关闭", "Bluetooth off"),
    (SystemHud::FullPower, "充电完成", "Fully charged"),
    (SystemHud::Music, "音乐播放", "Now playing"),
    (SystemHud::Volume, "系统音量", "Volume"),
    (SystemHud::CapsLock, "大写锁定", "Caps Lock"),
    (SystemHud::NumLock, "小键盘锁定", "Num Lock"),
    (SystemHud::Network, "网络连接", "Network"),
    (SystemHud::InputLanguage, "键盘输入语言", "Input Language"),
    (SystemHud::OnBattery, "已切换电池供电", "On Battery"),
    (SystemHud::PowerConnected, "电源已连接", "Power Connected"),
];
impl SystemHud {
    pub(super) fn from_title(title: &str) -> Option<Self> {
        HUDS.iter()
            .find(|entry| entry.1 == title)
            .map(|entry| entry.0)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum WirelessEvent {
    Connected,
    Disconnected,
    ReceiverInserted,
    ReceiverRemoved,
    Charging,
    Full,
    LowBattery,
    CriticalBattery,
}
impl WirelessEvent {
    pub(crate) fn disconnected(self)->bool { matches!(self,Self::Disconnected|Self::ReceiverRemoved) }
    pub(crate) fn status(self) -> &'static str {
        let pair = match self {
            Self::Full => ("已充满，可以拔掉了", "Fully charged"),
            Self::LowBattery => ("电量偏低", "Low battery"),
            Self::CriticalBattery => ("电量即将耗尽，请尽快充电", "Battery critical. Charge soon."),
            Self::Charging => ("开始充电", "Started charging"),
            Self::ReceiverInserted => ("已接入", "Inserted"),
            Self::ReceiverRemoved => ("已拔出", "Removed"),
            Self::Connected => ("已连接", "Connected"),
            Self::Disconnected => ("已断开", "Disconnected"),
        };
        if crate::locale::is_english() {
            pair.1
        } else {
            pair.0
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HealthReminder {
    Water,
    Sit,
}
impl HealthReminder {
    pub(crate) const ALL: [Self; 2] = [Self::Water, Self::Sit];
    pub(crate) fn title(self) -> &'static str {
        ["喝水时间到了", SIT_TITLE][self as usize]
    }
    pub(crate) fn id(self) -> &'static str {
        ["health-water", "health-sit"][self as usize]
    }
    pub(crate) fn label(self) -> &'static str {
        [
            crate::tr!("待喝水", "Drink Water"),
            crate::tr!("待活动", "Stand Up"),
        ][self as usize]
    }
    pub(crate) fn icon(self, c: &Card, x: f32, y: f32, scale: f32) {
        let card = c.scaled(x, y, scale);
        if self == Self::Sit {
            crate::paint::chair(&card, x, y, 0.6, theme::SOFT_GREEN);
            return;
        }
        let line = |points: [(f32, f32); 5], weight: f32, ink| {
            let points = points.map(|(dx, dy)| (x + dx, y + dy));
            card.path(&points, weight, ink);
        };
        card.poly(
            &[
                (x - 6.8, y - 1.),
                (x + 5.2, y - 1.),
                (x + 3.5, y + 8.),
                (x - 5.5, y + 8.),
            ],
            theme::BLUE,
        );
        line(
            [
                (-8.8, -10.),
                (-6.2, 9.),
                (4.5, 9.),
                (7.3, -10.),
                (-8.8, -10.),
            ],
            1.6,
            theme::CYAN,
        );
        line(
            [(6.8, -6.), (10., -6.), (11.3, -2.6), (9.8, 1.8), (5.4, 3.)],
            1.6,
            theme::CYAN,
        );
        card.seg(
            (x - 5., y - 6.5),
            (x - 4.2, y - 2.5),
            1.,
            Color32::from_white_alpha(170),
        );
    }
}
#[derive(Clone, Debug)]
pub(crate) struct Alert {
    pub source: AlertSource,
    pub title: String,
    pub body: String,
    pub at: f64,
    pub duration: f64,
    pub page: usize,
    pub meeting: Option<(crate::mail::Meeting, String)>,
    pub unread: Option<crate::app::Unread>,
    pub bluetooth: Option<(crate::bt::DeviceKind, WirelessEvent)>,
    pub wireless_id:Option<String>,
    pub last_wireless_battery: Option<u8>,
    pub awaiting_power: bool,
}
impl Alert {
    /// Helpers may refine a USB parent into one or several receiver members.
    /// Only a single member can safely supply a parent notification's reading.
    pub(super) fn wireless_device<'a>(&self, devices: &'a [crate::bt::Device]) -> Option<&'a crate::bt::Device> {
        let id = self.wireless_id.as_deref()?;
        if let Some(d) = devices.iter().find(|d| d.id == id) {
            return Some(d);
        }
        if !id.starts_with("usb:") || id.contains('#') { return None; }
        let mut members = devices.iter().filter(|d| d.id.split_once('#').is_some_and(|(base, _)| base == id));
        let single = members.next()?;
        members.next().is_none().then_some(single)
    }
    pub(crate) fn health(&self) -> Option<HealthReminder> {
        match self.source {
            AlertSource::Internal => HealthReminder::ALL
                .into_iter()
                .find(|h| h.title() == self.title),
            _ => None,
        }
    }
    pub(crate) fn messenger(&self) -> Option<Messenger> {
        match &self.source {
            AlertSource::Messenger(origin) => Some(*origin),
            AlertSource::External(id) => Messenger::from_notification_id(id)
                .filter(|m| m.adapter().capture == crate::messenger::Capture::SystemToast),
            _ => None,
        }
    }
    pub(crate) fn hud(&self) -> Option<SystemHud> {
        (self.source == AlertSource::Internal)
            .then(|| SystemHud::from_title(&self.title))
            .flatten()
    }
    pub(crate) fn is_hud(&self) -> bool {
        self.hud().is_some()
    }
    pub(crate) fn slim_reminder(&self) -> bool {
        self.source == AlertSource::Internal && (self.health().is_some() || self.meeting.is_some() || matches!(self.title.as_str(), "电量偏低" | "待办到时间了" | "天气预警"))
    }
    pub(crate) fn keyboard_hud(&self) -> bool {
        matches!(
            self.hud(),
            Some(SystemHud::InputLanguage | SystemHud::CapsLock | SystemHud::NumLock)
        )
    }
    pub(super) fn input_feedback(&self) -> bool {
        self.keyboard_hud() || self.hud() == Some(SystemHud::Volume)
    }
    pub(super) fn hud_enabled(&self, prefs: &crate::model::Settings) -> bool {
        match self.hud() {
            None => true,
            Some(SystemHud::Bluetooth) => {
                if self.page == crate::app::BLUETOOTH_PAGE {
                    prefs.bluetooth_battery_notifications
                } else {
                    prefs.bluetooth_notifications
                }
            }
            Some(SystemHud::Peripheral) if self.title.starts_with("蓝牙") => prefs.bluetooth_notifications && prefs.system_hud,
            Some(SystemHud::Music) => prefs.visible_pages[crate::app::MUSIC_PAGE] && prefs.system_hud,
            Some(SystemHud::InputLanguage) => prefs.input_language_hud && prefs.system_hud,
            _ => prefs.system_hud,
        }
    }
    pub(crate) fn display_title(&self) -> &str {
        match &self.source {
            AlertSource::Messenger(client) => messenger_display_name(*client),
            AlertSource::MailCode(..) | AlertSource::Internal => {
                App::notification_title(&self.title)
            }
            _ => &self.title,
        }
    }
    pub(crate) fn display_body(&self) -> Cow<'_, str> {
        if let AlertSource::Messenger(client) = self.source {
            if self.body.starts_with("有新消息 · 请到") {
                let name = messenger_display_name(client);
                return Cow::Owned(
                    crate::tr!("有新消息 · 请到{name}查看","New message · Open {name} to view";),
                );
            }
        }
        if self.source == AlertSource::Internal {
            App::notification_body(&self.title, &self.body)
        } else {
            Cow::Borrowed(&self.body)
        }
    }
}
pub(super) fn messenger_display_name(client: Messenger) -> &'static str {
    match client {
        Messenger::Qq => "QQ",
        Messenger::Wechat => crate::tr!("微信", "WeChat"),
        Messenger::WeCom => crate::tr!("企业微信", "WeCom"),
        Messenger::DingTalk => crate::tr!("钉钉", "DingTalk"),
        Messenger::Feishu => crate::tr!("飞书", "Feishu"),
    }
}
fn string_table<'a>(raw: &'a str, lookup: &[(&'static str, &'static str)]) -> &'a str {
    if crate::locale::is_english() {
        lookup
            .iter()
            .find(|(key, _)| *key == raw)
            .map_or(raw, |v| v.1)
    } else {
        raw
    }
}
pub(super) fn network_hud_text(raw: &str) -> &str {
    string_table(
        raw,
        &[
            ("网络已断开", "Disconnected"),
            ("网络已连接", "Connected"),
            ("以太网", "Ethernet"),
            ("网络", "Network"),
        ],
    )
}
pub(super) fn bluetooth_hud_status(raw: &str) -> &str {
    string_table(
        raw,
        &[
            ("电量偏低", "Low Battery"),
            ("开始充电", "Charging"),
            ("已连接", "Connected"),
            ("已断开", "Disconnected"),
            ("已充满，可以拔掉了", "Fully Charged · Unplug Anytime"),
            ("电量即将耗尽，请尽快充电", "Battery Critical · Charge Now"),
        ],
    )
}
pub(super) fn reminder_module(title: &str) -> Option<usize> {
    use crate::app::*;
    [
        (MUSIC_PAGE, "Jino的小岛已暂停音乐功能"),
        (FOCUS_PAGE, "专注计时"),
        (WATER_PAGE, SIT_TITLE),
        (WATER_PAGE, "喝水时间到了"),
        (WATER_PAGE, "今日饮水目标达成"),
        (TODO_PAGE, "待办到时间了"),
        (MAIL_PAGE, "新邮件"),
        (CALENDAR_PAGE, "会议提醒"),
    ]
    .into_iter()
    .find(|t| t.1 == title)
    .map(|t| t.0)
}
pub(super) fn mail_invitation(title: &str, body: &str) -> bool {
    title == "会议提醒" && body.ends_with(" · 邮件邀请")
}
pub(super) fn bluetooth_notice_content(raw: &str) -> (&str, &str, Option<u8>) {
    if raw == "已断开连接" {
        return ("蓝牙设备", "已断开", None);
    }
    let Some((leading, last)) = raw.rsplit_once(" · ") else {
        return (raw, "已连接", None);
    };
    if matches!(last, "已连接" | "已断开" | "Connected" | "Disconnected" | "已接入" | "已拔出" | "Inserted" | "Removed") {
        return (leading, last, None);
    }
    let percentage = |s: &str| {
        s.trim_start_matches('≈').strip_suffix('%')?
            .parse::<u8>()
            .ok()
            .filter(|b| *b <= 100)
    };
    if let Some(battery) = last.strip_prefix("电量 ").and_then(percentage) {
        return (leading, "已连接", Some(battery));
    }
    if let Some((name, status)) = leading.rsplit_once(" · ") {
        if let Some(battery) = percentage(last) {
            return (name, status, Some(battery));
        }
    }
    (raw, "已连接", None)
}
impl App {
    pub fn notification_title(raw: &str) -> &str {
        if !crate::locale::is_english() {
            return raw;
        }
        if let Some(hud) = HUDS.iter().find(|h| h.1 == raw) {
            return hud.2;
        }
        string_table(
            raw,
            &[
                (SIT_TITLE, "Time to Stand Up"),
                ("电量偏低", "Low Battery"),
                (
                    "Jino的小岛已暂停音乐功能",
                    "Jino的小岛 Paused Music Controls",
                ),
                ("喝水时间到了", "Time to Hydrate"),
                ("今日饮水目标达成", "Hydration Goal Reached"),
                ("专注计时", "Focus Timer"),
                ("待办到时间了", "Task Due"),
                ("新邮件", "New Email"),
                ("会议提醒", "Meeting Reminder"),
                ("材质加载失败", "Couldn't Load Material"),
            ],
        )
    }
    pub fn notification_body<'a>(title: &str, raw: &'a str) -> Cow<'a, str> {
        if !crate::locale::is_english() {
            return raw.into();
        }
        match title {
            "大写锁定" | "小键盘锁定" => {
                string_table(raw, &[("已开启", "On"), ("已关闭", "Off")]).into()
            }
            "键盘输入语言" => string_table(
                raw,
                &[
                    ("中文", "Chinese"),
                    ("英语", "English"),
                    ("日语", "Japanese"),
                    ("韩语", "Korean"),
                    ("已切换", "Switched"),
                ],
            )
            .into(),
            "系统音量" => string_table(
                raw.strip_prefix("音量 ").unwrap_or(raw),
                &[("静音", "Muted"), ("已静音", "Muted")],
            )
            .into(),
            "网络连接" => raw
                .split_once(" · ")
                .map(|(kind, status)| {
                    format!("{} · {}", network_hud_text(kind), network_hud_text(status)).into()
                })
                .unwrap_or_else(|| network_hud_text(raw).into()),
            "蓝牙设备" => {
                if raw == "已断开连接" {
                    return "Disconnected".into();
                }
                let (name, condition, level) = bluetooth_notice_content(raw);
                let rendered = bluetooth_hud_status(condition);
                match (level, condition) {
                    (Some(n), "已连接") => format!("{name} · Battery {n}%").into(),
                    (Some(n), _) => format!("{name} · {rendered} · {n}%").into(),
                    (None, "已断开") => format!("{name} · {rendered}").into(),
                    _ => raw.into(),
                }
            }
            "会议提醒" => {
                if let Some((summary, origin)) = raw.rsplit_once(" · ") {
                    let name = crate::calendar::Provider::ALL
                        .into_iter()
                        .find(|p| p.chinese_label() == origin)
                        .map(|p| p.label())
                        .unwrap_or_else(|| {
                            string_table(
                                origin,
                                &[
                                    ("本机日程", "Local Calendar"),
                                    ("邮件邀请", "Email Invitation"),
                                    ("日历", "Calendar"),
                                ],
                            )
                        });
                    format!("{summary} · {name}").into()
                } else {
                    raw.into()
                }
            }
            _ => raw.into(),
        }
    }
}
