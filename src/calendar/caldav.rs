use super::{
    dav_xml::Reply,
    discovery::{discover_calendars, PROPERTIES},
    http::{bad_url, untrusted, DavClient},
    occurrences::from_records,
    Config, Failure, Fetched, Provider,
};
use chrono::{DateTime, Utc};
use std::collections::HashSet;
use url::{Position, Url};

fn expansion(from: &str, until: &str) -> String {
    format!(
        r#"<d:prop><d:getetag/><c:calendar-data><c:expand start="{from}" end="{until}"/></c:calendar-data></d:prop>"#
    )
}
pub(super) fn report_body(_: Provider, from: &str, until: &str) -> String {
    let props = expansion(from, until);
    format!(
        concat!(
            r#"<c:calendar-query xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:d="DAV:">{props}"#,
            r#"<c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"><c:time-range start="{from}" end="{until}"/>"#,
            "</c:comp-filter></c:comp-filter></c:filter></c:calendar-query>"
        ),
        props = props,
        from = from,
        until = until
    )
}
fn resource_paths(reply: &Reply, origin: &str) -> Result<String, Failure> {
    let collection = Url::parse(origin).map_err(|_| bad_url())?;
    let mut out = String::new();
    let mut seen = HashSet::new();
    for object in &reply.resources {
        let target = collection.join(&object.href).map_err(|_| bad_url())?;
        if target.origin() != collection.origin()
            || target.password().is_some()
            || !target.username().is_empty()
        {
            return Err(untrusted());
        }
        if object.calendar
            || target.path().trim_end_matches('/') == collection.path().trim_end_matches('/')
        {
            continue;
        }
        let path = &target[Position::BeforePath..Position::AfterQuery];
        if !seen.insert(path.to_string()) {
            continue;
        }
        out.push_str("<d:href>");
        for c in path.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                _ => out.push(c),
            }
        }
        out.push_str("</d:href>");
    }
    Ok(out)
}
#[cfg(test)]
pub(super) fn report_resource_refs(xml: &str, href: &str) -> Result<String, Failure> {
    resource_paths(&Reply::read(xml), href)
}
fn has_events(r: &Reply) -> bool {
    r.data.iter().any(|s| !s.trim().is_empty())
}
fn permission(reply: &Reply, provider: Provider) -> Result<(), Failure> {
    match reply.error {
        Some(code @ (401 | 403)) => Err(Failure::dav_resource(provider, code)),
        _ => Ok(()),
    }
}
pub(super) fn fetch_collection(
    client: &mut DavClient<'_>,
    href: &str,
    from: DateTime<Utc>,
    until: DateTime<Utc>,
) -> Result<Fetched, Failure> {
    let platform = client.cfg.provider;
    let bounds = (
        from.format("%Y%m%dT%H%M%SZ").to_string(),
        until.format("%Y%m%dT%H%M%SZ").to_string(),
    );
    let request = report_body(platform, &bounds.0, &bounds.1);
    let (mut reply, mut origin) = client.query("REPORT", href, "1", &request, true)?;
    if !has_events(&reply) && (!reply.resources.is_empty() || reply.error.is_some()) {
        permission(&reply, platform)?;
        let mut paths = resource_paths(&reply, &origin)?;
        if paths.is_empty() {
            let (list, location) = client.query("PROPFIND", &origin, "1", PROPERTIES, true)?;
            permission(&list, platform)?;
            paths = resource_paths(&list, &location)?;
            origin = location;
        }
        if !paths.is_empty() {
            let props = expansion(&bounds.0, &bounds.1);
            let request = format!(
                r#"<c:calendar-multiget xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:d="DAV:">{props}{paths}</c:calendar-multiget>"#
            );
            reply = client.query("REPORT", &origin, "1", &request, true)?.0;
            if reply.error.is_none() && !has_events(&reply) {
                return Err(Failure::text(crate::tr!(
                    "服务器未返回日程内容，请检查日历读取权限",
                    "The server returned no event data. Check sharing permissions."
                )));
            }
        }
    }
    let failure = reply
        .error
        .map(|code| Failure::dav_resource(platform, code));
    if !has_events(&reply) {
        if let Some(err) = failure {
            return Err(err);
        }
    }
    let mut parsed = from_records(reply.data, from, until);
    if let Some(error) = failure {
        parsed.report.failure(&error);
    }
    Ok(Fetched {
        href: href.to_owned(),
        events: parsed.events,
        report: parsed.report,
    })
}
pub(super) fn fetch_range(
    cfg: &Config,
    password: &str,
    from: DateTime<Utc>,
    until: DateTime<Utc>,
) -> Result<Fetched, Failure> {
    if cfg.provider.exchange() {
        return super::exchange::fetch(cfg, password, from, until);
    }
    let http = super::agent()?;
    let mut client = DavClient::new(&http, cfg, password)?;
    let (locations, mut report) = discover_calendars(&mut client)
        .map_err(|e| e.at_stage(crate::tr!("查找日历", "Finding calendars")))?;
    let href = locations
        .first()
        .cloned()
        .ok_or_else(|| Failure::text(crate::tr!("没有可读取的日历", "No readable calendars.")))?;
    let mut events = Vec::new();
    let mut seen = HashSet::new();
    let mut first_failure = None;
    let mut success = false;
    for location in locations {
        match fetch_collection(&mut client, &location, from, until) {
            Ok(page) => {
                success = true;
                report.merge(page.report);
                events.extend(
                    page.events
                        .into_iter()
                        .filter(|m| seen.insert(super::dedupe_key(m))),
                );
            }
            Err(error) => {
                let error = error.at_stage(crate::tr!("读取日程", "Reading events"));
                report.failure(&error);
                first_failure.get_or_insert(error);
            }
        }
    }
    if !success {
        return Err(first_failure
            .unwrap_or_else(|| Failure::text(crate::tr!("没有找到日历", "No calendar found.")))
            .with_report(report));
    }
    events.sort_by_key(|e| e.start);
    Ok(Fetched {
        href,
        events,
        report,
    })
}
