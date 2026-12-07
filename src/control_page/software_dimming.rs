//! Per-output compositor dimming. No window or message thread exists until the
//! user explicitly dims a desktop. Each owner exits when its window is removed.
use super::{topology::Desktop, Reading, DISCONNECTED};
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, OnceLock,
    },
};
use windows::{
    core::w,
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{GetStockObject, UpdateWindow, BLACK_BRUSH, HBRUSH},
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::{
            HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
            WindowsAndMessaging::*,
        },
    },
};

const FAILED: &str = "Windows 未能应用软件调暗";
const SET_LEVEL: u32 = WM_APP + 147;
const GONE: isize = 102;

#[derive(Clone)]
enum Target {
    Desktop(Desktop),
    #[cfg(test)]
    Fixture(String, RECT),
}
impl Target {
    fn id(&self) -> &str {
        match self {
            Self::Desktop(s) => &s.id,
            #[cfg(test)]
            Self::Fixture(id, _) => id,
        }
    }
    fn bounds(&self) -> RECT {
        match self {
            Self::Desktop(s) => s.bounds,
            #[cfg(test)]
            Self::Fixture(_, rect) => *rect,
        }
    }
    fn current(&self) -> bool {
        match self {
            Self::Desktop(s) => s.still_current(),
            #[cfg(test)]
            Self::Fixture(_, rect) => {
                use windows::Win32::Graphics::Gdi::{MonitorFromRect, MONITOR_DEFAULTTONULL};
                let offscreen = unsafe { MonitorFromRect(rect, MONITOR_DEFAULTTONULL) }.is_invalid();
                offscreen
                    && (1..=24).contains(&(rect.right - rect.left))
                    && (1..=24).contains(&(rect.bottom - rect.top))
            }
        }
    }
}

thread_local! { static TARGET: RefCell<Option<Target>> = const { RefCell::new(None) }; }

struct Window {
    id: String,
    handle: usize,
    thread: u32,
    alive: Arc<AtomicBool>,
}
impl Window {
    fn hwnd(&self) -> HWND {
        HWND(self.handle as _)
    }
    fn valid(&self) -> bool {
        let mut pid = 0;
        self.alive.load(Ordering::Acquire)
            && unsafe { GetWindowThreadProcessId(self.hwnd(), Some(&mut pid)) } == self.thread
            && pid == std::process::id()
    }
}
static WINDOWS: Mutex<Vec<Window>> = Mutex::new(Vec::new());

fn alpha(percent: u8) -> u8 {
    ((u16::from(100 - percent.clamp(10, 100)) * 255 + 50) / 100) as u8
}

fn level(hwnd: HWND) -> Option<u8> {
    let mut a = 0;
    let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS::default();
    unsafe { GetLayeredWindowAttributes(hwnd, None, Some(&mut a), Some(&mut flags)) }.ok()?;
    (flags.contains(LWA_ALPHA) && unsafe { IsWindowVisible(hwnd) }.as_bool())
        .then(|| 100 - ((u16::from(a) * 100 + 127) / 255) as u8)
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let current = || TARGET.with(|t| t.borrow().as_ref().is_some_and(Target::current));
    match msg {
        SET_LEVEL => {
            if wp.0 >= 100 {
                return LRESULT(if DestroyWindow(hwnd).is_ok() { 101 } else { 0 });
            }
            if !current() {
                let _ = DestroyWindow(hwnd);
                return LRESULT(GONE);
            }
            let ok = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha(wp.0 as u8), LWA_ALPHA).is_ok();
            LRESULT(if ok {
                level(hwnd).map_or(0, |value| isize::from(value) + 1)
            } else {
                0
            })
        }
        WM_DISPLAYCHANGE | WM_DEVMODECHANGE | WM_DPICHANGED => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_POWERBROADCAST
            if matches!(
                wp.0 as u32,
                PBT_APMSUSPEND | PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND
            ) =>
        {
            let _ = DestroyWindow(hwnd);
            LRESULT(1)
        }
        WM_DEVICECHANGE
            if matches!(
                wp.0 as u32,
                DBT_DEVNODES_CHANGED | DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE
            ) =>
        {
            if !current() {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(1)
        }
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn window_class() -> Option<HINSTANCE> {
    let instance: HINSTANCE = unsafe { GetModuleHandleW(None) }.ok()?.into();
    static REGISTERED: OnceLock<bool> = OnceLock::new();
    let registered = *REGISTERED.get_or_init(|| unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: w!("JinoIsland.SoftwareBrightness"),
            ..Default::default()
        };
        RegisterClassW(&class) != 0
    });
    registered.then_some(instance)
}

