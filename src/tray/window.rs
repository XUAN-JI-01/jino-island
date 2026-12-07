use super::{icon, menu, Context, Event, State, WM_TRAY, WM_TRAY_DUMP, WM_TRAY_MENU};
use std::{
    cell::Cell,
    sync::{
        atomic::AtomicU8,
        mpsc::{Sender, SyncSender},
        Arc,
    },
};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};
const CLASS: PCWSTR = w!("JinoIslandTray");
const SETTINGS: u32 = WM_APP + 4;
const CALENDAR: u32 = WM_APP + 5;
const ABOUT: u32 = WM_APP + 6;
const APPEARANCE: u32 = WM_APP + 7;
pub(super) fn command(event: Event) -> Option<u32> {
    match event {
        Event::OpenCalendar => Some(CALENDAR),
        Event::OpenSettings => Some(SETTINGS),
        Event::OpenAppearance => Some(APPEARANCE),
        Event::OpenAbout => Some(ABOUT),
        _ => None,
    }
}
fn event(message: u32) -> Option<Event> {
    match message {
        CALENDAR => Some(Event::OpenCalendar),
        SETTINGS => Some(Event::OpenSettings),
        APPEARANCE => Some(Event::OpenAppearance),
        ABOUT => Some(Event::OpenAbout),
        _ => None,
    }
}
unsafe extern "system" fn receive(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let create = &*(lp.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(h, GWLP_USERDATA, create.lpCreateParams as isize);
    }
    let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Context;
    let Some(ctx) = ptr.as_ref() else {
        return DefWindowProcW(h, msg, wp, lp);
    };
    if let Some(action) = event(msg) {
        return LRESULT(isize::from(ctx.events.send(action).is_ok()));
    }
    match msg {
        WM_TRAY => {
            if matches!((lp.0 as u32) & 0xffff, WM_RBUTTONUP | WM_LBUTTONUP) {
                let mut xy = POINT::default();
                if GetCursorPos(&mut xy).is_ok() {
                    menu::handle(h, ctx, Some((xy.x, xy.y)));
                }
            }
        }
        WM_TRAY_DUMP => menu::handle(h, ctx, None),
        WM_TRAY_MENU => menu::handle(h, ctx, Some((wp.0 as i32, lp.0 as i32))),
        WM_CLOSE => {
            let _ = DestroyWindow(h);
        }
        WM_DESTROY => {
            icon::remove(h);
            PostQuitMessage(0);
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            return DefWindowProcW(h, msg, wp, lp);
        }
        id if id != 0 && id == ctx.explorer => ctx.publish(h),
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    LRESULT(0)
}
pub(super) fn serve(
    bits: Arc<AtomicU8>,
    events: Sender<Event>,
    before_exit: Box<dyn Fn() + Send>,
    ready: SyncSender<isize>,
) {
    let Some(icon) = icon::Image::open() else {
        return;
    };
    let Ok(module) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let instance = HINSTANCE(module.0);
    let mut ctx = Context {
        flags: bits,
        events,
        before_exit,
        icon,
        added: Cell::new(false),
        generation: Cell::new(0),
        explorer: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
    };
    unsafe {
        let class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: CLASS,
            lpfnWndProc: Some(receive),
            ..Default::default()
        };
        let _ = RegisterClassW(&class);
        let created = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            w!("Jino的小岛托盘"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            instance,
            Some(std::ptr::from_mut(&mut ctx).cast()),
        );
        let Ok(win) = created else {
            return;
        };
        ctx.publish(win);
        if ready.send(win.0 as isize).is_err() {
            let _ = DestroyWindow(win);
            return;
        }
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        if IsWindow(win).as_bool() {
            let _ = DestroyWindow(win);
        }
    }
}
pub(super) fn request_existing_window(h: HWND, action: Event) -> bool {
    let Some(msg) = command(action) else {
        return false;
    };
    if h.is_invalid() {
        return false;
    }
    let mut delivered = 0;
    unsafe {
        SendMessageTimeoutW(
            h,
            msg,
            WPARAM(0),
            LPARAM(0),
            SMTO_ERRORONEXIT | SMTO_ABORTIFHUNG,
            1500,
            Some(&mut delivered),
        )
        .0 != 0
            && delivered == 1
    }
}
pub fn activate_existing(action: Event) -> bool {
    unsafe {
        if command(action).is_none() {
            return false;
        }
        let (Ok(tray), Ok(app)) = (
            FindWindowW(CLASS, PCWSTR::null()),
            FindWindowW(PCWSTR::null(), w!("Jino的小岛")),
        ) else {
            return false;
        };
        let pid = crate::messenger::windows::window_pid(tray);
        if pid == 0 || pid != crate::messenger::windows::window_pid(app) {
            return false;
        }
        if SendMessageTimeoutW(
            app,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ERRORONEXIT | SMTO_ABORTIFHUNG,
            1500,
            None,
        )
        .0 == 0
        {
            return false;
        }
        let _ = AllowSetForegroundWindow(pid);
        request_existing_window(tray, action)
    }
}
