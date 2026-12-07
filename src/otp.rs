//! Locate a verification field in visible message text. Candidate tokens,
//! nearby labels and field boundaries are checked together before anything is displayed.
use regex::Regex;
use std::{borrow::Cow, sync::OnceLock};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub text: String,
    pub score: i32,
}
pub const THRESHOLD: i32 = 65;
pub fn html_to_text(html: &str) -> String {
    crate::mail_format::plain_html(html)
}
pub fn emphasized(html: &str) -> Vec<String> {
    crate::mail_format::emphasized_html(html)
}
fn clean(value: &str) -> Cow<'_, str> {
    let change = |c| matches!(c,'\u{ff01}'..='\u{ff5e}'|'\u{3000}'|'\u{200b}'..='\u{200d}'|'\u{feff}'|'\u{2060}');
    if !value.contains(change) {
        return value.into();
    }
    value
        .chars()
        .filter_map(|c| match c {
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0),
            '\u{3000}' => Some(' '),
            '\u{200b}'..='\u{200d}' | '\u{feff}' | '\u{2060}' => None,
            _ => Some(c),
        })
        .collect::<String>()
        .into()
}
fn label() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(||Regex::new(r"(?ix) \b(?:otp|passcode|(?:one[-\s]?time|verification|security|auth(?:entication)?)[\s-]+(?:code|passcode|password|pin))\b |
        (?:[验驗][证證]|校[验驗]|[确確][认認]|安全|激活|登[录錄入]|[动動][态態](?:密)?)[码碼] | 一次性(?:密[码碼]|口令)|認証コード|인증번호").unwrap())
}
fn account_context(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    [
        "登录",
        "登入",
        "登陆",
        "验证",
        "驗證",
        "校验",
        "校驗",
        "sign in",
        "sign-in",
        "log in",
        "login",
        "verify",
        "verification",
        "authenticate",
        "security",
    ]
    .iter()
    .any(|word| lower.contains(word))
}
fn identifiers() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"[A-Za-z0-9]{1,4}-[A-Za-z0-9]{3,8}|[0-9]{3,4} [0-9]{3,4}|[A-Za-z0-9]+").unwrap()
    })
}
fn alphabetic_field(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    let word = lower.as_str();
    !matches!(
        word,
        "verify"
            | "code"
            | "your"
            | "please"
            | "this"
            | "that"
            | "enter"
            | "account"
            | "welcome"
            | "required"
            | "action"
            | "expired"
            | "expires"
            | "valid"
            | "ready"
            | "secure"
            | "security"
            | "normal"
            | "useful"
            | "next"
            | "copy"
            | "continue"
            | "login"
            | "cancel"
            | "button"
            | "thanks"
            | "email"
            | "click"
            | "password"
            | "finish"
            | "approve"
            | "accept"
            | "invalid"
            | "status"
            | "pending"
            | "sample"
            | "github"
            | "summer"
            | "winter"
            | "confirm"
            | "number"
            | "select"
            | "token"
            | "address"
            | "request"
    ) && (word.contains('-')
        || word
            .bytes()
            .filter(|b| matches!(b, b'a' | b'e' | b'i' | b'o' | b'u'))
            .count()
            * 2
            <= word.len())
}
fn unrelated(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    [
        "订单",
        "訂單",
        "运单",
        "運單",
        "发票",
        "發票",
        "手机号",
        "電話",
        "电话",
        "编号",
        "編號",
        "金额",
        "金額",
        "会议",
        "會議",
        "尾号",
        "尾號",
        "邮编",
        "郵編",
        "快递",
        "快遞",
        "优惠",
        "優惠",
        "折扣",
        "coupon",
        "promo",
        "discount",
        "order",
        "subtotal",
        "amount",
        "invoice",
        "track",
        "meeting",
        "phone",
        "price",
        "sku",
        "source code",
        "postal",
    ]
    .iter()
    .any(|x| lower.contains(x))
}
fn head(s: &str, count: usize) -> &str {
    &s[..s
        .char_indices()
        .nth(count)
        .map(|(i, _)| i)
        .unwrap_or(s.len())]
}
fn tail(s: &str, count: usize) -> &str {
    &s[s.char_indices()
        .rev()
        .nth(count - 1)
        .map(|(i, _)| i)
        .unwrap_or(0)..]
}
fn glue(s: &str) -> bool {
    let words = s
        .trim_matches(|c: char| c.is_whitespace() || ":：,，-–".contains(c))
        .trim();
    matches!(
        words.to_ascii_lowercase().as_str(),
        "" | "is" | "为" | "為" | "是" | "为您" | "is your" | "is the"
    )
}
fn in_address(s: &str, i: usize, j: usize) -> bool {
    let edge = |c: char| c.is_whitespace() || "，。；（）()<>\"'".contains(c);
    let left = tail(&s[..i], 160).rsplit(edge).next().unwrap_or("");
    let right = head(&s[j..], 80).split(edge).next().unwrap_or("");
    left.contains("://")
        || left.contains('@')
        || left.ends_with('/')
        || left.ends_with('.')
        || left.ends_with('-')
        || right.starts_with('/')
        || right.starts_with('@')
        || right.starts_with('-')
        || right
            .strip_prefix('.')
            .is_some_and(|v| v.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric))
}
#[derive(Default)]
struct Picks {
    best: Option<Code>,
    ambiguous: bool,
}
impl Picks {
    fn add(&mut self, token: &str, score: i32) {
        if let Some(current) = &self.best {
            if score < current.score {
                return;
            }
            if score == current.score {
                self.ambiguous |= token != current.text;
                return;
            }
        }
        self.best = Some(Code {
            text: token.into(),
            score,
        });
        self.ambiguous = false;
    }
}
pub fn extract(subject: &str, body: &str, emphasized: &[String]) -> Option<Code> {
    let subject = clean(subject);
    let subject_auth = label().is_match(&subject);
    let mut picks = Picks::default();
    for text in [subject.clone(), clean(body)] {
        for hit in identifiers().find_iter(&text) {
            let token = hit.as_str();
            let length = token.bytes().filter(u8::is_ascii_alphanumeric).count();
            if !(4..=8).contains(&length) || in_address(&text, hit.start(), hit.end()) {
                continue;
            }
            let before = tail(&text[..hit.start()], 96);
            let after = head(&text[hit.end()..], 64);
            let section = before
                .rsplit(['。', '！', '!', ';', '；', '，', ','])
                .next()
                .unwrap_or("");
            let prior = label().find_iter(before).last();
            let explicit = prior.is_some_and(|m| glue(&before[m.end()..]));
            let ahead = label()
                .find(after)
                .is_some_and(|m| glue(&after[..m.start()]));
            if unrelated(section) && !explicit
                || prior.is_some_and(|m| unrelated(&before[m.end()..]))
            {
                continue;
            }
            let digit = token.bytes().any(|b| b.is_ascii_digit());
            let bold = emphasized.iter().any(|s| s.trim() == token);
            if !digit {
                if explicit && alphabetic_field(token) && !unrelated(&format!("{section} {after}"))
                {
                    // A labelled word embedded in a sentence is usually UI copy.
                    let rest = after.trim_start_matches([' ', '\t']);
                    if rest.is_empty()
                        || rest
                            .starts_with(|c: char| c.is_whitespace() || ".。!！,，;；".contains(c))
                    {
                        picks.add(token, 75)
                    }
                }
            } else if explicit || ahead {
                picks.add(token, 95)
            } else if bold && (account_context(before) || account_context(&subject)) {
                picks.add(token, 86)
            } else if subject_auth
                && !unrelated(section)
                && !token.contains('-')
                && (section.trim().is_empty() || account_context(section))
            {
                picks.add(token, THRESHOLD)
            }
        }
    }
    if picks.ambiguous {
        None
    } else {
        picks.best
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_field_wins_over_order_text_and_urls() {
        let read = |s| extract("", s, &[]).map(|v| v.text);
        assert_eq!(
            read("订单号 123456。您的验证码为：８２９５３１"),
            Some("829531".into())
        );
        assert_eq!(
            read("verification code: https://example.invalid/829531"),
            None
        );
        assert_eq!(
            read("verification code: K9DZ-RT24."),
            Some("K9DZ-RT24".into())
        );
        assert_eq!(
            read("verification code: QTRPXZ\nsecurity code: VRPQKL"),
            None
        );
    }
}
