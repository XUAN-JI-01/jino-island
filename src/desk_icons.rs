// Lucide SVGs. The original license is included with the artwork.
pub(crate) fn svg(key: &str) -> (&'static str, &'static [u8]) {
    match key {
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
