use chrono::{Datelike, NaiveDate, NaiveDateTime, TimeZone};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Sun,
    Moon,
    Partly,
    PartlyNight,
    Cloud,
    Fog,
    Drizzle,
    Rain,
    Shower,
    Snow,
    Thunder,
}
struct Condition {
    kind: Kind,
    zh: &'static str,
    en: &'static str,
}

fn condition(wmo: u8) -> Condition {
    use Kind::*;
    let (kind, zh, en) = match wmo {
        0 => (Sun, "晴", "Clear"),
        1 => (Partly, "晴间多云", "Mostly clear"),
        2 => (Partly, "多云", "Partly cloudy"),
        3 => (Cloud, "阴", "Overcast"),
        45 | 48 => (Fog, "雾", "Fog"),
        51 | 53 => (Drizzle, "毛毛雨", "Drizzle"),
        55 => (Drizzle, "强毛毛雨", "Heavy drizzle"),
        56 | 57 => (Drizzle, "冻雨", "Freezing rain"),
        66 | 67 => (Rain, "冻雨", "Freezing rain"),
        61 => (Rain, "小雨", "Light rain"),
        63 => (Rain, "中雨", "Moderate rain"),
        65 => (Rain, "大雨", "Heavy rain"),
        71 => (Snow, "小雪", "Light snow"),
        73 => (Snow, "中雪", "Moderate snow"),
        75 => (Snow, "大雪", "Heavy snow"),
        77 => (Snow, "米雪", "Snow grains"),
        80 => (Shower, "阵雨", "Showers"),
        81 => (Shower, "强阵雨", "Heavy showers"),
        82 => (Shower, "暴雨", "Downpour"),
        85 => (Snow, "阵雪", "Snow showers"),
        86 => (Snow, "强阵雪", "Heavy snow showers"),
        95 => (Thunder, "雷阵雨", "Thunderstorms"),
        97 => (Thunder, "强雷阵雨", "Severe thunderstorms"),
        96 | 99 => (Thunder, "雷暴伴冰雹", "Thunderstorms with hail"),
        _ => (Cloud, "多云", "Partly cloudy"),
    };
    Condition { kind, zh, en }
}
pub fn kind(code: u8, daylight: bool) -> Kind {
    let icon = condition(code).kind;
    if daylight {
        return icon;
    }
    match icon {
        Kind::Sun => Kind::Moon,
        Kind::Partly => Kind::PartlyNight,
        night => night,
    }
}
pub fn describe(code: u8) -> &'static str {
    let item = condition(code);
    if crate::locale::is_english() {
        item.en
    } else {
        item.zh
    }
}

