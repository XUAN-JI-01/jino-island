//! 本机启动记录、图形设备诊断与限次恢复。
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, Ordering}, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const PRODUCT: &str = "Jino的小岛";
const VERSION: &str = env!("CARGO_PKG_VERSION");
static STARTED: OnceLock<Instant> = OnceLock::new();
static RESTARTING: AtomicBool = AtomicBool::new(false);

fn diagnostics_dir() -> PathBuf { daozai::model::config_dir().join("diagnostics") }
fn now_seconds() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }
fn uptime() -> Duration { STARTED.get().map(Instant::elapsed).unwrap_or_default() }

fn write_report(directory: &Path, title: &str, details: &str) -> io::Result<PathBuf> {
    let path = directory.join("last-error.log");
    let system = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let report = format!("{PRODUCT} {VERSION}\n系统：{system} / {arch}\n时间（Unix 秒）：{}\n{title}\n{details}\n", now_seconds());
    fs::create_dir_all(directory)?;
    daozai::model::atomic_write(&path, report.as_bytes())?;
    Ok(path)
}

fn message(directory: &Path, title: &str, details: &str) -> String {
    match write_report(directory, title, details) {
        Ok(file) => format!("{title}\n\n错误详情已保存在本机：\n{}", file.display()),
        Err(cause) => format!("{title}\n\n{details}\n\n日志无法保存：{cause}"),
    }
}

pub fn report(title: &str, details: &str) {
    let body = message(&diagnostics_dir(), title, details);
    #[cfg(windows)]
    {
        use windows::{core::{w, HSTRING}, Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK}};
        unsafe { MessageBoxW(None, &HSTRING::from(body), w!("Jino的小岛"), MB_ICONERROR | MB_OK); }
    }
    #[cfg(not(windows))]
    eprintln!("{body}");
}

fn save_stage(name: &str, text: String) {
    let root = diagnostics_dir();
    if fs::create_dir_all(&root).is_ok() { let _ = fs::write(root.join(name), text); }
}

pub fn startup(stage: &str) {
    save_stage("last-startup.log", format!("{PRODUCT} {VERSION}\n进程：{}\n启动阶段：{stage}\n", std::process::id()));
}

pub fn graphics(context: &eframe::CreationContext<'_>) {
    use eframe::glow::{self, HasContext};
    let summary = match (&context.gl, &context.wgpu_render_state) {
        (Some(gl), _) => unsafe {
            [(glow::VENDOR, "厂商"), (glow::RENDERER, "渲染器"), (glow::VERSION, "OpenGL")]
                .map(|(field, name)| format!("{name}：{}", gl.get_parameter_string(field))).join("\n")
        },
        (_, Some(gpu)) => {
            let adapter = gpu.adapter.get_info();
            format!("渲染器：{}\n图形后端：{:?}\n设备类型：{:?}", adapter.name, adapter.backend, adapter.device_type)
        }
        _ => return,
    };
    save_stage("last-graphics.log", summary);
}

fn restart_allowed(history: &str, now: u64, age: Duration) -> bool {
    if age.as_secs() < 30 { return false; }
    let current_hour = history.lines().filter_map(|entry| entry.split_ascii_whitespace().next()?.parse::<u64>().ok())
        .filter(|stamp| now.saturating_sub(*stamp) < 3600);
    current_hour.take(3).count() < 3
}

pub fn spawn_replacement_with_args(args: &[&str]) -> bool {
    let Ok(binary) = std::env::current_exe() else { return false };
    let mut child = std::process::Command::new(&binary);
    if let Some(root) = binary.parent() { child.current_dir(root); }
    daozai::model::inherit_profile(&mut child);
    child.arg("--restart-after").arg(std::process::id().to_string()).args(args).spawn().is_ok()
}

pub fn spawn_replacement() -> bool { spawn_replacement_with_args(&[]) }

