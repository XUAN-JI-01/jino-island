//! Short-lived workers are independent per source. A new request replaces unstarted
//! work, keeping live account switches from accumulating whole refresh cycles.
use super::{fetch, http_agent, Account, Config, Provider, Snapshot};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

pub struct Event {
    pub id: String,
    pub result: Result<Snapshot, String>,
}
type Response = Result<Snapshot, String>;
type Reply = mpsc::Sender<(Request, Response)>;
type Failure = (String, u64);
type Shared = Arc<Mutex<Mailbox>>;
type Binding = (Provider, String, PathBuf, Option<String>, u64);

#[derive(Clone)]
struct Request {
    account: Account,
    // A new WorkBuddy grant can authenticate the very same account and slot.
    grant_revision: u64,
}

impl Request {
    fn same_binding(&self, other: &Self) -> bool {
        self.grant_revision == other.grant_revision && self.account.same_binding(&other.account)
    }
    fn binding(&self) -> Binding {
        let row = &self.account;
        (row.provider, row.id.clone(), row.source.clone(), row.slot.clone(), self.grant_revision)
    }
}

#[derive(Default)]
struct Mailbox {
    running: bool,
    current: Option<Request>,
    queue: VecDeque<Request>,
    retry: HashMap<Binding, (Instant, String)>,
}
impl Mailbox {
    fn replace(&mut self, rows: Vec<Request>) {
        self.queue = rows
            .into_iter()
            .filter(|row| {
                !self
                    .current
                    .as_ref()
                    .is_some_and(|active| active.same_binding(row))
            })
            .collect();
    }
    fn prune(&mut self) {
        let now = Instant::now();
        self.retry.retain(|_, (until, _)| *until > now);
    }
}
// Several protocols can point to the same gateway. Keep its discovery and custom
// requests serial, without blocking independent official services.
fn route(provider: Provider) -> Provider {
    match provider {
        Provider::RelayGeneral | Provider::RelayCustom => Provider::NewApi,
        other => other,
    }
}
fn lock(boxed: &Shared) -> std::sync::MutexGuard<'_, Mailbox> {
    boxed.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Service {
    groups: HashMap<Provider, Shared>,
    workbuddy_revisions: HashMap<String, u64>,
    grant_sequence: u64,
    reply: Reply,
    inbox: mpsc::Receiver<(Request, Response)>,
}
impl Service {
    pub fn start() -> Self {
        let (reply, inbox) = mpsc::channel();
        Self {
            groups: HashMap::new(),
            workbuddy_revisions: HashMap::new(),
            grant_sequence: 0,
            reply,
            inbox,
        }
    }
    pub fn workbuddy_binding_changed(&mut self, id: String, config: &Config) {
        self.workbuddy_revisions.retain(|known, _| config.accounts.iter()
            .any(|a| a.provider == Provider::WorkBuddy && &a.id == known));
        self.grant_sequence += 1;
        self.workbuddy_revisions.insert(id, self.grant_sequence);
    }
    fn grant_revision(&self, row: &Account) -> u64 {
        match row.provider {
            Provider::WorkBuddy => self.workbuddy_revisions.get(&row.id).copied().unwrap_or(0),
            _ => 0,
        }
    }
    pub fn refresh(&mut self, accounts: Vec<Account>) -> bool {
        self.refresh_with(accounts, fetch)
    }
    pub(super) fn refresh_with(
        &mut self,
        accounts: Vec<Account>,
        run: impl Fn(&ureq::Agent, &Account) -> Result<Snapshot, Failure> + Clone + Send + 'static,
    ) -> bool {
        let mut batches: HashMap<_, Vec<_>> = HashMap::new();
        for row in accounts.into_iter().filter(Account::can_refresh) {
            let grant_revision = self.grant_revision(&row);
            batches.entry(route(row.provider)).or_default().push(Request { account: row, grant_revision });
        }
        self.groups.retain(|group, mailbox| {
            let mut state = lock(mailbox);
            state.prune();
            if batches.contains_key(group) {
                return true;
            }
            state.queue.clear();
            state.running || !state.retry.is_empty()
        });
        let mut scheduled = true;
        for (group, rows) in batches {
            let mailbox = self.groups.entry(group).or_default();
            {
                let mut state = lock(mailbox);
                state.replace(rows);
                if state.running || state.queue.is_empty() {
                    continue;
                }
                state.running = true;
            }
            let owning = Arc::clone(mailbox);
            let send = self.reply.clone();
            let run = run.clone();
            if std::thread::Builder::new()
                .name("capsule-usage".into())
                .spawn(move || drain(owning, send, run))
                .is_err()
            {
                let mut state = lock(mailbox);
                state.running = false;
                state.queue.clear();
                scheduled = false;
            }
        }
        scheduled
    }
    pub fn try_recv(&self, config: &Config) -> Option<Event> {
        for (finished, result) in self.inbox.try_iter() {
            let row = &finished.account;
            if config.enabled
                && finished.grant_revision == self.grant_revision(row)
                && config
                    .accounts
                    .iter()
                    .any(|active| active.can_refresh() && active.same_binding(row))
            {
                return Some(Event {
                    id: finished.account.id,
                    result,
                });
            }
        }
        None
    }
    #[cfg(test)]
    pub(super) fn group_count(&self) -> usize {
        self.groups.len()
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        for mailbox in self.groups.values() {
            lock(mailbox).queue.clear();
        }
    }
}
fn drain(
    boxed: Shared,
    notify: Reply,
    run: impl Fn(&ureq::Agent, &Account) -> Result<Snapshot, Failure>,
) {
    let mut agent = None;
    loop {
        let (row, held) = {
            let mut state = lock(&boxed);
            state.current = None;
            let Some(row) = state.queue.pop_front() else {
                state.running = false;
                return;
            };
            state.current = Some(row.clone());
            let hold = if state.retry.is_empty() {
                None
            } else {
                state
                    .retry
                    .get(&row.binding())
                    .filter(|(until, _)| *until > Instant::now())
                    .map(|(_, text)| text.clone())
            };
            (row, hold)
        };
        let result = match held {
            Some(why) => Err(why),
            None => {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run(agent.get_or_insert_with(http_agent), &row.account)
                }))
                .unwrap_or_else(|_| Err(("额度来源暂时不可用".into(), 0)));
                outcome.map_err(|(why, seconds)| {
                    if seconds > 0 {
                        lock(&boxed).retry.insert(
                            row.binding(),
                            (
                                Instant::now() + Duration::from_secs(seconds.min(3600)),
                                why.clone(),
                            ),
                        );
                    }
                    why
                })
            }
        };
        lock(&boxed).current = None;
        if notify.send((row, result)).is_err() {
            let mut state = lock(&boxed);
            state.running = false;
            state.current = None;
            state.queue.clear();
            return;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    fn row(id: &str, provider: Provider) -> Account {
        Account {
            id: id.into(),
            provider,
            source: "test".into(),
            alias: id.into(),
            slot: None,
            enabled: true,
            pinned: false,
        }
    }
    fn take(service: &Service, config: &Config) -> Event {
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(event) = service.try_recv(config) {
                return event;
            }
            assert!(Instant::now() < until, "missing fixture result");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    #[test]
    fn provider_queues_coalesce_without_cross_provider_waits() {
        let mut service = Service::start();
        let (entered, seen) = mpsc::channel();
        let (done, hold) = mpsc::channel();
        let hold = Arc::new(Mutex::new(hold));
        let query = move |_: &ureq::Agent, record: &Account| {
            entered
                .send((record.id.clone(), std::thread::current().id()))
                .unwrap();
            if record.id == "slow" {
                hold.lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap();
            }
            Ok(Snapshot::default())
        };
        let slow = row("slow", Provider::NewApi);
        let fast = row("fast", Provider::OpenCodeGo);
        let stale = row("unused", Provider::RelayGeneral);
        let next = row("new", Provider::RelayCustom);
        let mut disabled = row("disabled", Provider::Glm);
        disabled.enabled = false;
        assert!(service.refresh_with(vec![slow.clone(), fast, disabled], query.clone()));
        let mut first = HashMap::new();
        for _ in 0..2 {
            let (id, thread) = seen.recv_timeout(Duration::from_secs(5)).unwrap();
            first.insert(id, thread);
        }
        assert_ne!(first["slow"], first["fast"]);
        assert!(service.refresh_with(vec![slow, stale], query.clone()));
        assert!(service.refresh_with(vec![], query.clone()));
        assert!(service.refresh_with(vec![next], query));
        done.send(()).unwrap();
        assert_eq!(
            seen.recv_timeout(Duration::from_secs(5)).unwrap(),
            ("new".to_string(), first["slow"])
        );
        let until = Instant::now() + Duration::from_secs(5);
        while service.groups.values().any(|g| lock(g).running) {
            assert!(Instant::now() < until);
            std::thread::yield_now();
        }
        assert!(service.refresh_with(Vec::new(), |_, _| panic!("idle")));
        assert_eq!(service.group_count(), 0);
        assert!(seen.try_recv().is_err());
    }
    #[test]
    fn server_backoff_survives_disable_but_is_not_shared_across_credentials() {
        let mut service = Service::start();
        let calls = Arc::new(AtomicUsize::new(0));
        let counts = calls.clone();
        let query = move |_: &ureq::Agent, _: &Account| {
            counts.fetch_add(1, Ordering::SeqCst);
            Err(("限流中".into(), 600))
        };
        let mut config = Config {
            accounts: vec![row("one", Provider::NewApi)],
            ..Config::default()
        };
        service.refresh_with(config.accounts.clone(), query.clone());
        assert_eq!(take(&service, &config).result.unwrap_err(), "限流中");
        service.refresh_with(Vec::new(), query.clone());
        service.refresh_with(config.accounts.clone(), query.clone());
        assert_eq!(take(&service, &config).result.unwrap_err(), "限流中");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        config.accounts[0].slot = Some("other-binding".into());
        service.refresh_with(config.accounts.clone(), query);
        assert_eq!(take(&service, &config).result.unwrap_err(), "限流中");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
    #[test]
    fn late_result_from_replaced_key_is_discarded() {
        let service = Service::start();
        let old = row("same", Provider::Glm);
        let mut new = old.clone();
        new.slot = Some("new".into());
        service.reply.send((Request { account: old, grant_revision: 0 }, Err("stale".into()))).unwrap();
        service
            .reply
            .send((Request { account: new.clone(), grant_revision: 0 }, Err("current".into())))
            .unwrap();
        let config = Config {
            accounts: vec![new],
            ..Config::default()
        };
        assert_eq!(
            service.try_recv(&config).unwrap().result.unwrap_err(),
            "current"
        );
        assert!(service.try_recv(&config).is_none());
    }

    #[test]
    fn workbuddy_reauthorization_discards_an_inflight_old_grant_and_queues_the_new_one() {
        let mut service = Service::start();
        let mut account = row("work", Provider::WorkBuddy);
        account.slot = Some("a".repeat(64));
        let config = Config { accounts: vec![account.clone()], ..Config::default() };
        let (started, waiting) = mpsc::channel();
        let (release, blocker) = mpsc::channel();
        let blocker = Arc::new(Mutex::new(blocker));
        let count = Arc::new(AtomicUsize::new(0));
        let attempts = count.clone();
        let query = move |_: &ureq::Agent, _: &Account| {
            if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                started.send(()).unwrap();
                blocker.lock().unwrap().recv_timeout(Duration::from_secs(5)).unwrap();
                Err((crate::quota::workbuddy::LOGIN_REQUIRED.into(), 60))
            } else {
                Ok(Snapshot { plan: "fresh".into(), ..Default::default() })
            }
        };
        assert!(service.refresh_with(config.accounts.clone(), query.clone()));
        waiting.recv_timeout(Duration::from_secs(5)).unwrap();
        service.workbuddy_binding_changed(account.id.clone(), &config);
        assert!(service.refresh_with(config.accounts.clone(), query));
        release.send(()).unwrap();
        assert_eq!(take(&service, &config).result.unwrap().plan, "fresh");
        assert_eq!(count.load(Ordering::SeqCst), 2);
        assert!(service.try_recv(&config).is_none());
    }

    #[test]
    fn workbuddy_reauthorization_invalidates_only_the_reauthorized_accounts_backoff() {
        let mut service = Service::start();
        let mut personal = row("personal", Provider::WorkBuddy);
        let mut team = row("team", Provider::WorkBuddy);
        personal.slot = Some("a".repeat(64));
        team.slot = Some("b".repeat(64));
        let config = Config { accounts: vec![personal.clone(), team], ..Config::default() };
        let authorized = Arc::new(AtomicBool::new(false));
        let active = authorized.clone();
        let query = move |_: &ureq::Agent, row: &Account| {
            if active.load(Ordering::SeqCst) {
                assert_eq!(row.id, "personal", "the unmodified account must keep its retry delay");
                Ok(Snapshot { plan: "restored".into(), ..Default::default() })
            } else {
                Err((crate::quota::workbuddy::LOGIN_REQUIRED.into(), 60))
            }
        };
        assert!(service.refresh_with(config.accounts.clone(), query.clone()));
        for _ in &config.accounts {
            assert_eq!(take(&service, &config).result.unwrap_err(), crate::quota::workbuddy::LOGIN_REQUIRED);
        }
        authorized.store(true, Ordering::SeqCst);
        service.workbuddy_binding_changed(personal.id.clone(), &config);
        assert!(service.refresh_with(config.accounts.clone(), query));
        let mut replies = HashMap::new();
        for _ in &config.accounts {
            let event = take(&service, &config);
            replies.insert(event.id, event.result);
        }
        assert_eq!(replies.remove("personal").unwrap().unwrap().plan, "restored");
        assert_eq!(replies.remove("team").unwrap().unwrap_err(), crate::quota::workbuddy::LOGIN_REQUIRED);
    }
}