fn create(target: &Target, percent: u8) -> Result<HWND, &'static str> {
    if !target.current() {
        return Err(DISCONNECTED);
    }
    let b = target.bounds();
    let instance = window_class().ok_or(FAILED)?;
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("JinoIsland.SoftwareBrightness"),
            w!(""),
            WS_POPUP,
            b.left,
            b.top,
            b.right - b.left,
            b.bottom - b.top,
            None,
            None,
            instance,
            None,
        )
        .map_err(|_| FAILED)?;
        let show = || -> Result<(), &'static str> {
            SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha(percent), LWA_ALPHA).map_err(|_| FAILED)?;
            let mut actual = RECT::default();
            GetWindowRect(hwnd, &mut actual).map_err(|_| FAILED)?;
            if actual != b || !target.current() {
                return Err(DISCONNECTED);
            }
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                b.left,
                b.top,
                b.right - b.left,
                b.bottom - b.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .map_err(|_| FAILED)?;
            let _ = UpdateWindow(hwnd);
            (level(hwnd) == Some(percent)).then_some(()).ok_or(FAILED)
        };
        if let Err(reason) = show() {
            let _ = DestroyWindow(hwnd);
            return Err(reason);
        }
        Ok(hwnd)
    }
}

fn start(target: Target, percent: u8) -> Result<Window, &'static str> {
    let id = target.id().to_owned();
    let alive = Arc::new(AtomicBool::new(true));
    let running = alive.clone();
    let (tx, rx) = mpsc::sync_channel(0);
    std::thread::Builder::new()
        .name("island-software-brightness".into())
        .spawn(move || unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            TARGET.with(|s| *s.borrow_mut() = Some(target.clone()));
            match create(&target, percent) {
                Ok(hwnd) => {
                    if tx.send(Ok((hwnd.0 as usize, GetCurrentThreadId()))).is_ok() {
                        let mut msg = MSG::default();
                        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                            DispatchMessageW(&msg);
                        }
                    }
                    running.store(false, Ordering::Release);
                    if IsWindow(hwnd).as_bool() {
                        let _ = DestroyWindow(hwnd);
                    }
                }
                Err(error) => {
                    let _ = tx.send(Err(error));
                }
            }
        })
        .map_err(|_| FAILED)?;
    let (handle, thread) = rx.recv().map_err(|_| FAILED)??;
    Ok(Window {
        id,
        handle,
        thread,
        alive,
    })
}

pub(super) fn active(id: &str) -> bool {
    WINDOWS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|w| w.id == id && w.valid())
}

