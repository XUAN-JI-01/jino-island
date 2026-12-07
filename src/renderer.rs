use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU8, Ordering},
};

const COMPATIBLE: u8 = 1;
const DIRECT_X: u8 = 2;
static ACTIVE_BACKEND: AtomicU8 = AtomicU8::new(0);

fn set_flag(flag: u8, enabled: bool) {
    if enabled {
        ACTIVE_BACKEND.fetch_or(flag, Ordering::Relaxed);
    } else {
        ACTIVE_BACKEND.fetch_and(!flag, Ordering::Relaxed);
    }
}

pub fn compat_active() -> bool {
    ACTIVE_BACKEND.load(Ordering::Relaxed) & COMPATIBLE != 0
}
pub fn set_compat_active(active: bool) {
    set_flag(COMPATIBLE, active);
}
pub fn compat_dx12() -> bool {
    ACTIVE_BACKEND.load(Ordering::Relaxed) == (COMPATIBLE | DIRECT_X)
}
pub fn set_compat_dx12(active: bool) {
    set_flag(DIRECT_X, active);
}

pub fn is_gl_driver(module: &str) -> bool {
    let leaf = module
        .split(['/', '\\'])
        .next_back()
        .unwrap_or("")
        .to_ascii_lowercase();
    let base = leaf.strip_suffix(".dll").unwrap_or(&leaf);
    match base {
        "opengl32" => true,
        value if value.contains("ogl") => true,
        value => value.contains("icd") && !value.contains("vk"),
    }
}

#[derive(Clone, Copy)]
enum Failure {
    OpenGl,
    Dx12,
}

impl Failure {
    fn path(self, root: &Path) -> PathBuf {
        let file = match self {
            Self::OpenGl => "renderer-fallback.txt",
            Self::Dx12 => "renderer-backend-fallback.txt",
        };
        root.join("diagnostics").join(file)
    }

    fn record(self, root: &Path, detail: &str) -> bool {
        let value: String = detail
            .chars()
            .filter(|c| !c.is_control())
            .take(120)
            .collect();
        let target = self.path(root);
        target
            .parent()
            .is_some_and(|dir| fs::create_dir_all(dir).is_ok())
            && fs::write(target, value).is_ok()
    }

    fn apply(self, root: &Path, settings: &mut crate::model::Settings) -> Option<String> {
        let receipt = self.path(root);
        let detail = fs::read_to_string(&receipt).ok()?;
        let detail = detail.trim();
        let when = chrono::Local::now().format("%m-%d %H:%M");
        let preference = vulkan_file(root);

        let reason = match self {
            Self::OpenGl if !settings.render_compat => {
                settings.render_compat = true;
                Some(
                    crate::tr!("{when} 显卡的 OpenGL 驱动（{detail}）崩溃，已自动切换", "{when} OpenGL driver ({detail}) crashed. Compatibility rendering enabled.";),
                )
            }
            Self::Dx12 if settings.render_compat && !preference.is_file() => {
                crate::model::atomic_write(&preference, b"1").ok()?;
                Some(
                    crate::tr!("{when} Direct3D 12 内存持续上涨（{detail}），已改用 Vulkan", "{when} Direct3D 12 memory kept growing ({detail}). Switched to Vulkan.";),
                )
            }
            _ => None,
        };

        if let Some(message) = &reason {
            settings.render_compat_reason.clone_from(message);
            settings.save();
        }
        let _ = fs::remove_file(receipt);
        reason
    }
}

fn vulkan_file(data: &Path) -> PathBuf {
    data.join("renderer-vulkan.txt")
}

pub fn compat_prefers_vulkan() -> bool {
    vulkan_file(&crate::model::config_dir()).is_file()
}
pub fn clear_vulkan_preference() {
    let _ = fs::remove_file(vulkan_file(&crate::model::config_dir()));
}
pub fn request_backend_fallback(detail: &str) -> bool {
    compat_dx12() && Failure::Dx12.record(&crate::model::config_dir(), detail)
}
pub fn request_fallback(module: &str) {
    Failure::OpenGl.record(&crate::model::config_dir(), module);
}
pub fn apply_pending_fallback() -> Option<String> {
    let root = crate::model::config_dir();
    // The usual startup has no crash record; parsing the settings file here is unnecessary.
    if [Failure::Dx12, Failure::OpenGl]
        .iter()
        .all(|f| !f.path(&root).is_file())
    {
        return None;
    }
    let mut settings = crate::model::Settings::load();
    let backend = Failure::Dx12.apply(&root, &mut settings);
    Failure::OpenGl.apply(&root, &mut settings).or(backend)
}
pub fn compat_requested() -> bool {
    crate::model::Settings::load().render_compat
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fault_filter_uses_the_driver_filename() {
        assert!(is_gl_driver(r"C:\Windows\drivers\IG9ICD64.DLL"));
        assert!(is_gl_driver("path/to/nvoglv64.dll"));
        assert!(is_gl_driver("opengl32"));
        assert!(!is_gl_driver("icd/folder/d3d12.dll"));
        assert!(!is_gl_driver("igvkicd64.dll"));
    }

    #[test]
    fn crash_record_is_scoped_and_bounded() {
        let dir =
            std::env::temp_dir().join(format!("dabai-renderer-record-{}", std::process::id()));
        let message = format!("\n{}\r", "设".repeat(200));
        assert!(Failure::Dx12.record(&dir, &message));
        let saved = fs::read_to_string(Failure::Dx12.path(&dir)).unwrap();
        assert_eq!(saved, "设".repeat(120));
        assert!(!Failure::OpenGl.path(&dir).exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
