//! 持久化与状态模型。
//!
//! 安装版与便携包共享当前账户的 %LOCALAPPDATA%\Jino.Island，
//! 设置 DAOZAI_DATA_DIR 可使用独立的配置目录。

#[path = "capsule_profile.rs"]
mod capsule_profile;

use std::fs;
use std::path::PathBuf;
use crate::locale::Language;

mod file_commit;
mod metric_settings;
mod notification_apps;
mod presentation;
mod wake_shortcut;
pub use file_commit::atomic_write;
pub(crate) use file_commit::replace_file;
pub use notification_apps::NotificationApps;
pub use wake_shortcut::WechatWakeMethod;
pub(crate) use wake_shortcut::WechatWakeShortcut;

pub fn config_dir() -> PathBuf { capsule_profile::root() }
pub(crate) fn local_user_data() -> PathBuf { capsule_profile::local_user_data() }
pub fn prepare_capsule_profile() -> std::io::Result<()> { capsule_profile::prepare() }

/// Preserve an explicitly relative profile when the replacement starts in a different directory.
pub fn inherit_profile(command: &mut std::process::Command) {
    if let Some(dir) = capsule_profile::explicit_root() { command.env("DAOZAI_DATA_DIR", dir); }
}

fn kv_lines(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.trim_start_matches('\u{feff}').lines().filter_map(|line| {
        let (key, value) = line.split_once('=')?;
        Some((key.trim(), value.trim()))
    })
}

fn parse_kv(text: &str) -> Vec<(String, String)> {
    kv_lines(text).map(|(key, value)| (key.to_owned(), value.to_owned())).collect()
}

fn pending_health(text: &str) -> [bool; 2] {
    let mut flags = [false; 2];
    for (key, value) in kv_lines(text) {
        match key {
            "water" => flags[0] = value == "1",
            "sit" => flags[1] = value == "1",
            _ => {}
        }
    }
    flags
}
pub(crate) fn load_health_pending() -> [bool; 2] {
    fs::read_to_string(config_dir().join("health-pending.txt"))
        .map_or([false; 2], |text| pending_health(&text))
}
pub(crate) fn save_health_pending([water, sit]: [bool; 2]) {
    let root = config_dir();
    if fs::create_dir_all(&root).is_ok() {
        let file = format!("water={}\nsit={}\n", u8::from(water), u8::from(sit));
        let _ = atomic_write(&root.join("health-pending.txt"), file.as_bytes());
    }
}

mod appearance;
pub use appearance::{Dock, IslandShape, ResidentDate, Skin};

/// 岛体大小（百分比）的范围与步进。
pub const ISLAND_SIZE_MIN: u32 = 80;
pub const ISLAND_SIZE_MAX: u32 = 140;
pub const ISLAND_SIZE_STEP: u32 = 5;
/// 水平位置：-100 = 最左，0 = 居中，100 = 最右（按可移动范围的百分比）。
pub const ISLAND_OFFSET_MAX: i32 = 100;

pub fn island_size_value(value: u32) -> u32 {
    let value = value.clamp(ISLAND_SIZE_MIN, ISLAND_SIZE_MAX);
    (value + ISLAND_SIZE_STEP / 2) / ISLAND_SIZE_STEP * ISLAND_SIZE_STEP
}

// Keep a setting's storage type and factory value together. The persisted text keys
// are handled by settings_text and may be older than the in-memory field names.
macro_rules! settings {
    ($( $visibility:vis $name:ident : $value_type:ty = $initial:expr; )+) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct Settings { $( $visibility $name: $value_type, )+ }
        impl Default for Settings {
            fn default() -> Self { Self { $( $name: $initial, )+ } }
        }
    };
}

