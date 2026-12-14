//! QWeather settings, durable request accounting and independent current/forecast schedules.
mod forecast;
mod service;
use crate::weather::{Position, Snapshot};
use chrono::TimeZone;
#[cfg(test)]
use forecast::timestamp;
use forecast::{attributions, parse_current, parse_daily};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub(crate) use service::Client;
#[cfg(test)]
use std::sync::{atomic::AtomicBool, Arc};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::Ordering,
        mpsc::{self, Receiver, TryRecvError},
    },
};

pub(crate) const DAY_LIMIT: u32 = 1_000;
pub(crate) const LIMIT: u32 = 5000;
pub(crate) const CURRENT_INTERVAL: i64 = 60 * 60;
pub(crate) const DAILY_INTERVAL: i64 = 6 * 60 * 60;
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Provider {
    #[default]
    OpenMeteo,
    Qweather,
}
impl Provider {
    pub fn name(self) -> &'static str {
        if self == Self::Qweather {
            crate::tr!("和风天气", "QWeather")
        } else {
            "Open-Meteo"
        }
    }
    pub fn url(self) -> &'static str {
        if self == Self::Qweather {
            "https://www.qweather.com/"
        } else {
            "https://open-meteo.com/"
        }
    }
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Location {
    pub position: Position,
    pub timezone: String,
}
impl Location {
    pub fn valid(&self) -> bool {
        self.position.valid() && self.timezone.parse::<chrono_tz::Tz>().is_ok()
    }
}
pub(crate) struct Search {
    pub locations: Vec<Location>,
    pub credits: Vec<String>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Config {
    pub provider: Provider,
    pub hybrid: bool,
    pub host: String,
    pub credential: String,
    pub location: Option<Location>,
    pub saved: Vec<Location>,
}

fn stored(name: &str) -> PathBuf {
    crate::model::config_dir().join(name)
}
fn write_json<T: Serialize>(file: &Path, record: &T) -> Result<(), Error> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|_| Error::Storage)?;
    }
    let bytes = serde_json::to_vec(record).map_err(|_| Error::Storage)?;
    crate::model::atomic_write(file, &bytes).map_err(|_| Error::Storage)
}
fn read_json<T: serde::de::DeserializeOwned>(file: &Path) -> Result<Option<T>, Error> {
    let f = match std::fs::File::open(file) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Error::Storage),
    };
    serde_json::from_reader(std::io::BufReader::new(f))
        .map(Some)
        .map_err(|_| Error::Storage)
}
impl Config {
    pub fn load() -> Self {
        let mut loaded = read_json::<Self>(&stored("weather-provider.json"))
            .ok()
            .flatten()
            .unwrap_or_default();
        loaded.location = loaded.location.filter(Location::valid);
        loaded.saved.retain(Location::valid);
        loaded.saved.truncate(crate::weather::MAX_CITIES);
        loaded
    }
    pub fn save(&self) -> Result<(), Error> {
        write_json(&stored("weather-provider.json"), self)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Invalid,
    Auth,
    Rate,
    Limit,
    Network,
    Response,
    Storage,
    Disabled,
}
impl Error {
    pub fn text(self) -> &'static str {
        match self{
        Self::Invalid=>crate::tr!("请填写有效的官方 API Host 和 API Key。","Enter your assigned API host and API key."),
        Self::Auth=>crate::tr!("和风拒绝了请求，请检查凭据、权限、余额和当日用量。","QWeather denied the request. Check credentials, account balance and API permissions."),
        Self::Rate=>crate::tr!("和风请求过于频繁，已暂停自动重试，请稍后手动刷新。","QWeather has limited requests. Try refreshing manually later."),
        Self::Limit=>crate::tr!("本机已达到和风日或月保护上限，额度重置后自动恢复。","Local daily or monthly limit reached. Requests resume after reset."),
        Self::Network=>crate::tr!("无法连接和风天气，请检查网络后重试。","Couldn't reach QWeather. Check your network and try again."),
        Self::Response=>crate::tr!("和风返回的数据无效或暂不可用。","QWeather data is invalid or unavailable."),
        Self::Storage=>crate::tr!("无法安全保存配置或请求计数，已停止请求。","Could not save settings or request count. Requests are paused."),
        Self::Disabled=>crate::tr!("天气模块已关闭，请先在页面模块中开启。","Enable the Weather module to continue."),
    }
    }
    fn pauses(self) -> bool {
        matches!(self, Self::Rate | Self::Auth | Self::Limit | Self::Storage)
    }
}
pub(crate) fn normalize_host(input: &str) -> Result<String, &'static str> {
    let value = input.trim().to_ascii_lowercase();
    if value.is_empty() {
        return Err(crate::tr!(
            "请填写控制台分配的 API Host。",
            "Enter the API host assigned in the console."
        ));
    }
    let host = value.strip_prefix("https://").unwrap_or(&value);
    let valid_label = |label: &str| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    if host.len() <= 253 && host.ends_with(".qweatherapi.com") && host.split('.').all(valid_label) {
        return Ok(host.into());
    }
    Err(crate::tr!(
        "请填写官方 qweatherapi.com 专属域名，不含路径、端口或其他参数。",
        "Enter your assigned qweatherapi.com host without a path, port or query."
    ))
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Usage {
    day: String,
    today: u32,
    month: String,
    attempts: u32,
}
#[cfg(test)]
fn month() -> String {
    chrono::Local::now().format("%Y-%m").to_string()
}
fn budget_path() -> PathBuf {
    stored("qweather-usage.json")
}
#[cfg(test)]
fn reserve(file: &Path, period: &str) -> Result<(), Error> {
    reserve_on(file, &format!("{period}-01"))
}
fn reserve_on(file: &Path, date: &str) -> Result<(), Error> {
    let period = &date[..7];
    // Keep the lock on a separate stable inode: the JSON record itself is replaced atomically.
    let folder = file.parent().ok_or(Error::Storage)?;
    std::fs::create_dir_all(folder).map_err(|_| Error::Storage)?;
    let guard = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(file.with_extension("lock"))
        .map_err(|_| Error::Storage)?;
    guard.lock().map_err(|_| Error::Storage)?;
    let previous: Usage = read_json(file)?.unwrap_or_default();
    let used = if previous.month == period {
        previous.attempts
    } else {
        0
    };
    let today = if previous.day == date { previous.today } else { 0 };
    if used >= LIMIT || today >= DAY_LIMIT {
        return Err(Error::Limit);
    }
    write_json(
        file,
        &Usage {
            month: period.into(),
            day: date.into(),
            today: today + 1,
            attempts: used + 1,
        },
    )
}
pub(crate) fn totals() -> Result<(u32, u32), Error> {
    let u = read_json::<Usage>(&budget_path())?.unwrap_or_default();
    let day = chrono::Local::now().date_naive().to_string();
    Ok((if u.day == day {u.today} else {0}, if u.month == day[..7] {u.attempts} else {0}))
}
pub(crate) fn budget_exhausted() -> bool {
    !matches!(totals(), Ok((d, m)) if d < DAY_LIMIT && m < LIMIT)
}
pub(crate) fn spawn<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Receiver<Result<T, Error>> {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("weather-provider".into())
        .spawn(move || {
            let _ = tx.send(job());
        });
    rx
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Cache {
    host: String,
    location: Option<Location>,
    current: Option<Value>,
    daily: Option<Value>,
    current_at: i64,
    daily_at: i64,
}
type Ticket = Option<Receiver<Result<Value, Error>>>;
#[derive(Default)]
pub(crate) struct Runtime {
    cache: Cache,
    current: Ticket,
    daily: Ticket,
    last_current: i64,
    last_daily: i64,
    pub error: Option<Error>,
    errors: [Option<Error>; 2],
    paused: bool,
    current_failures: u32,
    retry_count: [u8; 2],
    snapshot_second: Option<i64>,
    snapshot_date: Option<chrono::NaiveDate>,
    limit_check_minute: Option<i64>,
}

fn take_result(slot: &mut Ticket) -> Option<Result<Value, Error>> {
    let received = match slot.as_ref()?.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Disconnected) => Err(Error::Network),
        Err(TryRecvError::Empty) => return None,
    };
    *slot = None;
    Some(received)
}
impl Runtime {
    pub fn reset(&mut self, host: &str, location: Option<Location>) {
        let stored = read_json::<Cache>(&stored("qweather-cache.json"))
            .ok()
            .flatten();
        let cache = stored
            .filter(|c| c.host == host && c.location == location)
            .unwrap_or_else(|| Cache {
                host: host.into(),
                location,
                ..Cache::default()
            });
        *self = Self {
            cache,
            ..Self::default()
        };
        self.day_changed(chrono::Utc::now().timestamp());
    }
    fn day_changed(&mut self, now: i64) -> bool {
        if self.snapshot_second.replace(now) == Some(now) {
            return false;
        }
        let civil = self
            .cache
            .location
            .as_ref()
            .and_then(|l| l.timezone.parse::<chrono_tz::Tz>().ok())
            .and_then(|z| z.timestamp_opt(now, 0).single())
            .map(|t| t.date_naive());
        std::mem::replace(&mut self.snapshot_date, civil) != civil
    }
    pub fn stamps(&self) -> (i64, i64) {
        (self.cache.current_at, self.cache.daily_at)
    }
    pub fn loading(&self) -> bool {
        self.daily.is_some() || self.current.is_some()
    }
    pub fn current_refresh_failed(&self) -> bool {
        self.current_failures >= 2 || self.paused && self.error.is_some()
    }
    pub fn can_refresh(&self, now: i64) -> bool {
        !self.loading() && now.saturating_sub(self.last_daily.max(self.last_current)) >= 30
    }
    pub fn refresh(&mut self, client: &Client, now: i64, manual: bool) {
        if !client.gate.load(Ordering::Acquire) {
            self.current = None;
            self.daily = None;
            return;
        }
        if manual {
            if !self.can_refresh(now) {
                return;
            }
            self.paused = false;
            self.errors = [None; 2];
            self.error = None;
        } else if self.paused {
            let minute = now.div_euclid(60);
            if self.error != Some(Error::Limit)
                || self.limit_check_minute.replace(minute) == Some(minute)
                || budget_exhausted()
            {
                return;
            }
            self.paused = false;
        }
        let Some(location) = &self.cache.location else {
            return;
        };
        let inputs = [
            (
                &mut self.current,
                &mut self.last_current,
                self.cache.current_at,
                CURRENT_INTERVAL,
                self.cache.current.is_none(),
                false,
            ),
            (
                &mut self.daily,
                &mut self.last_daily,
                self.cache.daily_at,
                DAILY_INTERVAL,
                self.cache.daily.is_none(),
                true,
            ),
        ];
        for (slot, last, data_at, interval, missing, daily) in inputs {
            let since = now.saturating_sub(data_at);
            // A manual refresh updates conditions, reusing a still-valid daily forecast.
            let wait = if manual { 30 } else { 120 << self.retry_count[daily as usize].saturating_sub(1).min(4) };
            let same_day = !daily || location.timezone.parse::<chrono_tz::Tz>().ok().is_some_and(|tz| {
                let date = |at| tz.timestamp_opt(at, 0).single().map(|t| t.date_naive());
                date(now) == date(data_at)
            });
            if slot.is_some()
                || now.saturating_sub(*last) < wait
                || ((!manual || daily) && !missing && (0..interval).contains(&since) && same_day)
            {
                continue;
            }
            let requested = location.clone();
            let c = client.clone();
            *last = now;
            *slot = Some(spawn(move || c.weather(&requested, daily)));
        }
    }
    pub fn poll(&mut self, enabled: bool, now: i64) -> bool {
        if !enabled {
            self.current = None;
            self.daily = None;
            return false;
        }
        let results = [take_result(&mut self.current), take_result(&mut self.daily)];
        let mut changed = false;
        for (i, ticket) in results.into_iter().enumerate() {
            let Some(response) = ticket else {
                continue;
            };
            let checked = response.and_then(|raw| {
                let place = self.cache.location.as_ref().ok_or(Error::Response)?;
                if i == 0 {
                    parse_current(&raw, place, now)?;
                } else {
                    parse_daily(&raw, place)?;
                }
                Ok(raw)
            });
            self.retry_count[i] = if checked.is_err() { self.retry_count[i].saturating_add(1) } else { 0 };
            self.errors[i] = checked.as_ref().err().copied();
            match checked {
                Ok(raw) => {
                    if i == 0 {
                        self.cache.current = Some(raw);
                        self.cache.current_at = now;
                        self.current_failures = 0;
                    } else {
                        self.cache.daily = Some(raw);
                        self.cache.daily_at = now;
                    }
                    changed = true;
                }
                Err(reason) => {
                    self.paused |= reason.pauses();
                    if i == 0 {
                        self.current_failures = self.current_failures.saturating_add(1);
                    }
                }
            }
        }
        // A pausing cause takes priority over a transient error on the other endpoint.
        self.error = self
            .errors
            .iter()
            .copied()
            .flatten()
            .find(|e| e.pauses())
            .or_else(|| self.errors.iter().copied().flatten().next());
        if changed {
            let _ = write_json(&stored("qweather-cache.json"), &self.cache);
        }
        self.day_changed(now) || changed
    }
    pub fn snapshot(&self) -> Option<Snapshot> {
        let place = self.cache.location.as_ref()?;
        let mut snapshot =
            parse_current(self.cache.current.as_ref()?, place, self.cache.current_at).ok()?;
        if let Some(raw) = &self.cache.daily {
            if let Ok((days, sun)) = parse_daily(raw, place) {
                if let Some(first) = days.first() {
                    snapshot.high = Some(first.high);
                    snapshot.low = Some(first.low);
                }
                if let Some(sun) = &sun {
                    let now = chrono::Utc::now().timestamp();
                    snapshot.day = (sun.sunrise..sun.sunset).contains(&now);
                    snapshot.sunrise = Some(sun.clock(sun.sunrise));
                    snapshot.sunset = Some(sun.clock(sun.sunset));
                }
                snapshot.days = days;
                snapshot.sun_times = sun;
                snapshot.attributions.extend(attributions(raw));
            }
        }
        snapshot.attributions.sort_unstable();
        snapshot.attributions.dedup();
        Some(snapshot)
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/qweather.rs"
));
#[cfg(test)]
mod integrity {
    use super::*;
    #[test]
    fn failed_worker_releases_its_slot_and_retains_last_valid_snapshot() {
        let mut state = Runtime::default();
        let (sender, receiver) = mpsc::channel();
        state.current = Some(receiver);
        state.cache.current = Some(serde_json::json!({"fixture":true}));
        state.cache.current_at = 123;
        drop(sender);
        state.poll(true, 124);
        assert!(!state.loading());
        assert_eq!(state.error, Some(Error::Network));
        assert_eq!(state.stamps().0, 123);
        assert_eq!(state.cache.current.unwrap()["fixture"], true);
    }
    #[test]
    fn independent_processes_share_the_last_request() {
        use std::process::{Command, Stdio};
        const CHILD: &str = "DABAI_TEST_WEATHER_BUDGET_PROCESS";
        if let (Some(path), Some(verdict)) = (
            std::env::var_os(CHILD),
            std::env::var_os("DABAI_TEST_WEATHER_BUDGET_VERDICT"),
        ) {
            let label = match reserve(&PathBuf::from(path), "fixture") {
                Ok(()) => "consumed",
                Err(Error::Limit) => "limited",
                other => panic!("{other:?}"),
            };
            std::fs::write(verdict, label).unwrap();
            return;
        }
        let dir = std::env::temp_dir().join(format!(
            "weather-two-processes-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let budget = dir.join("usage.json");
        write_json(
            &budget,
            &Usage {
                month: "fixture".into(),
                attempts: LIMIT - 1,
                ..Default::default()
            },
        )
        .unwrap();
        let mut children = Vec::new();
        for index in 0..2 {
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            children.push(
                cmd.args([
                    "qweather::integrity::independent_processes_share_the_last_request",
                    "--exact",
                ])
                .env(CHILD, &budget)
                .env(
                    "DABAI_TEST_WEATHER_BUDGET_VERDICT",
                    dir.join(index.to_string()),
                )
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
            );
        }
        for mut child in children {
            assert!(child.wait().unwrap().success());
        }
        let mut verdicts = (0..2)
            .map(|i| std::fs::read_to_string(dir.join(i.to_string())).unwrap())
            .collect::<Vec<_>>();
        verdicts.sort();
        assert_eq!(verdicts, ["consumed", "limited"]);
        assert_eq!(
            read_json::<Usage>(&budget).unwrap().unwrap().attempts,
            LIMIT
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
