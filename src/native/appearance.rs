use super::outline::Region;
use super::HWND;
use std::{
    cell::Cell,
    io::Write,
    time::{Duration, Instant},
};
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::RECT,
        Graphics::Dwm::{
            DwmEnableBlurBehindWindow, DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND,
        },
        System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD},
    },
};
pub(super) fn enable_alpha_composition(hwnd: HWND) -> Result<()> {
    #[cfg(feature = "sdk-material")]
    if eframe::egui_wgpu::winit::direct_composition_active(hwnd.0 as isize) {
        return Ok(());
    }
    let area = Region::rect(RECT {
        right: -1,
        bottom: -1,
        ..Default::default()
    })
    .ok_or_else(windows::core::Error::from_win32)?;
    let config = DWM_BLURBEHIND {
        dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
        fEnable: true.into(),
        hRgnBlur: area.raw(),
        ..Default::default()
    };
    unsafe { DwmEnableBlurBehindWindow(hwnd, &config) }
}
fn transparency_preference() -> Option<bool> {
    let mut value = u32::default();
    let mut bytes = std::mem::size_of_val(&value) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::addr_of_mut!(value).cast()),
            Some(&mut bytes),
        )
    };
    (status.is_ok() && bytes == 4).then_some(value != 0)
}
fn log(message: &str, preference: Option<bool>) {
    let path = crate::model::config_dir().join("glass-diagnostics.txt");
    let limit = 64 * 1024;
    let mut options = std::fs::OpenOptions::new();
    options.create(true).write(true);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > limit) {
        options.truncate(true);
    } else {
        options.append(true);
    }
    if let Ok(mut out) = options.open(path) {
        let setting = preference.map_or("未知", |on| if on { "开" } else { "关" });
        let timestamp = chrono::Local::now();
        let _ = writeln!(
            out,
            "{} · {message} · 系统透明效果：{setting}",
            timestamp.format("%Y-%m-%d %H:%M:%S")
        );
    }
}
pub(super) fn glass_diagnostic(message: &str) {
    log(message, transparency_preference());
}
pub(super) fn compositor_blur_allowed() -> bool {
    thread_local! {static PREVIOUS:Cell<Option<(Instant,bool)>>=const{Cell::new(None)};}
    PREVIOUS.with(|storage| {
        let now = Instant::now();
        let prior = storage.get();
        if let Some((until, on)) = prior {
            if now < until {
                return on;
            }
        }
        let preference = transparency_preference();
        let on = preference.unwrap_or(true);
        if prior.map_or(!on, |(_, last)| last != on) {
            log(
                if on {
                    "系统透明效果已开启，恢复合成引擎模糊"
                } else {
                    "系统透明效果关闭，不使用合成引擎模糊"
                },
                preference,
            );
        }
        storage.set(Some((now + Duration::from_secs(2), on)));
        on
    })
}
