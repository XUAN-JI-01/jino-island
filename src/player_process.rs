//! Process names used for matching a Windows media or audio session.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::{
    core::PWSTR,
    Win32::{
        Foundation::{ERROR_INSUFFICIENT_BUFFER, HANDLE},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
    },
};

fn exe_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or_default()
}

fn processes(mut visit: impl FnMut(&PROCESSENTRY32W)) {
    let Ok(raw) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return;
    };
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw.0) };
    let handle = HANDLE(snapshot.as_raw_handle());
    let mut entry = PROCESSENTRY32W::default();
    entry.dwSize = std::mem::size_of_val(&entry) as u32;
    let mut next = unsafe { Process32FirstW(handle, &mut entry) };
    while next.is_ok() {
        visit(&entry);
        next = unsafe { Process32NextW(handle, &mut entry) };
    }
}

pub fn matching_pids<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<(u32, &'a str)> {
    let names: Vec<_> = names
        .into_iter()
        .filter(|name| !name.is_empty() && !name.contains(['/', '\\']))
        .collect();
    let mut matches = Vec::new();
    processes(|entry| {
        let end = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        if let Some(&name) = names.iter().find(|name| {
            let mut units = name.encode_utf16();
            entry.szExeFile[..end].iter().all(|&a| {
                units.next().is_some_and(|b| {
                    a == b || a <= 127 && b <= 127 && (a as u8).eq_ignore_ascii_case(&(b as u8))
                })
            }) && units.next().is_none()
        }) {
            matches.push((entry.th32ProcessID, name));
        }
    });
    matches
}

pub fn pids_named(expected: &str) -> Vec<u32> {
    matching_pids([expected])
        .into_iter()
        .map(|(pid, _)| pid)
        .collect()
}

pub fn child_of(pid: u32, parent_exe: &str) -> bool {
    let mut parent = None;
    processes(|entry| {
        if entry.th32ProcessID == pid {
            parent = Some(entry.th32ParentProcessID);
        }
    });
    parent.is_some_and(|owner| image_is(owner, parent_exe))
}

pub fn image_is(pid: u32, expected: &str) -> bool {
    image_path(pid).is_some_and(|full| exe_name(&full).eq_ignore_ascii_case(expected))
}

pub fn image_path(pid: u32) -> Option<String> {
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let process = unsafe { OwnedHandle::from_raw_handle(raw.0) };
    let mut buffer = vec![0u16; 512];
    loop {
        let mut count = buffer.len() as u32;
        let query = unsafe {
            QueryFullProcessImageNameW(
                HANDLE(process.as_raw_handle()),
                PROCESS_NAME_WIN32,
                PWSTR(buffer.as_mut_ptr()),
                &mut count,
            )
        };
        match query {
            Ok(()) => return Some(String::from_utf16_lossy(&buffer[..count as usize])),
            Err(error)
                if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult()
                    && buffer.len() < 32_768 =>
            {
                buffer.resize((buffer.len() * 2).min(32_768), 0);
            }
            Err(_) => return None,
        }
    }
}

#[test]
fn exe_name_takes_file_part() {
    assert_eq!(exe_name(r"C:\Program Files\KuGou\KuGou.exe"), "KuGou.exe");
    assert_eq!(exe_name("cloudmusic.exe"), "cloudmusic.exe");
}

#[test]
fn snapshot_finds_own_process() {
    let me = std::env::current_exe().unwrap();
    let exe = me.file_name().unwrap().to_str().unwrap();
    let pid = std::process::id();
    assert!(pids_named(exe).contains(&pid));
    assert!(image_is(pid, exe));
    assert!(!image_is(pid, "KuGou.exe"));
}
