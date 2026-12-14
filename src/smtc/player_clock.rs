//! Supplement an incomplete Windows media session with the matching player's
//! visible transport. Never seek, start playback, or time a song from its title.
use super::{player_seek::seconds, public_players, NowPlaying};
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};
use windows::{
    core::{Interface, VARIANT},
    Win32::{
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::{Accessibility::*, WindowsAndMessaging::GetWindowTextW},
    },
};

static CLOCK: crate::resources::Lane = crate::resources::Lane::new("jino-player-clock", 1);
const FRESH: Duration = Duration::from_secs(3);

#[derive(Clone, Copy)]
struct Reading {
    position: f64,
    duration: f64,
    at: Instant,
}

type Reply = mpsc::SyncSender<Option<Reading>>;

#[derive(Default)]
pub(super) struct Reader {
    source: String,
    title: String,
    artist: String,
    id: Option<u64>,
    pending: Option<Receiver<Option<Reading>>>,
    worker: Option<mpsc::SyncSender<Reply>>,
    next: Option<Instant>,
    last: Option<Reading>,
    moved: Option<Instant>,
}

impl Reader {
    pub(super) fn update(&mut self, media: &mut NowPlaying, now: Instant, sound: bool) {
        if !media.is_music()
            || public_players::canonical(&media.source).is_none()
            || media.published.is_none()
            || (media.has_timeline() && media.status_known())
        {
            if !self.source.is_empty() {
                *self = Self::default();
            }
            return;
        }
        if self.source != media.source
            || self.title != media.title
            || self.artist != media.artist
            || self.id != media.song_id
        {
            *self = Self {
                source: media.source.clone(),
                title: media.title.clone(),
                artist: media.artist.clone(),
                id: media.song_id,
                ..Default::default()
            };
        }
        if media.has_timeline() {
            self.worker = None;
            self.pending = None;
            self.observe(Reading {
                position: media.position,
                duration: media.duration,
                at: now,
            });
        } else {
            if let Some(rx) = &self.pending {
                match rx.try_recv() {
                    Ok(Some(v)) if now.saturating_duration_since(v.at) < FRESH => {
                        self.observe(v);
                        self.pending = None;
                    }
                    Err(TryRecvError::Empty) => {}
                    _ => {
                        self.pending = None;
                        let retry = if self
                            .last
                            .is_some_and(|v| now.saturating_duration_since(v.at) < FRESH)
                        {
                            Duration::from_millis(950)
                        } else {
                            Duration::from_secs(4)
                        };
                        self.next = Some(now + retry);
                    }
                }
            }
            if self.pending.is_none() && self.next.is_none_or(|when| now >= when) {
                self.next = Some(now + Duration::from_millis(950));
                self.request();
            }
        }
        if media.status_known() && !media.playing {
            self.moved = None;
        }
        self.apply(media, now, sound);
    }

    // Only one outstanding probe per process. Reuse the COM apartment during
    // playback and retire it on a track change, inactivity or player shutdown.
    fn request(&mut self) {
        if self.worker.is_none() {
            let (source, title, artist) =
                (self.source.clone(), self.title.clone(), self.artist.clone());
            let (tx, rx) = mpsc::sync_channel::<Reply>(1);
            if CLOCK
                .spawn(move || {
                    let _apt = super::init_winrt();
                    while let Ok(reply) = rx.recv_timeout(Duration::from_secs(8)) {
                        let _ = reply.send(window_time(&source, &title, &artist));
                    }
                })
                .is_none()
            {
                return;
            }
            self.worker = Some(tx);
        }
        let (tx, rx) = mpsc::sync_channel(1);
        if self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.try_send(tx).is_ok())
        {
            self.pending = Some(rx);
        } else {
            self.worker = None;
        }
    }

    fn observe(&mut self, value: Reading) {
        if let Some(old) = self.last {
            let dt = value.at.saturating_duration_since(old.at).as_secs_f64();
            let delta = value.position - old.position;
            if (old.duration - value.duration).abs() > 1. || delta < 0. || delta > 2. * dt + 1. {
                self.moved = None;
            } else if delta > 0.01 {
                self.moved = Some(value.at);
            }
        }
        self.last = Some(value);
    }

    fn apply(&self, media: &mut NowPlaying, now: Instant, sound: bool) {
        let fresh = |at| now.saturating_duration_since(at) < FRESH;
        // Audio activity can animate the bars but cannot supply a timestamp or
        // override an explicit pause. Unknown transport controls stay disabled.
        if !media.status_known() {
            media.playing = sound || self.moved.is_some_and(fresh);
        }
        if media.has_timeline() {
            return;
        }
        let Some(v) = self.last.filter(|v| fresh(v.at)) else {
            return;
        };
        if media.duration > 0. && (media.duration - v.duration).abs() > 1. {
            return;
        }
        if let Some(flags) = &mut media.published {
            flags.timeline = true;
            flags.seek = false;
            if flags.rate <= 0. || !flags.rate.is_finite() {
                flags.rate = 1.;
            }
            media.duration = v.duration;
            media.position = v.position;
            media.sampled_at = Some(v.at);
        }
    }
}

