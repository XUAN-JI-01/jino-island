use super::{PRODUCT, WM_TRAY};
use std::ffi::c_void;
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::HWND,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};
pub(super) fn load_resource_icon() -> Option<HICON> {
    unsafe {
        let side = GetSystemMetrics(SM_CXSMICON).max(1);
        let handle = LoadImageW(
            GetModuleHandleW(None).ok()?,
            PCWSTR(1usize as *const u16),
            IMAGE_ICON,
            side,
            side,
            LR_DEFAULTCOLOR,
        )
        .ok()?;
        (!handle.is_invalid()).then_some(HICON(handle.0))
    }
}
fn embedded_image(icon: &[u8]) -> Option<&[u8]> {
    if icon.get(..4) != Some(&[0, 0, 1, 0]) {
        return None;
    }
    let n = u16::from_le_bytes(icon.get(4..6)?.try_into().ok()?) as usize;
    let entries = icon.get(6..6 + 16 * n)?;
    entries
        .chunks_exact(16)
        .filter_map(|entry| {
            let side = if entry[0] == 0 {
                256
            } else {
                u16::from(entry[0])
            };
            let read = |p: usize| u32::from_le_bytes(entry[p..p + 4].try_into().unwrap()) as usize;
            let begin = read(12);
            let end = begin.checked_add(read(8))?;
            (end > begin)
                .then(|| icon.get(begin..end).map(|data| (side.abs_diff(32), data)))
                .flatten()
        })
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, data)| data)
}
pub(super) fn load_embedded_icon() -> Option<HICON> {
    let image = embedded_image(include_bytes!("../../assets/jino.ico"))?;
    unsafe { CreateIconFromResourceEx(image, true, 0x30000, 0, 0, LR_DEFAULTCOLOR).ok() }
}
pub(super) struct Image(pub(super) HICON);
impl Image {
    pub(super) fn open() -> Option<Self> {
        load_resource_icon().or_else(load_embedded_icon).map(Self)
    }
}
impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}
fn item(h: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        hWnd: h,
        uID: 1,
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        ..Default::default()
    }
}
pub(super) fn copy_label(target: &mut [u16], text: &str) {
    if target.is_empty() {
        return;
    }
    let mut used = 0;
    for ch in text.chars() {
        if used + ch.len_utf16() >= target.len() {
            break;
        }
        used += ch.encode_utf16(&mut target[used..]).len();
    }
    target[used] = 0;
}
pub(super) fn publish(h: HWND, icon: HICON) -> bool {
    let mut info = item(h);
    info.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    info.uCallbackMessage = WM_TRAY;
    info.hIcon = icon;
    copy_label(&mut info.szTip, PRODUCT);
    unsafe {
        Shell_NotifyIconW(NIM_ADD, &info).as_bool()
            || Shell_NotifyIconW(NIM_MODIFY, &info).as_bool()
    }
}
pub(super) fn remove(h: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &item(h));
    }
}
pub(super) fn balloon(h: HWND, title: &str, body: &str, sound: bool) {
    let mut info = item(h);
    info.uFlags = NIF_INFO;
    info.dwInfoFlags = if sound {
        NIIF_INFO
    } else {
        NIIF_INFO | NIIF_NOSOUND
    };
    copy_label(&mut info.szInfoTitle, title);
    copy_label(&mut info.szInfo, body);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &info);
    }
}
pub fn play_health_sound() {
    use windows::Win32::Media::Audio::{
        PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, SND_NOSTOP,
    };
    static AUDIO: &[u8] = include_bytes!("../../assets/health-reminder.wav");
    let flags = SND_ASYNC | SND_MEMORY | SND_NODEFAULT | SND_NOSTOP;
    unsafe {
        let _ = PlaySoundW(PCWSTR(AUDIO.as_ptr().cast::<c_void>().cast()), None, flags);
    }
}
