//! 把岛仔图标作为 RT_GROUP_ICON #1 编进 exe，供 LoadImageW(hInst, 1, ...) 取用。
//! 不引入额外依赖：直接调用 Windows SDK 的 rc.exe，把 .res 交给链接器。

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn find_rc() -> Option<PathBuf> {
    let roots = [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ];
    let mut found: Vec<PathBuf> = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else { continue };
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let rc = dir.join("x64").join("rc.exe");
            if rc.exists() {
                found.push(rc);
            }
        }
    }
    found.sort();
    found.pop()
}

fn main() {
    println!("cargo:rerun-if-changed=CHANGELOG.md");
    let major = env!("CARGO_PKG_VERSION_MAJOR");
    let minor = env!("CARGO_PKG_VERSION_MINOR");
    let patch = env!("CARGO_PKG_VERSION_PATCH");
    let number = if patch == "0" { format!("{major}.{minor}") } else { format!("{major}.{minor}.{patch}") };
    let display = format!("V{number} 正式版");
    println!("cargo:rustc-env=CAPSULE_DISPLAY_VERSION={display}");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/jino.ico");
    println!("cargo:rerun-if-changed=assets/windows.manifest");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=DAOZAI_BUNDLED_HALO");
    println!("cargo:rustc-check-cfg=cfg(daozai_bundled_halo)");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let header = format!(
        "#define CAPSULE_VERSION_PARTS {major},{minor},{patch},0\n\
         #define CAPSULE_FILE_VERSION \"{major}.{minor}.{patch}.0\"\n\
         #define CAPSULE_PRODUCT_VERSION \"{display}\"\n"
    );
    fs::write(out_dir.join("capsule-version.h"), header).expect("无法写入 Windows 版本资源");
    if let Some(path) = env::var_os("DAOZAI_BUNDLED_HALO") {
        let path = PathBuf::from(path);
        println!("cargo:rerun-if-changed={}", path.display());
        fs::copy(path, out_dir.join("daozai-halo.exe")).expect("无法内置电量组件");
        println!("cargo:rustc-cfg=daozai_bundled_halo");
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        let out = out_dir.join("capsule-resource.o");
        let tool = env::var_os("WINDRES").unwrap_or_else(|| "windres".into());
        let status = Command::new(tool)
            .args(["--codepage=65001", "-I"]).arg(&out_dir)
            .args(["-i", "app.rc", "-O", "coff", "-o"])
            .arg(&out).status().expect("windres is required for the Windows application resources");
        assert!(status.success(), "windres could not compile app.rc");
        // Some MinGW GCC endfile specs add default-manifest.o even when the program supplies
        // RT_MANIFEST #1. Shadow only that optional object with a valid, empty ar archive.
        // The explicit resource below also works with drivers that do not add a manifest.
        let search = out_dir.join("manifest-search");
        fs::create_dir_all(&search).expect("create private MinGW resource search directory");
        fs::write(search.join("default-manifest.o"), b"!<arch>\n")
            .expect("prepare the program-owned manifest override");
        println!("cargo:rustc-link-arg=-B{}/", search.display().to_string().replace('\\', "/"));
        println!("cargo:rustc-link-arg={}", out.display());
        return;
    }
    let out = out_dir.join("daozai.res");
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe 未找到，跳过图标资源");
        return;
    };
    let status = Command::new(&rc)
        .arg("/nologo")
        .arg("/I").arg(&out_dir)
        .arg("/fo")
        .arg(&out)
        .arg("app.rc")
        .status();
    if !status.map(|s| s.success()).unwrap_or(false) {
        println!("cargo:warning=rc.exe 编译 app.rc 失败");
        return;
    }
    println!("cargo:rustc-link-arg=/MANIFEST:NO");
    println!("cargo:rustc-link-arg={}", out.display());
}
