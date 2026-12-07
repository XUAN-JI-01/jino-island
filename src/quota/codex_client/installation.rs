//! Locate the CLI bundled with the registered Windows app even when Explorer's PATH lacks it.
use std::path::{Path, PathBuf};

pub(super) fn executable() -> Option<PathBuf> {
    #[cfg(windows)]
    if let Some(path) = app_package::cli() {
        return Some(path);
    }
    let path = std::env::var_os("PATH")?;
    from_path(std::env::split_paths(&path))
}

fn from_path(directories: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    let binary = if cfg!(windows) { "codex.exe" } else { "codex" };
    for entry in directories.filter(|path| path.is_absolute()) {
        let direct = entry.join(binary);
        if direct.is_file() {
            return Some(direct);
        }
        #[cfg(windows)]
        if let Some(path) = npm_cli(&entry) {
            return Some(path);
        }
    }
    None
}

#[cfg(windows)]
fn npm_cli(root: &Path) -> Option<PathBuf> {
    let (cpu, triple) = if cfg!(target_arch = "aarch64") {
        ("arm64", "aarch64-pc-windows-msvc")
    } else {
        ("x64", "x86_64-pc-windows-msvc")
    };
    let scoped = root.join("node_modules/@openai");
    let package = scoped.join("codex");
    let platform = format!("codex-win32-{cpu}");
    let binary = PathBuf::from("vendor").join(triple).join("codex/codex.exe");
    [
        scoped.join(&platform),
        package.join("node_modules/@openai").join(&platform),
        package,
    ]
    .into_iter()
    .map(|installation| installation.join(&binary))
    .find(|path| path.is_file())
}

#[cfg(windows)]
mod app_package {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
    use windows::{
        core::{w, PCWSTR, PWSTR},
        Win32::{
            Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
            Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily},
        },
    };

    // Windows package family includes the publisher id; resolve the version installed for this user.
    const FAMILY: PCWSTR = w!("OpenAI.Codex_2p2nqsd0c76g0");

    fn install_root(name: PCWSTR) -> Option<PathBuf> {
        let mut length = 0;
        unsafe {
            if GetPackagePathByFullName(name, &mut length, PWSTR::null())
                != ERROR_INSUFFICIENT_BUFFER
                || !(2..=32768).contains(&length)
            {
                return None;
            }
            let mut path = vec![0u16; length as usize];
            if GetPackagePathByFullName(name, &mut length, PWSTR(path.as_mut_ptr()))
                != ERROR_SUCCESS
            {
                return None;
            }
            let len = path.iter().position(|&item| item == 0)?;
            Some(OsString::from_wide(&path[..len]).into())
        }
    }

    fn package_version(root: &std::path::Path) -> [u16; 4] {
        let mut version = [0; 4];
        let release = root
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.split('_').nth(1))
            .unwrap_or("");
        for (part, field) in release.split('.').zip(&mut version) {
            *field = part.parse().unwrap_or(0);
        }
        version
    }

    pub(super) fn cli() -> Option<PathBuf> {
        let (mut count, mut characters) = (0, 0);
        unsafe {
            if GetPackagesByPackageFamily(FAMILY, &mut count, None, &mut characters, PWSTR::null())
                != ERROR_INSUFFICIENT_BUFFER
                || !(1..=256).contains(&count)
                || !(1..=65536).contains(&characters)
            {
                return None;
            }
            let mut strings = vec![0u16; characters as usize];
            let mut names = vec![PWSTR::null(); count as usize];
            if GetPackagesByPackageFamily(
                FAMILY,
                &mut count,
                Some(names.as_mut_ptr()),
                &mut characters,
                PWSTR(strings.as_mut_ptr()),
            ) != ERROR_SUCCESS
            {
                return None;
            }
            // Each returned name points into strings, which stays alive throughout the iterator.
            names
                .into_iter()
                .take(count as usize)
                .filter_map(|name| install_root(PCWSTR(name.0)))
                .filter_map(|root| {
                    let cli = root.join("app/resources/codex.exe");
                    cli.is_file().then(|| (package_version(&root), cli))
                })
                .max_by_key(|(version, _)| *version)
                .map(|(_, path)| path)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(run: impl FnOnce(&Path)) {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("dabai-codex-cli-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        run(&dir);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn path_discovery_uses_the_native_cli_and_never_executes_a_shell_shim() {
        fixture(|bin| {
            std::fs::write(bin.join("codex.cmd"), "synthetic shim").unwrap();
            assert!(from_path([PathBuf::from("."), bin.to_owned()].into_iter()).is_none());
            let native = bin.join(if cfg!(windows) { "codex.exe" } else { "codex" });
            std::fs::write(&native, []).unwrap();
            assert_eq!(from_path([bin.to_owned()].into_iter()), Some(native));
        });
    }

    #[cfg(windows)]
    #[test]
    fn finds_the_official_platform_package_with_hoisted_or_nested_npm_dependencies() {
        let (cpu, target) = if cfg!(target_arch = "aarch64") {
            ("arm64", "aarch64-pc-windows-msvc")
        } else {
            ("x64", "x86_64-pc-windows-msvc")
        };
        for parent in [
            "node_modules/@openai",
            "node_modules/@openai/codex/node_modules/@openai",
        ] {
            fixture(|root| {
                let exe = root
                    .join(parent)
                    .join(format!("codex-win32-{cpu}/vendor/{target}/codex/codex.exe"));
                std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
                std::fs::write(&exe, []).unwrap();
                assert_eq!(from_path([root.to_owned()].into_iter()), Some(exe));
            });
        }
    }
}
