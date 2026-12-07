use windows::core::{Error, Result, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

unsafe extern "system" fn passive(hwnd: HWND, kind: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if kind == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    if kind == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    DefWindowProcW(hwnd, kind, w, l)
}

/// Shared host for drawing surfaces. The owner keeps all input, focus and taskbar state.
pub(crate) fn create(class: PCWSTR, mode: WINDOW_EX_STYLE) -> Result<HWND> {
    unsafe {
        let module = GetModuleHandleW(None)?;
        let descriptor = WNDCLASSW {
            hInstance: module.into(),
            lpfnWndProc: Some(passive),
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&descriptor) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(Error::from_win32());
        }
        let passive_flags = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        CreateWindowExW(
            passive_flags | mode,
            class,
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            module,
            None,
        )
    }
}
