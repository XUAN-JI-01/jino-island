//! Offline Authenticode verification and explicit activation of an installed client.
use std::{
    ffi::OsStr,
    fs::{File, OpenOptions},
    mem::{size_of, size_of_val},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    process::{Command, Stdio},
};
use windows::{
    core::{Interface, Owned, BSTR, PCWSTR, VARIANT},
    Win32::{
        Foundation::{HANDLE, HWND, INVALID_HANDLE_VALUE},
        Security::{
            Cryptography::{szOID_COMMON_NAME, CertGetNameStringW, CERT_NAME_ATTR_TYPE},
            EqualSid, GetTokenInformation, TokenElevation, TokenUser,
            WinTrust::*,
            TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
        },
        Storage::FileSystem::FILE_SHARE_READ,
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, IServiceProvider,
                CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
            },
            Threading::{
                GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::{
            Shell::{
                IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows,
                SID_STopLevelBrowser, ShellWindows, SVGIO_BACKGROUND, SWC_DESKTOP,
                SWFO_NEEDDISPATCH,
            },
            WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId},
        },
    },
};

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

fn expected_publisher(file: &str, publisher: &str) -> bool {
    [
        ("Feishu.exe", "Beijing Feishu Technology Co.,Ltd."),
        ("Feishu.exe", "Beijing Feishu Technology Co., Ltd."),
        ("Lark.exe", "Lark Technologies Pte. Ltd."),
    ]
    .iter()
    .any(|(app, company)| app.eq_ignore_ascii_case(file) && company.eq_ignore_ascii_case(publisher))
}

struct Verification<'a> {
    request: &'a mut WINTRUST_DATA,
}
impl Verification<'_> {
    fn run(&mut self, step: WINTRUST_DATA_STATE_ACTION) -> bool {
        unsafe {
            self.request.dwStateAction = step;
            let mut policy = WINTRUST_ACTION_GENERIC_VERIFY_V2;
            WinVerifyTrust(
                HWND(INVALID_HANDLE_VALUE.0),
                &mut policy,
                std::ptr::from_mut(self.request).cast(),
            ) == 0
        }
    }
    fn publisher(&self) -> Option<String> {
        unsafe {
            let state = self.request.hWVTStateData;
            if state.is_invalid() {
                return None;
            }
            let provider = WTHelperProvDataFromStateData(state).as_mut()?;
            let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0).as_mut()?;
            let certificate = WTHelperGetProvCertFromChain(signer, 0).as_ref()?.pCert;
            certificate.as_ref()?;
            let name = |buffer: Option<&mut [u16]>| {
                CertGetNameStringW(
                    certificate,
                    CERT_NAME_ATTR_TYPE,
                    0,
                    Some(szOID_COMMON_NAME.as_ptr().cast()),
                    buffer,
                ) as usize
            };
            let length = name(None);
            if !(2..=1024).contains(&length) {
                return None;
            }
            let mut buffer = vec![0; length];
            if name(Some(&mut buffer)) != length || buffer.pop() != Some(0) {
                return None;
            }
            String::from_utf16(&buffer).ok()
        }
    }
}
impl Drop for Verification<'_> {
    fn drop(&mut self) {
        self.run(WTD_STATEACTION_CLOSE);
    }
}

unsafe fn trusted_file(path: PCWSTR, file: HANDLE, accept: impl FnOnce(&str) -> bool) -> bool {
    let mut source = WINTRUST_FILE_INFO::default();
    source.cbStruct = size_of_val(&source) as u32;
    source.hFile = file;
    source.pcwszFilePath = path;
    let mut policy = WINTRUST_DATA::default();
    policy.cbStruct = size_of_val(&policy) as u32;
    policy.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL;
    policy.dwUIChoice = WTD_UI_NONE;
    policy.dwUnionChoice = WTD_CHOICE_FILE;
    policy.Anonymous.pFile = &mut source;
    let mut verification = Verification {
        request: &mut policy,
    };
    verification.run(WTD_STATEACTION_VERIFY)
        && verification.publisher().is_some_and(|name| accept(&name))
}

