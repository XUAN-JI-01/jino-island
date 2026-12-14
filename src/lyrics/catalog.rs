use super::{
    from_plain, identity, lyrics_from_text, normalized, parse_lrc, romanized, song_identity,
    FetchError, Lyrics, MAX_TEXT,
};
use serde_json::Value;
use std::{io::Read, time::Duration};

type Reply = Result<Lyrics, FetchError>;
pub(super) fn urlencode(text: &str) -> String {
    const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            encoded.push(char::from(b));
        } else {
            encoded.push('%');
            encoded.push(char::from(DIGITS[(b >> 4) as usize]));
            encoded.push(char::from(DIGITS[(b & 15) as usize]));
        }
    }
    encoded
}

pub(super) fn request_json(url: &str, referer: &str) -> Result<Value, FetchError> {
    download(url, referer, false)
}
pub(super) fn download(url: &str, referer: &str, retry: bool) -> Result<Value, FetchError> {
    let request = ureq::get(url)
        .timeout(Duration::from_secs(5))
        .set("Accept", "application/json")
        .set("Referer", referer)
        .set(
            "User-Agent",
            concat!("JinoIsland/", env!("CARGO_PKG_VERSION"), " (Windows)"),
        );
    let first = request.clone().call();
    let repeat = retry
        && matches!(
            &first,
            Err(ureq::Error::Transport(_) | ureq::Error::Status(408 | 500 | 502 | 503 | 504, _))
        );
    let reply = if repeat {
        std::thread::sleep(Duration::from_millis(200));
        request.call()
    } else {
        first
    };
    let mut stream = reply
        .map_err(|e| FetchError::Unavailable(e.to_string()))?
        .into_reader()
        .take((2 * MAX_TEXT + 1) as u64);
    let mut bytes = Vec::new();
    stream
        .read_to_end(&mut bytes)
        .map_err(|e| FetchError::InvalidResponse(e.to_string()))?;
    if bytes.len() > 2 * MAX_TEXT {
        super::format::reject();
        return Err(FetchError::InvalidResponse("歌词响应超过大小上限".into()));
    }
    serde_json::from_slice(&bytes).map_err(|e| FetchError::InvalidResponse(e.to_string()))
}

#[derive(Clone, Copy)]
enum Schema {
    Netease,
    Qq,
}

fn candidates<'a>(
    rows: &'a [Value],
    title: &str,
    artist: &str,
    duration: f64,
    schema: Schema,
) -> Vec<&'a Value> {
    let query = song_identity(title, artist);
    let allow = identity::allow_extra(title);
    let exact_title = normalized(title);
    let mut scored = Vec::new();
    for row in rows {
        let (name, singers, seconds) = match schema {
            Schema::Netease => (
                row["name"].as_str(),
                row["artists"].as_array().or_else(|| row["ar"].as_array()),
                row["duration"]
                    .as_f64()
                    .or_else(|| row["dt"].as_f64())
                    .unwrap_or(0.0)
                    / 1000.0,
            ),
            Schema::Qq => (
                row["songname"].as_str(),
                row["singer"].as_array(),
                row["interval"].as_f64().unwrap_or(0.0),
            ),
        };
        let valid_id = match schema {
            Schema::Netease => row["id"].as_u64().is_some(),
            Schema::Qq => row["songmid"]
                .as_str()
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric())),
        };
        if !valid_id {
            continue;
        }
        let (Some(name), Some(singers)) = (name, singers) else {
            continue;
        };
        let distance = if duration > 0.0 {
            (duration - seconds).abs()
        } else {
            0.0
        };
        if distance > 10.0_f64.max(duration * 0.03) {
            continue;
        }
        let credits = singers
            .iter()
            .filter_map(|s| s["name"].as_str())
            .collect::<Vec<_>>()
            .join("/");
        if let Some(tier) = identity::match_tier(&query, name, &credits, allow) {
            scored.push((tier, normalized(name) != exact_title, distance, row));
        }
    }
    scored.sort_by(|a, b| {
        (a.0, a.1)
            .cmp(&(b.0, b.1))
            .then_with(|| a.2.total_cmp(&b.2))
    });
    let tier = scored.first().map(|r| r.0);
    scored
        .into_iter()
        .take_while(|r| Some(r.0) == tier)
        .take(3)
        .map(|r| r.3)
        .collect()
}