settings! {
    // Desktop and appearance.
    pub(crate) dabai: crate::dabai::Preferences = Default::default();
    pub display_id: String = String::new();
    pub language: Language = Language::default();
    pub skin: Skin = Skin::Classic;
    pub island_shape: IslandShape = IslandShape::Pill;
    pub glass_blur: bool = true;
    pub island_size: u32 = 100;
    // Along the selected monitor edge, in logical points.
    pub island_offset: i32 = 0;
    // Temporary anti-burn-in drift is independent of island_offset.
    pub oled_shift: bool = false;
    pub dock: Dock = Dock::Top;
    pub settings_theme: crate::settings_theme::SettingsTheme = Default::default();

    // Resident components and page order.
    pub pet: bool = true;
    pub minimal: bool = false;
    pub browser_minimal: bool = false;
    pub avoid_browsers: bool = true;
    pub avoid_apps: Vec<(String,String)> = Vec::new();
    pub visible_pages: [bool; 12] = { let mut pages = [true; 12]; pages[9] = false; pages };
    pub hidden_settings_pages: [bool; 12] = [false; 12];
    pub page_order: [usize; 12] = std::array::from_fn(|index| index);
    // Preserve historical positions verbatim when reading and writing an older profile.
    pub(crate) plugin_page_order: Vec<(String, usize)> = Vec::new();
    pub show_page_shortcuts: bool = true;
    pub hide_page_arrows: bool = false;
    pub show_clock: bool = true;
    pub resident_date: ResidentDate = ResidentDate::Off;
    pub show_battery: bool = true;
    pub show_weather: bool = true;
    pub show_performance: bool = true;
    pub performance_bar: crate::performance::BarStyle = Default::default();
    pub performance_metrics: u16 = 7;
    pub performance_temperature: bool = false;
    pub(crate) performance_metric_order: Vec<crate::performance::Metric> = Vec::new();
    pub performance_view: crate::performance::View = Default::default();
    pub clock_12h: bool = false;
    pub clock_period: u8 = 0;
    pub clock_seconds: bool = false;
    pub(crate) resident_order: Vec<crate::bar_layout::ResidentItem> = Vec::new();

    // System and wireless activity.
    pub system_hud: bool = true;
    pub input_language_hud: bool = true;
    pub action_faces: bool = true;
    pub bluetooth_notifications: bool = true;
    pub show_bluetooth: bool = true;
    pub bluetooth_pinned: Vec<String> = Vec::new();
    // 0 includes the percentage. 1 uses a ring and shows text for alerts.
    pub bluetooth_resident_style: u8 = 0;
    // False chooses by battery level. True limits selection to the pinned IDs.
    pub bluetooth_resident_custom: bool = false;
    pub bluetooth_battery_notifications: bool = true;

    // Messaging.
    pub read_notifications: bool = false;
    pub wechat_notifications: bool = false;
    pub wecom_notifications: bool = false;
    pub feishu_notifications: bool = false;
    pub dingtalk_notifications: bool = false;
    pub wechat_tray_open: bool = true;
    pub wechat_wake_method: WechatWakeMethod = Default::default();
    pub wechat_wake_shortcut: String = String::new();
    pub qq_only: bool = false;
    pub notification_preview: bool = false;
    pub notifications: bool = true;
    pub system_notify: bool = true;
    pub sound: bool = false;

    // Lyrics and window behavior.
    pub lyrics_enabled: bool = true;
    pub island_lyrics: bool = false;
    pub lyric_delay_ms: i32 = -350;
    pub hide_fullscreen: bool = true;
    pub exclude_from_capture: bool = false;
    pub avoid_top_bar: bool = true;
    pub top_bar_on_top: bool = false;

    // Focus and health.
    pub focus_minutes: u32 = 25;
    pub rest_minutes: u32 = 5;
    pub water_minutes: u32 = 45;
    pub serving_ml: u32 = 250;
    pub water_start: u32 = 9;
    pub water_end: u32 = 22;
    pub sit_remind: bool = true;
    pub sit_minutes: u32 = 60;
    pub lunch_rest: bool = true;
    pub lunch_start: u32 = 720;
    pub lunch_end: u32 = 810;

    // Mail, calendar and clipboard.
    pub mail_enabled: bool = true;
    pub mail_sync_operations: bool = false;
    pub mail_code_only_notifications: bool = false;
    pub mail_code: bool = true;
    pub mail_code_popup: bool = false;
    pub mail_code_hide_seconds: u32 = 60;
    // Seconds between refreshes. mail_ics below is the reminder lead in minutes.
    pub mail_interval: u32 = 120;
    pub mail_ics: u32 = 15;
    pub ignored_mail_events: Vec<String> = Vec::new();
    // Cleared after calendar setup is opened or its prompt dismissed.
    pub calendar_prompt: bool = true;
    pub calendar_auto_sync: bool = true;
    pub clipboard_history: bool = true;

    // Weather and graphics.
    pub weather_city: String = String::new();
    // A selected coordinate disambiguates cities with the same name.
    pub weather_position: Option<crate::weather::Position> = None;
    pub weather_saved: Vec<crate::weather::Position> = Vec::new();
    pub render_compat: bool = false;
    // Optional diagnostic for an automatic renderer fallback.
    pub render_compat_reason: String = String::new();
}

