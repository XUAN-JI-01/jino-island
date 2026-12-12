//! Subscriptions live off the UI thread. Only the event type reaches the island.
use std::{
    collections::{HashMap, HashSet},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};
use windows::{
    core::{Result, HSTRING, PCWSTR},
    Devices::{
        Enumeration::{
            DeviceInformation, DeviceInformationUpdate, DeviceWatcher, DeviceWatcherStatus,
        },
        Radios::{Radio, RadioKind, RadioState},
    },
    Foundation::{EventRegistrationToken, TypedEventHandler},
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Graphics::Printing::*,
        Storage::FileSystem::*,
        System::{
            Ioctl::*,
            Threading::WaitForSingleObject,
            WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
            IO::DeviceIoControl,
        },
    },
};

pub(super) enum Event {
    State(&'static str),
    Print {
        job: u32,
        title: &'static str,
        progress: Option<u8>,
        transition: bool,
    },
}
#[derive(Clone)]
struct Events {
    tx: mpsc::SyncSender<Event>,
    ctx: eframe::egui::Context,
}
impl Events {
    fn send(&self, title: &'static str) {
        self.emit(Event::State(title));
    }
    fn emit(&self, event: Event) {
        if self.tx.try_send(event).is_ok() {
            self.ctx.request_repaint();
        }
    }
}

pub(super) struct Feed {
    pub rx: mpsc::Receiver<Event>,
    _stop: mpsc::Sender<()>,
}
impl Feed {
    pub fn start(ctx: &eframe::egui::Context) -> Option<Self> {
        let (tx, rx) = mpsc::sync_channel(64);
        let (stop, exit) = mpsc::channel();
        let events = Events {
            tx,
            ctx: ctx.clone(),
        };
        std::thread::Builder::new()
            .name("jino-peripheral-events".into())
            .spawn(move || {
                let com = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
                let mut disk = None;
                let mut radios = Vec::new();
                let mut spool = None;
                let mut next = Instant::now();
                while exit.try_recv() == Err(mpsc::TryRecvError::Empty) {
                    if Instant::now() >= next {
                        if com
                            && disk.as_ref().is_none_or(|w: &DeviceWatcher| {
                                w.Status().ok() != Some(DeviceWatcherStatus::Started)
                                    && w.Status().ok()
                                        != Some(DeviceWatcherStatus::EnumerationCompleted)
                            })
                        {
                            if let Some(w) = disk.take() {
                                let _ = w.Stop();
                            }
                            disk = watch_usb(events.clone()).ok();
                        }
                        if com && radios.is_empty() {
                            radios = watch_radios(events.clone());
                        }
                        if spool.is_none() {
                            spool = PrintWatch::open();
                        }
                        next = Instant::now() + Duration::from_secs(30);
                    }
                    if let Some(s) = spool.as_mut() {
                        if !s.wait(&events) {
                            spool = None;
                        }
                    } else if exit.recv_timeout(Duration::from_secs(1))
                        != Err(mpsc::RecvTimeoutError::Timeout)
                    {
                        break;
                    }
                }
                if let Some(w) = disk {
                    let _ = w.Stop();
                }
                for (radio, token) in radios {
                    let _ = radio.RemoveStateChanged(token);
                }
                drop(spool);
                if com {
                    unsafe {
                        RoUninitialize();
                    }
                }
            })
            .ok()?;
        Some(Self { rx, _stop: stop })
    }
}

fn usb_disk(path: &HSTRING) -> bool {
    // USBSTOR interface paths identify bulk-only devices. UASP disks use SCSI paths.
    if path
        .to_string_lossy()
        .to_ascii_lowercase()
        .starts_with(r"\\?\usbstor#")
    {
        return true;
    }
    unsafe {
        let Ok(disk) = CreateFileW(
            PCWSTR(path.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        ) else {
            return false;
        };
        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: StorageDeviceProperty,
            QueryType: PropertyStandardQuery,
            ..Default::default()
        };
        let mut descriptor = STORAGE_DEVICE_DESCRIPTOR::default();
        let mut bytes = 0;
        let ok = DeviceIoControl(
            disk,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const query).cast()),
            std::mem::size_of_val(&query) as u32,
            Some((&raw mut descriptor).cast()),
            std::mem::size_of_val(&descriptor) as u32,
            Some(&mut bytes),
            None,
        )
        .is_ok();
        let _ = CloseHandle(disk);
        ok && bytes as usize >= std::mem::offset_of!(STORAGE_DEVICE_DESCRIPTOR, RawPropertiesLength)
            && descriptor.BusType == BusTypeUsb
    }
}

