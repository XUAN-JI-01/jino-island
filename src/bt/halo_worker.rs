//! Supervisor for the optional, separately installed receiver telemetry helper.
//! Its private pipes exchange only a whitelist of physical receiver instances.
use serde::{Deserialize, Serialize};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Condvar, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};
use crate::windows_child as job;
mod protocol;
use protocol::{ready, reply, Targets};
pub(super) use protocol::{Reading, Receiver, Snapshot};

#[derive(Default)]
struct Scheduling {
    stop: bool,
    targets: Option<Arc<Targets>>,
    latest: Option<Arc<Snapshot>>,
}
#[derive(Default)]
struct Signal {
    data: Mutex<Scheduling>,
    change: Condvar,
}
impl Signal {
    fn lock(&self) -> MutexGuard<'_, Scheduling> {
        self.data.lock().unwrap_or_else(|p| p.into_inner())
    }
    fn stopped(&self) -> bool {
        let s = self.lock();
        s.stop || s.targets.is_none()
    }
    fn pause(&self, ms: Duration) {
        let guard = self.lock();
        if !guard.stop {
            drop(
                self.change
                    .wait_timeout(guard, ms)
                    .unwrap_or_else(|p| p.into_inner()),
            );
        }
    }
    fn current(&self) -> Option<Arc<Targets>> {
        let s = self.lock();
        s.targets.as_ref().filter(|_| !s.stop).cloned()
    }
}

pub(super) struct Worker {
    signal: Arc<Signal>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Worker {
    pub(super) fn spawn(exe: PathBuf) -> io::Result<Self> {
        if !exe.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "组件路径必须是绝对路径",
            ));
        }
        let signal = Arc::<Signal>::default();
        let worker = signal.clone();
        let thread = thread::Builder::new()
            .name("capsule-optional-battery".into())
            .stack_size(512 * 1024)
            .spawn(move || supervise(&exe, &worker))?;
        Ok(Self {
            signal,
            thread: Some(thread),
        })
    }
    pub(super) fn set_targets(&self, generation: u64, mut devices: Vec<Receiver>) {
        devices.retain(Receiver::valid);
        devices.sort_unstable_by(|a, b| a.usb_instance.cmp(&b.usb_instance));
        devices.dedup_by(|a, b| a.usb_instance == b.usb_instance);
        devices.truncate(256);
        let mut s = self.signal.lock();
        if s.stop
            || match s.targets.as_deref() {
                None => devices.is_empty(),
                Some(old) => old.generation == generation && old.receivers == devices,
            }
        {
            return;
        }
        s.targets = (!devices.is_empty()).then(|| {
            Arc::new(Targets {
                generation,
                receivers: devices,
            })
        });
        s.latest = None;
        self.signal.change.notify_one();
    }
    pub(super) fn snapshot(&self, now: Instant) -> Option<Arc<Snapshot>> {
        self.signal
            .lock()
            .latest
            .as_ref()
            .filter(|s| now.saturating_duration_since(s.observed) <= super::FRESH_FOR)
            .cloned()
    }
    fn finish(&self) {
        let mut s = self.signal.lock();
        s.stop = true;
        s.latest = None;
        self.signal.change.notify_all();
    }
    pub(super) fn shutdown(mut self) -> Option<thread::JoinHandle<()>> {
        self.finish();
        self.thread.take()
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.finish();
    }
}

fn supervise(path: &Path, signal: &Signal) {
    // One helper process may poll a physical receiver at a time across overlapping UI lifetimes.
    static PROCESS: Mutex<()> = Mutex::new(());
    loop {
        {
            let state = signal.lock();
            if state.stop {
                return;
            }
            if state.targets.is_none() {
                drop(
                    signal
                        .change
                        .wait_while(state, |s| s.targets.is_none() && !s.stop)
                        .unwrap_or_else(|e| e.into_inner()),
                );
                continue;
            }
        }
        let Ok(guard) = PROCESS.try_lock() else {
            signal.pause(Duration::from_millis(100));
            continue;
        };
        let result = session(path, signal);
        drop(guard);
        #[cfg(test)]
        if std::env::var_os("CAPSULE_WIRELESS_QA_HELPER").is_some() {
            if let Err(ref error) = result {
                eprintln!("Wireless helper fixture: {error:?}");
            }
        }
        signal.lock().latest = None;
        if result.is_err() && !signal.stopped() {
            let guard = signal.lock();
            drop(
                signal
                    .change
                    .wait_timeout_while(guard, Duration::from_secs(10), |s| {
                        !s.stop && s.targets.is_some()
                    })
                    .unwrap_or_else(|p| p.into_inner()),
            );
        }
    }
}

