//! Non-activating Win32 messages and the short-lived scroll handoff.
use super::*;
pub(crate) fn redraw_root() {
    FG_CONTEXT.with_borrow(|v| {
        if let Some((_, ctx)) = v {
            ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
        }
    });
}
pub(super) unsafe extern "system" fn on_page_wheel(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && l.0 != 0 {
        use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_MENU, VK_SHIFT};
        let message = w.0 as u32;
        let modified = message == WM_MOUSEWHEEL
            && [VK_MENU, VK_SHIFT, VK_CONTROL]
                .iter()
                .any(|k| GetAsyncKeyState(i32::from(k.0)) < 0);
        if route_page_wheel(message, &*(l.0 as *const MSLLHOOKSTRUCT), modified) {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, w, l)
}
pub(super) unsafe fn route_page_wheel(
    message: u32,
    input: &MSLLHOOKSTRUCT,
    modified: bool,
) -> bool {
    let Some((target, area)) = PAGE_WHEEL_TARGET.get() else {
        return false;
    };
    let p = input.pt;
    if pointer::contains((area.left, area.top, area.right, area.bottom), (p.x, p.y)) {
        if message == WM_MOUSEMOVE {
            return false;
        }
        if message == WM_MOUSEWHEEL {
            let mut window = RECT::default();
            if GetWindowRect(target, &mut window).is_ok()
                && inside_hit(
                    p.x.saturating_sub(window.left),
                    p.y.saturating_sub(window.top),
                )
            {
                return false;
            }
            let packed = (u32::from(p.y as u16) << 16) | u32::from(p.x as u16);
            if !modified
                && PostMessageW(
                    target,
                    WM_MOUSEWHEEL,
                    WPARAM((input.mouseData & 0xffff0000) as usize),
                    LPARAM(packed as isize),
                )
                .is_ok()
            {
                return true;
            }
        }
    }
    PAGE_WHEEL_TARGET.set(None);
    redraw_root();
    false
}
pub(super) unsafe extern "system" fn subclass(
    hwnd: HWND,
    kind: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let fallback = || DefSubclassProc(hwnd, kind, w, l);
    if kind==WM_HOTKEY && w.0==access::SEARCH_ID {
        access::SEARCH_TRIGGER.set(Some(crate::system::task_windows::cursor()));
        redraw_root();
        return LRESULT(0);
    }
    if kind==WM_HOTKEY && w.0==access::ID {
        access::TRIGGER.set(true);
        redraw_root();
        return LRESULT(0);
    }
    if kind==WM_NCDESTROY {access::release(hwnd);}
    if kind == WM_POWERBROADCAST && w.0 == PBT_APMRESUMEAUTOMATIC as usize {
        crate::input::actions::resume();
    }
    if kind == WM_CLIPBOARDUPDATE { crate::input::actions::clipboard_changed(); }
    if matches!(kind, WM_DPICHANGED | WM_DISPLAYCHANGE)
        || (kind == WM_SETTINGCHANGE && w.0 == SPI_SETWORKAREA.0 as usize)
    {
        DISPLAY_CHANGED.store(true, Ordering::Relaxed);
    }
    match kind {
        WM_NCCALCSIZE
            if w.0 != 0
                && l.0 != 0
                && RESIZING_CROP.get().is_some_and(|(owner, _)| owner == hwnd) =>
        {
            let info = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
            let old = info.rgrc[2];
            let default = fallback();
            if let Some(overlap) = preserve_overlap(old, info.rgrc[0]) {
                info.rgrc[1..=2].fill(overlap);
                RESIZING_CROP.set(Some((hwnd, true)));
                LRESULT(WVR_VALIDRECTS as isize)
            } else {
                default
            }
        }
        WM_NCACTIVATE => DefSubclassProc(hwnd, kind, w, LPARAM(-1)),
        WM_NCPAINT => LRESULT(0),
        WM_MOUSEACTIVATE
            if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_NOACTIVATE.0 as isize != 0 =>
        {
            LRESULT(MA_NOACTIVATE as isize)
        }
        WM_NCHITTEST if access::pass() => LRESULT(HTTRANSPARENT as isize),
        WM_NCHITTEST => {
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_err() {
                return fallback();
            }
            let x = i32::from(l.0 as i16).saturating_sub(rect.left);
            let y = i32::from((l.0 >> 16) as i16).saturating_sub(rect.top);
            LRESULT(if inside_hit(x, y) {
                HTCLIENT as isize
            } else {
                HTTRANSPARENT as isize
            })
        }
        WM_SHOWWINDOW if w.0 == 0 => fallback(),
        WM_DWMCOMPOSITIONCHANGED
        | WM_DISPLAYCHANGE
        | WM_DWMCOLORIZATIONCOLORCHANGED
        | WM_SHOWWINDOW => {
            let handled = fallback();
            let _ = enable_alpha_composition(hwnd);
            handled
        }
        _ => fallback(),
    }
}
pub(super) unsafe extern "system" fn on_foreground(
    _: HWINEVENTHOOK,
    kind: u32,
    other: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if kind != EVENT_SYSTEM_FOREGROUND || other.is_invalid() {
        return;
    }
    let mut pid = 0;
    let _ = GetWindowThreadProcessId(other, Some(&mut pid));
    if pid != 0 && pid != GetCurrentProcessId() {
        PAGE_WHEEL_TARGET.set(None);
        FG_CHANGED.store(true, Ordering::Relaxed);
        redraw_root();
    }
}
pub(super) unsafe fn apply_style(hwnd: HWND, editing: bool, raise: bool) {
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
    let disallowed =
        (WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX).0 as isize;
    let target = (style | WS_POPUP.0 as isize) & !disallowed;
    let recalc = target != style;
    if recalc {
        SetWindowLongPtrW(hwnd, GWL_STYLE, target);
    }
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    let no_focus = WS_EX_NOACTIVATE.0 as isize;
    let flags =
        (ex | WS_EX_TOOLWINDOW.0 as isize) & !((WS_EX_APPWINDOW | WS_EX_ACCEPTFILES).0 as isize);
    let wanted = if editing {
        flags & !no_focus
    } else {
        flags | no_focus
    };
    if ex != wanted {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, wanted);
    }
    if recalc || raise || ex & WS_EX_TOPMOST.0 as isize == 0 {
        let mut options = SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE;
        if recalc {
            options |= SWP_FRAMECHANGED;
        }
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, options);
    }
}