fn watch_usb(events: Events) -> Result<DeviceWatcher> {
    let selector = HSTRING::from(
        r#"System.Devices.InterfaceClassGuid:="{53F56307-B6BF-11D0-94F2-00A0C91EFB8B}" AND System.Devices.InterfaceEnabled:=System.StructuredQueryType.Boolean#True"#,
    );
    let watcher = DeviceInformation::CreateWatcherAqsFilter(&selector)?;
    let state = Arc::new(Mutex::new((false, HashSet::new())));
    let added = state.clone();
    let incoming = events.clone();
    watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
        move |_, dev| {
            if let Some(id) = dev.as_ref().and_then(|d| d.Id().ok()).filter(usb_disk) {
                let mut s = added.lock().unwrap_or_else(|e| e.into_inner());
                if s.1.insert(id) && s.0 {
                    incoming.send("USB 已接入");
                }
            }
            Ok(())
        },
    ))?;
    let removed = state.clone();
    watcher.Removed(
        &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, dev| {
            if let Some(id) = dev.as_ref().and_then(|d| d.Id().ok()) {
                let mut s = removed.lock().unwrap_or_else(|e| e.into_inner());
                if s.1.remove(&id) && s.0 {
                    events.send("USB 已弹出");
                }
            }
            Ok(())
        }),
    )?;
    watcher.Updated(&TypedEventHandler::new(|_, _| Ok(())))?;
    watcher.EnumerationCompleted(&TypedEventHandler::new(move |_, _| {
        state.lock().unwrap_or_else(|e| e.into_inner()).0 = true;
        Ok(())
    }))?;
    watcher.Start()?;
    Ok(watcher)
}

fn watch_radios(events: Events) -> Vec<(Radio, EventRegistrationToken)> {
    let Ok(list) = Radio::GetRadiosAsync().and_then(|op| op.get()) else {
        return Vec::new();
    };
    list.into_iter()
        .filter(|r| r.Kind().ok() == Some(RadioKind::Bluetooth))
        .filter_map(|radio| {
            let e = events.clone();
            let token = radio
                .StateChanged(
                    &TypedEventHandler::<Radio, windows::core::IInspectable>::new(move |r, _| {
                        match r.as_ref().and_then(|v| v.State().ok()) {
                            Some(RadioState::On) => e.send("蓝牙已开启"),
                            Some(RadioState::Off) => e.send("蓝牙已关闭"),
                            _ => (),
                        }
                        Ok(())
                    }),
                )
                .ok()?;
            Some((radio, token))
        })
        .collect()
}

