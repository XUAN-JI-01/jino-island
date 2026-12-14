//! 自动检查正式版更新，下载与安装由用户确认。
use eframe::egui;
use std::{io::{Read, Write}, path::PathBuf, sync::{mpsc::{self, Receiver}, Arc, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant}};
mod dialog;
mod github;
use github::check_github;

pub(crate) const REPOSITORY: &str = "https://github.com/XUAN-JI-01/jino-island";
const MAX_METADATA: usize = 256 * 1024;
const API: &str = "https://api.github.com/repos/XUAN-JI-01/jino-island/releases/latest";
const RELEASES: &str = "https://github.com/XUAN-JI-01/jino-island/releases/latest";
const STARTUP_WINDOW: Duration = Duration::from_secs(10);
const CHECK_INTERVAL: Duration = Duration::from_secs(3 * 3600);
const RETRY_INTERVAL: Duration = Duration::from_secs(3600);
const MANUAL_INTERVAL: Duration = Duration::from_secs(30);
const MAX_SERVER_WAIT: i64 = 365 * 24 * 3600;
#[cfg(windows)]
const INSTALL_PREPARE_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
struct Release { version: String, notes: String, page: String, package: Option<Package>, retry_at: Option<i64> }
#[derive(Clone, Debug)]
pub(crate) struct Package { pub(crate) url: String, pub(crate) size: u64, pub(crate) hash: String }

#[derive(Debug)]
struct CheckFailure {
    message: String,
    retry_at: Option<i64>,
}

impl From<String> for CheckFailure {
    fn from(message: String) -> Self { Self { message, retry_at: None } }
}

impl From<&str> for CheckFailure {
    fn from(message: &str) -> Self { message.to_owned().into() }
}

type CheckResult = Result<Option<Release>, CheckFailure>;
enum Event { Checked(CheckResult), Progress(f32), Ready(PathBuf), Installed, Failed(String) }

// The first two entries are the schedule written by 3.0.1. The optional third
// entry preserves a server-requested wait across restarts and manual checks.
#[derive(Default, serde::Deserialize, serde::Serialize)]
struct CheckSchedule(i64, Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] Option<i64>);

#[derive(Default)]
pub(crate) struct State {
    pub(crate) feedback: Option<crate::app::feedback::Action>,
    rx: Option<Receiver<Event>>,
    result: Option<CheckResult>,
    cancel: Option<Arc<AtomicBool>>,
    progress: f32,
    message: String,
    dialog_open: bool,
    focus_requested: bool,
    logo: Option<egui::TextureHandle>,
    next_auto_check: Option<Instant>,
    manual_check_after: Option<Instant>,
    server_retry_at: Option<i64>,
    automatic_check_until: Option<Instant>,
    notified_version: Option<String>,
    history_path: Option<PathBuf>,
}

impl Drop for State {
    fn drop(&mut self) { if let Some(cancel) = &self.cancel { cancel.store(true, Ordering::Relaxed); } }
}

impl State {
    pub(crate) fn load(path: PathBuf) -> Self {
        let mut state = Self::default();
        let CheckSchedule(next, notified_version, retry_at) = std::fs::read(&path).ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let now = chrono::Utc::now().timestamp();
        let remaining = next.saturating_sub(now).clamp(0, CHECK_INTERVAL.as_secs() as i64);
        let backoff = retry_at.unwrap_or_default().saturating_sub(now).clamp(0, MAX_SERVER_WAIT);
        state.next_auto_check = Some(Instant::now() + Duration::from_secs(remaining.max(backoff) as u64));
        if backoff > 0 {
            state.server_retry_at = Some(now + backoff);
            state.manual_check_after = Some(Instant::now() + Duration::from_secs(backoff as u64));
        }
        // A previously offered build is now actually running. Consume its
        // marker once, preserving the next check and server retry deadlines.
        if notified_version.as_deref().and_then(version).is_some_and(|v| Some(v) == version(env!("CARGO_PKG_VERSION"))) {
            let consumed = CheckSchedule(next, None, retry_at);
            if let Ok(bytes) = serde_json::to_vec(&consumed) {
                if crate::model::atomic_write(&path, &bytes).is_ok() {
                    state.feedback = Some(crate::app::feedback::Action::Updated);
                }
            }
        } else {
            state.notified_version = notified_version;
        }
        state.history_path = Some(path);
        state
    }

    fn remember_check(&mut self, delay: Duration) {
        self.next_auto_check = Some(Instant::now() + delay);
        let Some(path) = &self.history_path else { return };
        let next = chrono::Utc::now().timestamp() + delay.as_secs() as i64;
        if let Some(parent) = path.parent() {
            if std::fs::create_dir_all(parent).is_err() { return; }
        }
        if let Ok(bytes) = serde_json::to_vec(&CheckSchedule(next, self.notified_version.clone(), self.server_retry_at)) {
            let _ = crate::model::atomic_write(path, &bytes);
        }
    }

    /// Automatic checks use the saved per-user interval. Manual checks and active downloads
    /// are still polled when the preference is off.
    pub(crate) fn poll_with_auto(&mut self, ctx: &egui::Context, automatic: bool) {
        self.poll(ctx);
        if !automatic || self.rx.is_some() || self.dialog_open {
            return;
        }
        let now = Instant::now();
        let next = self.next_auto_check.unwrap_or(now);
        if next > now {
            ctx.request_repaint_after(next - now);
        } else if !cfg!(test) {
            self.begin_check(ctx, Some(now + STARTUP_WINDOW), check_github);
        }
    }

    fn manual_wait(&self) -> Duration {
        self.manual_check_after.map(|t| t.saturating_duration_since(Instant::now())).unwrap_or_default()
    }

