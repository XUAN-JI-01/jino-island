use super::{
    apple_music, artwork_result, media_rank, media_result, media_result_in, music_log,
    public_players, try_init_winrt, ArtworkCache, MediaEvents, MediaKind, MediaQueryError,
    NowPlaying, Published,
};
use std::{sync::atomic::Ordering, time::Instant};
use windows::{
    core::{Interface, HSTRING},
    Media::{
        Control::{
            GlobalSystemMediaTransportControlsSession as Session,
            GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionMediaProperties as Props,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
        },
        MediaPlaybackType as Kind,
    },
    Storage::Streams::DataReader,
};

pub(super) fn filetime() -> i64 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    ((u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)) as i64
}
pub(super) struct Timeline {
    pub(super) start: i64,
    pub(super) position: f64,
    pub(super) duration: f64,
}
pub(super) fn timeline(session: &Session, playing: bool, rate: f64) -> Option<Timeline> {
    read_time(session, playing, rate, false).0
}

// A CloudMusic session may publish useful fields independently. Keep partial
// data outside Timeline so a missing timestamp can never enable seeking.
fn read_time(
    session: &Session,
    playing: bool,
    rate: f64,
    cloud: bool,
) -> (Option<Timeline>, f64, f64) {
    let Ok(fields) = session.GetTimelineProperties() else {
        return Default::default();
    };
    let start=fields.StartTime().ok().map(|t|t.Duration);
    let end=fields.EndTime().ok().map(|t|t.Duration);
    let position = fields.Position().ok().map(|t| t.Duration);
    let updated = fields
        .LastUpdatedTime()
        .ok()
        .map(|t| t.UniversalTime)
        .unwrap_or_default();
    let now = filetime();
    let (Some(start),Some(end))=(start,end) else{
        // Missing EndTime is common on partial sessions. Keep a moving
        // position for the read-only clock, never promote it to Timeline.
        if cloud && start==Some(0) && end.is_none(){
            let (raw,span)=cloud_parts(0,0,position,updated);
            return (None,raw,span);
        }
        return Default::default();
    };
    let time = position
        .and_then(|pos| public_players::clock(pos, start, end, updated, now, playing, rate))
        .map(|(position, duration)| Timeline {
            start,
            position,
            duration,
        });
    if time.is_none() && cloud {
        let (raw, span) = cloud_parts(start, end, position, updated);
        (None, raw, span)
    } else {
        (time, 0., 0.)
    }
}

fn cloud_parts(start: i64, end: i64, pos: Option<i64>, updated: i64) -> (f64, f64) {
    const SECOND: i64 = 10_000_000;
    // CloudMusic may leave both bounds at zero while Position moves.
    // These samples are only candidates for the read-only lyric clock.
    let span = match end.checked_sub(start) {
        Some(v) if (SECOND..=86400 * SECOND).contains(&v) => v,
        Some(0) if start == 0 => 0,
        _ => return (0., 0.),
    };
    let limit = if span == 0 { 86400 * SECOND } else { span };
    let raw = pos
        .and_then(|v| v.checked_sub(start))
        .filter(|v| (updated == 0 || span == 0) && (1..limit).contains(v))
        .unwrap_or(0);
    (raw as f64 / SECOND as f64, span as f64 / SECOND as f64)
}

fn prefer(track: &NowPlaying, old: &NowPlaying) -> bool {
    media_rank(track) < media_rank(old)
        || (media_rank(track) == media_rank(old)
            && track.has_timeline()
            && !old.has_timeline()
            && public_players::netease(&track.source)
            && public_players::netease(&old.source)
            && track.title == old.title
            && track.artist == old.artist
            && track.album == old.album)
}

