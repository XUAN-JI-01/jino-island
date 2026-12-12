//! Schedule read-only receiver queries and publish completed samples on the next
//! enumeration pass. A reconnect always receives a new generation number.
use super::compat::{builtin_receivers, BatteryProtocol, Package};
use super::{usb_battery_protocols, BatteryReading, BatterySource, Device, FRESH_FOR};
use std::collections::BTreeMap;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

type Read = fn(&str, BatteryProtocol) -> Option<(u8, Option<bool>)>;
const RETRY: Duration = Duration::from_secs(20);
const REFRESH: Duration = Duration::from_secs(20);

static PENDING: Mutex<[Option<Arc<str>>; 4]> = Mutex::new([const { None }; 4]);

pub(super) fn is_reading(id: &str) -> bool {
    PENDING
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .any(|cell| cell.as_deref() == Some(id))
}

struct Reservation {
    index: usize,
    id: Arc<str>,
}
impl Reservation {
    fn new(id: &str) -> Option<Self> {
        let mut slots = PENDING.lock().unwrap_or_else(|p| p.into_inner());
        if slots.iter().any(|slot| slot.as_deref() == Some(id)) {
            return None;
        }
        let index = slots.iter().position(Option::is_none)?;
        let owner = Arc::<str>::from(id);
        slots[index] = Some(owner.clone());
        Some(Self { index, id: owner })
    }
}
impl Drop for Reservation {
    fn drop(&mut self) {
        PENDING.lock().unwrap_or_else(|p| p.into_inner())[self.index] = None;
    }
}

struct Completion {
    peer:Option<bool>,
    listening:bool,
    id: Arc<str>,
    generation: u64,
    value: Option<BatteryReading>,
    label: Option<(&'static str, [u8; 4])>,
}
struct DeviceSlot {
    listening:Arc<std::sync::atomic::AtomicBool>,
    peer:Option<bool>,
    protocol: BatteryProtocol,
    generation: u64,
    seen: bool,
    initial_retries: u8,
    pending: bool,
    next: Instant,
    value: Option<BatteryReading>,
    label: Option<(&'static str, [u8; 4])>,
}
impl DeviceSlot {
    fn new(protocol: BatteryProtocol, generation: u64, now: Instant) -> Self {
        Self {
            listening:Arc::new(std::sync::atomic::AtomicBool::new(true)),peer:None,
            protocol,
            generation,
            seen: true,
            initial_retries: 0,
            pending: false,
            next: now,
            value: None,
            label: None,
        }
    }
}

impl Drop for DeviceSlot {
    fn drop(&mut self){self.listening.store(false,std::sync::atomic::Ordering::Release);}
}
pub(super) struct Poller {
    entries: BTreeMap<String, DeviceSlot>,
    generation: u64,
    send: mpsc::Sender<Completion>,
    completed: mpsc::Receiver<Completion>,
    read: Read,
}
impl Poller {
    pub(super) fn new() -> Self {
        let (send, completed) = mpsc::channel();
        Self {
            entries: BTreeMap::new(),
            generation: 0,
            send,
            completed,
            read: usb_battery_protocols::read,
        }
    }

    pub(super) fn sync(
        &mut self,
        devices: &[Device],
        pack: Option<&Package>,
        now: Instant,
        enhanced: bool,
    ) {
        for slot in self.entries.values_mut() {
            slot.seen = false;
        }
        for device in devices {
            let Some((model, _)) = device
                .id
                .strip_prefix("usb:USB\\")
                .and_then(|id| id.split_once('\\'))
            else {
                continue;
            };
            let Some(protocol) = builtin_receivers()
                .battery_protocol(model)
                .or_else(|| pack?.battery_protocol(model))
                .or_else(|| {
                    usb_battery_protocols::xichen::wired_model(model).then_some(
                        BatteryProtocol::Mouse(super::compat::MouseReader::XichenInfo),
                    )
                })
            else {
                continue;
            };
            if enhanced
                && protocol == BatteryProtocol::Mouse(super::compat::MouseReader::InphicIn10)
            {
                continue;
            }
            if let Some(existing) = self.entries.get_mut(&device.id) {
                if existing.protocol == protocol {
                    existing.seen = true;
                    continue;
                }
            }
            self.generation = self.generation.wrapping_add(1);
            self.entries.insert(
                device.id.clone(),
                DeviceSlot::new(protocol, self.generation, now),
            );
        }
        self.entries.retain(|_, s| s.seen);
    }

    pub(super) fn acquiring(&self) -> bool {
        self.entries.values().any(|s| s.initial_retries < 2 && s.pending)
    }

    pub(super) fn target_ids(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(|s| s.as_str())
    }
    pub(super) fn invalidate(&mut self, id: &str) {
        if let Some(slot) = self.entries.get_mut(id) {
            self.generation = self.generation.wrapping_add(1);
            *slot = DeviceSlot::new(slot.protocol, self.generation, Instant::now());
        }
    }
    fn collect(&mut self, now: Instant) {
        for result in self.completed.try_iter() {
            let Some(slot) = self.entries.get_mut(result.id.as_ref()) else {
                continue;
            };
            if result.generation != slot.generation {
                continue;
            }
            slot.pending = result.listening;
            slot.peer=result.peer.or(slot.peer);
            // Parent PnP arrival can precede the vendor HID collection. Limit
            // fast retries to initial acquisition for this connection generation.
            let delay = if result.value.is_some() || result.listening {
                slot.initial_retries = 2;
                REFRESH
            } else if slot.initial_retries < 2 {
                slot.initial_retries += 1;
                Duration::from_millis(if slot.initial_retries == 1 { 250 } else { 800 })
            } else {
                RETRY
            };
            slot.next = now + delay;
            slot.label = result.label.or(slot.label);
            slot.value = result.value;
        }
    }