/// One incompatible nested setting must not discard the other modules' preferences.
fn read_dabai_preferences(text: &str) -> Option<crate::dabai::Preferences> {
    if let Ok(mut all) = serde_json::from_str::<crate::dabai::Preferences>(text) {
        // Only migrate the pre-1.2 default. Saving in this version writes atmosphere,
        // so an explicit 0.65 s selection made later is always respected.
        if all.dwell == 0.65 && !text.contains("\"atmosphere\"") { all.dwell=0.35; }
        return Some(all);
    }
    let saved = serde_json::from_str(text).ok()?;
    let mut recovered = serde_json::to_value(crate::dabai::Preferences::default()).ok()?;
    recover_preference(&mut recovered, "", &saved);
    serde_json::from_value(recovered).ok()
}

/// An obsolete field type may sit inside another preference (for example a pay schedule).
/// Deserialize the intact subtree first, then recover its independent children if necessary.
fn recover_preference(settings: &mut serde_json::Value, path: &str, saved: &serde_json::Value) {
    use serde_json::Value;
    let Some(slot) = settings.pointer_mut(path) else { return };
    let previous = std::mem::replace(slot, saved.clone());
    if serde_json::from_value::<crate::dabai::Preferences>(settings.clone()).is_ok() { return }
    *settings.pointer_mut(path).unwrap() = previous;
    match saved {
        Value::Object(fields) => {
            for (name, val) in fields {
                let key = name.replace('~', "~0").replace('/', "~1");
                recover_preference(settings, &format!("{path}/{key}"), val);
            }
        }
        Value::Array(values) if settings.pointer(path).is_some_and(Value::is_array) => {
            let original = settings.pointer(path).cloned().unwrap();
            *settings.pointer_mut(path).unwrap() = Value::Array(Vec::new());
            if serde_json::from_value::<crate::dabai::Preferences>(settings.clone()).is_err() {
                // Fixed-size arrays must keep all slots, even if one slot has the wrong type.
                *settings.pointer_mut(path).unwrap() = original;
                for (index, val) in values.iter().enumerate() {
                    recover_preference(settings, &format!("{path}/{index}"), val);
                }
            } else {
                for val in values {
                    settings.pointer_mut(path).unwrap().as_array_mut().unwrap().push(val.clone());
                    if serde_json::from_value::<crate::dabai::Preferences>(settings.clone()).is_err() {
                        settings.pointer_mut(path).unwrap().as_array_mut().unwrap().pop();
                    }
                }
            }
        }
        _ => {}
    }
}

