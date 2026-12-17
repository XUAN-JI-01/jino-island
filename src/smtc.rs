//! Windows media sessions provide metadata, transport capabilities and timeline updates.
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
#[path = "apple_music.rs"]
mod apple_music;
mod artwork;
#[cfg(windows)]
#[path = "cover_search.rs"]
mod cover_search;
#[cfg(windows)]
#[path = "music_gaps.rs"]
mod music_gaps;
#[cfg(windows)]
#[path = "music_log.rs"]
pub(crate) mod music_log;
#[cfg(windows)]
#[path = "player_process.rs"]
pub(crate) mod player_process;
#[cfg(windows)]
#[path = "player_seek.rs"]
mod player_seek;
#[path = "public_players.rs"]
mod public_players;
pub(crate) fn is_cloud_music(source: &str) -> bool {
    public_players::netease(source)
}
use artwork::decode_artwork;
use artwork::ArtworkCache;
#[cfg(windows)]
mod player_clock;
mod netease;
mod poller;
#[cfg(test)]
use poller::{event_interval, idle_interval, publish_current, MediaMemory, PlaybackClock};
pub use poller::{spawn_poller, Poller, POLL_BACKGROUND, POLL_FAST, POLL_LYRICS};
mod transport;
#[cfg(test)]
use transport::seek_arrived;
pub use transport::{control, seek, ControlWorker, Transport};
#[cfg(windows)]
mod winrt;
#[cfg(windows)]
pub(crate) use winrt::MediaQueryError;
#[cfg(windows)]
use winrt::{artwork_result, init_winrt, media_result, media_result_in, try_init_winrt};
#[cfg(not(windows))]
fn init_winrt() {}
#[cfg(windows)]
mod events;
#[cfg(windows)]
use events::MediaEvents;
#[cfg(all(test, windows))]
use events::{register_media_events, EventToken};
#[cfg(windows)]
mod sessions;
#[cfg(windows)]
pub(crate) use sessions::diagnostic_sessions;
#[cfg(all(test, windows))]
use sessions::media_text;
#[cfg(windows)]
use sessions::query;

#[derive(Default, Copy, Clone, Debug, Eq, PartialEq)]
pub enum MediaKind {
    Music,
    Video,
    #[default]
    Unknown,
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum LyricFallback {
    AwaitingLine,
    Estimated,
}
/// Capabilities for the current track. Fallback signals are independent of SMTC.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Published {
    pub window_controls: bool,
    pub lyric_fallback: Option<LyricFallback>,
    pub status: bool,
    pub stopped: bool,
    pub timeline: bool,
    pub seek: bool,
    pub toggle: bool,
    pub previous: bool,
    pub next: bool,
    pub rate: f64,
    pub shuffle: Option<bool>,
    pub repeat: Option<bool>,
}
#[derive(Default, Clone, Debug)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source: String,
    pub song_id: Option<u64>,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub sampled_at: Option<std::time::Instant>,
    pub artwork: Option<Arc<eframe::egui::ColorImage>>,
    pub playback_type: MediaKind,
    pub published: Option<Published>,
    pub volume: Option<(u32, bool)>,
}
pub(crate) fn is_qqmusic(value: &str) -> bool {
    ["QQMusic.exe", "QQMusic", "Tencent.QQMusic"]
        .into_iter()
        .any(|n| n.eq_ignore_ascii_case(value))
}
pub(crate) fn player_label(source: &str) -> Option<&'static str> {
    public_players::label(source)
}
pub fn focus_player(source: &str) -> bool {
    #[cfg(windows)]
    {
        public_players::bring_to_front(source)
    }
    #[cfg(not(windows))]
    {
        let _ = source;
        false
    }
}
pub type Shared = Arc<Mutex<NowPlaying>>;
pub fn shared() -> Shared {
    Default::default()
}
impl NowPlaying {
    pub fn has_timeline(&self) -> bool {
        self.duration > 0.0
            && self.duration.is_finite()
            && self
                .published
                .is_none_or(|system| system.timeline && self.sampled_at.is_some())
    }
    pub fn status_known(&self) -> bool {
        self.published.is_none_or(|v| v.status)
    }
    pub fn can_seek(&self) -> bool {
        self.has_timeline() && self.published.is_none_or(|v| v.seek)
    }
    pub fn playback_rate(&self) -> f64 {
        self.published.map(|state| state.rate).unwrap_or(1.)
    }
    pub fn is_music(&self) -> bool {
        matches!(self.kind(), MediaKind::Music)
    }
    pub fn kind(&self) -> MediaKind {
        let name = self.title.trim();
        if name.is_empty() {
            return MediaKind::Unknown;
        }
        let title = name.to_lowercase();
        if self.playback_type == MediaKind::Video
            || [" - youtube", " - 抖音", "_哔哩哔哩_bilibili", " - 哔哩哔哩"]
                .iter()
                .any(|tail| title.ends_with(tail))
        {
            return MediaKind::Video;
        }
        let program = self.source.to_ascii_lowercase();
        let known = public_players::canonical(&program).is_some()
            || is_qqmusic(&program)
            || apple_music::is_source(&program)
            || ["spotify", "spotify.exe"].contains(&program.as_str());
        if known && self.playback_type == MediaKind::Music {
            return MediaKind::Music;
        }
        if ["chrome", "msedge", "firefox", "brave", "opera"]
            .iter()
            .any(|token| program.contains(token))
        {
            let album = self.album.trim().to_lowercase();
            if ["youtube", "bilibili", "抖音", "哔哩哔哩"].contains(&album.as_str()) {
                return MediaKind::Video;
            }
            if album.is_empty() {
                return MediaKind::Unknown;
            }
        }
        if self.artist.trim().is_empty() {
            MediaKind::Unknown
        } else {
            MediaKind::Music
        }
    }
}
fn media_rank(value: &NowPlaying) -> u8 {
    u8::from(!value.is_music()) * 2 + u8::from(!value.playing)
}
#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/smtc.rs"
));
