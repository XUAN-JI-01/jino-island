use super::{from_plain, normalized, parse_lrc, FetchError, Lyrics, MAX_TEXT};
use std::{
    cell::Cell,
    fmt::Write,
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

pub(super) const NEGATIVE_TTL: Duration = Duration::from_secs(7 * 24 * 3600);
thread_local! { static BYPASS:Cell<bool>=const{Cell::new(false)}; }
pub(super) struct SkipNegative(bool);
impl SkipNegative {
    pub(super) fn set(on: bool) -> Self {
        Self(BYPASS.with(|value| value.replace(on)))
    }
}
impl Drop for SkipNegative {
    fn drop(&mut self) {
        BYPASS.with(|value| value.set(self.0));
    }
}

pub(super) fn cache_path(track: &str, artist: &str, duration: f64) -> PathBuf {
    // Preserve the FNV-1a keys already installed in upgraded profiles.
    let mut value = 0xcbf2_9ce4_8422_2325u64;
    for piece in [
        normalized(track),
        "|".into(),
        normalized(artist),
        "|".into(),
        format!("{duration:.0}"),
    ] {
        for byte in piece.bytes() {
            value = (value ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }
    }
    crate::model::config_dir()
        .join("lyrics")
        .join(format!("{value:016x}.lrc"))
}

fn read_limited(path: &Path, max_age: Option<Duration>) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if let Some(ttl) = max_age {
        if meta.modified().ok()?.elapsed().ok()? > ttl {
            return None;
        }
    }
    if meta.len() > MAX_TEXT as u64 {
        super::format::reject();
        return None;
    }
    let mut raw = String::with_capacity(meta.len() as usize);
    file.take(MAX_TEXT as u64 + 1)
        .read_to_string(&mut raw)
        .ok()?;
    (raw.len() <= MAX_TEXT).then_some(raw)
}

fn store(path: &Path, data: &str) {
    if data.len() > MAX_TEXT {
        return;
    }
    if let Some(parent) = path.parent() {
        if fs::create_dir_all(parent).is_ok() {
            let _ = crate::model::atomic_write(path, data.as_bytes());
        }
    }
}

pub(super) fn read_cache(path: &Path) -> Option<Lyrics> {
    let raw = read_limited(path, None)?;
    let mut lyrics = parse_lrc(&raw);
    lyrics.recording_seconds = raw
        .lines()
        .next()
        .and_then(|s| {
            s.strip_prefix("[jino-duration:")?
                .strip_suffix(']')?
                .parse::<f64>()
                .ok()
        })
        .filter(|v| {
            (1.0..=86400.).contains(v) && lyrics.lines.last().is_some_and(|l| f64::from(l.t) <= *v)
        }).or(lyrics.recording_seconds);
    lyrics
        .lines
        .iter()
        .any(|l| !l.text.is_empty())
        .then_some(lyrics)
}

// Upgrade an old cache in place without re-serializing timestamps, tags
// or translated lines. The ordinary reader still validates every hint.
pub(super) fn attach_duration(path: &Path, seconds: f64) {
    if !(1.0..=86400.).contains(&seconds) { return; }
    let Some(raw) = read_limited(path, None) else { return };
    let body = if raw.starts_with("[jino-duration:") {
        raw.split_once('\n').map_or("", |(_, rest)| rest)
    } else { &raw };
    if !body.trim().is_empty() {
        store(path, &format!("[jino-duration:{seconds}]\n{body}"));
    }
}

pub(super) fn write_cache(path: &Path, lyrics: &Lyrics) {
    let mut raw = String::new();
    if let Some(span) = lyrics.recording_seconds {
        let _ = writeln!(raw, "[jino-duration:{span}]");
    }
    for line in &lyrics.lines {
        let milliseconds = (f64::from(line.t) * 1000.0).round() as u64;
        let _ = writeln!(
            raw,
            "[{:02}:{:02}.{:03}]{}",
            milliseconds / 60000,
            (milliseconds / 1000) % 60,
            milliseconds % 1000,
            line.text
        );
        if raw.len() > MAX_TEXT {
            return;
        }
    }
    store(path, &raw);
}

pub(super) fn negative_path(path: &Path) -> PathBuf {
    path.with_extension("none")
}
pub(super) fn read_negative(path: &Path) -> Option<Result<Lyrics, FetchError>> {
    if BYPASS.with(Cell::get) {
        super::trace(|| "手动重试:跳过无歌词记录".into());
        return None;
    }
    let raw = read_limited(&negative_path(path), Some(NEGATIVE_TTL))?;
    let text = from_plain(&raw);
    Some(if text.lines.is_empty() {
        Err(FetchError::NotFound)
    } else {
        Ok(text)
    })
}

pub(super) fn write_negative(path: &Path, plain: Option<&Lyrics>) {
    let mut data = String::new();
    if let Some(lyrics) = plain {
        for line in &lyrics.lines {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(&line.text);
            if data.len() > MAX_TEXT {
                return;
            }
        }
    }
    store(&negative_path(path), &data);
}
