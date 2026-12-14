//! Weather model and non-blocking coordinator for the settings and island surfaces.
mod geography;
mod network;
mod report;
pub use geography::{geocode, search_cities};
pub use network::{fetch, locate};
pub use report::{clock, describe, kind, parse, Day, Hour, Kind, Position, Snapshot, SunTimes};

#[cfg(test)]
use geography::{city_candidates, city_queries, rank_cities, unique_city};
#[cfg(test)]
use network::{
    fetch_at, fetch_forecast, get, get_with_proxy, http_agent, http_agent_for, locate_with_sources,
    parse_location,
};
use serde::de::DeserializeOwned;
#[cfg(test)]
use serde_json::Value;
#[cfg(test)]
use std::{io::Read, time::Duration};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};
pub const INTERVAL: i64 = 15 * 60;
pub const MAX_CITIES: usize = 5;
pub const FORECAST_DAYS: usize = 7;
const LOCATE_TTL: i64 = 3 * 60 * 60;
const CACHE_LIMIT: usize = MAX_CITIES + 2;

type Places = Result<Vec<Position>, String>;
#[derive(Default)]
pub struct CitySearch {
    pub results: Vec<Position>,
    pub error: Option<String>,
    query: String,
    changed_at: f64,
    requested: Option<String>,
    rx: Option<Receiver<(String, Places)>>,
}
impl CitySearch {
    pub fn pending(&self) -> bool {
        self.error.is_none()
            && (self.rx.is_some()
                || self.query.chars().nth(1).is_some()
                    && self.requested.as_ref() != Some(&self.query))
    }
    #[cfg(test)]
    pub(crate) fn seed(&mut self, query: &str, results: Vec<Position>) {
        self.query = query.to_owned();
        self.requested = Some(self.query.clone());
        self.results = results;
    }
    pub fn retry(&mut self) {
        self.requested = None;
        self.error = None;
    }
    pub fn update(&mut self, text: &str, time: f64) {
        let text = text.trim();
        if self.query != text {
            text.clone_into(&mut self.query);
            self.changed_at = time;
            self.retry();
            self.results.clear();
        }
        let completion = self.rx.as_ref().map(Receiver::try_recv);
        match completion {
            Some(Ok((asked, answer))) => {
                self.rx = None;
                if asked == text {
                    self.requested = Some(asked);
                    match answer {
                        Ok(items) => {
                            self.results = items;
                            self.error = None;
                        }
                        Err(reason) => self.error = Some(reason),
                    }
                }
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.rx = None;
                if self.requested.as_deref() == Some(text) {
                    self.error = Some("城市搜索没有响应，请重试".into());
                }
            }
            _ => {}
        }
        if cfg!(test)
            || self.rx.is_some()
            || self.requested.as_deref() == Some(text)
            || text.chars().nth(1).is_none()
            || time - self.changed_at < 0.45
        {
            return;
        }
        let asked = text.to_owned();
        self.requested = Some(asked.clone());
        let (send, receive) = mpsc::channel();
        self.rx = Some(receive);
        let _ = std::thread::Builder::new()
            .name("weather-city".into())
            .spawn(move || {
                let answer = search_cities(&network::http_agent(), &asked);
                let _ = send.send((asked, answer));
            });
    }
}

#[derive(Default)]
pub struct State {
    // The last usable reading remains available while the next request is in flight.
    pub snapshot: Option<Snapshot>,
    pub loading: bool,
    pub error: Option<String>,
    pub failures: u32,
    pub last_start: f64,
    rx: Option<(Receiver<Result<Snapshot, String>>, bool)>,

    // Draft city input and the page that owns its dropdown.
    pub picker_open: bool,
    pub manual_city: bool,
    pub city_input: String,
    pub selected_city: Option<Position>,
    pub cities: CitySearch,

    // The applied site, and the identity used by the most recent fetch.
    pub active_position: Option<Position>,
    last_position: Option<Position>,
    last_city: Option<String>,
    located: Option<(Position, i64)>,
    location_proxy: Option<String>,

    // These times are local UI animation times, independent of the forecast clock.
    pub show_week: bool,

    cache: Option<PathBuf>,
    cached: Vec<Snapshot>,
}

