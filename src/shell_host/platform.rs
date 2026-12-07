use crate::App;
use std::path::Path;

#[derive(Default)]
pub(crate) struct Routing {
    about: bool,
    appearance: bool,
    settings: bool,
    calendar: bool,
}
pub(crate) fn startup_route(args: impl Iterator<Item = String>) -> Routing {
    let mut route = Routing::default();
    for value in args {
        match value.as_str() {
            "--about" => route.about = true,
            "--appearance" => route.appearance = true,
            "--settings" => route.settings = true,
            "--calendar" => route.calendar = true,
            _ => {}
        }
    }
    route
}
impl Routing {
    pub(crate) fn open(&self, app: &mut App) {
        if self.about {
            app.open_about();
        } else if self.appearance {
            app.open_appearance();
        } else if self.settings {
            app.open_settings();
        }
        if self.calendar {
            app.open_calendar(None);
        }
    }
    #[cfg(windows)]
    pub(crate) fn existing(&self) -> daozai::tray::Event {
        use daozai::tray::Event;
        if self.about {
            Event::OpenAbout
        } else if self.appearance {
            Event::OpenAppearance
        } else if self.calendar {
            Event::OpenCalendar
        } else {
            Event::OpenSettings
        }
    }
}

#[cfg(windows)]
pub(crate) fn open_path(path: &Path) -> Result<(), String> {
    use windows::{
        core::HSTRING,
        Win32::UI::{
            Shell::{
                SHOpenWithDialog, ShellExecuteExW, OAIF_EXEC, OPENASINFO, SEE_MASK_FLAG_NO_UI,
                SHELLEXECUTEINFOW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    };
    let filename = HSTRING::from(path.as_os_str());
    let mut open = SHELLEXECUTEINFOW::default();
    open.cbSize = std::mem::size_of_val(&open) as u32;
    open.fMask = SEE_MASK_FLAG_NO_UI;
    open.lpFile = windows::core::PCWSTR(filename.as_ptr());
    open.lpVerb = windows::core::w!("open");
    open.nShow = SW_SHOWNORMAL.0;
    let result = unsafe { ShellExecuteExW(&mut open) };
    open_path_result(path, result, || {
        let picker = OPENASINFO {
            pcszFile: open.lpFile,
            oaifInFlags: OAIF_EXEC,
            ..Default::default()
        };
        unsafe { SHOpenWithDialog(None, &picker) }
    })
}
#[cfg(not(windows))]
pub(crate) fn open_path(_: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub(crate) fn open_path_result(
    path: &Path,
    opened: windows::core::Result<()>,
    choose: impl FnOnce() -> windows::core::Result<()>,
) -> Result<(), String> {
    use windows::Win32::Foundation::{ERROR_CANCELLED, ERROR_NO_ASSOCIATION};
    let Err(issue) = opened else {
        return Ok(());
    };
    let resolved = if issue.code() == ERROR_NO_ASSOCIATION.to_hresult() && path.is_file() {
        choose()
    } else {
        Err(issue)
    };
    match resolved {
        Ok(()) => Ok(()),
        Err(err) if err.code() == ERROR_CANCELLED.to_hresult() => Ok(()),
        Err(_) => Err(daozai::tr!(
            "无法打开，请检查文件位置和默认应用",
            "Could not open. Check the file location and default apps."
        )
        .into()),
    }
}
