//! Assigned HTTPS origin, metered dispatch and device credential store.
use super::{normalize_host, reserve_on, Error, Location, Position, Search};
use serde_json::Value;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Clone)]
pub(crate) struct Client {
    pub host: String,
    key: Arc<str>,
    pub gate: Arc<AtomicBool>,
    #[cfg(not(test))]
    transport: ureq::Agent,
    #[cfg(test)]
    pub(super) mock: Option<Arc<dyn Fn(&url::Url, &str) -> Result<Value, Error> + Send + Sync>>,
    #[cfg(test)]
    pub(super) budget: Option<std::path::PathBuf>,
}
fn check_status(code: u16, search: bool) -> Result<(), Error> {
    match code {
        200 => Ok(()),
        204 | 404 if search => Ok(()),
        401..=403 => Err(Error::Auth),
        429 => Err(Error::Rate),
        _ => Err(Error::Response),
    }
}
fn validate(payload: Value, lookup: bool) -> Result<Value, Error> {
    if !payload.is_object() {
        return Err(Error::Response);
    }
    if let Some(problem) = payload.get("error") {
        if let Some(code) = problem["status"]
            .as_u64()
            .and_then(|c| u16::try_from(c).ok())
        {
            check_status(code, false)?;
        }
        return Err(Error::Response);
    }
    if let Some(code) = payload.get("code") {
        let n = code
            .as_str()
            .and_then(|c| c.parse().ok())
            .or_else(|| code.as_u64().and_then(|n| u16::try_from(n).ok()))
            .ok_or(Error::Response)?;
        check_status(n, lookup)?;
    }
    Ok(payload)
}
impl Client {
    pub fn new(host: &str, secret: &str, gate: Arc<AtomicBool>) -> Result<Self, Error> {
        let host = normalize_host(host).map_err(|_| Error::Invalid)?;
        if secret.is_empty() || !secret.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::Invalid);
        }
        #[cfg(not(test))]
        let transport = ureq::AgentBuilder::new()
            .max_idle_connections(0)
            .redirects(0)
            .timeout(std::time::Duration::from_secs(18))
            .build();
        Ok(Self {
            host,
            key: Arc::from(secret),
            gate,
            #[cfg(not(test))]
            transport,
            #[cfg(test)]
            mock: None,
            #[cfg(test)]
            budget: None,
        })
    }
    fn request(&self, path: &str, params: &[(&str, &str)]) -> Result<Value, Error> {
        if !self.gate.load(Ordering::Acquire) {
            return Err(Error::Disabled);
        }
        let host = normalize_host(&self.host).map_err(|_| Error::Invalid)?;
        if host != self.host {
            return Err(Error::Invalid);
        }
        let mut url = url::Url::parse(&format!("https://{host}")).map_err(|_| Error::Invalid)?;
        url.set_path(path);
        url.query_pairs_mut().extend_pairs(params);
        #[cfg(test)]
        let usage = self.budget.clone().unwrap_or_else(super::budget_path);
        #[cfg(not(test))]
        let usage = super::budget_path();
        reserve_on(&usage, &chrono::Local::now().date_naive().to_string())?;
        if !self.gate.load(Ordering::Acquire) {
            return Err(Error::Disabled);
        }
        let search = path == "/geo/v2/city/lookup";
        #[cfg(test)]
        let body = self.mock.as_ref().ok_or(Error::Network)?(&url, &self.key)?;
        #[cfg(not(test))]
        let body = {
            use std::io::Read;
            let reply = match self
                .transport
                .get(url.as_str())
                .set("X-QW-Api-Key", &self.key)
                .set("Accept", "application/json")
                .call()
            {
                Ok(ok) => ok,
                Err(ureq::Error::Transport(_)) => return Err(Error::Network),
                Err(ureq::Error::Status(status, _)) => {
                    check_status(status, false)?;
                    return Err(Error::Response);
                }
            };
            let status = reply.status();
            check_status(status, search)?;
            const MAX: usize = 1024 * 1024;
            let mut bytes = Vec::new();
            reply
                .into_reader()
                .take((MAX + 1) as u64)
                .read_to_end(&mut bytes)
                .map_err(|_| Error::Network)?;
            if bytes.len() > MAX {
                return Err(Error::Response);
            }
            if status == 204 && search && bytes.is_empty() {
                serde_json::json!({"location":[]})
            } else {
                serde_json::from_slice(&bytes).map_err(|_| Error::Response)?
            }
        };
        validate(body, search)
    }
    pub fn search(&self, name: &str, area: &str) -> Result<Search, Error> {
        let response = self.request(
            "/geo/v2/city/lookup",
            &[
                ("location", name),
                ("number", "20"),
                ("lang", "zh"),
                ("range", "cn"),
                ("adm", area),
            ],
        )?;
        let mut locations = Vec::new();
        for item in response["location"].as_array().into_iter().flatten() {
            let coord = |k: &str| {
                item[k]
                    .as_str()
                    .and_then(|s| s.parse::<f64>().ok())
                    .or_else(|| item[k].as_f64())
            };
            let (Some(lat), Some(lon), Some(label), Some(tz)) = (
                coord("lat"),
                coord("lon"),
                item["name"].as_str(),
                item["tz"].as_str(),
            ) else {
                continue;
            };
            let areas = ["adm1", "adm2"]
                .into_iter()
                .filter_map(|k| item[k].as_str())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>();
            let city = Location {
                position: Position {
                    label: label.into(),
                    lat,
                    lon,
                    region: areas.join(" · "),
                },
                timezone: tz.into(),
            };
            if city.valid() && !locations.contains(&city) {
                locations.push(city);
            }
        }
        let mut credits = Vec::new();
        for name in ["sources", "license"] {
            for entry in response["refer"][name]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                credits.push(entry.to_owned());
            }
        }
        Ok(Search { locations, credits })
    }
    pub fn warnings(&self,place:&Location)->Result<Value,Error>{
        if !place.valid(){return Err(Error::Invalid);}
        let p=&place.position;
        self.request(&format!("/weatheralert/v1/current/{:.2}/{:.2}",p.lat,p.lon),&[("lang","zh")])
    }
    pub fn weather(&self, place: &Location, daily: bool) -> Result<Value, Error> {
        if !place.valid() {
            return Err(Error::Invalid);
        }
        let p = &place.position;
        let kind = if daily { "daily" } else { "current" };
        let path = format!("/weather/v1/{kind}/{:.2}/{:.2}", p.lat, p.lon);
        const ARGS: [(&str, &str); 3] = [("lang", "zh"), ("localTime", "true"), ("days", "7")];
        self.request(&path, &ARGS[..if daily { 3 } else { 2 }])
    }
    pub fn test_hybrid(&self) -> Result<(), Error> {
        let place = self.search("北京", "")?.locations.into_iter().next().ok_or(Error::Response)?;
        let v = self.warnings(&place)?;
        if v["alerts"].is_array() || v["metadata"]["zeroResult"] == true {
            Ok(())
        } else {
            Err(Error::Response)
        }
    }
    pub fn test(&self) -> Result<(), Error> {
        let place = self
            .search("北京", "")?
            .locations
            .into_iter()
            .next()
            .ok_or(Error::Response)?;
        super::parse_current(
            &self.weather(&place, false)?,
            &place,
            chrono::Utc::now().timestamp(),
        )?;
        super::parse_daily(&self.weather(&place, true)?, &place)?;
        Ok(())
    }
    #[cfg(all(windows, not(test)))]
    fn entry(slot: &str) -> Result<keyring::Entry, Error> {
        if slot.is_empty() {
            return Err(Error::Invalid);
        }
        keyring::Entry::new("JinoIsland.Weather.QWeather", slot).map_err(|_| Error::Storage)
    }
    pub fn store(&self, slot: &str) -> Result<(), Error> {
        #[cfg(all(windows, not(test)))]
        {
            Self::entry(slot)?
                .set_password(&self.key)
                .map_err(|_| Error::Storage)
        }
        #[cfg(any(not(windows), test))]
        {
            let _ = slot;
            if cfg!(test) {
                Ok(())
            } else {
                Err(Error::Storage)
            }
        }
    }
    pub fn load(host: &str, slot: &str, gate: Arc<AtomicBool>) -> Option<Self> {
        #[cfg(all(windows, not(test)))]
        {
            let secret = Self::entry(slot).ok()?.get_password().ok()?;
            Self::new(host, &secret, gate).ok()
        }
        #[cfg(any(not(windows), test))]
        {
            let _ = (host, slot, gate);
            None
        }
    }
    pub fn delete(slot: &str) -> Result<(), Error> {
        #[cfg(all(windows, not(test)))]
        {
            match Self::entry(slot)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(_) => Err(Error::Storage),
            }
        }
        #[cfg(any(not(windows), test))]
        {
            let _ = slot;
            Ok(())
        }
    }
}
#[cfg(test)]
mod protocol {
    use super::*;
    #[test]
    fn http_and_embedded_errors_preserve_pause_and_lookup_semantics() {
        for n in [401u16, 402, 403, 429, 500] {
            let expected = match n {
                401..=403 => Error::Auth,
                429 => Error::Rate,
                _ => Error::Response,
            };
            assert_eq!(check_status(n, false), Err(expected));
            assert_eq!(
                validate(serde_json::json!({"error":{"status":n}}), false),
                Err(expected)
            );
            assert_eq!(
                validate(serde_json::json!({"code":n.to_string()}), true),
                Err(expected)
            );
        }
        assert!(validate(serde_json::json!({"code":"404"}), true).is_ok());
        assert_eq!(
            validate(serde_json::json!({"code":"404"}), false),
            Err(Error::Response)
        );
        assert_eq!(validate(Value::Null, false), Err(Error::Response));
    }
}
