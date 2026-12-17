//! WeChat attention and activation through its public desktop windows and the Windows shell.
use crate::{
    messenger::{windows::*, Messenger, OpenError, Unread},
    model::WechatWakeShortcut,
};
use std::{
    cell::RefCell,
    path::PathBuf,
    time::{Duration, Instant},
};
#[cfg(test)]
use windows::Win32::Foundation::CloseHandle;
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::Registry::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER},
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
};
mod tray;
#[cfg(test)]
use tray::{
    button_sized, rect_center_inside, remaining_tray_button, taskbar_autohide, taskbar_fully_shown,
    tray_overflow_button, wechat_tray_name, window_rect,
};
pub use tray::{open_wechat_from_tray, wechat_in_tray};
pub(crate) use tray::{dock_buttons, invoke_dock_button,show_task_menu};
pub(crate) const ADAPTER: NativeAdapter = NativeAdapter {
    paths: installed_paths,
    main_frame: wechat_main_frame,
    accounts: None,
    ready: |_| true,
    strict_window: false,
    open: |target, paths, tray| {
        open_wechat(target.unread, paths, tray, None)?;
        Ok(target)
    },
    taskbar: Some(|ctx| Ok(Box::new(Listener::new(ctx)?))),
};
fn wechat_main_frame(class: &str, style: u32, extra: u32) -> bool {
    let supported = class == "WeChatMainWndForPC"
        || (class
            .strip_prefix("Qt")
            .is_some_and(|name| name.ends_with("QWindowIcon")));
    supported && frame_style(class, style, extra)
}
fn protocol_executable(value: &str) -> Option<PathBuf> {
    let raw = value.trim();
    let raw = match raw.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?.0,
        None => raw
            .strip_suffix(" \"%1\"")
            .or_else(|| raw.strip_suffix(" %1"))
            .unwrap_or(raw),
    };
    let exe = PathBuf::from(raw);
    let file = exe.file_name()?.to_str()?;
    (exe.is_absolute()
        && Messenger::Wechat
            .adapter()
            .process_names
            .iter()
            .any(|allowed| file.eq_ignore_ascii_case(allowed)))
    .then_some(exe)
}
fn installed_paths() -> Vec<String> {
    let mut paths = Vec::new();
    let mut register = |path: PathBuf| {
        if path.is_absolute() && path.is_file() {
            if let Ok(file) = path.canonicalize() {
                let normalized = normalized(&file.to_string_lossy());
                if !paths.contains(&normalized) {
                    paths.push(normalized);
                }
            }
        }
    };
    for (folder, exe) in [
        (w!("Software\\Tencent\\Weixin"), "Weixin.exe"),
        (w!("Software\\Tencent\\WeChat"), "WeChat.exe"),
    ] {
        if let Some(dir) = registry_string(HKEY_CURRENT_USER, folder, w!("InstallPath")) {
            register(PathBuf::from(dir).join(exe));
        }
    }
    if let Some(app) = registry_string(
        HKEY_CLASSES_ROOT,
        w!("weixin\\shell\\open\\command"),
        PCWSTR::null(),
    )
    .and_then(|line| protocol_executable(&line))
    {
        register(app);
    }
    paths.extend(
        Messenger::Wechat
            .adapter()
            .process_names
            .iter()
            .map(|exe| format!("*{exe}").to_ascii_lowercase()),
    );
    paths
}
unsafe fn tray_hosts(paths: &[String]) -> Vec<(u32, HWND)> {
    let mut result = Vec::new();
    enumerate_windows(|h| {
        if class_name(h).contains("TrayIcon") && matches(h, paths) {
            result.push((window_pid(h), h));
        }
    });
    result
}
pub(crate) fn account_pid(pid: u32, paths: &[String]) -> u32 {
    if pid == 0 {
        return 0;
    }
    let owners = unsafe { tray_hosts(paths) }
        .into_iter()
        .map(|(pid, _)| pid)
        .collect::<Vec<_>>();
    if owners.is_empty() || owners.contains(&pid) {
        pid
    } else {
        account_tray_pid(pid, &owners, &parent_processes()).unwrap_or(pid)
    }
}
unsafe fn account_main_window(pid: u32, source: Messenger, paths: &[String]) -> Option<HWND> {
    if pid == 0 {
        return None;
    }
    visible_main_window_of(pid, source, paths).or_else(|| {
        let tray = account_pid(pid, paths);
        (tray != pid)
            .then(|| visible_main_window_of(tray, source, paths))
            .flatten()
    })
}
unsafe fn visible_wechat_window(
    unread: Unread,
    paths: &[String],
    check_owner: bool,
) -> Option<HWND> {
    let h = HWND(unread.window as *mut _);
    if unread.source != Messenger::Wechat || unread.pid == 0 {
        return None;
    }
    if usable_main_frame(h, unread.source) && matches(h, paths) {
        let emitter = window_pid(h);
        if emitter == unread.pid || check_owner && account_pid(emitter, paths) == unread.pid {
            return Some(h);
        }
    }
    account_main_window(unread.pid, unread.source, paths)
}
fn wait_for_wechat_foreground(key: Unread, paths: &[String], timeout: Duration) -> bool {
    let until = Instant::now() + timeout;
    while unsafe { foreground_main_pid(Messenger::Wechat, paths) } != Some(key.pid) {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        std::thread::sleep(left.min(Duration::from_millis(75)));
    }
    true
}
fn single_shortcut_account(key: Unread, hosts: &[(u32, HWND)]) -> bool {
    matches!(hosts,[(owner,_)] if key.source==Messenger::Wechat&&key.pid!=0&&*owner==key.pid)
}
fn shortcut_inputs(
    combo: WechatWakeShortcut,
) -> Vec<windows::Win32::UI::Input::KeyboardAndMouse::INPUT> {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let mut keys = Vec::new();
    for (bit, key) in [
        (WechatWakeShortcut::CTRL, VK_CONTROL),
        (WechatWakeShortcut::ALT, VK_MENU),
        (WechatWakeShortcut::SHIFT, VK_SHIFT),
    ] {
        if combo.modifiers & bit != 0 {
            keys.push(key);
        }
    }
    keys.push(VIRTUAL_KEY(combo.key));
    let mut events = Vec::with_capacity(keys.len() * 2);
    for (&key, flags) in keys
        .iter()
        .map(|key| (key, KEYBD_EVENT_FLAGS(0)))
        .chain(keys.iter().rev().map(|key| (key, KEYEVENTF_KEYUP)))
    {
        let mut stroke = KEYBDINPUT::default();
        stroke.wVk = key;
        stroke.dwFlags = flags;
        events.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: stroke },
        });
    }
    events
}
unsafe fn send_shortcut(key: Unread, paths: &[String], combo: WechatWakeShortcut) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    if !single_shortcut_account(key, &tray_hosts(paths))
        || visible_wechat_window(key, paths, true).is_some()
    {
        return false;
    }
    if [
        VK_CONTROL,
        VK_SHIFT,
        VK_MENU,
        VK_LWIN,
        VK_RWIN,
        VIRTUAL_KEY(combo.key),
    ]
    .iter()
    .any(|k| GetAsyncKeyState(k.0 as i32) < 0)
    {
        return false;
    }
    let strokes = shortcut_inputs(combo);
    let size = std::mem::size_of::<INPUT>() as i32;
    let used = SendInput(&strokes, size) as usize;
    if used < strokes.len() {
        let held = used.min(strokes.len() - used);
        if held > 0 {
            let _ = SendInput(&strokes[strokes.len() - held..], size);
        }
    }
    used >= strokes.len() / 2
}
pub(crate) fn open_wechat(
    key: Unread,
    paths: &[String],
    allow_tray: bool,
    shortcut: Option<WechatWakeShortcut>,
) -> Result<(), OpenError> {
    unsafe {
        if key.source != Messenger::Wechat || key.pid == 0 {
            return Err(OpenError::Unidentified);
        }
        if let Some(window) = visible_wechat_window(key, paths, shortcut.is_some()) {
            if IsIconic(window).as_bool() && !ShowWindowAsync(window, SW_RESTORE).as_bool() {
                return Err(OpenError::Unavailable);
            }
            if SetForegroundWindow(window).as_bool() {
                wake_step("微信主窗口已接受激活");
                return Ok(());
            }
        }
        let sent = shortcut.is_some_and(|combo| send_shortcut(key, paths, combo));
        if sent && wait_for_wechat_foreground(key, paths, Duration::from_millis(400)) {
            return Ok(());
        }
        if !allow_tray {
            return Err(OpenError::Failed("请从任务栏或托盘打开微信".into()));
        }
        tray::open(key, paths, sent).map_err(OpenError::Failed)
    }
}

include!("wechat/events.rs");
#[cfg(test)]
mod tests;
