//! Win32 discovery, shared by the account-specific adapters. No window captions or message bodies are collected.
use crate::messenger::{Messenger, Unread};
use std::{collections::HashMap, mem::size_of_val};
use windows::{
    core::{w, Owned, PCWSTR},
    Win32::{
        Foundation::{BOOL, ERROR_NO_MORE_FILES, FILETIME, HANDLE, HWND, LPARAM, RECT},
        Graphics::{
            Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
            Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONULL},
        },
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        System::{
            Diagnostics::ToolHelp::*,
            Registry::{RegGetValueW, HKEY, RRF_RT_REG_SZ},
            RemoteDesktop::ProcessIdToSessionId,
            Threading::GetProcessTimes,
        },
        UI::{
            Shell::{Shell_NotifyIconGetRect, NOTIFYICONIDENTIFIER},
            WindowsAndMessaging::*,
        },
    },
};

pub(crate) fn client_paths(client: Messenger) -> Vec<String> {
    let locate = client.adapter().native.paths;
    locate()
}
pub(crate) fn client_main_frame(client: Messenger, name: &str, style: u32, extra: u32) -> bool {
    let check = client.adapter().native.main_frame;
    check(name, style, extra)
}
pub(crate) fn frame_style(class: &str, style: u32, extra: u32) -> bool {
    if extra & (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW).0 != 0 {
        return false;
    }
    let has = |flags: WINDOW_STYLE| flags.0 & style == flags.0;
    has(WS_SYSMENU | WS_MINIMIZEBOX)
        || ((class == "Chrome_WidgetWin_1" || class.starts_with("Qt"))
            && has(WS_MINIMIZEBOX | WS_THICKFRAME | WS_CAPTION))
}
pub(crate) fn normalized(path: &str) -> String {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    let mut normalized = path.replace('/', r"\");
    if let Some(unc) = normalized.strip_prefix(r"UNC\") {
        normalized = format!(r"\\{unc}");
    }
    normalized.to_lowercase()
}
pub(crate) fn registry_string(hive: HKEY, key: PCWSTR, value: PCWSTR) -> Option<String> {
    unsafe {
        let mut len = 0;
        RegGetValueW(hive, key, value, RRF_RT_REG_SZ, None, None, Some(&mut len))
            .ok()
            .ok()?;
        if len < 2 || len > 65536 || len % 2 != 0 {
            return None;
        }
        let mut data = vec![0u16; (len / 2) as usize];
        RegGetValueW(
            hive,
            key,
            value,
            RRF_RT_REG_SZ,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut len),
        )
        .ok()
        .ok()?;
        let end = data.iter().position(|c| *c == 0)?;
        String::from_utf16(&data[..end]).ok()
    }
}
pub(crate) unsafe fn version_label(path: &str, field: &str) -> Option<String> {
    let wide: Vec<_> = path.encode_utf16().chain(Some(0)).collect();
    let path = PCWSTR(wide.as_ptr());
    let size = GetFileVersionInfoSizeW(path, None);
    if size == 0 || size > 2 * 1024 * 1024 {
        return None;
    }
    let mut resource = vec![0u32; (size as usize).div_ceil(4)];
    GetFileVersionInfoW(path, 0, size, resource.as_mut_ptr().cast()).ok()?;
    let property = |name: PCWSTR| -> Option<(*const u16, usize)> {
        let mut raw = std::ptr::null_mut();
        let mut length = 0;
        let ok = VerQueryValueW(resource.as_ptr().cast(), name, &mut raw, &mut length).as_bool();
        (ok && !raw.is_null() && length != 0).then_some((raw.cast_const().cast(), length as usize))
    };
    let (language, len) = property(w!("\\VarFileInfo\\Translation"))?;
    if len < 4 {
        return None;
    }
    let locales = std::slice::from_raw_parts(language, (len / 2).min(256));
    for locale in locales.chunks_exact(2) {
        let request: Vec<_> = format!(
            "\\StringFileInfo\\{:04x}{:04x}\\{field}",
            locale[0], locale[1]
        )
        .encode_utf16()
        .chain(Some(0))
        .collect();
        let Some((text, len)) = property(PCWSTR(request.as_ptr())) else {
            continue;
        };
        if len > 512 {
            continue;
        }
        let text = std::slice::from_raw_parts(text, len);
        let end = text.iter().position(|c| *c == 0).unwrap_or(len);
        if let Ok(company) = String::from_utf16(&text[..end]) {
            if !company.is_empty() {
                return Some(company);
            }
        }
    }
    None
}
pub(crate) fn company_name(path: &str) -> String {
    struct Item {
        path: String,
        version: Option<std::time::SystemTime>,
        bytes: u64,
        name: String,
    }
    static CACHE: std::sync::Mutex<Vec<Item>> = std::sync::Mutex::new(Vec::new());
    let Ok(meta) = std::fs::metadata(path) else {
        return String::new();
    };
    let version = meta.modified().ok();
    let bytes = meta.len();
    if let Ok(items) = CACHE.lock() {
        if let Some(item) = items
            .iter()
            .find(|item| item.path == path && item.version == version && item.bytes == bytes)
        {
            return item.name.clone();
        }
    }
    let name = unsafe { version_label(path, "CompanyName") }.unwrap_or_default();
    if let Ok(mut items) = CACHE.lock() {
        items.retain(|item| item.path != path);
        if items.len() >= 16 {
            items.remove(0);
        }
        items.push(Item {
            path: path.into(),
            version,
            bytes,
            name: name.clone(),
        });
    }
    name
}
pub(crate) fn publisher_allowed(exe: &str, company: &str) -> bool {
    let company = company.to_lowercase();
    Messenger::ALL
        .iter()
        .map(|client| client.adapter())
        .find(|a| {
            a.process_names
                .iter()
                .any(|name| exe.eq_ignore_ascii_case(name))
        })
        .is_some_and(|a| {
            a.publishers.iter().any(|brand| {
                company.match_indices(brand).any(|(pos, name)| {
                    let tail = pos + name.len();
                    let boundary = |ch: char| !ch.is_ascii_alphanumeric();
                    (pos == 0 || company[..pos].chars().next_back().is_some_and(boundary))
                        && (tail == company.len()
                            || company[tail..].chars().next().is_some_and(boundary))
                })
            })
        })
}
pub(crate) fn path_allowed(image: &str, allow: &[String]) -> bool {
    let file = image.rsplit('\\').next().unwrap_or(image);
    if allow.iter().any(|entry| entry == image) {
        return true;
    }
    let candidate = allow
        .iter()
        .filter_map(|entry| entry.strip_prefix('*'))
        .any(|exe| exe.eq_ignore_ascii_case(file));
    candidate && publisher_allowed(file, &company_name(image))
}
pub(crate) fn window_pid(h: HWND) -> u32 {
    let mut pid = 0;
    if !h.0.is_null() {
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
        }
    }
    pid
}
pub(crate) unsafe fn pid_matches(pid: u32, paths: &[String]) -> bool {
    pid != 0
        && !paths.is_empty()
        && crate::smtc::player_process::image_path(pid)
            .is_some_and(|file| path_allowed(&normalized(&file), paths))
}
pub(crate) unsafe fn matches(h: HWND, paths: &[String]) -> bool {
    pid_matches(window_pid(h), paths)
}
pub(crate) fn class_name(h: HWND) -> String {
    let mut name = [0; 256];
    let len = unsafe { GetClassNameW(h, &mut name) };
    if len > 0 {
        String::from_utf16_lossy(&name[..len as usize])
    } else {
        String::new()
    }
}
pub(crate) fn enumerate_windows(mut each: impl FnMut(HWND)) -> bool {
    unsafe extern "system" fn callback(hwnd: HWND, data: LPARAM) -> BOOL {
        let visitor = &mut *(data.0 as *mut &mut dyn FnMut(HWND));
        visitor(hwnd);
        BOOL(1)
    }
    let mut visit: &mut dyn FnMut(HWND) = &mut each;
    unsafe {
        EnumWindows(
            Some(callback),
            LPARAM(std::ptr::from_mut(&mut visit) as isize),
        )
    }
    .is_ok()
}
pub(crate) unsafe fn foreground_main_pid(client: Messenger, paths: &[String]) -> Option<u32> {
    main_pid_at_window(GetForegroundWindow(), client, paths)
}
pub(crate) unsafe fn main_pid_at_window(
    h: HWND,
    client: Messenger,
    paths: &[String],
) -> Option<u32> {
    if h.0.is_null()
        || IsIconic(h).as_bool()
        || !visible_main_frame(h, client)
        || !matches(h, paths)
    {
        return None;
    }
    if Messenger::OFFICE.contains(&client) && !super::super::desktop::main_window(h, client) {
        return None;
    }
    let owner = window_pid(h);
    Some(if client == Messenger::Wechat {
        crate::wechat::account_pid(owner, paths)
    } else {
        owner
    })
}
pub(crate) unsafe fn visible_main_frame(h: HWND, client: Messenger) -> bool {
    IsWindowVisible(h).as_bool()
        && GetWindow(h, GW_OWNER).is_err()
        && client_main_frame(
            client,
            &class_name(h),
            GetWindowLongW(h, GWL_STYLE) as u32,
            GetWindowLongW(h, GWL_EXSTYLE) as u32,
        )
}
pub(crate) unsafe fn usable_main_frame(h: HWND, client: Messenger) -> bool {
    if !visible_main_frame(h, client) {
        return false;
    }
    let mut hidden = 0u32;
    if DwmGetWindowAttribute(h, DWMWA_CLOAKED, std::ptr::from_mut(&mut hidden).cast(), 4).is_ok()
        && hidden != 0
    {
        return false;
    }
    if IsIconic(h).as_bool() {
        return true;
    }
    let mut rect = RECT::default();
    GetWindowRect(h, &mut rect).is_ok()
        && i64::from(rect.right) - i64::from(rect.left) >= 300
        && i64::from(rect.bottom) - i64::from(rect.top) >= 300
        && !MonitorFromWindow(h, MONITOR_DEFAULTTONULL).0.is_null()
}
pub(crate) unsafe fn visible_main_window_of(
    pid: u32,
    client: Messenger,
    paths: &[String],
) -> Option<HWND> {
    if !pid_matches(pid, paths) {
        return None;
    }
    let mut best = None;
    enumerate_windows(|h| {
        if window_pid(h) == pid && usable_main_frame(h, client) {
            let mut rect = RECT::default();
            let area = if !IsIconic(h).as_bool() && GetWindowRect(h, &mut rect).is_ok() {
                (i64::from(rect.right) - i64::from(rect.left))
                    .saturating_mul(i64::from(rect.bottom) - i64::from(rect.top))
            } else {
                0
            };
            if best.is_none_or(|(score, _)| score < area) {
                best = Some((area, h));
            }
        }
    });
    best.map(|(_, h)| h)
}
pub(crate) fn process_started(handle: HANDLE) -> Option<u64> {
    let mut times = [FILETIME::default(); 4];
    let [created, exit, kernel, user] = &mut times;
    unsafe { GetProcessTimes(handle, created, exit, kernel, user) }.ok()?;
    Some(u64::from(created.dwHighDateTime) * 0x1_0000_0000 + u64::from(created.dwLowDateTime))
}
fn processes(mut visit: impl FnMut(&PROCESSENTRY32W)) -> Option<()> {
    unsafe {
        let snapshot = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?);
        let mut entry = PROCESSENTRY32W::default();
        entry.dwSize = size_of_val(&entry) as u32;
        Process32FirstW(*snapshot, &mut entry).ok()?;
        loop {
            visit(&entry);
            if let Err(end) = Process32NextW(*snapshot, &mut entry) {
                return (end.code() == windows::core::HRESULT::from_win32(ERROR_NO_MORE_FILES.0))
                    .then_some(());
            }
        }
    }
}
pub(crate) fn parent_processes() -> HashMap<u32, u32> {
    let mut parents = HashMap::new();
    let _ = processes(|p| {
        parents.insert(p.th32ProcessID, p.th32ParentProcessID);
    });
    parents
}
pub(crate) fn ancestors(pid: u32, parents: &HashMap<u32, u32>) -> Vec<u32> {
    let mut current = pid;
    let mut result = Vec::new();
    while let Some(&next) = parents.get(&current) {
        if next == 0 || next == pid || result.len() >= 8 || result.contains(&next) {
            break;
        }
        result.push(next);
        current = next;
    }
    result
}
pub(crate) fn account_tray_pid(
    pid: u32,
    owners: &[u32],
    parents: &HashMap<u32, u32>,
) -> Option<u32> {
    if pid == 0 {
        return None;
    }
    if owners.contains(&pid) {
        return Some(pid);
    }
    if let Some(parent) = ancestors(pid, parents)
        .into_iter()
        .find(|p| owners.contains(p))
    {
        return Some(parent);
    }
    let mut children = owners
        .iter()
        .copied()
        .filter(|owner| ancestors(*owner, parents).contains(&pid));
    let one = children.next()?;
    children.next().is_none().then_some(one)
}
pub(crate) fn client_processes(client: Messenger) -> Option<Vec<u32>> {
    let session = |pid| {
        let mut id = 0;
        unsafe { ProcessIdToSessionId(pid, &mut id) }
            .ok()
            .map(|_| id)
    };
    let mine = session(std::process::id())?;
    let mut selected = Vec::new();
    let mut complete = true;
    let executables = client.adapter().process_names;
    processes(|entry| {
        let exe = &entry.szExeFile[..entry
            .szExeFile
            .iter()
            .position(|n| *n == 0)
            .unwrap_or(entry.szExeFile.len())];
        // Only decode and check session IDs for filenames with a plausible length.
        if !executables.iter().any(|name| name.len() == exe.len()) {
            return;
        }
        let name = String::from_utf16_lossy(exe);
        if executables.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
            match session(entry.th32ProcessID) {
                Some(id) if id == mine => selected.push(entry.th32ProcessID),
                None => complete = false,
                _ => {}
            }
        }
    })?;
    complete.then_some(selected)
}
pub(crate) unsafe fn tray_rect(host: HWND, index: u32) -> Option<RECT> {
    let mut item = NOTIFYICONIDENTIFIER::default();
    item.cbSize = size_of_val(&item) as u32;
    item.hWnd = host;
    item.uID = index;
    Shell_NotifyIconGetRect(&item).ok()
}
pub(crate) unsafe fn host_icons(hosts: &[(u32, HWND)], pid: u32) -> Vec<(HWND, u32)> {
    let mut icons = Vec::new();
    for &(owner, host) in hosts {
        if owner == pid {
            for index in 0..=256 {
                if tray_rect(host, index).is_some() {
                    icons.push((host, index));
                }
            }
        }
    }
    icons
}
pub(super) fn original_window_exists(unread: Unread) -> bool {
    let h = HWND(unread.window as *mut _);
    unread.pid != 0 && window_pid(h) == unread.pid && unsafe { IsWindow(h) }.as_bool()
}
