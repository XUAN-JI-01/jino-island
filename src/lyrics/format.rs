//! Bounded parsers for timed and plain lyrics.
use super::{Lyrics, LyricsLine, MAX_LINES, MAX_LINE_TEXT, MAX_TEXT};

pub(super) fn reject() -> Lyrics {
    crate::resources::REJECTED_DATA.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Lyrics::default()
}

pub(super) fn time_tag(tag: &str) -> Option<f32> {
    let (minutes, clock) = tag.split_once(':')?;
    let minutes: u32 = minutes.trim().parse().ok()?;
    let clock = clock.trim();
    let fraction = clock.find(['.', ',', ':']);
    let (base, extra) = fraction.map_or((clock, ""), |i| (&clock[..i], &clock[i + 1..]));
    let seconds: u8 = base.parse().ok()?;
    if seconds >= 60 || !extra.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let nanos = extra
        .bytes()
        .take(9)
        .fold(0.0f64, |v, b| v * 10.0 + f64::from(b - b'0'));
    let denominator = 10f64.powi(extra.len().min(9) as i32);
    Some((f64::from(minutes) * 60.0 + f64::from(seconds) + nanos / denominator) as f32)
}

pub fn parse_lrc(raw: &str) -> Lyrics {
    if raw.len() > MAX_TEXT {
        return reject();
    }
    let mut result = Lyrics::default();
    let mut copied = 0usize;
    let mut declared=None;
    let mut conflict=false;
    let mut stamps = Vec::new();
    for row in raw.lines() {
        stamps.clear();
        let mut body = row.trim_start_matches('\u{feff}');
        while let Some((tag, rest)) = body.strip_prefix('[').and_then(|s| s.split_once(']')) {
            // A length tag describes the complete recording. The last
            // time-coded lyric only bounds it from below.
            if let Some(seconds)=tag.split_once(':')
                .filter(|(key,_)|stamps.is_empty() && key.trim().eq_ignore_ascii_case("length"))
                .and_then(|(_,v)|time_tag(v.trim())).map(f64::from)
                .filter(|s|(1.0..=86400.).contains(s)) {
                conflict|=declared.is_some_and(|old:f64|(old-seconds).abs()>0.01);
                declared=Some(seconds);
            }
            match time_tag(tag) {
                Some(seconds) => stamps.push(seconds),
                None if !stamps.is_empty() => break,
                _ => {}
            }
            if stamps.len() + result.lines.len() > MAX_LINES {
                return reject();
            }
            body = rest;
        }
        let body = body.trim();
        copied = copied.saturating_add(body.len().saturating_mul(stamps.len()));
        if body.len() > MAX_LINE_TEXT || copied > 2 * MAX_TEXT {
            return reject();
        }
        result.lines.extend(stamps.iter().map(|&t| LyricsLine {
            t,
            text: body.into(),
        }));
    }
    result.lines.sort_by(|a, b| a.t.total_cmp(&b.t));
    result.synced = !result.lines.is_empty();
    result.recording_seconds=declared.filter(|span|!conflict &&
        result.lines.last().is_some_and(|line|f64::from(line.t)<=*span));
    result
}

pub fn from_plain(raw: &str) -> Lyrics {
    if raw.len() > MAX_TEXT {
        return reject();
    }
    let mut result = Lyrics::default();
    for (i, row) in raw.lines().enumerate() {
        if i >= MAX_LINES || row.len() > MAX_LINE_TEXT {
            return reject();
        }
        let row = row.trim();
        if !row.is_empty() {
            result.lines.push(LyricsLine {
                t: 0.0,
                text: row.into(),
            });
        }
    }
    result
}

