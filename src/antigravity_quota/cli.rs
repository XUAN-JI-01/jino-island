//! Read-only reports emitted by the installed Google CLI.
use super::{Failure, Mode, CLI_MISSING, CLI_OLD, SLASH_DISABLED};
use crate::windows_child;
use serde_json::Value;
use std::{
    env,
    ffi::OsString,
    fs::File,
    io::{self, Read},
    os::windows::{ffi::OsStrExt, io::AsRawHandle},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MAX_REPORT: u64 = 1 << 20;
const MAX_DIAGNOSTICS: u64 = 64 << 10;
const TIMEOUT: &str = "Antigravity 额度查询超时";
const UPDATE_KEY: &str = "AGY_CLI_DISABLE_AUTO_UPDATE";
const SETTINGS_ERROR: &str = "无法核对 Antigravity CLI 的斜杠命令设置，请检查 CLI 设置";

pub(super) fn discover() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(data) = env::var_os("LOCALAPPDATA").filter(|p| !p.is_empty()) {
        let data = PathBuf::from(data);
        for sub in ["agy/bin", "Microsoft/WinGet/Links"] {
            candidates.push(data.join(sub));
        }
    }
    if let Some(search) = env::var_os("PATH") {
        candidates.extend(env::split_paths(&search));
    }
    candidates
        .into_iter()
        .filter(|p| p.is_absolute())
        .map(|p| p.join("agy.exe"))
        .find(|p| p.is_file())
}

/// The caller keeps the verified executable open against writes and renames for both reports.
pub(super) fn report(exe: &Path, _verified: &File, credits: bool) -> Result<Value, Failure> {
    if !exe.is_absolute()
        || !exe
            .file_name()
            .is_some_and(|p| p.eq_ignore_ascii_case("agy.exe"))
    {
        return Err(Failure::Message(CLI_MISSING.into()));
    }
    let folder = env::temp_dir();
    let version = run(exe, "--version", &folder, Duration::from_secs(5))?;
    if version.code != 0 || !supports_read_only_report(&version.stdout) {
        return Err(Failure::Message(CLI_OLD.into()));
    }
    check_settings()?;
    let (command, args) = if credits {
        (
            "credits",
            "--disable-slash-commands=false -p /credits --output-format json",
        )
    } else {
        (
            "usage",
            "--disable-slash-commands=false -p /usage --output-format json",
        )
    };
    let output = run(exe, args, &folder, Duration::from_secs(20))?;
    let document =
        serde_json::from_slice::<Value>(utf8_contents(&output.stdout)).unwrap_or_default();
    let matches = output.code == 0
        && document.get("status").and_then(Value::as_str) == Some("SUCCESS")
        && document.get("num_turns").and_then(Value::as_u64) == Some(0)
        && document.pointer("/command/name").and_then(Value::as_str) == Some(command)
        && document
            .pointer("/command/data")
            .is_some_and(Value::is_object);
    if matches {
        Ok(document)
    } else {
        Err(classify_failure(&output, &document))
    }
}
fn utf8_contents(input: &[u8]) -> &[u8] {
    input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input)
}
fn supports_read_only_report(stdout: &[u8]) -> bool {
    let Some(line) = std::str::from_utf8(utf8_contents(stdout))
        .ok()
        .and_then(|s| s.trim().lines().next())
    else {
        return false;
    };
    let mut text = line.trim();
    for brand in ["Antigravity CLI ", "agy "] {
        if let Some(rest) = text.strip_prefix(brand) {
            text = rest.strip_prefix("version ").unwrap_or(rest);
            break;
        }
    }
    let version = text
        .strip_prefix('v')
        .unwrap_or(text)
        .split('+')
        .next()
        .unwrap_or_default();
    let mut segments = version.split('.');
    let mut numbers = [0u32; 3];
    for number in &mut numbers {
        let Some(value) = segments
            .next()
            .filter(|s| !s.is_empty() && s.bytes().all(|v| v.is_ascii_digit()))
            .and_then(|s| s.parse().ok())
        else {
            return false;
        };
        *number = value;
    }
    segments.next().is_none() && numbers >= [1, 1, 11]
}

