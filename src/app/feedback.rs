//! Short, local reactions. Only action kinds reach the mascot, never the input
//! string, clipboard payload, file name, window caption or search query.
use super::{App, Env, MUSIC_PAGE, WEATHER_PAGE};
use crate::{capsule_desk::View, privacy_activity, smtc, weather};
use eframe::egui;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Action {
    Copy = 92,
    Cut,
    Paste,
    Undo,
    Redo,
    New,
    Rename,
    ReadOnly,
    Save,
    Delete,
    Restore,
    Search = 103,
    Found,
    Empty,
    TransferDone = 108,
    TransferFailed,
    DiskFull,
    Pause = 123,
    Next,
    Previous,
    Repeat,
    Shuffle,
    Microphone = 129,
    MicMuted,
    CameraOn = 131,
    CameraOff,
    Brighter = 135,
    Dimmer,
    Monitor,
    DarkMode,
    Fullscreen,
    Windowed,
    Snap,
    Desktop,
    Screenshot = 144,
    Saver = 147,
    Unlock = 149,
    Resume = 151,
    Updating = 153,
    Updated,
    UpdateFailed,
    Restart,
}
use Action::*;

#[derive(Default)]
pub(crate) struct Feedback {
    current: Option<(usize, f64)>,
    waiting: Option<(usize, f64)>,
    baseline: Option<Snapshot>,
    fullscreen: Option<bool>,
    saver: Option<bool>,
}

#[derive(Clone, Copy)]
struct Snapshot {
    locked: bool,
    dark: bool,
    displays: usize,
    privacy: u8,
    muted: Option<bool>,
    mask: u8,
    weather: Option<usize>,
    viewing_weather: bool,
    video: Option<bool>,
}

impl Feedback {
    pub(crate) fn face(&self, now: f64) -> Option<usize> {
        self.current
            .filter(|&(_, at)| now - at < 2.45)
            .map(|(id, _)| id)
    }
    fn push(&mut self, id: usize, now: f64) {
        // Coalesce echoes and repeats. A quick copy/paste must show both
        // silhouettes, but a long burst must never leave a replay backlog.
        if self
            .current
            .is_some_and(|(face, at)| face == id && now - at < 1.1)
        {
            return;
        }
        if self.current.is_none() && self.waiting.is_none() {
            self.current = Some((id, now));
        } else {
            self.waiting = Some((id, now));
        }
    }
    fn tick(&mut self, now: f64, blocked: bool, ctx: &egui::Context) {
        if blocked {
            // Keep only the latest action while a real banner or another
            // card owns the island. Never reopen an old reaction on unlock.
            if let Some((id, at)) = self.current.take() {
                if self.waiting.is_none() && now - at < 0.35 {
                    self.waiting = Some((id, at));
                }
            }
            return;
        }
        if let Some((next, at)) = self.waiting {
            if now - at > 4.0 {
                self.waiting = None;
            } else if let Some((id, since)) = self.current {
                let left = since + crate::dabai_face::morph_seconds(id) + 0.48 - now;
                if left > 0.0 {
                    ctx.request_repaint_after(Duration::from_secs_f64(left.min(2.0)));
                    return;
                }
                self.current = Some((next, now));
                self.waiting = None;
            } else {
                self.current = Some((next, now));
                self.waiting = None;
            }
        }
        if let Some((_, at)) = self.current {
            let left = at + 2.45 - now;
            if left <= 0.0 {
                self.current = None;
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(left.min(2.45)));
            }
        }
    }
}

fn weather_face(s: &weather::Snapshot) -> Option<usize> {
    // Respect the provider's reported phenomenon. A temperature reading
    // alone is not a severe-weather warning.
    if let Some(label) = s.condition.as_deref() {
        for (term, face) in [
            ("沙尘", 90),
            ("扬沙", 90),
            ("浮尘", 90),
            ("冰雹", 88),
            ("大风", 85),
            ("高温预警", 86),
            ("寒潮预警", 87),
            ("彩虹", 89),
        ] {
            if label.contains(term) {
                return Some(face);
            }
        }
    }
    Some(match s.code {
        0 if s.day => 77,
        1 | 2 => 78,
        3 => 79,
        45 | 48 => 84,
        51 | 53 | 55 | 56 | 57 | 61 | 63 | 66 | 67 | 80 => 80,
        65 | 81 | 82 => 81,
        71 | 73 | 75 | 77 | 85 | 86 => 83,
        95 | 97 => 82,
        96 | 99 => 88,
        _ => return None,
    })
}

impl App {
    pub(crate) fn feedback(&mut self, action: Action) {
        if !self.settings.action_faces
            && matches!(
                action,
                Copy | Cut
                    | Paste
                    | Undo
                    | Redo
                    | New
                    | Rename
                    | Save
                    | Delete
                    | Restore
                    | Search
                    | Found
                    | Empty
                    | Snap
                    | Desktop
                    | Screenshot
            )
        {
            return;
        }
        if self.settings.pet && !self.fullscreen_hidden {
            self.dabai.feedback.push(action as usize, self.t);
        }
    }
    pub fn energy_feedback(&mut self, saver: bool) {
        if self.dabai.feedback.saver.replace(saver) == Some(false)
            && saver
            && self.settings.show_battery
            && self.settings.system_hud
        {
            self.feedback(Saver);
        }
    }
    pub fn fullscreen_feedback(&mut self, full: bool) {
        if self.dabai.feedback.fullscreen.replace(full) == Some(!full) && self.settings.system_hud {
            self.feedback(if full { Fullscreen } else { Windowed });
        }
    }

