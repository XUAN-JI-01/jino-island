use std::{
    thread::Thread,
    time::{Duration, Instant},
};
use windows::{
    Foundation::{EventRegistrationToken, TypedEventHandler},
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
    },
};
pub(super) type EventToken = EventRegistrationToken;
type Add<'a> = &'a dyn Fn() -> windows::core::Result<EventToken>;
type Remove<'a> = &'a dyn Fn(EventToken) -> windows::core::Result<()>;
pub(super) fn register_media_events<const N: usize>(
    pairs: [(Add<'_>, Remove<'_>); N],
) -> windows::core::Result<[EventToken; N]> {
    let mut collected = [EventToken::default(); N];
    for i in 0..N {
        if let Err(error) = (pairs[i].0)().map(|token| collected[i] = token) {
            for complete in 0..i {
                let _ = (pairs[complete].1)(collected[complete]);
            }
            return Err(error);
        }
    }
    Ok(collected)
}
macro_rules! wake {
    ($thread:expr) => {{
        let sleeper = $thread.clone();
        TypedEventHandler::new(move |_, _| {
            sleeper.unpark();
            Ok(())
        })
    }};
}
struct ManagerEvents(Manager, [EventToken; 2]);
impl ManagerEvents {
    fn open(manager: &Manager, thread: &Thread) -> windows::core::Result<Self> {
        let changes = wake!(thread);
        let selected = wake!(thread);
        let ids = register_media_events([
            (&|| manager.SessionsChanged(&changes), &|s| {
                manager.RemoveSessionsChanged(s)
            }),
            (&|| manager.CurrentSessionChanged(&selected), &|s| {
                manager.RemoveCurrentSessionChanged(s)
            }),
        ])?;
        Ok(Self(manager.clone(), ids))
    }
}
impl Drop for ManagerEvents {
    fn drop(&mut self) {
        let _ = self.0.RemoveSessionsChanged(self.1[0]);
        let _ = self.0.RemoveCurrentSessionChanged(self.1[1]);
    }
}
struct SessionEvents(Session, [EventToken; 3]);
impl SessionEvents {
    fn open(session: &Session, thread: &Thread) -> windows::core::Result<Self> {
        let meta = wake!(thread);
        let clock = wake!(thread);
        let state = wake!(thread);
        let ids = register_media_events([
            (&|| session.MediaPropertiesChanged(&meta), &|n| {
                session.RemoveMediaPropertiesChanged(n)
            }),
            (&|| session.TimelinePropertiesChanged(&clock), &|n| {
                session.RemoveTimelinePropertiesChanged(n)
            }),
            (&|| session.PlaybackInfoChanged(&state), &|n| {
                session.RemovePlaybackInfoChanged(n)
            }),
        ])?;
        Ok(Self(session.clone(), ids))
    }
}
impl Drop for SessionEvents {
    fn drop(&mut self) {
        let _ = self.0.RemoveMediaPropertiesChanged(self.1[0]);
        let _ = self.0.RemoveTimelinePropertiesChanged(self.1[1]);
        let _ = self.0.RemovePlaybackInfoChanged(self.1[2]);
    }
}
pub(super) struct MediaEvents {
    thread: Thread,
    global: Option<ManagerEvents>,
    attached: Vec<SessionEvents>,
    ready: bool,
    retry: Option<Instant>,
}
impl MediaEvents {
    pub(super) fn new() -> Self {
        Self {
            thread: std::thread::current(),
            global: None,
            attached: Vec::new(),
            ready: false,
            retry: None,
        }
    }
    pub(super) fn active(&self) -> bool {
        self.ready
    }
    pub(super) fn sync(&mut self, manager: &Manager, sessions: &[Session]) {
        if self.global.as_ref().is_some_and(|m| &m.0 != manager) {
            self.attached.clear();
            self.global = None;
            self.ready = false;
            self.retry = None;
        }
        if self.global.is_none() {
            if self.retry.is_some_and(|t| t > Instant::now()) {
                return;
            }
            self.global = ManagerEvents::open(manager, &self.thread).ok();
            if self.global.is_none() {
                self.retry = Some(Instant::now() + Duration::from_secs(2));
                return;
            }
            self.retry = None;
        }
        self.attached.retain(|hook| sessions.contains(&hook.0));
        for session in sessions {
            if self.attached.iter().all(|hook| &hook.0 != session) {
                if let Ok(hook) = SessionEvents::open(session, &self.thread) {
                    self.attached.push(hook);
                }
            }
        }
        self.ready = self.attached.len() == sessions.len();
    }
}