fn check_settings() -> Result<(), Failure> {
    let root = env::var_os("USERPROFILE")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(env::home_dir)
        .filter(|p| p.is_absolute())
        .ok_or_else(invalid_settings)?;
    check_settings_file(&root.join(".gemini/antigravity-cli/settings.json"))?;
    if let Some(directory) = env::var_os("ANTIGRAVITY_HOME").filter(|p| !p.is_empty()) {
        let directory = PathBuf::from(directory);
        if !directory.is_absolute() {
            return Err(invalid_settings());
        }
        for name in ["settings.json", "antigravity-cli/settings.json"] {
            check_settings_file(&directory.join(name))?;
        }
    }
    Ok(())
}
fn invalid_settings() -> Failure {
    Failure::Message(SETTINGS_ERROR.into())
}
fn check_settings_file(path: &Path) -> Result<(), Failure> {
    let stream = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(invalid_settings()),
    };
    let raw = read_bounded(stream, MAX_REPORT).map_err(|_| invalid_settings())?;
    let doc: Value = serde_json::from_slice(utf8_contents(&raw)).map_err(|_| invalid_settings())?;
    match doc
        .as_object()
        .ok_or_else(invalid_settings)?
        .get("disableSlashCommands")
    {
        None | Some(Value::Bool(false)) => Ok(()),
        Some(Value::Bool(true)) => Err(Failure::Message(SLASH_DISABLED.into())),
        Some(_) => Err(invalid_settings()),
    }
}

struct Output {
    code: u32,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}
fn classify_failure(output: &Output, json: &Value) -> Failure {
    let mut diagnostic = String::from_utf8_lossy(&output.stderr).into_owned();
    for field in ["error", "response"] {
        if let Some(value) = json.get(field).and_then(Value::as_str) {
            diagnostic.push('\n');
            diagnostic.push_str(value);
        }
    }
    if output.code != 0 && json.is_null() {
        diagnostic.push('\n');
        diagnostic.push_str(&String::from_utf8_lossy(&output.stdout));
    }
    diagnostic.make_ascii_lowercase();
    let mentions = |words: &[&str]| words.iter().any(|s| diagnostic.contains(s));
    if mentions(&["ai studio"]) && mentions(&["api key", "gemini_api_key"]) {
        return Failure::UnsupportedMode(Mode::ApiKey);
    }
    if mentions(&["workspace", "organization", "administrator"])
        && mentions(&[
            "has disabled access",
            "access is disabled",
            "turned off access",
        ])
    {
        return Failure::UnsupportedMode(Mode::WorkspaceDenied);
    }
    if mentions(&["no quota", "not available", "not supported"]) {
        for (words, kind) in [
            (&["pay as you go", "pay-as-you-go"][..], Mode::Cloud),
            (&["enterprise", "business account"][..], Mode::Enterprise),
            (&["workspace account"][..], Mode::Workspace),
        ] {
            if mentions(words) {
                return Failure::UnsupportedMode(kind);
            }
        }
    }
    if mentions(&[
        "authentication required",
        "not logged in",
        "not signed in",
        "login required",
        "unauthenticated",
        "please sign in",
        "please authenticate",
    ]) {
        return Failure::Login;
    }
    let reason = if mentions(&["resource_exhausted", "too many requests", "status code 429"]) {
        "Antigravity 额度查询暂时受限"
    } else {
        "暂未读到 Antigravity 额度，请稍后重试"
    };
    Failure::Temporary(reason.into())
}

