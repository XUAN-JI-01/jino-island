use crate::extras::{Alert, AlertSource, SystemHud, WirelessEvent};

// Stable gallery indices; every cue uses the same vector eyes as the Home page.
#[repr(usize)]
#[derive(Clone, Copy)]
enum Cue {
    Alert = 5,
    Crying = 7,
    Worried = 8,
    Focus = 12,
    Heart = 20,
    Celebrate = 22,
    Message = 25,
    Timer = 28,
    Charging = 29,
    VolumeLow = 43,
    VolumeMid = 44,
    VolumeHigh = 45,
    Muted = 46,
    CapsOn = 47,
    CapsOff = 48,
    NumOn = 49,
    NumOff = 50,
    NetworkUp = 51,
    NetworkDown = 52,
    OnBattery = 53,
    Language = 54,
    BluetoothUp = 55,
    BluetoothDown = 56,
    Envelope = 57,
}

impl Alert {
    pub(super) fn dabai_expression(&self, volume: Option<(u32, bool)>) -> Option<usize> {
        if self.source != AlertSource::Internal {
            return match self.source {
                AlertSource::MailCode(..) => Some(Cue::Envelope as usize),
                AlertSource::Messenger(_) | AlertSource::External(_) => Some(Cue::Message as usize),
                _ => None,
            };
        }
        use crate::dabai_face as face;
        let design=match self.title.as_str(){
            "天气预警"=>Some(crate::weather_ui::hazards::face(&self.body)),
            "下班啦"=>Some(61),
            "专注计时" if matches!(self.body.as_str(),"该休息了"|"Time for a break")=>Some(76),
            "键盘输入语言" if self.body=="英语"=>Some(face::ENGLISH),
            "电源已连接"=>Some(face::POWER_IN),
            "电量偏低"=>Some(face::LOW_POWER), "充电完成"=>Some(face::FULL_POWER),
            "会议提醒"=>Some(face::MEETING), "待办到时间了"=>Some(face::TASK),
            "喝水时间到了"=>Some(face::DRINK), crate::app::SIT_TITLE=>Some(face::STRETCH),
            "网络连接" if self.body.starts_with("以太网")=>Some(if self.body.ends_with("已断开"){56}else{55}),
            "蓝牙设备" if self.bluetooth.is_some_and(|v|v.1.disconnected())=>Some(face::UNPAIRED),
            "蓝牙设备" if self.bluetooth.is_some_and(|v|matches!(v.1,WirelessEvent::Connected|WirelessEvent::ReceiverInserted))=>{
                use crate::bt::DeviceKind::*;
                Some(if self.bluetooth.is_some_and(|(kind,_)|matches!(kind,Headphones|Earbuds|EarbudsStem|EarbudsStemTips|OpenEar|Bone|HearingAid)){128}else{55})
            },
            "USB 已接入"=>Some(face::USB_IN), "USB 已弹出"=>Some(face::USB_OUT),
            "正在打印"=>Some(face::PRINTING),"打印完成"=>Some(face::PRINTED),"打印已取消"=>Some(face::PRINT_CANCEL),
            "蓝牙已开启"=>Some(face::RADIO_ON),"蓝牙已关闭"=>Some(face::RADIO_OFF),
            "音乐播放"=>Some(13), _=>None,
        };
        if design.is_some(){return design;}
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
                    (0, _) | (_, true) => Cue::Muted,
                    (80.., false) => Cue::VolumeHigh,
                    (1..=34, false) => Cue::VolumeLow,
                    _ => Cue::VolumeMid,
                }
            }
            Some(SystemHud::CapsLock) => if self.body == "已开启" { Cue::CapsOn } else { Cue::CapsOff },
            Some(SystemHud::NumLock) => if self.body == "已开启" { Cue::NumOn } else { Cue::NumOff },
            Some(SystemHud::InputLanguage) => Cue::Language,
            Some(SystemHud::Network) => if self.body.ends_with("已断开") { Cue::NetworkDown } else { Cue::NetworkUp },
            Some(SystemHud::PowerConnected) => Cue::Charging,
            Some(SystemHud::OnBattery) => Cue::OnBattery,
            Some(SystemHud::Bluetooth) => match self.bluetooth {
                Some((_, WirelessEvent::Charging)) => Cue::Charging,
                Some((_, WirelessEvent::Full)) => Cue::Celebrate,
                Some((_, WirelessEvent::CriticalBattery)) => Cue::Crying,
                Some((_, WirelessEvent::LowBattery)) => Cue::Worried,
                Some((_, WirelessEvent::Disconnected)) => Cue::BluetoothDown,
                None if self.body.ends_with("已断开") || self.body == "已断开连接" => Cue::BluetoothDown,
                _ => Cue::BluetoothUp,
            },
            Some(SystemHud::Peripheral | SystemHud::Music | SystemHud::FullPower) => return None,
            None => match self.title.as_str() {
                "电量偏低" => Cue::Worried,
                "新邮件" => Cue::Envelope,
                "会议提醒" | "待办到时间了" => Cue::Timer,
                "专注计时" => Cue::Focus,
                "喝水时间到了" | crate::app::SIT_TITLE => Cue::Alert,
                "今日饮水目标达成" => Cue::Heart,
                _ => return None,
            },
        };
        Some(cue as usize)
    }
}
