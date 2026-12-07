//! Decode the portions of a MIME message that can appear in the local reader.
use mailparse::{MailAddr, MailHeaderMap};
use std::{
    borrow::Cow,
    collections::HashSet,
    sync::{Arc, OnceLock},
};

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Link {
    pub url: String,
    pub label: String,
}
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Item {
    pub uid: u32,
    pub account: String,
    pub subject: String,
    pub from: String,
    pub received_unix: Option<i64>,
    pub time: String,
    pub summary: Arc<str>,
    pub html: Arc<str>,
    pub links: Vec<Link>,
    pub code: Option<String>,
    pub meeting: Option<super::Meeting>,
}
#[derive(Default)]
pub struct Parsed {
    pub from: String,
    pub subject: String,
    pub calendar: String,
    pub text: String,
    pub html: String,
    pub emphasized: Vec<String>,
}

fn sender(header: &str) -> String {
    if let Ok(list) = mailparse::addrparse(header) {
        for address in list.iter() {
            let single = match address {
                MailAddr::Single(one) => Some(one),
                MailAddr::Group(group) => group.addrs.first(),
            };
            if let Some(person) = single {
                return person
                    .display_name
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&person.addr)
                    .to_owned();
            }
        }
    }
    header.trim().trim_matches('"').to_owned()
}

pub fn parse_message(raw: &[u8]) -> Parsed {
    let Ok(root) = mailparse::parse_mail(raw) else {
        return Parsed {
            text: String::from_utf8_lossy(raw).into_owned(),
            ..Default::default()
        };
    };
    let header = |k: &str| root.headers.get_first_value(k).unwrap_or_default();
    let mut result = Parsed {
        from: sender(&header("From")),
        subject: header("Subject"),
        ..Default::default()
    };
    let mut parts = vec![&root];
    while let Some(part) = parts.pop() {
        if !part.subparts.is_empty() {
            parts.extend(part.subparts.iter().rev());
            continue;
        }
        let kind = &part.ctype.mimetype;
        let buffer = if kind.eq_ignore_ascii_case("text/plain") {
            &mut result.text
        } else if kind.eq_ignore_ascii_case("text/html") {
            &mut result.html
        } else if ["text/calendar", "application/ics"]
            .iter()
            .any(|value| kind.eq_ignore_ascii_case(value))
        {
            &mut result.calendar
        } else {
            continue;
        };
        if let Ok(decoded) = part.get_body() {
            buffer.push_str(&decoded);
            buffer.push('\n');
        }
    }
    if result.text.trim().is_empty() && !result.html.is_empty() {
        result.emphasized = crate::mail_format::emphasized_html(&result.html);
    }
    result
}
fn visible(parsed: &Parsed) -> Cow<'_, str> {
    if !parsed.text.trim().is_empty() || parsed.html.is_empty() {
        Cow::Borrowed(&parsed.text)
    } else {
        Cow::Owned(crate::mail_format::plain_html(&parsed.html))
    }
}
pub fn body_of(parsed: &Parsed) -> String {
    let content = visible(parsed);
    let trimmed = content.trim();
    if trimmed.contains('\r') {
        trimmed.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        trimmed.to_owned()
    }
}
pub fn summary_of(parsed: &Parsed) -> String {
    let body = visible(parsed);
    let mut words = body.split_whitespace().peekable();
    let mut result = String::new();
    let mut count = 0;
    while let Some(word) = words.next() {
        for ch in word.chars().chain(words.peek().map(|_| ' ')) {
            if count == 200 {
                result.push('…');
                return result;
            }
            result.push(ch);
            count += 1;
        }
    }
    result
}
pub fn code_of(parsed: &Parsed) -> Option<String> {
    let find = |body: &str| {
        crate::otp::extract(&parsed.subject, body, &parsed.emphasized).map(|hit| hit.text)
    };
    find(&parsed.text).or_else(|| {
        if parsed.html.is_empty() {
            None
        } else {
            find(&crate::mail_format::plain_html(&parsed.html))
        }
    })
}
pub fn web_url(raw: &str) -> Option<String> {
    let link = url::Url::parse(raw.trim()).ok()?;
    (link.has_host() && matches!(link.scheme(), "http" | "https")).then(|| link.to_string())
}
fn punctuation(raw: &str) -> &str {
    let mut result = raw.trim_end_matches(['.', ',', ';', ':', '!', '）', '】', '》']);
    for (open, close) in [('(', ')'), ('[', ']'), ('{', '}')] {
        let mut extra = result
            .bytes()
            .filter(|&c| c == close as u8)
            .count()
            .saturating_sub(result.bytes().filter(|&c| c == open as u8).count());
        while extra > 0 && result.ends_with(close) {
            result = &result[..result.len() - 1];
            extra -= 1;
        }
    }
    result
}
pub fn links_of(parsed: &Parsed) -> Vec<Link> {
    static HTTP: OnceLock<regex::Regex> = OnceLock::new();
    let locations = HTTP.get_or_init(|| {
        regex::Regex::new(r#"(?i)https?://[^\s<>"'，。；！？、]+"#).expect("HTTP URL expression")
    });
    let mut links = Vec::new();
    let mut seen = HashSet::new();
    let mut consider = |raw: &str, label: &str| {
        let Some(url) = web_url(raw) else { return };
        if seen.insert(url.clone()) {
            let text = label.trim();
            links.push(Link {
                label: if text.is_empty() {
                    url.clone()
                } else {
                    text.to_owned()
                },
                url,
            });
        }
    };
    crate::mail_format::anchor_links(&parsed.html, &mut consider);
    let mut from_text = |s: &str| {
        for hit in locations.find_iter(s) {
            let raw = punctuation(hit.as_str());
            consider(raw, raw);
        }
    };
    from_text(&parsed.text);
    if !parsed.html.is_empty() {
        from_text(&crate::mail_format::plain_html(&parsed.html));
    }
    links
}
