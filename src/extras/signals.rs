use super::{egui, theme, Alert, AlertSource, Card, Color32, HealthReminder, SystemHud, H, W};
use crate::bt::DeviceKind;
use egui::load::{Bytes, TexturePoll};
macro_rules! device_set{
    ($($kind:ident => $svg:literal),* $(,)?)=>{
        pub(crate) const ALL_DEVICE_KINDS:[DeviceKind;24]=[$(DeviceKind::$kind,)*];
        pub(crate) fn device_icon_source(which:DeviceKind)->egui::ImageSource<'static>{
            match which{$(DeviceKind::$kind=>egui::ImageSource::Bytes{uri:concat!("bytes://wireless/",$svg).into(),bytes:Bytes::Static(include_bytes!(concat!("../../assets/",$svg)))},)*}
        }
    }
}
device_set! {
    Headphones => "notice-fluent/headphones.svg",
    Earbuds => "device-icons/earbuds.svg",
    EarbudsStem => "device-icons/earbuds-stem.svg",
    EarbudsStemTips => "device-icons/earbuds-stem-tips.svg",
    OpenEar => "device-icons/open-ear.svg",
    Bone => "device-icons/bone.svg",
    HearingAid => "device-icons/hearing-aid.svg",
    Speaker => "notice-fluent/speaker_box.svg",
    Mic => "notice-fluent/mic.svg",
    Keyboard => "notice-fluent/keyboard.svg",
    Mouse => "device-icons/mouse-bold.svg",
    Trackpad => "device-icons/trackpad.svg",
    Pen => "notice-fluent/pen.svg",
    Presenter => "device-icons/presenter.svg",
    Remote => "notice-fluent/device_meeting_room_remote.svg",
    Gamepad => "notice-fluent/games.svg",
    JoyCon => "device-icons/joycon.svg",
    Phone => "notice-fluent/phone.svg",
    Tablet => "notice-fluent/tablet.svg",
    Watch => "device-icons/watch.svg",
    Band => "device-icons/band.svg",
    Health => "notice-fluent/heart_pulse.svg",
    Receiver24G => "notice-fluent/usb_plug.svg",
    Other => "notice-fluent/bluetooth.svg",
}
pub(crate) fn device_icon(c: &Card, kind: DeviceKind, x: f32, y: f32, size: f32) {
    device_icon_tinted(c, kind, x, y, size, Color32::WHITE);
}
pub(crate) fn device_icon_tinted(
    c: &Card,
    kind: DeviceKind,
    x: f32,
    y: f32,
    size: f32,
    tint: Color32,
) {
    let destination = c.rect(x, y, size, size);
    if !c.painter.clip_rect().intersects(destination) {
        return;
    }
    if let egui::ImageSource::Bytes { uri, bytes } = device_icon_source(kind) {
        let pixels = (destination.width() * c.ui.ctx().pixels_per_point())
            .ceil()
            .max(1.) as u32;
        let image = egui::Image::from_bytes(format!("{uri}/{pixels}.svg"), bytes)
            .fit_to_exact_size(destination.size());
        if let Ok(TexturePoll::Ready { texture }) =
            image.load_for_size(c.ui.ctx(), destination.size())
        {
            crate::skin_paint::mark_monochrome(texture.id);
            c.painter.image(
                texture.id,
                destination,
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(1.)),
                tint,
            );
            return;
        }
    }
    // Draw a local Bluetooth mark even on the first frame before texture upload.
    let line = (size * 0.085).max(0.8);
    let points = [(0.25,0.30),(0.72,0.67),(0.48,0.88),(0.48,0.12),(0.72,0.33),(0.25,0.70)];
    for two in points.windows(2) {
        let pos=|(a,b):(f32,f32)| (x+a*size,y+b*size);
        c.seg(pos(two[0]),pos(two[1]),line,tint);
    }
}
pub(crate) fn messenger_icon(card: &Card, x: f32, y: f32, client: crate::app::Messenger) {
    (client.adapter().paint_icon)(card, x, y);
}
pub(crate) fn notice_badge(card: &Card, x: f32, y: f32, item: &Alert) {
    match item.hud() {
        Some(SystemHud::Bluetooth) => {
            let ink = if item.bluetooth.map_or_else(|| super::notice_types::bluetooth_notice_content(&item.body).1=="已断开", |(_,event)| event.disconnected()) {
                Color32::from_gray(95)
            } else {
                theme::BLUE
            };
            card.circle(x, y, 11., ink);
            device_icon(
                card,
                item.bluetooth.map_or(DeviceKind::Other, |b| b.0),
                x - 7.5,
                y - 7.5,
                15.,
            );
        }
        _ => notice_icon(&card.scaled(x, y, 0.85), x, y, item),
    }
}
fn connection_icon(card: &Card, x: f32, y: f32, item: &Alert) {
    let connected = item.body.contains("已连接");
    let color = if connected { theme::GREEN } else { theme::GRAY };
    if item.body.starts_with("Wi-Fi") {
        let emitter = y + 6.;
        for radius in [4., 8., 12.] {
            card.arc(x, emitter, radius, -2.36, -0.78, 1.6, color);
        }
        card.circle(x, emitter, 1.7, color);
    } else if item.body.starts_with("以太网") {
        card.stroke(x - 8., y - 7.5, 16., 14., 2., 1.5, color);
        for i in 0..4 {
            let lane = x - 4.2 + 2.8 * i as f32;
            card.seg((lane, y - 5.), (lane, y - 1.5), 1.3, color);
        }
        card.stroke(x - 4., y + 4.5, 8., 4.5, 1., 1.4, color);
    } else {
        card.ring(x, y, 8., 1.4, color);
        card.stroke(x - 3.5, y - 8., 7., 16., 3.5, 1., color);
        card.seg((x - 7.5, y), (x + 7.5, y), 1., color);
    }
    if !connected {
        card.seg((x - 8.5, y - 8.5), (x + 8.5, y + 8.5), 1.8, theme::WHITE);
    }
}
fn power_icon(card: &Card, x: f32, y: f32, low: bool, plugged: bool) {
    let ink = match (low, plugged) {
        (true, _) => theme::RED_TOP,
        (_, true) => theme::GREEN,
        _ => theme::WHITE,
    };
    card.stroke(x - 11., y - 6., 20., 12., 3., 1.5, ink);
    card.fill(x + 10., y - 2.5, 2., 5., 1., ink);
    if plugged {
        let shape = [
            (1., -4.5),
            (-4.3, 1.),
            (-0.4, 1.),
            (-1., 4.5),
            (4.2, -1.),
            (0.5, -1.),
        ]
        .map(|(a, b)| (x + a, y + b));
        card.poly(&shape, ink);
    } else {
        card.fill(x - 8., y - 3.5, if low { 3.5 } else { 12. }, 7., 1., ink);
    }
}
pub(super) fn notice_icon(card: &Card, x: f32, y: f32, item: &Alert) {
    if item.source != AlertSource::Internal {
        crate::paint::bell(card, x, y, theme::WHITE, 0.);
        return;
    }
    if let Some(kind) = item.health() {
        kind.icon(card, x, y, 1.);
        return;
    }
    let enabled = if item.body == "已开启" {
        theme::GREEN
    } else {
        theme::GRAY
    };
    match item.hud() {
        Some(SystemHud::CapsLock) => {
            let up = [
                (0., -9.),
                (8., -1.),
                (3., -1.),
                (3., 5.),
                (-3., 5.),
                (-3., -1.),
                (-8., -1.),
            ]
            .map(|(a, b)| (x + a, y + b));
            card.poly(&up, enabled);
            card.fill(x - 4., y + 7., 8., 2., 1., enabled);
        }
        Some(SystemHud::NumLock | SystemHud::InputLanguage) => {
            let (width, height, text, ink) = if item.keyboard_hud() && item.title == "小键盘锁定"
            {
                (17., 15., "1", enabled)
            } else {
                (
                    20.,
                    17.,
                    match item.body.as_str() {
                        "中文" => crate::tr!("中", "ZH"),
                        "英语" => "EN",
                        _ => "Aa",
                    },
                    theme::GRAY,
                )
            };
            card.stroke(x - width / 2., y - height / 2., width, height, 4., 1.2, ink);
            card.centered_text(
                x,
                y,
                text,
                if text.len() == 2 { 9. } else { 10.5 },
                W::Semibold,
                if text == "1" { ink } else { theme::WHITE },
                H::Center,
            );
        }
        Some(SystemHud::Network) => connection_icon(card, x, y, item),
        Some(SystemHud::Volume) => crate::paint::speaker(card, x, y, false, theme::WHITE),
        Some(SystemHud::PowerConnected | SystemHud::OnBattery) => {
            power_icon(card, x, y, false, item.title == "电源已连接")
        }
        _ => match item.title.as_str() {
            "待办到时间了" => crate::paint::checklist(
                card,
                x,
                y,
                23.,
                Color32::from_rgb(190, 180, 255),
                Color32::from_rgb(43, 35, 66),
            ),
            "电量偏低" => power_icon(card, x, y, true, false),
            "会议提醒" => {
                use crate::calendar_ui::Source;
                let label = item.meeting.as_ref().map_or("", |(_, from)| from);
                let source = match label {
                    "本机日程" => Source::Local,
                    s if s.starts_with("邮件") => Source::Mail(""),
                    _ => Source::Calendar(
                        crate::calendar::Provider::ALL
                            .into_iter()
                            .find(|p| p.chinese_label() == label),
                    ),
                };
                crate::calendar_ui::source_icon(card, source, x - 14., y - 14., 28.);
            }
            "专注计时" => {
                crate::paint::stopwatch(&card.scaled(x, y, 0.65), x, y, 8., 0., theme::RED_TOP)
            }
            _ => crate::paint::bell(&card.scaled(x, y, 1.7), x, y, theme::GRAY, 0.),
        },
    }
}
