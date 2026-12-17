//! Parse, match and resolve timed lyrics. Existing customers keep their on-disk lookup keys.
use std::{
    cell::RefCell,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
mod cache;
mod catalog;
mod format;
mod identity;
use cache::{cache_path, read_cache, read_negative, write_cache, write_negative, SkipNegative};
#[cfg(test)]
use cache::{negative_path, NEGATIVE_TTL};
#[cfg(test)]
use catalog::{
    download as request_json_with_retry, lrclib_matches, lyrics_from_items, netease_candidates,
    qq_candidates, request_json, urlencode,
};
use catalog::{fetch_from, fetch_netease, fetch_netease_song, fetch_qqmusic};
pub(crate) use format::romanized;
pub use format::{from_plain, parse_lrc};
use format::{lyrics_from_text, parse_krc};
#[cfg(test)]
use identity::clean_title;
pub(crate) use identity::{artist_set, bare_title, same_song, song_relation, split_title_artist};
use identity::{normalized, song_identity};

const MAX_TEXT: usize = 1_048_576;
const MAX_LINES: usize = 5_000;
const MAX_LINE_TEXT: usize = 8_192;
const TRACE_LIMIT: usize = 24;

#[derive(Clone, Debug)]
pub struct LyricsLine {
    pub t: f32,
    pub text: String,
}
#[derive(Clone, Debug, Default)]
pub struct Lyrics {
    pub lines: Vec<LyricsLine>,
    pub synced: bool,
    // Only a display hint, never the playback position or a seek bound.
    pub(crate) recording_seconds: Option<f64>,
}
impl Lyrics {
    pub fn index_at(&self, secs: f32) -> Option<usize> {
        self.lines.iter().rposition(|line| line.t <= secs)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    IncompleteMetadata,
    InvalidResponse(String),
    NotFound,
    Unavailable(String),
}
impl FetchError {
    pub fn label(&self) -> &'static str {
        match self {
            Self::IncompleteMetadata => crate::tr!(
                "播放器未提供完整歌曲信息",
                "The player did not provide complete track details"
            ),
            Self::NotFound => crate::tr!("未找到匹配歌词", "No matching lyrics found"),
            Self::Unavailable(_) => {
                crate::tr!("暂未获取歌词，请重试", "Lyrics unavailable. Try again.")
            }
            Self::InvalidResponse(_) => crate::tr!("歌词响应异常", "Invalid lyrics response"),
        }
    }
}
type Reply = Result<Lyrics, FetchError>;
type Catalogue<'a> = [Option<&'a str>; 3];
const SERVICES: Catalogue<'static> = [
    Some("https://music.163.com"),
    Some("https://c.y.qq.com"),
    Some("https://lrclib.net"),
];
thread_local! {static STEPS:RefCell<Vec<String>>=const{RefCell::new(Vec::new())};}
fn trace(message: impl FnOnce() -> String) {
    STEPS.with_borrow_mut(|entries| {
        if entries.len() < TRACE_LIMIT {
            entries.push(message());
        }
    });
}
fn take_trace() -> Vec<String> {
    STEPS.take()
}
fn outcome(result: Result<&Lyrics, &FetchError>) -> String {
    match result {
        Ok(lyrics) => format!(
            "{}{}行",
            if lyrics.synced { "同步" } else { "文本" },
            lyrics.lines.len()
        ),
        Err(FetchError::NotFound) => "未找到".into(),
        Err(FetchError::IncompleteMetadata) => "信息不完整".into(),
        Err(FetchError::InvalidResponse(_)) => "响应异常".into(),
        Err(FetchError::Unavailable(_)) => "网络失败".into(),
    }
}

