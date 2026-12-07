//! Read HTTP authentication challenges and delegate Digest calculation to digest_auth.
use digest_auth::{Algorithm, AlgorithmType, AuthContext, Charset, Qop, WwwAuthenticateHeader};
use std::{collections::BTreeMap, fmt::Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ChallengeError {
    Malformed,
    Unsupported,
}
use ChallengeError::{Malformed, Unsupported};

pub(super) struct Challenge(WwwAuthenticateHeader);

impl Challenge {
    pub(super) fn nonce(&self) -> &str {
        self.0.nonce.as_str()
    }
    pub(super) fn is_stale(&self) -> bool {
        self.0.stale
    }
    pub(super) fn authorization(
        &mut self,
        username: &str,
        password: &str,
        method: &str,
        target: &str,
        body: &str,
    ) -> Result<String, ChallengeError> {
        if username.chars().chain(target.chars()).any(char::is_control) {
            return Err(Malformed);
        }
        let request = AuthContext::new_with_method(
            username,
            password,
            target,
            Some(body.as_bytes()),
            method.into(),
        );
        let mut response = self.0.respond(&request).map_err(|_| Malformed)?;
        let answer =
            if self.0.charset == Charset::UTF8 && !username.is_ascii() && !response.userhash {
                // Let the crate quote every other field. Replace its empty first
                // parameter with the percent-encoded extended UTF-8 parameter.
                response.username.clear();
                let plain = response.to_string();
                let suffix = plain
                    .strip_prefix("Digest username=\"\"")
                    .ok_or(Malformed)?;
                let mut out = String::with_capacity(plain.len() + username.len() * 3);
                out.push_str("Digest username*=UTF-8''");
                for octet in username.bytes() {
                    match octet {
                        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => out.push(char::from(octet)),
                        _ => write!(out, "%{octet:02X}").map_err(|_| Malformed)?,
                    }
                }
                out.push_str(suffix);
                out
            } else {
                response.to_string()
            };
        if answer.bytes().any(|c| c < 32 && c != 9 || c == 127) {
            return Err(Malformed);
        }
        if !answer.is_ascii() {
            return Err(Unsupported);
        }
        Ok(answer)
    }
}

// Commas delimit parameters or challenges, except inside a quoted string.
// Keep a challenge's raw parameter slices borrowed until a Digest is selected.
fn alternatives<'a>(header: &'a str, mut visit: impl FnMut(&'a str, &[&'a str])) {
    let mut name = "";
    let mut params = Vec::new();
    let mut quoted = false;
    let mut escape = false;
    let mut start = 0usize;
    for (i, byte) in header.bytes().chain(std::iter::once(b',')).enumerate() {
        if i < header.len() {
            if escape {
                escape = false;
                continue;
            }
            if quoted && byte == b'\\' {
                escape = true;
                continue;
            }
            if byte == b'"' {
                quoted = !quoted;
                continue;
            }
            if byte != b',' || quoted {
                continue;
            }
        }
        let part = header[start..i].trim();
        start = i + 1;
        if part.is_empty() {
            continue;
        }
        let n = part.bytes().take_while(|&b| valid_name(b)).count();
        let tail = part[n..].trim_start();
        if tail.starts_with('=') {
            params.push(part);
        } else {
            if !name.is_empty() {
                visit(name, &params);
            }
            params.clear();
            name = &part[..n];
            if !tail.is_empty() {
                params.push(tail);
            }
        }
    }
    if !name.is_empty() {
        visit(name, &params);
    }
}

