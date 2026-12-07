//! Native account lifetimes, registered taskbar subscriptions, and user-requested activation.
mod platform;
use super::{AccountHistory, Capture, Messenger, OpenError, Target, Unread};
use crate::model::{Settings, WechatWakeMethod, WechatWakeShortcut};
pub(crate) use platform::*;
use std::{
    collections::HashMap,
    sync::mpsc,
    time::{Duration, Instant},
};
#[cfg(test)]
use windows::Win32::Foundation::LPARAM;
use windows::{
    core::Owned,
    Win32::{
        Foundation::{ERROR_INVALID_PARAMETER, HANDLE, HWND, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{
            OpenProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SYNCHRONIZE,
        },
        UI::WindowsAndMessaging::*,
    },
};
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) struct TaskbarNotice {
    pub(crate) pid: u32,
    pub(crate) window: isize,
    pub(crate) started: Option<u64>,
}
pub(crate) trait TaskbarSource {
    fn registered(&self) -> bool;
    fn take(&self) -> Vec<TaskbarNotice>;
    fn forget(&self, pid: u32);
}
pub(crate) struct NativeAdapter {
    pub paths: fn() -> Vec<String>,
    pub main_frame: fn(&str, u32, u32) -> bool,
    pub accounts: Option<fn(&[String]) -> Option<Vec<Target>>>,
    pub ready: fn(Target) -> bool,
    pub strict_window: bool,
    pub open: fn(Target, &[String], bool) -> Result<Target, OpenError>,
    pub taskbar: Option<fn(eframe::egui::Context) -> Result<Box<dyn TaskbarSource>, String>>,
}
pub fn describe_foreground() -> String {
    if unsafe { GetForegroundWindow() }.0.is_null() {
        "没有前台窗口".into()
    } else {
        "有前台窗口".into()
    }
}
pub fn trace(event: impl AsRef<str>) {
    // Diagnostics store only the outcome; a foreground transition can name unrelated apps.
    let event = event.as_ref();
    if event.starts_with("唤起 ") && event.contains("失败") {
        crate::resources::append_log(
            &crate::model::config_dir().join("diagnostics"),
            "messenger-events",
            "消息客户端打开失败",
        );
    }
}
thread_local! {static WAKE_STEPS:std::cell::RefCell<Vec<String>>=const{std::cell::RefCell::new(Vec::new())};}
pub(crate) fn wake_step(step: impl Into<String>) {
    WAKE_STEPS.with_borrow_mut(|buffer| {
        if buffer.len() < 24 {
            buffer.push(step.into());
        }
    });
}
pub(crate) fn describe_window(h: HWND) -> String {
    unsafe {
        if !IsWindow(h).as_bool() {
            return format!("{:#x} 已不存在", h.0 as usize);
        }
        let visible = if IsWindowVisible(h).as_bool() {
            ""
        } else {
            " 隐藏"
        };
        let minimized = if IsIconic(h).as_bool() {
            " 最小化"
        } else {
            ""
        };
        format!(
            "{:#x} {}{visible}{minimized} 进程 {}",
            h.0 as usize,
            class_name(h),
            window_pid(h)
        )
    }
}
fn wake_line(
    title: &str,
    steps: &[String],
    error: Option<&OpenError>,
    elapsed: Duration,
) -> String {
    let chain = if steps.is_empty() {
        "-".to_owned()
    } else {
        steps.join(" → ")
    };
    let status = error.map_or_else(
        || "已发出打开请求".to_owned(),
        |reason| format!("失败 {reason:?}"),
    );
    format!(
        "{title} → {chain} → 结果:{status} 用时{}ms",
        elapsed.as_millis()
    )
}
#[cfg(test)]
thread_local! {static LAST_WAKE:std::cell::RefCell<String>=const{std::cell::RefCell::new(String::new())};}
#[cfg(test)]
pub(crate) fn take_wake_steps() -> Vec<String> {
    WAKE_STEPS.with_borrow_mut(std::mem::take)
}

