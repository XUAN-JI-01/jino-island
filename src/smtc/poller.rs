#[cfg(windows)]
use super::{cover_search, music_gaps, query, MediaEvents};
use super::{init_winrt, ArtworkCache, MediaKind, NowPlaying, Shared};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct PlaybackClock {
    identity: [String; 4],
    id: Option<u64>,
    last: Option<(f64, Instant)>,
}
impl PlaybackClock {
    pub(super) fn update(&mut self, media: &mut NowPlaying) {
        let stamp = media
            .sampled_at
            .filter(|_| media.playing && media.is_music());
        let Some(stamp) = stamp else {
            self.last = None;
            return;
        };
        let names = [&media.source, &media.title, &media.artist, &media.album];
        if self.id == media.song_id && self.identity.iter().zip(names).all(|(a, b)| a == b) {
            if let Some((position, anchor)) = self.last {
                if media.position == position {
                    media.sampled_at = Some(anchor);
                    return;
                }
            }
        } else {
            for (slot, value) in self.identity.iter_mut().zip(names) {
                slot.clone_from(value);
            }
            self.id = media.song_id;
        }
        self.last = Some((media.position, stamp));
    }
}
#[derive(Default)]
pub(super) struct MediaMemory {
    pub(super) last: Option<(NowPlaying, Instant)>,
}
impl MediaMemory {
    pub(super) fn update(&mut self, now_playing: &mut NowPlaying, now: Instant) {
        if now_playing.playback_type == MediaKind::Video {
            self.last = None;
            return;
        }
        if self.last.as_ref().is_some_and(|(_, stamp)| {
            now.saturating_duration_since(*stamp) > Duration::from_secs(2)
        }) {
            self.last = None;
        }
        if now_playing.title.trim().is_empty() {
            if let Some((old, _)) = &self.last {
                if now_playing.published.is_none()
                    && (now_playing.source.is_empty() || now_playing.source == old.source)
                {
                    now_playing.clone_from(old);
                    return;
                }
            }
            self.last = None;
            return;
        }
        let complete = !now_playing.artist.trim().is_empty() && now_playing.duration > 0.;
        if let Some((saved, _)) = &self.last {
            let same = now_playing.source == saved.source
                && now_playing.title == saved.title
                && !now_playing
                    .song_id
                    .zip(saved.song_id)
                    .is_some_and(|(a, b)| a != b)
                && (now_playing.artist == saved.artist
                    || now_playing.artist.trim().is_empty()
                    || crate::lyrics::artist_set(&now_playing.artist)
                        == crate::lyrics::artist_set(&saved.artist));
            if same {
                if now_playing.artist.trim().is_empty() {
                    now_playing.artist.clone_from(&saved.artist);
                }
                now_playing.song_id = now_playing.song_id.or(saved.song_id);
                if now_playing.published.is_none() && now_playing.duration <= 0. {
                    now_playing.duration = saved.duration;
                }
                if now_playing.duration > 0. && (now_playing.duration - saved.duration).abs() <= 1.
                {
                    now_playing.duration = saved.duration;
                }
            } else {
                self.last = None;
            }
        }
        if complete {
            self.last = Some((now_playing.clone(), now));
        }
    }
}
pub const POLL_FAST: Duration = Duration::from_millis(250);
pub const POLL_LYRICS: Duration = Duration::from_millis(500);
pub const POLL_BACKGROUND: Duration = Duration::from_secs(1);
pub(super) fn idle_interval(requested: u32) -> u32 {
    requested.saturating_mul(4).clamp(1000, 2000)
}
pub(super) fn event_interval(ms: u32, idle: bool, _source: &str) -> u32 {
    if idle {
        3000
    } else {
        ms.max(1000)
    }
}
pub(super) fn publish_current(target: &Shared, next: NowPlaying, stopped: &AtomicBool) -> bool {
    let Ok(mut old) = target.lock() else {
        return false;
    };
    if stopped.load(Ordering::Acquire) {
        return false;
    }
    let same_cover = match (&old.artwork, &next.artwork) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    };
    let dirty = !same_cover
        || old.title != next.title
        || old.artist != next.artist
        || old.album != next.album
        || old.source != next.source
        || old.song_id != next.song_id
        || old.playing != next.playing
        || old.playback_type != next.playback_type
        || old.duration != next.duration
        || old.volume != next.volume
        || old.published != next.published
        || old.sampled_at.is_some() != next.sampled_at.is_some()
        || (!next.playing && old.position != next.position);
    *old = next;
    dirty
}
#[derive(Default)]
struct Sampler {
    artwork: ArtworkCache,
    clock: PlaybackClock,
    lyrics: super::netease::Continuity,
    memory: MediaMemory,
    selected: String,
    volume: crate::music_volume::Reader,
    #[cfg(windows)]
    cloud_activity: crate::music_volume::Reader,
    #[cfg(windows)]
    fallback: cover_search::CoverSearch,
    #[cfg(windows)]
    gaps: music_gaps::Tracker,
    #[cfg(windows)]
    player_clock: super::player_clock::Reader,
}
impl Sampler {
    fn sample(&mut self) -> NowPlaying {
        #[cfg(windows)]
        let result = {
            let reported = query(&mut self.artwork);
            if reported.as_ref().is_some_and(|m| m.is_music()
                && (m.playing || super::public_players::netease(&m.source))) {
                reported
            } else {
                let captions = &mut self.artwork.captions;
                captions.refresh();
                let paused_player = reported.as_ref().is_some_and(NowPlaying::is_music);
                // A paused session from a different app must not mask a playing
                // tray client. Require audio from CloudMusic itself to overrule it.
                let competing = paused_player || captions.title(&self.selected).is_some()
                    && !super::public_players::netease(&self.selected);
                if competing && captions.title("cloudmusic.exe").is_some() {
                    self.cloud_activity.poll("cloudmusic.exe", true);
                    if self.cloud_activity.recent_sound(Instant::now()) {
                        captions.fallback("cloudmusic.exe")
                    } else if paused_player {
                        reported
                    } else {
                        captions.fallback(&self.selected).or(reported)
                    }
                } else if paused_player {
                    reported
                } else {
                    self.cloud_activity = Default::default();
                    captions.fallback(&self.selected).or(reported)
                }
            }
        };
        #[cfg(not(windows))]
        let result: Option<NowPlaying> = None;
        let mut media = result.unwrap_or_default();
        let now = Instant::now();
        self.memory.update(&mut media, now);
        let check_sound = !media.status_known() && media.is_music()
            && super::public_players::canonical(&media.source).is_some();
        media.volume = self.volume.poll(&media.source, check_sound);
        #[cfg(windows)]
        self.player_clock.update(&mut media, now, self.volume.recent_sound(now));
        self.clock.update(&mut media);
        self.lyrics.update(&mut media, now);
        if !media.source.is_empty() {
            self.selected.clone_from(&media.source);
        }
        #[cfg(windows)]
        {
            if media.artwork.is_none() {
                media.artwork = self.fallback.fill(&media, now);
            }
            if let Some(description) = self.gaps.observe(&media, now) {
                music_gaps::record(&description, &media.source);
            }
        }
        media
    }
    fn delay(&self, idle: bool, requested: u32) -> Duration {
        #[cfg(windows)]
        let listening = self
            .artwork
            .events
            .as_ref()
            .is_some_and(MediaEvents::active);
        #[cfg(not(windows))]
        let listening = false;
        let ms = match (listening, idle) {
            (true, _) => event_interval(requested, idle, &self.selected),
            (false, true) => idle_interval(requested),
            _ => requested,
        };
        Duration::from_millis(ms.into())
    }
}
pub struct Poller {
    pub(super) enabled: Arc<AtomicBool>,
    pub(super) stop: Arc<AtomicBool>,
    pub(super) worker: Option<std::thread::JoinHandle<()>>,
    pub(super) interval_ms: Arc<AtomicU32>,
}
impl Poller {
    fn wake(&self) {
        if let Some(t) = &self.worker {
            t.thread().unpark();
        }
    }
    pub fn sync(
        slot: &mut Option<Self>,
        state: &Shared,
        ctx: &eframe::egui::Context,
        enabled: bool,
    ) {
        match (enabled, slot.is_some()) {
            (false, true) => {
                slot.take();
                if let Ok(mut media) = state.lock() {
                    *media = NowPlaying::default();
                }
                ctx.request_repaint();
            }
            (true, false) if crate::resources::POLLER.active() == 0 => {
                let worker = spawn_poller(state.clone(), ctx.clone());
                if worker.worker.is_some() {
                    *slot = Some(worker);
                }
            }
            _ => {}
        }
    }
    pub fn store(&self, active: bool, order: Ordering) {
        if self.enabled.swap(active, order) != active {
            self.wake();
        }
    }
    pub fn set_interval(&self, time: Duration) {
        let ms = time.as_millis().clamp(50, 10000) as u32;
        if self.interval_ms.swap(ms, Ordering::Relaxed) > ms {
            self.wake();
        }
    }
}
impl Drop for Poller {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.wake();
    }
}
pub fn spawn_poller(state: Shared, ctx: eframe::egui::Context) -> Poller {
    let mut handle = Poller {
        enabled: Arc::new(AtomicBool::new(true)),
        stop: Arc::new(AtomicBool::new(false)),
        worker: None,
        interval_ms: Arc::new(AtomicU32::new(POLL_FAST.as_millis() as u32)),
    };
    let (active, stop, ms) = (
        handle.enabled.clone(),
        handle.stop.clone(),
        handle.interval_ms.clone(),
    );
    let weak = Arc::downgrade(&state);
    handle.worker = crate::resources::POLLER.spawn(move || {
        let _apt = init_winrt();
        let mut reader: Option<Sampler> = None;
        while !stop.load(Ordering::Acquire) {
            let Some(state) = weak.upgrade() else {
                break;
            };
            if !active.load(Ordering::Acquire) {
                reader.take();
                if publish_current(&state, NowPlaying::default(), &stop) {
                    ctx.request_repaint();
                }
                drop(state);
                std::thread::park_timeout(Duration::from_secs(3));
                continue;
            }
            let reader = reader.get_or_insert_with(Sampler::default);
            let track = reader.sample();
            let idle = track.title.is_empty();
            if idle {
                reader.artwork.clear(true);
            }
            let delay = reader.delay(idle, ms.load(Ordering::Relaxed));
            if publish_current(&state, track, &stop) {
                ctx.request_repaint();
            }
            drop(state);
            std::thread::park_timeout(delay);
        }
    });
    handle
}
