use super::preview_image;
use eframe::egui::ColorImage;
use std::{ffi::OsStr, mem::size_of, os::windows::ffi::OsStrExt, path::Path};
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::*,
        UI::{
            Shell::*,
            WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL, HICON},
        },
    },
};

struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0);
        }
    }
}
struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}
struct Dc(HDC);
impl Drop for Dc {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.0);
        }
    }
}
impl Dc {
    fn new() -> Option<Self> {
        let raw = unsafe { CreateCompatibleDC(None) };
        (!raw.is_invalid()).then_some(Self(raw))
    }
}
fn wide(path: &OsStr) -> Vec<u16> {
    path.encode_wide().chain(Some(0)).collect()
}
fn info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biPlanes: 1,
            biBitCount: 32,
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biCompression: BI_RGB.0,
            biHeight: -h,
            biWidth: w,
            ..Default::default()
        },
        ..Default::default()
    }
}
fn channels(pixels: &mut [u8], opaque: bool) {
    for b in pixels.chunks_exact_mut(4) {
        b.swap(0, 2);
        if opaque {
            b[3] = 255;
        }
    }
}
pub(super) fn thumbnail(path: &Path, size: i32, flags: SIIGBF) -> Option<(usize, usize, Vec<u8>)> {
    let name = wide(path.as_os_str());
    unsafe {
        let source: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None).ok()?;
        let image = Bitmap(source.GetImage(SIZE { cx: size, cy: size }, flags).ok()?);
        let mut shape = BITMAP::default();
        if GetObjectW(
            image.0,
            size_of::<BITMAP>() as _,
            Some((&raw mut shape).cast()),
        ) == 0
        {
            return None;
        }
        let (w, h) = (shape.bmWidth, shape.bmHeight.checked_abs()?);
        if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) {
            return None;
        }
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let mut layout = info(w, h);
        let dc = Dc::new()?;
        if GetDIBits(
            dc.0,
            image.0,
            0,
            h as u32,
            Some(rgba.as_mut_ptr().cast()),
            &mut layout,
            DIB_RGB_COLORS,
        ) != h
        {
            return None;
        }
        let opaque = rgba[3..].iter().step_by(4).all(|&a| a == 0);
        channels(&mut rgba, opaque);
        Some((w as usize, h as usize, rgba))
    }
}
pub(crate) fn shell_icon(path: &Path) -> Option<ColorImage> {
    let id = wide(path.as_os_str());
    let mut item = SHFILEINFOW::default();
    let flags = SHGFI_ICON | SHGFI_LARGEICON;
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(id.as_ptr()),
            Default::default(),
            Some(&mut item),
            size_of::<SHFILEINFOW>() as _,
            flags,
        )
    };
    if ok == 0 || item.hIcon.is_invalid() {
        return None;
    }
    let icon = Icon(item.hIcon);
    let dc = Dc::new()?;
    const SIDE: i32 = 32;
    unsafe {
        let mut ptr = std::ptr::null_mut();
        let bitmap = Bitmap(
            CreateDIBSection(dc.0, &info(SIDE, SIDE), DIB_RGB_COLORS, &mut ptr, None, 0).ok()?,
        );
        if ptr.is_null() {
            return None;
        }
        let original = SelectObject(dc.0, bitmap.0);
        if original.is_invalid() {
            return None;
        }
        let result = DrawIconEx(dc.0, 0, 0, icon.0, SIDE, SIDE, 0, None, DI_NORMAL);
        SelectObject(dc.0, original);
        result.ok()?;
        let src = std::slice::from_raw_parts_mut(ptr.cast::<u8>(), (SIDE * SIDE * 4) as usize);
        channels(src, false);
        Some(ColorImage::from_rgba_unmultiplied([SIDE as usize; 2], src))
    }
}
fn system_alias(path: &Path) -> Option<&'static Path> {
    let system = std::env::var_os("SystemRoot")?;
    let entry = path
        .strip_prefix(Path::new(&system).join("System32"))
        .ok()?
        .to_str()?;
    if entry.eq_ignore_ascii_case("calc.exe") {
        Some(Path::new(
            r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
        ))
    } else if entry.eq_ignore_ascii_case("notepad.exe") {
        Some(Path::new(
            r"shell:AppsFolder\Microsoft.WindowsNotepad_8wekyb3d8bbwe!App",
        ))
    } else {
        None
    }
}
pub(super) fn file_icon(path: &Path, folder: bool) -> Option<ColorImage> {
    let image = |path: &Path, flags| {
        let (w, h, p) = thumbnail(path, 96, flags)?;
        preview_image(w, h, p)
    };
    // Windows may decorate shell thumbnails with a white picture frame.
    // Launchers should request their native alpha icon, including .lnk targets.
    let launcher = path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext|
        ["exe", "lnk", "url", "ico", "appref-ms"].iter().any(|suffix| ext.eq_ignore_ascii_case(suffix)));
    system_alias(path)
        .and_then(|p| image(p, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK))
        .or_else(|| {
            image(
                path,
                if folder || launcher {
                    SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK
                } else {
                    SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK
                },
            )
        })
        .or_else(|| shell_icon(path))
}
