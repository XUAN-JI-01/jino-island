use std::{
    ffi::OsStr,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED},
        UI::Shell::{
            FOLDERID_Desktop, ILCreateFromPathW, ILFree, SHGetKnownFolderPath,
            SHOpenFolderAndSelectItems, KF_FLAG_DEFAULT,
        },
        UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK},
    },
};
pub(super) fn desktop() -> Option<PathBuf> {
    unsafe {
        let folder = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
        let value = std::ffi::OsString::from_wide(folder.as_wide());
        CoTaskMemFree(Some(folder.0.cast()));
        (!value.is_empty()).then(|| PathBuf::from(value))
    }
}
fn terminated(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}
pub(super) fn show(file: &Path) {
    let description = format!(
        "诊断包已保存在本机\n{}\n\n日志可能包含歌曲名称和歌手。点击确定后查看文件。",
        file.display()
    );
    let body = terminated(OsStr::new(&description));
    let path = terminated(file.as_os_str());
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(body.as_ptr()),
            w!("Jino的小岛诊断"),
            MB_ICONINFORMATION | MB_OK,
        );
        let owns_apartment = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let target = ILCreateFromPathW(PCWSTR(path.as_ptr()));
        if !target.is_null() {
            let _ = SHOpenFolderAndSelectItems(target, None, 0);
            ILFree(Some(target));
        }
        if owns_apartment {
            CoUninitialize();
        }
    }
}
