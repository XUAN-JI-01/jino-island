use eframe::egui::Color32;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum IndicatorKind {
    Unread,
    Camera,
    Microphone,
    Location,
}

impl IndicatorKind {
    pub const HORIZONTAL: [Self; 4] = [Self::Location, Self::Camera, Self::Microphone, Self::Unread];
    pub const VERTICAL: [Self; 4] = [Self::Unread, Self::Microphone, Self::Camera, Self::Location];

    pub fn name(self) -> &'static str {
        match self {
            Self::Unread => crate::tr!("未读消息", "Unread messages"),
            Self::Camera => crate::tr!("摄像头", "Camera"),
            Self::Microphone => crate::tr!("麦克风", "Microphone"),
            Self::Location => crate::tr!("位置", "Location"),
        }
    }

    pub fn active_label(self) -> &'static str {
        match self {
            Self::Unread => crate::tr!("有未读消息", "Unread messages"),
            Self::Camera => crate::tr!("摄像头正在使用", "Camera in use"),
            Self::Microphone => crate::tr!("麦克风正在使用", "Microphone in use"),
            Self::Location => crate::tr!("位置正在使用", "Location in use"),
        }
    }

    pub fn default_color_name(self) -> &'static str {
        match self {
            Self::Unread => crate::tr!("红色", "Red"),
            Self::Camera => crate::tr!("橙色", "Orange"),
            Self::Microphone => crate::tr!("绿色", "Green"),
            Self::Location => crate::tr!("蓝色", "Blue"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct IndicatorColors {
    pub unread: [u8; 3],
    pub camera: [u8; 3],
    pub microphone: [u8; 3],
    pub location: [u8; 3],
}

impl Default for IndicatorColors {
    fn default() -> Self {
        Self {
            unread: [0xfc, 0x4d, 0x5b],
            camera: [0xff, 0xa8, 0x3d],
            microphone: [0x3d, 0xd3, 0x7a],
            location: [0x4e, 0xa7, 0xff],
        }
    }
}

impl IndicatorColors {
    pub fn rgb_mut(&mut self, kind: IndicatorKind) -> &mut [u8; 3] {
        match kind {
            IndicatorKind::Unread => &mut self.unread,
            IndicatorKind::Camera => &mut self.camera,
            IndicatorKind::Microphone => &mut self.microphone,
            IndicatorKind::Location => &mut self.location,
        }
    }

    pub fn color(self, kind: IndicatorKind) -> Color32 {
        let [r, g, b] = match kind {
            IndicatorKind::Unread => self.unread,
            IndicatorKind::Camera => self.camera,
            IndicatorKind::Microphone => self.microphone,
            IndicatorKind::Location => self.location,
        };
        Color32::from_rgb(r, g, b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dabai::Preferences;

    #[test]
    fn previous_preferences_keep_visibility_and_only_add_new_colors() {
        let prefs: Preferences = serde_json::from_str(
            r#"{"camera_light":false,"unread_light":false,"privacy_lights":false,"edge_delay":87}"#
        ).unwrap();
        assert!(!prefs.camera_light && !prefs.unread_light && !prefs.privacy_lights);
        assert_eq!(prefs.edge_delay, 87);
        assert_eq!(prefs.indicator_colors, IndicatorColors::default());
        let partial: IndicatorColors = serde_json::from_str(r#"{"camera":[12,35,48]}"#).unwrap();
        let custom = IndicatorColors { camera: [12,35,48], ..IndicatorColors::default() };
        assert_eq!(partial, custom);
        let prefs = Preferences { indicator_colors: custom, ..prefs };
        let saved = serde_json::to_string(&prefs).unwrap();
        let loaded: Preferences = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded.indicator_colors, custom);
        assert!(!loaded.privacy_lights && !loaded.unread_light);
    }
}
