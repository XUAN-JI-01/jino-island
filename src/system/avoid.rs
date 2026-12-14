use super::window_state::{cloaked, info, process_image_path, rect, shell, visible_desktop_window};
use crate::{
    avoidance::{self, Candidate},
    messenger::windows::{version_label, window_pid},
    model::{Dock, Settings},
};
use std::{
    cell::{Cell, LazyCell},
    collections::HashSet,
    path::Path,
};
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::{GetLastError, SetLastError, BOOL, ERROR_SUCCESS, HWND, LPARAM, RECT},
        System::Threading::GetCurrentProcessId,
        UI::WindowsAndMessaging::*,
    },
};
pub(crate) fn is_browser_process(name: &str) -> bool {
    let Some((browser, extension)) = name.rsplit_once('.') else {
        return false;
    };
    extension.eq_ignore_ascii_case("exe")
        && [
            "360chrome",
            "360chromex",
            "360se",
            "arc",
            "brave",
            "chrome",
            "chromium",
            "duckduckgo",
            "firefox",
            "floorp",
            "librewolf",
            "msedge",
            "opera",
            "qqbrowser",
            "quark",
            "sogouexplorer",
            "vivaldi",
            "waterfox",
            "zen",
        ]
        .iter()
        .any(|s| browser.eq_ignore_ascii_case(s))
}
mod tiles;
pub(super) fn browser_overlaps_island(window: RECT, island: RECT, dock: Dock) -> bool {
    let (x0,y0,x1,y1) = island_region(island,dock);
    x0 < window.right as f32 && y0 < window.bottom as f32 && x1 > window.left as f32 && y1 > window.top as f32
}
fn island_region(island:RECT,dock:Dock)->(f32,f32,f32,f32) {
    let left = island.left as f32;
    let top = island.top as f32;
    let right = island.right as f32;
    let bottom = island.bottom as f32;
    let (x0, y0, x1, y1) = if dock.is_side() {
        let factor = (right - left) / crate::side_dock::SIDE_W;
        let y = top + crate::side_dock::SIDE_H * factor * 0.5;
        let h = crate::app::PH * factor * 0.5;
        let w = crate::side_dock::SIDE_BAR_W * factor;
        if dock == Dock::Left {
            (left, y - h, left + w, y + h)
        } else {
            (right - w, y - h, right, y + h)
        }
    } else {
        let factor = (right - left) / crate::app::CANVAS_W;
        let x = left + crate::app::WIN_W * factor * 0.5;
        let h = crate::app::BAR_H * factor;
        let w = crate::app::PW * factor * 0.5;
        if dock == Dock::Bottom {
            (x - w, bottom - h, x + w, bottom)
        } else {
            (x - w, top, x + w, top + h)
        }
    };
    (x0,y0,x1,y1)
}
#[cfg(test)]
pub(super) fn window_covers_side(window: RECT, island: RECT, dock: Dock) -> bool {
    browser_overlaps_island(window, island, dock)
}
pub(super) fn avoidance_matches(path: &str, rules: &Settings) -> bool {
    if !rules.browser_minimal {
        return false;
    }
    avoidance::contains_app(&rules.avoid_apps, path)
        || rules.avoid_browsers
            && Path::new(path)
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n|is_browser_process(n)||n.eq_ignore_ascii_case("winword.exe"))
}
fn collect_until<F: FnMut(HWND) -> bool>(mut predicate: F) -> Result<()> {
    struct Visit<'a> {
        callback: &'a mut dyn FnMut(HWND) -> bool,
        stopped: bool,
    }
    unsafe extern "system" fn apply(h: HWND, param: LPARAM) -> BOOL {
        let v = &mut *(param.0 as *mut Visit);
        v.stopped = !(v.callback)(h);
        BOOL::from(!v.stopped)
    }
    let mut visit = Visit {
        callback: &mut predicate,
        stopped: false,
    };
    unsafe {
        SetLastError(ERROR_SUCCESS);
        let result = EnumWindows(Some(apply), LPARAM(std::ptr::from_mut(&mut visit) as isize));
        if visit.stopped || result.is_ok() || GetLastError() == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(Error::from_win32())
        }
    }
}
pub(super) fn avoidance_window_handles() -> Result<Vec<HWND>> {
    let mut views = vec![];
    collect_until(|h| {
        views.push(h);
        true
    })?;
    Ok(views)
}
fn main_for(pid: u32) -> Option<HWND> {
    let mut first = None;
    let mut ambiguous = false;
    collect_until(|h| {
        if window_pid(h) == pid
            && unsafe { visible_desktop_window(h) }
            && !shell(h)
            && info(h).app_window
        {
            if first.is_some() {
                ambiguous = true;
                return false;
            }
            first = Some(h);
        }
        true
    })
    .ok()?;
    (!ambiguous).then_some(first).flatten()
}
fn overlapping_app(pid: u32, island: RECT, dock: Dock) -> bool {
    let mut covered = false;
    let _ = collect_until(|h| {
        covered = window_pid(h) == pid
            && unsafe {
                visible_desktop_window(h)
                    && rect(h).is_some_and(|win| browser_overlaps_island(win, island, dock))
            };
        !covered
    });
    covered
}
pub(super) unsafe fn avoidance_for_window(
    h: HWND,
    island: RECT,
    pid: u32,
    rules: &Settings,
    last: &Cell<Option<(HWND, u32)>>,
    image: impl FnOnce() -> Option<String>,
) -> Option<bool> {
    if !rules.browser_minimal {
        return Some(false);
    }
    if shell(h) {
        last.take();
        return Some(false);
    }
    if IsIconic(GetAncestor(h, GA_ROOTOWNER)).as_bool() {
        return Some(false);
    }
    let visible = visible_desktop_window(h);
    let owner = GetWindow(h, GW_OWNER).ok();
    let main = info(h).app_window;
    if visible {
        match (main, owner, last.get()) {
            (true, None, _) => last.set(Some((h, pid))),
            (_, _, Some((_, prev))) if prev != pid => last.set(None),
            _ => {}
        }
    }
    if !rules.avoid_browsers && rules.avoid_apps.is_empty() {
        return Some(false);
    }
    let path = LazyCell::new(image);
    let registered = || path.as_deref().is_some_and(|p| avoidance_matches(p, rules));
    if visible && registered() {
        return Some(true);
    }
    let max = path.as_deref().is_some_and(|p| {
        Path::new(p)
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("3dsmax.exe"))
            && avoidance::contains_app(&rules.avoid_apps, p)
    });
    if max && overlapping_app(pid, island, rules.dock) {
        return Some(true);
    }
    let mut parent = owner;
    let mut visited = HashSet::new();
    while let Some(host) = parent {
        if !visited.insert(host.0 as isize) || shell(host) {
            break;
        }
        if IsIconic(host).as_bool() {
            return Some(false);
        }
        let parent_pid = window_pid(host);
        if visible_desktop_window(host)
            && (if parent_pid == pid {
                registered()
            } else {
                process_image_path(parent_pid).is_some_and(|p| avoidance_matches(&p, rules))
            })
        {
            if info(host).app_window {
                last.set(Some((host, parent_pid)));
            }
            return Some(true);
        }
        parent = GetWindow(host, GW_OWNER).ok();
    }
    if main || owner.is_some() || !registered() {
        return Some(false);
    }
    let host = last
        .get()
        .filter(|(old, old_pid)| *old_pid == pid && window_pid(*old) == pid)
        .map(|(h, _)| h)
        .or_else(|| main_for(pid));
    Some(host.is_some_and(|h| visible_desktop_window(h)))
}
pub fn browser_at_top(bounds: RECT, rules: &Settings) -> Option<bool> {
    unsafe {
        thread_local! {static LAST:Cell<Option<(HWND,u32)>>=const{Cell::new(None)};}
        let h = GetForegroundWindow();
        let pid = window_pid(h);
        if pid == 0 || pid == GetCurrentProcessId() {
            return None;
        }
        LAST.with(|state| {
            let matched = avoidance_for_window(h, bounds, pid, rules, state, || process_image_path(pid))?;
            if !matched { tiles::reset();return Some(false); }
            let host = if info(h).app_window { h } else {
                state.get().filter(|(owner,id)| *id == pid && window_pid(*owner)==pid).map_or(h,|v|v.0)
            };
            // Keep explicit whole-app rules for popups owned by a different process.
            if !visible_desktop_window(host) {return Some(true)}
            Some(tiles::overlap(host,island_region(bounds,rules.dock)))
        })
    }
}
fn label(path: &Path) -> String {
    unsafe { version_label(&path.to_string_lossy(), "FileDescription") }
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
}
pub(crate) fn avoidance_executable(path: &Path) -> Option<(String, String)> {
    (path.extension()?.eq_ignore_ascii_case("exe") && path.is_file())
        .then(|| (path.to_string_lossy().into_owned(), label(path)))
}
pub(super) fn avoidance_candidates(windows: Vec<HWND>, skip: u32) -> Vec<Candidate> {
    let mut result = Vec::<Candidate>::new();
    let mut pids = HashSet::new();
    for h in windows {
        unsafe {
            let pid = window_pid(h);
            if pid == 0
                || pid == skip
                || pids.contains(&pid)
                || !IsWindowVisible(h).as_bool()
                || cloaked(h)
                || shell(h)
                || GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
            {
                continue;
            }
            let mut title = [0u16; 1024];
            let length = GetWindowTextW(h, &mut title);
            if length <= 0 {
                continue;
            }
            let Some(path) = process_image_path(pid) else {
                continue;
            };
            pids.insert(pid);
            if result
                .iter()
                .any(|app| avoidance::same_app(&app.path, &path))
            {
                continue;
            }
            let file = Path::new(&path);
            let name = label(file);
            let browser = file
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(is_browser_process);
            result.push(Candidate {
                path,
                name,
                browser,
                title: String::from_utf16_lossy(&title[..length as usize]),
            });
        }
    }
    result.sort_by_cached_key(|w| w.name.to_lowercase());
    result
}
pub(crate) fn avoidance_windows() -> std::result::Result<Vec<Candidate>, String> {
    avoidance_window_handles()
        .map(|all| avoidance_candidates(all, unsafe { GetCurrentProcessId() }))
        .map_err(|_| {
            crate::tr!(
                "无法读取正在运行的窗口。可以选择应用的 .exe 文件。",
                "Could not list running windows. Choose the application's .exe file."
            )
            .to_owned()
        })
}
