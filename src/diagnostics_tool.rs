//! Local diagnostics, entered from the About page or an explicit command line switch.
pub const ARG: &str = "--collect-diagnostics";

#[cfg(windows)]
mod bundle;
#[cfg(windows)]
mod environment;
#[cfg(windows)]
mod result_window;

pub fn requested(args: impl Iterator<Item = String>) -> bool {
    args.into_iter().any(|s| s.as_str() == ARG)
}

pub fn launch() -> std::io::Result<()> {
    use std::process::{Command, Stdio};
    let mut child = Command::new(std::env::current_exe()?);
    child
        .arg(ARG)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    child.spawn()?;
    Ok(())
}

#[cfg(windows)]
pub fn run(root: &std::path::Path) -> Result<(), String> {
    use std::{env, path::PathBuf};
    let mut args = env::args_os().skip(1);
    let explicit = match args.position(|item| item == "--diagnostics-output-dir") {
        None => None,
        Some(_) => Some(PathBuf::from(
            args.next()
                .filter(|s| !s.is_empty())
                .ok_or("请指定诊断包保存目录")?,
        )),
    };
    let show_result = explicit.is_none();
    let folder = explicit
        .or_else(result_window::desktop)
        .unwrap_or_else(|| root.to_owned());
    let private = ["LOCALAPPDATA", "APPDATA", "USERPROFILE"]
        .into_iter()
        .filter_map(|name| env::var(name).ok().map(|value| (name, value)))
        .collect::<Vec<_>>();
    let path = bundle::save(root, &folder, environment::collect(), &private)
        .map_err(|e| format!("无法保存诊断包：{e}"))?;
    if show_result {
        result_window::show(&path);
    }
    Ok(())
}
#[cfg(not(windows))]
pub fn run(_: &std::path::Path) -> Result<(), String> {
    Err("诊断包只支持 Windows".into())
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/diagnostics_switch.rs"
));
