use crate::extras::{Alert, AlertSource, SystemHud, WirelessEvent};

// Stable gallery indices; every cue uses the same vector eyes as the Home page.
#[repr(usize)]
#[derive(Clone, Copy)]
enum Cue {
    Happy = 1,
    Wink = 3,
    Alert = 5,
    Crying = 7,
    Worried = 8,
    Thinking = 10,
    Idea = 11,
    Focus = 12,
    Quiet = 14,
    Brace = 17,
    Pleased = 19,
    Heart = 20,
    Disappointed = 21,
    Celebrate = 22,
    Mail = 25,
    Listen = 26,
    Timer = 28,
    Charging = 29,
}

impl Alert {
    pub(super) fn dabai_expression(&self, volume: Option<(u32, bool)>) -> Option<usize> {
        if self.source != AlertSource::Internal {
            return match self.source {
                AlertSource::MailCode(..) | AlertSource::Messenger(_) | AlertSource::External(_) => Some(Cue::Mail as usize),
                _ => None,
            };
        }
        let cue = match self.hud() {
            Some(SystemHud::Volume) => {
                // The same live value drives the HUD slider, including a mute/drag
                // made on the capsule while the Windows audio echo is suppressed.
                let (level, muted) = volume.unwrap_or_else(|| {
                    let level = self.body.strip_prefix("音量 ").and_then(|s| s.strip_suffix('%'))
                        .and_then(|s| s.parse().ok()).unwrap_or(50);
                    (level, matches!(self.body.as_str(), "已静音" | "静音"))
                });
                match (level, muted) {
                    (0, _) | (_, true) => Cue::Quiet,
                    (80.., false) => Cue::Brace,
                    _ => Cue::Listen,
                }
            }
            Some(SystemHud::CapsLock) => if self.body == "已开启" { Cue::Alert } else { Cue::Wink },
            Some(SystemHud::NumLock) => if self.body == "已开启" { Cue::Focus } else { Cue::Pleased },
            Some(SystemHud::InputLanguage) => match self.body.as_str() {
                "中文" => Cue::Thinking,
                "英语" => Cue::Wink,
                "日语" => Cue::Focus,
                "韩语" => Cue::Idea,
                _ => Cue::Alert,
            },
            Some(SystemHud::Network) => if self.body.ends_with("已断开") { Cue::Worried } else { Cue::Happy },
            Some(SystemHud::PowerConnected) => Cue::Charging,
            Some(SystemHud::OnBattery) => Cue::Focus,
            Some(SystemHud::Bluetooth) => match self.bluetooth {
                Some((_, WirelessEvent::Charging)) => Cue::Charging,
                Some((_, WirelessEvent::Full)) => Cue::Celebrate,
                Some((_, WirelessEvent::CriticalBattery)) => Cue::Crying,
                Some((_, WirelessEvent::LowBattery)) => Cue::Worried,
                Some((_, WirelessEvent::Disconnected)) => Cue::Disappointed,
                Some((kind, WirelessEvent::Connected)) if kind.is_audio() => Cue::Listen,
                None if self.body.ends_with("已断开") || self.body == "已断开连接" => Cue::Disappointed,
                _ => Cue::Happy,
            },
            None => match self.title.as_str() {
                "电量偏低" => Cue::Worried,
                "新邮件" => Cue::Mail,
                "会议提醒" | "待办到时间了" => Cue::Timer,
                "专注计时" if matches!(self.body.as_str(), "该休息了" | "Time for a break") => Cue::Celebrate,
                "专注计时" => Cue::Focus,
                "喝水时间到了" | crate::app::SIT_TITLE => Cue::Alert,
                "今日饮水目标达成" => Cue::Heart,
                "下班啦" => Cue::Celebrate,
                _ => return None,
            },
        };
        Some(cue as usize)
    }
}
