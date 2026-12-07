//! QQ NT associates tray icons and windows with account processes. Keep an
//! ambiguous candidate unresolved until the user can choose it in QQ itself.
use super::{windows::*, Messenger, OpenError, Target, Unread};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};
use windows::{
    core::{w, Owned, PCWSTR},
    Win32::{
        Foundation::{BOOL, HWND, LPARAM, WPARAM},
        System::{
            Registry::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
            Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        },
        UI::WindowsAndMessaging::*,
    },
};

pub(crate) const ADAPTER: NativeAdapter = NativeAdapter {
    paths,
    main_frame,
    accounts: Some(accounts),
    ready,
    strict_window: true,
    taskbar: None,
    open: |target, known, tray| {
        open(target.unread, known, tray)?;
        Ok(target)
    },
};
const TRAY: &str = "Electron_NotifyIconHostWindow";
fn main_frame(class: &str, style: u32, extended: u32) -> bool {
    (class == "TXGuiFoundation" || class == "Chrome_WidgetWin_1")
        && frame_style(class, style, extended)
}
fn icon_path(value: &str) -> &str {
    let (_, suffix) = value.rsplit_once(',').unwrap_or((value, ""));
    let raw = if suffix.trim().parse::<i32>().is_ok() {
        &value[..value.len() - suffix.len() - 1]
    } else {
        value
    };
    raw.trim().trim_matches('"')
}
fn via_handler(line: &str) -> Option<PathBuf> {
    let line = line.trim();
    let exe = if let Some(rest) = line.strip_prefix('"') {
        rest.split_once('"')?.0
    } else {
        line.split_whitespace().next()?
    };
    let helper = Path::new(exe);
    if !helper.is_absolute() || !helper.file_name()?.eq_ignore_ascii_case("timwp.exe") {
        return None;
    }
    let versions = helper.ancestors().find(|dir| {
        dir.file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("versions"))
    })?;
    Some(versions.parent()?.join("QQ.exe"))
}
fn paths() -> Vec<String> {
    let mut known = Vec::new();
    let mut add = |path: PathBuf| {
        if !path.is_absolute()
            || !path
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("QQ.exe"))
            || !path.is_file()
        {
            return;
        }
        if let Ok(path) = path.canonicalize() {
            let path = normalized(&path.to_string_lossy());
            if !known.contains(&path) {
                known.push(path)
            }
        }
    };
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for key in [
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\QQ"),
            w!("Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\QQ"),
        ] {
            if let Some(value) = registry_string(root, key, w!("DisplayIcon")) {
                add(PathBuf::from(icon_path(&value)))
            }
        }
    }
    if let Some(path) = registry_string(
        HKEY_CLASSES_ROOT,
        w!("tencent\\shell\\open\\command"),
        PCWSTR::null(),
    )
    .and_then(|s| via_handler(&s))
    {
        add(path)
    }
    known.push("*qq.exe".to_owned());
    known
}
#[derive(Clone, Copy)]
struct Surface {
    pid: u32,
    window: HWND,
}
struct Windows<'a> {
    allowed: &'a [String],
    trays: Vec<Surface>,
    frames: Vec<Surface>,
}
unsafe extern "system" fn collect(h: HWND, context: LPARAM) -> BOOL {
    let set = &mut *(context.0 as *mut Windows<'_>);
    let class = class_name(h);
    let owned = if class == TRAY {
        Some(true)
    } else if GetWindow(h, GW_OWNER).is_err()
        && main_frame(
            &class,
            GetWindowLongW(h, GWL_STYLE) as u32,
            GetWindowLongW(h, GWL_EXSTYLE) as u32,
        )
    {
        Some(false)
    } else {
        None
    };
    if let Some(tray) = owned.filter(|_| matches(h, set.allowed)) {
        let row = Surface {
            window: h,
            pid: window_pid(h),
        };
        if tray {
            set.trays.push(row)
        } else {
            set.frames.push(row)
        }
    }
    true.into()
}
fn target(s: Surface) -> Option<Target> {
    let p =
        unsafe { Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, s.pid).ok()?) };
    Some(Target {
        started: process_started(*p)?,
        unread: Unread {
            source: Messenger::Qq,
            pid: s.pid,
            window: s.window.0 as isize,
        },
    })
}
fn separate(
    frames: &[Surface],
    trays: &[u32],
    parents: &HashMap<u32, u32>,
) -> Option<Vec<Surface>> {
    let mut unique = HashSet::new();
    let mut standalone = Vec::new();
    for &f in frames {
        if account_tray_pid(f.pid, trays, parents).is_some() {
            continue;
        }
        if !unique.insert(f.pid)
            || trays
                .iter()
                .any(|pid| ancestors(*pid, parents).contains(&f.pid))
        {
            return None;
        }
        standalone.push(f);
    }
    Some(standalone)
}
pub(crate) fn accounts(paths: &[String]) -> Option<Vec<Target>> {
    let mut set = Windows {
        allowed: paths,
        trays: Vec::new(),
        frames: Vec::new(),
    };
    unsafe {
        EnumWindows(
            Some(collect),
            LPARAM((&mut set as *mut Windows<'_>) as isize),
        )
        .ok()?
    }
    if set.trays.is_empty() && set.frames.is_empty() {
        return Some(Vec::new());
    }
    for tray in &set.trays {
        if unsafe { host_icons(&[(tray.pid, tray.window)], tray.pid) }.len() != 1 {
            return None;
        }
    }
    let owners: Vec<_> = set.trays.iter().map(|s| s.pid).collect();
    let parent = if owners.is_empty() {
        HashMap::new()
    } else {
        parent_processes()
    };
    let separate = separate(&set.frames, &owners, &parent)?;
    set.trays.into_iter().chain(separate).map(target).collect()
}
fn ready(target: Target) -> bool {
    ready_with_paths(target, &client_paths(Messenger::Qq))
}
fn ready_with_paths(intended: Target, paths: &[String]) -> bool {
    let Some(available) = accounts(paths) else {
        return false;
    };
    let mut accounts = available
        .into_iter()
        .filter(|n| n.unread.pid == intended.unread.pid);
    accounts.next() == Some(intended) && accounts.next().is_none()
}
fn open(unread: Unread, paths: &[String], _: bool) -> Result<(), OpenError> {
    let h = HWND(unread.window as *mut _);
    if h.0.is_null()
        || !unsafe { IsWindow(h) }.as_bool()
        || window_pid(h) != unread.pid
        || !unsafe { matches(h, paths) }
    {
        wake_step("提醒窗口已不属于该账号");
        return Err(OpenError::Unavailable);
    }
    let front = unsafe { usable_main_frame(h, Messenger::Qq) }
        .then_some(h)
        .or_else(|| unsafe { visible_main_window_of(unread.pid, Messenger::Qq, paths) });
    if let Some(frame) = front {
        if unsafe { IsIconic(frame) }.as_bool() {
            let _ = unsafe { ShowWindowAsync(frame, SW_RESTORE) };
        }
        if unsafe { SetForegroundWindow(frame) }.as_bool() {
            wake_step("系统已接受");
            return Ok(());
        }
        wake_step("系统拒绝切前台");
    } else {
        wake_step("没有可见的 QQ 主窗口")
    }
    if class_name(h) != TRAY {
        wake_step("提醒窗口不是 QQ 托盘宿主");
        return Err(OpenError::Unavailable);
    }
    let icons = unsafe { host_icons(&[(unread.pid, h)], unread.pid) };
    let [(_, id)] = icons.as_slice() else {
        wake_step("托盘图标归属不唯一");
        return Err(OpenError::Unavailable);
    };
    // Electron's Win32 tray host uses WM_APP+1 with the icon ID in wParam
    // and a Win32 mouse event in lParam, following Shell_NotifyIconW.
    for event in [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP] {
        unsafe { PostMessageW(h, WM_APP + 1, WPARAM(*id as usize), LPARAM(event as isize)) }
            .map_err(|_| OpenError::Failed("QQ 托盘暂时无法响应".into()))?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unrelated_processes_and_two_windows_of_one_process_stay_distinct() {
        let first = Surface {
            pid: 42,
            window: HWND::default(),
        };
        let second = Surface { pid: 67, ..first };
        assert!(separate(&[first, first], &[], &HashMap::new()).is_none());
        assert_eq!(
            separate(&[first, second], &[], &HashMap::new())
                .unwrap()
                .len(),
            2
        );
        assert_eq!(icon_path(r#""C:\Apps\QQ.exe",0"#), r"C:\Apps\QQ.exe");
        assert!(via_handler(r#""C:\Apps\versions\v1\timwp.exe" "%1""#)
            .unwrap()
            .ends_with("Apps\\QQ.exe"));
    }
}