    pub(super) fn poll(
        &mut self,
        devices: &mut [Device],
        now: Instant,
        blocked: impl Fn(&str) -> bool,
    ) {
        self.collect(now);
        for item in devices {
            let live = self.entries.get_mut(&item.id);
            item.reading = live
                .as_deref()
                .and_then(|s| s.value.as_ref())
                .filter(|v| now.saturating_duration_since(v.observed) <= FRESH_FOR)
                .cloned()
                .or_else(|| {
                    item.reading.take().filter(|r| {
                        r.source == BatterySource::Windows
                            && now.saturating_duration_since(r.observed) <= FRESH_FOR
                    })
                });
            item.battery = item.reading.as_ref().map(|r| r.percent);
            let Some(slot) = live else {
                continue;
            };
            item.peer_online=slot.peer;
            if item.peer_online==Some(false){item.battery=None;item.reading=None;item.charging_only=None;}
            item.usb_model = slot.label.map(|(_, model)| model);
            if let Some((name, _)) = slot.label.filter(|(n, _)| *n != item.name) {
                item.name = name.to_owned();
            }
            if slot.pending || now < slot.next || blocked(&item.id) {
                continue;
            }
            let Some(owner) = Reservation::new(&item.id) else {
                continue;
            };
            let (send, read, protocol, generation) =
                (self.send.clone(), self.read, slot.protocol, slot.generation);
            let live=slot.listening.clone();
            let worker = std::thread::Builder::new()
                .name("capsule-device-battery".into())
                .stack_size(384 * 1024)
                .spawn(move || {
                    let wired = owner
                        .id
                        .split('\\')
                        .nth(1)
                        .is_some_and(usb_battery_protocols::xichen::wired_model);
                    if !wired && protocol==BatteryProtocol::Mouse(super::compat::MouseReader::XichenInfo) {
                        usb_battery_protocols::xichen::listen(&owner.id,&live,|(label,power,peer,model)|{
                            let value=power.map(|(p,c)|BatteryReading::new(p,BatterySource::UsbReceiver,Instant::now(),c));
                            send.send(Completion{id:owner.id.clone(),generation,label:Some((label,model)),value,peer,listening:true}).is_ok()
                        });
                        let _=send.send(Completion{id:owner.id.clone(),generation,label:None,value:None,peer:None,listening:false});
                        return;
                    }
                    let (label, reading) = std::panic::catch_unwind(|| {
                        if protocol
                            == BatteryProtocol::Mouse(super::compat::MouseReader::XichenInfo)
                        {
                            return usb_battery_protocols::xichen::sample(&owner.id)
                                .map_or((None, None), |(label, r, _, model)| (Some((label, model)), r));
                        }
                        (None, read(&owner.id, protocol))
                    })
                    .unwrap_or_default();
                    let value = reading.filter(|(p, _)| *p <= 100).map(|(p, c)| {
                        BatteryReading::new(
                            p,
                            if wired {
                                BatterySource::UsbCable
                            } else {
                                BatterySource::UsbReceiver
                            },
                            Instant::now(),
                            c,
                        )
                    });
                    let id = owner.id.clone();
                    drop(owner);
                    let _ = send.send(Completion {
                        id,
                        generation,
                        value,
                        label,
                        peer:None,listening:false,
                    });
                });
            slot.pending = worker.is_ok();
            if !slot.pending {
                slot.next = now + RETRY;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ports_are_exclusive_across_pollers_and_release_on_worker_drop() {
        let id = "fixture:receiver-reservation";
        let lease = Reservation::new(id).unwrap();
        assert!(is_reading(id));
        assert!(Reservation::new(id).is_none());
        drop(lease);
        assert!(!is_reading(id));
    }

    #[test]
    fn startup_retry_budget_resets_only_for_a_new_generation() {
        let id = r"usb:USB\VID_249A&PID_5C2F\test";
        let device = Device { id: id.into(), ..Default::default() };
        let mut poller = Poller::new();
        let mut now = Instant::now();
        poller.sync(&[device], None, now, false);
        for wait in [250, 800, 20000, 20000] {
            poller.send.send(Completion { id:id.into(), generation:poller.entries[id].generation,
                label:None, peer:None, listening:false, value:None }).unwrap();
            poller.collect(now);
            now += Duration::from_millis(wait);
            assert_eq!(poller.entries[id].next, now);
        }
        poller.invalidate(id);
        assert_eq!(poller.entries[id].initial_retries, 0);
    }

    #[test]
    fn late_results_cannot_reappear_after_reconnection_or_invalidation() {
        let id = r"usb:USB\VID_1D57&PID_FA65\test";
        let mut devices = [Device {
            id: id.into(),
            ..Default::default()
        }];
        let mut poller = Poller::new();
        let t = Instant::now();
        poller.sync(&devices, None, t, false);
        let old = poller.entries[id].generation;
        poller.sync(&[], None, t, false);
        poller.sync(&devices, None, t, false);
        let current = poller.entries[id].generation;
        for (generation, percent) in [(old, 83), (current, 0)] {
            poller
                .send
                .send(Completion {
                    id: id.into(),
                    generation,
                    label: None,peer:None,listening:false,
                    value: Some(BatteryReading::new(
                        percent,
                        BatterySource::UsbReceiver,
                        t,
                        None,
                    )),
                })
                .unwrap();
        }
        poller.poll(&mut devices, t, |_| true);
        assert_eq!(devices[0].battery, Some(0));
        poller.invalidate(id);
        poller.poll(&mut devices, t, |_| true);
        assert_eq!(devices[0].battery, None);
        poller.sync(&devices, None, t, true);
        assert!(poller.target_ids().next().is_none());
    }
}
