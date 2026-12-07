//! Delay metadata diagnostics until the system has had time to deliver the artwork and timeline.
use super::{MediaKind, NowPlaying};
use std::time::{Duration, Instant};

pub(crate) const SETTLE: Duration = Duration::from_secs(15);

pub(crate) fn origin(media: &NowPlaying) -> &'static str {
    match media.song_id {
        Some(_) => "播放器本地记录",
        None => "系统媒体会话",
    }
}

pub(crate) fn gaps(media: &NowPlaying) -> Vec<&'static str> {
    let title = media.title.to_ascii_lowercase();
    let program = [
        "电台", "广播", "fm", "radio", "podcast", "播客", "节目", "dj", "有声",
    ]
    .iter()
    .any(|word| title.contains(word));
    let kind = match (media.kind(), media.playback_type) {
        (MediaKind::Music, _) => None,
        (_, MediaKind::Video) => Some("类型为视频"),
        _ => Some("类型未标明"),
    };
    [
        media.artist.trim().is_empty().then_some("歌手"),
        (!media.duration.is_finite() || media.duration <= 0.0).then_some("时长"),
        media.artwork.is_none().then_some("封面"),
        kind,
        media.sampled_at.is_none().then_some("进度"),
        program.then_some("标题疑似节目名"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

struct Observation {
    source: String,
    title: String,
    artist: String,
    id: Option<u64>,
    due: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct Tracker(Option<Observation>);

impl Tracker {
    pub(crate) fn observe(&mut self, media: &NowPlaying, now: Instant) -> Option<String> {
        if media.title.trim().is_empty() {
            self.0 = None;
            return None;
        }
        let same = self.0.as_ref().is_some_and(|old| {
            old.title == media.title
                && old.artist == media.artist
                && old.source == media.source
                && old.id == media.song_id
        });
        if !same {
            self.0 = Some(Observation {
                source: media.source.clone(),
                title: media.title.clone(),
                artist: media.artist.clone(),
                id: media.song_id,
                due: Some(now + SETTLE),
            });
            return None;
        }
        let entry = self.0.as_mut()?;
        if !media.playing || now < entry.due? {
            return None;
        }
        entry.due = None;
        let missing = gaps(media);
        if missing.is_empty() {
            return None;
        }
        let mut context = media.source.clone();
        if media.is_music() {
            let creator = if media.artist.trim().is_empty() {
                "（无歌手）"
            } else {
                media.artist.as_str()
            };
            use std::fmt::Write;
            let _ = write!(context, " · {} - {creator}", media.title);
            if let Some(id) = media.song_id {
                let _ = write!(context, " ID={id}");
            }
        }
        Some(format!(
            "{context} · 来源 {} · 缺 {}",
            origin(media),
            missing.join("、")
        ))
    }
}

pub(crate) fn record(line: &str, source: &str) {
    if cfg!(test) {
        return;
    }
    let version = super::music_log::player_exe(source)
        .and_then(|name| {
            super::player_process::pids_named(name)
                .into_iter()
                .find_map(super::player_process::image_path)
                .map(|path| format!(" · {name} {}", super::music_log::file_version(&path)))
        })
        .unwrap_or_default();
    super::music_log::append("music-gaps.log", &format!("{line}{version}"));
}

#[cfg(test)]
mod tests {
    use super::*;
    fn song(title: &str, artist: &str) -> NowPlaying {
        NowPlaying {
            title: title.into(),
            artist: artist.into(),
            source: "qqmusic".into(),
            playing: true,
            duration: 200.0,
            playback_type: MediaKind::Music,
            sampled_at: Some(Instant::now()),
            artwork: Some(std::sync::Arc::new(eframe::egui::ColorImage::new(
                [1, 1],
                eframe::egui::Color32::RED,
            ))),
            ..Default::default()
        }
    }
    #[test]
    fn video_gap_report_omits_the_title_and_creator() {
        let mut media = song("会议回放", "演示账号");
        media.playback_type = MediaKind::Video;
        let mut tracker = Tracker::default();
        let start = Instant::now();
        tracker.observe(&media, start);
        let line = tracker.observe(&media, start + SETTLE).unwrap();
        assert!(line.contains("类型为视频"));
        assert!(!line.contains(&media.title) && !line.contains(&media.artist));
    }
    #[test]
    fn complete_songs_are_not_recorded_and_gaps_are_named() {
        assert!(gaps(&song("晴天", "周杰伦")).is_empty());
        let mut radio = song("周末音乐电台", "");
        radio.artwork = None;
        radio.duration = 0.0;
        assert_eq!(gaps(&radio), vec!["歌手", "时长", "封面", "标题疑似节目名"]);
    }
    #[test]
    fn each_song_is_judged_once_after_it_settles_while_playing() {
        let start = Instant::now();
        let mut tracker = Tracker::default();
        let mut media = song("晴天", "");
        assert!(tracker.observe(&media, start).is_none(), "刚换歌不判断");
        assert!(
            tracker
                .observe(&media, start + Duration::from_secs(5))
                .is_none(),
            "补全还没完成时不判断"
        );
        media.playing = false;
        assert!(
            tracker.observe(&media, start + SETTLE).is_none(),
            "暂停中不判断"
        );
        media.playing = true;
        let line = tracker.observe(&media, start + SETTLE).unwrap();
        assert!(
            line.contains("缺 歌手") && line.contains("来源 系统媒体会话"),
            "{line}"
        );
        assert!(
            tracker.observe(&media, start + SETTLE * 2).is_none(),
            "同一首只记一次"
        );
        let next = song("七里香", "周杰伦");
        assert!(tracker.observe(&next, start + SETTLE * 2).is_none());
        assert!(
            tracker.observe(&next, start + SETTLE * 3).is_none(),
            "信息齐全的歌不记"
        );
        assert!(tracker
            .observe(&NowPlaying::default(), start + SETTLE * 3)
            .is_none());
    }
}