impl Settings {
    pub fn load() -> Self {
        Self::from_records(capsule_profile::preferences(&config_dir()))
    }
    fn from_records(records:impl IntoIterator<Item=(String,String)>)->Self {
        let mut s = Self::default();
        let mut clipboard_independent=false;
        let mut resident_custom_seen=false;let mut has_dabai_preferences=false;
        let mut individual_order_seen = false;
        let mut meters=metric_settings::MeterChoices::default();
        for (k, v) in records {
            if settings_text::apply_switch(&mut s, &k, &v) || meters.apply(&mut s,&k,&v) { continue; }
            match k.as_str() {
                "clipboard_independent" => clipboard_independent=v=="1",
                "language" => s.language = Language::parse(&v),
                "dabai" => if let Some(prefs) = read_dabai_preferences(&v) {s.dabai=prefs;has_dabai_preferences=true;},
                "settings_theme" => s.settings_theme=crate::settings_theme::SettingsTheme::parse(&v),
                "display_id" => s.display_id = v,
                "skin" => {
                    // 早期测试版把胶囊当作皮肤保存。
                    if v == "pill" { s.island_shape = IslandShape::Pill; }
                    s.skin = Skin::parse(&v);
                }
                "island_shape" => s.island_shape = IslandShape::parse(&v),
                "dock" => s.dock = Dock::parse(&v),
                "island_size" => s.island_size = island_size_value(v.parse::<u32>().unwrap_or(100)),
                "island_offset" => s.island_offset = v.parse::<i32>().unwrap_or(0).clamp(-ISLAND_OFFSET_MAX, ISLAND_OFFSET_MAX),
                "pet" => s.pet = v == "1" || v.eq_ignore_ascii_case("true"),
                "minimal" => s.minimal = v == "1" || v.eq_ignore_ascii_case("true"),
                "avoid_apps" => s.avoid_apps = serde_json::from_str(&v).unwrap_or_default(),
                "resident_order" if !individual_order_seen => s.resident_order = crate::bar_layout::ResidentItem::parse_order(&v),
                "resident_order_items" if v.starts_with('[') && serde_json::from_str::<Vec<String>>(&v).is_ok() => {
                    s.resident_order = crate::bar_layout::ResidentItem::parse_order(&v);
                    individual_order_seen = true;
                }
                "page_order" => {
                    if let Ok(order)=v.split(',').map(str::parse::<usize>).collect::<Result<Vec<_>,_>>() {
                        if (8..=s.page_order.len()).contains(&order.len()) && order.iter().all(|&p|p<s.page_order.len()) {
                            let mut pages=Vec::new();
                            for page in order.into_iter().chain(s.page_order){if !pages.contains(&page){pages.push(page);}}
                            s.page_order.copy_from_slice(&pages);
                        }
                    }
                }
                "plugin_page_order" => {
                    let mut order: Vec<(String, usize)> = serde_json::from_str(&v).unwrap_or_default();
                    let mut seen = std::collections::HashSet::new();
                    order.retain(|(id, slot)| !id.is_empty() && *slot <= s.page_order.len() && seen.insert(id.clone()));
                    s.plugin_page_order = order;
                }
                "clock_period" => s.clock_period = v.parse::<u8>().ok().filter(|v|*v<=2).unwrap_or(0),
                "resident_date" => s.resident_date = ResidentDate::parse(&v),
                "visible_pages" if (6..=s.visible_pages.len()).contains(&v.len()) && v.bytes().all(|b| b==b'0' || b==b'1') => {
                    for (enabled,value) in s.visible_pages.iter_mut().zip(v.bytes()) { *enabled=value==b'1'; }
                    for enabled in s.visible_pages[..9].iter_mut().skip(v.len()){*enabled=v.bytes().any(|b|b==b'1');}
                }
                "hidden_settings_pages" if v.len()<=s.hidden_settings_pages.len() && v.bytes().all(|b| b==b'0' || b==b'1') => {
                    for (hidden,value) in s.hidden_settings_pages.iter_mut().zip(v.bytes()) { *hidden=value==b'1'; }
                }
                "wechat_wake_method" => s.wechat_wake_method = WechatWakeMethod::parse(&v),
                "wechat_wake_shortcut" => s.wechat_wake_shortcut = v,
                "bluetooth_pinned" => {
                    s.bluetooth_pinned=serde_json::from_str::<Vec<String>>(&v).unwrap_or_default();
                    // 旧版只有“固定”这一种方式：固定过设备的沿用为自定义。
                    if !resident_custom_seen {s.bluetooth_resident_custom=!s.bluetooth_pinned.is_empty();}
                }
                "bluetooth_resident_style" => s.bluetooth_resident_style=v.parse::<u8>().unwrap_or(0).min(1),
                "bluetooth_resident_custom" => {resident_custom_seen=true;s.bluetooth_resident_custom=v=="1";}
                "lyric_delay_ms" => s.lyric_delay_ms=v.parse::<i32>().unwrap_or(-350).clamp(-5000,5000),
                "focus_minutes" => s.focus_minutes = v.parse::<u32>().unwrap_or(25).clamp(1, 180),
                "rest_minutes" | "short_minutes" => s.rest_minutes = v.parse::<u32>().unwrap_or(5).clamp(1, 60),
                "water_minutes" => s.water_minutes = v.parse::<u32>().unwrap_or(45).clamp(5, 180),
                "serving_ml" => s.serving_ml = v.parse::<u32>().unwrap_or(250).clamp(50, 1000),
                "water_start" => s.water_start = v.parse::<u32>().unwrap_or(9).min(23),
                "water_end" => s.water_end = v.parse::<u32>().unwrap_or(22).min(24),
                "sit_minutes" => s.sit_minutes = v.parse::<u32>().unwrap_or(60).clamp(15, 180),
                "lunch_start" => s.lunch_start = v.parse::<u32>().unwrap_or(720).min(1439),
                "lunch_end" => s.lunch_end = v.parse::<u32>().unwrap_or(810).min(1439),
                "mail_code_hide_seconds" => s.mail_code_hide_seconds=v.parse::<u32>().unwrap_or(60).clamp(15,300),
                "mail_interval" => s.mail_interval = match v.parse::<u32>().unwrap_or(120) { 60 => 60, 300 => 300, _ => 120 },
                "ignored_mail_events" => s.ignored_mail_events = serde_json::from_str(&v).unwrap_or_default(),
                "mail_ics" => s.mail_ics = match v.parse::<u32>().unwrap_or(15) { 5 => 5, 30 => 30, _ => 15 },
                "weather_city" => s.weather_city = v.trim().to_string(),
                "weather_position" => s.weather_position=serde_json::from_str::<Option<crate::weather::Position>>(&v).ok().flatten().filter(|p|p.valid()),
                "weather_saved" => s.weather_saved=serde_json::from_str::<Vec<crate::weather::Position>>(&v).unwrap_or_default().into_iter().filter(|p|p.valid()).collect(),
                "render_compat_reason" => s.render_compat_reason = v.chars().filter(|c| !c.is_control()).take(200).collect(),
                _ => {}
            }
        }
        s.dabai.taskbar.initialize(&s.dabai.home_apps);
        meters.finish(&mut s);
        // Before the split, turning off Shelf also stopped clipboard recording.
        // Preserve that privacy choice when migrating an older profile.
        if !clipboard_independent && !s.visible_pages[crate::app::SHELF_PAGE]{s.clipboard_history=false;}
        if !s.visible_pages.contains(&true) { s.visible_pages[0]=true; }
        for (hidden,enabled) in s.hidden_settings_pages.iter_mut().zip(s.visible_pages) {
            *hidden &= !enabled;
        }
        // 旧版只有一个指定城市：迁移进已保存列表，升级后下拉框里能直接看到它。
        if let Some(position)=s.weather_position.clone().filter(|p|p.label==s.weather_city) {
            if !s.weather_saved.contains(&position) {s.weather_saved.insert(0,position);}
        }
        s.weather_saved.dedup();s.weather_saved.truncate(crate::weather::MAX_CITIES);
        if !has_dabai_preferences {
            if s.browser_minimal{s.dabai.auto_edge=true;}
            s.dabai.atmosphere.overview=Some(true);
        }
        if s.skin == Skin::GlassDark { s.glass_blur = true; }
        s
    }

