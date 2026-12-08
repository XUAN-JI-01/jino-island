use super::*;
use super::{
    meter::{lightning, Meter},
    state::{charge, connected, eligible, fresh, percent, reading_age, receiver_note, unavailable},
};
use crate::app::{Env, PW};
enum DetailAction {
    Return,
    Pin,
    Stay,
}
fn details_tip(d: &Device, linked: bool, name: &str) -> String {
    let description = if let Some(r) = d.reading.as_ref() {
        format!("{} · {}", r.source.label(), reading_age(r))
    } else if d.kind == DeviceKind::Receiver24G {
        receiver_note().to_owned()
    } else if linked {
        format!("{} · {}", connected(), unavailable(d))
    } else {
        crate::tr!("正在读取电量", "Reading battery level").to_owned()
    };
    format!("{name}\n{description}")
}
struct Tile {
    width: f32,
    gap: f32,
    radius: f32,
    stroke: f32,
    symbol: f32,
    y: f32,
    number: (f32, f32),
    name: (f32, f32),
}
impl Tile {
    fn for_count(count: usize) -> Self {
        match count {
            5.. => Self {
                width: 64.,
                gap: 4.,
                radius: 23.,
                stroke: 3.5,
                symbol: 19.,
                y: 78.,
                number: (118., 13.),
                name: (136., 9.5),
            },
            _ => Self {
                width: 82.,
                gap: 12.,
                radius: 29.,
                stroke: 4.,
                symbol: 24.,
                y: 80.,
                number: (127., 15.),
                name: (146., 10.),
            },
        }
    }
}
impl App {
    pub(crate) fn page_wireless(&mut self, c: &Card, env: &Env) {
        self.wireless_enter_at.get_or_insert(self.t);
        let count = self.wireless_devices.len();
        if count == 0 {
            c.section([34.,35.,351.,119.],theme::CYAN,true);
            crate::extras::device_icon(c, DeviceKind::Other, PW / 2. - 18., 51., 36.);
            let heading = if env.bt_ready {
                crate::tr!("还没有连接的设备", "No connected devices")
            } else {
                crate::tr!("正在读取无线设备", "Reading wireless devices")
            };
            c.text(
                PW / 2.,
                112.,
                heading,
                13.,
                W::Semibold,
                theme::WHITE,
                H::Center,
            );
            c.text(
                PW / 2.,
                135.,
                crate::tr!(
                    "连接蓝牙设备或插入支持的 2.4G 接收器",
                    "Connect a Bluetooth device or a supported 2.4 GHz receiver"
                ),
                10.5,
                W::Regular,
                theme::DIM,
                H::Center,
            );
            self.wireless_focus = None;
            return;
        }
        let focus = if count == 1 {
            Some(0)
        } else {
            self.wireless_focus
                .as_ref()
                .and_then(|id| self.wireless_devices.iter().position(|d| &d.id == id))
        };
        if let Some(index) = focus {
            match self.wireless_detail(c, index, count > 1) {
                DetailAction::Return => self.wireless_focus = None,
                DetailAction::Pin => self.wireless_pin(index),
                DetailAction::Stay => {}
            }
            return;
        }
        self.wireless_focus = None;
        let capacity = if count > 6 { 4 } else { count };
        let pages = count.div_ceil(capacity);
        let page = self.wireless_offset.min(pages - 1);
        self.wireless_offset = page;
        let start = page * capacity;
        let end = count.min(start + capacity);
        let tile = Tile::for_count(capacity);
        let length = (end - start) as f32;
        let total_gaps = (length - 1.) * tile.gap;
        let cell = tile.width.min((PW - 72. - total_gaps) / length);
        let edge = (PW - length * cell - total_gaps) * 0.5;
        for (column, d) in self.wireless_devices[start..end].iter().enumerate() {
            let left = edge + column as f32 * (cell + tile.gap);
            let center = left + cell * 0.5;
            let top = tile.y - tile.radius - 6.;
            let hit = c.hit(
                left,
                top,
                cell,
                tile.name.0 + 8. - top,
                ("wireless-device", &d.id),
            );
            let over = hit.hovered();
            let opened = hit.clicked();
            let meter = Meter::new(self, d, Some(column));
            if over {
                hit.on_hover_text(details_tip(d, meter.linked, self.settings.dabai.wireless_name(&d.id, &d.name)));
            }
            c.section([left,top-1.,cell,(tile.name.0-top+12.).max(30.)],theme::CYAN,over);
            let card = c.faded(if d.connected { 1. } else { 0.4 });
            meter.ring(
                &card,
                center,
                tile.y,
                tile.radius,
                tile.stroke,
                tile.symbol,
                over,
            );
            let shown = ((meter.enter - 0.25) / 0.55).clamp(0., 1.);
            let rise = 6. * (1. - anim::ease_out_cubic(shown));
            let captions = card.faded(shown);
            meter.value(
                &captions,
                center,
                tile.number.0 + rise,
                tile.number.1,
                H::Center,
            );
            let fitted = captions.fit(self.settings.dabai.wireless_name(&d.id, &d.name), tile.name.1, W::Regular, cell - 2.);
            captions.centered_text(
                center,
                tile.name.0 + rise,
                &fitted,
                tile.name.1,
                W::Regular,
                if over { theme::WHITE } else { theme::DIM },
                H::Center,
            );
            if opened {
                self.wireless_focus = Some(d.id.clone());
            }
        }
        if pages <= 1 {
            return;
        }
        c.text(
            322.,
            178.,
            &format!("{} / {pages}", page + 1),
            9.5,
            W::Regular,
            theme::GRAY,
            H::Center,
        );
        for (next, x, label) in [(false, 296., "‹"), (true, 348., "›")] {
            c.text(x, 179., label, 15., W::Semibold, theme::WHITE, H::Center);
            if c.hit(x - 12., 165., 24., 20., ("wireless-page", next))
                .clicked()
            {
                self.wireless_offset = if next {
                    (page + 1) % pages
                } else {
                    (page + pages - 1) % pages
                };
            }
        }
    }
    fn wireless_detail(&self, c: &Card, index: usize, allow_back: bool) -> DetailAction {
        c.section([34.,36.,143.,129.],theme::CYAN,true);
        c.section([183.,36.,203.,129.],theme::CYAN,false);
        let d = &self.wireless_devices[index];
        let mut exit = false;
        if allow_back {
            let width = c.text(
                15.,
                25.,
                crate::tr!("‹ 无线", "‹ Wireless"),
                theme::size::TITLE,
                W::Bold,
                theme::WHITE,
                H::Left,
            );
            c.text(
                16.5 + width,
                25.,
                crate::tr!("设备", "Device"),
                theme::size::TITLE,
                W::Bold,
                theme::CYAN,
                H::Left,
            );
            let title = c.hit(6., 4., width + 46., 30., "wireless-back");
            let body = c
                .hit(36., 46., 346., 100., "wireless-detail-back")
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            exit = title.clicked() || body.clicked();
        }
        let parts = d
            .airpods
            .as_ref()
            .filter(|p| d.connected && p.headset.is_none());
        let mut meter = Meter::new(self, d, Some(0));
        meter.linked |= parts.is_some() && d.battery.is_none();
        meter.ring(c, 112., 100., 50., 6., 38., false);
        let x = 190.;
        c.centered_text(
            x,
            66.,
            &c.fit(self.settings.dabai.wireless_name(&d.id, &d.name), 15., W::Bold, 190.),
            15.,
            W::Bold,
            theme::WHITE,
            H::Left,
        );
        let completed = if exit {
            DetailAction::Return
        } else {
            DetailAction::Stay
        };
        if d.kind == DeviceKind::Receiver24G && d.reading.is_none() {
            meter.linked = true;
            meter.value(c, x, 101., 26., H::Left);
            c.text(
                x,
                140.,
                receiver_note(),
                10.5,
                W::Regular,
                theme::DIM,
                H::Left,
            );
            return completed;
        }
        let mut marker = x;
        let reading = if let Some(parts) = parts {
            let mut newest: Option<&BatteryReading> = None;
            let samples = [
                (crate::tr!("左耳", "Left"), parts.left.as_ref()),
                (crate::tr!("右耳", "Right"), parts.right.as_ref()),
                (crate::tr!("充电盒", "Charging case"), parts.case.as_ref()),
            ];
            for (idx, (label, sample)) in samples.into_iter().enumerate() {
                let left = x + 67. * idx as f32;
                c.centered_text(left, 88., label, 10.5, W::Regular, theme::DIM, H::Left);
                match sample.filter(|s| fresh(s.observed)) {
                    None => {
                        c.centered_text(
                            left,
                            111.,
                            crate::tr!("未知", "Unknown"),
                            12.,
                            W::Semibold,
                            theme::DIM,
                            H::Left,
                        );
                    }
                    Some(s) => {
                        if newest.is_none_or(|v| s.observed > v.observed) {
                            newest = Some(s);
                        }
                        let ink = level_color(s.percent);
                        let extra = if s.charging == Some(true) {
                            lightning(c, left + 3., 111., 10., ink);
                            8.
                        } else {
                            0.
                        };
                        c.centered_text(
                            left + extra,
                            111.,
                            &percent(s.percent, Some(s)),
                            14.,
                            W::Bold,
                            ink,
                            H::Left,
                        );
                    }
                }
            }
            newest
        } else {
            meter.value(c, x, 101., if meter.linked { 26. } else { 34. }, H::Left);
            match charge(d, meter.fx) {
                Some(true) => {
                    marker += 10.
                        + c.text(
                            marker,
                            140.,
                            crate::tr!("充电中", "Charging"),
                            10.5,
                            W::Semibold,
                            color(d, meter.fx),
                            H::Left,
                        )
                }
                None if d.reading.is_some() && !d.stale_at(Instant::now()) => {
                    c.text(
                        x,
                        126.,
                        crate::tr!("充电状态未知", "Charge status unknown"),
                        10.5,
                        W::Regular,
                        theme::DIM,
                        H::Left,
                    );
                }
                _ => {}
            }
            d.reading.as_ref()
        };
        let caption = reading.map_or_else(
            || {
                if meter.linked {
                    unavailable(d)
                } else {
                    crate::tr!("正在读取电量", "Reading battery level")
                }
            },
            |r| r.source.label(),
        );
        marker += 10. + c.text(marker, 140., caption, 10.5, W::Regular, theme::DIM, H::Left);
        if let Some(r) = reading {
            c.text(
                marker,
                140.,
                &reading_age(r),
                10.5,
                W::Regular,
                theme::DIM,
                H::Left,
            );
        }
        if !eligible(d, Instant::now()) {
            return completed;
        }
        let automatic = !self.settings.bluetooth_resident_custom;
        let on = self.settings.show_bluetooth
            && if automatic {
                self.wireless_slots().contains(&Some(index))
            } else {
                self.settings.bluetooth_pinned.contains(&d.id)
            };
        c.fill(
            x,
            151.,
            24.,
            14.,
            7.,
            if on { theme::CYAN } else { theme::TRACK },
        );
        c.circle(
            x + if on { 17. } else { 7. },
            158.,
            5.,
            if on { Color32::BLACK } else { theme::DIM },
        );
        let label = crate::tr!("常驻显示", "Pin on island");
        c.centered_text(
            x + 31.,
            158.,
            label,
            10.5,
            W::Regular,
            if on { theme::WHITE } else { theme::DIM },
            H::Left,
        );
        let hint = if !on {
            crate::tr!(
                "在灵动胶囊常驻显示这台设备",
                "Pin this device on the capsule"
            )
        } else if automatic {
            crate::tr!(
                "取消这台设备的常驻，保留其他常驻设备",
                "Unpin this device and keep the other pinned devices"
            )
        } else {
            crate::tr!("取消这台设备的常驻", "Unpin this device")
        };
        let pin = c
            .hit(x - 4., 147., 92., 22., ("wireless-pin", &d.id))
            .on_hover_text(hint);
        pin.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, label));
        if pin.clicked() {
            DetailAction::Pin
        } else {
            completed
        }
    }
}
