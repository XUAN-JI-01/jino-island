//! Receive notifications on a message-only window. No clipboard polling.
use super::{Shared, HISTORY_COPY_FORMAT, MAX_CHARS};
use std::{sync::Mutex, time::Duration};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HGLOBAL, HWND, LPARAM, WPARAM},
        System::{
            DataExchange::*,
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::CF_UNICODETEXT,
            Threading::GetCurrentThreadId,
        },
        UI::WindowsAndMessaging::*,
    },
};
#[derive(Default)]
enum Phase {
    #[default]
    Starting,
    Listening(u32),
    Closed,
}
#[derive(Default)]
pub(super) struct Stop(Mutex<Phase>);
impl Stop {
    pub(super) fn request(&self) {
        let mut phase = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if let Phase::Listening(id) = std::mem::replace(&mut *phase, Phase::Closed) {
            unsafe {
                let _ = PostThreadMessageW(id, WM_QUIT, WPARAM::default(), LPARAM::default());
            }
        }
    }
    fn bind(&self) -> bool {
        let mut phase = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if matches!(*phase, Phase::Closed) {
            return false;
        }
        *phase = Phase::Listening(unsafe { GetCurrentThreadId() });
        true
    }
}
struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = RemoveClipboardFormatListener(self.0);
            let _ = DestroyWindow(self.0);
        }
    }
}
struct Open;
impl Open {
    fn try_at(hwnd: HWND) -> Option<Self> {
        for attempt in 0..5 {
            if unsafe { OpenClipboard(hwnd) }.is_ok() {
                return Some(Self);
            }
            if attempt < 4 {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        None
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

struct Memory {
    handle: HGLOBAL,
    addr: *const u8,
    len: usize,
}
impl Memory {
    fn lock(format: u32) -> Option<Self> {
        unsafe {
            let handle = HGLOBAL(GetClipboardData(format).ok()?.0);
            let len = GlobalSize(handle);
            let addr = GlobalLock(handle).cast::<u8>();
            if addr.is_null() {
                None
            } else {
                Some(Self { handle, addr, len })
            }
        }
    }
}
impl Drop for Memory {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalUnlock(self.handle);
        }
    }
}
struct Formats {
    exclude: u32,
    legacy_ignore: u32,
    permission: u32,
    own: u32,
}
impl Formats {
    fn new() -> Option<Self> {
        let id = |name| clipboard_win::register_format(name).map(|v| v.get());
        Some(Self {
            exclude: id("ExcludeClipboardContentFromMonitorProcessing")?,
            legacy_ignore: id("Clipboard Viewer Ignore")?,
            permission: id("CanIncludeInClipboardHistory")?,
            own: id(HISTORY_COPY_FORMAT)?,
        })
    }
    fn eligible(
        &self,
        available: impl Fn(u32) -> bool,
        permission: impl FnOnce() -> Option<u32>,
    ) -> bool {
        available(CF_UNICODETEXT.0 as u32)
            && ![self.own, self.exclude, self.legacy_ignore]
                .into_iter()
                .any(&available)
            && (!available(self.permission) || permission().is_some_and(|flag| flag != 0))
    }
    fn read(&self, hwnd: HWND) -> Option<String> {
        let _clipboard = Open::try_at(hwnd)?;
        let allowed = self.eligible(
            |id| unsafe { IsClipboardFormatAvailable(id) }.is_ok(),
            || {
                let flag = Memory::lock(self.permission)?;
                (flag.len >= 4).then(|| unsafe { flag.addr.cast::<u32>().read_unaligned() })
            },
        );
        if !allowed {
            return None;
        }
        let text = CF_UNICODETEXT.0 as u32;
        let memory = Memory::lock(text)?;
        let count = (memory.len / 2).min(MAX_CHARS * 2 + 1);
        let words = unsafe { std::slice::from_raw_parts(memory.addr.cast::<u16>(), count) };
        let end = words.iter().position(|w| *w == 0)?;
        Some(String::from_utf16_lossy(&words[..end]))
    }
}
#[cfg(test)]
mod privacy_contracts {
    use super::*;
    #[test]
    fn privacy_markers_block_before_reading_text_or_requesting_a_history_flag() {
        let formats = Formats {
            exclude: 101,
            legacy_ignore: 102,
            permission: 103,
            own: 104,
        };
        let text = CF_UNICODETEXT.0 as u32;
        for blocked in [101, 102, 104] {
            assert!(!formats.eligible(
                |id| [text, blocked, 103].contains(&id),
                || panic!("must stop at exclusion marker")
            ));
        }
        for permitted in [None, Some(0), Some(1)] {
            assert_eq!(
                formats.eligible(|id| [text, 103].contains(&id), || permitted),
                permitted == Some(1)
            );
        }
        assert!(formats.eligible(|id| id == text, || panic!("flag absent")));
    }
}
pub(super) fn run(
    shared: Shared,
    repaint: Box<dyn Fn() + Send>,
    stop: &Stop,
) -> windows::core::Result<()> {
    let Some(formats) = Formats::new() else {
        return Ok(());
    };
    let hwnd = Window(unsafe {
        CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            PCWSTR::null(),
            Default::default(),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            None,
            None,
        )
    }?);
    if !stop.bind() {
        return Ok(());
    }
    let outcome = (|| {
        unsafe { AddClipboardFormatListener(hwnd.0) }?;
        let mut message = MSG::default();
        loop {
            let received = unsafe { GetMessageW(&mut message, None, 0, 0) }.0;
            if received < 0 {
                return Err(windows::core::Error::from_win32());
            }
            if received == 0 {
                break;
            }
            if message.hwnd == hwnd.0 && message.message == 0x031d {
                if shared.is_enabled() {
                    if let Some(text) = formats.read(hwnd.0) {
                        if shared.record_update(&text, false) {
                            repaint();
                        }
                    }
                }
            } else {
                unsafe {
                    DispatchMessageW(&message);
                }
            }
        }
        Ok(())
    })();
    *stop.0.lock().unwrap_or_else(|p| p.into_inner()) = Phase::Closed;
    outcome
}