fn load_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    std::fs::File::open(path)
        .ok()
        .and_then(|f| serde_json::from_reader(std::io::BufReader::new(f)).ok())
}
fn cache_matches(report: &Snapshot, city: &str, position: Option<&Position>) -> bool {
    if city.trim().is_empty() {
        return report.auto;
    }
    !report.auto
        && position.is_some_and(|p| {
            p.label == city.trim() && p.valid() && Some(p) == report.position.as_ref()
        })
}

impl State {
    pub fn load(city: &str, selection: Option<&Position>) -> Self {
        let position = selection
            .filter(|p| p.label == city.trim() && p.valid())
            .cloned();
        let mut state = Self {
            city_input: city.into(),
            manual_city: !city.trim().is_empty(),
            active_position: position.clone(),
            selected_city: position,
            ..Self::default()
        };
        if !cfg!(test) {
            let directory = crate::model::config_dir();
            let file = directory.join("weather-cities.json");
            state.cached = load_json(&file).unwrap_or_else(|| {
                let mut previous = load_json::<Snapshot>(&directory.join("weather.json"));
                if let Some(s) = &mut previous {
                    s.auto |= city.trim().is_empty();
                }
                previous.into_iter().collect()
            });
            state.cached.truncate(CACHE_LIMIT);
            state.snapshot = state
                .cached_for(city, state.active_position.as_ref())
                .cloned();
            state.cache = Some(file);
        }
        state
    }
    pub fn cached_for(&self, city: &str, position: Option<&Position>) -> Option<&Snapshot> {
        self.cached
            .iter()
            .find(|s| cache_matches(s, city, position))
    }
    pub fn switch(&mut self, city: &str, position: Option<Position>, now: i64) {
        self.rx.take();
        self.loading = false;
        self.failures = 0;
        self.error = None;
        self.picker_open = false;
        self.manual_city = position.is_some();
        self.active_position = position;
        self.snapshot = self
            .cached_for(city, self.active_position.as_ref())
            .cloned();
        if self
            .snapshot
            .as_ref()
            .is_some_and(|s| (0..INTERVAL).contains(&now.saturating_sub(s.at)))
        {
            self.last_city = Some(city.trim().to_owned());
            self.last_position = self.active_position.clone();
        } else if !self.city_changed(city) {
            self.last_city = None;
        }
    }
    pub fn forget_city(&mut self, position: &Position) {
        self.cached
            .retain(|s| s.auto || s.position.as_ref() != Some(position));
        self.persist();
    }
    fn persist(&self) {
        if let Some(file) = &self.cache {
            if let Ok(bytes) = serde_json::to_vec(&self.cached) {
                let _ = crate::model::atomic_write(file, &bytes);
            }
        }
    }
    pub fn picked_city(&self) -> Option<&Position> {
        self.selected_city
            .as_ref()
            .filter(|p| p.label == self.city_input.trim() && p.valid())
    }
    pub fn draft_position(&self) -> Option<&Position> {
        self.picked_city().filter(|_| self.manual_city)
    }
    pub fn draft_city(&self) -> Option<&str> {
        if self.manual_city {
            self.draft_position().map(|p| p.label.as_str())
        } else {
            Some("")
        }
    }
    pub fn can_apply(&self, time: f64) -> bool {
        !self.loading
            && self.draft_city().is_some_and(|name| {
                self.draft_position() != self.active_position.as_ref()
                    || self.can_refresh(name, time)
            })
    }
    fn position_for(&self, city: &str) -> Option<&Position> {
        self.active_position
            .as_ref()
            .filter(|p| !city.trim().is_empty() && p.label == city.trim())
    }
    pub fn city_changed(&self, city: &str) -> bool {
        self.last_city.as_deref() != Some(city.trim())
            || self.last_position.as_ref() != self.position_for(city)
    }
    pub fn stale(&self, now: i64) -> bool {
        self.snapshot
            .as_ref()
            .is_none_or(|s| !(0..INTERVAL).contains(&now.saturating_sub(s.at)))
    }
    pub fn backoff(&self) -> f64 {
        const RETRY: [u16; 6] = [0, 120, 240, 480, 960, 1800];
        f64::from(RETRY[(self.failures as usize).min(RETRY.len() - 1)])
    }
    pub fn can_refresh(&self, city: &str, time: f64) -> bool {
        let wait = if self.error.is_some() { 120. } else { 30. };
        !self.loading && (self.city_changed(city) || time - self.last_start >= wait)
    }
    pub fn should_refresh(&self, city: &str, time: f64, now: i64, enabled: bool) -> bool {
        enabled
            && self.can_refresh(city, time)
            && (self.city_changed(city)
                || self.stale(now) && time - self.last_start >= self.backoff())
    }
    pub fn forget_location(&mut self) {
        self.located = None;
    }
    fn cached_location(
        &mut self,
        city: &str,
        now: i64,
        proxy: Option<&str>,
        manual: bool,
    ) -> Option<Position> {
        if self.location_proxy.as_deref() != proxy {
            self.location_proxy = proxy.map(str::to_owned);
            self.forget_location();
        }
        if !city.is_empty() {
            return None;
        }
        if manual {
            self.forget_location();
        }
        self.located
            .as_ref()
            .filter(|(point, at)| {
                point.valid() && (0..LOCATE_TTL).contains(&now.saturating_sub(*at))
            })
            .map(|(point, _)| point.clone())
    }
    pub fn refresh(&mut self, city: &str, time: f64) -> bool {
        self.issue(city, time, false)
    }
    pub fn refresh_manual(&mut self, city: &str, time: f64) -> bool {
        self.issue(city, time, true)
    }
    fn issue(&mut self, city: &str, time: f64, manual: bool) -> bool {
        let name = city.trim();
        if !self.can_refresh(name, time) {
            return false;
        }
        let selected = self.position_for(name).cloned();
        if self.last_city.is_some() && self.city_changed(name) {
            self.snapshot = self.cached_for(name, selected.as_ref()).cloned();
            self.failures = 0;
            self.error = None;
        }
        self.last_position = selected.clone();
        self.last_city = Some(name.to_owned());
        self.last_start = time;
        let reuse = self.cached_location(
            name,
            chrono::Utc::now().timestamp(),
            network::network_proxy().as_deref(),
            manual,
        );
        let (send, receive) = mpsc::channel();
        self.loading = true;
        self.rx = Some((receive, name.is_empty() && reuse.is_none()));
        let city = name.to_owned();
        let _ = std::thread::Builder::new()
            .name("weather-forecast".into())
            .spawn(move || {
                if cfg!(test) {
                    let _ = send.send(Err("天气测试未连接外部服务".into()));
                    return;
                }
                let agent = network::http_agent();
                let result = match reuse {
                    Some(p) => network::fetch_forecast(&agent, p),
                    None => network::fetch_at(&agent, &city, selected.as_ref()),
                };
                let _ = send.send(result);
            });
        true
    }
    pub fn poll(&mut self, city: &str, enabled: bool) -> bool {
        let Some((receiver, new_location)) = self.rx.as_ref() else {
            return false;
        };
        let new_location = *new_location;
        if !enabled || self.city_changed(city) {
            self.rx = None;
            self.loading = false;
            return true;
        }
        let result = match receiver.try_recv() {
            Ok(report) => report,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err("天气服务没有响应".into()),
        };
        self.rx = None;
        self.loading = false;
        match result {
            Err(reason) => {
                self.error = Some(reason);
                self.failures = self.failures.saturating_add(1);
            }
            Ok(mut report) => {
                report.auto = city.trim().is_empty();
                if new_location {
                    if let Some(point) = &report.position {
                        self.located = Some((point.clone(), report.at));
                    }
                }
                self.cached
                    .retain(|s| s.auto != report.auto || !s.auto && s.position != report.position);
                self.cached.insert(0, report.clone());
                self.cached.truncate(CACHE_LIMIT);
                self.persist();
                self.snapshot = Some(report);
                self.error = None;
                self.failures = 0;
            }
        }
        true
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/weather.rs"
));

/// Optional, hourly, separate from the forecast and from QWeather's key budget.
pub(crate) fn air_quality((lat,lon):(f64,f64))->Option<(u16,i64)> {
    let mut url=url::Url::parse("https://air-quality-api.open-meteo.com/v1/air-quality").ok()?;
    url.query_pairs_mut().append_pair("latitude",&format!("{lat:.3}")).append_pair("longitude",&format!("{lon:.3}"))
        .append_pair("current","us_aqi").append_pair("timeformat","unixtime");
    let data=network::get(&network::http_agent(),&url,"空气质量").ok()?;
    let value=data["current"]["us_aqi"].as_f64()?;
    let at=data["current"]["time"].as_i64()?;
    ((0.0..=500.0).contains(&value) && chrono::Utc::now().timestamp().abs_diff(at)<7200).then_some((value.round() as u16,at))
}