pub(super) const WEEK: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Day {
    pub label: String,
    #[serde(default)]
    pub date: String,
    pub high: f32,
    pub low: f32,
    pub code: u8,
    pub rain: u32,
}
impl Day {
    pub fn display_label(&self) -> &str {
        if !crate::locale::is_english() {
            return &self.label;
        }
        if self.label == "今天" {
            return "Today";
        }
        if self.label == "明天" {
            return "Tomorrow";
        }
        WEEK.iter()
            .position(|&s| s == self.label)
            .map(|i| ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][i])
            .unwrap_or(&self.label)
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub lat: f64,
    pub lon: f64,
    pub label: String,
    #[serde(default)]
    pub region: String,
}
impl Position {
    pub fn valid(&self) -> bool {
        !self.label.trim().is_empty()
            && (-90.0..=90.).contains(&self.lat)
            && (-180.0..=180.).contains(&self.lon)
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SunTimes {
    pub day_start: i64,
    pub day_end: i64,
    pub sunrise: i64,
    pub sunset: i64,
    pub timezone: String,
}
impl SunTimes {
    pub fn midnight_span(zone: Tz, date: NaiveDate, rise: i64, set: i64) -> Option<Self> {
        let midnight = |on: NaiveDate| {
            zone.from_local_datetime(&on.and_hms_opt(0, 0, 0)?)
                .earliest()
                .map(|t| t.timestamp())
        };
        let a = midnight(date)?;
        let b = midnight(date.succ_opt()?)?;
        (a <= rise && rise < set && set <= b).then(|| Self {
            day_start: a,
            day_end: b,
            sunrise: rise,
            sunset: set,
            timezone: zone.to_string(),
        })
    }
    pub fn midpoint(&self) -> i64 {
        self.sunrise.midpoint(self.sunset)
    }
    pub fn clock(&self, seconds: i64) -> String {
        let local = self
            .timezone
            .parse::<Tz>()
            .ok()
            .and_then(|tz| tz.timestamp_opt(seconds, 0).single());
        local.map_or_else(|| "--:--".into(), |t| t.format("%H:%M").to_string())
    }
    pub fn progress(&self, now: i64) -> Option<f32> {
        if self.sunset <= self.sunrise || now < self.sunrise || now > self.sunset {
            return None;
        }
        Some(
            ((now as f64 - self.sunrise as f64) / (self.sunset as f64 - self.sunrise as f64))
                as f32,
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Hour {
    pub at: i64,
    pub clock: String,
    pub temp: f32,
    pub code: u8,
    pub day: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    #[serde(default)]
    pub hours: Vec<Hour>,
    pub place: String,
    #[serde(default)]
    pub position: Option<Position>,
    #[serde(default)]
    pub auto: bool,
    pub temp: f32,
    pub humidity: Option<u32>,
    pub feels: Option<f32>,
    pub wind: Option<f32>,
    pub day: bool,
    pub code: u8,
    pub high: Option<f32>,
    pub low: Option<f32>,
    pub at: i64,
    pub days: Vec<Day>,
    #[serde(default)]
    pub sun_times: Option<SunTimes>,
    #[serde(default)]
    pub sunrise: Option<String>,
    #[serde(default)]
    pub sunset: Option<String>,
    #[serde(default)]
    pub condition: Option<String>,
    #[serde(default)]
    pub attributions: Vec<String>,
}
impl Snapshot {
    pub fn description(&self) -> &str {
        if !crate::locale::is_english() {
            if let Some(text) = &self.condition {
                return text;
            }
        }
        describe(self.code)
    }
}

pub fn clock(seconds: i64) -> String {
    chrono::Local
        .timestamp_opt(seconds, 0)
        .single()
        .map_or_else(|| "--:--".into(), |t| t.format("%H:%M").to_string())
}

fn solar(timezone: &Value, daily: &Value) -> Option<SunTimes> {
    let zone = timezone.as_str()?.parse::<Tz>().ok()?;
    let parse_local = |key: &str| {
        let v = daily[key][0].as_str()?;
        let local = NaiveDateTime::parse_from_str(v, "%Y-%m-%dT%H:%M").ok()?;
        zone.from_local_datetime(&local)
            .earliest()
            .map(|t| t.timestamp())
    };
    let date = NaiveDate::parse_from_str(daily["time"][0].as_str()?, "%Y-%m-%d").ok()?;
    SunTimes::midnight_span(zone, date, parse_local("sunrise")?, parse_local("sunset")?)
}
fn degree(v: &Value) -> Option<f32> {
    let n = v.as_f64()? as f32;
    n.is_finite().then_some(n)
}
fn day_label(index: usize, date: &str) -> String {
    match index {
        0 => "今天".into(),
        1 => "明天".into(),
        _ => NaiveDate::parse_from_str(date, "%Y-%m-%d")
            .map(|d| WEEK[d.weekday().num_days_from_monday() as usize].into())
            .unwrap_or_else(|_| date.get(5..).unwrap_or_default().into()),
    }
}
// API times are local to the chosen city, also when the computer is in another zone.
fn hourly(payload: &Value) -> Vec<Hour> {
    let rows = &payload["hourly"];
    let (Some(times),Some(zone))=(rows["time"].as_array(),payload["timezone"].as_str().and_then(|s|s.parse::<Tz>().ok())) else { return Vec::new(); };
    let mut last = i64::MIN;
    times.iter().enumerate().filter_map(|(i,t)| {
        let local=NaiveDateTime::parse_from_str(t.as_str()?, "%Y-%m-%dT%H:%M").ok()?;
        let candidates=zone.from_local_datetime(&local);
        let at=candidates.earliest().filter(|t|t.timestamp()>last).or_else(||candidates.latest().filter(|t|t.timestamp()>last))?.timestamp();
        last=at;
        Some(Hour { at, clock:local.format("%H:%M").to_string(), temp:degree(&rows["temperature_2m"][i])?,
            code: rows["weather_code"][i].as_u64()?.try_into().ok()?, day:rows["is_day"][i].as_u64()?==1 })
    }).take(24).collect()
}

pub fn parse(place: &str, payload: &Value) -> Result<Snapshot, String> {
    let current = &payload["current"];
    let daily = &payload["daily"];
    let temp = degree(&current["temperature_2m"]).ok_or("天气数据缺少温度")?;
    let dates = daily["time"]
        .as_array()
        .filter(|items| !items.is_empty())
        .ok_or("天气数据不完整")?;
    let days: Vec<Day> = dates
        .iter()
        .take(super::FORECAST_DAYS)
        .enumerate()
        .map(|(i, d)| {
            let date = d.as_str().unwrap_or_default();
            let code = daily["weather_code"][i]
                .as_u64()
                .and_then(|v| v.try_into().ok())
                .unwrap_or(2);
            Day {
                date: date.into(),
                label: day_label(i, date),
                code,
                rain: daily["precipitation_probability_max"][i]
                    .as_u64()
                    .unwrap_or(0)
                    .min(100) as u32,
                high: degree(&daily["temperature_2m_max"][i]).unwrap_or_default(),
                low: degree(&daily["temperature_2m_min"][i]).unwrap_or_default(),
            }
        })
        .collect();
    let short = |name: &str| daily[name][0].as_str()?.get(11..16).map(str::to_owned);
    Ok(Snapshot {
        place: place.into(),
        temp,
        feels: degree(&current["apparent_temperature"]),
        wind: degree(&current["wind_speed_10m"]),
        humidity: current["relative_humidity_2m"]
            .as_u64()
            .and_then(|n| n.try_into().ok()),
        code: current["weather_code"]
            .as_u64()
            .and_then(|n| n.try_into().ok())
            .unwrap_or(2),
        day: current["is_day"].as_u64().unwrap_or(1) != 0,
        hours: hourly(payload),
        high: degree(&daily["temperature_2m_max"][0]),
        low: degree(&daily["temperature_2m_min"][0]),
        days,
        sunrise: short("sunrise"),
        sunset: short("sunset"),
        sun_times: solar(&payload["timezone"], daily),
        at: chrono::Utc::now().timestamp(),
        ..Default::default()
    })
}
