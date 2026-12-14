//! The optional official client owns the user's login. Only its reported balance reaches the island.
use std::{
    fs, io::{Read, Write}, path::{Path, PathBuf}, process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering}, time::{Duration, Instant},
};
use serde_json::Value;

// Official Windows amd64 payload and its published SHA-256, Dreamina Canvas CLI 1.5.0.
const DOWNLOAD: &str = "https://jimeng.jianying.com/canvas-cli/install/1_0_0_76/dreamina-canvas_windows_amd64.exe";
const SHA256: &str = "a4262d9e4aef52796c696fa74329331abc7fe59cfa1d61de73d7108614154cf1";
const NAMES: [&str; 3] = ["dreamina-canvas.exe", "dreamina-canvas_windows_amd64.exe", "dreamina-canvas-windows-amd64.exe"];
const CANCELLED: &str = "已取消连接。";

fn managed() -> PathBuf { crate::model::config_dir().join("tools").join("dreamina").join(NAMES[0]) }
fn usable(p: &Path) -> bool {
    p.is_absolute() && p.file_name().is_some_and(|n| NAMES.iter().any(|name| n.eq_ignore_ascii_case(name))) && p.is_file()
}
pub(super) fn find_cli(custom: &str) -> Option<PathBuf> {
    if !custom.trim().is_empty() {
        let path = PathBuf::from(custom.trim().trim_matches('"'));
        return usable(&path).then_some(path);
    }
    let installed = managed();
    if usable(&installed) { return Some(installed); }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map_or_else(Vec::new, |p| std::env::split_paths(&p).collect());
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        dirs.extend([".local/bin", ".dreamina/bin", ".dreamina-canvas/bin", "bin"].map(|p| home.join(p)));
    }
    dirs.into_iter().flat_map(|dir| NAMES.map(|name| dir.join(name))).find(|p| usable(p))
}
fn install(cancel: &AtomicBool) -> Result<PathBuf, String> {
    let dest = managed();
    let dir = dest.parent().ok_or("找不到本地工具目录。")?;
    fs::create_dir_all(dir).map_err(|_| "无法创建即梦工具目录。")?;
    let response = crate::updates::http_agent_builder()?.timeout(Duration::from_secs(90)).build()
        .get(DOWNLOAD).call().map_err(|_| "下载即梦官方工具失败。请重试，或选择已安装的 CLI。")?;
    let tmp = dir.join(format!("download-{}-{}.part", std::process::id(), chrono::Utc::now().timestamp_micros()));
    let mut file = fs::OpenOptions::new().create_new(true).write(true).open(&tmp).map_err(|_| "无法保存即梦工具。")?;
    let result = (|| -> Result<(), String> {
        let mut reader = response.into_reader();
        let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
        let mut buffer = [0u8; 64 * 1024];
        let mut total = 0;
        loop {
            if cancel.load(Ordering::Acquire) { return Err(CANCELLED.into()); }
            let n = reader.read(&mut buffer).map_err(|_| "下载中断，请重试。")?;
            if n == 0 { break; }
            total += n;
            if total > 50 * 1024 * 1024 { return Err("即梦工具大小与发布清单不符。".into()); }
            digest.update(&buffer[..n]);
            file.write_all(&buffer[..n]).map_err(|_| "无法写入即梦工具。")?;
        }
        if hex_digest(digest.finish().as_ref()) != SHA256 {
            return Err("官方工具校验失败，请重试或选择自行安装的官方 CLI。".into());
        }
        file.sync_all().map_err(|_| "无法保存即梦工具。")?;
        Ok(())
    })();
    drop(file);
    let result = result.and_then(|_| fs::rename(&tmp, &dest).map_err(|_| "无法完成即梦工具安装。".to_owned()));
    if result.is_err() { let _ = fs::remove_file(&tmp); }
    result.map(|_| dest)
}
fn hex_digest(bytes: &[u8]) -> String { bytes.iter().map(|v| format!("{v:02x}")).collect() }