    fn begin_check(&mut self, ctx: &egui::Context, automatic_until: Option<Instant>, load: impl FnOnce() -> CheckResult + Send + 'static) -> bool {
        let throttled=automatic_until.is_none() && !self.manual_wait().is_zero();
        if throttled || self.rx.is_some() {return false;}
        let (sender,inbox)=mpsc::channel();
        let repaint=ctx.clone();
        let worker=std::thread::Builder::new().name("capsule-update-check".into()).spawn(move|| {
            if sender.send(Event::Checked(load())).is_ok() {repaint.request_repaint();}
        });
        if worker.is_err() {
            self.message=crate::tr!("暂时无法启动更新检查，请稍后重试。","Could not start the update check. Try again shortly.").into();
            if automatic_until.is_some() {self.remember_check(RETRY_INTERVAL);}
            return false;
        }
        self.result=None;
        self.message.clear();
        self.dialog_open=false;
        self.focus_requested=false;
        self.automatic_check_until=automatic_until;
        self.rx=Some(inbox);
        true
    }

    fn next_worker_event(&mut self) -> Option<Event> {
        let inbox = self.rx.as_ref()?;
        match inbox.try_recv() {
            Ok(event) => Some(event),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.rx.take();
                self.cancel.take();
                if self.automatic_check_until.take().is_some() { self.remember_check(RETRY_INTERVAL); }
                self.message = crate::tr!("检查或下载已中断，请重试。", "The update was interrupted. Try again.").into();
                None
            }
        }
    }

    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        while let Some(event) = self.next_worker_event() {
            match event {
                Event::Checked(result) => {
                    let automatic_until = self.automatic_check_until.take();
                    let now = Instant::now();
                    self.server_retry_at = match &result {
                        Ok(Some(release)) => release.retry_at,
                        Err(error) => error.retry_at,
                        Ok(None) => None,
                    };
                    let seconds = self.server_retry_at.unwrap_or_default().saturating_sub(chrono::Utc::now().timestamp()).clamp(0, MAX_SERVER_WAIT);
                    let backoff = Duration::from_secs(seconds as u64);
                    self.manual_check_after = Some(now + MANUAL_INTERVAL.max(backoff));
                    let new_notice = matches!(&result, Ok(Some(release)) if self.notified_version.as_deref() != Some(release.version.as_str()));
                    self.dialog_open = matches!(&result, Ok(Some(_))) && automatic_until.is_none_or(|until| now < until && new_notice);
                    self.focus_requested = self.dialog_open;
                    if self.dialog_open { if let Ok(Some(release)) = &result { self.notified_version = Some(release.version.clone()); } }
                    let delay = if result.is_err() { RETRY_INTERVAL } else { CHECK_INTERVAL };
                    self.remember_check(delay.max(backoff));
                    self.result = Some(result); self.rx = None;
                }
                Event::Progress(value) => self.progress = value,
                Event::Failed(message) => {
                    if !self.cancel.as_ref().is_some_and(|token| token.load(Ordering::Relaxed)) {
                        self.feedback = Some(crate::app::feedback::Action::UpdateFailed);
                    }
                    self.message = message; self.rx = None; self.cancel = None; }
                Event::Ready(work) => {
                    if !self.cancel.as_ref().is_some_and(|token| token.load(Ordering::Relaxed)) {
                        self.feedback = Some(crate::app::feedback::Action::Restart);
                    }
                    self.start_installer(ctx, work);
                }
                Event::Installed => {
                    self.rx = None;
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                }
            }
        }
        if self.rx.is_some() && self.automatic_check_until.is_none() { ctx.request_repaint_after(Duration::from_millis(100)); }
    }

    fn start_installer(&mut self, ctx: &egui::Context, work: std::path::PathBuf) {
        self.rx = None;
        if self.cancel.take().is_some_and(|token| token.load(Ordering::Relaxed)) {
            self.message = crate::tr!("下载已取消", "Download canceled").into();
            let _ = std::fs::remove_dir_all(work);
            return;
        }
        let (sender, inbox) = mpsc::channel();
        let display = ctx.clone();
        let worker = std::thread::Builder::new().name("capsule-update-install".into()).spawn(move || {
            let outcome = launch_installer(&work).map_or_else(Event::Failed, |()| Event::Installed);
            if sender.send(outcome).is_ok() { display.request_repaint(); }
        });
        self.message = match worker {
            Ok(_) => {
                self.rx = Some(inbox);
                crate::tr!("正在准备重启…", "Preparing to restart…").into()
            }
            Err(_) => {
                self.feedback = Some(crate::app::feedback::Action::UpdateFailed);
                crate::tr!("暂时无法启动安装程序，请稍后重试。", "Could not start the installer. Try again shortly.").into()
            }
        };
    }

    pub(crate) fn ui(&mut self, ui: &mut egui::Ui) {
        let wait = self.manual_wait();
        if ui.add_enabled(self.rx.is_none() && wait.is_zero(), egui::Button::new(crate::tr!("检查更新", "Check for updates"))).clicked() {
            self.begin_check(ui.ctx(), None, check_github);
        }
        match &self.result {
            Some(Ok(Some(release))) => {
                if ui.button(crate::tr!("发现新版本 {} · 查看更新", "Version {} available · View update"; release.version)).clicked() {
                    self.dialog_open = true; self.focus_requested = true;
                }
            }
            Some(Ok(None)) => { ui.label(crate::tr!("当前已是最新版本", "You have the latest version")); }
            Some(Err(error)) => { ui.label(&error.message); }
            None if self.rx.is_some() => { ui.label(crate::tr!("正在检查…", "Checking…")); }
            _ => {}
        }
        if self.rx.is_none() && !wait.is_zero() {
            if let Some(time) = self.server_retry_at.and_then(|seconds| chrono::DateTime::from_timestamp(seconds, 0)) {
                let time = time.with_timezone(&chrono::Local).format("%m-%d %H:%M");
                ui.weak(crate::tr!("GitHub 建议 {time} 后再检查。", "GitHub asks to retry after {time}.";));
                ui.ctx().request_repaint_after(wait);
            } else {
                let seconds = wait.as_secs_f64().ceil() as u64;
                ui.weak(crate::tr!("显示上次结果，本机 {seconds} 秒后可重新检查。", "Showing the last result. Check again in {seconds} sec.";));
                ui.ctx().request_repaint_after(Duration::from_secs(1).min(wait));
            }
        }
        ui.add_space(5.0);
    }

    fn dismiss(&mut self) {
        if let Some(cancel) = &self.cancel { cancel.store(true, Ordering::Relaxed); }
        self.dialog_open = false;
    }


}