fn environment_block() -> Vec<u16> {
    let mut vars: Vec<(OsString, OsString)> = env::vars_os()
        .filter(|(k, _)| !k.eq_ignore_ascii_case(UPDATE_KEY))
        .collect();
    vars.push((UPDATE_KEY.into(), "true".into()));
    vars.sort_by_cached_key(|(k, _)| k.to_string_lossy().to_uppercase());
    let mut data = Vec::new();
    for (key, value) in vars {
        data.extend(key.encode_wide());
        data.push(b'=' as u16);
        data.extend(value.encode_wide());
        data.push(0);
    }
    data.push(0);
    data
}
fn read_bounded(reader: impl Read, maximum: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let count = reader
        .take(maximum.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if count as u64 <= maximum {
        Ok(bytes)
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}
/// Exactly one reader owns this pipe. Only read the bytes already in the kernel buffer.
/// Neither a silent writer nor an inherited pipe can hold a background reader thread.
struct Capture {
    file: File,
    bytes: Vec<u8>,
    limit: usize,
}
impl Capture {
    fn new(file: File, limit: u64) -> Self {
        Self {
            file,
            bytes: Vec::new(),
            limit: limit as usize,
        }
    }
    fn drain(&mut self) -> io::Result<bool> {
        use windows::Win32::{
            Foundation::{ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_NOT_CONNECTED, HANDLE},
            System::Pipes::PeekNamedPipe,
        };
        let mut available = 0u32;
        let result = unsafe {
            PeekNamedPipe(
                HANDLE(self.file.as_raw_handle()),
                None,
                0,
                None,
                Some(&mut available),
                None,
            )
        };
        if let Err(error) = result {
            if [ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_NOT_CONNECTED]
                .iter()
                .any(|v| windows::core::HRESULT::from_win32(v.0) == error.code())
            {
                return Ok(false);
            }
            return Err(io::Error::other(error));
        }
        let count = available as usize;
        if count == 0 {
            return Ok(false);
        }
        let start = self.bytes.len();
        if count > self.limit - start {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.bytes.resize(start + count.min(16 * 1024), 0);
        self.file.read_exact(&mut self.bytes[start..])?;
        Ok(true)
    }
}
fn run(exe: &Path, arguments: &str, dir: &Path, timeout: Duration) -> Result<Output, Failure> {
    let since = Instant::now();
    let env = environment_block();
    let (child, errors) =
        windows_child::Process::capture(exe, arguments, dir, &env).map_err(|_| {
            Failure::Message("无法在后台启动 Antigravity CLI，请检查安装或系统策略".into())
        })?;
    drop(child.input);
    let pipe_error = || Failure::Temporary("无法读取 Antigravity CLI 输出".into());
    let mut stdout = Capture::new(child.output, MAX_REPORT);
    let mut stderr = Capture::new(errors, MAX_DIAGNOSTICS);
    let mut ended = None;
    loop {
        let remaining = timeout.saturating_sub(since.elapsed());
        if remaining.is_zero() {
            return Err(Failure::Temporary(TIMEOUT.into()));
        }
        let out = stdout.drain().map_err(|_| pipe_error())?;
        let err = stderr.drain().map_err(|_| pipe_error())?;
        if let Some(code) = ended {
            if out || err {
                continue;
            }
            if std::str::from_utf8(&stdout.bytes).is_err()
                || std::str::from_utf8(&stderr.bytes).is_err()
            {
                return Err(pipe_error());
            }
            return Ok(Output {
                code,
                stdout: stdout.bytes,
                stderr: stderr.bytes,
            });
        }
        let wait = if out || err {
            Duration::ZERO
        } else {
            remaining.min(Duration::from_millis(12))
        };
        ended = windows_child::wait_exit(&child.process, wait)
            .map_err(|_| Failure::Temporary("无法读取 Antigravity CLI 状态".into()))?;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synthetic_cli_keeps_streams_separate_and_cannot_start_subprocesses() {
        let executable = env::current_exe().unwrap();
        let name = module_path!().split_once("::").unwrap().1;
        let args = format!("--exact {name}::isolated_report_fixture --ignored --nocapture");
        let output = run(
            &executable,
            &args,
            executable.parent().unwrap(),
            Duration::from_secs(5),
        )
        .ok()
        .expect("fixture should finish within deadline");
        assert_eq!(output.code, 0);
        assert!(output
            .stdout
            .windows(16384)
            .any(|chunk| chunk.iter().all(|b| *b == b'O')));
        assert!(output
            .stderr
            .windows(12)
            .any(|chunk| chunk == b"test-stderr!"));
    }
    #[test]
    #[ignore = "Only run in the test runner's private single-process job"]
    fn isolated_report_fixture() {
        use std::io::Write;
        assert_eq!(env::var(UPDATE_KEY).as_deref(), Ok("true"));
        assert!(File::open("CONIN$").is_err());
        if let Ok(mut unexpected) = std::process::Command::new(env::current_exe().unwrap())
            .arg("--list")
            .spawn()
        {
            let _ = unexpected.kill();
            let _ = unexpected.wait();
            panic!("single-process job was not enforced");
        }
        io::stdout().write_all(&vec![b'O'; 32768]).unwrap();
        io::stderr().write_all(b"test-stderr!").unwrap();
    }
    #[test]
    fn query_version_requires_complete_stable_numbers() {
        for s in [
            "agy version 1.1.11",
            "1.3.0+build",
            "Antigravity CLI v2.0.0",
        ] {
            assert!(supports_read_only_report(s.as_bytes()));
        }
        for s in [
            "1.1.10",
            "1.1.11-rc1",
            "1.5",
            "1.2.3.4",
            "patched client 8.0.0",
            "1.+2.11",
        ] {
            assert!(!supports_read_only_report(s.as_bytes()));
        }
    }
    #[test]
    fn current_process_is_unchanged_by_child_update_policy() {
        let before = env::var_os(UPDATE_KEY);
        let env = environment_block();
        let all = String::from_utf16_lossy(&env);
        assert_eq!(
            all.split('\0')
                .filter(|s| s
                    .to_ascii_uppercase()
                    .starts_with("AGY_CLI_DISABLE_AUTO_UPDATE="))
                .collect::<Vec<_>>(),
            ["AGY_CLI_DISABLE_AUTO_UPDATE=true"]
        );
        assert_eq!(env::var_os(UPDATE_KEY), before);
    }
    #[test]
    fn oversized_output_is_rejected_without_another_allocation() {
        let oversized = io::repeat(0).take(70000);
        assert!(read_bounded(oversized, 64000).is_err());
    }
}
