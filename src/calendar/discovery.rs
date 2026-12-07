use super::{http::DavClient, path_of, Failure, ReadReport};
use std::collections::{HashSet, VecDeque};

pub(super) const PROPERTIES: &str = concat!(
    r#"<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop>"#,
    "<d:current-user-principal/><c:calendar-home-set/><d:displayname/>",
    "<c:supported-calendar-component-set/><d:resourcetype/></d:prop></d:propfind>"
);
type Calendars = (Vec<String>, ReadReport);
fn unavailable_at_entry(start: &str, error: &Failure) -> bool {
    if error.request_url.as_deref() != Some(start) {
        return false;
    }
    let path = path_of(start);
    match error.status {
        Some(404 | 405) => path == "/" || path == "/.well-known/caldav",
        Some(400 | 403) => path == "/",
        _ => false,
    }
}
fn walk(
    client: &mut DavClient<'_>,
    start: &str,
    depth: &'static str,
) -> Result<Option<Calendars>, Failure> {
    const LIMIT: usize = 8;
    let mut destinations = Vec::new();
    let mut visited = HashSet::new();
    let mut pending = VecDeque::from([(start.to_owned(), depth)]);
    let mut summary = ReadReport::default();
    let mut previous = None;
    let mut requests = 0;
    while let Some((target, depth)) = pending.pop_front() {
        if !visited.insert(target.clone()) {
            continue;
        }
        if requests == LIMIT {
            summary.limited = true;
            break;
        }
        requests += 1;
        let (tree, origin) = match client.query("PROPFIND", &target, depth, PROPERTIES, false) {
            Ok(found) => found,
            Err(err) => {
                if requests == 1 && unavailable_at_entry(start, &err) {
                    return Ok(None);
                }
                summary.failure(&err);
                previous.get_or_insert(err);
                continue;
            }
        };
        visited.insert(origin.clone());
        for calendar in tree.collections(&origin, true) {
            if destinations.contains(&calendar) {
                continue;
            }
            if destinations.len() >= 12 {
                summary.limited = true;
                break;
            }
            destinations.push(calendar);
        }
        let homes = tree.related("calendar-home-set", &origin);
        let (links, depth) = if homes.is_empty() {
            (tree.related("current-user-principal", &origin), "0")
        } else {
            (homes, "1")
        };
        for link in links {
            if visited.contains(&link) || pending.iter().any(|(address, _)| address == &link) {
                continue;
            }
            if pending.len() >= LIMIT {
                summary.limited = true;
                break;
            }
            pending.push_back((link, depth));
        }
        if destinations.len() >= 12 && !pending.is_empty() {
            summary.limited = true;
            break;
        }
    }
    summary.calendars = destinations.len();
    if !destinations.is_empty() {
        return Ok(Some((destinations, summary)));
    }
    if summary.limited && previous.is_none() {
        previous = Some(Failure::text(crate::tr!(
            "日历服务发现次数过多，请重新连接",
            "Calendar discovery exceeded its request limit."
        )));
    }
    match previous {
        Some(err) => Err(err.with_report(summary)),
        None => Ok(None),
    }
}
pub(super) fn discover_calendars(client: &mut DavClient<'_>) -> Result<Calendars, Failure> {
    let entry = client.base.clone();
    let explicit_dir = entry.query().is_none() && !entry.path().ends_with('/');
    let root = entry.query().is_none() && entry.path() == "/";
    let mut first_error = None;
    match walk(client, entry.as_str(), "1") {
        Ok(Some(found)) => return Ok(found),
        Ok(None) => {}
        Err(e) => {
            let auth_route = root
                && matches!(
                    e.kind,
                    "auth_invalid" | "auth_unsupported" | "auth_digest_rejected"
                );
            let directory_route =
                explicit_dir && matches!(e.status, Some(400 | 401 | 403 | 404 | 405));
            if e.request_url.as_deref() != Some(entry.as_str()) || !(auth_route || directory_route)
            {
                return Err(e);
            }
            first_error = Some(e);
        }
    }
    let mut additional = Vec::with_capacity(2);
    if explicit_dir {
        let mut folder = entry.clone();
        folder
            .path_segments_mut()
            .map_err(|_| super::http::bad_url())?
            .push("");
        additional.push((folder, "1"));
    }
    if root {
        additional.push((
            entry
                .join(".well-known/caldav")
                .map_err(|_| super::http::bad_url())?,
            "0",
        ));
        if first_error.is_none() {
            additional.push((
                entry
                    .join("calendars/")
                    .map_err(|_| super::http::bad_url())?,
                "1",
            ));
        }
    }
    for (uri, depth) in additional {
        if let Some(found) = walk(client, uri.as_str(), depth)? {
            return Ok(found);
        }
    }
    Err(first_error.unwrap_or_else(|| {
        Failure::text(crate::tr!(
            "没有找到日历，请检查客户端的日历同步设置",
            "No calendar found. Check this account's calendar sync settings."
        ))
    }))
}
