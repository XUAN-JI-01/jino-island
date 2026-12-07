const FLASH: usize = 0x8006;
const SUBCLASS_ID: usize = 0x4442_4d53;
#[derive(Default)]
struct Burst {
    last: Option<Instant>,
    window: isize,
    started: Option<u64>,
}
impl Burst {
    fn attention(&mut self, now: Instant, window: isize, started: Option<u64>) -> bool {
        let same = self.window == window
            && self.started == started
            && self
                .last
                .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(5));
        *self = Self {
            last: Some(now),
            window,
            started,
        };
        !same
    }
}
struct State {
    message: u32,
    taskbar_created: u32,
    source: Messenger,
    registered: bool,
    paths: Vec<String>,
    burst: Vec<(u32, Burst)>,
    pending: Vec<TaskbarNotice>,
    ctx: eframe::egui::Context,
}
impl State {
    fn attention(&mut self, pid: u32, window: isize, started: Option<u64>, now: Instant) -> bool {
        self.burst.retain(|(_, item)| {
            item.last
                .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(8))
        });
        let index = self
            .burst
            .iter()
            .position(|(owner, _)| *owner == pid)
            .unwrap_or_else(|| {
                self.burst.push((pid, Burst::default()));
                self.burst.len() - 1
            });
        if !self.burst[index].1.attention(now, window, started) {
            return false;
        }
        let notice = TaskbarNotice {
            pid,
            window,
            started,
        };
        if let Some(slot) = self.pending.iter_mut().find(|n| n.pid == pid) {
            *slot = notice;
        } else {
            self.pending.push(notice);
        }
        true
    }
    fn clear(&mut self, pid: u32) {
        self.pending.retain(|entry| entry.pid != pid);
        self.burst.retain(|(owner, _)| *owner != pid);
    }
    unsafe fn accept(&mut self, kind: usize, h: HWND) {
        // An unrelated activation is discarded before checking foreground, tray or titles.
        if !matches!(kind, FLASH | 4 | 0x8004) || h.0.is_null() || !matches(h, &self.paths) {
            return;
        }
        let flashing = kind == FLASH;
        let (pid, window, started) = if self.source == Messenger::Wechat {
            (account_pid(window_pid(h), &self.paths), h.0 as isize, None)
        } else if flashing {
            match crate::messenger::desktop::flash_account(self.source, h, &self.paths) {
                Some(Some(t)) => (t.unread.pid, t.unread.window, Some(t.started)),
                Some(None) => (0, 0, None),
                None => return,
            }
        } else {
            (window_pid(h), h.0 as isize, None)
        };
        if pid != 0 && foreground_main_pid(self.source, &self.paths) == Some(pid) {
            self.clear(pid);
        } else if flashing && self.attention(pid, window, started, Instant::now()) {
            self.ctx.request_repaint();
        }
    }
}
unsafe extern "system" fn subclass(
    h: HWND,
    id: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    context: usize,
) -> LRESULT {
    if let Some(slot) = (context as *const RefCell<State>).as_ref() {
        if let Ok(mut state) = slot.try_borrow_mut() {
            if id != 0 && id == state.taskbar_created {
                state.registered = RegisterShellHookWindow(h).as_bool();
                state.ctx.request_repaint();
            } else if id == state.message {
                state.accept(w.0, HWND(l.0 as *mut _));
            }
        }
    }
    if id == WM_NCDESTROY {
        let _ = DeregisterShellHookWindow(h);
        let _ = RemoveWindowSubclass(h, Some(subclass), SUBCLASS_ID);
    }
    DefSubclassProc(h, id, w, l)
}
pub struct Listener {
    hwnd: HWND,
    state: Box<RefCell<State>>,
}
impl Listener {
    pub fn new(ctx: eframe::egui::Context) -> Result<Self, String> {
        Self::for_client(Messenger::Wechat, ctx)
    }
    pub(crate) fn for_client(
        source: Messenger,
        ctx: eframe::egui::Context,
    ) -> Result<Self, String> {
        unsafe {
            let message = RegisterWindowMessageW(w!("SHELLHOOK"));
            if message == 0 {
                return Err(format!("无法注册{}的任务栏事件", source.name()));
            }
            let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
            let paths = client_paths(source);
            if paths.is_empty() {
                return Err(format!("未识别到{}安装路径", source.name()));
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("DabaiMessageObserver"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
            .map_err(|_| "无法建立任务栏通知接收窗口".to_owned())?;
            let state = Box::new(RefCell::new(State {
                message,
                taskbar_created,
                paths,
                source,
                ctx,
                registered: false,
                burst: Vec::new(),
                pending: Vec::new(),
            }));
            let client = Self { hwnd, state };
            let ptr = std::ptr::from_ref(client.state.as_ref()) as usize;
            SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, ptr)
                .ok()
                .map_err(|_| "无法接入任务栏窗口事件".to_owned())?;
            for id in [message, taskbar_created].into_iter().filter(|id| *id != 0) {
                let _ = ChangeWindowMessageFilterEx(hwnd, id, MSGFLT_ALLOW, None);
            }
            RegisterShellHookWindow(hwnd)
                .ok()
                .map_err(|_| "Windows 未接受任务栏事件监听".to_owned())?;
            client.state.borrow_mut().registered = true;
            Ok(client)
        }
    }
    pub fn registered(&self) -> bool {
        self.state.borrow().registered
    }
    pub(crate) fn take(&self) -> Vec<TaskbarNotice> {
        std::mem::take(&mut self.state.borrow_mut().pending)
    }
    pub fn forget(&self, pid: u32) {
        self.state.borrow_mut().clear(pid);
    }
}
impl TaskbarSource for Listener {
    fn registered(&self) -> bool {
        self.registered()
    }
    fn take(&self) -> Vec<TaskbarNotice> {
        self.take()
    }
    fn forget(&self, pid: u32) {
        self.forget(pid)
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        unsafe {
            let _ = DeregisterShellHookWindow(self.hwnd);
            let _ = RemoveWindowSubclass(self.hwnd, Some(subclass), SUBCLASS_ID);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
