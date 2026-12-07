//! The archive is assembled in a sibling temporary file. One local log is held at a time.
use regex::{Regex, RegexBuilder};
use serde_json::{json, Map, Value};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

const SNAPSHOTS: &[&str] = &[
    "last-error.log",
    "last-graphics.log",
    "last-startup.log",
    "last-resource-anomaly.log",
    "resource-guard.log",
    "wechat-events.log",
    "wechat-tray.log",
    "auto-restart.log",
];
const JOURNALS: &[&str] = &[
    "resources",
    "weather-network",
    "messenger-events",
    "calendar",
    "lyrics",
    "music-gaps",
    "frames",
];
const MAX_BYTES: u64 = 2 * 1024 * 1024;

fn read_local(path: &Path) -> io::Result<String> {
    let f = File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)?;
    let meta = f.metadata()?;
    if !meta.is_file()
        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        || meta.len() > MAX_BYTES
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "无法读取日志文件",
        ));
    }
    let mut s = String::with_capacity(meta.len() as usize);
    f.take(MAX_BYTES + 1).read_to_string(&mut s)?;
    if s.len() as u64 > MAX_BYTES {
        return Err(io::Error::other("日志太大"));
    }
    if s.starts_with('\u{feff}') {
        s.drain(..'\u{feff}'.len_utf8());
    }
    Ok(s)
}

struct Masks(Vec<(Regex, String)>);
impl Masks {
    fn new(paths: &[(&str, String)]) -> io::Result<Self> {
        // Match the longest roots first, including their JSON-escaped spelling.
        let mut paths = paths
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .collect::<Vec<_>>();
        paths.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
        let rules = paths
            .into_iter()
            .map(|(key, value)| {
                let pattern = value
                    .split(['/', '\\'])
                    .map(regex::escape)
                    .collect::<Vec<_>>()
                    .join(r"(?:\\\\|\\|/)");
                RegexBuilder::new(&pattern)
                    .case_insensitive(true)
                    .build()
                    .map(|regex| (regex, format!("%{key}%")))
                    .map_err(io::Error::other)
            })
            .collect::<io::Result<Vec<_>>>()?;
        Ok(Self(rules))
    }
    fn apply(&self, mut value: String) -> String {
        for (pattern, name) in &self.0 {
            if let std::borrow::Cow::Owned(masked) =
                pattern.replace_all(&value, regex::NoExpand(name))
            {
                value = masked;
            }
        }
        value
    }
}

fn include_setting(key: &str, s: &str) -> Option<bool> {
    use crate::model::{Dock, IslandShape, Skin};
    let flag = matches!(s, "0" | "1");
    let limit = crate::app::BLUETOOTH_PAGE + 1;
    let (visual, valid) = match key {
        "dock" => (true, Dock::ALL.iter().any(|v| v.key() == s)),
        "island_shape" => (true, IslandShape::ALL.iter().any(|v| v.key() == s)),
        "skin" => (
            true,
            s == "glass_dark" || Skin::ALL.iter().any(|v| v.key() == s),
        ),
        "island_offset" => (true, s.parse::<i32>().is_ok()),
        "island_size" => (true, s.parse::<u32>().is_ok()),
        "settings_theme" => (true, matches!(s, "system" | "light" | "dark")),
        "pet" | "minimal" | "glass_blur" => (true, flag),
        "page_order" => (
            false,
            s.split(',').count() <= limit
                && s.split(',').all(|part| {
                    part.bytes().all(|b| b.is_ascii_digit())
                        && part.parse::<usize>().is_ok_and(|v| v < limit)
                }),
        ),
        "visible_pages" => (
            false,
            s.len() <= limit && s.bytes().all(|b| matches!(b, b'0' | b'1')),
        ),
        "wechat_wake_method" => (false, matches!(s, "tray" | "shortcut")),
        "lyrics_enabled"
        | "island_lyrics"
        | "read_notifications"
        | "notifications"
        | "qq_only"
        | "calendar_auto_sync"
        | "mail_enabled"
        | "render_compat"
        | "wechat_tray_open"
        | "wechat_notifications"
        | "wecom_notifications"
        | "feishu_notifications"
        | "dingtalk_notifications" => (false, flag),
        _ => return None,
    };
    valid.then_some(visual)
}

struct PendingFile(Option<PathBuf>);
impl Drop for PendingFile {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_file(path);
        }
    }
}

pub(super) fn save(
    root: &Path,
    dest: &Path,
    mut data: Map<String, Value>,
    private: &[(&str, String)],
) -> io::Result<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    fs::create_dir_all(dest)?;
    let now = chrono::Local::now();
    let (output, mut partial, file) = loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!(
            "Jino的小岛诊断-{}-{}-{n}",
            now.format("%Y%m%d-%H%M%S-%9f"),
            std::process::id()
        );
        let output = dest.join(format!("{name}.zip"));
        let temp = dest.join(format!("{name}.partial"));
        match File::options()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&temp)
        {
            Ok(f) => break (output, PendingFile(Some(temp)), f),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let directory = root.join("diagnostics");
    // Keeping this directory open without delete sharing also pins its name during collection.
    let checked_dir = File::options()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
        .open(&directory)
        .ok()
        .filter(|f| {
            f.metadata().is_ok_and(|d| {
                d.is_dir() && d.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
            })
        });
    let masks = Masks::new(private)?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut missing = Vec::new();
    let mut entry = |name: &str, origin: Option<&Path>| -> io::Result<()> {
        let Some(origin) = origin else {
            missing.push(name.to_owned());
            return Ok(());
        };
        match read_local(&origin.join(name)) {
            Ok(text) => {
                zip.start_file(name, options)?;
                zip.write_all(masks.apply(text).as_bytes())?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => missing.push(name.to_owned()),
            Err(_) => missing.push(format!("{name}：无法读取")),
        }
        Ok(())
    };
    let source = checked_dir.as_ref().map(|_| directory.as_path());
    for name in SNAPSHOTS {
        entry(name, source)?;
    }
    for journal in JOURNALS {
        entry(&format!("{journal}.log"), source)?;
        entry(&format!("{journal}.previous.log"), source)?;
    }
    entry("glass-diagnostics.txt", Some(root))?;
    data.insert("MissingLogs".into(), json!(missing));
    data.insert("CollectedAt".into(), json!(now.to_rfc3339()));
    if let Ok(prefs) = read_local(&root.join("settings.txt")) {
        let mut display = Vec::new();
        let mut features = Vec::new();
        for line in prefs.lines() {
            match line
                .split_once('=')
                .and_then(|(k, v)| include_setting(k, v))
            {
                Some(true) => display.push(line),
                Some(false) => features.push(line),
                None => {}
            }
        }
        data.insert("DisplaySettings".into(), json!(display));
        data.insert("FeatureSettings".into(), json!(features));
    }
    zip.start_file("environment.json", options)?;
    zip.write_all(masks.apply(serde_json::to_string_pretty(&data)?).as_bytes())?;
    let f = zip.finish()?;
    f.sync_all()?;
    drop(f);
    fs::rename(partial.0.as_ref().expect("pending archive"), &output)?;
    partial.0 = None;
    Ok(output)
}

#[cfg(test)]
use super::environment;
#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/diagnostics_bundle.rs"
));
