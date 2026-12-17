//! Keep a lyric-only clock across short gaps in CloudMusic's Windows session.
//! Never infer elapsed time from opening the app or expose estimates to seeking.
use super::{public_players::netease, LyricFallback, NowPlaying};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Continuity {
    anchor: Option<Anchor>,
}

struct Anchor {
    title: String,
    artist: String,
    id: Option<u64>,
    at: Instant,
    position: Option<f64>,
    unverified: Option<f64>,
    duration: f64,
    playing: bool,
    rate: f64,
}

impl Continuity {
    pub(super) fn update(&mut self, media: &mut NowPlaying, now: Instant) {
        if !netease(&media.source) || !media.is_music() || media.published.is_none_or(|p| p.stopped)
        {
            self.anchor = None;
            return;
        }
        let previous = self
            .anchor
            .take()
            .filter(|v| now.saturating_duration_since(v.at) <= Duration::from_secs(3));
        let mut rate = media.playback_rate();
        if !(rate.is_finite() && rate > 0.) {
            rate = 1.;
        }
        let mut position = None;
        let mut duration = media.duration;
        let unverified = (!media.has_timeline() && media.sampled_at.is_none()
            && media.position > 0. && media.position < 86400.
            && (duration <= 0. || media.position < duration)).then_some(media.position);
        if media.has_timeline() {
            let elapsed = if media.playing {
                now.saturating_duration_since(media.sampled_at.unwrap())
                    .as_secs_f64()
                    * rate
            } else {
                0.
            };
            position = Some((media.position + elapsed).min(duration));
        } else if let Some(old) = &previous {
            let same = old.title == media.title
                && !old.id.zip(media.song_id).is_some_and(|(a, b)| a != b)
                && (old.artist == media.artist
                    || media.artist.is_empty()
                    || old.artist.is_empty()
                    || crate::lyrics::artist_set(&old.artist)
                        == crate::lyrics::artist_set(&media.artist));
            if same {
                if !old.artist.is_empty() {
                    media.artist.clone_from(&old.artist);
                }
                media.song_id = media.song_id.or(old.id);
                if duration <= 0. {
                    duration = old.duration;
                }
                if media.playback_rate() <= 0. {
                    rate = old.rate;
                }
                let elapsed = if old.playing && media.playing {
                    now.saturating_duration_since(old.at).as_secs_f64() * rate
                } else {
                    0.
                };
                // Two changing samples from the same recording can anchor the
                // read-only estimate even when Windows gives no update time.
                if old.duration <= 0. || (duration - old.duration).abs() <= 1. {
                    position = unverified.filter(|&new| {
                        old.unverified.is_some_and(|last| last != new)
                    }).or_else(|| old.position.map(|p| p + elapsed))
                        .filter(|p| duration <= 0. || *p < duration);
                }
            } else if old.playing
                && media.playing
                && old.title != media.title
                && !old.artist.is_empty()
                && !media.artist.is_empty()
            {
                // A transition observed during playback is a usable song boundary.
                position = Some(0.);
            }
            if let Some(value) = position {
                media.position = value;
                media.sampled_at = Some(now);
                media.duration = duration;
                let flags = media.published.as_mut().unwrap();
                flags.rate = rate;
                flags.lyric_fallback = Some(LyricFallback::Estimated);
                flags.seek = false;
            }
        }
        if position.is_none() && !media.has_timeline() {
            media.position = 0.;
            media.duration = duration;
            if let Some(flags) = &mut media.published {
                flags.lyric_fallback = Some(LyricFallback::AwaitingLine);
            }
        }
        self.anchor = Some(Anchor {
            title: media.title.clone(),
            artist: media.artist.clone(),
            id: media.song_id,
            playing: media.playing,
            at: now,
            position,
            unverified,
            duration,
            rate,
        });
    }
}

