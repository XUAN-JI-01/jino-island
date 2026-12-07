//! Connected Bluetooth inventory, periodic Windows battery properties and an
//! independent bounded GATT worker. Idle desktops don't start a GATT thread.
use super::{compat, state::*};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
        Arc,
    },
    time::{Duration, Instant},
};
use windows::{
    core::RuntimeType,
    Foundation::{AsyncStatus, IAsyncOperation},
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};
mod airpods_monitor;
mod gatt;
mod inventory;

struct Apartment;
impl Apartment {
    fn enter() -> Option<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
            .ok()
            .map(|_| Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

fn wait<T: RuntimeType + 'static>(
    operation: windows::core::Result<IAsyncOperation<T>>,
    cancel: &AtomicBool,
) -> Option<T> {
    let query = operation.ok()?;
    let until = Instant::now() + Duration::from_secs(3);
    while !cancel.load(Ordering::Acquire) && Instant::now() < until {
        match query.Status().ok()? {
            AsyncStatus::Completed => return query.GetResults().ok(),
            AsyncStatus::Started => std::thread::sleep(Duration::from_millis(35)),
            _ => return None,
        }
    }
    let _ = query.Cancel();
    None
}
struct GattWorker {
    send: Option<SyncSender<Vec<Target>>>,
    results: mpsc::Receiver<Sample>,
    stop: Arc<AtomicBool>,
    task: Option<std::thread::JoinHandle<()>>,
}
impl GattWorker {
    fn new() -> Option<Self> {
        let (requests, jobs) = mpsc::sync_channel::<Vec<Target>>(1);
        let (answer, results) = mpsc::sync_channel(128);
        let stop = Arc::<AtomicBool>::default();
        let cancel = stop.clone();
        let task = std::thread::Builder::new()
            .name("capsule-gatt-battery".into())
            .stack_size(384 * 1024)
            .spawn(move || {
                let Some(_com) = Apartment::enter() else {
                    return;
                };
                while !cancel.load(Ordering::Acquire) {
                    let Ok(mut next) = jobs.recv() else { break };
                    while let Ok(latest) = jobs.try_recv() {
                        next = latest;
                    }
                    for endpoint in next {
                        if cancel.load(Ordering::Acquire) {
                            return;
                        }
                        if let Some(sample) = gatt::read(&endpoint, &cancel) {
                            let _ = answer.try_send(sample);
                        }
                    }
                }
            })
            .ok()?;
        Some(Self {
            send: Some(requests),
            results,
            stop,
            task: Some(task),
        })
    }
}
impl Drop for GattWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        drop(self.send.take());
        if let Some(t) = self.task.take() {
            let _ = t.join();
        }
    }
}

#[derive(Default)]
struct Cadence {
    when: Option<Instant>,
    ids: Vec<(String, u64)>,
}
impl Cadence {
    fn due(&self, now: Instant) -> bool {
        self.when.is_none_or(|t| now >= t)
    }
    fn schedule(&mut self, now: Instant, targets: &[Target]) -> bool {
        let changed = self.ids.len() != targets.len()
            || self
                .ids
                .iter()
                .zip(targets)
                .any(|((id, n), t)| id != &t.endpoint.id || *n != t.session);
        if !changed && !self.due(now) {
            return false;
        }
        self.when = Some(now + Duration::from_secs(60));
        self.ids.clear();
        self.ids
            .extend(targets.iter().map(|t| (t.endpoint.id.clone(), t.session)));
        true
    }
}

pub(super) fn run(
    tx: SyncSender<Vec<Device>>,
    stop: Arc<AtomicBool>,
    store: compat::Store,
    active: Arc<AtomicBool>,
) {
    let Some(_com) = Apartment::enter() else {
        return;
    };
    let mut state = State::default();
    let mut schedule = Cadence::default();
    let mut props = Vec::new();
    let mut readers = None::<GattWorker>;
    let mut audio = airpods_monitor::Monitor::default();
    let mut sent_audio = false;
    while !stop.load(Ordering::Acquire) {
        let now = Instant::now();
        let due = schedule.due(now);
        let mut fresh = due && inventory::refresh(&mut props);
        let enhanced = active.load(Ordering::Acquire) && store.airpods_enabled();
        let next = inventory::connected(&state.targets(), &props, enhanced, &stop);
        let output = match next {
            None => {
                audio.update(false, &[], &mut [], &stop, now);
                sent_audio.then(|| state.devices(now))
            }
            Some(endpoints) => {
                state.discover(endpoints, now);
                let targets = state.targets();
                if schedule.schedule(now, &targets) {
                    if !due {
                        fresh = inventory::refresh(&mut props);
                    }
                    if fresh {
                        for sample in inventory::windows_levels(&targets, &props, Instant::now()) {
                            state.ingest(sample);
                        }
                    }
                    let ble = targets
                        .iter()
                        .filter(|t| t.endpoint.ble)
                        .cloned()
                        .collect::<Vec<_>>();
                    if ble.is_empty() {
                        readers.take();
                    } else {
                        if readers.is_none() {
                            readers = GattWorker::new();
                        }
                        if let Some(channel) = readers.as_ref().and_then(|r| r.send.as_ref()) {
                            let _ = channel.try_send(ble);
                        }
                    }
                }
                if let Some(read) = &readers {
                    for value in read.results.try_iter() {
                        state.ingest(value);
                    }
                }
                let mut list = state.devices(Instant::now());
                audio.update(
                    enhanced && active.load(Ordering::Acquire) && store.airpods_enabled(),
                    &targets,
                    &mut list,
                    &stop,
                    Instant::now(),
                );
                Some(list)
            }
        };
        if let Some(list) = output {
            let with_audio = list.iter().any(|d| d.airpods.is_some());
            match tx.try_send(list) {
                Ok(()) => sent_audio = with_audio,
                Err(mpsc::TrySendError::Disconnected(_)) => break,
                Err(mpsc::TrySendError::Full(_)) => {}
            }
        }
        let until = Instant::now() + Duration::from_secs(2);
        while !stop.load(Ordering::Acquire) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_bluetooth_inventory_needs_no_persistent_gatt_thread_or_busy_poll() {
        let now = Instant::now();
        let mut schedule = Cadence::default();
        assert!(schedule.schedule(now, &[]));
        assert!(!schedule.schedule(now + Duration::from_secs(59), &[]));
        assert!(schedule.schedule(now + Duration::from_secs(60), &[]));
    }
    #[test]
    #[ignore = "read-only Windows Bluetooth inventory probe"]
    fn bluetooth_live_sources() {
        let _com = Apartment::enter().unwrap();
        let mut values = Vec::new();
        assert!(inventory::refresh(&mut values));
        use windows::Devices::{
            Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice},
            Enumeration::DeviceInformation,
        };
        for selector in [
            BluetoothDevice::GetDeviceSelectorFromConnectionStatus(
                BluetoothConnectionStatus::Connected,
            ),
            BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(
                BluetoothConnectionStatus::Connected,
            ),
        ] {
            let selector = selector.expect("Windows Bluetooth selector");
            let op = DeviceInformation::FindAllAsyncAqsFilter(&selector)
                .expect("start Windows device enumeration");
            op.get().expect("read Windows device-enumeration result");
        }
        let endpoints = inventory::connected(&[], &values, false, &AtomicBool::new(false))
            .expect("complete both inventories");
        eprintln!(
            "Bluetooth inventory: {} PnP entries, {} connected endpoints",
            values.len(),
            endpoints.len()
        );
    }
}
