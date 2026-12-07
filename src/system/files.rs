use std::{
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};
use windows::{
    core::{Error, Result, HSTRING, PCWSTR},
    Win32::{
        Foundation::ERROR_CANCELLED,
        System::{
            Com::{CoCreateInstance, CoTaskMemFree, IDataObject, CLSCTX_ALL},
            Ole::{OleInitialize, OleUninitialize, DROPEFFECT_COPY},
        },
        UI::Shell::{
            FileOpenDialog, IFileOpenDialog, ILCreateFromPathW, ILFree, IShellFolder,
            SHBindToParent, SHDoDragDrop, FILEOPENDIALOGOPTIONS, FOS_ALLOWMULTISELECT,
            FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
            SIGDN_FILESYSPATH,
        },
    },
};
pub fn pick_files() -> Result<Vec<PathBuf>> {
    pick_files_for(
        crate::tr!("添加文件到中转站", "Add files to the shelf"),
        true,
    )
}
pub fn pick_files_for(title: &str, multiple: bool) -> Result<Vec<PathBuf>> {
    let flags = if multiple {
        FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST
    } else {
        FOS_FILEMUSTEXIST
    };
    choose(title, flags)
}
pub fn pick_folder_for(title: &str) -> Result<Option<PathBuf>> {
    choose(title, FOS_PICKFOLDERS | FOS_PATHMUSTEXIST).map(|files| files.into_iter().next())
}
fn choose(title: &str, flags: FILEOPENDIALOGOPTIONS) -> Result<Vec<PathBuf>> {
    unsafe {
        let picker: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        picker.SetOptions(flags | FOS_FORCEFILESYSTEM)?;
        picker.SetTitle(&HSTRING::from(title))?;
        match picker.Show(None) {
            Ok(()) => {}
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => return Ok(Vec::new()),
            Err(e) => return Err(e),
        }
        let list = picker.GetResults()?;
        (0..list.GetCount()?)
            .map(|i| {
                let item = list.GetItemAt(i)?;
                let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
                let path = PathBuf::from(OsString::from_wide(name.as_wide()));
                CoTaskMemFree(Some(name.0.cast()));
                Ok(path)
            })
            .collect()
    }
}
pub(super) fn file_data_object(path: &Path) -> Result<IDataObject> {
    unsafe {
        let name: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let absolute = ILCreateFromPathW(PCWSTR(name.as_ptr()));
        if absolute.is_null() {
            return Err(Error::from_win32());
        }
        let mut child = std::ptr::null_mut();
        let folder: Result<IShellFolder> = SHBindToParent(absolute, Some(&mut child));
        let data = folder.and_then(|f| f.GetUIObjectOf(None, &[child.cast_const()], None));
        ILFree(Some(absolute));
        data
    }
}
pub fn drag_file(path: &Path) -> Result<()> {
    unsafe {
        let owned = OleInitialize(None).is_ok();
        let transfer = file_data_object(path)
            .and_then(|data| SHDoDragDrop(None, &data, None, DROPEFFECT_COPY))
            .map(|_| ());
        if owned {
            OleUninitialize();
        }
        transfer
    }
}