/// 只统计Jino的小岛自己的文件（KB）。共享安装文件夹里的其他软件不算在内。
/// 诊断脚本已内嵌在程序里（`--collect-diagnostics`），安装目录不再附带单独的诊断文件。
fn own_files_kb(dir: &std::path::Path) -> u32 {
    let bytes: u64 = include_str!("../installer/payload.txt").lines().chain(std::iter::once("卸载Jino的小岛.exe"))
        .filter_map(|name| std::fs::metadata(dir.join(name)).ok()).filter(|meta| meta.is_file()).map(|meta| meta.len()).sum();
    bytes.div_ceil(1024).min(u64::from(u32::MAX)) as u32
}

/// 启动时为安装版登记真实大小：旧版安装器没有写 `EstimatedSize`，
/// 软件管家会统计整个安装文件夹；装进共享文件夹时会显示几十 GB。只在登记的安装位置就是本程序所在目录时写入。
#[cfg(windows)]
pub fn record_install_size() {
    use std::os::windows::ffi::OsStringExt;
    use windows::{core::w, Win32::System::Registry::*};
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\JinoIsland");
    let location = w!("InstallLocation");
    let Ok(executable) = std::env::current_exe() else { return };
    let Some(parent) = executable.parent() else { return };
    let Ok(actual) = parent.canonicalize() else { return };
    let mut size = 0;
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, key, location, RRF_RT_REG_SZ, None, None, Some(&mut size)).is_err()
            || !(2..=65536).contains(&size) || size % 2 != 0 { return; }
        let mut utf16 = vec![0u16; size as usize / 2];
        if RegGetValueW(HKEY_CURRENT_USER, key, location, RRF_RT_REG_SZ, None,
            Some(utf16.as_mut_ptr().cast()), Some(&mut size)).is_err() { return; }
        let Some(end) = utf16.iter().position(|&c| c == 0) else { return };
        let registered = PathBuf::from(std::ffi::OsString::from_wide(&utf16[..end]));
        if registered.canonicalize().as_ref().ok() != Some(&actual) { return; }
        let kb = own_files_kb(&actual);
        if kb > 0 {
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, key, w!("EstimatedSize"), REG_DWORD.0,
                Some((&kb as *const u32).cast()), std::mem::size_of_val(&kb) as u32);
        }
    }
}

#[cfg(windows)]
fn clip_update_window(rect: egui::Rect, scale: f32) {
    use std::cell::Cell;
    use windows::Win32::{Foundation::{BOOL, HWND, LPARAM, RECT}, Graphics::Gdi::*,
        System::Threading::GetCurrentThreadId, UI::WindowsAndMessaging::*};
    thread_local! { static APPLIED: Cell<Option<(HWND,[i32;5])>> = const { Cell::new(None) }; }
    unsafe fn update_title(hwnd: HWND) -> bool {
        let mut text = [0u16; 64];
        let length = GetWindowTextW(hwnd,&mut text).max(0) as usize;
        ["Jino的小岛更新","Jino Island Update"].iter().any(|s| s.encode_utf16().eq(text[..length].iter().copied()))
    }
    unsafe extern "system" fn find(hwnd: HWND, data: LPARAM) -> BOOL {
        if update_title(hwnd) {
            *(data.0 as *mut Option<HWND>)=Some(hwnd);
            BOOL(0)
        } else {BOOL(1)}
    }
    let shape=update_window_bounds(rect,scale);
    let previous=APPLIED.get();
    let mut window=previous.map(|(h,_)|h).filter(|&h| unsafe {
        GetWindowThreadProcessId(h,None)==GetCurrentThreadId() && update_title(h)
    });
    unsafe {
        if window.is_none() {
            let _=EnumThreadWindows(GetCurrentThreadId(),Some(find),LPARAM(std::ptr::from_mut(&mut window) as isize));
        }
        let Some(hwnd)=window else { APPLIED.set(None); return };
        if previous==Some((hwnd,shape)) {
            let kind=GetWindowRgnBox(hwnd,&mut RECT::default());
            if kind==COMPLEXREGION || kind==SIMPLEREGION { return; }
        }
        let region=update_window_region(rect,scale);
        if region.0.is_null() {return;}
        if SetWindowRgn(hwnd,region,true)==0 {
            let _=DeleteObject(region);
            APPLIED.set(None);
        } else {
            APPLIED.set(Some((hwnd,shape)));
        }
    }
}

#[cfg(windows)]
fn update_window_bounds(rect:egui::Rect,scale:f32) -> [i32;5] {
    let px=|v:f32| (v*scale).round() as i32;
    [px(rect.left()),px(rect.top()),px(rect.right()).saturating_add(1),
        px(rect.bottom()).saturating_add(1),px(44.)]
}