    pub fn save(&self) {
        if let Ok(document) = settings_text::encode(self) {
            let _ = capsule_profile::save_document(&config_dir(), &document);
        }
    }
}

mod daily_data;
mod settings_text;
mod tasks;
pub use daily_data::{human_size, Shelf, Water};
pub use tasks::{repeat_label, repeat_tag, TodoItem, TodoList, REPEAT_ALL, REPEAT_WEEKEND, REPEAT_WORKDAYS, WEEKDAY_NAMES};
pub(crate) use tasks::weekday_names;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_profile_uses_overview_and_respects_saved_layout(){
        assert_eq!(Settings::from_records([]).dabai.atmosphere.overview,Some(true));
        let old=Settings::from_records([("dabai".into(),r#"{"home_widgets":[8,4,1,0],"atmosphere":{"overview":false},"home_tile_sizes":{"8":[132,40]}}"#.into())]);
        assert_eq!(old.dabai.atmosphere.overview,Some(false));
        assert_eq!(old.dabai.home_tile_sizes.get(&8),Some(&[132,40]));
    }
    #[test]
    fn old_reminders_are_independent_and_the_last_saved_choice_wins() {
        assert_eq!(pending_health("\u{feff}sit=1\nunknown=1\nwater=0"), [false, true]);
        assert_eq!(pending_health("sit=1\nwater=1\nsit=0"), [true, false]);
        assert_eq!(pending_health("water=on\nsit="), [false, false]);
    }

    #[test]
    fn performance_temperature_preserves_legacy_selection_and_saves_disabled_state() {
        use crate::performance::Metric;
        let _guard = crate::ui_tests::ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let dir = std::env::temp_dir().join(format!("daozai-temperature-settings-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.txt");
        let previous = std::env::var_os("DAOZAI_DATA_DIR");
        std::env::set_var("DAOZAI_DATA_DIR", &dir);

        fs::write(&path, "performance_metrics=7\n").unwrap();
        let disabled_by_default = Settings::load();
        let selected = Metric::Cpu.bit() | Metric::TEMPERATURE_MASK;
        fs::write(&path, format!("performance_metrics={selected}\n")).unwrap();
        let legacy = Settings::load();
        let mut settings = legacy.clone();
        settings.performance_temperature = false;
        settings.save();
        let disabled = Settings::load();

        match previous {
            Some(previous) => std::env::set_var("DAOZAI_DATA_DIR", previous),
            None => std::env::remove_var("DAOZAI_DATA_DIR"),
        }
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();

        assert!(!Settings::default().performance_temperature);
        assert!(!disabled_by_default.performance_temperature);
        assert!(legacy.performance_temperature);
        assert_eq!(legacy.performance_visible_metrics(), selected);
        assert!(!disabled.performance_temperature);
        assert_eq!(disabled.performance_metrics, selected);
        assert_eq!(disabled.performance_visible_metrics(), Metric::Cpu.bit());
    }

    #[test]
    fn wechat_wake_shortcut_validates_the_whole_combination() {
        let shortcut = WechatWakeShortcut::parse(" ctrl ＋ Alt + w ").unwrap();
        assert_eq!(shortcut.modifiers, WechatWakeShortcut::CTRL | WechatWakeShortcut::ALT);
        assert_eq!(shortcut.key, u16::from(b'W'));
        assert_eq!(WechatWakeShortcut::parse("Shift+F1").unwrap().key, 0x70);
        for invalid in ["", "W", "Ctrl+Ctrl+W", "Ctrl++W", "Alt+F4", "Win+W", "Alt+F13"] {
            assert!(WechatWakeShortcut::parse(invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn wechat_wake_method_preserves_existing_tray_preference() {
        let _guard = crate::ui_tests::ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let dir = std::env::temp_dir().join(format!("daozai-wechat-wake-settings-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.txt");
        let previous = std::env::var_os("DAOZAI_DATA_DIR");
        std::env::set_var("DAOZAI_DATA_DIR", &dir);

        fs::write(&path, "wechat_tray_open=0\n").unwrap();
        let legacy_off = Settings::load();
        fs::write(&path, "wechat_tray_open=1\n").unwrap();
        let mut settings = Settings::load();
        let legacy_on = settings.wechat_tray_open && settings.wechat_wake_method == WechatWakeMethod::Tray;
        settings.wechat_wake_method = WechatWakeMethod::Shortcut;
        settings.wechat_wake_shortcut = "Ctrl+Alt+W".into();
        settings.save();
        let reloaded = Settings::load();

        if let Some(previous) = previous {
            std::env::set_var("DAOZAI_DATA_DIR", previous);
        } else {
            std::env::remove_var("DAOZAI_DATA_DIR");
        }
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();

        assert!(!legacy_off.wechat_tray_open);
        assert_eq!(legacy_off.wechat_wake_method, WechatWakeMethod::Tray);
        assert!(legacy_on && reloaded.wechat_tray_open);
        assert_eq!(reloaded.wechat_wake_method, WechatWakeMethod::Shortcut);
        assert_eq!(reloaded.wechat_wake_shortcut, "Ctrl+Alt+W");
    }

    #[test]
    fn capture_exclusion_defaults_to_disabled_and_round_trips() {
        let _guard = crate::ui_tests::ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("daozai-capture-settings-{}-{nonce}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("settings.txt");
        fs::write(&path, b"hide_fullscreen=0\n").unwrap();

        let previous = std::env::var_os("DAOZAI_DATA_DIR");
        std::env::set_var("DAOZAI_DATA_DIR", &dir);
        let mut settings = Settings::load();
        let legacy_disabled = !settings.exclude_from_capture && !settings.hide_fullscreen;
        settings.exclude_from_capture = true;
        settings.save();
        let enabled = Settings::load();
        settings.exclude_from_capture = false;
        settings.save();
        let disabled = Settings::load();
        match previous {
            Some(previous) => std::env::set_var("DAOZAI_DATA_DIR", previous),
            None => std::env::remove_var("DAOZAI_DATA_DIR"),
        }
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();

        assert!(!Settings::default().exclude_from_capture);
        assert!(legacy_disabled);
        assert!(enabled.exclude_from_capture && !enabled.hide_fullscreen);
        assert!(!disabled.exclude_from_capture && !disabled.hide_fullscreen);
    }

    #[test]
    fn island_appearance_values_are_normalized() {
        assert_eq!(island_size_value(100), 100);
        assert_eq!(island_size_value(10), ISLAND_SIZE_MIN);
        assert_eq!(island_size_value(999), ISLAND_SIZE_MAX);
        assert_eq!(island_size_value(113), 115);
        assert_eq!(island_size_value(112), 110);
        for skin in Skin::ALL { assert_eq!(Skin::parse(skin.key()), skin); }
        assert_eq!(Skin::ALL, [Skin::Classic, Skin::GlassDark, Skin::Liquid]);
        assert_eq!(Skin::parse("cream"), Skin::Classic);
        assert_eq!(Skin::parse("fluid"), Skin::GlassDark);
        assert_eq!(Skin::parse("glass_light"), Skin::GlassDark);
        assert_eq!(Skin::parse("unknown"), Skin::Classic);
        assert_eq!(Skin::parse("glass"), Skin::GlassDark, "旧版本保存的毛玻璃即深色毛玻璃");
        for shape in IslandShape::ALL { assert_eq!(IslandShape::parse(shape.key()), shape); }
        assert_eq!(Settings::default().island_shape, IslandShape::Pill);
        assert_eq!(IslandShape::ALL, [IslandShape::Pill, IslandShape::Notch]);
        assert_eq!(IslandShape::parse("notch"), IslandShape::Notch);
        let mut s = Settings::default();
        assert_eq!((s.skin, s.glass_blur, s.island_scale(), s.island_offset_ratio()), (Skin::Classic, true, 1.0, 0.0));
        s.island_size = 125; s.island_offset = -250;
        assert_eq!((s.island_scale(), s.island_offset_ratio()), (1.25, -1.0));
    }

    #[test]
    fn quality_save_preserves_neighbor_and_cleans_failed_writes() {
        let dir=std::env::temp_dir().join(format!("daozai-quality-save-{}",std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path=dir.join("settings.txt");let neighbor=dir.join("settings.tmp");
        fs::write(&neighbor,b"other data").unwrap();
        let saved=atomic_write(&path,b"settings");
        let untouched=fs::read(&neighbor).ok()==Some(b"other data".to_vec());
        let blocked=dir.join("blocked.txt");fs::create_dir_all(&blocked).unwrap();
        assert!(atomic_write(&blocked,b"cannot replace directory").is_err());
        let leftovers=fs::read_dir(&dir).unwrap().flatten().filter(|e|e.path()!=path && e.path()!=neighbor && e.path()!=blocked).count();
        let failed_tmp=blocked.with_extension("tmp").exists();
        for entry in fs::read_dir(&dir).unwrap().flatten(){if entry.file_type().unwrap().is_file(){fs::remove_file(entry.path()).unwrap();}}
        fs::remove_dir(blocked).unwrap();fs::remove_dir(dir).unwrap();
        assert!(saved.is_ok() && untouched,"保存不能覆盖或移走同名 .tmp 文件");
        assert!(!failed_tmp && leftovers==0,"失败的保存应清除本次临时文件");
    }

    #[test]
    fn atomic_write_replaces_existing_settings() {
        let dir=std::env::temp_dir().join(format!("daozai-save-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(&dir).unwrap();
        let path=dir.join("settings.txt");
        atomic_write(&path,b"focus_minutes=25\n").unwrap();
        atomic_write(&path,b"focus_minutes=26\n").unwrap();
        assert_eq!(fs::read(&path).unwrap(),b"focus_minutes=26\n");
        assert!(!path.with_extension("tmp").exists(),"保存后不应遗留临时配置");
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn quality_concurrent_saves_publish_one_complete_value() {
        let dir=std::env::temp_dir().join(format!("daozai-quality-concurrent-{}",std::process::id()));fs::create_dir_all(&dir).unwrap();
        let path=dir.join("cache.lrc");let gate=std::sync::Arc::new(std::sync::Barrier::new(4));
        let workers:Vec<_>=(0..4u8).map(|byte|{let path=path.clone();let gate=gate.clone();std::thread::spawn(move||{gate.wait();atomic_write(&path,&vec![byte;128*1024])})}).collect();
        for worker in workers{worker.join().unwrap().unwrap();}
        let content=fs::read(&path).unwrap();assert_eq!(content.len(),128*1024);assert!(content.iter().all(|b|*b==content[0]));
        assert_eq!(fs::read_dir(&dir).unwrap().count(),1);fs::remove_file(path).unwrap();fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn weekly_todos_round_trip_and_reset_each_day() {
        // 2026-11-02 是周一。
        let mut weekly = TodoItem::new("周会 | 准备材料");
        weekly.repeat = 0b000_0101; // 周一、周三
        weekly.due = Some("2026-11-02 09:30".into());
        weekly.toggle("2026-11-02");
        weekly.reminded_on = Some("2026-11-02".into());
        let once = TodoItem { done_on: Some("2026-11-01".into()), reminded: true, due: Some("2026-11-01 08:00".into()), ..TodoItem::new("一次性") };
        let list = TodoList { items: vec![weekly.clone(), once.clone()] };
        let loaded = TodoList::parse(&list.serialize());
        assert_eq!(loaded.items.len(), 2);
        let w = &loaded.items[0];
        assert_eq!((w.text.as_str(), w.repeat, w.done_on.as_deref(), w.reminded_on.as_deref()), ("周会 | 准备材料", 0b101, Some("2026-11-02"), Some("2026-11-02")));
        assert!(w.done_for("2026-11-02") && !w.done_for("2026-11-04"), "重复待办第二天自动变回未完成");
        assert!(w.scheduled_on("2026-11-04") && !w.scheduled_on("2026-11-03"));
        assert!(!w.reminder_due("2026-11-02 10:00"), "当天已提醒");
        assert!(!w.reminder_due("2026-11-04 09:00") && w.reminder_due("2026-11-04 09:30"));
        assert!(!w.reminder_due("2026-11-03 10:00"), "不在选中的星期几不提醒");
        let o = &loaded.items[1];
        assert_eq!((o.repeat, o.reminded, o.done_on.as_deref()), (0, true, Some("2026-11-01")));
        assert!(o.done_for("2026-11-09") && o.scheduled_on("2026-11-03"));
        assert_eq!(loaded.progress("2026-11-03"), (1, 1));
        assert_eq!(loaded.progress("2026-11-04"), (1, 2));
        assert_eq!(loaded.display_order("2026-11-03"), vec![0, 1],"已完成事项应排在其他日期的未完成事项后面");
        assert_eq!(repeat_label(REPEAT_WORKDAYS), "工作日");
        assert_eq!(repeat_label(0b101_0101), "每周一、三、五、日");
        assert_eq!(repeat_tag(0b001_0101), "周一三五");
    }

    #[test]
    fn human_size_formats_units() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(1024), "1.0 KB");
        assert_eq!(human_size(1536 * 1024), "1.5 MB");
        assert_eq!(human_size(2 * 1024 * 1024 * 1024), "2.0 GB");
    }

    #[test]
    fn water_percent_clamps_at_100() {
        let w = Water { drunk_ml: 1000, ..Water::default() };
        assert!((w.percent() - 50.0).abs() < 0.01);
        let w = Water { drunk_ml: 5000, ..w };
        assert!((w.percent() - 100.0).abs() < 0.01);
    }
}

#[test]
fn island_122_legacy_hover_and_explicit_dwell(){
    for (text,delay) in [(r#"{"dwell":0.65}"#,0.35),(r#"{"dwell":0.65,"atmosphere":{}}"#,0.65),(r#"{"dwell":1.4}"#,1.4)] {
        assert_eq!(read_dabai_preferences(text).unwrap().dwell,delay);
    }
}
