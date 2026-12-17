//! Enumeration runs on a worker. Window titles, contents and command lines are not collected.
use super::window_state::{cloaked, info, process_image_path, shell};
use crate::taskbar::Window;
use std::{
    collections::HashMap,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use windows::{
    core::{w, Interface, PCWSTR},
    Win32::{
        Foundation::HWND,
        System::{Com::*, Threading::GetCurrentThreadId},
        UI::{
            Shell::{IShellLinkW, ShellLink},
            WindowsAndMessaging::*,
        },
    },
};

pub(crate) fn scan() -> Vec<Window> {
    let mut paths = HashMap::new();
    let mut rows = vec![];
    let Ok(all) = super::avoid::avoidance_window_handles() else {
        return rows;
    };
    for h in all {
        unsafe {
            if !IsWindowVisible(h).as_bool()
                || GetWindowLongW(h, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0)
                    != 0
            {
                continue;
            }
            let w = info(h);
            if !w.app_window
                || w.pid == 0
                || w.pid == std::process::id()
                || shell(h)
                || cloaked(h)
                || GetWindowTextLengthW(h) == 0
            {
                continue;
            }
            let Some(path) = paths
                .entry(w.pid)
                .or_insert_with(|| process_image_path(w.pid))
            else {
                continue;
            };
            rows.push(Window {
                handle: w.hwnd,
                pid: w.pid,
                path: PathBuf::from(path.as_str()),
            });
            if rows.len() >= 192 {
                break;
            }
        }
    }
    rows
}
pub(crate) fn foreground() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}
pub(crate) fn cursor() -> Option<(i32, i32)> {
    let mut p = Default::default();
    unsafe {
        GetCursorPos(&mut p).ok()?;
    }
    Some((p.x, p.y))
}
pub(crate) fn activate(w: &Window, minimize: bool) -> bool {
    unsafe {
        let h = HWND(w.handle as _);
        if !IsWindow(h).as_bool()
            || info(h).pid != w.pid
            || cloaked(h)
            || !IsWindowVisible(h).as_bool()
        {
            return false;
        }
        if minimize && !IsIconic(h).as_bool() {
            return ShowWindowAsync(h, SW_MINIMIZE).as_bool();
        }
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        SetForegroundWindow(h).as_bool() || GetForegroundWindow() == h
    }
}

// Resolve local, plain app links for grouping only. Preserve launch arguments by
// always opening the original pinned shortcut, never its extracted target.
pub(crate) fn links(pins: &[PathBuf]) -> HashMap<PathBuf, PathBuf> {
    unsafe fn resolve(p: &Path) -> Option<PathBuf> {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        let wide: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
        file.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;
        let mut buf = [0u16; 2048];
        link.GetArguments(&mut buf).ok()?;
        if buf[0] != 0 {
            return None;
        }
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let n = buf.iter().position(|x| *x == 0)?;
        let target = PathBuf::from(String::from_utf16(&buf[..n]).ok()?);
        target.is_absolute().then_some(target)
    }
    let mut result = HashMap::new();
    if pins.is_empty() {
        return result;
    }
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return result;
        }
        for p in pins {
            if !p.to_string_lossy().starts_with(r"\\") {
                if let Some(target) = resolve(p) {
                    result.insert(p.clone(), target);
                }
            }
        }
        CoUninitialize();
    }
    result
}

// Physical coordinates are essential on mixed-DPI displays with negative origins.
// Only modify the taskbar owned by this UI thread. Leave Explorer untouched.
#[derive(Clone, Copy)]
pub(crate) enum Popup { Tray, Preview }

