//! Reuse the existing language-switch observer. No shortcut is registered
//! or consumed. Only two transient animation requests can be pending.
use crate::app::feedback::Action::{self, *};
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const CTRL: u16 = 4 | 8;
const ALT: u16 = 16 | 32;

fn action(key: VIRTUAL_KEY, mods: u16) -> Option<Action> {
    let ctrl = mods & CTRL != 0;
    let shift = mods & super::SHIFT != 0;
    let win = mods & super::WIN != 0;
    if mods & ALT != 0 {
        return None;
    }
    Some(match (ctrl, shift, win, key) {
        (true, false, false, VK_C | VK_INSERT) => Copy,
        (true, false, false, VK_X) => Cut,
        (true, _, false, VK_V) | (false, true, false, VK_INSERT) => Paste,
        (true, false, false, VK_Z) => Undo,
        (true, true, false, VK_Z) | (true, false, false, VK_Y) => Redo,
        (true, _, false, VK_N) => New,
        (true, _, false, VK_S) => Save,
        (true, false, false, VK_F) => Search,
        (false, false, false, VK_F2) => Rename,
        (false, _, false, VK_DELETE) => Delete,
        (false, false, false, VK_MEDIA_NEXT_TRACK) => Next,
        (false, false, false, VK_MEDIA_PREV_TRACK) => Previous,
        (false, false, true, VK_LEFT | VK_RIGHT) => Snap,
        (false, false, true, VK_D) => Desktop,
        _ => return None,
    })
}

#[derive(Default)]
struct Requests {
    enabled: bool,
    pending: [Option<Action>; 2],
    clipboard_echo: Option<Instant>,
    snip: Option<Instant>,
}

impl Requests {
    fn push(&mut self, action: Action, now: Instant) {
        if matches!(action, Copy | Cut) {
            self.clipboard_echo = Some(now);
        }
        if self.pending[0].is_none() {
            self.pending[0] = Some(action);
        } else if self.pending[0] != Some(action) {
            self.pending[1] = Some(action);
        }
    }
    fn clipboard(&mut self, image: bool, now: Instant) -> bool {
        if image
            && self
                .snip
                .take()
                .is_some_and(|t| now.duration_since(t) < Duration::from_secs(20))
        {
            self.push(Screenshot, now);
            true
        } else if self
            .clipboard_echo
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(750))
        {
            false
        } else {
            self.push(Copy, now);
            true
        }
    }
}
thread_local! { static REQUESTS: RefCell<Requests> = RefCell::default(); }

pub(crate) fn enable(on: bool) {
    REQUESTS.with_borrow_mut(|s| {
        if on != s.enabled {
            *s = Requests {
                enabled: on,
                ..Default::default()
            };
        }
    });
}
pub(crate) fn take() -> [Option<Action>; 2] {
    REQUESTS.with_borrow_mut(|s| std::mem::take(&mut s.pending))
}

pub(crate) fn resume() {
    REQUESTS.with_borrow_mut(|s| {
        if s.enabled {
            s.push(Resume, Instant::now());
        }
    });
    crate::native::wake_for_action();
}

pub(crate) fn shortcut(code: u32, mods: u16) {
    if !REQUESTS.with_borrow(|s| s.enabled) {
        return;
    }
    let key = VIRTUAL_KEY(code as u16);
    if key == VK_SNAPSHOT
        || (key == VK_S
            && mods & super::WIN != 0
            && mods & super::SHIFT != 0
            && mods & (CTRL | ALT) == 0)
    {
        REQUESTS.with_borrow_mut(|s| s.snip = Some(Instant::now()));
        return;
    }
    let Some(event) = action(key, mods) else {
        return;
    };
    // The existing callback runs before the corresponding async state
    // changes. Ignore operating-system repeats without retaining key codes.
    if unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0 {
        return;
    }
    REQUESTS.with_borrow_mut(|s| s.push(event, Instant::now()));
    crate::native::wake_for_action();
}

pub(crate) fn clipboard_changed() {
    use windows::Win32::{System::DataExchange::*, UI::WindowsAndMessaging::*};
    if !REQUESTS.with_borrow(|s| s.enabled) {
        return;
    }
    // A menu Copy also changes the clipboard. Ignore background writers,
    // clears and the echo from Ctrl+X. Never open or read the clipboard.
    unsafe {
        let Ok(owner) = GetClipboardOwner() else {
            return;
        };
        let (mut source, mut foreground) = (0, 0);
        GetWindowThreadProcessId(owner, Some(&mut source));
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut foreground));
        if source == 0 || CountClipboardFormats() <= 0 {
            return;
        }
        let snip = REQUESTS.with_borrow(|s| s.snip.is_some_and(|t| t.elapsed().as_secs() < 20))
            && (IsClipboardFormatAvailable(8).is_ok() || IsClipboardFormatAvailable(2).is_ok());
        if !snip && source != foreground {
            return;
        }
        if REQUESTS.with_borrow_mut(|s| s.clipboard(snip, Instant::now())) {
            crate::native::wake_for_action();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_shortcuts_are_limited_to_named_actions() {
        for (key, expected) in [
            (VK_C, Copy),
            (VK_INSERT, Copy),
            (VK_X, Cut),
            (VK_V, Paste),
            (VK_Z, Undo),
            (VK_Y, Redo),
            (VK_N, New),
            (VK_S, Save),
            (VK_F, Search),
        ] {
            assert_eq!(action(key, 4), Some(expected));
            assert_eq!(action(key, 8), Some(expected));
            assert_eq!(action(key, 0), None);
            assert_eq!(action(key, 4 | ALT), None);
        }
        assert_eq!(action(VK_Z, 5), Some(Redo));
        assert_eq!(action(VK_DELETE, 0), Some(Delete));
        assert_eq!(action(VK_DELETE, 4 | ALT), None);
        assert_eq!(action(VK_INSERT, 1), Some(Paste));
        assert_eq!(action(VK_F2, 0), Some(Rename));
        assert_eq!(action(VK_BACK, 0), None);
        assert_eq!(action(VK_D, 64), Some(Desktop));
        assert_eq!(action(VK_RIGHT, 64), Some(Snap));
        assert_eq!(action(VK_MEDIA_PREV_TRACK, 0), Some(Previous));
    }
    #[test]
    fn edit_echo_does_not_replace_cut_or_fill_the_queue() {
        let now = Instant::now();
        let mut s = Requests::default();
        s.push(Cut, now);
        assert!(!s.clipboard(false, now + Duration::from_millis(220)));
        s.push(Paste, now);
        assert_eq!(s.pending, [Some(Cut), Some(Paste)]);
        s.snip = Some(now);
        assert!(s.clipboard(true, now));
        assert_eq!(s.pending[1], Some(Screenshot));
        assert!(s.clipboard(false, now + Duration::from_secs(1)));
        assert_eq!(s.pending[1], Some(Copy));
    }
}
