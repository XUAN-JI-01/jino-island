use crate::agent_bridge::{Agent, Event, Stage};
use crate::capsule_desk::Desk;
use std::time::{Duration, Instant};

/// A live transition, shared by the hook and local-session readers. The
/// persistent session list also contains history and is not a delivery queue.
pub(crate) struct AgentExpression {
    agent: Agent,
    session: String,
    at: i64,
    expires: Instant,
    face: usize,
}

impl Desk {
    pub(crate) fn received_face_event(
        &mut self, event: &Event, at: i64, now: i64, previous: Option<Stage>, new_reply: bool, live: bool,
    ) {
        let at = at.min(now);
        let latest = self.face_event.as_ref();
        if latest.is_some_and(|old| old.at > at) { return; }
        let (face, duration_ms) = match event.stage {
            Stage::Ready => (11, 2_400),
            Stage::Complete => (22, 6_000),
            Stage::Failed => (21, 6_000),
            Stage::Running | Stage::Approval | Stage::Waiting => {
                // The same conversation can begin a new turn before its last
                // smile expires. A different active job needn't erase it.
                if latest.is_some_and(|old| old.agent == event.agent && old.session == event.session) {
                    self.face_event = None;
                }
                return;
            }
            Stage::Closed => return,
        };
        let age = now.saturating_sub(at).max(0);
        if !live || age >= duration_ms || (previous == Some(event.stage) && !new_reply) { return; }
        if !self.dismissed.unread(event.agent, &event.session, at) { return; }
        let clock = Instant::now();
        if face == 11 && latest.is_some_and(|old| old.face != 11 && old.expires > clock) { return; }
        if latest.is_some_and(|old| old.agent == event.agent && old.session == event.session
            && old.face == face && old.expires > clock) { return; }
        self.face_event = Some(AgentExpression {
            agent: event.agent, session: event.session.clone(), at,
            expires: clock + Duration::from_millis((duration_ms - age) as u64), face,
        });
    }

    pub(crate) fn face_deadline(&self, prefs: &super::Preferences) -> Option<Duration> {
        let event = self.face_event.as_ref()?;
        if !prefs.enabled(event.agent) { return None; }
        event.expires.checked_duration_since(Instant::now())
    }

    pub(super) fn agent_expression(&self, prefs: &super::Preferences) -> Option<usize> {
        if !prefs.agent { return None; }
        let pulse = self.face_event.as_ref().filter(|e| Instant::now() < e.expires && prefs.enabled(e.agent))
            .filter(|e| self.sessions.iter().any(|s| s.event.agent == e.agent && s.event.session == e.session))
            .map(|e| e.face);
        if matches!(pulse, Some(21 | 22)) {
            return pulse;
        }
        let mut active_run = false;
        for session in self.sessions.iter().filter(|s| prefs.enabled(s.event.agent)) {
            match session.event.stage {
                Stage::Waiting => return Some(26),
                Stage::Running => active_run = true,
                _ => {}
            }
        }
        pulse.or_else(|| active_run.then_some(10))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_bridge::Delivery;
    use crate::agent_reply::ReplyText;
    use std::sync::{atomic::AtomicBool, Arc};

    fn delivery(id: &str, stage: Stage, stamp: i64, answer: Option<&str>) -> Delivery {
        Delivery {
            event: Event {
                agent: Agent::WorkBuddy, session: id.into(), stage, produced_at: Some(stamp),
                origin: Default::default(), workspace: String::new(), activity: String::new(), details: String::new(),
                reply: answer.and_then(|s| ReplyText::new(s, Some("first-turn"))),
            },
            reply: None, expires: Instant::now() + Duration::from_secs(5), alive: Arc::new(AtomicBool::new(true)),
        }
    }

    #[test]
    fn capsule_desk_v303_real_ai_lifecycle_and_duplicate_delivery() {
        let mut desk = Desk::default();
        let prefs = super::super::Preferences::default();
        let now = chrono::Utc::now().timestamp_millis();
        let face = |desk: &Desk| desk.agent_expression(&prefs);
        desk.receive(delivery("build", Stage::Running, now-500, None), false);
        desk.receive(delivery("design", Stage::Ready, now-450, None), false);
        assert_eq!(face(&desk), Some(11));
        desk.receive(delivery("design", Stage::Running, now-425, None), false);
        assert_eq!(face(&desk), Some(10));
        desk.receive(delivery("design", Stage::Waiting, now-400, None), false);
        assert_eq!(face(&desk), Some(26));
        desk.receive(delivery("design", Stage::Complete, now-300, Some("清单已整理完毕")), false);
        assert_eq!(face(&desk), Some(22), "the second conversation is still running");
        let until = desk.face_event.as_ref().unwrap().expires;
        desk.receive(delivery("design", Stage::Complete, now-200, Some("清单已整理完毕")), false);
        assert_eq!(desk.face_event.as_ref().unwrap().expires, until, "a second transport did not restart the smile");
        desk.face_event.as_mut().unwrap().expires = Instant::now() - Duration::from_millis(1);
        assert_eq!(face(&desk), Some(10));
        desk.receive(delivery("design", Stage::Failed, now-100, None), false);
        assert_eq!(face(&desk), Some(21));
        desk.receive(delivery("design", Stage::Running, now-50, None), false);
        assert_eq!(face(&desk), Some(10), "new work in the same conversation immediately resumes thinking");
        desk.receive(delivery("old", Stage::Failed, now-90_000, None), false);
        desk.receive(delivery("locked", Stage::Complete, now-25, Some("锁屏时完成")), true);
        let backfill = delivery("history", Stage::Complete, now, None).event;
        desk.received_face_event(&backfill, now, now, None, false, false);
        assert_eq!(face(&desk), Some(10), "history, a cold index and locked completions do not emit faces");
        let off = super::super::Preferences { workbuddy: false, ..prefs };
        assert_eq!(desk.agent_expression(&off), None);
    }
}