pub(crate) fn place(
    title:&str,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    exclude: bool,
    raised: bool,
    popup: Option<(Popup, i32)>,
) -> Option<isize> {
    unsafe {
        let mut after = HWND::default();
        let wide=windows::core::HSTRING::from(title);
        let name=PCWSTR(wide.as_ptr());
        while let Ok(hwnd) = FindWindowExW(HWND::default(), after, None, name) {
            after = hwnd;
            if GetWindowThreadProcessId(hwnd, None) != GetCurrentThreadId() {
                continue;
            }
            crate::native::prepare_auxiliary_glass(hwnd);
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let desired = (ex | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) & !WS_EX_APPWINDOW.0;
            if desired != ex {
                SetWindowLongW(hwnd, GWL_EXSTYLE, desired as _);
            }
            if SetWindowDisplayAffinity(
                hwnd,
                if exclude {
                    WDA_EXCLUDEFROMCAPTURE
                } else {
                    WDA_NONE
                },
            )
            .is_err()
                && exclude
            {
                let _ = SetWindowDisplayAffinity(hwnd, WDA_MONITOR);
            }
            // The viewport can be backed by an opaque swapchain. Mask it
            // before showing it so even its very first frame has curved ends.
            if !clip_round(
                hwnd.0 as isize,
                [0, 0, width, height],
                popup.map_or(i32::MAX, |(_, diameter)| diameter),
            ) {
                return None;
            }
            return SetWindowPos(
                hwnd,
                if raised { HWND_TOPMOST } else { HWND_NOTOPMOST },
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .is_ok()
            .then_some(hwnd.0 as isize);
        }
        None
    }
}

/// Window regions are in physical pixels. SetWindowRgn takes ownership on success.
pub(crate) fn clip(handle: isize, bounds: [i32; 4]) -> bool {
    clip_round(handle, bounds, i32::MAX)
}
fn clip_round(handle: isize, [l, t, r, b]: [i32; 4], max: i32) -> bool {
    use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
    let diameter = (b - t).min(r - l).min(max);
    if diameter <= 0 {
        return false;
    }
    unsafe {
        let h = HWND(handle as _);
        if GetWindowThreadProcessId(h, None) != GetCurrentThreadId() {
            return false;
        }
        // The alpha swapchain already paints the antialiased contour. The binary
        // input region must not cut through its coverage at the two caps.
        let mut inset=0;
        #[cfg(feature="sdk-material")]
        if eframe::egui_wgpu::winit::direct_composition_active(handle){inset=2;}
        let region = CreateRoundRectRgn(l,t,r+1,b+1,(diameter-2*inset).max(1),(diameter-2*inset).max(1));
        if region.is_invalid() {
            return false;
        }
        if SetWindowRgn(h, region, false) == 0 {
            let _ = DeleteObject(region);
            return false;
        }
        true
    }
}

pub(crate) fn occupied([l, t, r, b]: [i32; 4]) -> bool {
    use super::window_state::{rect, visible_desktop_window};
    let Ok(handles) = super::avoid::avoidance_window_handles() else {
        return false;
    };
    for h in handles {
        unsafe {
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
                continue;
            }
            let Some(w) = rect(h) else { continue };
            if w.left >= r || w.right <= l || w.top >= b || w.bottom <= t {
                continue;
            }
            let app = info(h);
            if app.app_window
                && app.pid != std::process::id()
                && !shell(h)
                && GetWindowLongW(h, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0)
                    == 0
                && visible_desktop_window(h)
            {
                return true;
            }
        }
    }
    false
}

