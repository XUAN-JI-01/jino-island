//! Fetch readable MIME sections with BODY.PEEK. A malformed or truncated
//! response invalidates the connection; only a tagged NO/BAD permits retry.
use super::{Account, Item, Parsed};
use imap_proto::{BodyStructure, MessageSection, SectionPath};
use std::io::{Read, Write};

fn response<T>(r: imap::Result<T>) -> Result<Option<T>, ()> {
    match r {
        Ok(value) => Ok(Some(value)),
        Err(imap::Error::Bad(_) | imap::Error::No(_)) => Ok(None),
        Err(_) => Err(()),
    }
}
fn sections(root: &BodyStructure<'_>) -> Vec<Vec<u32>> {
    let mut leaves = Vec::new();
    let mut pending = vec![(root, Vec::<u32>::new())];
    while let Some((node, path)) = pending.pop() {
        match node {
            BodyStructure::Multipart { bodies, .. } => {
                for (i, body) in bodies.iter().enumerate().rev() {
                    let mut child = path.clone();
                    child.push(i as u32 + 1);
                    pending.push((body, child));
                }
            }
            BodyStructure::Basic { common, .. } | BodyStructure::Text { common, .. } => {
                let media = &common.ty;
                let subtype = media.subtype.to_ascii_lowercase();
                let text = media.ty.eq_ignore_ascii_case("text")
                    && matches!(subtype.as_str(), "html" | "calendar" | "plain");
                let invite = media.ty.eq_ignore_ascii_case("application") && subtype == "ics";
                if text || invite {
                    leaves.push(if path.is_empty() { vec![1] } else { path })
                }
            }
            BodyStructure::Message { .. } => {}
        }
    }
    leaves
}
fn parse_parts(header: &[u8], body: &[u8]) -> Parsed {
    let mut mime = Vec::with_capacity(header.len() + body.len() + 4);
    mime.extend_from_slice(header);
    if !mime.ends_with(b"\r\n\r\n") && !mime.ends_with(b"\n\n") {
        if !mime.ends_with(b"\n") {
            mime.extend_from_slice(b"\r\n")
        }
        mime.extend_from_slice(b"\r\n");
    }
    mime.extend_from_slice(body);
    super::parse_message(&mime)
}
fn result(account: &Account, uid: u32, row: &imap::types::Fetch, msg: Parsed) -> Item {
    let date = row.internal_date();
    let code = super::code_of(&msg);
    let summary = super::body_of(&msg).into();
    let links = super::links_of(&msg);
    let meeting = super::meeting_of(&msg.calendar);
    Item {
        uid,
        account: account.email.clone(),
        from: if msg.from.is_empty() {
            account.email.clone()
        } else {
            msg.from
        },
        subject: if msg.subject.is_empty() {
            "（无主题）".into()
        } else {
            msg.subject
        },
        received_unix: date.map(|d| d.timestamp()),
        time: date
            .map(|d| {
                d.with_timezone(&chrono::Local)
                    .format("%m-%d %H:%M")
                    .to_string()
            })
            .unwrap_or_default(),
        html: msg.html.into(),
        summary,
        links,
        code,
        meeting,
    }
}
fn complete<S: Read + Write>(
    session: &mut imap::Session<S>,
    uid: u32,
    account: &Account,
) -> Result<Option<Item>, ()> {
    let Some(rows) = response(session.uid_fetch(
        uid.to_string(),
        "(UID INTERNALDATE BODY.PEEK[HEADER] BODY.PEEK[TEXT])",
    ))?
    else {
        return Ok(None);
    };
    Ok(rows.iter().find(|r| r.uid == Some(uid)).and_then(|r| {
        let msg = parse_parts(r.header()?, r.text().unwrap_or_default());
        Some(result(account, uid, r, msg))
    }))
}
pub(crate) fn item<S: Read + Write>(
    session: &mut imap::Session<S>,
    uid: u32,
    account: &Account,
) -> Result<Option<Item>, ()> {
    let query = uid.to_string();
    let overview =
        response(session.uid_fetch(&query, "(UID INTERNALDATE BODYSTRUCTURE BODY.PEEK[HEADER])"))?;
    let Some(rows) = overview else {
        return complete(session, uid, account);
    };
    let Some(row) = rows.iter().find(|r| r.uid == Some(uid)) else {
        return Ok(None);
    };
    let (Some(tree), Some(header)) = (row.bodystructure(), row.header()) else {
        return complete(session, uid, account);
    };
    let mut msg = super::parse_message(header);
    for path in sections(tree) {
        let number = path
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(".");
        let fields = format!("(UID BODY.PEEK[{number}.MIME] BODY.PEEK[{number}])");
        let Some(parts) = response(session.uid_fetch(&query, fields))? else {
            return complete(session, uid, account);
        };
        let Some(section) = parts.iter().find(|r| r.uid == Some(uid)).and_then(|r| {
            let header = r.section(&SectionPath::Part(path.clone(), Some(MessageSection::Mime)))?;
            let content = r.section(&SectionPath::Part(path, None))?;
            Some(parse_parts(header, content))
        }) else {
            return complete(session, uid, account);
        };
        msg.calendar += &section.calendar;
        msg.text += &section.text;
        msg.html += &section.html;
        msg.emphasized.extend(section.emphasized);
    }
    if !msg.text.trim().is_empty() {
        msg.emphasized.clear()
    }
    Ok(Some(result(account, uid, row, msg)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn section_assembler_accepts_complete_and_partial_header_terminators() {
        for header in [
            &b"Subject: fixture"[..],
            b"Subject: fixture\r\n",
            b"Subject: fixture\r\n\r\n",
        ] {
            let m = parse_parts(header, b"body");
            assert_eq!(m.subject, "fixture");
            assert_eq!(m.text.trim(), "body");
        }
    }
}