#[derive(Default)]
struct Job {
    phase: u32,
    total: u32,
    printed: u32,
}
impl Job {
    fn percent(&self) -> Option<u8> {
        (self.total > 0)
            .then(|| (u64::from(self.printed) * 100 / u64::from(self.total)).min(100) as u8)
    }
}
struct PrintWatch {
    server: HANDLE,
    changes: HANDLE,
    jobs: HashMap<u32, Job>,
}
impl PrintWatch {
    fn open() -> Option<Self> {
        unsafe {
            let mut server = HANDLE::default();
            OpenPrinterW(PCWSTR::null(), &mut server, None).ok()?;
            let mut fields = [
                JOB_NOTIFY_FIELD_STATUS as u16,
                JOB_NOTIFY_FIELD_TOTAL_PAGES as u16,
                JOB_NOTIFY_FIELD_PAGES_PRINTED as u16,
            ];
            let mut kind = PRINTER_NOTIFY_OPTIONS_TYPE {
                Type: JOB_NOTIFY_TYPE as u16,
                Count: fields.len() as u32,
                pFields: fields.as_mut_ptr(),
                ..Default::default()
            };
            let options = PRINTER_NOTIFY_OPTIONS {
                Version: 2,
                Count: 1,
                pTypes: &mut kind,
                ..Default::default()
            };
            let changes = FindFirstPrinterChangeNotification(
                server,
                PRINTER_CHANGE_JOB,
                0,
                Some((&raw const options).cast()),
            );
            if changes.is_invalid() {
                let _ = ClosePrinter(server);
                return None;
            }
            Some(Self {
                server,
                changes,
                jobs: HashMap::new(),
            })
        }
    }
    fn wait(&mut self, events: &Events) -> bool {
        unsafe {
            match WaitForSingleObject(self.changes, 1000) {
                WAIT_TIMEOUT => return true,
                WAIT_OBJECT_0 => (),
                _ => return false,
            }
            let mut buffer = std::ptr::null_mut();
            if !FindNextPrinterChangeNotification(self.changes, None, None, Some(&mut buffer))
                .as_bool()
            {
                return false;
            }
            if buffer.is_null() {
                return true;
            }
            let info = buffer.cast::<PRINTER_NOTIFY_INFO>();
            let valid = (*info).Flags & PRINTER_NOTIFY_INFO_DISCARDED == 0;
            if valid {
                for row in
                    std::slice::from_raw_parts((*info).aData.as_ptr(), (*info).Count as usize)
                {
                    if row.Type != JOB_NOTIFY_TYPE as u16 {
                        continue;
                    }
                    let value = row.NotifyData.adwData[0];
                    let job = self.jobs.entry(row.Id).or_default();
                    match u32::from(row.Field) {
                        JOB_NOTIFY_FIELD_TOTAL_PAGES | JOB_NOTIFY_FIELD_PAGES_PRINTED => {
                            let old = job.percent();
                            if u32::from(row.Field) == JOB_NOTIFY_FIELD_TOTAL_PAGES {
                                job.total = value;
                            } else {
                                job.printed = value;
                            }
                            if job.phase == JOB_STATUS_PRINTING && job.percent() != old {
                                events.emit(Event::Print {
                                    job: row.Id,
                                    title: "正在打印",
                                    progress: job.percent(),
                                    transition: false,
                                });
                            }
                        }
                        JOB_NOTIFY_FIELD_STATUS => {
                            let retiring = value & (JOB_STATUS_DELETING | JOB_STATUS_DELETED) != 0;
                            let printed = value & JOB_STATUS_PRINTED != 0;
                            if !printed
                                && (retiring
                                    || value & (JOB_STATUS_COMPLETE | JOB_STATUS_ERROR) != 0)
                            {
                                if job.phase == JOB_STATUS_PRINTING
                                    && value & JOB_STATUS_DELETING != 0
                                    && value & (JOB_STATUS_COMPLETE | JOB_STATUS_ERROR) == 0
                                {
                                    events.emit(Event::Print {
                                        job: row.Id,
                                        title: "打印已取消",
                                        progress: None,
                                        transition: true,
                                    });
                                }
                                self.jobs.remove(&row.Id);
                                continue;
                            }
                            let phase = if printed {
                                JOB_STATUS_PRINTED
                            } else if value & (JOB_STATUS_PRINTING | JOB_STATUS_SPOOLING) != 0 {
                                JOB_STATUS_PRINTING
                            } else {
                                continue;
                            };
                            if job.phase != phase {
                                job.phase = phase;
                                let title = if printed {
                                    "打印完成"
                                } else {
                                    "正在打印"
                                };
                                events.emit(Event::Print {
                                    job: row.Id,
                                    title,
                                    progress: job.percent(),
                                    transition: true,
                                });
                            }
                        }
                        _ => (),
                    }
                }
                if self.jobs.len() > 1024 {
                    self.jobs.retain(|_, v| v.phase == JOB_STATUS_PRINTING);
                }
            }
            let _ = FreePrinterNotifyInfo(info);
            valid
        }
    }
}
impl Drop for PrintWatch {
    fn drop(&mut self) {
        unsafe {
            let _ = FindClosePrinterChangeNotification(self.changes);
            let _ = ClosePrinter(self.server);
        }
    }
}
