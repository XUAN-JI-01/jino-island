//! Passively match battery broadcasts to the user's paired, connected headsets.
//! A model match alone never assigns a nearby device's reading to the island.
use super::super::{
    airpods::{self, Batteries, Battery},
    AirPodsBattery, BatteryReading, BatterySource, Device, FRESH_FOR,
};
use super::Target;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use windows::{
    Devices::Bluetooth::{
        Advertisement::{
            BluetoothLEAdvertisementReceivedEventArgs as Args,
            BluetoothLEAdvertisementWatcher as Native,
            BluetoothLEAdvertisementWatcherStatus as WatchStatus, BluetoothLEScanningMode,
        },
        BluetoothAddressType as Kind, BluetoothLEDevice,
    },
    Foundation::{AsyncStatus, EventRegistrationToken, IAsyncOperation, TypedEventHandler},
    Storage::Streams::DataReader,
};

fn family(code: u16) -> u16 {
    match code {
        0x202d => 0x201f,
        0x2036 => 0x2030,
        other => other,
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
struct Group {
    id: String,
    generation: u64,
    model: u16,
    radio: Vec<(u64, Kind)>,
    paired: Vec<String>,
}

impl Group {
    fn from(id: &str, targets: &[Target]) -> Option<Self> {
        let members = || targets.iter().filter(|t| t.key == id);
        let root = members()
            .filter(|t| {
                t.endpoint.airpods_model.is_some() && t.endpoint.paired_address_type.is_some()
            })
            .min_by_key(|t| {
                let e = &t.endpoint;
                if !e.ble && e.address.is_some() && e.paired_address_type == Some(Kind::Public) {
                    0
                } else if !e.ble {
                    1
                } else {
                    2
                }
            })?;
        let base = &root.endpoint;
        let code = family(base.airpods_model?);
        let mut group = Self {
            id: id.to_owned(),
            generation: root.session,
            model: code,
            radio: Vec::new(),
            paired: Vec::new(),
        };
        for t in members().filter(|t| t.session == root.session) {
            let e = &t.endpoint;
            if e.airpods_model.is_some_and(|other| family(other) != code) {
                return None;
            }
            // Cross-transport identity requires the same current Windows container.
            if e.id != base.id && (base.container.is_none() || e.container != base.container) {
                continue;
            }
            let Some(kind) = e
                .paired_address_type
                .filter(|k| *k == Kind::Public || *k == Kind::Random)
            else {
                continue;
            };
            if e.ble {
                group.paired.push(e.id.clone());
            }
            if let Some(address) = e
                .address
                .as_deref()
                .and_then(|s| u64::from_str_radix(s, 16).ok())
            {
                group.radio.push((address, kind));
            }
        }
        group.radio.sort_unstable_by_key(|(a, k)| (*a, k.0));
        group.radio.dedup();
        group.paired.sort_unstable();
        group.paired.dedup();
        (!group.radio.is_empty() || !group.paired.is_empty()).then_some(group)
    }
}

#[derive(Clone, Copy)]
struct Sample {
    mac: u64,
    model: u16,
    parts: Batteries,
    time: Instant,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Route {
    Index(usize),
    Lookup,
}
fn single(mut candidates: impl Iterator<Item = usize>) -> Option<usize> {
    let first = candidates.next()?;
    candidates.next().is_none().then_some(first)
}
fn route(groups: &[Group], address: u64, kind: Kind) -> Option<Route> {
    let candidates = groups
        .iter()
        .enumerate()
        .filter_map(|(i, g)| g.radio.contains(&(address, kind)).then_some(i));
    if candidates.clone().next().is_some() {
        return single(candidates).map(Route::Index);
    }
    (kind == Kind::Random && address >> 46 == 1 && groups.iter().any(|g| !g.paired.is_empty()))
        .then_some(Route::Lookup)
}
fn resolved(groups: &[Group], id: &str, code: u16) -> Option<usize> {
    let owner = single(groups.iter().enumerate().filter_map(|(i, g)| {
        g.paired
            .iter()
            .any(|p| p.eq_ignore_ascii_case(id))
            .then_some(i)
    }))?;
    (groups[owner].model == family(code)).then_some(owner)
}

struct Inbox {
    direct: Vec<Option<Sample>>,
    candidate: Option<Sample>,
}
fn record(slot: &mut Option<Sample>, value: Sample) {
    if slot.is_none_or(|old| old.time <= value.time) {
        *slot = Some(value);
    }
}
struct Subscription {
    native: Native,
    token: EventRegistrationToken,
    inbox: Arc<Mutex<Inbox>>,
}
impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.native.RemoveReceived(self.token);
        let _ = self.native.Stop();
    }
}
impl Subscription {
    fn new(groups: Arc<[Group]>) -> windows::core::Result<Self> {
        let native = Native::new()?;
        native.SetScanningMode(BluetoothLEScanningMode::Passive)?;
        let inbox = Arc::new(Mutex::new(Inbox {
            direct: vec![None; groups.len()],
            candidate: None,
        }));
        let sink = inbox.clone();
        let cb = TypedEventHandler::<Native, Args>::new(move |_, args| {
            if let Some((way, sample)) = args.as_ref().and_then(|a| advertisement(&groups, a)) {
                let mut state = sink.lock().unwrap_or_else(|p| p.into_inner());
                let slot = match way {
                    Route::Index(id) => &mut state.direct[id],
                    Route::Lookup => &mut state.candidate,
                };
                record(slot, sample);
            }
            Ok(())
        });
        let token = native.Received(&cb)?;
        let sub = Self {
            native,
            token,
            inbox,
        };
        sub.native.Start()?;
        Ok(sub)
    }
}
fn advertisement(groups: &[Group], event: &Args) -> Option<(Route, Sample)> {
    let mac = event.BluetoothAddress().ok()?;
    let way = route(groups, mac, event.BluetoothAddressType().ok()?)?;
    for part in event.Advertisement().ok()?.ManufacturerData().ok()? {
        if part.CompanyId().ok() != Some(airpods::APPLE_COMPANY_ID) {
            continue;
        }
        let buffer = part.Data().ok()?;
        let mut stack = [0; 64];
        let Some(bytes) = stack.get_mut(..buffer.Length().ok()? as usize) else {
            continue;
        };
        DataReader::FromBuffer(&buffer)
            .ok()?
            .ReadBytes(bytes)
            .ok()?;
        let Some(info) = airpods::parse(bytes) else {
            continue;
        };
        let model = family(info.model);
        let allowed = match way {
            Route::Index(i) => groups[i].model == model,
            Route::Lookup => groups
                .iter()
                .any(|g| g.model == model && !g.paired.is_empty()),
        };
        if allowed {
            return Some((
                way,
                Sample {
                    mac,
                    model,
                    parts: info.batteries,
                    time: Instant::now(),
                },
            ));
        }
    }
    None
}

struct Lookup {
    sample: Sample,
    op: IAsyncOperation<BluetoothLEDevice>,
    deadline: Instant,
}
impl Drop for Lookup {
    fn drop(&mut self) {
        let _ = self.op.Cancel();
    }
}
fn paired_id(request: &Lookup) -> Option<String> {
    let device = request.op.GetResults().ok()?;
    let id = (|| {
        let info = device.DeviceInformation().ok()?;
        info.Pairing().ok()?.IsPaired().ok()?.then_some(())?;
        Some(info.Id().ok()?.to_string())
    })();
    let _ = device.Close();
    id
}

#[derive(Default)]
pub(super) struct Monitor {
    groups: Arc<[Group]>,
    watch: Option<Subscription>,
    next_watch: Option<Instant>,
    lookup: Option<Lookup>,
    next_lookup: Option<Instant>,
    results: Vec<Option<Sample>>,
}
impl Monitor {
    fn tick(&mut self, now: Instant) {
        if self
            .watch
            .as_ref()
            .is_some_and(|w| w.native.Status().ok() != Some(WatchStatus::Started))
        {
            self.watch = None;
            self.lookup = None;
            self.next_lookup = None;
            self.results.fill(None);
        }
        if self.watch.is_none() && self.next_watch.is_none_or(|v| v <= now) {
            self.next_watch = Some(now + Duration::from_secs(10));
            self.watch = Subscription::new(self.groups.clone()).ok();
        }
        let mut candidate = None;
        if let Some(w) = &self.watch {
            let mut mail = w.inbox.lock().unwrap_or_else(|p| p.into_inner());
            for (slot, item) in self.results.iter_mut().zip(&mut mail.direct) {
                if let Some(s) = item.take() {
                    record(slot, s);
                }
            }
            candidate = mail.candidate.take();
        }
        if let Some(query) = self.lookup.as_ref() {
            let status = query.op.Status().ok();
            if status == Some(AsyncStatus::Started) && now < query.deadline {
                return;
            }
            if status == Some(AsyncStatus::Completed) {
                if let Some(i) =
                    paired_id(query).and_then(|id| resolved(&self.groups, &id, query.sample.model))
                {
                    record(&mut self.results[i], query.sample);
                }
            }
            self.lookup = None;
        }
        if let Some(sample) = candidate.filter(|_| self.next_lookup.is_none_or(|t| t <= now)) {
            self.next_lookup = Some(now + Duration::from_secs(5));
            self.lookup = BluetoothLEDevice::FromBluetoothAddressWithBluetoothAddressTypeAsync(
                sample.mac,
                Kind::Random,
            )
            .ok()
            .map(|op| Lookup {
                sample,
                op,
                deadline: now + Duration::from_secs(3),
            });
        }
    }

    pub(super) fn update(
        &mut self,
        enabled: bool,
        targets: &[Target],
        devices: &mut [Device],
        stop: &AtomicBool,
        now: Instant,
    ) {
        if !enabled || stop.load(Ordering::Acquire) {
            if !self.groups.is_empty() {
                *self = Self::default();
            }
            for d in devices {
                d.airpods_supported = false;
                d.airpods = None;
            }
            return;
        }
        let mut expected = Vec::new();
        for d in devices.iter_mut() {
            let group = d.connected.then(|| Group::from(&d.id, targets)).flatten();
            d.airpods_supported = group.is_some();
            d.airpods = None;
            if let Some(group) = group {
                expected.push(group);
            }
        }
        if self.groups.as_ref() != expected.as_slice() {
            *self = Self {
                results: vec![None; expected.len()],
                groups: expected.into(),
                ..Default::default()
            };
        }
        if self.groups.is_empty() {
            return;
        }
        self.tick(now);
        for (group, sample) in self.groups.iter().zip(&mut self.results) {
            if sample.is_some_and(|s| now.saturating_duration_since(s.time) > FRESH_FOR) {
                *sample = None;
            }
            let Some(s) = sample else { continue };
            let Some(dev) = devices.iter_mut().find(|d| d.connected && d.id == group.id) else {
                continue;
            };
            let make = |part: Option<Battery>| {
                part.map(|part| {
                    let mut r = BatteryReading::new(
                        part.percent,
                        BatterySource::AirPods,
                        s.time,
                        Some(part.charging),
                    );
                    r.approximate = true;
                    r
                })
            };
            let parts = AirPodsBattery {
                case: make(s.parts.case),
                left: make(s.parts.left),
                right: make(s.parts.right),
                headset: make(s.parts.headset),
            };
            if dev
                .reading
                .as_ref()
                .is_none_or(|r| now.saturating_duration_since(r.observed) > FRESH_FOR)
            {
                let current = parts.headset.as_ref().or_else(|| {
                    parts
                        .left
                        .iter()
                        .chain(&parts.right)
                        .min_by_key(|r| r.percent)
                });
                if let Some(current) = current {
                    dev.battery = Some(current.percent);
                    dev.reading = Some(current.clone());
                }
            }
            dev.airpods = Some(parts);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn group(id: &str, address: u64) -> Group {
        Group {
            id: id.into(),
            generation: 1,
            model: family(0x202d),
            radio: vec![(address, Kind::Public)],
            paired: vec![id.into()],
        }
    }
    #[test]
    fn two_paired_sets_do_not_capture_a_neighbours_advertisements() {
        let groups = [group("left", 7), group("right", 8)];
        assert_eq!(route(&groups, 8, Kind::Public), Some(Route::Index(1)));
        assert_eq!(route(&groups, 9, Kind::Public), None);
        assert_eq!(route(&groups, 1 << 46, Kind::Random), Some(Route::Lookup));
        assert_eq!(route(&groups, 3 << 46, Kind::Random), None);
        assert_eq!(resolved(&groups, "RIGHT", 0x201f), Some(1));
        assert_eq!(resolved(&groups, "neighbor", 0x202d), None);
        assert_eq!(resolved(&groups, "left", 0x2002), None);
        let ambiguous = [group("left", 7), group("left", 7)];
        assert!(route(&ambiguous, 7, Kind::Public).is_none());
        assert!(resolved(&ambiguous, "left", 0x202d).is_none());
    }
}