fn diagnostic(source: &str, track: &str, artist: &str, message: &str, elapsed: Duration) {
    if cfg!(test) {
        return;
    }
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let line = format!(
        "{timestamp} {source} · {track} - {artist} → {message} 用时{}ms",
        elapsed.as_millis()
    )
    .replace(['\r', '\n'], " ");
    crate::resources::append_log(
        &crate::model::config_dir().join("diagnostics"),
        "lyrics.log",
        &line,
    );
}
struct Query<'a> {
    track: &'a str,
    artist: &'a str,
    duration: f64,
    id: Option<u64>,
}
impl Query<'_> {
    fn player(&self, source: &str) -> Reply {
        let common = cache_path(self.track, self.artist, self.duration);
        let selected = if source.to_ascii_lowercase().contains("qqmusic") {
            let path = common
                .with_file_name("qqmusic")
                .join(common.file_name().unwrap_or_default());
            Some((1, path))
        } else if source.eq_ignore_ascii_case("cloudmusic.exe") {
            self.id
                .filter(|&id| id > 0)
                .map(|id| (0, common.with_file_name(format!("netease-{id}.lrc"))))
        } else {
            None
        };
        let Some((index, path)) = selected else {
            return self.online(SERVICES).0;
        };
        if let Some(found) = self.remembered(&path) {
            return found;
        }
        let preferred = if index == 0 {
            fetch_netease_song(SERVICES[0].unwrap(), self.id.unwrap())
        } else {
            fetch_qqmusic(SERVICES[1].unwrap(), self.track, self.artist, self.duration)
        };
        trace(|| {
            format!(
                "{}:{}",
                if index == 0 {
                    "网易云按ID"
                } else {
                    "QQ音乐"
                },
                outcome(preferred.as_ref())
            )
        });
        if preferred
            .as_ref()
            .is_ok_and(|lyrics| lyrics.synced && (index == 0 || !romanized(self.track, lyrics)))
        {
            if let Ok(lyrics) = &preferred {
                if !romanized(self.track, lyrics) {
                    write_cache(&path, lyrics);
                }
            }
            return preferred;
        }
        if index == 0 && preferred.is_err() {
            return self.online(SERVICES).0;
        }
        let mut remaining = SERVICES;
        remaining[index] = None;
        let (secondary, uncertain) = self.online(remaining);
        if secondary.as_ref().is_ok_and(|lyrics| lyrics.synced) {
            if index == 0 {
                if let Ok(lyrics) = &secondary {
                    if !romanized(self.track, lyrics) {
                        write_cache(&path, lyrics);
                    }
                }
            }
            return secondary;
        }
        let unavailable = preferred
            .as_ref()
            .is_err_and(|error| !matches!(error, FetchError::NotFound));
        let result = match (preferred, secondary) {
            (Ok(lyrics), _) | (_, Ok(lyrics)) => Ok(lyrics),
            (Err(FetchError::NotFound), fallback) => fallback,
            (failure, _) => failure,
        };
        if !uncertain && !unavailable {
            write_negative(&path, result.as_ref().ok());
        }
        result
    }

    fn remembered(&self, path: &std::path::Path) -> Option<Reply> {
        if let Some(lyrics) = read_cache(path).filter(|lyrics| !romanized(self.track, lyrics)) {
            trace(|| "本地缓存:命中".into());
            return Some(Ok(lyrics));
        }
        read_negative(path).inspect(|_| trace(|| "近期已确认无同步歌词".into()))
    }
    fn online(&self, services: Catalogue<'_>) -> (Reply, bool) {
        if self.track.trim().is_empty() || self.artist.trim().is_empty() {
            return (Err(FetchError::IncompleteMetadata), true);
        }
        let file = cache_path(self.track, self.artist, self.duration);
        if let Some(lyrics) = self.remembered(&file) {
            return (lyrics, false);
        }
        let [netease, qq, lrc] = services;
        let (result, failed) =
            fetch_with_sources_detail(netease, qq, lrc, self.track, self.artist, self.duration);
        match &result {
            Ok(lyrics) if lyrics.synced => {
                if !romanized(self.track, lyrics) {
                    write_cache(&file, lyrics);
                }
            }
            Ok(plain) if !failed => write_negative(&file, Some(plain)),
            Err(FetchError::NotFound) if !failed => write_negative(&file, None),
            _ => {}
        }
        (result, failed)
    }
}

// Prepare this *before* fetching lyrics. A new search already supplies
// duration metadata. Only a pre-existing LRC or a direct ID skips that search.
pub(crate) struct DurationRepair {
    path: std::path::PathBuf,
    id: Option<u64>,
}

impl DurationRepair {
    pub(crate) fn prepare(source: &str, title: &str, artist: &str, duration: f64, id: Option<u64>) -> Option<Self> {
        if !crate::smtc::is_cloud_music(source) || duration > 0. || title.trim().is_empty() || artist.trim().is_empty() {
            return None;
        }
        let id = id.filter(|n| *n > 0);
        let mut path = cache_path(title, artist, duration);
        if let Some(n) = id {
            path.set_file_name(format!("netease-{n}.lrc"));
        }
        (id.is_some() || path.is_file() || cache::negative_path(&path).is_file())
            .then_some(Self { path, id })
    }

    pub(crate) fn resolve(self, source: &str, title: &str, artist: &str, last: f64) -> Option<f64> {
        let started = Instant::now();
        let result = catalog::lookup_duration(SERVICES[0]?, title, artist, self.id, last);
        let status = match result {
            Ok(Some(seconds)) => {
                cache::attach_duration(&self.path, seconds);
                "时长:已按曲目补全"
            }
            Ok(None) => "时长:没有唯一匹配",
            Err(_) => "时长:曲目查询失败",
        };
        diagnostic(source, title, artist, status, started.elapsed());
        result.ok().flatten()
    }
}

