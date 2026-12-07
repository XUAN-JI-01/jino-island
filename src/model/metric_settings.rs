use super::Settings;
use crate::performance::{BarStyle, Metric, View};

/// Earlier profiles only had metric bits. An explicit temperature switch takes
/// precedence even when the file stores it before those bits.
#[derive(Default)]
pub(super) struct MeterChoices {
    temperature: Option<bool>,
}
impl MeterChoices {
    pub(super) fn apply(&mut self, s: &mut Settings, key: &str, text: &str) -> bool {
        match key {
            "performance_temperature" => self.temperature = Some(text == "1"),
            "performance_metrics" => {
                let known = Metric::ALL.iter().fold(0, |bits, m| bits | m.bit());
                s.performance_metrics = text.parse().unwrap_or(s.performance_metrics) & known;
            }
            "performance_metric_order" => {
                s.performance_metric_order.clear();
                for value in text.split(',').filter_map(|s| s.parse::<u16>().ok()) {
                    if let Some(metric) = Metric::ALL.iter().copied().find(|m| m.bit() == value) {
                        if !s.performance_metric_order.contains(&metric) {
                            s.performance_metric_order.push(metric);
                        }
                    }
                }
            }
            "performance_bar" => s.performance_bar = BarStyle::parse(text),
            "performance_view" => s.performance_view = View::parse(text),
            _ => return false,
        }
        true
    }
    pub(super) fn finish(self, s: &mut Settings) {
        s.performance_temperature = self
            .temperature
            .unwrap_or_else(|| s.performance_metrics & Metric::TEMPERATURE_MASK != 0);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn older_combined_settings_round_trip_after_changed_preferences() {
        let text="\u{feff}language=en\nshort_minutes=12\nfocus_minutes=42\nperformance_metrics=65535\nperformance_metric_order=512,1,512,garbage,3,4\nbluetooth_pinned=[\"headset\"]\nwechat_wake_method=shortcut\nwechat_wake_shortcut=Alt+F3\n";
        let mut prefs = Settings::from_records(super::super::parse_kv(text));
        assert_eq!(prefs.focus_minutes, 42);
        assert_eq!(prefs.rest_minutes, 12);
        assert_eq!(prefs.performance_metrics, 0x3ff);
        assert!(prefs.performance_temperature && prefs.bluetooth_resident_custom);
        assert_eq!(
            prefs.performance_metric_order,
            [Metric::CpuTemp, Metric::Cpu, Metric::Ram]
        );
        assert_eq!(prefs.wechat_wake_shortcut, "Alt+F3");
        prefs.performance_temperature = false;
        let file = super::super::settings_text::encode(&prefs).unwrap();
        let restored = Settings::from_records(super::super::parse_kv(&file));
        assert_eq!(restored, prefs);
    }
    #[test]
    fn explicit_temperature_switch_wins_in_either_field_order() {
        for rows in [
            "performance_temperature=0\nperformance_metrics=512",
            "performance_metrics=512\nperformance_temperature=0",
        ] {
            let prefs = Settings::from_records(super::super::parse_kv(rows));
            assert_eq!(prefs.performance_visible_metrics(), 0);
            assert_eq!(prefs.performance_metrics, 512);
        }
    }
}
