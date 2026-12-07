//! One serial sync worker while there are configured calendars, and bounded connection tests.
use super::{fetch, fetch_month, month_start, secrets, Config, Failure, Fetched, SYNC_SECS};
use crate::mail::Meeting;
use chrono::NaiveDate;
use std::{
    sync::{
        mpsc::{self, Receiver, Sender},
        Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Clone)]
pub enum Cmd {
    Test(Config, String),
    ViewMonth(NaiveDate),
    SyncNow,
    Configure(Vec<Config>, bool),
}
pub enum Event {
    Failed {
        config: Config,
        message: String,
    },
    Synced {
        at: String,
        events: Vec<Meeting>,
        config: Config,
    },
    MonthLoaded {
        config: Config,
        month: NaiveDate,
        result: Result<Vec<Meeting>, String>,
    },
    Warning {
        message: String,
        config: Config,
        month: Option<NaiveDate>,
    },
    Test {
        count: usize,
        message: String,
        ok: bool,
        config: Option<Config>,
    },
}
struct Active {
    cmd: Sender<Cmd>,
    updates: Receiver<Event>,
}
const TESTERS: &crate::resources::Lane = &TEST_LANE;
static TEST_LANE: crate::resources::Lane = crate::resources::Lane::new("dabai-cal-test", 2);
pub struct Service {
    active: Mutex<Option<Active>>,
    probe: Sender<Event>,
    pub(super) ev: Receiver<Event>,
}
fn trial(mut config: Config, secret: String, sender: &Sender<Event>) {
    let completed = match fetch(&config, &secret) {
        Ok(Fetched {
            href,
            events,
            report,
        }) => {
            config.href = Some(href);
            Event::Test {
                count: events.len(),
                message: report.warning(),
                ok: true,
                config: Some(config),
            }
        }
        Err(error) => Event::Test {
            count: 0,
            message: error.message,
            ok: false,
            config: None,
        },
    };
    let _ = sender.send(completed);
}
fn spawn_test(config: Config, pass: String, tx: &Sender<Event>) {
    let sink = tx.clone();
    if TESTERS.spawn(move || trial(config, pass, &sink)).is_none() {
        let _ = tx.send(Event::Test {
            count: 0,
            message: crate::tr!(
                "请等待当前日历测试完成。",
                "Wait for the active calendar tests to finish."
            )
            .into(),
            ok: false,
            config: None,
        });
    }
}
impl Service {
    pub fn start() -> Self {
        let (probe, ev) = mpsc::channel();
        Self {
            active: Mutex::new(None),
            probe,
            ev,
        }
    }
    pub fn configure(&self, accounts: Vec<Config>, automatic: bool) {
        let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if accounts.is_empty() {
            *active = None;
            return;
        }
        if active.is_none() {
            let (cmd, requests) = mpsc::channel();
            let (out, updates) = mpsc::channel();
            let worker = std::thread::Builder::new()
                .name("dabai-cal-sync".into())
                .spawn(move || run_with(requests, out, Duration::from_secs(SYNC_SECS), sync_once));
            if worker.is_err() {
                return;
            }
            *active = Some(Active { cmd, updates });
        }
        if let Some(handle) = active.as_ref() {
            let _ = handle.cmd.send(Cmd::Configure(accounts, automatic));
        }
    }
    fn post(&self, cmd: Cmd) {
        let active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(worker) = active.as_ref() {
            let _ = worker.cmd.send(cmd);
        }
    }
    pub fn sync_now(&self) {
        self.post(Cmd::SyncNow);
    }
    pub fn view_month(&self, month: NaiveDate) {
        self.post(Cmd::ViewMonth(month_start(month)));
    }
    pub fn test(&self, config: Config, secret: String) {
        spawn_test(config, secret, &self.probe);
    }
    pub fn try_recv(&self) -> Option<Event> {
        if let Ok(e) = self.ev.try_recv() {
            return Some(e);
        }
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()?
            .updates
            .try_recv()
            .ok()
    }
}
pub(super) fn run_with(
    input: Receiver<Cmd>,
    out: Sender<Event>,
    period: Duration,
    mut sync: impl FnMut(&Config, Option<NaiveDate>, &Sender<Event>),
) {
    let mut roster = Vec::new();
    let mut automatic = true;
    let mut deadline: Option<Instant> = None;
    let mut page = None;
    loop {
        let next = if let Some(at) = deadline {
            match input.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(request) => request,
                Err(mpsc::RecvTimeoutError::Timeout) => Cmd::SyncNow,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            let Ok(request) = input.recv() else { break };
            request
        };
        match next {
            Cmd::Configure(configs, switch) => {
                let refresh = !configs.is_empty() && (roster != configs || switch && !automatic);
                automatic = switch;
                roster = configs;
                if !automatic || roster.is_empty() {
                    deadline = None;
                }
                if roster.is_empty() {
                    page = None;
                }
                if !refresh {
                    continue;
                }
            }
            Cmd::Test(config, pass) => {
                spawn_test(config, pass, &out);
                continue;
            }
            Cmd::ViewMonth(month) => page = Some(month_start(month)),
            Cmd::SyncNow => {}
        }
        for account in &roster {
            sync(account, page, &out);
        }
        deadline = (automatic && !roster.is_empty()).then(|| Instant::now() + period);
    }
}
fn sync_once(config: &Config, page: Option<NaiveDate>, out: &Sender<Event>) {
    let send = |event| {
        let _ = out.send(event);
    };
    let warn = |month, note| {
        send(Event::Warning {
            config: config.clone(),
            month,
            message: note,
        })
    };
    let fail = |message| {
        send(Event::Failed {
            config: config.clone(),
            message,
        })
    };
    let secret = match secrets::load(config) {
        Ok(secret) => secret,
        Err(error) => {
            fail(error.clone());
            if let Some(month) = page {
                send(Event::MonthLoaded {
                    config: config.clone(),
                    month,
                    result: Err(error),
                });
            }
            return;
        }
    };
    match fetch(config, &secret) {
        Ok(fetched) => {
            let note = fetched.report.warning();
            if !fetched.has_parse_errors_without_events() {
                send(Event::Synced {
                    events: fetched.events,
                    config: config.clone(),
                    at: now_label(),
                });
            }
            warn(None, note);
        }
        Err(Failure { message, .. }) => fail(message),
    }
    if let Some(month) = page {
        let result = fetch_month(config, &secret, month);
        let note = result
            .as_ref()
            .map(|f| f.report.warning())
            .unwrap_or_default();
        send(Event::MonthLoaded {
            config: config.clone(),
            month,
            result: result.map(|f| f.events).map_err(|e| e.message),
        });
        warn(page, note);
    }
}
pub fn now_label() -> String {
    chrono::Local::now().format("%m-%d %H:%M").to_string()
}
