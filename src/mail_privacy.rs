//! OTP visibility is tracked against the first delivery time, independently of the reader.
use crate::mail::Item;
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, OnceLock, Weak},
};

#[derive(Default)]
pub(crate) struct Privacy {
    accounts: HashMap<String, HashMap<u32, Visibility>>,
    last_mask: RefCell<Option<Masked>>,
}
struct Masked {
    text: Weak<str>,
    secret: Box<str>,
    output: Arc<str>,
}
#[derive(Default)]
struct Visibility {
    secret: Box<str>,
    first: Option<Arrival>,
    reveal_until: f64,
    keep: bool,
}
struct Arrival {
    time: f64,
    age: u64,
    claimed_lifetime: Option<u64>,
    delivered: bool,
}

impl Privacy {
    fn entry(&mut self, item: &Item) -> Option<&mut Visibility> {
        let secret = item.code.as_deref()?;
        let by_uid = self
            .accounts
            .entry(item.account.to_ascii_lowercase())
            .or_default();
        let record = by_uid.entry(item.uid).or_default();
        if record.secret.as_ref() != secret {
            *record = Visibility {
                secret: secret.into(),
                ..Default::default()
            };
        }
        Some(record)
    }
    pub fn observe(&mut self, item: &Item, new: bool, now: f64, unix: i64) -> bool {
        let Some(record) = self.entry(item) else {
            return false;
        };
        let state = record.first.get_or_insert_with(|| Arrival {
            time: now,
            delivered: false,
            age: item
                .received_unix
                .filter(|&v| v > 0 && v <= unix)
                .map_or(0, |v| unix.abs_diff(v)),
            claimed_lifetime: explicit_lifetime(&item.subject, &item.summary, &record.secret),
        });
        let signal = new && !state.delivered;
        state.delivered |= new;
        signal
    }
    pub fn hidden(&self, item: &Item, now: f64, fallback: u32) -> bool {
        let Some(secret) = item.code.as_deref() else {
            return false;
        };
        let record = self
            .accounts
            .get(&item.account.to_ascii_lowercase())
            .and_then(|m| m.get(&item.uid))
            .filter(|r| r.secret.as_ref() == secret);
        let Some(r) = record else { return true };
        if r.reveal_until > now {
            return false;
        }
        let Some(first) = &r.first else { return true };
        let seconds = first
            .claimed_lifetime
            .unwrap_or(u64::MAX)
            .min(u64::from(fallback.clamp(15, 300)));
        !first.delivered || (now - first.time).max(0.) + first.age as f64 >= seconds as f64
    }
    pub fn reveal(&mut self, item: &Item, now: f64) {
        if let Some(r) = self.entry(item) {
            r.reveal_until = now + 15.
        }
    }
    pub fn masked_body(&self, item: &Item) -> Arc<str> {
        let Some(secret) = item.code.as_deref().filter(|s| !s.is_empty()) else {
            return item.summary.clone();
        };
        let mut cached = self.last_mask.borrow_mut();
        if let Some(old) = cached.as_ref().filter(|c| {
            c.secret.as_ref() == secret && c.text.ptr_eq(&Arc::downgrade(&item.summary))
        }) {
            return old.output.clone();
        }
        let output: Arc<str> = mask(&item.summary, secret).into();
        *cached = Some(Masked {
            text: Arc::downgrade(&item.summary),
            secret: secret.into(),
            output: output.clone(),
        });
        output
    }
    pub fn retain<'a>(&mut self, items: impl IntoIterator<Item = &'a Item>) {
        let mut keep_mask = false;
        for item in items {
            if let Some(r) = self
                .accounts
                .get_mut(&item.account.to_ascii_lowercase())
                .and_then(|m| m.get_mut(&item.uid))
            {
                r.keep = Some(r.secret.as_ref()) == item.code.as_deref();
            }
            if !keep_mask {
                keep_mask = self.last_mask.get_mut().as_ref().is_some_and(|c| {
                    c.text.ptr_eq(&Arc::downgrade(&item.summary))
                        && Some(c.secret.as_ref()) == item.code.as_deref()
                });
            }
        }
        self.accounts.retain(|_, uids| {
            uids.retain(|_, r| std::mem::take(&mut r.keep));
            !uids.is_empty()
        });
        if !keep_mask {
            self.last_mask.get_mut().take();
        }
    }
}
fn ascii(c: char) -> Option<u8> {
    let n = match c {
        '\u{ff01}'..='\u{ff5e}' => c as u32 - 0xfee0,
        _ => c as u32,
    };
    u8::try_from(n)
        .ok()
        .filter(u8::is_ascii_alphanumeric)
        .map(|b| b.to_ascii_uppercase())
}
fn joining(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '-' | '－' | '\u{200b}'..='\u{200d}' | '\u{feff}' | '\u{2060}'
        )
}
pub fn mask(input: &str, code: &str) -> String {
    if code.is_empty() {
        return input.into();
    }
    let digits: Vec<_> = code.chars().filter_map(ascii).collect();
    if digits.is_empty() {
        return input.replace(code, "••••••");
    }
    let mut result = String::with_capacity(input.len());
    let mut cursor = 0;
    for (start, initial) in input.char_indices() {
        if start < cursor || ascii(initial) != Some(digits[0]) {
            continue;
        }
        let mut end = start + initial.len_utf8();
        let rest = input[end..].char_indices().filter(|(_, c)| !joining(*c));
        let mut matched = 1;
        let base = end;
        for ((pos, c), &wanted) in rest.zip(&digits[1..]) {
            if ascii(c) != Some(wanted) {
                break;
            }
            matched += 1;
            end = base + pos + c.len_utf8();
        }
        if matched == digits.len() {
            result.push_str(&input[cursor..start]);
            result.push_str("••••••");
            cursor = end;
        }
    }
    result.push_str(&input[cursor..]);
    result
}
pub fn explicit_lifetime(subject: &str, body: &str, code: &str) -> Option<u64> {
    if code.is_empty() {
        return None;
    }
    static INTERVAL: OnceLock<regex::Regex> = OnceLock::new();
    let re=INTERVAL.get_or_init(||regex::Regex::new(r"(?ix)(?:有效(?:时间|期)?(?:为|是)?[\s:：]*|valid\s+for\s+|expires?\s+in\s+)(\d{1,3})\s*(秒钟?|分钟|小时|hours?|minutes?|seconds?)|(\d{1,3})\s*(秒钟?|分钟|小时)\s*(?:内有效|后失效)").unwrap());
    let mut unique = None;
    for source in [subject, body] {
        for phrase in source
            .split(['。', '!', '！', '\n', ';', '；'])
            .filter(|s| s.contains(code) && s.chars().take(241).count() <= 240)
        {
            let lower = phrase.to_ascii_lowercase();
            if !["验证码", "驗證碼", "verification code", "one-time", "otp"]
                .iter()
                .any(|s| lower.contains(s))
            {
                continue;
            }
            for mark in re.captures_iter(phrase) {
                let prefix = &phrase[..mark.get(0)?.start()];
                let Some((_, tail)) = prefix.rsplit_once(code) else {
                    continue;
                };
                let tail = tail
                    .trim_matches(|c: char| c.is_whitespace() || ",，:：.".contains(c))
                    .to_ascii_lowercase();
                if !matches!(
                    tail.as_str(),
                    "" | "的"
                        | "is"
                        | "will"
                        | "该验证码"
                        | "此验证码"
                        | "验证码"
                        | "this code is"
                        | "请于"
                        | "请在"
                ) {
                    return None;
                }
                let (n, unit) = if let (Some(n), Some(unit)) = (mark.get(1), mark.get(2)) {
                    (n, unit)
                } else {
                    (mark.get(3)?, mark.get(4)?)
                };
                let factor = match unit.as_str().chars().next()?.to_ascii_lowercase() {
                    '分' | 'm' => 60,
                    '小' | 'h' => 3600,
                    _ => 1,
                };
                let time = n.as_str().parse::<u64>().ok()? * factor;
                if !(1..=3600).contains(&time) || unique.is_some_and(|old| old != time) {
                    return None;
                }
                unique = Some(time);
            }
        }
    }
    unique
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn masks_spacing_script_and_case_without_regex_compilation() {
        assert_eq!(
            mask("ID Ｑx－Ｔ\u{200b}１ and QXT1", "qXt1"),
            "ID •••••• and ••••••"
        );
        assert_eq!(mask("safe １ ２３", "1234"), "safe １ ２３");
        assert_eq!(
            explicit_lifetime("验证码 1234 有效期为1分钟", "", "1234"),
            Some(60)
        );
    }
}
