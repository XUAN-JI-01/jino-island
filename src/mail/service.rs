//! Per-account read-only IMAP watches. An empty roster owns no mailbox worker.
use super::*;
use imap::{extensions::idle::SetReadTimeout, Session};
use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    io::{Read, Write},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, channel, Receiver, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

trait MailEvents {
    fn emit(&self, event: Event) -> bool;
}
#[cfg(test)]
impl MailEvents for Sender<Event> {
    fn emit(&self, event: Event) -> bool {
        let _ = self.send(event);
        true
    }
}
struct AccountEvents(mpsc::SyncSender<Event>);
impl MailEvents for AccountEvents {
    fn emit(&self, event: Event) -> bool {
        self.0.send(event).is_ok()
    }
}
struct Watch {
    config: Account,
    stop: Arc<AtomicBool>,
    thread: thread::JoinHandle<()>,
    events: Receiver<Event>,
}
impl Watch {
    fn begin(config: &Account, rate: &Arc<AtomicU64>) -> Option<Self> {
        let (tx, events) = mpsc::sync_channel(8);
        let stop = Arc::new(AtomicBool::new(false));
        let shutdown = stop.clone();
        let interval = rate.clone();
        let login = config.clone();
        let thread = thread::Builder::new()
            .name("dabai-mail-inbox".into())
            .spawn(move || worker(login, shutdown, interval, &AccountEvents(tx)))
            .ok()?;
        Some(Self {
            config: config.clone(),
            stop,
            events,
            thread,
        })
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.thread.thread().unpark();
    }
}
#[derive(Default)]
struct Roster {
    accounts: Vec<Watch>,
    cursor: usize,
}
pub struct Service {
    watches: Mutex<Roster>,
    interval: Arc<AtomicU64>,
    tests: Sender<Event>,
    test_results: Receiver<Event>,
    management: crate::mail_manage::Dispatcher,
    actions: Receiver<crate::mail_manage::Completed>,
}
static PROBES: crate::resources::Lane = crate::resources::Lane::new("dabai-mail-probe", 2);
impl Service {
    pub fn start() -> Self {
        let (tests, test_results) = channel();
        let (management, actions) = crate::mail_manage::start();
        Self {
            watches: Mutex::default(),
            interval: Arc::new(AtomicU64::new(120)),
            tests,
            test_results,
            management,
            actions,
        }
    }
    pub fn sync(&self, accounts: &[Account], interval_secs: u32) {
        self.interval
            .store(interval_secs.clamp(30, 900) as u64, Ordering::Relaxed);
        let mut watches = self.watches.lock().unwrap_or_else(|e| e.into_inner());
        // Last stored configuration wins for legacy duplicate account records.
        let mut active = std::collections::BTreeMap::new();
        for config in accounts.iter().filter(|a| a.enabled) {
            active.insert(key(config), config);
        }
        watches
            .accounts
            .retain(|watch| active.get(&key(&watch.config)).copied() == Some(&watch.config));
        for watcher in &watches.accounts {
            active.remove(&key(&watcher.config));
        }
        for cfg in active.into_values() {
            if let Some(watch) = Watch::begin(cfg, &self.interval) {
                watches.accounts.push(watch);
            }
        }
    }
    pub fn test(&self, account: Account, password: String) {
        let sink = self.tests.clone();
        let email = account.email.clone();
        if PROBES
            .spawn(move || {
                let result = net::probe(&account, &password);
                drop(password);
                let _ = sink.send(Event::Test {
                    account: account.email,
                    ok: result.is_ok(),
                    note: result
                        .err()
                        .unwrap_or_else(|| crate::tr!("连接成功", "Connection successful").into()),
                });
            })
            .is_none()
        {
            let _ = self.tests.send(Event::Test {
                account: email,
                ok: false,
                note: crate::tr!(
                    "请等待先前的连接测试完成。",
                    "Wait for the current connection tests to finish."
                )
                .into(),
            });
        }
    }
    pub fn manage(&self, request: crate::mail_manage::Request) {
        self.management.send(request);
    }
    pub fn try_recv(&self) -> Option<Event> {
        if let Ok(result) = self.actions.try_recv() {
            return Some(Event::Managed(result));
        }
        if let Ok(event) = self.test_results.try_recv() {
            return Some(event);
        }
        let mut watches = self.watches.lock().unwrap_or_else(|e| e.into_inner());
        let count = watches.accounts.len();
        for _ in 0..count {
            let index = watches.cursor % count;
            watches.cursor = (index + 1) % count;
            if let Ok(event) = watches.accounts[index].events.try_recv() {
                return Some(event);
            }
        }
        None
    }
}

