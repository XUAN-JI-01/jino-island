//! Account-bound activation for the three workplace clients.
use super::{windows::*, Messenger, OpenError, Target, Unread};
use std::time::{Duration, Instant};
use windows::{
    core::Owned,
    Win32::{
        Foundation::{BOOL, HWND, LPARAM, RECT},
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        UI::WindowsAndMessaging::*,
    },
};

macro_rules! office_backend {
    ($id:ident) => {
        NativeAdapter {
            paths: || paths(Messenger::$id),
            main_frame: |class, style, extra| main_frame(Messenger::$id, class, style, extra),
            accounts: None,
            ready: |target| ready_with_paths(target, &client_paths(target.unread.source)),
            strict_window: true,
            open,
            taskbar: Some(|ctx| {
                Ok(Box::new(crate::wechat::Listener::for_client(
                    Messenger::$id,
                    ctx,
                )?))
            }),
        }
    };
}
pub(crate) const WECOM: NativeAdapter = office_backend!(WeCom);
pub(crate) const DINGTALK: NativeAdapter = office_backend!(DingTalk);
pub(crate) const FEISHU: NativeAdapter = office_backend!(Feishu);
const DINGTALK_FRAME: &str = "StandardFrame_DingTalk";
fn paths(client: Messenger) -> Vec<String> {
    client
        .adapter()
        .process_names
        .iter()
        .map(|exe| format!("*{exe}").to_ascii_lowercase())
        .collect()
}
fn qt(class: &str) -> bool {
    class
        .strip_prefix("Qt")
        .is_some_and(|suffix| suffix.ends_with("QWindowIcon"))
}
fn main_frame(client: Messenger, class: &str, style: u32, extra: u32) -> bool {
    if style & WS_CHILD.0 != 0 || extra & (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW).0 != 0 {
        return false;
    }
    match client {
        Messenger::WeCom => class == "WeWorkWindow",
        Messenger::DingTalk => {
            (qt(class) || class == DINGTALK_FRAME) && frame_style(class, style, extra)
        }
        Messenger::Feishu => class == "Chrome_WidgetWin_1" && frame_style(class, style, extra),
        _ => false,
    }
}
fn dingtalk_frameless_main_style(style: u32) -> bool {
    const CONTROLS: u32 =
        WS_POPUP.0 | WS_SYSMENU.0 | WS_THICKFRAME.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0;
    style & CONTROLS == CONTROLS && style & WS_CAPTION.0 == 0
}
unsafe fn dimensions(h: HWND, restored: bool) -> Option<(i64, i64)> {
    let rect = if restored {
        let mut placement = WINDOWPLACEMENT::default();
        placement.length = std::mem::size_of_val(&placement) as u32;
        GetWindowPlacement(h, &mut placement).ok()?;
        placement.rcNormalPosition
    } else {
        let mut current = RECT::default();
        GetWindowRect(h, &mut current).ok()?;
        current
    };
    Some((
        i64::from(rect.right) - i64::from(rect.left),
        i64::from(rect.bottom) - i64::from(rect.top),
    ))
}
unsafe fn window_sized(h: HWND) -> bool {
    dimensions(h, IsIconic(h).as_bool()).is_some_and(|(w, t)| w >= 300 && t >= 300)
}
fn brand_caption(h: HWND) -> bool {
    unsafe {
        // Only decide whether this could be the product name. Never store a conversation title.
        let count = GetWindowTextLengthW(h);
        if !(1..=6).contains(&count) {
            return false;
        }
        let mut chars = [0; 8];
        let length = GetWindowTextW(h, &mut chars) as usize;
        if length != count as usize {
            return false;
        }
        let name = &chars[..length];
        ["飞书", "Feishu", "Lark"].iter().any(|known| {
            known.encode_utf16().count() == name.len()
                && known.eq_ignore_ascii_case(&String::from_utf16_lossy(name))
        })
    }
}
#[derive(Clone, Copy)]
struct Frame {
    window: HWND,
    priority: u8,
}
fn rank(client: Messenger, class: &str, style: u32, visible: bool, brand: bool) -> u8 {
    match client {
        Messenger::DingTalk if class == DINGTALK_FRAME => 4,
        Messenger::DingTalk if dingtalk_frameless_main_style(style) => 3,
        Messenger::DingTalk if visible => 2,
        Messenger::Feishu if brand => 2,
        _ => 1,
    }
}
unsafe fn collect_frames(client: Messenger, pid: u32) -> Option<Vec<Frame>> {
    struct Survey {
        pid: u32,
        client: Messenger,
        items: Vec<Frame>,
    }
    unsafe extern "system" fn visit(h: HWND, cookie: LPARAM) -> BOOL {
        let pass = &mut *(cookie.0 as *mut Survey);
        if window_pid(h) != pass.pid || GetWindow(h, GW_OWNER).is_ok() {
            return true.into();
        }
        let class = class_name(h);
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        if main_frame(
            pass.client,
            &class,
            style,
            GetWindowLongW(h, GWL_EXSTYLE) as u32,
        ) && window_sized(h)
        {
            let brand = pass.client == Messenger::Feishu && brand_caption(h);
            pass.items.push(Frame {
                window: h,
                priority: rank(
                    pass.client,
                    &class,
                    style,
                    IsWindowVisible(h).as_bool(),
                    brand,
                ),
            });
        }
        true.into()
    }
    let mut s = Survey {
        pid,
        client,
        items: Vec::new(),
    };
    EnumWindows(Some(visit), LPARAM(std::ptr::from_mut(&mut s) as isize)).ok()?;
    let best = s.items.iter().map(|f| f.priority).max().unwrap_or(0);
    // Two windows bearing the same Feishu brand make ownership ambiguous.
    if client != Messenger::Feishu || s.items.iter().filter(|f| f.priority == 2).count() == 1 {
        s.items.retain(|f| f.priority == best);
    }
    Some(s.items)
}
pub(crate) unsafe fn main_window(h: HWND, client: Messenger) -> bool {
    let pid = window_pid(h);
    pid != 0 && collect_frames(client, pid).is_some_and(|f| f.iter().any(|f| f.window == h))
}
pub(crate) fn describe_process_windows(client: Messenger, pid: u32) -> String {
    let mut known = Vec::new();
    enumerate_windows(|h| unsafe {
        if window_pid(h) != pid || known.len() >= 12 || GetWindow(h, GW_OWNER).is_ok() {
            return;
        }
        let class = class_name(h);
        if main_frame(
            client,
            &class,
            GetWindowLongW(h, GWL_STYLE) as u32,
            GetWindowLongW(h, GWL_EXSTYLE) as u32,
        ) {
            if let Some((w, height)) = dimensions(h, IsIconic(h).as_bool()) {
                known.push(format!("{class} {w}×{height}"));
            }
        }
    });
    format!("{}：{}", client.name(), known.join("，"))
}
fn candidates(client: Messenger, pid: u32) -> Option<Vec<Target>> {
    unsafe {
        let running = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let frames = collect_frames(client, pid)?;
        let rows = frames.into_iter().map(|f| Unread {
            source: client,
            pid,
            window: f.window.0 as isize,
        });
        snapshot_account(pid, rows, |_| process_started(*running))
    }
}
fn snapshot_account(
    pid: u32,
    items: impl IntoIterator<Item = Unread>,
    generation: impl FnOnce(u32) -> Option<u64>,
) -> Option<Vec<Target>> {
    let started = generation(pid)?;
    let mut result = Vec::new();
    for unread in items {
        if unread.pid == pid {
            result.push(Target { unread, started });
        }
    }
    Some(result)
}
fn select_target(client: Messenger, window: isize, items: &[Target]) -> Option<Target> {
    let hit = items
        .iter()
        .find(|item| item.unread.window == window && item.unread.source == client)?;
    let mut same = items
        .iter()
        .filter(|row| row.unread.source == client && row.unread.pid == hit.unread.pid);
    same.next()?;
    same.next().is_none().then_some(*hit)
}
unsafe fn is_feishu_child(h: HWND) -> bool {
    GetWindow(h, GW_OWNER).is_err()
        && main_frame(
            Messenger::Feishu,
            &class_name(h),
            GetWindowLongW(h, GWL_STYLE) as u32,
            GetWindowLongW(h, GWL_EXSTYLE) as u32,
        )
        && !brand_caption(h)
}
pub(crate) fn flash_account(
    client: Messenger,
    window: HWND,
    paths: &[String],
) -> Option<Option<Target>> {
    unsafe {
        let emitter = window_pid(window);
        if !pid_matches(emitter, paths) {
            return None;
        }
        let owner = GetAncestor(window, GA_ROOTOWNER);
        let pid = window_pid(owner);
        if pid == 0 || (pid != emitter && !pid_matches(pid, paths)) {
            return Some(None);
        }
        let Some(frames) = candidates(client, pid) else {
            return Some(None);
        };
        if frames.is_empty()
            && client == Messenger::DingTalk
            && owner == window
            && dingtalk_login_window(window)
        {
            return None;
        }
        let selected = match frames.as_slice() {
            [single]
                if client == Messenger::Feishu
                    && is_feishu_child(owner)
                    && brand_caption(HWND(single.unread.window as *mut _)) =>
            {
                Some(*single)
            }
            _ => select_target(client, owner.0 as isize, &frames),
        };
        Some(selected)
    }
}
#[cfg(test)]
pub(crate) fn flash_target(client: Messenger, h: HWND, paths: &[String]) -> Option<Unread> {
    Some(flash_account(client, h, paths)?.map_or(Unread::of(client), |v| v.unread))
}
unsafe fn dingtalk_login_window(h: HWND) -> bool {
    let fixed = (WS_POPUP | WS_CLIPSIBLINGS | WS_CLIPCHILDREN | WS_MINIMIZEBOX).0;
    let actual = (GetWindowLongW(h, GWL_STYLE) as u32) & !(WS_VISIBLE | WS_MINIMIZE).0;
    if fixed != actual || GetWindowLongW(h, GWL_EXSTYLE) != 0 || !qt(&class_name(h)) {
        return false;
    }
    dimensions(h, true).is_some_and(|(w, h)| w > 0 && h > 0 && (600 * h - 798 * w).abs() <= 1200)
}
fn sole_existing(target: Target, paths: &[String]) -> Option<Target> {
    let pid = target.unread.pid;
    if !unsafe { pid_matches(pid, paths) } {
        return None;
    }
    let items = candidates(target.unread.source, pid)?;
    match items.as_slice() {
        [one] if one.started == target.started => Some(*one),
        _ => None,
    }
}
fn ready_with_paths(target: Target, paths: &[String]) -> bool {
    sole_existing(target, paths) == Some(target)
}
pub(super) fn matches_foreground(target: Target, h: HWND, paths: &[String]) -> bool {
    let expected = h.0 as isize;
    if expected == target.unread.window {
        return ready_with_paths(target, paths);
    }
    rebuild_target(target, paths).is_some_and(|new| new.unread.window == expected)
}
pub(crate) fn rebuild_target(old: Target, paths: &[String]) -> Option<Target> {
    if window_pid(HWND(old.unread.window as *mut _)) == old.unread.pid {
        return None;
    }
    let item = sole_existing(old, paths)?;
    let h = HWND(item.unread.window as *mut _);
    let branded = match item.unread.source {
        Messenger::WeCom => true,
        Messenger::Feishu => brand_caption(h),
        Messenger::DingTalk => {
            class_name(h) == DINGTALK_FRAME
                || dingtalk_frameless_main_style(unsafe { GetWindowLongW(h, GWL_STYLE) } as u32)
        }
        _ => false,
    };
    branded.then_some(item)
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum WakeRoute {
    Restore,
    Focus,
    Show,
    Relaunch,
}
fn wake_route(client: Messenger, visible: bool, minimized: bool) -> WakeRoute {
    match (client, visible, minimized) {
        (Messenger::Feishu, false, _) => WakeRoute::Relaunch,
        (_, _, true) => WakeRoute::Restore,
        (_, false, false) => WakeRoute::Show,
        _ => WakeRoute::Focus,
    }
}
fn finish_open(queued: Option<bool>, focus: impl FnOnce() -> bool) -> Result<(), OpenError> {
    if queued == Some(false) {
        return Err(OpenError::Unavailable);
    }
    if focus() || queued == Some(true) {
        Ok(())
    } else {
        Err(OpenError::Unavailable)
    }
}
fn open(target: Target, paths: &[String], _: bool) -> Result<Target, OpenError> {
    unsafe {
        if target.unread.pid == 0 {
            return Err(OpenError::Unavailable);
        }
        if !ready_with_paths(target, paths) {
            if pid_matches(target.unread.pid, paths) {
                wake_step(describe_process_windows(
                    target.unread.source,
                    target.unread.pid,
                ));
            }
            return Err(OpenError::Unavailable);
        }
        let h = HWND(target.unread.window as *mut _);
        let route = wake_route(
            target.unread.source,
            IsWindowVisible(h).as_bool(),
            IsIconic(h).as_bool(),
        );
        let queued = match route {
            WakeRoute::Relaunch => return relaunch(target, paths),
            WakeRoute::Restore => Some(ShowWindowAsync(h, SW_RESTORE).as_bool()),
            WakeRoute::Show => Some(ShowWindowAsync(h, SW_SHOW).as_bool()),
            WakeRoute::Focus => None,
        };
        wake_step("原消息客户端已确认");
        finish_open(queued, || SetForegroundWindow(h).as_bool())?;
        Ok(target)
    }
}
unsafe fn visible_relaunched_target(original: Target, paths: &[String]) -> Option<Target> {
    let sole = sole_existing(original, paths)?;
    let selected = if sole == original {
        original
    } else {
        rebuild_target(original, paths)?
    };
    let h = HWND(selected.unread.window as *mut _);
    (IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool()).then_some(selected)
}
unsafe fn relaunch(target: Target, paths: &[String]) -> Result<Target, OpenError> {
    let pid = target.unread.pid;
    let image = crate::smtc::player_process::image_path(pid).ok_or(OpenError::Unavailable)?;
    if !path_allowed(&normalized(&image), paths) {
        return Err(OpenError::Unavailable);
    }
    super::trust::launch_feishu(std::path::Path::new(&image), pid)
        .map_err(|cause| OpenError::Failed(cause.into()))?;
    wake_step("由客户端自己显示主窗口");
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(new) = visible_relaunched_target(target, paths) {
            let h = HWND(new.unread.window as *mut _);
            finish_open(Some(true), || SetForegroundWindow(h).as_bool())?;
            return Ok(new);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(OpenError::Unavailable);
        }
        std::thread::sleep(left.min(Duration::from_millis(80)));
    }
}
#[cfg(test)]
mod tests;
