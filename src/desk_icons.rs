// Lucide SVGs. The original license is included with the artwork.
pub(crate) fn svg(key: &str) -> (&'static str, &'static [u8]) {
    match key {
        "sun"=>("jino-bright",br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" stroke="white" fill="none" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="4.5"/><path d="M12 1v2m0 18v2M1 12h2m18 0h2M4 4l1.5 1.5m13 13L20 20M4 20l1.5-1.5m13-13L20 4"/></svg>"#),
        "volume-2"=>("jino-volume",br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="white" d="M2 8h5l6-5v18l-6-5H2z"/><path d="M16 8a6 6 0 0 1 0 8m3-11a10 10 0 0 1 0 14" stroke="white" stroke-width="2" stroke-linecap="round" fill="none"/></svg>"#),
        "calculator"=>("jino-calc",br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" stroke="white" stroke-width="2" fill="none" stroke-linecap="round"><rect x="4" y="2" width="16" height="20" rx="3"/><path d="M8 7h8M8 12h.1m4 0h.1m4 0h.1M8 17h.1m4 0h.1m4 0h.1"/></svg>"#),
        "circle-x" => ("notice-dismiss_circle", include_bytes!("../assets/notice-fluent/dismiss_circle.svg")),
        "headphones" => ("notice-headphones", include_bytes!("../assets/notice-fluent/headphones.svg")),
        "smartphone" => ("notice-phone", include_bytes!("../assets/notice-fluent/phone.svg")),
        "keyboard" => ("notice-keyboard", include_bytes!("../assets/notice-fluent/keyboard.svg")),
        "speaker" => ("notice-speaker_box", include_bytes!("../assets/notice-fluent/speaker_box.svg")),
        "wifi" => ("notice-wifi_1", include_bytes!("../assets/notice-fluent/wifi_1.svg")),
        "wifi-off" => ("notice-wifi_off", include_bytes!("../assets/notice-fluent/wifi_off.svg")),
        "bluetooth-off" => ("notice-bluetooth_disabled", include_bytes!("../assets/notice-fluent/bluetooth_disabled.svg")),
        "radio-bluetooth" => ("notice-bluetooth", include_bytes!("../assets/notice-fluent/bluetooth.svg")),
        "plug-zap" => ("notice-plug_connected", include_bytes!("../assets/notice-fluent/plug_connected.svg")),
        "zap" => ("notice-flash", include_bytes!("../assets/notice-fluent/flash.svg")),
        "battery-low" => ("notice-battery_1", include_bytes!("../assets/notice-fluent/battery_1.svg")),
        "circle-check" => ("notice-checkmark_circle", include_bytes!("../assets/notice-fluent/checkmark_circle.svg")),
        "printer" => ("notice-print", include_bytes!("../assets/notice-fluent/print.svg")),
        "usb" => ("notice-usb", include_bytes!("../assets/notice-fluent/usb.svg")),
        "armchair" => ("notice-seat", include_bytes!("../assets/notice-fluent/seat.svg")),
        "arrow-big-up" => ("notice-keyboard_shift", include_bytes!("../assets/notice-fluent/keyboard_shift.svg")),
        "triangle" => ("notice-triangle", include_bytes!("../assets/notice-fluent/triangle.svg")),
        "mouse" => ("mouse", include_bytes!("../assets/desk-lucide/mouse.svg")),
        "ethernet-port" => ("ethernet-port", include_bytes!("../assets/desk-lucide/ethernet-port.svg")),
        "glass-water" => ("glass-water", include_bytes!("../assets/desk-lucide/glass-water.svg")),
        "check-check" => ("check-check", include_bytes!("../assets/desk-lucide/check-check.svg")),
        "trash-2" => ("trash-2", include_bytes!("../assets/desk-lucide/trash-2.svg")),
        "house" => ("house", include_bytes!("../assets/desk-lucide/house.svg")),
        "bot" => ("bot", include_bytes!("../assets/desk-lucide/bot.svg")),
        "messages-square" => ("messages-square", include_bytes!("../assets/desk-lucide/messages-square.svg")),
        "music-2" => ("music-2", include_bytes!("../assets/desk-lucide/music-2.svg")),
        "timer" => ("timer", include_bytes!("../assets/desk-lucide/timer.svg")),
        "heart-pulse" => ("heart-pulse", include_bytes!("../assets/desk-lucide/heart-pulse.svg")),
        "folder-input" => ("folder-input", include_bytes!("../assets/desk-lucide/folder-input.svg")),
        "list-checks" => ("list-checks", include_bytes!("../assets/desk-lucide/list-checks.svg")),
        "mail" => ("mail", include_bytes!("../assets/desk-lucide/mail.svg")),
        "gauge" => ("gauge", include_bytes!("../assets/desk-lucide/gauge.svg")),
        "calendar-days" => ("calendar-days", include_bytes!("../assets/desk-lucide/calendar-days.svg")),
        "cloud-sun" => ("cloud-sun", include_bytes!("../assets/desk-lucide/cloud-sun.svg")),
        "activity" => ("activity", include_bytes!("../assets/desk-lucide/activity.svg")),
        "bluetooth" => ("bluetooth", include_bytes!("../assets/desk-lucide/bluetooth.svg")),
        "clipboard-list" => ("clipboard-list", include_bytes!("../assets/desk-lucide/clipboard-list.svg")),
        "notebook-pen" => ("notebook-pen", include_bytes!("../assets/desk-lucide/notebook-pen.svg")),
        "clock-3" => ("clock-3", include_bytes!("../assets/desk-lucide/clock-3.svg")),
        "calendar-heart" => ("calendar-heart", include_bytes!("../assets/desk-lucide/calendar-heart.svg")),
        "coins" => ("coins", include_bytes!("../assets/desk-lucide/coins.svg")),
        "terminal" => ("terminal", include_bytes!("../assets/desk-lucide/terminal.svg")),
        "blocks" => ("blocks", include_bytes!("../assets/desk-lucide/blocks.svg")),
        "ellipsis" => ("ellipsis", include_bytes!("../assets/desk-lucide/ellipsis.svg")),
        "settings" => ("settings", include_bytes!("../assets/desk-lucide/settings.svg")),
        "arrow-up-right" => ("arrow-up-right", include_bytes!("../assets/desk-lucide/arrow-up-right.svg")),
        "grip-vertical" => ("grip-vertical", include_bytes!("../assets/desk-lucide/grip-vertical.svg")),
        "panels-top-left" => ("panels-top-left", include_bytes!("../assets/desk-lucide/panels-top-left.svg")),
        "bell" => ("bell", include_bytes!("../assets/desk-lucide/bell.svg")),
        "palette" => ("palette", include_bytes!("../assets/desk-lucide/palette.svg")),
        "map-pin" => ("map-pin", include_bytes!("../assets/desk-lucide/map-pin.svg")),
        "settings-2" => ("settings-2", include_bytes!("../assets/desk-lucide/settings-2.svg")),
        "info" => ("info", include_bytes!("../assets/desk-lucide/info.svg")),
        _ => ("blocks", include_bytes!("../assets/desk-lucide/blocks.svg")),
    }
}

#[cfg(test)]
#[test]
fn toolbar_house_raster_accepts_the_same_tint_as_the_other_tabs() {
    for size in [15, 19, 23, 30] {
        for key in ["house", "settings-2", "bot"] {
            let mask = egui_extras::image::load_svg_bytes_with_size(
                svg(key).1, Some(eframe::egui::load::SizeHint::Width(size)),
            ).unwrap();
            // The SVG loader premultiplies its antialiased boundary a second time.
            // Solid strokes must be bright neutral masks or the toolbar cannot tint them.
            assert!(mask.pixels.iter().all(|p| p.r() == p.g() && p.g() == p.b()));
            assert!(mask.pixels.iter().any(|p| p.a() > 200 && p.r() > 185),
                "{key} at {size} cannot take the toolbar tint");
        }
    }
}
