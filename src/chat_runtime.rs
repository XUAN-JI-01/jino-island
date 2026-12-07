//! Coordinate Windows notification events and explicit open requests on the GUI thread.
use super::{app, egui, OpenError, PollClock, Shell, TaskbarEvent};
use app::{Messenger, Unread};
use daozai::{
    messenger::{NotificationFilter, Target},
    system::Incoming,
};
use std::{
    sync::mpsc::TryRecvError,
    time::{Duration, Instant},
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

const PROBE: Duration = Duration::from_secs(1);
const OPEN_TIMEOUT: Duration = Duration::from_secs(4);

fn account_entry(items: &[Unread], identity: Unread) -> Option<Unread> {
    items
        .iter()
        .copied()
        .find(|old| old.source == identity.source && old.pid == identity.pid)
}

/// Remember the old window of an account only if an event can mutate it. A quiet
/// frame doesn't walk or copy the unread list. A window replaced and then restored
/// within a single batch doesn't count as a change.
#[derive(Default)]
struct Touched(Vec<(Unread, Option<Unread>)>);
impl Touched {
    fn remember(&mut self, identity: Unread, previous: Option<Unread>) {
        if self
            .0
            .iter()
            .any(|(key, _)| key.source == identity.source && key.pid == identity.pid)
        {
            return;
        }
        self.0.push((identity, previous));
    }
    fn incoming(&mut self, items: &[Unread], next: Unread) {
        let existing = account_entry(items, next);
        if existing.is_none_or(|old| next.window != 0 && old.window != next.window) {
            self.remember(next, existing);
        }
    }
    fn changed(&self, items: &[Unread]) -> bool {
        self.0
            .iter()
            .any(|(id, before)| account_entry(items, *id) != *before)
    }
}

struct Candidates {
    clients: [Messenger; Messenger::ALL.len()],
    len: usize,
}
impl Candidates {
    fn slice(&self) -> &[Messenger] {
        &self.clients[..self.len]
    }
    fn collect(
        items: &[Unread],
        changed: bool,
        poll: bool,
        enabled: impl Fn(Messenger) -> bool,
    ) -> Self {
        let mut candidates = Self {
            clients: Messenger::ALL,
            len: 0,
        };
        if !changed && !poll {
            return candidates;
        }
        for unread in items {
            let client = unread.source;
            let include = changed || (unread.pid != 0 && Messenger::OFFICE.contains(&client));
            if include && enabled(client) && !candidates.slice().contains(&client) {
                candidates.clients[candidates.len] = client;
                candidates.len += 1;
            }
        }
        candidates
    }
}

impl Shell {
    pub(super) fn confirm_messenger_open(&mut self, unread: Unread) -> bool {
        if !unread.source.enabled(&self.app.settings) {
            return false;
        }
        if Messenger::OFFICE.contains(&unread.source) {
            let active = unsafe { GetForegroundWindow() };
            if active.0 as isize != unread.window {
                return false;
            }
        }
        if !self.app.confirm_messenger_open(
            unread,
            self.conversations.windows.foreground(&[unread.source]),
        ) {
            return false;
        }
        self.conversations
            .windows
            .viewed_client(unread.source, unread.pid);
        true
    }
    pub(super) fn clear_exited_messengers(&mut self, ctx: &egui::Context) {
        self.discard_exited(ctx, &mut Touched::default());
    }
    fn discard_exited(&mut self, ctx: &egui::Context, touched: &mut Touched) {
        // Settings may have changed in the preceding frame. Do not inspect disabled clients.
        let settings = &self.app.settings;
        self.app.pending_messengers.retain(|entry| {
            let enabled = entry.source.enabled(settings);
            if !enabled {
                touched.remember(*entry, Some(*entry));
            }
            enabled
        });
        let closed = self
            .conversations
            .windows
            .exited(&self.app.pending_messengers);
        if !closed.is_empty() {
            ctx.request_repaint();
        }
        for unread in closed {
            touched.remember(unread, Some(unread));
            let opening = self
                .conversations
                .request
                .as_ref()
                .is_some_and(|(current, _)| *current == unread)
                || self
                    .conversations
                    .activating
                    .is_some_and(|(current, _)| current == unread);
            self.app.discard_unread(unread);
            if opening {
                self.app.messenger_unavailable(
                    daozai::tr!("{} 账号已退出", "{} has closed";unread.source.name()),
                );
            }
        }
        self.conversations.last_probe = PollClock::now();
    }
    fn taskbar_events(&mut self, ctx: &egui::Context, touched: &mut Touched) {
        for event in self
            .conversations
            .windows
            .poll_taskbar(ctx, &self.app.settings)
        {
            match event {
                TaskbarEvent::Status(client, info) => self.app.set_messenger_status(client, info),
                TaskbarEvent::Message(key, window) => {
                    if let Some(unread) = self.conversations.windows.register_taskbar(key, window) {
                        touched.incoming(&self.app.pending_messengers, unread);
                        self.app.receive_messenger_reminder(unread);
                    }
                }
            }
        }
    }
    fn toast_events(&mut self, ctx: &egui::Context, touched: &mut Touched) {
        let desired = NotificationFilter::active(&self.app.settings);
        if self.conversations.filter != desired {
            self.conversations.toasts.take();
            self.conversations.filter = desired;
            if desired.is_some() {
                match daozai::system::connect_with_settings(ctx.clone(), &self.app.settings) {
                    Ok(listener) => self.conversations.toasts = Some(listener),
                    Err(_) => {
                        self.app.listener_status = daozai::tr!(
                            "Windows 暂未提供通知正文，可在系统通知权限中允许访问。",
                            "Allow access to app notifications in Windows to receive previews."
                        )
                        .into()
                    }
                }
            }
        }
        let Some(listener) = self.conversations.toasts.as_ref() else {
            return;
        };
        listener.taskbar_settings(&self.app.settings);
        while let Some(event) = self
            .conversations
            .toasts
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            match event {
                Incoming::Status(text) => self.app.listener_status = text,
                Incoming::Revoked => {
                    self.conversations.toasts.take();
                    if self.app.settings.read_notifications {
                        self.app.settings.read_notifications = false;
                        self.app.settings.save();
                    }
                    self.conversations.filter = NotificationFilter::active(&self.app.settings);
                    self.app.listener_status = daozai::tr!(
                        "Windows 通知访问权限已关闭。",
                        "Windows notification access is disabled."
                    )
                    .into();
                }
                Incoming::Message(app, id, body, target, app_id, key) => {
                    let unread = if let Some(target) = target {
                        if !target.unread.source.enabled(&self.app.settings)
                            || self.conversations.windows.track(target) == Err(OpenError::Exited)
                        {
                            continue;
                        }
                        touched.incoming(&self.app.pending_messengers, target.unread);
                        Some(target.unread)
                    } else {
                        None
                    };
                    self.app
                        .receive_toast(app, id, body, unread, app_id, Some(key));
                }
            }
        }
    }
    pub(super) fn poll_messages(&mut self, ctx: &egui::Context, focus_changed: bool) {
        let mut touched = Touched::default();
        self.taskbar_events(ctx, &mut touched);
        self.toast_events(ctx, &mut touched);
        let due = self.conversations.last_probe.ready(PROBE);
        if due || touched.changed(&self.app.pending_messengers) {
            self.discard_exited(ctx, &mut touched);
        }
        if !self.app.pending_messengers.is_empty() {
            ctx.request_repaint_after(PROBE);
            let changed = focus_changed || touched.changed(&self.app.pending_messengers);
            let sources =
                Candidates::collect(&self.app.pending_messengers, changed, due, |client| {
                    client.enabled(&self.app.settings)
                });
            if let Some((client, pid)) = self.conversations.windows.foreground(sources.slice()) {
                if self
                    .app
                    .pending_messengers
                    .iter()
                    .any(|unread| unread.viewed_by(client, pid))
                {
                    self.conversations.windows.viewed_client(client, pid);
                    self.app.viewed_client(client, pid);
                }
            }
        }
        self.poll_open_result(ctx);
        if let Some((key, started)) = self.conversations.activating {
            if !self.app.pending_messengers.contains(&key) {
                self.conversations.activating = None;
            } else if started.elapsed() >= OPEN_TIMEOUT {
                self.conversations.activating = None;
                if !self.confirm_messenger_open(key) {
                    self.app.messenger_unavailable(daozai::tr!("{}尚未切到前台，可点图标重试","{} did not come to the foreground. Click the icon to retry.";key.source.name()));
                }
            }
        }
    }
    fn poll_open_result(&mut self, ctx: &egui::Context) {
        let Some((key, rx)) = &self.conversations.request else {
            return;
        };
        let key = *key;
        if !self.app.pending_messengers.contains(&key) {
            self.conversations.request = None;
            return;
        }
        let received = rx.try_recv();
        if matches!(received, Err(TryRecvError::Empty)) {
            return;
        }
        self.conversations.request = None;
        match received{
            Ok(Ok(opened))=>self.opened_chat(ctx,key,opened),
            Ok(Err(error))=>{
                if error==OpenError::Exited{self.app.discard_unread(key);}
                else if key.source.adapter().dismiss_unread{self.app.reveal_messenger_notice(key);}
                self.app.messenger_unavailable(error.message(key.source));
            }
            Err(_)=>self.app.messenger_unavailable(daozai::tr!("{} 暂时无法响应，请重试","{} is unavailable. Try again.";key.source.name())),
        }
    }
    fn opened_chat(&mut self, ctx: &egui::Context, key: Unread, opened: Target) {
        if key != opened.unread {
            if self
                .conversations
                .windows
                .replace_opened(key, opened)
                .is_err()
            {
                self.app.reveal_messenger_notice(key);
                self.app
                    .messenger_unavailable(OpenError::Unavailable.message(key.source));
                return;
            }
            self.app.receive_messenger_reminder(opened.unread);
        }
        if !self.confirm_messenger_open(opened.unread) {
            self.conversations.activating = Some((opened.unread, Instant::now()));
            ctx.request_repaint_after(OPEN_TIMEOUT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restored_office_accounts_are_rechecked_and_candidates_keep_the_event_order() {
        let known = |source, pid, window| Unread {
            source,
            pid,
            window,
        };
        let rows = [
            known(Messenger::Feishu, 21, 42),
            Unread::of(Messenger::DingTalk),
            known(Messenger::Wechat, 22, 43),
            known(Messenger::Feishu, 24, 45),
        ];
        assert_eq!(
            Candidates::collect(&rows, true, false, |_| true).slice(),
            &[Messenger::Feishu, Messenger::DingTalk, Messenger::Wechat]
        );
        assert!(Candidates::collect(&rows, false, false, |_| true)
            .slice()
            .is_empty());
        assert_eq!(
            Candidates::collect(&rows, false, true, |_| true).slice(),
            &[Messenger::Feishu]
        );
        assert_eq!(
            Candidates::collect(&rows, true, false, |c| c == Messenger::Wechat).slice(),
            &[Messenger::Wechat]
        );
    }
    #[test]
    fn event_batches_track_replacements_and_cancelled_entries_without_cloning_unrelated_rows() {
        let a = Unread {
            source: Messenger::Wechat,
            pid: 10,
            window: 100,
        };
        let other = Unread {
            source: Messenger::Wechat,
            pid: 11,
            window: 120,
        };
        let replacement = Unread { window: 101, ..a };
        let mut delta = Touched::default();
        delta.incoming(&[a, other], a);
        delta.incoming(&[a, other], Unread { window: 0, ..a });
        assert_eq!(delta.0.capacity(), 0);
        delta.incoming(&[a, other], replacement);
        assert!(delta.changed(&[replacement, other]));
        delta.incoming(&[replacement, other], a);
        assert!(!delta.changed(&[a, other]));
        assert_eq!(delta.0.len(), 1);
        let mut delta = Touched::default();
        delta.incoming(&[a], other);
        assert!(delta.changed(&[a, other]));
        delta.remember(other, Some(other));
        assert!(!delta.changed(&[a]));
    }
}

#[derive(Default)]
pub(crate) struct Conversations {
    pub(crate) windows: daozai::messenger::Runtime,
    pub(crate) toasts: Option<daozai::system::Notifications>,
    pub(crate) filter: Option<NotificationFilter>,
    pub(crate) activating: Option<(Unread, Instant)>,
    pub(crate) request: Option<(Unread, std::sync::mpsc::Receiver<Result<Target, OpenError>>)>,
    pub(crate) last_probe: PollClock,
}
impl Conversations {
    pub(crate) fn new(
        toasts: Option<daozai::system::Notifications>,
        filter: Option<NotificationFilter>,
    ) -> Self {
        Self {
            toasts,
            filter,
            ..Self::default()
        }
    }
}
