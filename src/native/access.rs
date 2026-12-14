use super::*;
use std::cell::Cell;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT,
};
pub(super) const ID: usize = 0x4a49;
thread_local! {
    static REGISTERED:Cell<Option<(HWND,u32,u32,bool)>>=const{Cell::new(None)};
    static HELD:Cell<i32>=const{Cell::new(0)};
    pub(super) static TRIGGER:Cell<bool>=const{Cell::new(false)};
}
pub(super) fn pass() -> bool {
    let k = HELD.get();
    k != 0 && unsafe { GetAsyncKeyState(k) < 0 }
}
pub(super) fn release(hwnd: HWND) {
    if let Some((owner, _, _, valid)) = REGISTERED.get().filter(|v| v.0 == hwnd) {
        if valid {
            let _ = unsafe { UnregisterHotKey(owner, ID as i32) };
        }
        REGISTERED.set(None);
    }
    HELD.set(0);
    TRIGGER.set(false);
}
impl Window {
    pub fn sync_shortcut(
        &self,
        key: Option<(u32, u32)>,
        pass_key: Option<i32>,
    ) -> (bool, bool, bool) {
        if REGISTERED.get().map(|(h, m, v, _)| (h, m, v)) != key.map(|(m, v)| (self.hwnd, m, v)) {
            release(self.hwnd);
            if let Some((m, v)) = key {
                let ok = unsafe {
                    RegisterHotKey(self.hwnd, ID as i32, HOT_KEY_MODIFIERS(m) | MOD_NOREPEAT, v)
                }
                .is_ok();
                REGISTERED.set(Some((self.hwnd, m, v, ok)));
            }
        }
        HELD.set(pass_key.unwrap_or(0));
        (
            REGISTERED.get().is_some_and(|v| !v.3),
            TRIGGER.replace(false),
            pass(),
        )
    }
}