fn command(profile:Option<&str>, path: &Path, args: &[&str], seconds: u64, cancel: &AtomicBool) -> Result<Value, String> {
    if cancel.load(Ordering::Acquire) { return Err(CANCELLED.into()); }
    let mut cmd = Command::new(path);
    if let Some(id)=profile {cmd.args(["--profile",id]);}
    #[cfg(windows)] { use std::os::windows::process::CommandExt; cmd.creation_flags(0x08000000); }
    let mut child = cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().map_err(|_| "即梦 CLI 启动失败，请重新选择程序。")?;
    fn collect(pipe: impl Read + Send + 'static) -> std::thread::JoinHandle<std::io::Result<Vec<u8>>> {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            pipe.take(1024 * 1024 + 1).read_to_end(&mut bytes).map(|_| bytes)
        })
    }
    let stdout = collect(child.stdout.take().expect("piped stdout"));
    let stderr = collect(child.stderr.take().expect("piped stderr"));
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let status = loop {
        if let Ok(Some(status)) = child.try_wait() { break status; }
        let cancelled = cancel.load(Ordering::Acquire);
        if cancelled || Instant::now() >= deadline {
            let _ = child.kill(); let _ = child.wait();
            return Err(if cancelled { CANCELLED } else { "即梦响应超时。请检查网络后重试。" }.into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let out = stdout.join().ok().and_then(Result::ok).unwrap_or_default();
    let err = stderr.join().ok().and_then(Result::ok).unwrap_or_default();
    let bytes = if status.success() || err.is_empty() {out} else {err};
    if bytes.len() > 1024 * 1024 { return Err("即梦响应过大。".into()); }
    let json: Value = serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
        .map_err(|_| "即梦 CLI 未返回有效结果，请检查工具版本。")?;
    if !status.success() || json.get("ok").and_then(Value::as_bool) == Some(false) {
        return Err(match json.pointer("/error/reason").and_then(Value::as_str).unwrap_or("") {
            "access_denied" | "authorization_declined" => "你已拒绝本次授权。",
            "expired_token" | "authorization_expired" => "授权页已过期，请重新连接。",
            "network_timeout" | "dns_resolution_failed" | "network_permission_denied" => "无法连接即梦，请检查网络后重试。",
            _ if args.get(1) == Some(&"account") => "暂时读不到积分。请检查网络，或点「登录即梦」重新授权。",
            _ => "即梦未完成授权。请检查网络或更新官方 CLI 后重试。",
        }.into());
    }
    Ok(json)
}
pub(super) fn read_account(path: &Path, cancel: &AtomicBool) -> Result<f64, String> {
    read_profile(None,path,cancel)
}
pub(super) fn read_profile(profile:Option<&str>,path:&Path,cancel:&AtomicBool)->Result<f64,String>{
    let json = command(profile,path, &["auth", "account", "--format", "json"], 18, cancel)?;
    super::credits(&json).ok_or_else(|| "此账户响应未提供可用积分。".into())
}
pub(super) enum Progress {
    Preparing(&'static str),
    Authorize { url: String, user_code: Option<String> },
    Done(Result<f64, String>),
}
fn verification_uri(challenge: &Value) -> Option<(String, Option<String>)> {
    let complete = challenge.get("verificationUriComplete").and_then(Value::as_str).filter(|s| !s.is_empty());
    let raw = complete.or_else(|| challenge.get("verificationUri")?.as_str())?;
    let url = url::Url::parse(raw).ok()?;
    let host = url.host_str()?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() ||
        !["jianying.com", "douyin.com", "bytedance.com", "volcengine.com", "capcut.com", "doubao.com"].iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{domain}"))) { return None; }
    let code = if complete.is_none() {Some(challenge.get("userCode")?.as_str()?.to_owned())} else {None};
    Some((url.into(), code))
}
pub(super) fn connect(custom: &str, cancel: &AtomicBool, report: impl FnMut(Progress)) -> Result<f64, String> {
    connect_profile(None,custom,cancel,report)
}
pub(super) fn connect_profile(profile:Option<&str>,custom:&str,cancel:&AtomicBool,mut report:impl FnMut(Progress))->Result<f64,String>{
    let path = match find_cli(custom) {
        Some(path) => path,
        None if !custom.trim().is_empty() => return Err("找不到指定的 CLI。请选择有效文件，或点「使用官方工具」。".into()),
        None => { report(Progress::Preparing("正在下载并校验即梦官方工具…")); install(cancel)? }
    };
    report(Progress::Preparing("正在连接即梦…"));
    let login = command(profile,&path, &["auth", "login", "--no-browser", "--non-interactive", "--format", "json"], 30, cancel)?;
    match login.pointer("/data/status").and_then(Value::as_str) {
        Some("reused" | "logged_in") => {}
        Some("authorization_required") => {
            let ch = &login["data"]["challenge"];
            let (url, user_code) = verification_uri(ch).ok_or("即梦返回的授权地址无效，请更新官方工具。")?;
            let device = ch.get("deviceCode").and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or("即梦缺少本次授权信息。")?;
            report(Progress::Authorize { url, user_code });
            let result = command(profile,&path, &["auth", "wait", "--device-code", device, "--timeout", "5m", "--format", "json"], 310, cancel)?;
            if result.pointer("/data/status").and_then(Value::as_str) != Some("logged_in") { return Err("授权尚未完成，请重新连接。".into()); }
        }
        _ => return Err("无法识别即梦登录状态，请更新官方工具。".into()),
    }
    report(Progress::Preparing("授权成功，正在读取积分…"));
    read_profile(profile,&path, cancel)
}

#[cfg(test)]
#[test]
fn capsule_desk_jimeng_device_link_validates_origin_and_manual_code() {
    let data = |u: &str| serde_json::json!({"verificationUri":u, "userCode":"TEST-123", "deviceCode":"internal"});
    assert_eq!(verification_uri(&data("https://jimeng.jianying.com/auth")).unwrap().1.as_deref(),Some("TEST-123"));
    assert!(verification_uri(&data("https://jianying.com.example.org/auth")).is_none());
    assert!(verification_uri(&data("file:///example")).is_none());
    assert!(verification_uri(&data("https://abc@jimeng.jianying.com/auth")).is_none());
    assert!(verification_uri(&serde_json::json!({"verificationUriComplete":"https://jimeng.jianying.com/auth?user_code=123"})).unwrap().1.is_none());
}