#[cfg(windows)]
unsafe fn update_window_region(rect:egui::Rect,scale:f32) -> windows::Win32::Graphics::Gdi::HRGN {
    let [left,top,right,bottom,diameter]=update_window_bounds(rect,scale);
    windows::Win32::Graphics::Gdi::CreateRoundRectRgn(left,top,right,bottom,diameter,diameter)
}

fn update_agent_builder(proxy: Option<&str>, timeout: Duration) -> Result<ureq::AgentBuilder, String> {
    let builder = ureq::AgentBuilder::new()
        .try_proxy_from_env(false)
        .timeout_connect(Duration::from_secs(20))
        .timeout_write(timeout)
        .timeout_read(timeout);
    match proxy.map(str::trim).filter(|s| !s.is_empty()) {
        Some(address) => ureq::Proxy::new(address).map(|endpoint| builder.proxy(endpoint))
            .map_err(|_| crate::tr!("代理地址无效，请检查代理设置后重试", "Invalid proxy address. Check your proxy settings and try again.").to_owned()),
        None => Ok(builder),
    }
}

pub(crate) fn http_agent_builder() -> Result<ureq::AgentBuilder, String> {
    let environment = ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy", "HTTP_PROXY", "http_proxy"]
        .into_iter().filter_map(|key| std::env::var(key).ok()).find(|raw| !raw.trim().is_empty());
    let endpoint = environment.or_else(crate::quota::system_proxy);
    update_agent_builder(endpoint.as_deref(), Duration::from_secs(15))
}

fn metadata(response: ureq::Response) -> Result<serde_json::Value, String> {
    let invalid = || crate::tr!("更新信息格式异常，请稍后重试", "Invalid update data. Try again later.").to_owned();
    let mut bytes = Vec::new();
    response.into_reader().take((MAX_METADATA + 1) as u64).read_to_end(&mut bytes).map_err(|_| invalid())?;
    if bytes.len() > MAX_METADATA { return Err(invalid()); }
    serde_json::from_slice(&bytes).map_err(|_| invalid())
}

fn valid_package_fields(size: u64, hash: &str) -> bool {
    size > 0 && size <= 200 * 1024 * 1024 && valid_sha256(hash)
}

fn valid_sha256(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit())
}

fn package_name(tag: &str) -> String {
    format!("Jino-Island-v{}-windows-x64.zip", tag.trim_start_matches('v'))
}

fn https_host(url: &url::Url, host: &str) -> bool {
    url.scheme() == "https" && url.host_str() == Some(host) && url.port().is_none()
        && url.username().is_empty() && url.password().is_none() && url.fragment().is_none()
}

fn release_info(value: &serde_json::Value, current: &str) -> Result<Option<Release>, String> {
    fn verified_asset(asset: &serde_json::Value, expected: &str) -> Option<Package> {
        let url = asset.get("browser_download_url")?.as_str()?;
        let size = asset.get("size")?.as_u64()?;
        let hash = asset.get("digest")?.as_str()?.strip_prefix("sha256:")?;
        if url != expected || !valid_package_fields(size, hash) { return None; }
        Some(Package { url: url.to_owned(), size, hash: hash.to_ascii_lowercase() })
    }
    let Some(version) = parse_release(value, current)? else { return Ok(None) };
    let filename = package_name(&version);
    let expected = format!("{REPOSITORY}/releases/download/{version}/{filename}");
    let package = value.get("assets").and_then(|a| a.as_array()).into_iter().flatten()
        .filter(|asset| asset.get("name").and_then(|n| n.as_str()) == Some(&filename))
        .find_map(|asset| verified_asset(asset, &expected));
    let page = format!("{REPOSITORY}/releases/tag/{version}");
    let notes = value.get("body").and_then(|n| n.as_str()).unwrap_or_default().into();
    Ok(Some(Release { version, notes, package, page, retry_at: None }))
}

fn download(release: &Release, tx: &mpsc::Sender<Event>, cancel: &AtomicBool) -> Result<PathBuf, String> {
    let package = release.package.as_ref().ok_or(crate::tr!("请通过浏览器下载此版本", "Download this version in your browser"))?;
    let root = crate::model::local_user_data().join("JinoIsland/Updates");
    let work = root.join(format!("update-{}-{}", std::process::id(), chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()));
    std::fs::create_dir_all(&root).and_then(|_| std::fs::create_dir(&work))
        .map_err(|_| crate::tr!("无法创建更新缓存", "Could not create the update cache"))?;
    let result = (|| {
        let agent = http_agent_builder()?.https_only(true).redirects(0).build();
        let response = github::asset_response(&|method, url| github::request(&agent, method, url), "GET", &package.url)
            .map_err(|error| error.message)?;
        let mut output = std::fs::File::create(work.join("update.zip")).map_err(|_| crate::tr!("无法保存更新包，请检查磁盘空间", "Could not save the update. Check available disk space."))?;
        transfer(&mut response.into_reader(), &mut output, package, cancel, |value| { let _ = tx.send(Event::Progress(value)); })?;
        output.sync_all().map_err(|_| crate::tr!("无法保存更新包", "Could not save the update"))?;
        drop(output);
        std::fs::write(work.join("apply.ps1"), concat!("\u{feff}", include_str!("../installer/update.ps1")).replace("@DABAI_PAYLOAD@", include_str!("../installer/payload.txt").trim())).map_err(|_| crate::tr!("无法准备更新程序", "Could not prepare the updater"))?;
        std::fs::write(work.join("version.txt"), release.version.trim_start_matches('v')).map_err(|_| crate::tr!("无法保存更新信息", "Could not save update information"))?;
        std::fs::write(work.join("hash.txt"), &package.hash).map_err(|_| crate::tr!("无法保存校验信息", "Could not save the update checksum"))?;
        if cancel.load(Ordering::Relaxed) { return Err(crate::tr!("下载已取消", "Download canceled").into()); }
        Ok(work.clone())
    })();
    if result.is_err() { let _ = std::fs::remove_dir_all(&work); }
    result
}

