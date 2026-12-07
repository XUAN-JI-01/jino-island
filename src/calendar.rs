//! Read-only scheduling. Accounts, calendar discovery, event recurrence and background
//! work have separate lifetimes; credentials are retrieved only for a requested sync.
mod accounts;
mod caldav;
mod dav_xml;
mod digest;
mod discovery;
mod errors;
mod exchange;
mod http;
mod occurrences;
mod report;
mod scheduler;
pub mod secrets;

pub(crate) use accounts::load_profiles;
pub use accounts::{
    decode_config, encode_config, forget_config, load_config, load_configs, normalize_server,
    parse_paste, save_config, save_connection, select_provider, selected_provider, Config,
    Provider,
};
use chrono::{Datelike, Days, NaiveDate, Utc};
pub use errors::{human_error, Failure};
use http::agent;
pub use http::basic_auth;
pub use occurrences::{dedupe_key, events_from_ics, events_from_report, inspect_ics};
pub use report::{Fetched, ParsedEvents, ReadReport};
pub use scheduler::{now_label, Cmd, Event, Service};

pub const SERVICE: &str = "JinoIsland.Calendar";
const SYNC_SECS: u64 = 5 * 60;

pub fn month_start(day: NaiveDate) -> NaiveDate {
    day.checked_sub_days(Days::new(u64::from(day.day0())))
        .unwrap_or(day)
}
pub fn month_grid(day: NaiveDate) -> [NaiveDate; 42] {
    let first = month_start(day);
    let offset = i64::from(first.weekday().num_days_from_monday());
    std::array::from_fn(|i| {
        first
            .checked_add_signed(chrono::Duration::days(i as i64 - offset))
            .unwrap_or(if (i as i64) < offset {
                NaiveDate::MIN
            } else {
                NaiveDate::MAX
            })
    })
}
pub fn fetch(cfg: &Config, secret: &str) -> Result<Fetched, Failure> {
    let now = Utc::now();
    let span = chrono::Duration::hours(24);
    let result = caldav::fetch_range(cfg, secret, now - chrono::Duration::minutes(1), now + span);
    report::record_fetch(cfg.provider, "upcoming", &result);
    result
}
pub fn fetch_month(cfg: &Config, secret: &str, month: NaiveDate) -> Result<Fetched, Failure> {
    fn start_local(day: NaiveDate) -> Option<chrono::DateTime<Utc>> {
        // A time-zone change can skip local midnight. Select the first existing minute of that day.
        let midnight = day.and_hms_opt(0, 0, 0)?;
        (0..1440).find_map(|minute| {
            midnight
                .checked_add_signed(chrono::Duration::minutes(minute))?
                .and_local_timezone(chrono::Local)
                .earliest()
                .map(|t| t.to_utc())
        })
    }
    let first = month_start(month);
    let window = start_local(first).zip(
        first
            .checked_add_months(chrono::Months::new(1))
            .and_then(start_local),
    );
    let result = window
        .ok_or_else(|| {
            Failure::text(crate::tr!(
                "日历月份超出范围",
                "Calendar month out of range."
            ))
        })
        .and_then(|(from, to)| caldav::fetch_range(cfg, secret, from, to))
        .and_then(|page| {
            if page.has_parse_errors_without_events() {
                return Err(Failure::text(page.report.warning()).with_report(page.report));
            }
            Ok(page)
        });
    report::record_fetch(cfg.provider, "month", &result);
    result
}
pub fn ensure_slash(value: &str) -> String {
    let mut out = String::from(value);
    if !out.ends_with('/') {
        out.push('/');
    }
    out
}
pub fn join_url(base: &str, path: &str) -> String {
    let address = url::Url::parse(&ensure_slash(base)).ok();
    address
        .and_then(|origin| origin.join(path.trim()).ok())
        .map(String::from)
        .unwrap_or_default()
}
pub fn path_of(address: &str) -> &str {
    let Some((_, authority)) = address.split_once("://") else {
        return address;
    };
    authority.find('/').map_or("/", |first| &authority[first..])
}
fn looks_like_uuid(value: &str) -> bool {
    let mut fields = value.split('-');
    [8, 4, 4, 4, 12].into_iter().all(|width| {
        fields
            .next()
            .is_some_and(|s| s.len() == width && s.bytes().all(|b| b.is_ascii_hexdigit()))
    }) && fields.next().is_none()
}

#[cfg(test)]
pub(crate) mod compatibility_tests;
#[cfg(test)]
mod digest_tests;
#[cfg(test)]
mod icloud_and_ics_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod transport_tests;
#[cfg(test)]
use std::{
    sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};
#[cfg(test)]
use {
    caldav::{fetch_collection, fetch_range, report_body, report_resource_refs},
    dav_xml::{
        calendar_collections, calendar_data, calendar_home, event_calendars, pick_calendar,
        property_hrefs, responses, unescape_xml,
    },
    discovery::discover_calendars,
    http::{same_service, DavClient},
    occurrences::{events_in_range, parse_events_in_range},
    scheduler::run_with,
};
#[cfg(test)]
fn discover(http: &ureq::Agent, config: &Config, secret: &str) -> Result<String, Failure> {
    let mut dav = DavClient::new(http, config, secret)?;
    let (paths, _) = discover_calendars(&mut dav)?;
    paths
        .into_iter()
        .next()
        .ok_or_else(|| Failure::text("没有找到日历"))
}