pub(super) fn netease_candidates(
    rows: &[Value],
    title: &str,
    artist: &str,
    duration: f64,
) -> Vec<u64> {
    candidates(rows, title, artist, duration, Schema::Netease)
        .into_iter()
        .filter_map(|entry| entry["id"].as_u64())
        .collect()
}
pub(super) fn qq_candidates(
    rows: &[Value],
    title: &str,
    artist: &str,
    duration: f64,
) -> Vec<String> {
    candidates(rows, title, artist, duration, Schema::Qq)
        .into_iter()
        .filter_map(|entry| entry["songmid"].as_str().map(str::to_owned))
        .collect()
}

fn load_recordings<I, T>(ids: I, mut load: impl FnMut(T) -> Reply) -> Reply
where
    I: IntoIterator<Item = T>,
{
    let mut fallback = None;
    let mut failure = FetchError::NotFound;
    for id in ids {
        match load(id) {
            Ok(lyrics) if lyrics.synced => return Ok(lyrics),
            Ok(lyrics) => {
                fallback.get_or_insert(lyrics);
            }
            Err(FetchError::NotFound) => {}
            Err(error) => failure = error,
        }
    }
    fallback.ok_or(failure)
}

// Reuse the search response already needed by the lyric request. Artwork,
// approximate matches and the final lyric timestamp cannot identify a runtime.
fn recording_seconds(rows: &[Value], title: &str, artist: &str, id: u64) -> Option<f64> {
    if artist.trim().is_empty() {
        return None;
    }
    let mut matched = None;
    let mut span: Option<f64> = None;
    for row in rows {
        let Some(name) = row["name"]
            .as_str()
            .filter(|n| normalized(n) == normalized(title))
        else {
            continue;
        };
        let Some(artists) = row["artists"].as_array().or_else(|| row["ar"].as_array()) else {
            continue;
        };
        let singers = artists
            .iter()
            .filter_map(|a| a["name"].as_str())
            .collect::<Vec<_>>()
            .join("/");
        if singers.is_empty() || !identity::same_song(title, artist, name, &singers) {
            continue;
        }
        let secs = row["duration"].as_f64().or_else(|| row["dt"].as_f64())? / 1000.;
        if !(1.0..=86400.).contains(&secs) || span.is_some_and(|s| (s - secs).abs() > 1.) {
            return None;
        }
        span = Some(secs);
        if row["id"].as_u64() == Some(id) {
            matched = Some(secs);
        }
    }
    matched
}

#[cfg(test)]
#[test]
fn netease_duration_requires_an_unambiguous_recording() {
    let mut rows = vec![serde_json::json!({"id":7,"name":"Song","ar":[{"name":"A"}],"dt":184500})];
    assert_eq!(recording_seconds(&rows, "Song", "A", 7), Some(184.5));
    assert_eq!(recording_seconds(&rows, "Song", "B", 7), None);
    assert_eq!(recording_seconds(&rows, "Song", "A", 8), None);
    rows.push(serde_json::json!({"id":8,"name":"Song","artists":[{"name":"A"}],"duration":174000}));
    assert_eq!(recording_seconds(&rows, "Song", "A", 7), None);
}

pub(super) fn fetch_netease(base: &str, title: &str, artist: &str, duration: f64) -> Reply {
    let (song, performer) = identity::terms(title, artist);
    for (i, keywords) in [format!("{song} {performer}"), song]
        .into_iter()
        .enumerate()
    {
        let url = format!(
            "{base}/api/search/get/web?s={}&type=1&limit=30",
            urlencode(&keywords)
        );
        let response = match request_json(&url, base) {
            Ok(value) if value["code"].as_i64() == Some(200) => value,
            _ if i > 0 => break,
            Ok(_) => return Err(FetchError::Unavailable("网易云搜索未成功".into())),
            Err(error) => return Err(error),
        };
        let Some(rows) = response.pointer("/result/songs").and_then(Value::as_array) else {
            continue;
        };
        let ids = netease_candidates(rows, title, artist, duration);
        if !ids.is_empty() {
            return load_recordings(ids, |id| {
                let mut lyrics = fetch_netease_song(base, id)?;
                if lyrics.synced && duration <= 0. {
                    lyrics.recording_seconds =
                        recording_seconds(rows, title, artist, id).filter(|secs| {
                            lyrics.lines.last().is_some_and(|l| f64::from(l.t) <= *secs)
                        });
                }
                Ok(lyrics)
            });
        }
    }
    Err(FetchError::NotFound)
}