#[cfg(test)]
#[test]
fn netease_partial_session_is_bounded_and_matching_timeline_wins() {
    const S: i64 = 10_000_000;
    assert_eq!(cloud_parts(2 * S, 202 * S, Some(15 * S), 0), (13., 200.));
    assert_eq!(cloud_parts(0, 200 * S, Some(15 * S), 1), (0., 200.));
    assert_eq!(cloud_parts(0, 200 * S, Some(500 * S), 0), (0., 200.));
    assert_eq!(cloud_parts(0, 0, Some(15 * S), 0), (15., 0.));
    assert_eq!(cloud_parts(0, 0, Some(i64::MAX), 0), (0., 0.));
    assert_eq!(cloud_parts(0, 0, Some(-1), 0), (0., 0.));
    assert_eq!(cloud_parts(i64::MIN, i64::MAX, None, 0), (0., 0.));
    let old = NowPlaying {
        source: "cloudmusic.exe".into(),
        title: "A".into(),
        playing: true,
        ..Default::default()
    };
    let mut next = NowPlaying {
        duration: 200.,
        ..old.clone()
    };
    assert!(prefer(&next, &old));
    next.title = "B".into();
    assert!(!prefer(&next, &old));
}

pub(super) fn media_text(input: windows::core::Result<HSTRING>) -> Option<String> {
    let text = input.unwrap_or_default();
    if text.len() <= 4096 {
        return Some(text.to_string());
    }
    crate::resources::REJECTED_DATA.fetch_add(1, Ordering::Relaxed);
    None
}
fn read_cover(props: &Props) -> Option<Vec<u8>> {
    let source = artwork_result(|| props.Thumbnail()?.OpenReadAsync())?;
    let length = u32::try_from(source.Size().ok()?)
        .ok()
        .filter(|s| (1..=8_388_608).contains(s))?;
    let input = source.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    if artwork_result::<u32>(|| reader.LoadAsync(length)?.cast())? != length {
        return None;
    }
    let mut output = vec![0; length as usize];
    reader.ReadBytes(&mut output).ok()?;
    Some(output)
}
pub(super) fn session_by_id(id: &str) -> Option<Session> {
    let manager = media_result(Manager::RequestAsync)?;
    manager.GetSessions().ok()?.into_iter().find(|s| {
        s.SourceAppUserModelId()
            .ok()
            .is_some_and(|v| v.to_string().eq_ignore_ascii_case(id))
    })
}
pub(super) fn current_status(session: &Session) -> Option<Status> {
    session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()
}
fn read_session(session: &Session, cache: &mut ArtworkCache) -> Option<NowPlaying> {
    let source = media_text(session.SourceAppUserModelId())?;
    let details = media_result(|| session.TryGetMediaPropertiesAsync());
    let text = |field: fn(&Props) -> windows::core::Result<HSTRING>| {
        details
            .as_ref()
            .and_then(|p| media_text(field(p)))
            .unwrap_or_default()
    };
    let mut title = text(Props::Title);
    if title.trim().is_empty() {
        public_players::canonical(&source)?;
        cache.captions.refresh();
        title = cache.captions.title(&source)?.to_owned();
    }
    let info = session.GetPlaybackInfo().ok();
    let state = info.as_ref().and_then(|i| i.PlaybackStatus().ok());
    let cloud = public_players::netease(&source);
    let speed = info
        .as_ref()
        .and_then(|i| i.PlaybackRate().ok()?.Value().ok())
        .filter(|v| !cloud || (v.is_finite() && *v > 0.))
        .unwrap_or(1.);
    let controls = info.as_ref().and_then(|i| i.Controls().ok());
    let flag = |get: fn(
        &windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackControls,
    ) -> windows::core::Result<bool>| {
        controls.as_ref().is_some_and(|c| get(c).unwrap_or(false))
    };
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackControls as Buttons;
    let playing = state == Some(Status::Playing);
    let (clock, raw, span) = read_time(session, playing, speed, cloud);
    let toggle = flag(Buttons::IsPlayPauseToggleEnabled)
        || (cloud && match state {
            Some(Status::Playing) => flag(Buttons::IsPauseEnabled),
            Some(Status::Paused | Status::Stopped) => flag(Buttons::IsPlayEnabled),
            _ => false,
        });
    let window_controls = cloud && !toggle && !flag(Buttons::IsPreviousEnabled)
        && !flag(Buttons::IsNextEnabled) && {
            cache.captions.refresh();
            cache.captions.title(&source).is_some()
        };
    let published = Published {
        window_controls,
        lyric_fallback: None,
        status: matches!(
            state,
            Some(Status::Playing | Status::Paused | Status::Stopped)
        ),
        stopped: state == Some(Status::Stopped),
        timeline: clock.is_some(),
        toggle,
        seek: flag(Buttons::IsPlaybackPositionEnabled)
            || super::is_qqmusic(&source)
            || apple_music::is_source(&source),
        previous: flag(Buttons::IsPreviousEnabled),
        next: flag(Buttons::IsNextEnabled),
        rate: speed,
        shuffle: info.as_ref().and_then(|i| i.IsShuffleActive().ok()?.Value().ok()),
        repeat: info.as_ref().and_then(|i| i.AutoRepeatMode().ok()?.Value().ok())
            .map(|v| v != windows::Media::MediaPlaybackAutoRepeatMode::None),
    };
    let reported = info
        .as_ref()
        .and_then(|i| i.PlaybackType().ok()?.Value().ok());
    let declared = details
        .as_ref()
        .and_then(|p| p.PlaybackType().ok()?.Value().ok());
    let playback_type = match (reported, declared.or(reported)) {
        (Some(Kind::Video), _) | (_, Some(Kind::Video)) => MediaKind::Video,
        (_, Some(Kind::Music)) => MediaKind::Music,
        _ if public_players::canonical(&source).is_some() => MediaKind::Music,
        _ => MediaKind::Unknown,
    };
    let mut artist = text(Props::Artist);
    if cloud && artist.is_empty() {
        if let Some(parts) = crate::lyrics::split_title_artist(&title) {
            (title, artist) = parts;
        }
    }
    let mut album = text(Props::AlbumTitle);
    if apple_music::is_source(&source) {
        (artist, album) = apple_music::metadata(artist, album);
    }
    let (position, duration, sampled_at) = clock
        .map(|t| (t.position, t.duration, Some(Instant::now())))
        .unwrap_or((raw, span, None));
    Some(NowPlaying {
        source,
        title,
        artist,
        album,
        playing,
        published: Some(published),
        position,
        duration,
        sampled_at,
        playback_type,
        ..Default::default()
    })
}
fn scan(cache: &mut ArtworkCache) -> Result<Option<NowPlaying>, ()> {
    if cache.manager.is_none() {
        cache.manager = media_result(Manager::RequestAsync);
    }
    let api = cache.manager.clone().ok_or(())?;
    let Ok(all) = api.GetSessions() else {
        cache.events.take();
        cache.manager.take();
        return Err(());
    };
    let mut candidates = Vec::new();
    if let Ok(selected) = api.GetCurrentSession() {
        candidates.push(selected);
    }
    for next in all {
        if !candidates.contains(&next) {
            candidates.push(next);
        }
    }
    cache
        .events
        .get_or_insert_with(MediaEvents::new)
        .sync(&api, &candidates);
    if candidates.is_empty() {
        return Ok(None);
    }
    let prior = cache.system.as_ref().map(|s| s.0.source.clone());
    let mut incomplete = false;
    let mut best: Option<(Session, NowPlaying)> = None;
    for candidate in candidates {
        if let Some(track) = read_session(&candidate, cache) {
            if best
                .as_ref()
                .is_none_or(|(_, old)| prefer(&track, old))
            {
                best = Some((candidate, track));
            }
        } else if prior.as_deref().is_some_and(|old| {
            candidate
                .SourceAppUserModelId()
                .ok()
                .is_some_and(|id| id.to_string() == old)
        }) {
            incomplete = true;
        }
    }
    let (session, mut chosen) = best.ok_or(())?;
    if incomplete && media_rank(&chosen) > 0 {
        return Err(());
    }
    music_log::player(&chosen.source);
    // Length prefixes keep distinct songs distinct even when a title contains a separator.
    let mut key = String::new();
    for part in [&chosen.source, &chosen.title, &chosen.artist, &chosen.album] {
        use std::fmt::Write;
        let _ = write!(key, "{}-{part}", part.len());
    }
    let title = chosen.title.clone();
    chosen.artwork = cache.poll(key, move || {
        let details = artwork_result(|| session.TryGetMediaPropertiesAsync())?;
        if media_text(details.Title())? != title {
            return None;
        }
        read_cover(&details)
    });
    Ok(Some(chosen))
}
pub(super) fn query(cache: &mut ArtworkCache) -> Option<NowPlaying> {
    let result = scan(cache);
    cache.system_result(result, Instant::now())
}
pub(crate) fn diagnostic_sessions() -> Result<Vec<serde_json::Value>, MediaQueryError> {
    let _apt = try_init_winrt().map_err(|e| MediaQueryError::windows("CoIncrementMTAUsage", e))?;
    let manager = media_result_in(&crate::resources::ASYNC, Manager::RequestAsync)
        .map_err(|e| e.in_operation("RequestAsync"))?;
    let list = manager
        .GetSessions()
        .map_err(|e| MediaQueryError::windows("GetSessions", e))?;
    let count = list
        .Size()
        .map_err(|e| MediaQueryError::windows("GetSessions.Size", e))?;
    let mut result = Vec::with_capacity(count as usize);
    for i in 0..count {
        let session = list
            .GetAt(i)
            .map_err(|e| MediaQueryError::windows("GetSessions.GetAt", e))?;
        let source = session.SourceAppUserModelId().ok().map(|s| s.to_string());
        let info = session.GetPlaybackInfo().ok();
        let state = info
            .as_ref()
            .and_then(|p| p.PlaybackStatus().ok())
            .map(|s| match s {
                Status::Playing => "Playing",
                Status::Paused => "Paused",
                Status::Changing => "Changing",
                Status::Stopped => "Stopped",
                Status::Opened => "Opened",
                Status::Closed => "Closed",
                _ => "Unknown",
            });
        let kind = info
            .and_then(|p| p.PlaybackType().ok()?.Value().ok())
            .map(|t| match t {
                Kind::Music => "Music",
                Kind::Video => "Video",
                Kind::Image => "Image",
                _ => "Unknown",
            });
        let fields = session.GetTimelineProperties().ok();
        let start = fields.as_ref().and_then(|t| t.StartTime().ok()).map(|t| t.Duration);
        let end = fields.as_ref().and_then(|t| t.EndTime().ok()).map(|t| t.Duration);
        let pos = fields.as_ref().and_then(|t| t.Position().ok()).map(|t| t.Duration);
        let stamp = fields.as_ref().and_then(|t| t.LastUpdatedTime().ok()).map(|t| t.UniversalTime);
        let duration = start.zip(end).is_some_and(|(a,b)| b>a);
        let valid_pos = start.zip(end).zip(pos).is_some_and(|((a,b),p)| b>a && (a..=b).contains(&p));
        let meta = media_result_in(&crate::resources::ASYNC, || {
            session.TryGetMediaPropertiesAsync()
        });
        let has = |field: fn(&Props) -> windows::core::Result<HSTRING>| {
            meta.as_ref()
                .ok()
                .and_then(|p| field(p).ok())
                .is_some_and(|s| !s.is_empty())
        };
        let mut row = serde_json::json!({"Source":source,"Status":state,"Type":kind,"HasDuration":duration,"HasTitle":has(Props::Title),"HasArtist":has(Props::Artist),"HasAlbum":has(Props::AlbumTitle),"HasThumbnail":meta.as_ref().is_ok_and(|p|p.Thumbnail().is_ok())});
        row["HasPositivePosition"] = pos.is_some_and(|p| p > 0).into();
        row["PositionInRange"] = valid_pos.into();
        row["HasUpdateTime"] = stamp.is_some_and(|t| t>116444736000000000).into();
        if let Err(error) = meta {
            row["PropertiesQueryError"] = error.in_operation("TryGetMediaPropertiesAsync").json();
        }
        result.push(row);
    }
    Ok(result)
}
