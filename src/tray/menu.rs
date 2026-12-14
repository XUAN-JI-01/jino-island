use super::{Context, Event, State};
use std::fmt::Write;
use windows::{
    core::{Result, HSTRING, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Threading::ExitProcess,
        UI::WindowsAndMessaging::*,
    },
};
pub(super) const CMD_EXIT: u32 = 1;
pub(super) const CMD_START: u32 = 2;
pub(super) const CMD_MASCOT: u32 = 3;
pub(super) const CMD_ABOUT: u32 = 4;
pub(super) const CMD_MINIMAL: u32 = 5;
const SETTINGS: u32 = 6;
const ACTIVE_ONLY: u32 = 7;
pub(super) fn labels() -> [&'static str; 6] {
    [
        crate::tr!("开机启动", "Launch at startup"),
        crate::tr!("Jino", "Jino"),
        crate::tr!("收至灵动条", "Collapse to strip"),
        crate::tr!("关于Jino的小岛", "About Jino的小岛"),
        crate::tr!("退出", "Quit"),
        crate::tr!("设置…", "Settings…"),
    ]
}
pub(super) fn popup_menu(state: State) -> Result<HMENU> {
    let [startup, mascot, strip, about, exit, settings] = labels();
    let rows = [
        (CMD_START, startup, state.autostart),
        (CMD_MASCOT, mascot, state.pet),
        (CMD_MINIMAL, strip, state.minimal),
        (ACTIVE_ONLY, crate::tr!("简洁模式", "Active items only"), state.active_only),
        (0, "", false),
        (SETTINGS, settings, false),
        (CMD_ABOUT, about, false),
        (CMD_EXIT, exit, false),
    ];
    let menu = unsafe { CreatePopupMenu()? };
    for (id, label, checked) in rows {
        let flags = if id == 0 {
            MF_SEPARATOR
        } else if checked {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        };
        let caption = HSTRING::from(label);
        if let Err(e) = unsafe { AppendMenuW(menu, flags, id as usize, PCWSTR(caption.as_ptr())) } {
            unsafe {
                let _ = DestroyMenu(menu);
            }
            return Err(e);
        }
    }
    Ok(menu)
}
pub(super) fn menu_items(menu: HMENU) -> Vec<(String, bool, bool)> {
    unsafe {
        (0..GetMenuItemCount(menu).max(0) as u32)
            .map(|index| {
                let flags = GetMenuState(menu, index, MF_BYPOSITION);
                let line = flags & MF_SEPARATOR.0 != 0;
                let mut buf = [0u16; 128];
                let size = if line {
                    0
                } else {
                    GetMenuStringW(menu, index, Some(&mut buf), MF_BYPOSITION).max(0) as usize
                };
                (
                    String::from_utf16_lossy(&buf[..size]),
                    flags & MF_CHECKED.0 != 0,
                    line,
                )
            })
            .collect()
    }
}
fn diagnostic(hwnd: HWND, ctx: &Context, menu: HMENU) {
    let Some(path) = std::env::var_os("DAOZAI_TRAY_DUMP") else {
        return;
    };
    let state = ctx.state();
    let mut output = format!(
        "hwnd=0x{:X}\nicon_added={}\nicon_adds={}\nautostart={}\npet={}\nminimal={}\n",
        hwnd.0 as usize,
        ctx.added.get(),
        ctx.generation.get(),
        state.autostart,
        state.pet,
        state.minimal
    );
    for (i, (name, checked, separator)) in menu_items(menu).into_iter().enumerate() {
        let id = i + 1;
        if separator {
            let _ = writeln!(output, "item{id}=(separator)");
        } else {
            let _ = writeln!(output, "item{id}={name}|checked={}", u8::from(checked));
        }
    }
    let _ = std::fs::write(path, output);
}
pub(super) fn handle(hwnd: HWND, ctx: &Context, position: Option<(i32, i32)>) {
    let Ok(menu) = popup_menu(ctx.state()) else {
        return;
    };
    diagnostic(hwnd, ctx, menu);
    let selected = if let Some((x, y)) = position {
        unsafe {
            let _ = SetForegroundWindow(hwnd);
            let _ = SetTimer(hwnd, 12, 16, None);
            let id = TrackPopupMenu(
                menu,
                TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                x,
                y,
                0,
                hwnd,
                None,
            )
            .0 as u32;
            let _ = KillTimer(hwnd, 12);
            let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            id
        }
    } else {
        0
    };
    unsafe {
        let _ = DestroyMenu(menu);
    }
    let event = match selected {
        CMD_EXIT => {
            (ctx.before_exit)();
            super::icon::remove(hwnd);
            unsafe { ExitProcess(0) }
        }
        CMD_MASCOT => Event::TogglePet,
        CMD_MINIMAL => Event::ToggleMinimal,
        ACTIVE_ONLY => Event::ToggleActiveOnly,
        CMD_START => Event::ToggleAutostart,
        CMD_ABOUT => Event::OpenAbout,
        SETTINGS => Event::OpenSettings,
        _ => return,
    };
    let _ = ctx.events.send(event);
}