fn pair(a: &str, b: &str) -> Option<(f64, f64)> {
    let (elapsed, total) = (seconds(a)?, seconds(b)?);
    (total > 0. && total <= 86400. && elapsed <= total).then_some((elapsed, total))
}

fn progress_label(text: &str) -> Option<(f64, f64)> {
    if text.len() > 160 || text.contains('%') {
        return None;
    }
    let normalized = text.trim().replace('：', ":").replace('／', "/");
    let (left, right) = normalized.split_once('/')?;
    let left = [
        "播放进度",
        "播放时间",
        "已播放",
        "进度",
        "Playback progress",
        "Elapsed",
        "Progress",
    ]
    .into_iter()
    .find_map(|prefix| left.trim().strip_prefix(prefix))
    .map_or(left, |v| v.trim().trim_start_matches(':'))
    .trim();
    let right = right
        .trim()
        .strip_prefix("总时长")
        .unwrap_or(right.trim())
        .trim()
        .trim_start_matches(':')
        .trim();
    pair(left, right)
}

// Win32, Chromium and accessible skins expose the play clock on different
// properties. Only query the matched player's progress controls and siblings.
unsafe fn cloud_time(bar: &IUIAutomationElement) -> Option<(f64, f64)> {
    if let Ok(help) = bar.CurrentHelpText() {
        if let Some(pair) = progress_label(&help.to_string()) {
            return Some(pair);
        }
    }
    let value = bar
        .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
        .ok()?;
    progress_label(&value.CurrentValue().ok()?.to_string())
}

// Some skins draw the scrubber themselves and expose only a text clock.
// Stay inside the verified previous/play/next group (or its immediate panel).
// Never interpret a pair of durations from arbitrary playlist rows as a clock.
unsafe fn transport_text(
    ui: &IUIAutomation,
    root: &IUIAutomationElement,
    walker: &IUIAutomationTreeWalker,
    start: Instant,
) -> Option<(f64, f64)> {
    let name = |v: &str| {
        ui.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(v))
            .ok()
    };
    let prev_name = ui
        .CreateOrCondition(&name("上一首")?, &name("上一曲")?)
        .ok()?;
    let items = root.FindAll(TreeScope_Descendants, &prev_name).ok()?;
    if items.Length().ok()? != 1 {
        return None;
    }
    let prev = items.GetElement(0).ok()?;
    let play = walker.GetNextSiblingElement(&prev).ok()?;
    let next = walker.GetNextSiblingElement(&play).ok()?;
    if !matches!(
        play.CurrentName().ok()?.to_string().trim(),
        "播放" | "暂停" | "Play" | "Pause"
    ) || !matches!(
        next.CurrentName().ok()?.to_string().trim(),
        "下一首" | "下一曲" | "Next track"
    ) {
        return None;
    }
    let filter = ui
        .CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_TextControlTypeId.0),
        )
        .ok()?;
    let mut panel = walker.GetParentElement(&prev).ok()?;
    for _ in 0..2 {
        if start.elapsed() > Duration::from_millis(750)
            || ui.CompareElements(&panel, root).ok()?.as_bool()
        {
            return None;
        }
        let labels = panel.FindAll(TreeScope_Descendants, &filter).ok()?;
        let count = labels.Length().ok()?;
        if count > 16 {
            return None;
        }
        let mut found = None;
        for i in 0..count {
            if start.elapsed() > Duration::from_millis(850) {
                return None;
            }
            let text = labels.GetElement(i).ok()?.CurrentName().ok()?.to_string();
            if let Some(v) = progress_label(&text) {
                if found.is_some_and(|old| old != v) {
                    return None;
                }
                found = Some(v);
            }
        }
        if found.is_some() {
            return found;
        }
        panel = walker.GetParentElement(&panel).ok()?;
    }
    None
}

