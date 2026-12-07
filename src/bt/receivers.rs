//! Windows USB hotplug, native receiver readers and the optional helper share
//! one inventory of complete physical PnP device instances.
use super::{
    compat::{builtin_receivers, Package, Store},
    halo_worker::{self, Receiver},
    usb_battery, BatteryReading, BatterySource, Device, DeviceKind,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
mod pnp;

fn enumerate(pack: Option<&Package>, ids: &[String]) -> Vec<Device> {
    let mut result = Vec::new();
    for original in ids {
        let instance = original.to_ascii_uppercase();
        let Some((model, serial)) = instance
            .strip_prefix("USB\\")
            .and_then(|tail| tail.split_once('\\'))
        else {
            continue;
        };
        if serial.is_empty() || serial.contains('\\') {
            continue;
        }
        if let Some(name) = builtin_receivers()
            .receiver_name(model)
            .or_else(|| pack?.receiver_name(model))
        {
            result.push(Device {
                id: format!("usb:{instance}"),
                name: name.into(),
                kind: DeviceKind::Receiver24G,
                ..Default::default()
            });
        }
    }
    result.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    result.dedup_by(|a, b| a.id == b.id);
    result
}

fn physical(id: &str) -> Option<Receiver> {
    let usb = id.strip_prefix("usb:")?;
    let (hardware, serial) = usb.strip_prefix("USB\\VID_")?.split_once('\\')?;
    if serial.is_empty() {
        return None;
    }
    let (vendor, product) = hardware.split_once("&PID_")?;
    Some(Receiver {
        usb_instance: usb.to_owned(),
        vid: u16::from_str_radix(vendor, 16).ok()?,
        pid: u16::from_str_radix(product, 16).ok()?,
    })
}

#[derive(Default)]
struct OptionalReader {
    path: Option<PathBuf>,
    current: Vec<Receiver>,
    worker: Option<halo_worker::Worker>,
    previous: Option<(std::thread::JoinHandle<()>, Vec<Receiver>)>,
    generation: u64,
    since: Option<Instant>,
    retry: Option<Instant>,
}
impl OptionalReader {
    fn change(
        &mut self,
        path: Option<PathBuf>,
        targets: Vec<Receiver>,
        reconnected: bool,
        native: &HashSet<&str>,
        now: Instant,
    ) {
        let replacing = path != self.path;
        if replacing
            || targets.is_empty()
            || self
                .current
                .iter()
                .any(|r| native.contains(r.usb_instance.as_str()))
        {
            if let Some(thread) = self.worker.take().and_then(|w| w.shutdown()) {
                self.previous = Some((thread, self.current.clone()));
            }
            self.retry = None;
        }
        self.path = path;
        if replacing || reconnected || targets != self.current {
            self.current = targets;
            self.since = Some(now);
            self.generation = self.generation.wrapping_add(1);
            if let Some(w) = self.worker.as_ref() {
                w.set_targets(self.generation, self.current.clone());
            }
        }
    }
    fn finishing(&self, id: &str) -> bool {
        self.previous.as_ref().is_some_and(|(t, old)| {
            !t.is_finished()
                && id
                    .strip_prefix("usb:")
                    .is_some_and(|s| old.iter().any(|r| r.usb_instance == s))
        })
    }
    fn snapshot(&mut self, now: Instant) -> Option<Arc<halo_worker::Snapshot>> {
        if let Some((t, _)) = &self.previous {
            if !t.is_finished() {
                return None;
            }
            self.previous.take();
        }
        if self.current.is_empty() {
            return None;
        }
        if self.worker.is_none() && self.retry.is_none_or(|t| t <= now) {
            self.retry = Some(now + Duration::from_secs(15));
            let w = halo_worker::Worker::spawn(self.path.clone()?).ok()?;
            w.set_targets(self.generation, self.current.clone());
            self.worker = Some(w);
        }
        self.worker
            .as_ref()?
            .snapshot(now)
            .filter(|s| s.generation == self.generation)
    }
}

fn merged(
    input: &[Device],
    snapshot: &halo_worker::Snapshot,
    since: Instant,
    now: Instant,
) -> Option<Vec<Device>> {
    let mut rows = snapshot
        .devices
        .iter()
        .filter_map(|r| {
            let at = r.sampled_at?;
            (r.online != Some(false)
                && at >= since
                && now.saturating_duration_since(at) <= super::FRESH_FOR)
                .then_some((r.usb_instance.as_deref()?, r.key.as_str(), r, at))
        })
        .collect::<Vec<_>>();
    if rows.is_empty() {
        return None;
    }
    rows.sort_unstable_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    let mut result = Vec::with_capacity(input.len());
    for parent in input {
        let instance = parent.id.strip_prefix("usb:").unwrap_or("");
        let mut used = false;
        if parent.reading.is_none() {
            for (_, _, r, t) in rows.iter().filter(|r| r.0 == instance) {
                used = true;
                let mut item = parent.clone();
                item.id = format!("{}#{}", parent.id, r.key);
                item.name.clone_from(&r.name);
                item.battery = r.level;
                item.receiver_icon_kind = match r.kind.as_str() {
                    "keyboard" => Some(DeviceKind::Keyboard),
                    "mouse" => Some(DeviceKind::Mouse),
                    "headset" => Some(DeviceKind::Headphones),
                    "microphone" => Some(DeviceKind::Mic),
                    "gamepad" => Some(DeviceKind::Gamepad),
                    _ => None,
                };
                item.reading = r.level.map(|p| {
                    let mut b = BatteryReading::new(p, BatterySource::UsbReceiver, *t, r.charging);
                    b.approximate = r.approximate;
                    b
                });
                if item.reading.is_none() {
                    item.charging_only = r.charging.map(|charge| (charge, *t));
                }
                result.push(item);
            }
        }
        if !used {
            result.push(parent.clone());
        }
    }
    Some(result)
}

struct Scanner {
    native: usb_battery::Poller,
    extended: OptionalReader,
    known: Option<Arc<Package>>,
    arrivals: HashMap<String, u64>,
    last_ids: Option<Vec<String>>,
    devices: Option<Vec<Device>>,
}
impl Scanner {
    fn new() -> Self {
        Self {
            native: usb_battery::Poller::new(),
            extended: Default::default(),
            known: None,
            arrivals: Default::default(),
            last_ids: None,
            devices: None,
        }
    }
    fn discover(
        &mut self,
        pack: Option<Arc<Package>>,
        path: Option<PathBuf>,
        ids: Option<Vec<String>>,
        now: Instant,
        arrival: impl Fn(&str) -> Option<u64>,
    ) {
        let success = ids.is_some();
        if let Some(ids) = ids {
            self.last_ids = Some(ids);
        }
        self.known = pack;
        let Some(ids) = self.last_ids.as_deref() else {
            return;
        };
        let mut devices = enumerate(self.known.as_deref(), ids);
        self.native
            .sync(&devices, self.known.as_deref(), now, path.is_some());
        let mut seen = HashSet::new();
        let mut reconnected = false;
        if success {
            for d in &devices {
                if path.is_none() && !self.native.target_ids().any(|id| id == d.id) {
                    continue;
                }
                seen.insert(d.id.as_str());
                if let Some(stamp) = arrival(&d.id) {
                    if self
                        .arrivals
                        .insert(d.id.clone(), stamp)
                        .is_some_and(|previous| previous != stamp)
                    {
                        self.native.invalidate(&d.id);
                        reconnected = true;
                    }
                }
            }
            self.arrivals.retain(|id, _| seen.contains(id.as_str()));
        }
        let native: HashSet<_> = self
            .native
            .target_ids()
            .filter_map(|id| id.strip_prefix("usb:"))
            .collect();
        let others = if path.is_some() {
            devices
                .iter()
                .filter(|d| !usb_battery::is_reading(&d.id))
                .filter_map(|d| physical(&d.id))
                .filter(|r| !native.contains(r.usb_instance.as_str()))
                .collect()
        } else {
            Vec::new()
        };
        self.extended
            .change(path, others, reconnected, &native, now);
        if let Some(current) = self.devices.as_mut() {
            current.clear();
            current.append(&mut devices);
        } else {
            self.devices = Some(devices);
        }
    }
    fn publish(
        &mut self,
        now: Instant,
        last: &mut Option<Vec<Device>>,
        tx: &mpsc::SyncSender<Vec<Device>>,
        wake: &impl Fn(),
    ) -> bool {
        let Some(items) = self.devices.as_mut() else {
            return true;
        };
        self.native
            .poll(items, now, |id| self.extended.finishing(id));
        let extra = self
            .extended
            .snapshot(now)
            .and_then(|data| merged(items, &data, self.extended.since?, now));
        let next = extra.as_deref().unwrap_or(items.as_slice());
        if last.as_deref() == Some(next) {
            return true;
        }
        match tx.try_send(next.to_vec()) {
            Ok(()) => {
                *last = Some(next.to_vec());
                wake();
                true
            }
            Err(mpsc::TrySendError::Full(_)) => true,
            Err(mpsc::TrySendError::Disconnected(_)) => false,
        }
    }
}

pub(super) fn run(
    tx: mpsc::SyncSender<Vec<Device>>,
    stop: Arc<AtomicBool>,
    store: Store,
    wake: impl Fn(),
) {
    let (send, events) = mpsc::sync_channel(1);
    let hook = pnp::Watch::new(send.clone());
    let mut scan = Scanner::new();
    let mut last = None;
    let mut next = Instant::now();
    while !stop.load(Ordering::Acquire) {
        let now = Instant::now();
        let pack = store.package();
        let path = pack.as_ref().and_then(|_| store.component()?.executable());
        let same = match (&scan.known, &pack) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if now >= next || !same || scan.extended.path != path {
            scan.discover(pack, path, pnp::instances(), now, pnp::arrival);
            // If no receiver is attached the notification wakes us immediately.
            let seconds = if hook.is_none() {
                1
            } else if scan.devices.as_ref().is_some_and(Vec::is_empty) {
                5
            } else {
                2
            };
            next = now + Duration::from_secs(seconds);
        }
        if !scan.publish(now, &mut last, &tx, &wake) {
            break;
        }
        if events.recv_timeout(Duration::from_millis(200)).is_ok() {
            next = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "read-only Windows USB enumeration"]
    fn receiver_live_usb_sources() {
        let ids = super::pnp::instances().unwrap();
        let devices = super::enumerate(None, &ids);
        eprintln!(
            "USB inventory: {} PnP entries, {} built-in receivers",
            ids.len(),
            devices.len()
        );
        assert!(devices.len() <= ids.len());
    }
    use super::*;
    #[test]
    fn receiver_inventory_deduplicates_full_devices_but_keeps_two_ports() {
        let ids = [
            r"USB\VID_1D57&PID_FA65\A",
            r"USB\VID_1D57&PID_FA65\A",
            r"usb\vid_1d57&pid_fa65\b",
            r"USB\VID_1D57&PID_FA65&MI_01\A",
            r"HID\VID_1D57&PID_FA65\C",
            r"USB\VID_1D57&PID_FA65\BAD\EXTRA",
        ];
        let rows = enumerate(None, &ids.map(str::to_owned));
        assert_eq!(rows.len(), 2);
        assert_ne!(rows[0].id, rows[1].id);
        assert_eq!(physical(&rows[0].id).unwrap().vid, 0x1d57);
    }
    #[test]
    fn failed_enumeration_keeps_last_snapshot_and_new_arrival_restarts_the_reader() {
        let id = r"USB\VID_1D57&PID_FA65\TEMP";
        let mut scanner = Scanner::new();
        let now = Instant::now();
        scanner.discover(None, None, Some(vec![id.into()]), now, |_| Some(10));
        let first = scanner.devices.clone();
        scanner.discover(None, None, None, now, |_| None);
        assert_eq!(scanner.devices, first);
        scanner.discover(None, None, Some(vec![id.into()]), now, |_| Some(20));
        assert_eq!(scanner.arrivals.values().copied().next(), Some(20));
        scanner.discover(None, None, Some(vec![]), now, |_| None);
        assert!(scanner.arrivals.is_empty());
    }
}