fn sleep_until_stop(stop: &AtomicBool, deadline: Instant) -> bool {
    while !stop.load(Ordering::Acquire) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        thread::park_timeout(left.min(Duration::from_millis(350)));
    }
    true
}
fn sleep_stop(stop: &AtomicBool, seconds: u64) -> bool {
    sleep_until_stop(stop, Instant::now() + Duration::from_secs(seconds))
}
fn next_retry_delay(base: u64, failures: &mut u32) -> u64 {
    let exponent = (*failures).min(6);
    *failures = failures.saturating_add(1);
    base.saturating_mul(1 << exponent).min(60)
}
fn wait_for_poll<S: Read + Write>(
    session: &mut Session<S>,
    start: Instant,
    seconds: u64,
    keepalive: &mut bool,
    mut cancelled: impl FnMut(Instant) -> bool,
) -> imap::Result<()> {
    let end = start + Duration::from_secs(seconds);
    let mut next = start;
    loop {
        next = if *keepalive {
            end.min(next + Duration::from_secs(45))
        } else {
            end
        };
        if cancelled(next) || !*keepalive {
            return Ok(());
        }
        if let Err(problem) = session.run_command_and_check_ok("NOOP") {
            if matches!(problem, imap::Error::Bad(_) | imap::Error::No(_)) {
                *keepalive = false;
            } else {
                return Err(problem);
            }
        }
        next = next.max(Instant::now());
        if next >= end {
            return Ok(());
        }
    }
}
fn wait_for_change<S: Read + Write + SetReadTimeout>(session: &mut Session<S>) -> imap::Result<()> {
    let idle = session.idle()?;
    idle.wait_with_timeout(Duration::from_secs(10))?;
    Ok(())
}