fn window_time(source: &str, title: &str, artist: &str) -> Option<Reading> {
    let hwnd = public_players::player_window(source)?;
    let matches = || {
        let mut text = [0u16; 512];
        let len = unsafe { GetWindowTextW(hwnd, &mut text) };
        if len <= 0 || len >= 511 {
            return false;
        }
        let name = String::from_utf16_lossy(&text[..len as usize]);
        public_players::song_caption(public_players::canonical(source).unwrap_or(source), &name)
            .is_some_and(|caption| {
                caption == title
                    || crate::lyrics::split_title_artist(&caption).is_some_and(|(track, credit)| {
                        track == title
                            && (artist.is_empty()
                                || crate::lyrics::same_song(title, artist, &track, &credit))
                    })
            })
    };
    if !matches() {
        return None;
    }
    let start = Instant::now();
    let (position, duration) = unsafe {
        let ui: IUIAutomation =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        let timeouts = ui.cast::<IUIAutomation2>().ok()?;
        timeouts.SetConnectionTimeout(350).ok()?;
        timeouts.SetTransactionTimeout(350).ok()?;
        let root = ui.ElementFromHandle(hwnd).ok()?;
        let by_type = |id: UIA_CONTROLTYPE_ID| {
            ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(id.0))
                .ok()
        };
        let controls = ui
            .CreateOrCondition(
                &by_type(UIA_SliderControlTypeId)?,
                &by_type(UIA_ProgressBarControlTypeId)?,
            )
            .ok()?;
        let bars = root.FindAll(TreeScope_Descendants, &controls).ok()?;
        let walker = ui.ControlViewWalker().ok()?;
        let mut result = None;
        for i in 0..bars.Length().ok()?.min(12) {
            if start.elapsed() > Duration::from_millis(750) {
                return None;
            }
            let Ok(bar) = bars.GetElement(i) else {
                continue;
            };
            let label = bar.CurrentName().unwrap_or_default().to_string();
            let cloud = public_players::netease(source);
            if cloud && (label.contains("音量") || label.to_ascii_lowercase().contains("volume"))
            {
                continue;
            }
            let found = progress_label(&label)
                .or_else(|| {
                    let label = |e: windows::core::Result<IUIAutomationElement>| {
                        e.ok()?.CurrentName().ok().map(|v| v.to_string())
                    };
                    let left = label(walker.GetPreviousSiblingElement(&bar)).unwrap_or_default();
                    let right = label(walker.GetNextSiblingElement(&bar)).unwrap_or_default();
                    pair(&left, &right).or_else(|| {
                        if !cloud {
                            return None;
                        }
                        match (progress_label(&left), progress_label(&right)) {
                            (Some(a), Some(b)) if a != b => None,
                            (a, b) => a.or(b),
                        }
                    })
                })
                .or_else(|| {
                    if cloud && start.elapsed() < Duration::from_millis(650) {
                        cloud_time(&bar)
                    } else {
                        None
                    }
                });
            if let Some(value) = found {
                if result.is_some_and(|old| old != value) {
                    return None;
                }
                result = Some(value);
            }
        }
        result.or_else(|| {
            if public_players::netease(source) && start.elapsed() < Duration::from_millis(450) {
                transport_text(&ui, &root, &walker, start)
            } else {
                None
            }
        })?
    };
    if !matches() || start.elapsed() > Duration::from_secs(1) {
        return None;
    }
    Some(Reading {
        position,
        duration,
        at: Instant::now(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smtc::Published;

    #[test]
    fn netease_accessible_time_fields() {
        for label in [
            "01:18 / 3:12",
            "播放进度：01：18／03：12",
            "已播放 1:18 / 总时长 3:12",
            "Progress: 0:01:18 / 0:03:12",
        ] {
            assert_eq!(progress_label(label), Some((78., 192.)), "{label}");
        }
        for label in [
            "音量 01:18/03:12",
            "45% / 100%",
            "01:18 / 00:35",
            "07:19",
            "0:12 / 0:34 / 01:20",
            "曲目 01:18 / 03:12",
        ] {
            assert_eq!(progress_label(label), None, "{label}");
        }
    }

    #[test]
    fn real_clock_and_audio_are_independent_and_pause_has_priority() {
        let mut reader = Reader::default();
        let now = Instant::now();
        let blank = || NowPlaying {
            published: Some(Published::default()),
            ..Default::default()
        };
        let mut track = blank();
        reader.apply(&mut track, now, false);
        assert!(!track.playing && !track.has_timeline());
        reader.apply(&mut track, now, true);
        assert!(track.playing && !track.has_timeline());
        reader.observe(Reading {
            position: 21.,
            duration: 180.,
            at: now,
        });
        reader.observe(Reading {
            position: 22.,
            duration: 180.,
            at: now + Duration::from_secs(1),
        });
        let mut playing = blank();
        reader.apply(&mut playing, now + Duration::from_secs(1), false);
        assert!(playing.playing && playing.has_timeline() && !playing.can_seek());
        assert_eq!(playing.position, 22.);
        let mut paused = blank();
        paused.published.as_mut().unwrap().status = true;
        reader.apply(&mut paused, now + Duration::from_secs(1), true);
        assert!(!paused.playing && paused.status_known());
        let mut stale = blank();
        reader.apply(&mut stale, now + Duration::from_secs(6), false);
        assert!(!stale.playing && !stale.has_timeline());
        assert_eq!(pair("1:18", "03:12"), Some((78., 192.)));
        for invalid in [
            ("04:10", "03:00"),
            ("01:61", "04:00"),
            ("20%", "90%"),
            ("00:00", "00:00"),
        ] {
            assert!(pair(invalid.0, invalid.1).is_none());
        }
    }
}