fn record_restart(directory: &Path, reason: &str, recovery: bool) -> bool {
    use std::io::Read;
    let timestamp = now_seconds();
    let age = uptime();
    let log = directory.join("auto-restart.log");
    let mut history = String::new();
    match fs::File::open(&log) {
        Ok(file) => {
            // Records we write are bounded to 20 short lines. Also accept the old rotating log.
            if file.take(262_144).read_to_string(&mut history).is_err() { return false; }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return false,
    }
    if recovery && !restart_allowed(&history, timestamp, age) { return false; }
    let detail: String = reason.chars().filter(|c| !c.is_control()).take(160).collect();
    let mut entries: Vec<_> = history.lines().rev().take(19).collect();
    entries.reverse();
    let entry = format!("{timestamp} 运行 {} 秒后请求重启：{detail}", age.as_secs());
    entries.push(&entry);
    let mut text = entries.join("\n");
    text.push('\n');
    fs::create_dir_all(directory).and_then(|_| daozai::model::atomic_write(&log, text.as_bytes())).is_ok()
}

fn relaunch_after_failure(reason: &str) -> bool {
    if RESTARTING.swap(true, Ordering::AcqRel) { return false; }
    let launched = record_restart(&diagnostics_dir(), reason, true) && spawn_replacement();
    if !launched { RESTARTING.store(false, Ordering::Release); }
    launched
}

pub fn note_renderer_restart(reason: &str) { record_restart(&diagnostics_dir(), reason, false); }

pub fn display_adapter_restart_allowed() -> bool {
    let root = diagnostics_dir();
    let file = root.join("display-adapter-restart.txt");
    let now = now_seconds();
    let previous = fs::read_to_string(&file).ok().and_then(|value| value.trim().parse().ok());
    if previous.is_some_and(|last| now.saturating_sub(last) < 600) { return false; }
    fs::create_dir_all(root).and_then(|_| daozai::model::atomic_write(&file, now.to_string().as_bytes())).is_ok()
}

pub fn wait_for_previous_instance() {
    #[cfg(windows)]
    {
        use windows::{core::Owned, Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE}};
        let mut args = std::env::args_os().skip_while(|arg| arg != "--restart-after");
        let pid = args.nth(1).and_then(|arg| arg.to_str()?.parse::<u32>().ok());
        if let Some(pid) = pid.filter(|pid| *pid != 0 && *pid != std::process::id()) {
            unsafe {
                if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                    let owner = Owned::new(process);
                    WaitForSingleObject(*owner, 15_000);
                }
            }
        }
    }
}

#[cfg(windows)]
mod native_failure {
    use super::*;
    use windows::{core::PCWSTR, Win32::{Foundation::HMODULE, System::{
        Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS},
        LibraryLoader::{GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT},
    }}};

    static RECORDING: AtomicBool = AtomicBool::new(false);

    unsafe fn module_offset(address: usize) -> (String, usize) {
        let mut module = HMODULE::default();
        let flags = GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS;
        if GetModuleHandleExW(flags, PCWSTR(address as *const u16), &mut module).is_err() {
            return ("未知模块".to_owned(), 0);
        }
        let mut buffer = [0; 1024];
        let len = GetModuleFileNameW(module, &mut buffer) as usize;
        let name = String::from_utf16_lossy(&buffer[..len.min(buffer.len())]);
        let name = Path::new(&name).file_name().and_then(|leaf| leaf.to_str()).unwrap_or("未知模块");
        (name.to_owned(), address.saturating_sub(module.0 as usize))
    }

    unsafe extern "system" fn observe(context: *const EXCEPTION_POINTERS) -> i32 {
        let Some(record) = context.as_ref().and_then(|info| info.ExceptionRecord.as_ref()) else { return 0 };
        if RECORDING.swap(true, Ordering::AcqRel) { return 0; }
        let (file, offset) = module_offset(record.ExceptionAddress as usize);
        let compat = daozai::renderer::compat_active();
        if !compat && daozai::renderer::is_gl_driver(&file) { daozai::renderer::request_fallback(&file); }
        let summary = format!("异常代码：{:#010x}\n崩溃模块：{file}\n模块内偏移：{offset:#x}\n已运行：{} 秒\n渲染方式：{}",
            record.ExceptionCode.0 as u32, uptime().as_secs(), if compat { "兼容渲染" } else { "OpenGL" });
        let _ = write_report(&diagnostics_dir(), "Jino的小岛意外退出", &summary);
        relaunch_after_failure(&format!("进程异常（{file}）"));
        0 // EXCEPTION_CONTINUE_SEARCH hands control back to Windows.
    }

    pub fn install() { unsafe { SetUnhandledExceptionFilter(Some(observe)); } }
}