    pub(super) fn observe_faces(&mut self, env: &Env, ctx: &egui::Context) {
        let mask = self.settings.dabai.privacy_mask();
        let sensors = self
            .dabai
            .privacy
            .bits
            .load(std::sync::atomic::Ordering::Acquire);
        let snap = Snapshot {
            locked: env.screen_locked,
            dark: self.dabai.colors.dark,
            displays: self.displays.len(),
            mask,
            privacy: sensors & mask,
            muted: (mask & privacy_activity::MICROPHONE != 0
                && sensors & privacy_activity::MUTE_KNOWN != 0)
                .then_some(sensors & privacy_activity::MUTED != 0),
            weather: if self.module_on(WEATHER_PAGE) {
                self.weather.snapshot.as_ref().and_then(weather_face)
            } else {
                None
            },
            viewing_weather: self.open
                && self.desk.view == View::Original
                && self.page == WEATHER_PAGE,
            video: (self.module_on(MUSIC_PAGE)
                && env.media.playback_type == smtc::MediaKind::Video
                && env.media.status_known()
                && !env.media.published.is_some_and(|p| p.stopped))
            .then_some(env.media.playing),
        };
        let before = self.dabai.feedback.baseline.replace(snap);
        let update = self.about.take_feedback();
        #[cfg(windows)]
        let intents = crate::input::actions::take();
        if env.screen_locked || env.fullscreen_hidden || !self.settings.pet {
            self.dabai.feedback.current = None;
            self.dabai.feedback.waiting = None;
            return;
        }
        if let Some(old) = before {
            if old.locked {
                if self.settings.system_hud {
                    self.feedback(Unlock);
                }
            } else {
                if !old.dark && snap.dark && self.settings.system_hud {
                    self.feedback(DarkMode);
                }
                if old.mask == mask {
                    let changed = old.privacy ^ snap.privacy;
                    if changed & privacy_activity::CAMERA != 0 {
                        self.feedback(if snap.privacy & privacy_activity::CAMERA != 0 {
                            CameraOn
                        } else {
                            CameraOff
                        });
                    }
                    if changed & snap.privacy & privacy_activity::MICROPHONE != 0
                        || old.muted.zip(snap.muted).is_some_and(|(a, b)| a != b)
                    {
                        self.feedback(if snap.muted == Some(true) {
                            MicMuted
                        } else {
                            Microphone
                        });
                    }
                }
                if old.displays != 0 && snap.displays > old.displays && self.settings.system_hud {
                    self.feedback(Monitor);
                }
                if old.video == Some(true) && snap.video == Some(false) {
                    self.feedback(Pause);
                }
                if let Some(face) = snap.weather {
                    if (snap.viewing_weather && !old.viewing_weather)
                        || (snap.weather != old.weather
                            && (old.weather.is_some() || snap.viewing_weather))
                    {
                        self.dabai.feedback.push(face, self.t);
                    }
                }
            }
        }
        #[cfg(windows)]
        if self.settings.system_hud && self.settings.notifications && self.settings.action_faces {
            for action in intents.into_iter().flatten() {
                self.feedback(action);
            }
        }
        // Egui also emits explicit editing commands for menus, accessibility
        // and in-app fields. Match the command, never clone the supplied text.
        if self.settings.action_faces && ctx.wants_keyboard_input() {
            ctx.input(|input| {
                for event in &input.events {
                    match event {
                        egui::Event::Paste(_) => self.feedback(Paste),
                        egui::Event::Copy => self.feedback(Copy),
                        egui::Event::Cut => self.feedback(Cut),
                        _ => {}
                    }
                }
            });
        }
        if let Some(action) = update {
            self.feedback(action);
        }
        let blocked = self.dabai.reaction.is_some_and(|(_, until)| self.t < until)
            || self.dabai.gestures.reaction_face(self.t).is_some()
            || (self.open && self.desk.view != View::Home)
            || self.notice.is_some()
            || self.hud_notice.is_some()
            || self.dabai.peek.is_some()
            || self.dabai.hidden
            || self.browser_minimal_active
            || self.drag_hot;
        self.dabai.feedback.tick(self.t, blocked, ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn feedback_bursts_respect_morph_duration_and_expiry() {
        let mut s = Feedback::default();
        let ctx = egui::Context::default();
        s.push(Copy as usize, 1.);
        s.push(Copy as usize, 1.02);
        s.push(Paste as usize, 1.05);
        s.tick(1.9, false, &ctx);
        assert_eq!(s.face(1.9), Some(92));
        s.tick(2.2, false, &ctx);
        assert_eq!(s.face(2.2), Some(94));
        s.tick(4.7, false, &ctx);
        assert_eq!(s.face(4.7), None);
        s.push(Delete as usize, 5.);
        s.tick(5.1, true, &ctx);
        assert_eq!(s.face(5.1), None);
        s.tick(5.3, false, &ctx);
        assert_eq!(s.face(5.3), Some(101));
        s.push(Cut as usize, 5.4);
        s.tick(5.4, true, &ctx);
        s.tick(10., false, &ctx);
        assert_eq!(s.face(10.), None);
    }
    #[test]
    fn feedback_weather_uses_observations_and_never_invents_a_warning() {
        for (code, id) in [
            (0, 77),
            (2, 78),
            (3, 79),
            (45, 84),
            (53, 80),
            (65, 81),
            (81, 81),
            (85, 83),
            (95, 82),
            (99, 88),
        ] {
            let s = weather::Snapshot {
                code,
                temp: 41.,
                day: true,
                ..Default::default()
            };
            assert_eq!(weather_face(&s), Some(id));
        }
        assert_eq!(weather_face(&weather::Snapshot::default()), None);
        assert_eq!(
            weather_face(&weather::Snapshot {
                condition: Some("扬沙".into()),
                ..Default::default()
            }),
            Some(90)
        );
    }
}
