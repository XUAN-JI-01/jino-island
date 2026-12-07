//! Decode provider units and local civil dates at the edge of the model.
use super::{Error, Location};
use crate::weather::{Day, Snapshot, SunTimes};
use chrono::{Datelike, TimeZone, Timelike};
use chrono_tz::Tz;
use serde_json::Value;
pub(super) fn timestamp(value: &Value) -> Option<i64> {
    let iso = value.as_str()?;
    let stamp = chrono::DateTime::parse_from_rfc3339(iso)
        .or_else(|_| chrono::DateTime::parse_from_str(iso, "%Y-%m-%dT%H:%M%#z"))
        .ok()?;
    Some(stamp.timestamp())
}
fn quantity(v: &Value) -> Option<(f64, &str)> {
    let amount = v.get("value")?.as_f64()?;
    Some((amount, v.get("unit")?.as_str()?))
}
fn temperature(v: &Value) -> Option<f32> {
    let (v, u) = quantity(v)?;
    let c = match u {
        "°C" => v,
        "°F" => (v - 32.) * 5. / 9.,
        "K" => v - 273.15,
        _ => return None,
    } as f32;
    c.is_finite().then_some(c)
}
fn fraction(v: &Value) -> Option<f64> {
    v.as_f64().filter(|v| (0.0..=1.0).contains(v))
}
fn wind(v: &Value) -> Option<f32> {
    let (v, u) = quantity(v)?;
    let rate = match u {
        "km/h" => v,
        "m/s" => 3.6 * v,
        _ => return None,
    } as f32;
    (rate.is_finite() && rate >= 0.).then_some(rate)
}
fn wmo(v: &Value) -> u8 {
    let raw = v
        .as_str()
        .and_then(|s| s.parse::<u16>().ok())
        .or_else(|| v.as_u64().and_then(|c| u16::try_from(c).ok()));
    match raw.unwrap_or(999) {
        100 | 150 => 0,
        101..=103 | 151..=153 => 2,
        300 => 80,
        301 => 81,
        302 => 95,
        303 => 97,
        304 => 99,
        305 | 314 | 399 => 61,
        306 | 315 => 63,
        307 | 308 | 310..=312 | 316..=318 => 65,
        309 => 51,
        313 => 66,
        400 | 408 | 499 => 71,
        401 | 409 => 73,
        402 | 403 | 410 => 75,
        404..=406 => 77,
        407 => 85,
        500..=515 => 45,
        _ => 3,
    }
}
pub(super) fn attributions(raw: &Value) -> Vec<String> {
    raw["metadata"]["attributions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}
pub(super) fn parse_current(
    raw: &Value,
    place: &Location,
    received: i64,
) -> Result<Snapshot, Error> {
    let tz = place.timezone.parse::<Tz>().map_err(|_| Error::Response)?;
    let observed = timestamp(&raw["validTime"]).ok_or(Error::Response)?;
    let at = tz
        .timestamp_opt(observed, 0)
        .single()
        .ok_or(Error::Response)?;
    let condition = &raw["condition"];
    Ok(Snapshot {
        temp: temperature(&raw["temperature"]).ok_or(Error::Response)?,
        feels: temperature(&raw["feelsLike"]),
        place: place.position.label.clone(),
        position: Some(place.position.clone()),
        at: received.min(observed),
        humidity: fraction(&raw["humidity"]).map(|f| (100. * f).round() as u32),
        wind: wind(&raw["wind"]["speed"]),
        code: wmo(&condition["code"]),
        condition: condition["text"].as_str().map(str::to_owned),
        day: (6..18).contains(&at.hour()),
        attributions: attributions(raw),
        ..Snapshot::default()
    })
}
pub(super) fn parse_daily(
    raw: &Value,
    place: &Location,
) -> Result<(Vec<Day>, Option<SunTimes>), Error> {
    let tz = place.timezone.parse::<Tz>().map_err(|_| Error::Response)?;
    let today = chrono::Utc::now().with_timezone(&tz).date_naive();
    let list = raw["days"].as_array().ok_or(Error::Response)?;
    let mut days = Vec::with_capacity(list.len().min(crate::weather::FORECAST_DAYS));
    let mut sun = None;
    for row in list {
        let start = timestamp(&row["forecastStartTime"]).ok_or(Error::Response)?;
        let rise = timestamp(&row["astro"]["sunrise"]);
        let set = timestamp(&row["astro"]["sunset"]);
        let date = tz
            .timestamp_opt(rise.unwrap_or(start), 0)
            .single()
            .ok_or(Error::Response)?
            .date_naive();
        if date < today {
            continue;
        }
        if date == today {
            sun = rise
                .zip(set)
                .and_then(|(a, b)| SunTimes::midnight_span(tz, date, a, b));
        }
        let highest = [&row["daytime"], &row["nighttime"]]
            .into_iter()
            .filter_map(|part| fraction(&part["precipitation"]["probability"]))
            .fold(0., f64::max);
        let label = if date == today {
            "今天"
        } else {
            ["周一", "周二", "周三", "周四", "周五", "周六", "周日"]
                [date.weekday().num_days_from_monday() as usize]
        };
        days.push(Day {
            label: label.into(),
            date: date.to_string(),
            code: wmo(&row["daytime"]["condition"]["code"]),
            rain: (highest * 100.).round() as u32,
            high: temperature(&row["temperatureMax"]).ok_or(Error::Response)?,
            low: temperature(&row["temperatureMin"]).ok_or(Error::Response)?,
        });
        if days.len() == crate::weather::FORECAST_DAYS {
            break;
        }
    }
    if days.is_empty() {
        Err(Error::Response)
    } else {
        Ok((days, sun))
    }
}