// Only fixed Windows shell commands are sent on explicit clicks.
#[derive(Clone, Copy)]
pub(crate) enum ShellKey {
    Start,
    Search,
    Tasks,
    Input,
    Notifications,
    Desktop,
}
pub(crate) fn shortcut(command: ShellKey) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let keys: &[VIRTUAL_KEY] = match command {
        ShellKey::Start => &[VK_LWIN],
        ShellKey::Search => &[VK_LWIN, VK_S],
        ShellKey::Tasks => &[VK_LWIN, VK_TAB],
        ShellKey::Input => &[VK_LWIN, VK_SPACE],
        ShellKey::Notifications => {
            #[link(name="ntdll")]
            extern "system" { fn RtlGetVersion(version:*mut windows::Win32::System::SystemInformation::OSVERSIONINFOW)->i32; }
            let mut version=windows::Win32::System::SystemInformation::OSVERSIONINFOW::default(); version.dwOSVersionInfoSize=std::mem::size_of_val(&version) as u32;
            if unsafe{RtlGetVersion(&mut version)}==0 && version.dwBuildNumber<22000 {&[VK_LWIN,VK_A]}else{&[VK_LWIN,VK_N]}
        },
        ShellKey::Desktop => &[VK_LWIN, VK_D],
    };
    unsafe {
        if [VK_CONTROL, VK_MENU, VK_SHIFT, VK_RWIN]
            .iter()
            .chain(keys)
            .any(|v| GetAsyncKeyState(v.0 as i32) < 0)
        {
            return false;
        }
        let mut inputs = Vec::with_capacity(keys.len() * 2);
        for (&key, flags) in keys.iter().map(|k| (k, KEYEVENTF_EXTENDEDKEY)).chain(
            keys.iter()
                .rev()
                .map(|k| (k, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP)),
        ) {
            let flags = if key == VK_LWIN {
                flags
            } else {
                flags & KEYEVENTF_KEYUP
            };
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: key,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            });
        }
        let n = std::mem::size_of::<INPUT>() as i32;
        let sent = SendInput(&inputs, n) as usize;
        if sent < inputs.len() {
            let down = sent.min(inputs.len() - sent);
            if down > 0 {
                let _ = SendInput(&inputs[inputs.len() - down..], n);
            }
            return false;
        }
        true
    }
}

// Query only the mute bit. Never open a recording stream.
pub(crate) fn microphone(toggle: bool) -> Option<bool> {
    use windows::Win32::Media::Audio::{
        eCapture, eConsole, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
        MMDeviceEnumerator,
    };
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let result = (|| {
            let list: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let endpoint = list.GetDefaultAudioEndpoint(eCapture, eConsole).ok()?;
            let ctrl: IAudioEndpointVolume = endpoint.Activate(CLSCTX_ALL, None).ok()?;
            let muted = ctrl.GetMute().ok()?.as_bool();
            if toggle {
                ctrl.SetMute(!muted, std::ptr::null()).ok()?;
                return Some(ctrl.GetMute().ok()?.as_bool());
            }
            Some(muted)
        })();
        if init {
            CoUninitialize();
        }
        result
    }
}

pub(crate) fn on_display(window:&Window,b:crate::display_layout::Bounds)->bool {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let h=HWND(window.handle as _);
        if info(h).pid!=window.pid{return false;}
        let monitor=MonitorFromWindow(h,MONITOR_DEFAULTTONEAREST);
        let mut m=MONITORINFO{cbSize:std::mem::size_of::<MONITORINFO>() as _,..Default::default()};
        GetMonitorInfoW(monitor,&mut m).as_bool() && m.rcMonitor.left==b.left && m.rcMonitor.top==b.top
    }
}
pub(crate) fn request_close(w:&Window)->bool{
    unsafe{
        let hwnd=HWND(w.handle as _);
        IsWindow(hwnd).as_bool() && info(hwnd).pid==w.pid && IsWindowVisible(hwnd).as_bool() &&
        !cloaked(hwnd) && PostMessageW(hwnd,WM_CLOSE,windows::Win32::Foundation::WPARAM(0),windows::Win32::Foundation::LPARAM(0)).is_ok()
    }
}

pub(crate) fn app_verb(path:&Path,admin:bool)->bool{
    use windows::Win32::UI::Shell::{ShellExecuteExW,SHELLEXECUTEINFOW,SEE_MASK_INVOKEIDLIST};
    if !path.is_absolute() || !path.exists() || (admin && !path.extension().is_some_and(|e|e.eq_ignore_ascii_case("exe")||e.eq_ignore_ascii_case("lnk"))) {return false;}
    let name:Vec<_>=path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut args=SHELLEXECUTEINFOW {
        cbSize:std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask:SEE_MASK_INVOKEIDLIST,
        lpVerb:if admin {w!("runas")}else{w!("properties")},
        lpFile:PCWSTR(name.as_ptr()),nShow:SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {ShellExecuteExW(&mut args).is_ok()}
}