pub(crate) fn transfer(input: &mut impl Read, output: &mut impl Write, package: &Package, cancel: &AtomicBool, mut progress: impl FnMut(f32)) -> Result<(), String> {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buffer = [0u8; 65536]; let mut total = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) { return Err(crate::tr!("下载已取消", "Download canceled").into()); }
        let length = input.read(&mut buffer).map_err(|_| crate::tr!("下载中断或超时，请重试", "The download was interrupted or timed out. Try again."))?;
        if length == 0 { break; }
        total += length as u64;
        if total > package.size { return Err(crate::tr!("更新包大小不符，请重新下载", "Unexpected download size. Download again.").into()); }
        output.write_all(&buffer[..length]).map_err(|_| crate::tr!("无法保存更新包，请检查磁盘空间", "Could not save the update. Check available disk space."))?;
        hash.update(&buffer[..length]); progress(total as f32 / package.size as f32);
    }
    let digest: String = hash.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if total != package.size || digest != package.hash { return Err(crate::tr!("更新包不完整或校验失败，请重新下载", "The update is incomplete or failed verification. Download again.").into()); }
    Ok(())
}

#[cfg(windows)]
fn launch_installer(work: &std::path::Path) -> Result<(), String> {
    let target = std::env::current_exe().map_err(|_| crate::tr!("无法找到当前程序", "Could not locate the current app"))?;
    let shell = std::env::var_os("SystemRoot").map(PathBuf::from).ok_or(crate::tr!("无法找到 Windows 目录", "Could not locate the Windows folder"))?
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut command = std::process::Command::new(shell);
    crate::model::inherit_profile(&mut command);
    let mut child = crate::child_process::spawn(command
        .env("LOCALAPPDATA", crate::model::local_user_data())
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(work.join("apply.ps1")).arg("-WorkPath").arg(work).arg("-TargetExe").arg(target)
        .arg("-ParentProcessId").arg(std::process::id().to_string()))
        .map_err(|_| crate::tr!("无法启动更新程序，请通过浏览器下载安装", "Could not start the updater. Download and install the update in your browser."))?;
    // 脚本完成二次校验和解压后，才允许主程序退出。
    let ready = work.join("ready");
    let started=Instant::now();
    let mut interval=Duration::from_millis(25);
    let failure=loop {
        // A dead child cannot acknowledge the executable hand-off, even if it left a marker.
        let alive=child.try_wait().map_err(|error|crate::tr!("无法读取更新程序状态（{error}）","Could not read updater status ({error}).";));
        if let Err(reason)=alive {break reason;}
        if let Ok(Some(status))=alive {
            break crate::tr!("更新程序在准备安装时退出（退出码 {}），请通过浏览器下载后安装。","The updater exited during setup (code {}). Download and install the update in your browser.";status.code().unwrap_or(-1));
        }
        if ready.is_file(){return Ok(());}
        let left=INSTALL_PREPARE_TIMEOUT.saturating_sub(started.elapsed());
        if left.is_zero(){break crate::tr!("安装准备超时，请稍后重试或通过浏览器下载后安装。","Installation preparation timed out. Try again or download the update in your browser.").into();}
        std::thread::sleep(interval.min(left));
        interval=(interval*2).min(Duration::from_millis(250));
    };
    if matches!(child.try_wait(),Ok(None)) && child.kill().is_ok(){let _=child.wait();}
    let mut detail=String::new();
    if let Ok(file)=std::fs::File::open(work.join("error.txt")){
        let _=file.take(16_384).read_to_string(&mut detail);
    }
    Err(if detail.trim().is_empty(){failure}else{detail})
}
#[cfg(not(windows))]
fn launch_installer(_: &std::path::Path) -> Result<(), String> { Err(crate::tr!("仅支持 Windows 应用内更新", "In-app updates are available on Windows").into()) }

fn version(value: &str) -> Option<[u64; 3]> {
    let tag=value.strip_prefix('v').unwrap_or(value);
    let component=|s:&str| s.bytes().all(|b|b.is_ascii_digit()).then(||s.parse::<u64>().ok()).flatten();
    let (major,rest)=tag.split_once('.')?;
    let (minor,patch)=rest.split_once('.')?;
    Some([component(major)?,component(minor)?,component(patch)?])
}

fn parse_release(value: &serde_json::Value, current: &str) -> Result<Option<String>, String> {
    let evaluate=||{
        let entry=value.as_object()?;
        for field in ["draft","prerelease"] {if entry.get(field)?.as_bool()? {return None;}}
        let tag=entry.get("tag_name")?.as_str()?;
        Some((version(tag)?>version(current)?).then(||tag.to_owned()))
    };
    evaluate().ok_or_else(||crate::tr!("更新信息格式异常，请稍后重试","Invalid update data. Try again later.").to_owned())
}