pub(super) fn fetch_netease_song(base: &str, id: u64) -> Reply {
    let response = request_json(
        &format!("{base}/api/song/lyric?id={id}&lv=-1&kv=-1&tv=-1"),
        base,
    )?;
    if response["code"].as_u64() != Some(200) {
        return Err(FetchError::Unavailable("网易云取词未成功".into()));
    }
    if ["nolyric", "uncollected"]
        .into_iter()
        .any(|field| response[field].as_bool() == Some(true))
    {
        return Err(FetchError::NotFound);
    }
    response
        .pointer("/lrc/lyric")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(lyrics_from_text)
        .ok_or(FetchError::NotFound)
}

pub(super) fn fetch_qqmusic(base: &str, title: &str, artist: &str, duration: f64) -> Reply {
    if title.trim().is_empty() || artist.trim().is_empty() {
        return Err(FetchError::IncompleteMetadata);
    }
    let (song, performer) = identity::terms(title, artist);
    let terms = urlencode(&format!("{song} {performer}"));
    let site = "https://y.qq.com/";
    let response = download(
        &format!("{base}/soso/fcgi-bin/client_search_cp?w={terms}&format=json&p=1&n=12"),
        site,
        true,
    )?;
    if response["code"].as_i64() != Some(0) {
        return Err(FetchError::Unavailable("QQ 音乐搜索未成功".into()));
    }
    let rows = response
        .pointer("/data/song/list")
        .and_then(Value::as_array)
        .ok_or_else(|| FetchError::InvalidResponse("QQ 音乐未返回歌曲列表".into()))?;
    load_recordings(qq_candidates(rows, title, artist, duration), |id| {
        let result = download(
            &format!(
                "{base}/lyric/fcgi-bin/fcg_query_lyric_new.fcg?songmid={id}&format=json&nobase64=1"
            ),
            site,
            true,
        )?;
        if result["code"].as_i64() != Some(0) {
            return Err(FetchError::Unavailable("QQ 音乐取词未成功".into()));
        }
        result["lyric"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(lyrics_from_text)
            .ok_or(FetchError::NotFound)
    })
}

pub(super) fn lyrics_from_items(items: &[Value], title: &str, duration: f64) -> Reply {
    let mut best: Option<(u8, f64, Lyrics)> = None;
    for row in items {
        let seconds = row["duration"].as_f64().unwrap_or_default();
        let distance = if duration > 0.0 {
            (seconds - duration).abs()
        } else {
            0.0
        };
        if duration > 0.0 && seconds > 0.0 && distance > 10.0_f64.max(duration * 0.03) {
            continue;
        }
        let candidate = row["syncedLyrics"]
            .as_str()
            .map(parse_lrc)
            .filter(|l| l.synced)
            .or_else(|| {
                row["plainLyrics"]
                    .as_str()
                    .filter(|body| !body.trim().is_empty())
                    .map(from_plain)
            });
        let Some(lyrics) = candidate else {
            continue;
        };
        let priority = if !lyrics.synced {
            2
        } else {
            u8::from(romanized(title, &lyrics))
        };
        if best
            .as_ref()
            .is_none_or(|(old, delta, _)| priority < *old || priority == *old && distance < *delta)
        {
            best = Some((priority, distance, lyrics));
        }
    }
    best.map(|(_, _, lyrics)| lyrics)
        .ok_or(FetchError::NotFound)
}

pub(super) fn fetch_from(base: &str, title: &str, artist: &str, duration: f64) -> Reply {
    if title.trim().is_empty() {
        return Err(FetchError::NotFound);
    }
    let (song, performer) = identity::terms(title, artist);
    let request = format!(
        "{base}/api/search?track_name={}&artist_name={}",
        urlencode(&song),
        urlencode(&performer)
    );
    let Value::Array(rows) = request_json(&request, base)? else {
        return Err(FetchError::InvalidResponse("预期歌词列表".into()));
    };
    let identity = song_identity(title, artist);
    lyrics_from_items(&lrclib_matches(rows, title, &identity), title, duration)
}

pub(super) fn lrclib_matches(
    rows: Vec<Value>,
    title: &str,
    identity: &(String, Vec<String>),
) -> Vec<Value> {
    let allow = identity::allow_extra(title);
    let mut exact = Vec::new();
    let mut lead = Vec::new();
    for row in rows {
        let (Some(song), Some(credit)) = (row["trackName"].as_str(), row["artistName"].as_str())
        else {
            continue;
        };
        match identity::match_tier(identity, song, credit, allow) {
            Some(false) => exact.push(row),
            Some(true) if exact.is_empty() => lead.push(row),
            _ => {}
        }
    }
    if exact.is_empty() {
        lead
    } else {
        exact
    }
}