fn valid_name(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

fn value(raw: &str) -> Result<String, ChallengeError> {
    if !raw.starts_with('"') {
        return (!raw.is_empty() && raw.bytes().all(valid_name))
            .then(|| raw.to_string())
            .ok_or(Malformed);
    }
    if raw.len() < 2 || !raw.ends_with('"') {
        return Err(Malformed);
    }
    let mut text = String::with_capacity(raw.len() - 2);
    let mut chars = raw[1..raw.len() - 1].chars();
    while let Some(ch) = chars.next() {
        let ch = match ch {
            '"' => return Err(Malformed),
            '\\' => chars.next().ok_or(Malformed)?,
            ch => ch,
        };
        if ch.is_control() && ch != '\t' {
            return Err(Malformed);
        }
        text.push(ch);
    }
    Ok(text)
}

fn parse(params: &[&str]) -> Result<(u8, Challenge), ChallengeError> {
    let mut fields = BTreeMap::new();
    for param in params {
        let (key, raw) = param.split_once('=').ok_or(Malformed)?;
        let key = key.trim();
        if key.is_empty() || !key.bytes().all(valid_name) {
            return Err(Malformed);
        }
        if fields
            .insert(key.to_ascii_lowercase(), value(raw.trim())?)
            .is_some()
        {
            return Err(Malformed);
        }
    }
    let realm = fields.remove("realm").ok_or(Malformed)?;
    let nonce = fields
        .remove("nonce")
        .filter(|s| !s.is_empty())
        .ok_or(Malformed)?;
    let raw = fields
        .get("algorithm")
        .map_or("md5", String::as_str)
        .to_ascii_lowercase();
    let name = raw.strip_suffix("-sess").unwrap_or(&raw);
    let (strength, hasher) = match name {
        "md5" => (1, AlgorithmType::MD5),
        "sha-256" => (2, AlgorithmType::SHA2_256),
        "sha-512-256" => (3, AlgorithmType::SHA2_512_256),
        _ => return Err(Unsupported),
    };
    let session = name.len() != raw.len();
    let qop = match fields.get("qop") {
        Some(options) => {
            let mut accepted = Vec::new();
            for opt in options.split(',').map(str::trim) {
                if opt.eq_ignore_ascii_case("auth") {
                    accepted.push(Qop::AUTH);
                }
                if opt.eq_ignore_ascii_case("auth-int") {
                    accepted.push(Qop::AUTH_INT);
                }
            }
            if accepted.is_empty() {
                return Err(Unsupported);
            }
            Some(accepted)
        }
        None if session => return Err(Unsupported),
        None => None,
    };
    let charset = match fields.get("charset") {
        Some(s) if s.eq_ignore_ascii_case("UTF-8") => Charset::UTF8,
        None => Charset::ASCII,
        _ => return Err(Unsupported),
    };
    let on = |k: &str| {
        fields
            .get(k)
            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
    };
    let (userhash, stale) = (on("userhash"), on("stale"));
    let offer = WwwAuthenticateHeader {
        nonce,
        realm,
        qop,
        algorithm: Algorithm::new(hasher, session),
        userhash,
        stale,
        charset,
        domain: None,
        opaque: fields.remove("opaque"),
        nc: 0,
    };
    Ok((strength, Challenge(offer)))
}

pub(super) fn challenge(headers: &[&str]) -> Result<Option<Challenge>, ChallengeError> {
    let mut strongest = None;
    let mut reason = None;
    for &header in headers {
        alternatives(header, |scheme, fields| {
            if scheme.eq_ignore_ascii_case("Digest") {
                match parse(fields) {
                    Ok((rank, parsed))
                        if strongest.as_ref().is_none_or(|(best, _)| rank > *best) =>
                    {
                        strongest = Some((rank, parsed))
                    }
                    Err(err) if reason.is_none() => reason = Some(err),
                    _ => {}
                }
            }
        });
    }
    if let Some((_, offer)) = strongest {
        Ok(Some(offer))
    } else if let Some(err) = reason {
        Err(err)
    } else {
        Ok(None)
    }
}

pub(super) fn offers_basic(headers: &[&str]) -> bool {
    headers.iter().any(|header| {
        let mut found = false;
        alternatives(header, |name, _| {
            found |= name.eq_ignore_ascii_case("Basic")
        });
        found
    })
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/calendar/digest.rs"
));