pub enum TaskbarEvent {
    Status(Messenger, String),
    Message(Unread, Option<Target>),
}
struct TaskbarEntry {
    client: Messenger,
    source: Option<Box<dyn TaskbarSource>>,
    retry: Option<Instant>,
    status: String,
}
struct ToastEntry {
    client: Messenger,
    paths: Vec<String>,
    history: AccountHistory,
}
#[derive(Default)]
pub struct ToastAccounts {
    entries: Vec<ToastEntry>,
}
impl ToastAccounts {
    pub fn sample_enabled(&mut self, mask: u16) {
        self.sample_with(mask, client_paths, |id, paths| (id.adapter().native.accounts?)(paths))
    }
    fn sample_with(
        &mut self,
        mask: u16,
        locate: impl Fn(Messenger) -> Vec<String>,
        mut discover: impl FnMut(Messenger, &[String]) -> Option<Vec<Target>>,
    ) {
        let eligible =
            |client: Messenger| mask & crate::message_source::Source::Client(client).bit() != 0;
        self.entries.retain(|entry| eligible(entry.client));
        for client in Messenger::ALL {
            if client.adapter().capture != Capture::SystemToast
                || !eligible(client)
                || client.adapter().native.accounts.is_none()
            {
                continue;
            }
            let index = self
                .entries
                .iter()
                .position(|entry| entry.client == client)
                .unwrap_or_else(|| {
                    self.entries.push(ToastEntry {
                        client,
                        paths: locate(client),
                        history: AccountHistory::new(client),
                    });
                    self.entries.len() - 1
                });
            let entry = &mut self.entries[index];
            let result = discover(client, &entry.paths);
            let ticks = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .and_then(|time| i64::try_from(time.as_nanos() / 100).ok())
                .and_then(|elapsed| elapsed.checked_add(116_444_736_000_000_000));
            match ticks {
                Some(at) => entry.history.observe(at, result),
                None => entry.history.observe(0, None),
            }
        }
    }
    pub fn target(&mut self, client: Messenger, id: u32, created: i64) -> Option<Target> {
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.client == client)?;
        entry
            .history
            .target(id, created, client.adapter().native.ready)
    }
    pub fn retain(&mut self, has: impl Fn(Messenger, u32, i64) -> bool) {
        self.entries
            .iter_mut()
            .for_each(|entry| entry.history.retain(|id, t| has(entry.client, id, t)));
    }
}
pub struct Runtime {
    processes: HashMap<u32, Option<Owned<HANDLE>>>,
    targets: HashMap<Unread, Target>,
    taskbar: Vec<TaskbarEntry>,
}
impl Default for Runtime {
    fn default() -> Self {
        let taskbar = Messenger::ALL
            .iter()
            .copied()
            .filter(|id| id.adapter().native.taskbar.is_some())
            .map(|client| TaskbarEntry {
                client,
                source: None,
                retry: None,
                status: String::new(),
            })
            .collect();
        Self {
            taskbar,
            targets: HashMap::new(),
            processes: HashMap::new(),
        }
    }
}
impl TaskbarEntry {
    fn update(
        &mut self,
        ctx: &eframe::egui::Context,
        s: &Settings,
        events: &mut Vec<TaskbarEvent>,
    ) {
        let local = (self.client.adapter().enabled)(s);
        let mut changed = None;
        if !s.notifications || !local {
            self.retry = None;
            self.source = None;
            let status = if local {
                "未在监听 · 提醒总开关已关闭"
            } else {
                ""
            };
            if self.status != status {
                changed = Some(status.to_owned());
            }
        } else {
            if self.source.as_ref().is_some_and(|s| !s.registered()) {
                self.source = None;
            }
            if self.source.is_none() && self.retry.is_none_or(|deadline| deadline <= Instant::now())
            {
                if let Some(start) = self.client.adapter().native.taskbar {
                    match start(ctx.clone()) {
                        Ok(sub) => {
                            self.source = Some(sub);
                            self.retry = None;
                            changed =
                                Some(format!("正在监听 · {}任务栏闪动时提醒", self.client.name()));
                        }
                        Err(reason) => {
                            self.retry = Some(Instant::now() + Duration::from_secs(10));
                            changed = Some(format!("{reason} · 10 秒后重试"));
                        }
                    }
                }
            }
        }
        if let Some(status) = changed.filter(|s| s != &self.status) {
            self.status = status;
            events.push(TaskbarEvent::Status(self.client, self.status.clone()));
        }
        if let Some(sub) = &self.source {
            for event in sub.take() {
                if event.pid == 0 && !self.client.adapter().keep_unidentified {
                    continue;
                }
                let unread = Unread {
                    source: self.client,
                    pid: event.pid,
                    window: event.window,
                };
                events.push(TaskbarEvent::Message(
                    unread,
                    event.started.map(|started| Target { unread, started }),
                ));
            }
        }
    }
}
impl Runtime {
    pub fn foreground(&self, sources: &[Messenger]) -> Option<(Messenger, u32)> {
        if sources.is_empty() {
            return None;
        }
        let window = unsafe { GetForegroundWindow() };
        let matched = sources.iter().find_map(|&client| {
            self.foreground_at(window, client, &client_paths(client))
                .map(|pid| (client, pid))
        })?;
        (window == unsafe { GetForegroundWindow() }).then_some(matched)
    }
    fn foreground_at(&self, h: HWND, client: Messenger, paths: &[String]) -> Option<u32> {
        let front = unsafe { main_pid_at_window(h, client, paths) }?;
        let native = client.adapter().native;
        let owner = if client == Messenger::Qq {
            self.qq_account_pid(front, &(native.accounts?)(paths)?, &parent_processes())?
        } else {
            front
        };
        let mut seen = false;
        for target in self
            .targets
            .values()
            .filter(|t| t.unread.pid == owner && t.unread.source == client)
        {
            seen = true;
            let ready = if Messenger::OFFICE.contains(&client) {
                super::desktop::matches_foreground(*target, h, paths)
            } else {
                (native.ready)(*target)
            };
            if !ready {
                return None;
            }
        }
        (seen || !client.adapter().keep_unidentified).then_some(owner)
    }
    fn qq_account_pid(
        &self,
        pid: u32,
        accounts: &[Target],
        parents: &HashMap<u32, u32>,
    ) -> Option<u32> {
        let mut owners = Vec::new();
        for row in accounts.iter().filter(|r| r.unread.source == Messenger::Qq) {
            if !owners.contains(&row.unread.pid) {
                owners.push(row.unread.pid);
            }
        }
        let owner = account_tray_pid(pid, &owners, parents)?;
        self.targets
            .keys()
            .any(|key| key.source == Messenger::Qq && key.pid == owner)
            .then_some(owner)
    }
    pub fn poll_taskbar(&mut self, ctx: &eframe::egui::Context, s: &Settings) -> Vec<TaskbarEvent> {
        let mut events = Vec::new();
        for slot in &mut self.taskbar {
            slot.update(ctx, s, &mut events);
        }
        events
    }
    pub fn viewed_client(&self, client: Messenger, pid: u32) {
        if pid != 0 {
            self.forget(client, pid);
        }
    }
    fn forget(&self, client: Messenger, pid: u32) {
        if let Some(sub) = self
            .taskbar
            .iter()
            .find(|e| e.client == client)
            .and_then(|e| e.source.as_ref())
        {
            sub.forget(pid);
        }
    }
    fn register(&mut self, target: Target, process: Owned<HANDLE>) -> Result<(), OpenError> {
        let key = target.unread;
        if key.source.adapter().native.strict_window
            && (key.window == 0
                || (!Messenger::OFFICE.contains(&key.source) && !original_window_exists(key)))
        {
            return Err(OpenError::Unavailable);
        }
        self.processes.insert(key.pid, Some(process));
        self.targets.insert(key, target);
        Ok(())
    }
    pub fn track(&mut self, target: Target) -> Result<(), OpenError> {
        let handle = check_process(target)?;
        self.register(target, handle)
    }
    fn track_unread(&mut self, unread: Unread) -> Result<(), OpenError> {
        if unread.pid == 0 {
            return Err(OpenError::Unidentified);
        }
        let handle = process_handle(unread.pid, true)?;
        let started = process_started(*handle).ok_or(OpenError::Unavailable)?;
        if unsafe { WaitForSingleObject(*handle, 0) } != WAIT_TIMEOUT {
            return Err(OpenError::Exited);
        }
        self.register(Target { unread, started }, handle)
    }
    pub fn register_taskbar(&mut self, unread: Unread, target: Option<Target>) -> Option<Unread> {
        if unread.pid == 0 {
            return Some(unread);
        }
        let office = Messenger::OFFICE.contains(&unread.source);
        let result = if office {
            target
                .filter(|t| t.unread == unread)
                .ok_or(OpenError::Unavailable)
                .and_then(|t| self.track(t))
        } else {
            self.track_unread(unread)
        };
        match result {
            Err(OpenError::Exited) => None,
            Err(_) if office => Some(Unread::of(unread.source)),
            _ => Some(unread),
        }
    }
    pub fn replace_opened(&mut self, old: Unread, new: Target) -> Result<(), OpenError> {
        let saved = self.targets.get(&old).ok_or(OpenError::Unavailable)?;
        if old.pid != new.unread.pid
            || old.source != new.unread.source
            || saved.started != new.started
            || original_window_exists(old)
            || !original_window_exists(new.unread)
        {
            return Err(OpenError::Unavailable);
        }
        self.track(new)?;
        self.targets.remove(&old);
        Ok(())
    }
    pub fn request(&self, unread: Unread, s: &Settings) -> OpenRequest {
        let allow_tray = (unread.source.adapter().tray_enabled)(s);
        let shortcut = match (unread.source, s.wechat_wake_method, allow_tray) {
            (Messenger::Wechat, WechatWakeMethod::Shortcut, true) => {
                WechatWakeShortcut::parse(&s.wechat_wake_shortcut)
            }
            _ => None,
        };
        OpenRequest {
            unread,
            target: self.targets.get(&unread).copied(),
            allow_tray,
            shortcut,
        }
    }
    pub fn exited(&mut self, unreads: &[Unread]) -> Vec<Unread> {
        let expired = self.exited_with(unreads, client_processes);
        for key in &expired {
            self.forget(key.source, key.pid);
        }
        expired
    }
    fn exited_with(
        &mut self,
        items: &[Unread],
        mut discover: impl FnMut(Messenger) -> Option<Vec<u32>>,
    ) -> Vec<Unread> {
        self.targets.retain(|unread, _| items.contains(unread));
        self.processes
            .retain(|pid, _| items.iter().any(|k| k.pid == *pid));
        let mut absent = HashMap::new();
        let mut expired = Vec::new();
        for &key in items {
            let ended = if key.pid == 0 {
                *absent
                    .entry(key.source)
                    .or_insert_with(|| discover(key.source).is_some_and(|pids| pids.is_empty()))
            } else {
                let slot = self.processes.entry(key.pid).or_default();
                match slot {
                    Some(h) => unsafe { WaitForSingleObject(**h, 0) == WAIT_OBJECT_0 },
                    None => match process_handle(key.pid, false) {
                        Ok(h) => {
                            let ended = unsafe { WaitForSingleObject(*h, 0) == WAIT_OBJECT_0 };
                            *slot = Some(h);
                            ended
                        }
                        Err(reason) => reason == OpenError::Exited,
                    },
                }
            };
            if ended {
                expired.push(key);
            }
        }
        expired
    }
}
fn process_handle(pid: u32, query: bool) -> Result<Owned<HANDLE>, OpenError> {
    let access = if query {
        PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION
    } else {
        PROCESS_SYNCHRONIZE
    };
    unsafe { OpenProcess(access, false, pid).map(|raw| Owned::new(raw)) }.map_err(|e| {
        if e.code() == windows::core::HRESULT::from_win32(ERROR_INVALID_PARAMETER.0) {
            OpenError::Exited
        } else {
            OpenError::Unavailable
        }
    })
}
fn check_process(target: Target) -> Result<Owned<HANDLE>, OpenError> {
    let h = process_handle(target.unread.pid, true)?;
    if process_started(*h).ok_or(OpenError::Unavailable)? != target.started {
        return Err(OpenError::Exited);
    }
    match unsafe { WaitForSingleObject(*h, 0) } {
        WAIT_TIMEOUT => Ok(h),
        WAIT_OBJECT_0 => Err(OpenError::Exited),
        _ => Err(OpenError::Unavailable),
    }
}
fn resolve_open_target(target: Target, paths: &[String]) -> Result<Target, OpenError> {
    let key = target.unread;
    if !key.source.adapter().native.strict_window || original_window_exists(key) {
        return Ok(target);
    }
    if Messenger::OFFICE.contains(&key.source) {
        if let Some(new) = super::desktop::rebuild_target(target, paths) {
            wake_step("原主窗口已重建");
            return Ok(new);
        }
    }
    wake_step("原窗口已失效，无法确认唯一的替换主窗");
    Err(OpenError::Unavailable)
}
#[derive(Clone, Copy)]
pub struct OpenRequest {
    unread: Unread,
    target: Option<Target>,
    allow_tray: bool,
    shortcut: Option<WechatWakeShortcut>,
}
static OPEN: crate::resources::Lane = crate::resources::Lane::new("dabai-client-activation", 1);
impl OpenRequest {
    pub fn start(
        self,
        ctx: eframe::egui::Context,
    ) -> Result<mpsc::Receiver<Result<Target, OpenError>>, OpenError> {
        let holder = OPEN.acquire().ok_or(OpenError::Busy)?;
        if self.unread.unidentified() {
            return Err(OpenError::Unidentified);
        }
        let (tx, rx) = mpsc::channel();
        holder
            .spawn(move || {
                let reply = self.run();
                let _ = tx.send(reply);
                ctx.request_repaint();
            })
            .ok_or(OpenError::Unavailable)?;
        Ok(rx)
    }
    fn run(self) -> Result<Target, OpenError> {
        self.run_with_paths(&client_paths(self.unread.source))
    }
    pub(crate) fn run_with_paths(self, paths: &[String]) -> Result<Target, OpenError> {
        WAKE_STEPS.with_borrow_mut(Vec::clear);
        let now = Instant::now();
        let result = self.attempt(paths);
        let steps = WAKE_STEPS.with_borrow_mut(std::mem::take);
        #[cfg(test)]
        {
            let key = self.unread;
            let title = format!(
                "唤起 {} 账号 {} · 提醒窗口 {} · 允许托盘={}",
                key.source.name(),
                key.pid,
                describe_window(HWND(key.window as *mut _)),
                self.allow_tray
            );
            LAST_WAKE.with_borrow_mut(|s| {
                *s = wake_line(&title, &steps, result.as_ref().err(), now.elapsed())
            });
        }
        #[cfg(not(test))]
        if result.is_err() {
            trace(wake_line(
                "唤起 消息客户端",
                &steps,
                result.as_ref().err(),
                now.elapsed(),
            ));
        }
        result
    }
    fn attempt(self, paths: &[String]) -> Result<Target, OpenError> {
        let Some(saved) = self.target else {
            validate_unread_with(self.unread, client_processes)?;
            return Err(OpenError::Unavailable);
        };
        if saved.unread != self.unread {
            return Err(OpenError::Unavailable);
        }
        let handle = check_process(saved)
            .inspect_err(|reason| wake_step(format!("账号进程检查未通过 {reason:?}")))?;
        let checked = resolve_open_target(saved, paths)?;
        let backend = checked.unread.source.adapter().native;
        if !(backend.ready)(checked) {
            wake_step("客户端尚未就绪");
            return Err(OpenError::Unavailable);
        }
        let reply = match self.shortcut {
            Some(combo) => {
                crate::wechat::open_wechat(checked.unread, paths, self.allow_tray, Some(combo))
                    .map(|_| checked)
            }
            None => (backend.open)(checked, paths, self.allow_tray),
        };
        if unsafe { WaitForSingleObject(*handle, 0) } == WAIT_OBJECT_0 {
            Err(OpenError::Exited)
        } else {
            reply
        }
    }
}
fn validate_unread_with(
    key: Unread,
    mut discover: impl FnMut(Messenger) -> Option<Vec<u32>>,
) -> Result<(), OpenError> {
    if key.pid == 0 {
        return if discover(key.source).is_some_and(|p| p.is_empty()) {
            Err(OpenError::Exited)
        } else {
            Err(OpenError::Unidentified)
        };
    }
    let handle = process_handle(key.pid, false)?;
    if unsafe { WaitForSingleObject(*handle, 0) } == WAIT_OBJECT_0 {
        Err(OpenError::Exited)
    } else {
        Ok(())
    }
}
pub(crate) fn open_unread_with_paths(key: Unread, paths: &[String]) -> Result<(), OpenError> {
    let mut rt = Runtime::default();
    if key.pid != 0 {
        rt.track_unread(key)?;
    }
    rt.request(key, &Settings::default())
        .run_with_paths(paths)
        .map(|_| ())
}
#[cfg(test)]
pub(crate) fn client_in_foreground(client: Messenger) -> bool {
    unsafe { foreground_main_pid(client, &client_paths(client)) }.is_some()
}
#[cfg(test)]
mod tests;