enum Event {
    Start(protocol::Hello),
    Sample(protocol::Reply),
}
fn session(path: &Path, signal: &Signal) -> io::Result<()> {
    let child = job::Process::start(path)?;
    let mut input = child.input;
    let mut output = BufReader::new(child.output);
    let (ask, commands) = mpsc::sync_channel::<(u64, Arc<Targets>)>(1);
    let (report, events) = mpsc::sync_channel::<Event>(1);
    let pipes = thread::Builder::new()
        .name("capsule-power-pipes".into())
        .stack_size(384 * 1024)
        .spawn(move || -> io::Result<()> {
            report
                .send(Event::Start(read_message(&mut output)?))
                .map_err(|_| io::ErrorKind::BrokenPipe)?;
            while let Ok((id, targets)) = commands.recv() {
                #[derive(Serialize)]
                struct Poll<'a> {
                    command: &'static str,
                    version: u16,
                    id: u64,
                    receivers: &'a [Receiver],
                }
                serde_json::to_writer(
                    &mut input,
                    &Poll {
                        command: "poll",
                        version: 1,
                        id,
                        receivers: &targets.receivers,
                    },
                )?;
                input.write_all(b"\n")?;
                input.flush()?;
                report
                    .send(Event::Sample(read_message(&mut output)?))
                    .map_err(|_| io::ErrorKind::BrokenPipe)?;
            }
            Ok(())
        })?;
    let next = |limit: Duration| -> io::Result<Event> {
        let end = Instant::now() + limit;
        loop {
            if signal.stopped() || !job::alive(&child.process) {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            let remaining = end
                .checked_duration_since(Instant::now())
                .ok_or(io::ErrorKind::TimedOut)?;
            match events.recv_timeout(remaining.min(Duration::from_millis(100))) {
                Ok(e) => return Ok(e),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err(io::ErrorKind::BrokenPipe.into()),
            }
        }
    };
    let communication = (|| {
        if !matches!(next(Duration::from_secs(20))?,Event::Start(s) if ready(&s)) {
            return Err(protocol::invalid());
        }
        let mut seq = 0u64;
        let mut previous = None::<Arc<Targets>>;
        let mut due = Instant::now();
        while let Some(targets) = signal.current() {
            if !job::alive(&child.process) {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            let start = Instant::now();
            if previous
                .as_ref()
                .is_some_and(|last| Arc::ptr_eq(last, &targets))
                && start < due
            {
                let s = signal.lock();
                drop(
                    signal
                        .change
                        .wait_timeout_while(s, (due - start).min(Duration::from_secs(1)), |s| {
                            !s.stop && s.targets.as_ref().is_some_and(|v| Arc::ptr_eq(v, &targets))
                        })
                        .unwrap_or_else(|p| p.into_inner()),
                );
                continue;
            }
            seq = seq.wrapping_add(1);
            ask.try_send((seq, targets.clone()))
                .map_err(|_| io::ErrorKind::BrokenPipe)?;
            let Event::Sample(data) = next(Duration::from_secs(30))? else {
                return Err(protocol::invalid());
            };
            let end = Instant::now();
            let output = reply(data, &targets, seq, start, end)?;
            let mut state = signal.lock();
            if !state.stop
                && state
                    .targets
                    .as_ref()
                    .is_some_and(|t| Arc::ptr_eq(t, &targets))
            {
                state.latest = Some(Arc::new(output));
            }
            previous = Some(targets);
            due = end + Duration::from_secs(60);
        }
        Ok(())
    })();
    // Release the job before joining a potentially blocked pipe read/write.
    drop(ask);
    drop(events);
    drop(child.job);
    let _ = pipes.join();
    communication
}
fn read_message<T: serde::de::DeserializeOwned>(input: &mut impl BufRead) -> io::Result<T> {
    const MAX: usize = 1 << 20;
    let mut buffer = Vec::new();
    let n = input
        .take((MAX + 1) as u64)
        .read_until(b'\n', &mut buffer)?;
    if n == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    if n > MAX || !buffer.ends_with(b"\n") {
        return Err(protocol::invalid());
    }
    serde_json::from_slice(&buffer).map_err(|_| protocol::invalid())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn helper_stream_rejects_unterminated_and_oversize_records() {
        assert!(read_message::<serde_json::Value>(&mut &b"{}"[..]).is_err());
        assert!(
            read_message::<serde_json::Value>(&mut vec![b' '; (1 << 20) + 1].as_slice()).is_err()
        );
        assert!(read_message::<serde_json::Value>(&mut &b"{}\n"[..]).is_ok());
    }
    #[test]
    #[ignore = "requires the isolated synthetic --stdio helper"]
    fn optional_wireless_process_roundtrip() {
        let path = PathBuf::from(std::env::var_os("CAPSULE_WIRELESS_QA_HELPER").expect("fixture"));
        let worker = Worker::spawn(path).unwrap();
        worker.set_targets(
            7,
            vec![Receiver {
                vid: 0x1234,
                pid: 0x5678,
                usb_instance: r"USB\VID_1234&PID_5678\TEST".into(),
            }],
        );
        let until = Instant::now() + Duration::from_secs(8);
        let sample = loop {
            if let Some(result) = worker.snapshot(Instant::now()) {
                break result;
            }
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(30));
        };
        assert_eq!(sample.generation, 7);
        assert_eq!(sample.devices[0].level, Some(72));
        worker.set_targets(8, vec![]);
        assert!(worker.snapshot(Instant::now()).is_none());
        worker.shutdown().unwrap().join().unwrap();
    }
}
