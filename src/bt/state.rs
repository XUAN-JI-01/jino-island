//! Identity and battery history shared by the Windows Bluetooth transports.
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

pub const FRESH_FOR: Duration = Duration::from_secs(180);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceKind {
    #[default]
    Other,
    Phone,
    Tablet,
    Watch,
    Band,
    Health,
    Pen,
    Presenter,
    Remote,
    Gamepad,
    JoyCon,
    Receiver24G,
    Mouse,
    Keyboard,
    Trackpad,
    Headphones,
    Earbuds,
    EarbudsStem,
    EarbudsStemTips,
    OpenEar,
    Bone,
    HearingAid,
    Speaker,
    Mic,
}
impl DeviceKind {
    pub fn is_audio(self) -> bool {
        use DeviceKind::*;
        [
            Headphones,
            Earbuds,
            EarbudsStem,
            EarbudsStemTips,
            OpenEar,
            Bone,
            HearingAid,
            Speaker,
        ]
        .contains(&self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatterySource {
    Gatt,
    Windows,
    AirPods,
    UsbReceiver,
    UsbCable,
}
impl BatterySource {
    pub fn label(self) -> &'static str {
        use BatterySource::*;
        match self {
            Gatt => crate::tr!("蓝牙电池服务", "Bluetooth Battery Service"),
            Windows => crate::tr!("Windows 设备电量", "Windows device battery"),
            AirPods => crate::tr!("AirPods 蓝牙广播", "AirPods broadcast"),
            UsbCable => crate::tr!("USB 有线鼠标", "Wired USB mouse"),
            UsbReceiver => crate::tr!("2.4G 接收器", "2.4 GHz receiver"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatteryReading {
    pub source: BatterySource,
    pub percent: u8,
    pub charging: Option<bool>,
    pub approximate: bool,
    pub value_since: Instant,
    pub observed: Instant,
}
impl BatteryReading {
    pub(crate) fn new(
        percent: u8,
        source: BatterySource,
        observed: Instant,
        charging: Option<bool>,
    ) -> Self {
        Self {
            percent,
            source,
            charging,
            observed,
            value_since: observed,
            approximate: false,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AirPodsBattery {
    pub case: Option<BatteryReading>,
    pub headset: Option<BatteryReading>,
    pub left: Option<BatteryReading>,
    pub right: Option<BatteryReading>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub connected: bool,
    pub battery: Option<u8>,
    pub reading: Option<BatteryReading>,
    pub(crate) peer_online: Option<bool>,
    /// Product code from a validated status frame, never from an editable alias.
    pub(crate) usb_model: Option<[u8; 4]>,
    pub charging_only: Option<(bool, Instant)>,
    pub(crate) receiver_icon_kind: Option<DeviceKind>,
    pub airpods_supported: bool,
    pub airpods: Option<AirPodsBattery>,
}
impl Default for Device {
    fn default() -> Self {
        Self {
            id: Default::default(),
            name: Default::default(),
            kind: Default::default(),
            connected: true,
            battery: None,
            reading: None,
            peer_online:None,
            usb_model: None,
            charging_only: None,
            receiver_icon_kind: None,
            airpods_supported: false,
            airpods: None,
        }
    }
}
pub(crate) fn nearlink(name:&str)->bool{
    name.contains("星闪") || name.to_ascii_lowercase().contains("nearlink")
}
impl Device {
    /// Keep the transport suffix in settings and details, not in a narrow caption.
    pub(crate) fn compact_name(&self) -> &str {
        if self.usb_model.is_some() {
            if let Some(model) = self.name.strip_suffix("（有线）").or_else(|| self.name.strip_suffix(" 接收器")) {
                return model.trim_end();
            }
        }
        &self.name
    }
    pub(crate) fn connection_label(&self)->&'static str {
        if self.id.starts_with("usb:") {
            if self.kind==DeviceKind::Receiver24G {
                if nearlink(&self.name){crate::tr!("星闪接收器","NearLink receiver")}else{crate::tr!("USB 接收器","USB receiver")}
            } else {crate::tr!("USB 有线","Wired USB")}
        } else {crate::tr!("蓝牙","Bluetooth")}
    }
    pub(crate) fn icon_kind(&self) -> DeviceKind {
        match (self.kind, self.receiver_icon_kind) {
            (DeviceKind::Receiver24G, Some(kind)) => kind,
            _ => self.kind,
        }
    }
    pub fn stale_at(&self, now: Instant) -> bool {
        !self.connected
            || self
                .reading
                .as_ref()
                .is_some_and(|r| now.saturating_duration_since(r.observed) > FRESH_FOR)
    }
    pub fn summary(&self) -> String {
        let Some(percent) = self.battery.filter(|_| !self.stale_at(Instant::now())) else {
            return self.name.clone();
        };
        let sign = if self.reading.as_ref().is_some_and(|v| v.approximate) {
            "≈"
        } else {
            ""
        };
        format!("{} · 电量 {sign}{percent}%", self.name)
    }
}

#[derive(Clone, Debug)]
pub(super) struct Endpoint {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub ble: bool,
    pub address: Option<String>,
    pub container: Option<String>,
    #[cfg(windows)]
    pub airpods_model: Option<u16>,
    #[cfg(windows)]
    pub paired_address_type: Option<windows::Devices::Bluetooth::BluetoothAddressType>,
}

#[derive(Clone, Debug)]
pub(super) struct Target {
    pub endpoint: Endpoint,
    pub key: String,
    pub session: u64,
}
#[derive(Clone, Debug)]
pub(super) struct Sample {
    pub key: String,
    pub session: u64,
    pub reading: BatteryReading,
}

struct Record {
    id: String,
    name: String,
    kind: DeviceKind,
    connected: bool,
    seen: bool,
    last: Instant,
    session: u64,
    observations: Vec<(BatteryReading, bool)>,
}
impl Record {
    fn ingest(&mut self, mut sample: BatteryReading, valid: bool) {
        let Some((previous, active)) = self
            .observations
            .iter_mut()
            .find(|(v, _)| v.source == sample.source)
        else {
            self.observations.push((sample, valid));
            return;
        };
        if sample.observed <= previous.observed {
            return;
        }
        if sample.source == BatterySource::Windows && previous.percent == sample.percent {
            sample.value_since = sample.value_since.min(previous.value_since);
        }
        *previous = sample;
        *active = valid;
    }

    fn to_device(&self, now: Instant) -> Device {
        let newest = self
            .observations
            .iter()
            .filter(|(_, valid)| *valid)
            .map(|(sample, _)| sample)
            .max_by_key(|s| {
                let fresh = now.saturating_duration_since(s.observed) <= FRESH_FOR;
                (fresh, fresh && s.source == BatterySource::Gatt, s.observed)
            });
        Device {
            id: self.id.clone(),
            name: self.name.clone(),
            kind: self.kind,
            connected: self.connected,
            battery: newest.map(|s| s.percent),
            reading: newest.cloned(),
            ..Default::default()
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    // Stable record numbers let us move aliases between records without reallocating readings.
    records: BTreeMap<u64, Record>,
    owners: HashMap<String, u64>,
    observed: Vec<Target>,
    serial: u64,
}

impl State {
    fn serial(&mut self) -> u64 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }
    pub fn discover(&mut self, mut endpoints: Vec<Endpoint>, now: Instant) {
        endpoints.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        for rec in self.records.values_mut() {
            rec.seen = false;
        }
        for e in &endpoints {
            let primary = format!("endpoint:{}", e.id.to_ascii_uppercase());
            let mac = e
                .address
                .as_deref()
                .and_then(normalize_address)
                .map(|s| format!("mac:{s}"));
            let group = e
                .container
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(|s| format!("container:{}", s.to_ascii_uppercase()));
            let identity = mac.as_ref().unwrap_or(&primary);
            let names = [Some(&primary), mac.as_ref(), group.as_ref()];
            let mut current = names
                .iter()
                .flatten()
                .filter_map(|name| self.owners.get(name.as_str()).copied())
                .collect::<Vec<_>>();
            current.sort_unstable();
            current.dedup();
            let key = if let Some((&first, aliases)) = current.split_first() {
                for &duplicate in aliases {
                    if let Some(other) = self.records.remove(&duplicate) {
                        let record = self.records.get_mut(&first).unwrap();
                        for (sample, valid) in other.observations {
                            record.ingest(sample, valid);
                        }
                        for owner in self.owners.values_mut().filter(|id| **id == duplicate) {
                            *owner = first;
                        }
                    }
                }
                first
            } else {
                let first = self.serial();
                self.records.insert(
                    first,
                    Record {
                        id: identity.clone(),
                        name: e.name.clone(),
                        kind: e.kind,
                        connected: true,
                        seen: false,
                        last: now,
                        session: first,
                        observations: Vec::new(),
                    },
                );
                first
            };
            for alias in [Some(primary), mac, group].into_iter().flatten() {
                self.owners.insert(alias, key);
            }
            let reconnect = !self.records[&key].connected;
            let generation = reconnect.then(|| self.serial());
            let rec = self.records.get_mut(&key).unwrap();
            if let Some(new_session) = generation {
                rec.session = new_session;
                rec.observations.retain_mut(|(reading, valid)| {
                    *valid = false;
                    reading.source == BatterySource::Windows
                });
            }
            if !rec.seen && !e.name.trim().is_empty() {
                rec.name.clone_from(&e.name);
            }
            if rec.kind == DeviceKind::Other {
                rec.kind = e.kind;
            }
            rec.connected = true;
            rec.seen = true;
            rec.last = now;
        }
        self.records.retain(|_, r| {
            r.connected = r.seen;
            r.connected || now.saturating_duration_since(r.last) < Duration::from_secs(600)
        });
        self.owners.retain(|_, key| self.records.contains_key(key));
        self.observed.clear();
        self.observed
            .extend(endpoints.into_iter().filter_map(|endpoint| {
                let owner = self
                    .owners
                    .get(&format!("endpoint:{}", endpoint.id.to_ascii_uppercase()))?;
                let current = self.records.get(owner)?;
                Some(Target {
                    key: current.id.clone(),
                    session: current.session,
                    endpoint,
                })
            }));
    }
    pub fn targets(&self) -> Vec<Target> {
        self.observed.clone()
    }
    pub fn ingest(&mut self, s: Sample) {
        if s.reading.percent > 100 {
            return;
        }
        if let Some(record) = self
            .owners
            .get(&s.key)
            .and_then(|id| self.records.get_mut(id))
        {
            if record.id == s.key && record.session == s.session && record.connected {
                record.ingest(s.reading, true);
            }
        }
    }
    pub fn devices(&self, now: Instant) -> Vec<Device> {
        let mut result = self
            .records
            .values()
            .map(|r| r.to_device(now))
            .collect::<Vec<_>>();
        result.sort_unstable_by(|a, b| (!a.connected, &a.id).cmp(&(!b.connected, &b.id)));
        result
    }
}

pub(super) fn normalize_address(value: &str) -> Option<String> {
    let mut mac = String::with_capacity(12);
    for byte in value.bytes() {
        match byte {
            b':' | b'-' => continue,
            b if b.is_ascii_hexdigit() && mac.len() < 12 => {
                mac.push(b.to_ascii_uppercase() as char)
            }
            _ => return None,
        }
    }
    (mac.len() == 12 && mac.bytes().any(|b| b != b'0')).then_some(mac)
}

pub(super) fn pnp_address(instance: &str) -> Option<String> {
    let upper = instance.to_ascii_uppercase();
    let mut fields = upper.split('\\');
    let (bus, model, suffix) = (fields.next()?, fields.next()?, fields.next()?);
    if fields.next().is_some() {
        return None;
    }
    let mac = match (bus, model.split_at_checked(1).map(|(c, _)| c)) {
        ("BTHENUM" | "BTHLE", _) if model.starts_with("DEV_") => &model[4..],
        ("BTHLEDEVICE", Some("{")) => model.rsplit_once('_')?.1,
        ("BTHENUM", Some("{")) => {
            let (address, channel) = suffix.rsplit_once('&')?.1.split_once("_C")?;
            if channel.len() != 8 || !channel.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            address
        }
        _ => return None,
    };
    if mac.len() != 12 {
        return None;
    }
    normalize_address(mac)
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