pub(crate) fn lock_signed_executable(
    path: &Path,
    accept: impl FnOnce(&str) -> bool,
) -> Option<File> {
    if !path.is_absolute() {
        return None;
    }
    // A reader can coexist; replacement or a new writer cannot race activation.
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(path)
        .ok()?;
    let name = wide(path.as_os_str());
    let verified = unsafe {
        trusted_file(
            PCWSTR::from_raw(name.as_ptr()),
            HANDLE(file.as_raw_handle()),
            accept,
        )
    };
    verified.then_some(file)
}

fn query_token(process: HANDLE) -> Option<Owned<HANDLE>> {
    unsafe {
        let mut result = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut result).ok()?;
        Some(Owned::new(result))
    }
}
fn is_elevated(token: HANDLE) -> Option<bool> {
    unsafe {
        let mut flag = TOKEN_ELEVATION::default();
        let mut bytes = 0;
        GetTokenInformation(
            token,
            TokenElevation,
            Some(std::ptr::from_mut(&mut flag).cast()),
            size_of_val(&flag) as u32,
            &mut bytes,
        )
        .ok()?;
        (bytes as usize == size_of::<TOKEN_ELEVATION>()).then_some(flag.TokenIsElevated != 0)
    }
}
fn identity(token: HANDLE) -> Option<Vec<usize>> {
    unsafe {
        let mut bytes = 0;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut bytes);
        if bytes < (size_of::<TOKEN_USER>() as u32) || bytes > 65536 {
            return None;
        }
        let mut storage = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
        GetTokenInformation(
            token,
            TokenUser,
            Some(storage.as_mut_ptr().cast()),
            bytes,
            &mut bytes,
        )
        .ok()?;
        Some(storage)
    }
}
fn ordinary_client_and_shell(client: u32) -> bool {
    unsafe {
        let mut shell = 0;
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut shell));
        let account = |pid| {
            if pid == 0 {
                return None;
            }
            let process =
                Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
            let token = query_token(*process)?;
            if is_elevated(*token)? {
                return None;
            }
            identity(*token)
        };
        match (account(client), account(shell)) {
            (Some(a), Some(b)) => EqualSid(
                (*a.as_ptr().cast::<TOKEN_USER>()).User.Sid,
                (*b.as_ptr().cast::<TOKEN_USER>()).User.Sid,
            )
            .is_ok(),
            _ => false,
        }
    }
}

fn shell_open(path: &Path) -> windows::core::Result<()> {
    unsafe {
        // Explorer owns this automation object. It launches as its normal desktop user.
        struct Apartment(bool);
        impl Drop for Apartment {
            fn drop(&mut self) {
                if self.0 {
                    unsafe { CoUninitialize() }
                }
            }
        }
        let _apartment = Apartment(CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok());
        let shell: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let empty = VARIANT::default();
        let item = shell.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut 0, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser = item
            .cast::<IServiceProvider>()?
            .QueryService(&SID_STopLevelBrowser)?;
        let background: IDispatch = browser
            .QueryActiveShellView()?
            .GetItemObject(SVGIO_BACKGROUND)?;
        let dispatch: IShellDispatch2 = background
            .cast::<IShellFolderViewDual>()?
            .Application()?
            .cast()?;
        let name: Vec<_> = path.as_os_str().encode_wide().collect();
        dispatch.ShellExecute(&BSTR::from_wide(&name)?, &empty, &empty, &empty, &empty)
    }
}

pub(super) fn launch_feishu(path: &Path, pid: u32) -> Result<(), &'static str> {
    let file = path
        .file_name()
        .and_then(OsStr::to_str)
        .ok_or("无法确认客户端程序名")?;
    let _locked = lock_signed_executable(path, |name| expected_publisher(file, name))
        .ok_or("客户端签名或签名发布者无法验证")?;
    let current = query_token(unsafe { GetCurrentProcess() })
        .and_then(|token| is_elevated(*token))
        .ok_or("无法确认运行权限")?;
    if current {
        if !ordinary_client_and_shell(pid) {
            return Err("请从客户端自己的系统托盘打开");
        }
        return shell_open(path).map_err(|_| "无法通过资源管理器打开客户端，请从托盘打开");
    }
    let folder = path.parent().ok_or("无法确认客户端安装目录")?;
    Command::new(path)
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|_| "启动客户端程序失败")
}

#[cfg(test)]
mod tests;