fn worker(
    login: Account,
    stop: Arc<AtomicBool>,
    interval: Arc<AtomicU64>,
    events: &impl MailEvents,
) {
    let status = |value| {
        events.emit(Event::Status {
            account: login.email.clone(),
            status: value,
        })
    };
    if let Err(note) = login.endpoint() {
        status(Status::Failed(note));
        return;
    }
    let mut validity = None;
    let mut cursor = None;
    let mut failures = 0;
    while !stop.load(Ordering::Acquire) {
        status(Status::Connecting);
        let mut task = || -> Result<_, (Status, u64)> {
            let password =
                secrets::load(&login.credential_key()).map_err(|e| (Status::Auth(e), 60))?;
            let opened = net::connect(&login, &password);
            drop(password);
            let mut connection = opened.map_err(|e| (Status::Failed(e), 30))?;
            if stop.load(Ordering::Acquire) {
                let _ = connection.logout();
                return Ok(());
            }
            let inbox = connection.examine("INBOX").map_err(|_| {
                (
                    Status::Failed(
                        crate::tr!("无法打开收件箱。", "Could not open the inbox.").into(),
                    ),
                    30,
                )
            })?;
            if inbox.uid_validity.is_none() || validity != inbox.uid_validity {
                cursor = None;
            }
            validity = inbox.uid_validity;
            let since = Instant::now();
            let result = monitor(
                &mut connection,
                &login,
                &mut cursor,
                &stop,
                &interval,
                events,
            );
            if since.elapsed() >= Duration::from_secs(60) {
                failures = 0;
            }
            result.map_err(|e| (Status::Failed(e), 10))
        };
        match task() {
            Ok(()) => break,
            Err((state, delay)) => {
                if stop.load(Ordering::Acquire) {
                    break;
                }
                status(state);
                if sleep_stop(&stop, next_retry_delay(delay, &mut failures)) {
                    break;
                }
            }
        }
    }
}
fn monitor<S: Read + Write + SetReadTimeout>(
    session: &mut Session<S>,
    config: &Account,
    cursor: &mut Option<u32>,
    stop: &AtomicBool,
    interval: &AtomicU64,
    sink: &impl MailEvents,
) -> Result<(), String> {
    let unread_error = |()| {
        crate::tr!(
            "未能读取新邮件，正在重连。",
            "Could not read new messages. Reconnecting."
        )
    };
    let last = match cursor {
        Some(last) => {
            fetch_new(session, config, last, sink).map_err(unread_error)?;
            last
        }
        None => cursor.insert(recent(session, config, sink).map_err(|_| {
            crate::tr!(
                "未能读取最近邮件，正在重连。",
                "Could not load recent messages. Reconnecting."
            )
        })?),
    };
    let mut push = session
        .capabilities()
        .map_err(|_| {
            crate::tr!(
                "未能读取服务器能力，正在重连。",
                "Could not read server capabilities. Reconnecting."
            )
        })?
        .has_str("IDLE");
    sink.emit(Event::Status {
        account: config.email.clone(),
        status: Status::Ready,
    });
    let mut keepalive = true;
    while !stop.load(Ordering::Acquire) {
        let begin = Instant::now();
        let before = *last;
        let waited = if push {
            match wait_for_change(session) {
                Err(imap::Error::Bad(_) | imap::Error::No(_)) => {
                    push = false;
                    Ok(())
                }
                other => other,
            }
        } else {
            wait_for_poll(
                session,
                begin,
                interval.load(Ordering::Relaxed),
                &mut keepalive,
                |at| sleep_until_stop(stop, at),
            )
        };
        waited.map_err(|_| {
            crate::tr!(
                "收信连接已中断，正在重连。",
                "The inbox connection closed. Reconnecting."
            )
        })?;
        if stop.load(Ordering::Acquire) {
            break;
        }
        fetch_new(session, config, last, sink).map_err(unread_error)?;
        if push && *last == before && begin.elapsed() < Duration::from_secs(5) {
            if sleep_stop(stop, 5) {
                break;
            }
            fetch_new(session, config, last, sink).map_err(unread_error)?;
        }
    }
    let _ = session.logout();
    Ok(())
}
fn recent<S: Read + Write>(
    session: &mut Session<S>,
    config: &Account,
    sink: &impl MailEvents,
) -> Result<u32, ()> {
    let available = session.uid_search("ALL").map_err(|_| ())?;
    let mut newest = BinaryHeap::with_capacity(21);
    for raw in available {
        newest.push(Reverse(raw));
        if newest.len() > 20 {
            newest.pop();
        }
    }
    let mut high = 0;
    while let Some(Reverse(uid)) = newest.pop() {
        if let Some(item) = super::fetch::item(session, uid, config)? {
            if !sink.emit(Event::Mail { item, new: false }) {
                return Err(());
            }
        }
        high = uid;
    }
    Ok(high)
}
fn fetch_new<S: Read + Write>(
    session: &mut Session<S>,
    config: &Account,
    last: &mut u32,
    sink: &impl MailEvents,
) -> Result<(), ()> {
    let Some(start) = last.checked_add(1) else {
        return Ok(());
    };
    let found = session
        .uid_search(format!("UID {start}:*"))
        .map_err(|_| ())?;
    let mut upcoming = BinaryHeap::with_capacity(6);
    for uid in found.into_iter().filter(|&n| n >= start) {
        upcoming.push(uid);
        if upcoming.len() > 5 {
            upcoming.pop();
        }
    }
    for uid in upcoming.into_sorted_vec() {
        if let Some(item) = super::fetch::item(session, uid, config)? {
            if !sink.emit(Event::Mail { item, new: true }) {
                return Err(());
            }
        }
        *last = uid;
    }
    Ok(())
}
#[cfg(test)]
mod lifecycle_tests;
#[cfg(test)]
mod receiving_tests;
#[cfg(test)]
include!("service/platform_tests.rs");
