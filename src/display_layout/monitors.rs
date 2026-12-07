use super::{Bounds, Display};
use std::mem::size_of;
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{BOOL, HWND, LPARAM, POINT, RECT},
        Graphics::Gdi::{
            EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, DISPLAY_DEVICEW, HDC,
            HMONITOR, MONITORINFOEXW,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Shell::{SHAppBarMessage, ABE_BOTTOM, ABM_GETAUTOHIDEBAREX, APPBARDATA},
            WindowsAndMessaging::{
                GetAncestor, GetWindowRect, IsWindowVisible, WindowFromPoint,
                EDD_GET_DEVICE_INTERFACE_NAME, GA_ROOT,
            },
        },
    },
};
impl From<RECT> for Bounds {
    fn from(value: RECT) -> Self {
        Self {
            left: value.left,
            top: value.top,
            right: value.right,
            bottom: value.bottom,
        }
    }
}
fn string(buf: &[u16]) -> String {
    let count = buf.iter().position(|v| *v == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..count])
}
fn descriptor(device: &[u16]) -> (String, String) {
    let mut entry = DISPLAY_DEVICEW::default();
    entry.cb = size_of::<DISPLAY_DEVICEW>() as u32;
    if unsafe {
        EnumDisplayDevicesW(
            PCWSTR(device.as_ptr()),
            0,
            &mut entry,
            EDD_GET_DEVICE_INTERFACE_NAME,
        )
    }
    .as_bool()
    {
        (string(&entry.DeviceID), string(&entry.DeviceString))
    } else {
        (String::new(), String::new())
    }
}
fn monitor(handle: HMONITOR) -> Option<Display> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(handle, &mut info.monitorInfo) }.as_bool() {
        return None;
    }
    let screen = info.monitorInfo;
    let bounds = Bounds::from(screen.rcMonitor);
    if !bounds.valid() {
        return None;
    }
    let system_id = string(&info.szDevice);
    let (hardware, friendly) = descriptor(&info.szDevice);
    let primary = screen.dwFlags & 1 == 1;
    let mut label = String::from(crate::tr!("显示器 ", "Display "));
    label.push_str(system_id.strip_prefix(r"\\.\DISPLAY").unwrap_or(&system_id));
    if !friendly.is_empty() {
        label.push_str(" · ");
        label.push_str(&friendly);
    }
    use std::fmt::Write;
    let _ = write!(
        label,
        " · {} × {}",
        i64::from(bounds.right) - i64::from(bounds.left),
        i64::from(bounds.bottom) - i64::from(bounds.top)
    );
    if primary {
        label.push_str(crate::tr!(" · 主屏", " · Primary"));
    }
    let mut bar = APPBARDATA::default();
    bar.cbSize = size_of::<APPBARDATA>() as u32;
    bar.uEdge = ABE_BOTTOM;
    bar.rc = screen.rcMonitor;
    let auto_bottom = unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut bar) };
    let (mut dpi, mut vertical) = (0, 0);
    if unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut vertical) }.is_err()
        || dpi == 0
    {
        dpi = 96;
    }
    Some(Display {
        id: if hardware.is_empty() {
            system_id
        } else {
            hardware
        },
        label,
        bounds,
        work: screen.rcWork.into(),
        auto_bottom,
        primary,
        dpi,
    })
}
unsafe extern "system" fn visit(handle: HMONITOR, _: HDC, _: *mut RECT, context: LPARAM) -> BOOL {
    if let Some(item) = monitor(handle) {
        let displays = unsafe { &mut *(context.0 as *mut Vec<Display>) };
        displays.push(item);
    }
    BOOL(1)
}
pub fn connected() -> Vec<Display> {
    let mut all = Vec::<Display>::new();
    let target = LPARAM((&mut all as *mut Vec<Display>) as isize);
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(visit), target);
    }
    all.sort_by(|a, b| a.label.cmp(&b.label));
    all
}
pub(super) fn revealed_taskbar(screen: &Display, rest: i32) -> Option<i32> {
    let hwnd = HWND(screen.auto_bottom as _);
    let mut area = RECT::default();
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return None;
    }
    unsafe { GetWindowRect(hwnd, &mut area) }.ok()?;
    let bar = Bounds::from(area);
    if !screen.bottom_bar_overlaps(bar) {
        return None;
    }
    let min = i64::from(bar.left.max(screen.bounds.left));
    let max = i64::from(bar.right.min(screen.bounds.right)) - 1;
    if max < min {
        return None;
    }
    let half = (max - min) / 2;
    let inset = 8.min(half);
    let touching = [min + inset, min + half, max - inset].into_iter().any(|x| {
        let at = POINT {
            x: x as i32,
            y: rest.saturating_sub(1),
        };
        unsafe { GetAncestor(WindowFromPoint(at), GA_ROOT) == hwnd }
    });
    touching.then_some(bar.top)
}