pub(super) fn parse_krc(raw: &str) -> Lyrics {
    if raw.len() > MAX_TEXT {
        return reject();
    }
    let mut spans = Vec::new();
    for (index, line) in raw.lines().enumerate() {
        if index >= MAX_LINES / 2 {
            return reject();
        }
        let Some((tag, words)) = line.strip_prefix('[').and_then(|s| s.split_once(']')) else {
            continue;
        };
        let Some((start, length)) = tag
            .split_once(',')
            .and_then(|(s, l)| Some((s.parse::<u32>().ok()?, l.parse::<u32>().ok()?)))
        else {
            continue;
        };
        let Some(end) = start.checked_add(length).filter(|x| *x <= 86_400_000) else {
            continue;
        };
        static WORD_TAG: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new(r"<[0-9]+,[0-9]+,[0-9]+>").unwrap());
        let words = WORD_TAG.replace_all(words, "");
        let words = words.trim();
        if words.len() > MAX_LINE_TEXT {
            return reject();
        }
        spans.push((start, end, words.to_owned()));
    }
    if spans.is_empty() {
        return parse_lrc(raw);
    }
    spans.sort_by_key(|s| s.0);
    let mut result = Lyrics::default();
    let mut spans = spans.into_iter().peekable();
    while let Some((start, end, text)) = spans.next() {
        result.synced |= !text.is_empty();
        result.lines.push(LyricsLine {
            t: start as f32 / 1000.0,
            text,
        });
        if end > start
            && spans
                .peek()
                .is_none_or(|next| next.0.saturating_sub(end) >= 3000)
        {
            result.lines.push(LyricsLine {
                t: end as f32 / 1000.0,
                text: String::new(),
            });
        }
    }
    result
}

fn credit(line: &str) -> bool {
    const NAMES: &[&str] = &[
        "作词",
        "作曲",
        "编曲",
        "词",
        "曲",
        "演唱",
        "原唱",
        "制作人",
        "监制",
        "混音",
        "母带",
        "和声",
        "吉他",
        "贝斯",
        "鼓",
        "弦乐",
        "录音",
        "出品",
        "发行",
        "op",
        "sp",
        "lyric",
        "lyrics",
        "lyricist",
        "composer",
        "arranger",
        "producer",
    ];
    line.split_once([':', '：']).is_some_and(|(key, _)| {
        NAMES
            .iter()
            .any(|name| key.trim().eq_ignore_ascii_case(name))
    })
}

pub(super) fn lyrics_from_text(raw: &str) -> Lyrics {
    let result = parse_lrc(raw);
    if result
        .lines
        .iter()
        .any(|l| !l.text.is_empty() && !credit(&l.text))
    {
        return result;
    }
    if raw.len() > MAX_TEXT {
        return Lyrics::default();
    }
    let mut plain = String::new();
    for row in raw
        .lines()
        .map(str::trim_start)
        .filter(|line| !line.starts_with("{\"t\""))
    {
        let mut body = row;
        while let Some((tag, rest)) = body.strip_prefix('[').and_then(|s| s.split_once(']')) {
            if time_tag(tag).is_none() {
                break;
            }
            body = rest;
        }
        plain.push_str(body);
        plain.push('\n');
    }
    from_plain(plain.trim_end_matches('\n'))
}

pub(crate) fn romanized(title: &str, lyrics: &Lyrics) -> bool {
    fn native(c: char) -> bool {
        matches!(c,'\u{1100}'..='\u{11ff}'|'\u{3040}'..='\u{30ff}'|'\u{3130}'..='\u{318f}'|'\u{ac00}'..='\u{d7a3}')
    }
    if !title.chars().any(native) {
        return false;
    }
    let (mut original, mut latin) = (0usize, 0usize);
    for c in lyrics
        .lines
        .iter()
        .filter(|l| !credit(&l.text))
        .flat_map(|l| l.text.chars())
    {
        original += usize::from(native(c));
        latin += usize::from(c.is_ascii_alphabetic());
    }
    latin >= 40 && original * 19 < latin
}

#[test]
fn cloud_duration_reads_explicit_lrc_length_only(){
    for (raw,span) in [
        ("[length:04:06.50]\n[03:55]last",Some(246.5)),
        ("[LENGTH: 3:24]\n[00:02]intro",Some(204.)),
        ("[04:05]last",None),
        ("[length:01:06]\n[01:07]too late",None),
        ("[length:04:80]\n[01:02]invalid",None),
        ("[length:04:06]\n[length:05:02]\n[01:01]ambiguous",None)
    ]{assert_eq!(parse_lrc(raw).recording_seconds,span);}
}
