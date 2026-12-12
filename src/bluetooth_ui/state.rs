use super::*;
use crate::extras::{Alert, AlertSource, WirelessEvent};
const COOL_DOWN: f64 = 600.;
#[derive(Debug, Default, Clone)]
pub(crate) struct WirelessFx {
    sample: Option<(BatterySource, u8)>,
    visual_level: u8,
    pub(super) start_color: Option<Color32>,
    charge: Option<(bool, u8, Instant)>,
    pub morph: Option<(u8, f64)>,
    pub plug: Option<f64>,
    pub unplug: Option<f64>,
    pub full: Option<f64>,
    pub nudge: Option<f64>,
}
fn band(percent: u8) -> usize {
    match percent {
        0..=9 => 0,
        10..=19 => 1,
        20..=49 => 2,
        _ => 3,
    }
}
pub(crate) fn level_color(percent: u8) -> Color32 {
    [theme::RED, theme::ORANGE, theme::YELLOW, theme::GREEN][band(percent)]
}
pub(super) fn fresh(at: Instant) -> bool {
    Instant::now().saturating_duration_since(at) <= crate::bt::FRESH_FOR
}
pub(super) fn eligible(d: &Device, now: Instant) -> bool {
    d.kind != DeviceKind::Receiver24G || d.connected && (d.battery.is_some() || (d.icon_kind()==DeviceKind::Mouse && charge(d,None)==Some(true))) && !d.stale_at(now)
}
fn display_level(d: &Device, fx: Option<&WirelessFx>) -> Option<u8> {
    d.battery.map(|value| {
        fx.filter(|state| state.sample.is_some())
            .map_or(value, |state| state.visual_level)
    })
}
pub(crate) fn color(d: &Device, fx: Option<&WirelessFx>) -> Color32 {
    if d.stale_at(Instant::now()) {
        return theme::DIM;
    }
    display_level(d, fx).map_or(theme::DIM, level_color)
}
pub(crate) fn charge(d: &Device, fx: Option<&WirelessFx>) -> Option<bool> {
    if d.stale_at(Instant::now()) {
        return None;
    }
    d.reading
        .as_ref()
        .and_then(|sample| sample.charging)
        .or_else(|| {
            d.charging_only
                .filter(|(_, time)| fresh(*time))
                .map(|(plugged, _)| plugged)
        })
        .or_else(|| {
            if d.id.starts_with("usb:"){return None;}
            fx.and_then(|state| state.charge)
                .filter(|(_, _, time)| fresh(*time))
                .map(|(plugged, _, _)| plugged)
        })
}
pub(super) fn low(d: &Device, fx: Option<&WirelessFx>) -> bool {
    display_level(d, fx).is_some_and(|p| p < 20)
        && !d.stale_at(Instant::now())
        && charge(d, fx) != Some(true)
}
pub(super) fn percent(value: u8, r: Option<&BatteryReading>) -> String {
    if r.is_some_and(|r| r.approximate) {
        format!("≈{value}%")
    } else {
        format!("{value}%")
    }
}
pub(super) fn battery_label(d: &Device) -> String {
    d.battery
        .map(|n| percent(n, d.reading.as_ref()))
        .unwrap_or_else(|| crate::tr!("未上报电量", "Battery unknown").to_owned())
}
pub(crate) fn duration_text(total: u64) -> String {
    match total {
        0..=59 => crate::tr!("{total} 秒","{total}s";),
        60..=3599 => crate::tr!("{} 分钟","{}m";total/60),
        3600..=86399 => {
            let hours = total / 3600;
            let minutes = (total / 60) % 60;
            if minutes == 0 {
                crate::tr!("{hours} 小时","{hours}h";)
            } else {
                crate::tr!("{hours} 小时 {minutes} 分钟","{hours}h {minutes}m";)
            }
        }
        _ => crate::tr!("{} 天","{}d";total/86400),
    }
}
pub(super) fn reading_age(sample: &BatteryReading) -> String {
    if sample.source == BatterySource::Windows {
        let interval = sample
            .observed
            .saturating_duration_since(sample.value_since)
            .as_secs();
        return match interval {
            0 => crate::tr!("刚读到", "Just read").to_owned(),
            _ => crate::tr!("读数已保持 {}","Reading unchanged for {}";duration_text(interval)),
        };
    }
    crate::tr!("{}前读取","Read {} ago";duration_text(sample.observed.elapsed().as_secs()))
}
pub(super) fn connected() -> &'static str {
    crate::tr!("已连接", "Connected")
}
pub(super) fn receiver_note(d:&Device) -> &'static str {
    if crate::bt::nearlink(&d.name){return crate::tr!("星闪接收器 · 电量未知","NearLink receiver · Battery unknown");}
    crate::tr!(
        "2.4G 接收器 · 电量未知",
        "2.4 GHz receiver · Battery unknown"
    )
}
pub(super) fn unavailable(d: &Device) -> &'static str {
    if d.airpods_supported {
        crate::tr!("电量未知", "Battery unknown")
    } else {
        crate::tr!("设备没有提供电量", "Device does not report battery level")
    }
}
impl WirelessFx {
    fn observe(&mut self, d: &Device, r: &BatteryReading, t: f64) -> [Option<WirelessEvent>; 3] {
        let mut events = [None; 3];
        if d.id.starts_with("usb:") && r.charging.is_none(){ self.charge=None; }
        if let Some(plugged) = r.charging {
            if let Some((was, last, _)) = self.charge {
                if was != plugged {
                    self.plug = plugged.then_some(t);
                    self.unplug = (!plugged).then_some(t);
                    if plugged {
                        events[0] = Some(WirelessEvent::Charging)
                    }
                }
                if (was || plugged) && (!d.id.starts_with("usb:") || !plugged) && last < 100 && r.percent == 100 {
                    self.full = Some(t);
                    events[1] = Some(WirelessEvent::Full)
                }
            }
            self.charge = Some((plugged, r.percent, r.observed));
        }
        let before = self.sample.replace((r.source, r.percent));
        if before == self.sample {
            return events;
        }
        let previous = self.visual_level;
        let keep_band =
            before.is_some_and(|(src, _)| src != r.source && previous.abs_diff(r.percent) <= 2);
        if !keep_band {
            self.visual_level = r.percent;
        }
        if let Some((_, old)) = before.filter(|&(_, value)| value != r.percent) {
            self.morph = Some((old, t));
            self.start_color = Some(level_color(previous));
        }
        if low(d, Some(self)) && (before.is_none() || band(previous) > band(self.visual_level)) {
            self.nudge = Some(t);
            events[2] = Some(if self.visual_level < 10 {
                WirelessEvent::CriticalBattery
            } else {
                WirelessEvent::LowBattery
            });
        }
        events
    }
    fn transient(&self, t: f64) -> bool {
        [
            self.nudge,
            self.plug,
            self.full,
            self.unplug,
            self.morph.map(|m| m.1),
        ]
        .into_iter()
        .flatten()
        .any(|start| t - start < 2.)
    }
}
impl App {
    pub(super) fn established(&self, d: &Device) -> bool {
        d.connected
            && d.battery.is_none()
            && (d.kind == DeviceKind::Receiver24G
                || (d.kind == DeviceKind::Keyboard && d.id.starts_with("usb:"))
                || self
                    .wireless_seen_at
                    .get(&d.id)
                    .is_none_or(|start| self.t - start >= 15.))
    }
    pub(super) fn arrival(&self, index: usize) -> f32 {
        self.wireless_enter_at.map_or(1., |at| {
            (((self.t - at) as f32 - 0.07 * index as f32) / 0.9).clamp(0., 1.)
        })
    }
    pub(crate) fn wireless_animating(&self) -> bool {
        if self.page != BLUETOOTH_PAGE || !self.open {
            return false;
        }
        self.wireless_enter_at.is_some_and(|at| self.t - at < 1.4)
            || self.wireless_devices.iter().any(|d| {
                let effect = self.wireless_fx.get(&d.id);
                d.connected
                    && (low(d, effect)
                        || charge(d, effect) == Some(true)
                        || effect.is_some_and(|f| f.transient(self.t)))
            })
    }
    pub(crate) fn track_wireless_changes(&mut self, devices: &[Device]) {
        let on = |id: &String| devices.iter().any(|d| d.connected && &d.id == id);
        self.wireless_seen_at.retain(|id, _| on(id));
        self.wireless_fx.retain(|id, _| on(id));
        self.wireless_alerted
            .retain(|_, last| self.t - *last < COOL_DOWN);
        let notify =
            self.settings.bluetooth_battery_notifications && self.module_on(BLUETOOTH_PAGE);
        let now = Instant::now();
        for d in devices.iter().filter(|d| d.connected) {
            if !self.wireless_seen_at.contains_key(&d.id) {
                self.wireless_seen_at.insert(d.id.clone(), self.t);
            }
            let Some(r) = d.reading.as_ref().filter(|_| !d.stale_at(now)) else {
                continue;
            };
            if !self.wireless_fx.contains_key(&d.id) {
                self.wireless_fx.insert(d.id.clone(), WirelessFx::default());
            }
            let events = self
                .wireless_fx
                .get_mut(&d.id)
                .unwrap()
                .observe(d, r, self.t);
            if notify {
                for e in events.into_iter().flatten() {
                    let key = (d.id.clone(), e);
                    if self.wireless_alerted.contains_key(&key) {
                        continue;
                    }
                    let Some(n) = d.battery else { continue };
                    self.wireless_alerted.insert(key, self.t);
                    self.enqueue_alert(
                        Alert {
                            title: "蓝牙设备".into(),
                            body: format!("{} · {} · {}", self.settings.dabai.wireless_name(&d.id, &d.name), e.status(), percent(n, Some(r))),
                            source: AlertSource::Internal,
                            page: BLUETOOTH_PAGE,
                            at: self.t,
                            duration: 2.6,
                            awaiting_power: false,
                            wireless_id:Some(d.id.clone()),last_wireless_battery:None,
                            bluetooth: Some((d.icon_kind(), e)),
                            meeting: None,
                            unread: None,
                        },
                        false,
                    );
                }
            }
        }
    }
}
