use std::{
    ffi::OsStr,
    os::windows::{
        ffi::OsStrExt,
        io::{FromRawHandle, OwnedHandle},
    },
    sync::OnceLock,
};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{
            GetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND,
            ERROR_SUCCESS,
        },
        System::{
            Registry::{
                RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
                RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
            },
            Threading::CreateMutexW,
        },
    },
};
const ENTRY: PCWSTR = w!("JinoIslandDockPreview");
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

pub fn single_instance() -> bool {
    static OWNER: OnceLock<OwnedHandle> = OnceLock::new();
    if OWNER.get().is_some() {
        return false;
    }
    unsafe {
        let Ok(lock) = CreateMutexW(None, false, w!("Local\\JinoIsland.SingleInstance")) else {
            return true;
        };
        let running = GetLastError() == ERROR_ALREADY_EXISTS;
        let lock = OwnedHandle::from_raw_handle(lock.0);
        !running && OWNER.set(lock).is_ok()
    }
}
pub fn autostart_enabled() -> bool {
    let mut length = 0;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            ENTRY,
            RRF_NOEXPAND | RRF_RT_REG_EXPAND_SZ | RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut length),
        ) == ERROR_SUCCESS
            && length > 2
    }
}
pub(super) fn startup_command(exe: &OsStr) -> Vec<u16> {
    std::iter::once(u16::from(b'"'))
        .chain(exe.encode_wide())
        .chain([u16::from(b'"'), 0])
        .collect()
}
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let status = if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let command = startup_command(exe.as_os_str());
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                ENTRY,
                REG_SZ.0,
                Some(command.as_ptr().cast()),
                u32::try_from(command.len() * 2).map_err(|_| "启动路径过长")?,
            )
        }
    } else {
        let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, ENTRY) };
        if result == ERROR_FILE_NOT_FOUND || result == ERROR_PATH_NOT_FOUND {
            return Ok(());
        }
        result
    };
    status.ok().map_err(|e|crate::tr!("无法更新开机启动设置（{}）","Could not update launch at startup ({}).";e.code()))
}
