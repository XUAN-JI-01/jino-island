use super::{island_size_value, Settings, ISLAND_OFFSET_MAX};
use std::{fmt::Display, io::{self, Write}};

/// The on-disk format is deliberately line based: old versions can still use this file.
struct Document(Vec<u8>);

/// Legacy opt-in and opt-out flags differ in how they interpret malformed digits.
pub(super) fn apply_switch(s: &mut Settings, key: &str, value: &str) -> bool {
    macro_rules! read_switches {
        (one: [$($one:ident),*], unless_zero: [$($default_on:ident),*]) => {
            match key {
                $(stringify!($one) => s.$one = value == "1",)*
                $(stringify!($default_on) => s.$default_on = value != "0",)*
                _ => return false,
            }
        };
    }
    read_switches!(one: [
        browser_minimal, show_page_shortcuts, hide_page_arrows, clock_12h, clock_seconds,
        read_notifications, wechat_notifications, wecom_notifications, feishu_notifications, dingtalk_notifications,
        wechat_tray_open, qq_only, notification_preview, sound, island_lyrics,
        exclude_from_capture, top_bar_on_top, mail_sync_operations, mail_code_only_notifications, mail_code_popup,
        render_compat
    ], unless_zero: [
        glass_blur, oled_shift, avoid_browsers, show_battery, show_clock,
        show_weather, show_performance, system_hud, input_language_hud, bluetooth_notifications,
        show_bluetooth, bluetooth_battery_notifications, notifications, system_notify, lyrics_enabled,
        hide_fullscreen, avoid_top_bar, sit_remind, lunch_rest, mail_enabled,
        mail_code, calendar_prompt, calendar_auto_sync, clipboard_history
    ]);
    true
}

impl Document {
    fn value(&mut self, key: &str, value: impl Display) {
        writeln!(self.0, "{key}={value}").expect("writing to Vec");
    }
    fn json(&mut self, name: &str, data: &impl serde::Serialize) -> io::Result<()> {
        write!(self.0, "{name}=")?;
        serde_json::to_writer(&mut self.0, data).map_err(io::Error::other)?;
        self.0.push(b'\n');
        Ok(())
    }
    fn series(&mut self, key: &str, delimiter: &[u8], values: impl IntoIterator<Item = impl Display>) {
        self.0.extend_from_slice(key.as_bytes());
        self.0.push(b'=');
        for (index, value) in values.into_iter().enumerate() {
            if index != 0 { self.0.extend_from_slice(delimiter); }
            write!(self.0, "{value}").expect("writing to Vec");
        }
        self.0.push(b'\n');
    }
}

pub(super) fn encode(s: &Settings) -> io::Result<String> {
    let mut doc = Document(Vec::with_capacity(4096));
    doc.value("clipboard_independent",1);
    macro_rules! flags {
        ($($flag:ident),+ $(,)?) => { $( doc.value(stringify!($flag), u8::from(s.$flag)); )+ };
    }
    macro_rules! values {
        ($($field:ident),+ $(,)?) => { $( doc.value(stringify!($field), &s.$field); )+ };
    }
    macro_rules! names {
        ($($field:ident),+ $(,)?) => { $( doc.value(stringify!($field), s.$field.key()); )+ };
    }
    macro_rules! objects {
        ($($field:ident),+ $(,)?) => { $( doc.json(stringify!($field), &s.$field)?; )+ };
    }
    names!(language, skin, island_shape, dock, settings_theme, resident_date, performance_bar, performance_view, wechat_wake_method);
    values!(display_id, clock_period, performance_metrics, bluetooth_resident_style, lyric_delay_ms,
        focus_minutes, rest_minutes, water_minutes, serving_ml, water_start, water_end, sit_minutes,
        lunch_start, lunch_end, mail_code_hide_seconds, mail_interval, mail_ics, weather_city, render_compat_reason);
    flags!(glass_blur, oled_shift, pet, minimal, browser_minimal, avoid_browsers, show_page_shortcuts,
        hide_page_arrows, show_performance, performance_temperature, clock_12h, clock_seconds, show_battery,
        show_clock, show_weather, read_notifications, wechat_notifications, wecom_notifications,
        feishu_notifications, dingtalk_notifications, wechat_tray_open, qq_only, notification_preview,
        system_hud, input_language_hud, bluetooth_notifications, show_bluetooth, bluetooth_resident_custom,
        bluetooth_battery_notifications, notifications, system_notify, sound, lyrics_enabled, island_lyrics,
        hide_fullscreen, exclude_from_capture, avoid_top_bar, top_bar_on_top, sit_remind, lunch_rest,
        mail_enabled, mail_sync_operations, mail_code_only_notifications, mail_code, mail_code_popup,
        calendar_prompt, calendar_auto_sync, clipboard_history, render_compat);
    doc.value("island_offset", s.island_offset.clamp(-ISLAND_OFFSET_MAX, ISLAND_OFFSET_MAX));
    doc.value("island_size", island_size_value(s.island_size));
    doc.series("wechat_wake_shortcut", b"", s.wechat_wake_shortcut.chars().filter(|ch| !ch.is_control()));
    doc.series("visible_pages", b"", s.visible_pages.map(u8::from));
    doc.series("hidden_settings_pages", b"", s.hidden_settings_pages.map(u8::from));
    doc.series("page_order", b",", &s.page_order);
    doc.series("performance_metric_order", b",", s.performance_metric_order.iter().map(|metric| metric.bit()));
    doc.series("resident_order", b",", crate::bar_layout::ResidentItem::legacy_order(&s.resident_order));
    doc.json("resident_order_items", &s.resident_order.iter().map(|entry| entry.key()).collect::<Vec<_>>())?;
    objects!(dabai, avoid_apps, plugin_page_order, bluetooth_pinned, ignored_mail_events, weather_position, weather_saved);
    String::from_utf8(doc.0).map_err(io::Error::other)
}
