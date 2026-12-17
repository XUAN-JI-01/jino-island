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
pub(crate) fn notice_badge(card: &Card, x: f32, y: f32, item: &Alert, fresh: bool) {
    match item.hud() {
        Some(SystemHud::Bluetooth) => {
            let down=item.bluetooth.map_or_else(|| super::notice_types::bluetooth_notice_content(&item.body).1=="已断开", |(_,event)| event.disconnected());
            let level=item.last_wireless_battery.or_else(||super::notice_types::bluetooth_notice_content(&item.body).2);
            let charging=matches!(item.bluetooth,Some((_,super::WirelessEvent::Charging)));
            let ink=if down{theme::GRAY}else if charging{theme::GREEN}else{match level {Some(0..=20)=>theme::RED_TOP,Some(21..=40)=>Color32::from_rgb(255,182,64),Some(_)=>theme::GREEN,None=>theme::BLUE}};
            let top=-std::f32::consts::FRAC_PI_2;
            card.ring(x,y,8.8,2.6,Color32::from_gray(35));
            let gap=if charging{0.48}else{0.};
            card.arc(x,y,8.8,top+gap,top+std::f32::consts::TAU*if charging||down{1.}else{level.unwrap_or(100).min(100) as f32/100.}-gap,2.6,ink);
            device_icon(card,item.bluetooth.map_or(DeviceKind::Other, |b|b.0),x-5.5,y-5.5,11.);
            if charging{crate::desk_ui::icon(card,"zap",x-4.,y-13.,8.,theme::WHITE);}
        }
        Some(hud @ (SystemHud::NumLock | SystemHud::CapsLock | SystemHud::InputLanguage))=>key_state(card,x,y,hud,item),
        Some(SystemHud::Network)=>network_state(card,x,y,item),
        Some(SystemHud::PowerConnected|SystemHud::OnBattery|SystemHud::FullPower|SystemHud::Volume|SystemHud::Peripheral) => {
            let shifted=card.shifted(x-(crate::app::HUD_W-18.),y-crate::app::BAR_H/2.);
            super::notice_draw::small_meter(&shifted,item,fresh);
        }
        _ => notice_icon(&card.scaled(x, y, 0.85), x, y, item),
    }
}
pub(super) fn key_state(card:&Card,x:f32,y:f32,hud:SystemHud,item:&Alert){
    let green=Color32::from_rgb(48,209,88);
    let ink=if item.body=="已开启"{green}else{Color32::from_gray(181)};
    if hud==SystemHud::CapsLock {
        crate::desk_ui::icon(card,"arrow-big-up",x-9.,y-9.,18.,ink);
        return;
    }
    let key=if hud==SystemHud::NumLock {"1"}else{match item.body.as_str(){
        "中文"|"中"|"ZH"=>crate::tr!("中","ZH"),"英语"|"英"|"EN"=>crate::tr!("英","EN"),
        "日语"=>crate::tr!("日","JA"),"韩语"=>crate::tr!("韩","KO"),
        _=>item.body.as_str(),
    }};
    let small=key.chars().count()>1;
    let size=if small{8.0}else{11.8};
    let label=card.fit(key,size,W::Semibold,15.);
    card.stroke(x-8.5,y-8.5,17.,17.,3.,1.25,ink);
    card.centered_text(x,y,&label,size,W::Semibold,ink,H::Center);
}
pub(super) fn network_state(card:&Card,x:f32,y:f32,item:&Alert){
    let connected=item.body.ends_with("已连接");
    let key=if item.body.starts_with("以太网"){"ethernet-port"}else if connected{"wifi"}else{"wifi-off"};
    crate::desk_ui::icon(card,key,x-9.,y-9.,18.,if connected{theme::GREEN}else{Color32::from_rgb(255,84,84)});
}
fn peripheral(c:&Card,x:f32,y:f32,item:&Alert){
    let (glyph,ink)=match item.title.as_str(){
        "蓝牙已开启"=>("radio-bluetooth",theme::GREEN),"蓝牙已关闭"=>("bluetooth-off",theme::GRAY),
        "USB 已接入"=>("usb",theme::GREEN),"USB 已弹出"=>("triangle",theme::GRAY),
        "正在打印"=>("printer",theme::BLUE),"打印已取消"=>("circle-x",Color32::from_rgb(255,84,84)),
        _=>("printer",theme::GREEN)
    };
    crate::desk_ui::icon(c,glyph,x-8.,y-8.,16.,ink);
    if item.title=="USB 已弹出"{c.fill(x-5.5,y+6.,11.,1.4,0.7,ink);}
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
    match item.hud() {
        Some(hud @ (SystemHud::NumLock|SystemHud::CapsLock|SystemHud::InputLanguage)) =>
            key_state(card,x,y,hud,item),
        Some(SystemHud::Network) => network_state(card,x,y,item),
        Some(SystemHud::Peripheral) => peripheral(card,x,y,item),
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
