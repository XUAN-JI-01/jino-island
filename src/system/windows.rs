pub(super) use crate::smtc::player_process::image_path as process_image_path;
use crate::{
    display_layout::Bounds,
    messenger::windows::{class_name, window_pid},
};
use std::sync::Mutex;
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::{
        Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
        Gdi::{
            ClientToScreen, GetMonitorInfoW, MonitorFromWindow, MONITORINFO,
            MONITOR_DEFAULTTONEAREST,
        },
    },
    System::Threading::GetCurrentProcessId,
    UI::WindowsAndMessaging::*,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Foreground {
    pub(super) hwnd: isize,
    pub(super) pid: u32,
    pub(super) root_owner: isize,
    pub(super) app_window: bool,
}
pub(super) fn keeps_fullscreen(
    last: Foreground,
    still_covers: bool,
    current: Option<Foreground>,
) -> bool {
    still_covers
        && current.is_none_or(|c| {
            [c.hwnd, c.root_owner].contains(&last.hwnd) || !c.app_window && c.pid == last.pid
        })
}
pub(super) fn info(h: HWND) -> Foreground {
    unsafe {
        let owner = GetAncestor(h, GA_ROOTOWNER);
        let kind = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let app = kind & WS_EX_APPWINDOW.0 != 0
            || kind & WS_EX_TOOLWINDOW.0 == 0 && GetWindow(h, GW_OWNER).is_err();
        Foreground {
            pid: window_pid(h),
            hwnd: h.0 as isize,
            root_owner: if owner.is_invalid() { h.0 } else { owner.0 } as isize,
            app_window: app,
        }
    }
}
pub(super) fn shell(h: HWND) -> bool {
    h == unsafe { GetShellWindow() }
        || matches!(
            class_name(h).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd"
        )
}
pub(super) unsafe fn cloaked(h: HWND) -> bool {
    let mut hidden = 0u32;
    let _ = DwmGetWindowAttribute(
        h,
        DWMWA_CLOAKED,
        std::ptr::from_mut(&mut hidden).cast(),
        size_of::<u32>() as u32,
    );
    hidden != 0
}
pub(crate) unsafe fn visible_desktop_window(h: HWND) -> bool {
    IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && !cloaked(h)
}
pub(super) unsafe fn rect(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    GetWindowRect(h, &mut r).ok().map(|()| r)
}
fn encloses(outer: RECT, inner: &RECT) -> bool {
    outer.top <= inner.top
        && outer.bottom >= inner.bottom
        && outer.left <= inner.left
        && outer.right >= inner.right
}
unsafe fn client_covers(h: HWND, monitor: &RECT) -> bool {
    let mut local = RECT::default();
    if GetClientRect(h, &mut local).is_err() {
        return false;
    }
    let point = |x, y| {
        let mut pt = POINT { x, y };
        ClientToScreen(h, &mut pt).as_bool().then_some(pt)
    };
    let (Some(a), Some(b)) = (
        point(local.left, local.top),
        point(local.right, local.bottom),
    ) else {
        return false;
    };
    encloses(
        RECT {
            left: a.x,
            top: a.y,
            right: b.x,
            bottom: b.y,
        },
        monitor,
    )
}
pub(super) unsafe fn covering_monitor(h: HWND) -> Option<Bounds> {
    if !IsWindow(h).as_bool() || !visible_desktop_window(h) {
        return None;
    }
    let mut mon = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let display = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
    if !GetMonitorInfoW(display, &mut mon).as_bool() {
        return None;
    }
    let r = mon.rcMonitor;
    if !encloses(rect(h)?, &r) || IsZoomed(h).as_bool() && !client_covers(h, &r) {
        return None;
    }
    Some(Bounds {
        right: r.right,
        bottom: r.bottom,
        top: r.top,
        left: r.left,
    })
}
pub fn fullscreen() -> Option<Bounds> {
    static LAST: Mutex<Option<Foreground>> = Mutex::new(None);
    let mut memory = LAST.lock().unwrap_or_else(|p| p.into_inner());
    unsafe {
        let active = GetForegroundWindow();
        let front = (!active.is_invalid()).then(|| info(active));
        if front.is_some_and(|f| f.pid == GetCurrentProcessId() || shell(active)) {
            memory.take();
            return None;
        }
        if let Some(front) = front {
            if let Some(display) = covering_monitor(active) {
                *memory = Some(front);
                return Some(display);
            }
        }
        let previous = (*memory)?;
        let original = HWND(previous.hwnd as *mut _);
        // A handle may have been recycled while another app was in the foreground.
        if window_pid(original) == previous.pid {
            let display = covering_monitor(original);
            if keeps_fullscreen(previous, display.is_some(), front) {
                return display;
            }
        }
        memory.take();
        None
    }
}
pub(crate) fn active_executable()->Option<String>{
    unsafe{
        let pid=window_pid(GetForegroundWindow());
        if pid==0{return None;}
        let path=process_image_path(pid)?;
        let name=std::path::Path::new(&path).file_stem()?.to_str()?;
        (!matches!(name.to_ascii_lowercase().as_str(),"lockapp"|"logonui"|"screensaver"|"scrnsave")).then(||name.to_owned())
    }
}
pub(crate) fn foreground_app_identity() -> Option<(String, String)> {
    unsafe {
        let app = GetForegroundWindow();
        let pid = window_pid(app);
        if pid == 0 || pid == GetCurrentProcessId() {
            return None;
        }
        let image = process_image_path(pid)?;
        let name = std::path::Path::new(&image)
            .file_name()?
            .to_string_lossy()
            .into_owned();
        let mut title = [0u16; 260];
        let n = GetWindowTextW(app, &mut title).max(0) as usize;
        Some((name, String::from_utf16_lossy(&title[..n])))
    }
}