fn panic_report(info: &std::panic::PanicHookInfo<'_>) {
    let at = info.location();
    let mut report_text = format!("代码位置：{}\n调用栈：\n{}", at.map(|v| v.to_string()).unwrap_or_else(|| "未知".into()), std::backtrace::Backtrace::force_capture());
    if at.is_some_and(|place| place.file().contains("wgpu")) {
        // Inspect known allocator messages without including application data in the report.
        let text = info.payload().downcast_ref::<String>().map(String::as_str)
            .or_else(|| info.payload().downcast_ref::<&str>().copied()).unwrap_or("");
        if ["OutOfMemory", "out of memory", "Not enough memory"].iter().any(|needle| text.contains(needle))
            && daozai::renderer::request_backend_fallback("图形内存耗尽") {
            report_text.push_str("\n已安排在下次启动时切换图形后端。");
        }
    }
    if std::thread::current().name() == Some("main") && relaunch_after_failure("主线程异常") {
        let _ = write_report(&diagnostics_dir(), "Jino的小岛发生异常，已安排重启。", &report_text);
    } else {
        report("Jino的小岛发生异常，请重新启动。", &report_text);
    }
}

pub fn install() {
    STARTED.get_or_init(Instant::now);
    #[cfg(windows)]
    native_failure::install();
    std::panic::set_hook(Box::new(panic_report));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("daozai-diagnostics-{}-{name}", std::process::id()))
    }

    #[test]
    fn failure_creates_a_report_and_exposes_its_location() {
        let directory = directory("report");
        let text = message(&directory, "启动失败", "OpenGL 初始化失败");
        let path = directory.join("last-error.log");
        assert!(text.contains(&path.display().to_string()));
        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.contains(env!("CARGO_PKG_VERSION")));
        assert!(content.contains("OpenGL 初始化失败"));
        // 重复失败只保留最后一份，避免常驻程序无限累积日志。
        write_report(&directory, "第二次失败", "新的错误").unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("OpenGL"));
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn auto_restart_is_rate_limited() {
        use std::time::Duration;
        let now = 10_000;
        assert!(restart_allowed("", now, Duration::from_secs(60)));
        assert!(!restart_allowed("", now, Duration::from_secs(10)), "启动不到 30 秒就崩溃不自动重启，避免死循环");
        let three = "9000 a\n9500 b\n9900 c\n";
        assert!(!restart_allowed(three, now, Duration::from_secs(600)), "一小时内最多 3 次");
        let old = "1000 a\n2000 b\n9900 c\n";
        assert!(restart_allowed(old, now, Duration::from_secs(600)), "一小时前的重启不计入");
        assert!(restart_allowed("乱码\n\n", now, Duration::from_secs(600)), "记录损坏时仍可重启");
    }

    #[test]
    fn unwritable_log_keeps_the_error_visible() {
        let path = directory("blocked");
        std::fs::write(&path, b"test").unwrap();
        let text = message(&path, "启动失败", "OpenGL 初始化失败");
        assert!(text.contains("OpenGL 初始化失败"));
        assert!(text.contains("日志无法保存"));
        std::fs::remove_file(path).unwrap();
    }
}
