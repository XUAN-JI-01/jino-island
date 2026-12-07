//! Native Windows notifications. Content is inspected only after evaluating the enabled sources.
use super::{
    notification_wake::{NotificationEvent, NotificationLog},
    toast_history::{NotificationBaseline, ToastVersion},
    toast_signals::wait_for_notification_refresh,
};
use crate::{
    message_source::Source,
    messenger::{Capture, Messenger, NotificationFilter, Target, ToastAccounts},
    model::Settings,
};
use eframe::egui::Context;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU16, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc,
    },
};
use windows::{
    core::{Error, Result, HSTRING},
    Foundation::{Collections::IVectorView, EventRegistrationToken, TypedEventHandler},
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
    UI::Notifications::{
        Management::{
            UserNotificationListener as Listener, UserNotificationListenerAccessStatus as Access,
        },
        NotificationKinds, NotificationSetting, ToastNotificationManager, UserNotification,
        UserNotificationChangedEventArgs,
    },
};

pub enum Incoming {
    Revoked,
    Status(String),
    Message(String, String, String, Option<Target>, String, (u32, i64)),
}
pub struct Notifications {
    pub(super) incoming: Receiver<Incoming>,
    pub(super) stop: Arc<NotificationEvent>,
    pub(super) change: Arc<NotificationEvent>,
    pub(super) taskbar_mask: Arc<AtomicU16>,
}
fn enabled(settings: &Settings) -> u16 {
    Source::all()
        .filter(|s| s.enabled(settings))
        .fold(0, |bits, s| bits | s.bit())
}
impl Notifications {
    pub fn try_recv(&self) -> std::result::Result<Incoming, mpsc::TryRecvError> {
        self.incoming.try_recv()
    }
    pub fn taskbar_settings(&self, settings: &Settings) {
        let mask = enabled(settings);
        if self.taskbar_mask.swap(mask, Ordering::Relaxed) != mask {
            self.change.signal();
        }
    }
}
impl Drop for Notifications {
    fn drop(&mut self) {
        self.stop.signal();
    }
}
pub(super) fn sender_identity(
    id: &str,
    display: &str,
    last: Option<Messenger>,
) -> (String, String) {
    let (id, display) = (id.trim(), display.trim());
    let known = if id.is_empty() {
        last.or_else(|| {
            Messenger::ALL.iter().copied().find(|c| {
                c.adapter()
                    .display_names
                    .iter()
                    .any(|n| n.eq_ignore_ascii_case(display))
            })
        })
    } else {
        Messenger::from_notification_id(id)
    };
    if let Some(c) = known {
        return (c.name().to_owned(), c.adapter().notification_id.to_owned());
    }
    let name = if display.is_empty() {
        "Windows 通知"
    } else {
        display
    };
    let id = if id.is_empty() { name } else { id };
    let title = Source::identify(name, id).map(|s| s.name()).unwrap_or(name);
    (title.to_owned(), id.to_owned())
}
fn body_of(notice: &UserNotification) -> Result<String> {
    let bindings = notice.Notification()?.Visual()?.Bindings()?;
    let mut best = String::new();
    let mut lines = 0;
    for index in 0..bindings.Size()?.min(8) {
        let Ok(nodes) = bindings.GetAt(index).and_then(|b| b.GetTextElements()) else {
            continue;
        };
        let mut text = String::new();
        let mut count = 0;
        for i in 0..nodes.Size()?.min(24) {
            let Ok(line) = nodes.GetAt(i).and_then(|n| n.Text()) else {
                continue;
            };
            let line = line.to_string();
            if line.trim().is_empty() {
                continue;
            }
            let remaining = 32_768usize.saturating_sub(text.len() + 1);
            if remaining == 0 {
                break;
            }
            let mut bytes = line.len().min(remaining);
            while !line.is_char_boundary(bytes) {
                bytes -= 1;
            }
            if bytes == 0 {
                break;
            }
            if count > 0 {
                text.push('\n');
            }
            text.push_str(&line[..bytes]);
            count += 1;
        }
        if count > lines {
            best = text;
            lines = count;
        }
    }
    Ok(best)
}
fn channel_status(client: Messenger) -> String {
    let id = HSTRING::from(client.adapter().notification_id);
    let name = client.name();
    match ToastNotificationManager::CreateToastNotifierWithId(&id).and_then(|n| n.Setting()) {
        Ok(NotificationSetting::Enabled) => {
            crate::tr!("{} 系统通知通道可用","{} notifications are available";name)
        }
        Ok(NotificationSetting::DisabledForApplication) => {
            crate::tr!("{} 系统通知已关闭，请在 Windows 设置中开启","{} notifications are disabled in Windows settings";name)
        }
        Ok(NotificationSetting::DisabledForUser) => crate::tr!(
            "Windows 系统通知已关闭",
            "Windows notifications are turned off"
        )
        .into(),
        Ok(NotificationSetting::DisabledByGroupPolicy) => {
            crate::tr!("系统策略禁止通知", "Notifications are blocked by policy").into()
        }
        _ => crate::tr!("{} 的通知通道尚未就绪","{} notifications are unavailable";name),
    }
}
struct Subscription(Listener, EventRegistrationToken);
impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.0.RemoveNotificationChanged(self.1);
    }
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}
struct Output {
    send: SyncSender<Incoming>,
    ctx: Context,
    last_note: String,
}
impl Output {
    fn push(&self, msg: Incoming) -> bool {
        if self.send.send(msg).is_err() {
            return false;
        }
        self.ctx.request_repaint();
        true
    }
    fn status(&mut self, note: String) -> bool {
        if self.last_note == note {
            return true;
        }
        self.last_note.clone_from(&note);
        self.push(Incoming::Status(note))
    }
    fn revoke(&mut self) {
        self.push(Incoming::Revoked);
        self.status(
            crate::tr!(
                "Windows 未授予通知读取权限，可在系统设置中调整。",
                "Windows notification permission is disabled. You can change it in Settings."
            )
            .to_owned(),
        );
    }
}
struct Watch {
    stop: Arc<NotificationEvent>,
    change: Arc<NotificationEvent>,
    sources: Arc<AtomicU16>,
    filter: NotificationFilter,
    history: NotificationBaseline,
    accounts: ToastAccounts,
}
impl Watch {
    fn one(
        &mut self,
        notice: UserNotification,
        items: &mut HashMap<u32, ToastVersion>,
        mask: u16,
    ) -> Result<Option<(i64, Incoming)>> {
        let id = notice.Id()?;
        let time = notice.CreationTime()?.UniversalTime;
        if let Some(known) = self.history.unchanged_other(id, time) {
            items.insert(id, known);
            return Ok(None);
        }
        let app = notice.AppInfo().ok();
        let aumid = app
            .as_ref()
            .and_then(|a| a.AppUserModelId().ok())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let title = app
            .and_then(|a| a.DisplayInfo().ok())
            .and_then(|d| d.DisplayName().ok())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let fallback = self.history.previous(id, time).and_then(|v| v.client);
        let (label, identity) = sender_identity(&aumid, &title, fallback);
        let client = Messenger::from_notification_id(&identity)
            .or_else(|| crate::messenger::taskbar_client(&label, &identity));
        if !self.filter.includes(&label, &identity, mask) {
            items.insert(id, ToastVersion::new(time, client, None));
            return Ok(None);
        }
        let known_source = Source::identify(&label, &identity).is_some();
        let need_body =
            known_source || self.history.previous.is_some() || time > self.history.started;
        let body = if need_body {
            body_of(&notice)
        } else {
            Ok(String::new())
        };
        let (stamp, preview) = self.history.observe(id, time, client, known_source, body);
        items.insert(id, stamp);
        let Some(text) = preview.filter(|s| !s.trim().is_empty()) else {
            return Ok(None);
        };
        let target = client
            .filter(|c| c.adapter().capture == Capture::SystemToast)
            .and_then(|c| self.accounts.target(c, id, time));
        Ok(Some((
            time,
            Incoming::Message(label, identity, text, target, aumid, (id, time)),
        )))
    }
    fn snapshot(
        &mut self,
        notices: IVectorView<UserNotification>,
        mask: u16,
        sink: &mut Output,
    ) -> Result<Option<(u32, bool)>> {
        let count = notices.Size()?;
        let mut items = HashMap::with_capacity((count as usize).min(512));
        let mut messages = Vec::new();
        let mut complete = true;
        for i in 0..count {
            if self.stop.is_signaled() {
                return Ok(None);
            }
            match notices.GetAt(i).and_then(|n| self.one(n, &mut items, mask)) {
                Ok(Some(entry)) => messages.push(entry),
                Ok(None) => {}
                Err(_) => complete = false,
            }
        }
        self.history.finish(items, complete);
        self.accounts.retain(|client, id, t| {
            self.history
                .previous(id, t)
                .is_some_and(|s| s.client == Some(client))
        });
        messages.sort_by_key(|(time, _)| *time);
        for (_, notice) in messages {
            if !sink.push(notice) {
                return Ok(None);
            }
        }
        Ok(Some((count, complete)))
    }
    fn run(&mut self, access: impl FnOnce() -> Result<Access>, sink: &mut Output) -> Result<()> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        let _apt = Apartment;
        if access()? != Access::Allowed {
            sink.revoke();
            return Ok(());
        }
        let listener = Listener::Current()?;
        let wake = self.change.clone();
        let callback =
            TypedEventHandler::<Listener, UserNotificationChangedEventArgs>::new(move |_, _| {
                wake.signal();
                Ok(())
            });
        let sub = listener
            .NotificationChanged(&callback)
            .ok()
            .map(|token| Subscription(listener.clone(), token));
        let mut fallback = None;
        let mut channels = String::new();
        let mut last_mask = None;
        while !self.stop.is_signaled() {
            let mask = self.sources.load(Ordering::Relaxed);
            if last_mask != Some(mask) {
                channels = Messenger::ALL
                    .into_iter()
                    .filter(|c| c.adapter().capture == Capture::SystemToast)
                    .filter(|c| {
                        self.filter
                            .includes(c.name(), c.adapter().notification_id, mask)
                    })
                    .map(channel_status)
                    .collect::<Vec<_>>()
                    .join("\n");
                last_mask = Some(mask);
            }
            if sub.is_none() && fallback.is_none() {
                fallback = NotificationLog::subscribe().ok();
            }
            let incoming = match listener.GetAccessStatus() {
                Ok(Access::Allowed) => {
                    self.accounts.sample_enabled(mask);
                    listener
                        .GetNotificationsAsync(NotificationKinds::Toast)
                        .and_then(|pending| pending.get())
                        .and_then(|list| self.snapshot(list, mask, sink))
                }
                Ok(_) => {
                    sink.revoke();
                    return Ok(());
                }
                Err(error) => Err(error),
            };
            let retry = match incoming {
                Ok(None) => return Ok(()),
                Ok(Some((n, complete))) => {
                    let note = match self.filter {
                        NotificationFilter::Only(client) => {
                            crate::tr!("仅监听 {} · {}","Listening to {} · {}";client.name(),channels)
                        }
                        NotificationFilter::Selected => crate::tr!(
                            "正在接收已开启应用的 Windows 通知",
                            "Listening for notifications from enabled apps"
                        )
                        .to_owned(),
                        NotificationFilter::All => {
                            crate::tr!("正在监听 Windows 通知 · 当前可见 {} 条\n{}","Windows notifications · {} visible\n{}";n,channels)
                        }
                    };
                    if !sink.status(note) {
                        return Ok(());
                    }
                    !complete
                }
                Err(e) => {
                    if !sink.status(crate::tr!("Windows 通知暂时读取失败：{} · 将自动重试","Windows notification read failed: {}. Retrying.";e.code())){return Ok(());}
                    true
                }
            };
            let sample = mask & Source::Client(Messenger::Qq).bit() != 0;
            if !wait_for_notification_refresh(
                &self.stop,
                &self.change,
                sub.is_some(),
                &mut fallback,
                retry,
                sample,
                || {
                    self.accounts
                        .sample_enabled(self.sources.load(Ordering::Relaxed))
                },
            )? {
                return Ok(());
            }
        }
        Ok(())
    }
}
pub fn connect(ctx: Context, filter: NotificationFilter) -> Result<Notifications> {
    open(ctx, filter, u16::MAX)
}
pub fn connect_with_settings(ctx: Context, s: &Settings) -> Result<Notifications> {
    open(ctx, NotificationFilter::for_settings(s), enabled(s))
}
fn open(ctx: Context, filter: NotificationFilter, mask: u16) -> Result<Notifications> {
    // A first-time permission dialog belongs to the UI thread. A denied permission stays denied.
    let history = NotificationBaseline::default();
    let service = Listener::Current()?;
    let status = service.GetAccessStatus()?;
    let pending = if status == Access::Unspecified {
        Some(service.RequestAccessAsync()?)
    } else {
        None
    };
    let (send, incoming) = mpsc::sync_channel(32);
    let view = Notifications {
        incoming,
        stop: Arc::new(NotificationEvent::new(true)?),
        change: Arc::new(NotificationEvent::new(false)?),
        taskbar_mask: Arc::new(AtomicU16::new(mask)),
    };
    let mut watcher = Watch {
        stop: view.stop.clone(),
        change: view.change.clone(),
        sources: view.taskbar_mask.clone(),
        filter,
        accounts: ToastAccounts::default(),
        history,
    };
    std::thread::Builder::new().name("island-toast-listener".into()).spawn(move||{
        let mut sink=Output{send,ctx,last_note:String::new()};
        let access=||match pending{Some(request)=>request.get(),None=>Ok(status)};
        if let Err(err)=watcher.run(access,&mut sink){sink.status(crate::tr!("无法读取 Windows 通知（{}），请检查通知访问权限。","Could not read Windows notifications ({}). Check notification permissions.";err.code()));}
    }).map_err(|_|Error::from_win32())?;
    Ok(view)
}