fn control(target: Target, set: Option<u8>) -> Reading<Option<u8>> {
    let mut windows = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    windows.retain(Window::valid);
    let existing = windows.iter().position(|w| w.id == target.id());
    let read = |windows: &[Window]| -> Option<u8> {
        match windows.iter().find(|w| w.id == target.id() && w.valid()) {
            Some(w) => level(w.hwnd()),
            None => Some(100),
        }
    };
    let Some(percent) = set.map(|v| v.clamp(10, 100)) else {
        let value = read(&windows);
        return Reading {
            value,
            error: value.is_none().then_some(FAILED),
        };
    };
    if !target.current() {
        if let Some(index) = existing {
            unsafe {
                let _ = PostMessageW(windows[index].hwnd(), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        return Reading {
            value: None,
            error: Some(DISCONNECTED),
        };
    }
    let result = match existing {
        Some(index) => {
            let mut response = 0;
            let sent = unsafe {
                SendMessageTimeoutW(
                    windows[index].hwnd(),
                    SET_LEVEL,
                    WPARAM(usize::from(percent)),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG | SMTO_BLOCK,
                    2000,
                    Some(&mut response),
                )
            };
            if percent == 100 && !windows[index].valid() {
                Ok(())
            } else if sent.0 == 0 || response == 0 {
                Err(FAILED)
            } else if response == GONE as usize {
                Err(DISCONNECTED)
            } else {
                Ok(())
            }
        }
        None if percent == 100 => Ok(()),
        None => start(target.clone(), percent).map(|window| windows.push(window)),
    };
    let value = read(&windows);
    let error = result
        .err()
        .or_else(|| (value != Some(percent)).then_some(FAILED));
    Reading { value, error }
}

pub(super) fn brightness(desktop: &Desktop, set: Option<u8>) -> Reading<Option<u8>> {
    control(Target::Desktop(desktop.clone()), set)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_software_level_roundtrips_and_never_blacks_out_the_desktop() {
        for percent in 10..=100 {
            assert_eq!(
                100 - ((u16::from(alpha(percent)) * 100 + 127) / 255) as u8,
                percent
            );
        }
        assert_eq!(alpha(0), alpha(10));
        assert!(alpha(10) < 255);
    }

    #[test]
    fn offscreen_window_reads_changes_and_releases_without_covering_any_display() {
        let x = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) } - 256;
        let y = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) } - 256;
        let target = Target::Fixture(
            "offscreen-brightness-fixture".into(),
            RECT {
                left: x,
                top: y,
                right: x + 12,
                bottom: y + 12,
            },
        );
        assert!(target.current());
        let sample = |set| {
            let r = control(target.clone(), set);
            (r.value, r.error)
        };
        assert_eq!(sample(None), (Some(100), None));
        assert!(!active(target.id()));
        assert_eq!(sample(Some(40)), (Some(40), None));
        let second = Target::Fixture(
            "offscreen-second-output".into(),
            RECT {
                left: x - 32,
                top: y,
                right: x - 20,
                bottom: y + 12,
            },
        );
        let sample_second = |set| {
            let r = control(second.clone(), set);
            (r.value, r.error)
        };
        assert_eq!(sample_second(Some(80)), (Some(80), None));
        let hwnd = WINDOWS
            .lock()
            .unwrap()
            .iter()
            .find(|w| w.id == target.id())
            .unwrap()
            .hwnd();
        let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
        for style in [
            WS_EX_LAYERED,
            WS_EX_TRANSPARENT,
            WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW,
            WS_EX_TOPMOST,
        ] {
            assert_eq!(ex & style.0, style.0);
        }
        assert_eq!(
            unsafe { SendMessageW(hwnd, WM_NCHITTEST, WPARAM(0), LPARAM(0)) }.0,
            HTTRANSPARENT as isize
        );
        assert_eq!(sample(Some(1)), (Some(10), None));
        assert_eq!(sample(None), (Some(10), None));
        assert_eq!(sample(Some(100)), (Some(100), None));
        assert_eq!(sample_second(None), (Some(80), None));
        assert!(!unsafe { IsWindow(hwnd) }.as_bool());
        assert_eq!(sample(Some(65)), (Some(65), None));
        let hwnd = WINDOWS
            .lock()
            .unwrap()
            .iter()
            .find(|w| w.id == target.id())
            .unwrap()
            .hwnd();
        unsafe {
            SendMessageW(hwnd, WM_DISPLAYCHANGE, WPARAM(0), LPARAM(0));
        }
        assert_eq!(sample(None), (Some(100), None));
        assert!(!active(target.id()));
        let other = WINDOWS
            .lock()
            .unwrap()
            .iter()
            .find(|w| w.id == second.id())
            .unwrap()
            .hwnd();
        unsafe {
            SendMessageW(
                other,
                WM_POWERBROADCAST,
                WPARAM(PBT_APMSUSPEND as usize),
                LPARAM(0),
            );
        }
        assert_eq!(sample_second(None), (Some(100), None));
        assert!(!active(second.id()));
    }
}