#[cfg(test)]
mod install_size_tests {
    #[test]
    fn install_size_counts_only_dabai_files() {
        let dir = std::env::temp_dir().join(format!("daozai-size-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Other App")).unwrap();
        std::fs::write(dir.join("Jino的小岛.exe"), vec![0u8; 3000]).unwrap();
        std::fs::write(dir.join("LICENSE"), vec![0u8; 100]).unwrap();
        std::fs::write(dir.join("Other App").join("big.bin"), vec![0u8; 5 * 1024 * 1024]).unwrap();
        std::fs::write(dir.join("other.exe"), vec![0u8; 2 * 1024 * 1024]).unwrap();
        assert_eq!(super::own_files_kb(&dir), 4, "共享文件夹里其他软件的文件不计入");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn update_schedule_respects_existing_profile_and_off_switch() {
        let path = std::env::temp_dir().join(format!("dabai-update-cooldown-{}.json", std::process::id()));
        let next = chrono::Utc::now().timestamp() + 600;
        std::fs::write(&path, serde_json::to_vec(&(next, Some("v3.0.0"))).unwrap()).unwrap();
        let mut state = State::load(path.clone());
        assert!(state.next_auto_check.unwrap().saturating_duration_since(Instant::now()) > Duration::from_secs(590));
        state.poll_with_auto(&egui::Context::default(), false);
        assert!(state.rx.is_none());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn automatic_check_records_cooldown_for_future_launches() {
        let path = std::env::temp_dir().join(format!("daozai-update-retry-{}.json", std::process::id()));
        for (result, delay) in [(Ok(None), 3 * 3600), (Err("网络失败".into()), 3600)] {
            let mut state = State::default();
            state.history_path = Some(path.clone());
            state.automatic_check_until = Some(Instant::now() + STARTUP_WINDOW);
            let (tx, rx) = mpsc::channel(); state.rx = Some(rx);
            tx.send(Event::Checked(result)).unwrap();
            let before = chrono::Utc::now().timestamp();
            state.poll(&egui::Context::default());
            let (next, _): (i64, Option<String>) = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert!((before + delay..=chrono::Utc::now().timestamp() + delay).contains(&next));
            assert!(!state.dialog_open); assert!(!state.focus_requested);
            assert!(state.automatic_check_until.is_none()); assert!(state.rx.is_none());
            assert!(state.next_auto_check.unwrap() > Instant::now());
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn late_startup_result_stays_available_without_opening_the_dialog() {
        let path = std::env::temp_dir().join(format!("daozai-update-late-{}.json", std::process::id()));
        let mut state = State::default();
        state.history_path = Some(path.clone());
        state.automatic_check_until = Some(Instant::now());
        let (tx, rx) = mpsc::channel(); state.rx = Some(rx);
        tx.send(Event::Checked(Ok(Some(Release {
            version: "v0.6.67".into(), notes: String::new(), page: RELEASES.into(), package: None, retry_at: None,
        })))).unwrap();
        state.poll(&egui::Context::default());
        assert!(!state.dialog_open);
        assert!(!state.focus_requested);
        assert!(matches!(&state.result, Some(Ok(Some(release))) if release.version == "v0.6.67"));
        let (next, notified_version): (i64, Option<String>) = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(next > chrono::Utc::now().timestamp());
        assert!(notified_version.is_none());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn automatic_notice_is_once_per_version_and_manual_check_can_reopen_it() {
        let path=std::env::temp_dir().join(format!("daozai-update-check-{}.json",std::process::id()));
        let _=std::fs::remove_file(&path);
        for (automatic, version, expected) in [(true, "v0.6.65", true), (true, "v0.6.65", false),
            (true, "v0.6.66", true), (false, "v0.6.66", true)] {
            let mut state=State::load(path.clone());
            if path.exists() { assert!(state.next_auto_check.unwrap() > Instant::now()); }
            state.automatic_check_until = automatic.then(|| Instant::now() + STARTUP_WINDOW);
            let (tx, rx) = mpsc::channel(); state.rx = Some(rx);
            tx.send(Event::Checked(Ok(Some(Release { version: version.into(), notes: String::new(), page: RELEASES.into(),
                package: Some(Package { url: String::new(), size: 1, hash: String::new() }), retry_at: None })))).unwrap();
            state.poll(&egui::Context::default());
            assert_eq!(state.dialog_open, expected); assert_eq!(state.focus_requested, expected);
            assert!(state.rx.is_none()); assert!(state.cancel.is_none()); assert_eq!(state.progress, 0.0);
            assert!(matches!(&state.result, Some(Ok(Some(release))) if release.version == version));
            state.dismiss();
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn recent_check_keeps_its_result_on_manual_retry() {
        let ctx = egui::Context::default();
        for result in [Ok(None), Err("更新服务拒绝访问".into())] {
            let mut state = State::default();
            let (tx, rx) = mpsc::channel();
            state.rx = Some(rx);
            tx.send(Event::Checked(result)).unwrap();
            state.poll(&ctx);
            assert!(!state.begin_check(&ctx, None, || Ok(None)));
            assert!(state.result.is_some() && state.rx.is_none());
            let page = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| state.ui(ui));
            });
            assert!(page.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(t) if t.galley.text().contains("秒后可重新检查"))));
            state.manual_check_after = Some(Instant::now());
            assert!(state.begin_check(&ctx, None, || Ok(None)));
        }
    }

    #[test]
    fn server_requested_wait_blocks_manual_and_automatic_checks_after_restart() {
        let ctx = egui::Context::default();
        let path = std::env::temp_dir().join(format!("dabai-gh-rate-limit-{}.json", std::process::id()));
        let now = chrono::Utc::now().timestamp();
        let retry_at = now + 5 * 3600;
        let mut state = State::default();
        state.history_path = Some(path.clone());
        let (tx, rx) = mpsc::channel();
        state.rx = Some(rx);
        tx.send(Event::Checked(Err(CheckFailure { message: "GitHub 暂时限制了更新请求".into(), retry_at: Some(retry_at) }))).unwrap();
        state.poll(&ctx);
        for mut state in [state, State::load(path.clone())] {
            assert!(state.manual_wait() > Duration::from_secs(5 * 3600 - 3));
            assert!(state.next_auto_check.unwrap().saturating_duration_since(Instant::now()) > Duration::from_secs(5 * 3600 - 3));
            assert!(!state.begin_check(&ctx, None, || panic!("early manual retry")));
            state.poll_with_auto(&ctx, true);
            assert!(state.rx.is_none());
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn update_service_distinguishes_rate_limits_from_access_denied() {
        for (code, headers, body, limited) in [
            (429, "", "", true),
            (403, "X-RateLimit-Remaining: 0\r\n", "", true),
            (403, "Retry-After: 60\r\n", "", true),
            (403, "", r#"{"message":"You have exceeded a secondary rate limit."}"#, true),
            (403, "X-RateLimit-Remaining: 59\r\n", r#"{"message":"Forbidden"}"#, false),
        ] {
            let response = format!("HTTP/1.1 {code} Error\r\n{headers}\r\n{body}").parse().unwrap();
            let error = github::http_error(ureq::Error::Status(code, response));
            assert_eq!(error.retry_at.is_some(), limited, "{}", error.message);
            assert!(error.message.contains(if limited { "暂时限制" } else { "拒绝访问" }));
        }
    }

    #[test]
    fn background_checks_do_not_overlap_active_work() {
        let mut state = State::default();
        let ctx = egui::Context::default();
        assert!(state.begin_check(&ctx, Some(Instant::now() + STARTUP_WINDOW), || Ok(None)));
        assert!(!state.begin_check(&ctx, None, || panic!("已有任务时不应发起检查")));
        assert!(matches!(state.rx.as_ref().unwrap().recv_timeout(Duration::from_secs(3)), Ok(Event::Checked(Ok(None)))));
    }

    #[test]
    fn update_requests_use_configured_proxy() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let proxy = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let start = std::time::Instant::now();
            loop {
                if let Ok((mut stream, _)) = listener.accept() {
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
                    let mut request = [0; 4096];
                    let n = stream.read(&mut request).unwrap();
                    assert!(String::from_utf8_lossy(&request[..n]).starts_with("GET http://127.0.0.1:1/update.zip"));
                    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
                    return;
                }
                if start.elapsed() > Duration::from_secs(3) { return; }
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        let result = update_agent_builder(Some(&proxy), Duration::from_millis(200)).unwrap().build()
            .get("http://127.0.0.1:1/update.zip").call();
        worker.join().unwrap();
        assert_eq!(result.unwrap().into_string().unwrap(), "ok");
    }

    #[test]
    fn stalled_update_response_times_out() {
        for (scheme, body) in [("http", false), ("https", false), ("http", true)] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("{scheme}://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            if body {
                stream.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
                stream.read(&mut [0; 4096]).unwrap();
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n").unwrap();
            }
            std::thread::sleep(Duration::from_millis(1200));
        });
        let start = std::time::Instant::now();
        let result = update_agent_builder(None, Duration::from_millis(100)).unwrap().build().get(&url).call();
        if body { assert!(result.unwrap().into_string().is_err()); }
        else { assert!(result.is_err()); }
        let elapsed = start.elapsed();
        worker.join().unwrap();
        assert!(elapsed < Duration::from_secs(1), "等待响应超时未生效：{elapsed:?}");
        }
    }
    fn release(tag: &str) -> serde_json::Value {
        serde_json::json!({"tag_name":tag,"draft":false,"prerelease":false})
    }
    #[test]
    fn compares_versions_numerically_and_never_downgrades() {
        for tag in ["v0.6.40", "0.10.0", "v1.0.0"] {
            assert_eq!(parse_release(&release(tag), "0.6.39"), Ok(Some(tag.into())));
        }
        for tag in ["v0.6.39", "v0.6.9", "v0.5.99"] {
            assert_eq!(parse_release(&release(tag), "0.6.39"), Ok(None));
        }
    }
    #[test]
    fn rejects_invalid_and_unpublished_releases() {
        for tag in ["", "latest", "v1.0", "v1.0.0.1", "v1.0.0-beta", "v+1.0.0"] {
            assert!(parse_release(&release(tag), "0.6.39").is_err());
        }
        for field in ["draft", "prerelease"] {
            let mut value = release("v1.0.0"); value[field] = true.into();
            assert!(parse_release(&value, "0.6.39").is_err());
        }
        assert!(parse_release(&serde_json::json!({}), "0.6.39").is_err());
    }
    #[test]
    fn only_matching_verified_windows_package_can_install() {
        let mut value = release("v0.6.40");
        value["body"] = "更新说明".into();
        value["assets"] = serde_json::json!([{"name":"Jino-Island-v0.6.40-windows-x64.zip",
            "browser_download_url":format!("{REPOSITORY}/releases/download/v0.6.40/Jino-Island-v0.6.40-windows-x64.zip"),
            "size":123,"digest":format!("sha256:{}", "a".repeat(64))}]);
        let parsed = release_info(&value, "0.6.39").unwrap().unwrap();
        assert!(parsed.package.is_some()); assert_eq!(parsed.notes, "更新说明");
        for (field, bad) in [("name", serde_json::json!("source.zip")), ("browser_download_url", serde_json::json!("https://example.com/download.zip")),
            ("digest", serde_json::Value::Null), ("digest", serde_json::json!("sha256:bad")), ("size", serde_json::json!(0))] {
            let mut invalid = value.clone(); invalid["assets"][0][field] = bad;
            assert!(release_info(&invalid, "0.6.39").unwrap().unwrap().package.is_none());
        }
    }
    #[test]
    fn download_rejects_truncation_corruption_excess_and_cancellation() {
        let data = b"verified update";
        let package = Package { url: String::new(), size: data.len() as u64,
            hash: ring::digest::digest(&ring::digest::SHA256, data).as_ref().iter().map(|b|format!("{b:02x}")).collect() };
        let cancel = AtomicBool::new(false); let mut output = Vec::new(); let mut progress = 0.0;
        transfer(&mut &data[..], &mut output, &package, &cancel, |value| progress = value).unwrap();
        assert_eq!(output, data); assert_eq!(progress, 1.0);
        for bad in [&data[..3], &b"corrupted data!"[..], &b"verified update excess"[..]] {
            assert!(transfer(&mut &bad[..], &mut Vec::new(), &package, &cancel, |_|{}).is_err());
        }
        cancel.store(true, Ordering::Relaxed);
        assert!(transfer(&mut &data[..], &mut Vec::new(), &package, &cancel, |_|{}).unwrap_err().contains("取消"));
    }
    #[test]
    #[ignore = "需要连接 GitHub"]
    fn live_update_check() { assert!(check_github().is_ok()); }

    #[cfg(windows)]
    #[test]
    fn installer_accepts_ready_after_five_seconds() {
        let work = std::env::temp_dir().join(format!("daozai-update-slow-{}", std::process::id()));
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join("apply.ps1"), r#"
param($WorkPath, $TargetExe, $ParentProcessId)
Start-Sleep -Seconds 6
[IO.File]::WriteAllText((Join-Path $WorkPath 'ready'), 'ok')
$null = (Get-Process -Id $ParentProcessId).WaitForExit(2000)
"#).unwrap();
        let result = launch_installer(&work);
        std::fs::remove_dir_all(work).unwrap();
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn background_result_and_disconnect_clear_in_flight_state() {
        let ctx = egui::Context::default();
        for disconnected in [false, true] {
            let (tx, rx) = mpsc::channel();
            if !disconnected { tx.send(Event::Checked(Ok(None))).unwrap(); }
            drop(tx);
            let mut state = State::default(); state.rx = Some(rx);
            state.automatic_check_until = Some(Instant::now() + STARTUP_WINDOW);
            let _ = ctx.run(Default::default(), |ctx| {
                state.poll(ctx);
                egui::CentralPanel::default().show(ctx, |ui| state.ui(ui));
            });
            assert!(state.rx.is_none());
            assert!(state.automatic_check_until.is_none());
            assert_eq!(!state.message.is_empty(), disconnected);
        }
    }

    #[test]
    fn cancellation_before_install_handoff_keeps_the_app_open() {
        let mut state = State::default();
        let (tx, rx) = mpsc::channel(); state.rx = Some(rx);
        state.cancel = Some(Arc::new(AtomicBool::new(true)));
        let work = std::env::temp_dir().join(format!("daozai-cancel-test-{}", std::process::id()));
        std::fs::create_dir_all(&work).unwrap();
        tx.send(Event::Ready(work.clone())).unwrap();
        state.poll(&egui::Context::default());
        assert_eq!(state.message, "下载已取消");
        assert!(state.rx.is_none()); assert!(!work.exists());
    }

    #[test]
    fn only_a_new_release_opens_the_update_dialog() {
        for result in [Ok(None), Err("网络失败".into()), Ok(Some(Release {
            version: "v0.6.40".into(), notes: String::new(), page: RELEASES.into(), package: None, retry_at: None,
        }))] {
            let expected = matches!(&result, Ok(Some(_)));
            let mut state = State::default();
            let (tx, rx) = mpsc::channel(); state.rx = Some(rx);
            tx.send(Event::Checked(result)).unwrap();
            state.poll(&egui::Context::default());
            assert_eq!(state.dialog_open, expected);
            assert_eq!(state.focus_requested, expected);
        }
    }

    #[test]
    fn dismissing_update_dialog_cancels_download_and_keeps_release_available() {
        let mut state = State::default(); state.dialog_open = true;
        state.result = Some(Ok(Some(Release { version: "v0.6.40".into(), notes: String::new(), page: RELEASES.into(), package: None, retry_at: None })));
        let cancel = Arc::new(AtomicBool::new(false)); state.cancel = Some(cancel.clone());
        state.dismiss();
        assert!(!state.dialog_open); assert!(cancel.load(Ordering::Relaxed));
        assert!(matches!(state.result, Some(Ok(Some(_)))));
    }


}

#[cfg(all(test, windows))]
#[test]
fn update_window_region_excludes_black_corners() {
    use windows::Win32::Graphics::Gdi::*;
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let rect = egui::Rect::from_min_max(egui::pos2(8.0,8.0), egui::pos2(512.0,408.0));
        unsafe {
            let region = update_window_region(rect, scale);
            for (x,y) in [(9.0,9.0),(511.0,9.0),(9.0,407.0),(511.0,407.0),(1.0,208.0)] {
                assert!(!PtInRegion(region,(x*scale) as i32,(y*scale) as i32).as_bool());
            }
            for (x,y) in [(260.0,208.0),(260.0,9.0),(9.0,208.0)] {
                assert!(PtInRegion(region,(x*scale) as i32,(y*scale) as i32).as_bool());
            }
            let _ = DeleteObject(region);
        }
    }
}

#[test]
fn feedback_update_only_after_the_offered_build_is_running() {
    let path = std::env::temp_dir().join(format!("jino-update-feedback-{}.json",std::process::id()));
    let schedule = CheckSchedule(123456, Some(format!("v{}", env!("CARGO_PKG_VERSION"))), Some(654321));
    std::fs::write(&path, serde_json::to_vec(&schedule).unwrap()).unwrap();
    assert_eq!(State::load(path.clone()).feedback, Some(crate::app::feedback::Action::Updated));
    assert_eq!(State::load(path.clone()).feedback, None);
    let stored:CheckSchedule=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!((stored.0,stored.1,stored.2),(123456,None,Some(654321)));
    std::fs::remove_file(path).unwrap();
}
