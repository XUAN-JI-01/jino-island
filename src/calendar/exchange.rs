//! Read-only ActiveSync calendar client. The wire codec and recurrence conversion
//! each have a separate memory and validation boundary.
use super::{Config, Failure, Fetched, Provider};
use chrono::{DateTime, Utc};
use std::collections::{BTreeMap, HashMap, HashSet};
mod codec;
mod event;
mod transport;
use codec::{decode, encode, node, Node};
#[cfg(test)]
use event::date;
use event::event_ics;
#[cfg(test)]
use transport::command;
use transport::{check_status, endpoint, Session};
const AIR: u8 = 0;
const CAL: u8 = 4;
const FOLDER: u8 = 7;
const PROVISION: u8 = 14;
fn invalid() -> Failure {
    Failure::text("日历服务器返回的数据不完整，请稍后重试")
}
fn sync_request(id: &str, key: &str) -> Node {
    let value = |tag, content| node(AIR, tag, content, vec![]);
    let container = |tag, kids| node(AIR, tag, "", kids);
    let mut collection = vec![value(11, key), value(18, id)];
    if key != "0" {
        collection.push(value(19, "1"));
        collection.push(value(21, "100"));
        collection.push(container(23, vec![value(24, "0")]));
    }
    container(5, vec![container(28, vec![container(15, collection)])])
}
fn calendar_folders(changes: &Node) -> Vec<&str> {
    let mut index = HashMap::new();
    let mut order = Vec::new();
    for n in changes
        .children
        .iter()
        .filter(|n| (n.page, n.tag) == (FOLDER, 15))
    {
        let id = n.text(FOLDER, 8);
        if id.is_empty() {
            continue;
        }
        if index
            .insert(id, (n.text(FOLDER, 9), n.text(FOLDER, 10)))
            .is_none()
        {
            order.push(id);
        }
    }
    order.retain(|id| {
        let mut current = *id;
        for _ in 0..=16 {
            let Some(&(parent, kind)) = index.get(current) else {
                break;
            };
            match kind {
                "8" | "13" => return true,
                "1" | "18" => current = parent,
                _ => break,
            }
        }
        false
    });
    order
}
fn read_folder(
    session: &mut Session,
    id: &str,
    label: &str,
) -> Result<BTreeMap<String, Node>, Failure> {
    let mut snapshot = BTreeMap::new();
    let mut cursor = String::from("0");
    for _ in 0..100 {
        let mut page = session.query("Sync", &sync_request(id, &cursor))?;
        if page.child(AIR, 14).is_some() {
            check_status(&page, AIR, 14, label)?;
        }
        let mut dataset = page
            .take(AIR, 28)
            .and_then(|mut group| group.take(AIR, 15))
            .ok_or_else(invalid)?;
        check_status(&dataset, AIR, 14, label)?;
        let token = dataset.required(AIR, 11)?.to_owned();
        let more = dataset.child(AIR, 20).is_some();
        if token == "0" || (more && token == cursor) {
            return Err(invalid());
        }
        if let Some(commands) = dataset.take(AIR, 22) {
            for mut update in commands.children.into_iter().filter(|n| n.page == AIR) {
                let server_id = update.required(AIR, 13)?.to_owned();
                match update.tag {
                    7 | 8 => {
                        let mut event = update.take(AIR, 29).ok_or_else(invalid)?;
                        event.children.retain(|n| {
                            n.page == CAL
                                && matches!(n.tag, 5 | 6 | 18 | 20 | 24 | 27 | 38 | 39 | 40)
                        });
                        if !snapshot.contains_key(&server_id) && snapshot.len() >= 10_000 {
                            return Err(Failure::text(format!(
                                "{label}日程数量过多，无法完整同步"
                            )));
                        }
                        snapshot.insert(server_id, event);
                    }
                    9 | 33 => {
                        snapshot.remove(&server_id);
                    }
                    _ => return Err(invalid()),
                }
            }
        }
        if !more && cursor != "0" {
            return Ok(snapshot);
        }
        cursor = token;
    }
    Err(Failure::text(format!("{label}日程数量过多，无法完整同步")))
}
pub(super) fn fetch(
    cfg: &Config,
    password: &str,
    lo: DateTime<Utc>,
    hi: DateTime<Utc>,
) -> Result<Fetched, Failure> {
    let label = cfg.provider.label();
    let location = endpoint(cfg)?;
    let mut session = Session::new(cfg, password)?;
    let request = node(FOLDER, 22, "", vec![node(FOLDER, 18, "0", vec![])]);
    let listing = session.query("FolderSync", &request)?;
    check_status(&listing, FOLDER, 12, label)?;
    let ids = calendar_folders(listing.child(FOLDER, 14).ok_or_else(invalid)?);
    if ids.is_empty() {
        return Err(Failure::text(if cfg.provider == Provider::WeCom {
            "企业微信未返回可同步的日历，请确认已开启日程同步".into()
        } else {
            format!("{label}账号下没有可同步的日历")
        }));
    }
    let mut report = super::ReadReport::default();
    report.calendars = ids.len();
    let mut events = Vec::new();
    let mut first = None;
    for id in ids {
        match read_folder(&mut session, id, label) {
            Err(error) => {
                report.failed += 1;
                report.status = report.status.or(error.status);
                report.problem(error.message.clone());
                first.get_or_insert(error);
            }
            Ok(items) => {
                let mut document = String::new();
                for (key, value) in items {
                    let fallback = format!("{}:{id}:{key}", cfg.provider.key());
                    match event_ics(&value, &fallback) {
                        Ok(text) => document.push_str(&text),
                        Err(_) => {
                            report.received += 1;
                            report.invalid += 1;
                            report.problem("部分 Exchange 日程格式暂无法解析");
                        }
                    }
                }
                if !document.is_empty() {
                    match super::inspect_ics(&document, lo, hi) {
                        Ok(parsed) => {
                            report.merge(parsed.report);
                            events.extend(parsed.events);
                        }
                        Err(_) => {
                            report.invalid += 1;
                            report.problem("部分 Exchange 日程格式暂无法解析");
                        }
                    }
                }
            }
        }
    }
    if report.failed == report.calendars {
        return Err(first.unwrap_or_else(invalid).with_report(report));
    }
    let mut unique = HashSet::new();
    events.sort_by_key(|e| e.start);
    events.retain(|event| unique.insert(super::dedupe_key(event)));
    Ok(Fetched {
        href: location.into(),
        events,
        report,
    })
}
#[cfg(test)]
mod tests;