// Use only the verified previous/play/next sibling group, never a playlist's
// "Play" button. Once Invoke is attempted its result is final, even on timeout.
#[cfg(windows)]
pub(super) fn invoke_transport(
    hwnd: windows::Win32::Foundation::HWND,
    action: super::Transport,
) -> Option<bool> {
    use super::Transport;
    use windows::{
        core::{Interface, VARIANT},
        Win32::{
            System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
            UI::Accessibility::*,
        },
    };
    unsafe {
        let started = Instant::now();
        let ui: IUIAutomation =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        let limits = ui.cast::<IUIAutomation2>().ok()?;
        limits.SetConnectionTimeout(300).ok()?;
        limits.SetTransactionTimeout(300).ok()?;
        let root = ui.ElementFromHandle(hwnd).ok()?;
        let condition = ui
            .CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_ButtonControlTypeId.0),
            )
            .ok()?;
        let buttons = root.FindAll(TreeScope_Descendants, &condition).ok()?;
        let walker = ui.ControlViewWalker().ok()?;
        let mut group = None;
        let len = buttons.Length().ok()?;
        if len > 128 {
            return None;
        }
        for i in 0..len {
            if started.elapsed() > Duration::from_millis(600) {
                return None;
            }
            let prev = buttons.GetElement(i).ok()?;
            if !matches!(
                prev.CurrentName().ok()?.to_string().trim(),
                "上一首" | "上一曲" | "Previous track"
            ) {
                continue;
            }
            let toggle = walker.GetNextSiblingElement(&prev).ok()?;
            let next = walker.GetNextSiblingElement(&toggle).ok()?;
            if !matches!(
                toggle.CurrentName().ok()?.to_string().trim(),
                "播放" | "暂停" | "Play" | "Pause"
            ) || !matches!(
                next.CurrentName().ok()?.to_string().trim(),
                "下一首" | "下一曲" | "Next track"
            ) || group.is_some()
            {
                return None;
            }
            group = Some(match action {
                Transport::Toggle => toggle,
                Transport::Prev => prev,
                Transport::Next => next,
                _ => return None,
            });
        }
        let target = group?;
        if !target.CurrentIsEnabled().ok()?.as_bool() {
            return Some(false);
        }
        let command = target
            .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .ok()?;
        Some(command.Invoke().is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smtc::Published;
    fn song(title: &str, playing: bool) -> NowPlaying {
        NowPlaying {
            source: "cloudmusic.exe".into(),
            title: title.into(),
            artist: "A/B".into(),
            playing,
            published: Some(Published {
                window_controls: true,
                ..Default::default()
            }),
            ..Default::default()
        }
    }
    fn timed(at: Instant, position: f64) -> NowPlaying {
        NowPlaying {
            position,
            duration: 120.,
            sampled_at: Some(at),
            artist: "A / B".into(),
            published: Some(Published {
                timeline: true,
                rate: 1.,
                status: true,
                seek: true,
                ..Default::default()
            }),
            ..song("Song", true)
        }
    }
    #[test]
    fn losing_and_recovering_smtc_respects_pause_and_seek() {
        let mut state = Continuity::default();
        let now = Instant::now();
        state.update(&mut timed(now, 51.), now);
        for (sec, playing, value) in [
            (1, true, 52.),
            (2, false, 52.),
            (3, false, 52.),
            (4, true, 52.),
            (5, true, 53.),
        ] {
            let mut m = song("Song", playing);
            state.update(&mut m, now + Duration::from_secs(sec));
            assert!(
                m.published.unwrap().lyric_fallback == Some(LyricFallback::Estimated)
                    && !m.can_seek()
                    && !m.has_timeline()
            );
            assert_eq!((m.position, m.artist.as_str()), (value, "A / B"));
        }
        let later = now + Duration::from_secs(6);
        let mut m = timed(later, 9.);
        state.update(&mut m, later);
        assert!(m.can_seek() && m.published.unwrap().lyric_fallback.is_none());
        assert_eq!(m.position, 9.);
    }
    #[test]
    fn netease_partial_clock_requires_movement_and_does_not_enable_seeking() {
        let mut state = Continuity::default();
        let now = Instant::now();
        for (sec, raw, span, expected) in [
            (0, 42., 190., 0.),
            (1, 42., 190., 0.),
            (2, 43., 190., 43.),
            (3, 0., 0., 44.),
            (4, 0., 240., 0.),
        ] {
            let mut m = song("Song", true);
            m.position = raw;
            m.duration = span;
            state.update(&mut m, now + Duration::from_secs(sec));
            assert_eq!(m.position, expected);
            assert_eq!(m.duration, if sec == 4 { 240. } else { 190. });
            assert!(!m.has_timeline() && !m.can_seek());
        }
    }
    #[test]
    fn netease_moving_position_without_end_stays_read_only() {
        let mut state = Continuity::default();
        let now = Instant::now();
        for (sec, raw, expected) in [(0, 42., None), (1, 42., None), (2, 43., Some(43.)), (3, 0., Some(44.))] {
            let mut media = song("A", true);
            media.position = raw;
            state.update(&mut media, now + Duration::from_secs(sec));
            assert_eq!(media.sampled_at.map(|_| media.position), expected);
            assert_eq!(media.duration, 0.);
            assert!(!media.has_timeline() && !media.can_seek());
        }
    }

    #[test]
    fn only_observed_transitions_start_a_new_lyric_clock() {
        let mut state = Continuity::default();
        let now = Instant::now();
        for (sec, name, playing, expected) in [
            (0, "Song", true, None),
            (1, "Song", true, None),
            (2, "Next", true, Some(0.)),
            (3, "Next", true, Some(1.)),
            (7, "Other", true, None),
            (8, "Other", false, None),
            (9, "New", true, None),
        ] {
            let mut m = song(name, playing);
            state.update(&mut m, now + Duration::from_secs(sec));
            assert_eq!(
                (m.published.unwrap().lyric_fallback == Some(LyricFallback::Estimated))
                    .then_some(m.position),
                expected
            );
            assert!(!m.has_timeline() && !m.can_seek());
        }
        state.update(&mut NowPlaying::default(), now);
        assert!(state.anchor.is_none());
    }
}

#[cfg(all(windows, test))]
#[test]
#[ignore = "requires a playing CloudMusic client; local read-only check, no media queries or controls"]
fn netease_live_caption_audio_only() {
    let _apt = super::init_winrt();
    let mut captions = super::public_players::Captions::default();
    let mut volume = crate::music_volume::Reader::default();
    let mut reader = super::player_clock::Reader::default();
    let mut seen = 0;
    let mut playing = 0;
    for _ in 0..18 {
        captions.refresh();
        if let Some(mut m) = captions
            .fallback("cloudmusic.exe")
            .filter(|m| netease(&m.source))
        {
            assert!(!m.title.is_empty() && m.published.unwrap().window_controls);
            seen += 1;
            m.volume = volume.poll(&m.source, true);
            let now = Instant::now();
            reader.update(&mut m, now, volume.recent_sound(now));
            if m.playing {
                playing += 1;
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    println!("caption samples={seen}/18, playing samples={playing}/18");
    assert!(seen > 0 && playing > 0);
}