pub fn fetch_for_source(
    source: &str,
    track: &str,
    artist: &str,
    duration: f64,
    song_id: Option<u64>,
) -> Reply {
    Query {
        track,
        artist,
        duration,
        id: song_id,
    }
    .player(source)
}
pub fn fetch(track: &str, artist: &str, duration: f64) -> Reply {
    Query {
        track,
        artist,
        duration,
        id: None,
    }
    .online(SERVICES)
    .0
}
pub fn fetch_for_display(
    source: &str,
    track: &str,
    artist: &str,
    duration: f64,
    id: Option<u64>,
    cached: Option<Lyrics>,
) -> Result<(Lyrics, bool), FetchError> {
    fetch_for_display_with(source, track, artist, duration, id, cached, false)
}
pub fn fetch_for_display_with(
    source: &str,
    track: &str,
    artist: &str,
    duration: f64,
    id: Option<u64>,
    cached: Option<Lyrics>,
    manual: bool,
) -> Result<(Lyrics, bool), FetchError> {
    let started = Instant::now();
    let _bypass = SkipNegative::set(manual);
    take_trace();
    let query = Query {
        track,
        artist,
        duration,
        id,
    };
    let result = match cached {
        Some(lyrics) => Ok((lyrics, false)),
        None => query.player(source).map(|lyrics| (lyrics, false)),
    };
    let summary = outcome(result.as_ref().map(|(lyrics, _)| lyrics));
    if crate::smtc::is_cloud_music(source) && duration <= 0. {
        trace(|| if result.as_ref().is_ok_and(|(l, _)| l.recording_seconds.is_some()) {
            "时长:已从曲目或缓存读取".into()
        } else {
            "时长:歌词未附带".into()
        });
    }
    let steps = take_trace();
    if !cfg!(test) {
        diagnostic(
            source,
            track,
            artist,
            &format!("{} → 结果:{summary}", steps.join(" → ")),
            started.elapsed(),
        );
    }
    result
}

fn fetch_with_sources_detail(
    netease: Option<&str>,
    qq: Option<&str>,
    lrc: Option<&str>,
    track: &str,
    artist: &str,
    duration: f64,
) -> (Reply, bool) {
    let services = [netease, qq, lrc];
    let mut prepared = Vec::with_capacity(4);
    prepared.push((track.into(), artist.into()));
    if artist.trim().is_empty() {
        if let Some((a, b)) = split_title_artist(track) {
            prepared.push((a.clone(), b.clone()));
            prepared.push((b, a));
        }
    }
    if duration > 0.0 {
        let bare = bare_title(track);
        if bare != track.trim() {
            prepared.push((bare, artist.into()));
        }
    }
    let mut best = Err(FetchError::NotFound);
    for (index, (title, credit)) in prepared.into_iter().enumerate() {
        if index > 0 {
            trace(|| format!("兜底:{title} - {credit}"));
        }
        let loaders: [(&str, fn(&str, &str, &str, f64) -> Reply); 3] = [
            ("网易云", fetch_netease),
            ("QQ音乐", fetch_qqmusic),
            ("LRCLIB", fetch_from),
        ];
        let (mut transliterated, mut text, mut failure) = (None, None, None);
        for ((name, load), endpoint) in loaders.into_iter().zip(services) {
            let Some(endpoint) = endpoint else {
                continue;
            };
            let result = load(endpoint, &title, &credit, duration);
            let is_roman = result
                .as_ref()
                .is_ok_and(|lyrics| lyrics.synced && romanized(&title, lyrics));
            trace(|| {
                format!(
                    "{name}:{}{}",
                    outcome(result.as_ref()),
                    if is_roman { "(罗马音)" } else { "" }
                )
            });
            match result {
                Ok(song) if is_roman => {
                    transliterated.get_or_insert(song);
                }
                Ok(song) if song.synced => return (Ok(song), failure.is_some()),
                Ok(song) => {
                    text.get_or_insert(song);
                }
                Err(FetchError::NotFound) => {}
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }
        let uncertain = failure.is_some();
        let result = transliterated
            .or(text)
            .ok_or_else(|| failure.unwrap_or(FetchError::NotFound));
        if uncertain || result.as_ref().is_ok_and(|song| song.synced) {
            return (result, uncertain);
        }
        if best.is_err() {
            best = result;
        }
    }
    (best, false)
}

#[cfg(test)]
fn fetch_with_sources(
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    track: &str,
    artist: &str,
    duration: f64,
) -> Reply {
    fetch_with_sources_detail(a, b, c, track, artist, duration).0
}

#[test]
fn quality_lyrics_keep_brackets_in_the_actual_text() {
    let parsed = parse_lrc("[00:01.00]唱到[副歌]这里\n[00:02.00][00:03.00]下一句");
    assert_eq!(parsed.lines[0].text, "唱到[副歌]这里");
    assert_eq!(parsed.lines.len(), 3);
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/compat_v305/lyrics.rs"));
