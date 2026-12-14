//! Opt-in download observation. Read the destination preference, temporary file
//! metadata, active progress and completions since enabling. No URL or file content.
#[cfg(windows)]
mod chromium;
use eframe::egui;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant, SystemTime},
};

#[derive(Clone, Default, Debug)]
struct Part {
    dest: PathBuf,
    bytes: u64,
    total: Option<u64>,
    modified: Option<SystemTime>,
    existing: Option<(u64, Option<SystemTime>)>,
}
type Files = HashMap<PathBuf, Part>;

fn destination(tmp: &Path) -> Option<PathBuf> {
    let ext = tmp.extension()?.to_str()?.to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "crdownload" | "part" | "aria2" | "opdownload" | "download" | "td"
    )
    .then(|| tmp.with_extension(""))
}
fn info(p: &Path) -> Option<(u64, Option<SystemTime>)> {
    let m = p.symlink_metadata().ok()?;
    m.is_file().then(|| (m.len(), m.modified().ok()))
}
fn collect(folder: &Path) -> Files {
    let mut all = Files::new();
    if let Ok(list) = std::fs::read_dir(folder) {
        for row in list.flatten() {
            let path = row.path();
            let Some(dest) = destination(&path) else {
                continue;
            };
            let Some((n, modified)) = info(&path) else {
                continue;
            };
            let existing = info(&dest);
            let bytes = if path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("aria2"))
            {
                existing.map_or(0, |v| v.0)
            } else {
                n
            };
            all.insert(
                path,
                Part {
                    dest,
                    bytes,
                    modified,
                    existing,
                    total: None,
                },
            );
            if all.len() >= 64 {
                break;
            }
        }
    }
    all
}
#[cfg(windows)]
fn downloads() -> Option<PathBuf> {
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::*};
    unsafe {
        let ptr = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let path = ptr.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(ptr.0.cast()));
        path
    }
}
// The browser stores its downloads outside the Windows known folder when
// the user changes Settings > Downloads. Deserialize only that preference.
#[cfg(windows)]
fn configured_folder(profile: &Path) -> Option<PathBuf> {
    #[derive(serde::Deserialize)]
    struct Settings {
        download: Download,
    }
    #[derive(serde::Deserialize)]
    struct Download {
        default_directory: PathBuf,
    }
    let f = std::fs::File::open(profile.join("Preferences")).ok()?;
    if f.metadata().ok()?.len() > 16 * 1024 * 1024 {
        return None;
    }
    let settings: Settings = serde_json::from_reader(std::io::BufReader::new(f)).ok()?;
    let dir = settings.download.default_directory;
    local_path(&dir).then_some(dir)
}
#[cfg(windows)]
fn local_path(p: &Path) -> bool {
    use std::path::{Component, Prefix};
    p.is_absolute()
        && matches!(p.components().next(),Some(Component::Prefix(a)) if matches!(a.kind(),Prefix::Disk(_)))
}
#[cfg(windows)]
fn browser_time() -> i64 {
    // Chromium timestamps are microseconds since 1601-01-01 UTC.
    chrono::Utc::now().timestamp_micros() + 11_644_473_600_000_000
}
#[cfg(windows)]
struct BrowserSources {
    journal: chromium::Journal,
    started: i64,
    next: Instant,
    profiles: Vec<PathBuf>,
    folders: Vec<PathBuf>,
    last_done: HashMap<PathBuf, i64>,
    recent: HashMap<PathBuf, Instant>,
    // Avoid opening idle profile databases on each pass.
    idle: HashMap<PathBuf, (Option<SystemTime>, Option<SystemTime>, Instant)>,
}
#[cfg(windows)]
impl BrowserSources {
    fn new() -> Self {
        Self {
            journal: Default::default(),
            started: browser_time(),
            next: Instant::now(),
            profiles: Vec::new(),
            folders: Vec::new(),
            last_done: HashMap::new(),
            recent: HashMap::new(),
            idle: HashMap::new(),
        }
    }
    fn refresh(&mut self, now: Instant, local: &Path, default: Option<PathBuf>) {
        self.next = now + Duration::from_secs(60);
        self.folders = default.into_iter().collect();
        self.profiles.clear();
        for dir in [
            r"Microsoft\Edge\User Data",
            r"Google\Chrome\User Data",
            r"BraveSoftware\Brave-Browser\User Data",
            r"Vivaldi\User Data",
        ] {
            let Ok(profiles) = std::fs::read_dir(local.join(dir)) else {
                continue;
            };
            for profile in profiles
                .flatten()
                .filter(|e| {
                    e.file_name() == "Default"
                        || e.file_name().to_string_lossy().starts_with("Profile ")
                })
                .take(12)
            {
                let path = profile.path();
                if let Some(dir) = configured_folder(&path) {
                    if !self
                        .folders
                        .iter()
                        .any(|p| p.as_os_str().eq_ignore_ascii_case(&dir))
                    {
                        self.folders.push(dir);
                    }
                }
                let db = path.join("History");
                // A newly started browser can create its database after discovery.
                self.profiles.push(db);
            }
        }
    }
    fn sample(&mut self, files: &mut Files) -> Option<PathBuf> {
        let mut latest = None;
        let mut newest = 0;
        for db in &self.profiles {
            let since = *self.last_done.get(db).unwrap_or(&self.started);
            let stamp = |path: &Path| std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
            let a = stamp(db);
            let b = stamp(&db.with_file_name("History-wal"));
            let now = Instant::now();
            if files.is_empty()
                && self.idle.get(db).is_some_and(|&(x, y, t)| {
                    a == x && b == y && now.duration_since(t) < Duration::from_secs(8)
                })
            {
                continue;
            }
            // Filter in SQLite. Never select addresses, titles or older completed downloads.
            let Some(rows)=crate::windows_metadata::rows::<6>(db,c"SELECT current_path,target_path,received_bytes,total_bytes,state,end_time FROM downloads WHERE id IN (SELECT id FROM downloads ORDER BY id DESC LIMIT 128) AND (state=0 OR (state=1 AND end_time>?1)) ORDER BY id DESC LIMIT 64",&[since]) else {continue};
            if rows.is_empty() {
                self.idle.insert(db.clone(), (a, b, now));
            } else {
                self.idle.remove(db);
            }
            let mut high = since;
            for [tmp, dest, received, total, state, end] in rows {
                let dest = PathBuf::from(dest);
                if !local_path(&dest) {
                    continue;
                }
                let n = received.parse::<u64>().unwrap_or(0);
                let max = total.parse::<u64>().ok().filter(|&v| v > 0 && v >= n);
                if state == "1" {
                    let stamp = end.parse::<i64>().unwrap_or(0);
                    high = high.max(stamp);
                    if stamp > newest
                        && info(&dest).is_some_and(|(len, _)| {
                            len > 0 && len >= n && max.is_none_or(|v| len >= v)
                        })
                    {
                        latest = Some(dest);
                        newest = stamp;
                    }
                    continue;
                }
                let tmp = PathBuf::from(tmp);
                let known = files.iter().find_map(|(path, p)| {
                    (path.as_os_str().eq_ignore_ascii_case(&tmp)
                        || p.dest.as_os_str().eq_ignore_ascii_case(&dest))
                    .then(|| path.clone())
                });
                // Save As and unconfirmed .crdownload files may be anywhere.
                // Require a real temporary file before showing a database entry.
                let path = known.unwrap_or(tmp);
                if !local_path(&path) || destination(&path).is_none() {
                    continue;
                }
                let Some((bytes, modified)) = info(&path) else {
                    continue;
                };
                let part = files.entry(path).or_insert_with(|| Part {
                    dest: dest.clone(),
                    bytes,
                    modified,
                    existing: info(&dest),
                    total: None,
                });
                if part.dest != dest {
                    part.existing = info(&dest);
                    part.dest = dest;
                }
                part.bytes = if max.is_some_and(|v| part.bytes >= v) {
                    n
                } else {
                    part.bytes.max(n)
                };
                part.total = max;
            }
            self.last_done.insert(db.clone(), high);
        }
        latest
    }
    fn scan(&mut self, scanner: &mut Scanner, now: Instant) -> Snapshot {
        let mut files = Files::new();
        for path in &self.folders {
            files.extend(collect(path));
        }
        let history = self.sample(&mut files);
        let completed = self
            .journal
            .scan(&self.profiles, self.started, &mut files)
            .or(history);
        let mut view = scanner.observe(files, now);
        if completed.is_some() {
            view.finished = completed;
        }
        self.recent
            .retain(|_, t| now.saturating_duration_since(*t) < Duration::from_secs(12));
        if let Some(path) = &view.finished {
            if self.recent.contains_key(path) {
                view.finished = None;
            } else {
                self.recent.insert(path.clone(), now);
            }
        }
        view
    }
}
#[derive(Default)]
struct Scanner {
    last: Files,
    live: HashMap<PathBuf, Instant>,
}
#[derive(Default, Debug)]
struct Snapshot {
    bytes: u64,
    total: Option<u64>,
    count: usize,
    finished: Option<PathBuf>,
}
impl Scanner {
    fn observe(&mut self, mut files: Files, now: Instant) -> Snapshot {
        let mut view = Snapshot::default();
        let mut total = Some(0u64);
        for (key, part) in &mut files {
            let past = self.last.get(key);
            if let Some(prev) = past {
                if part.bytes != prev.bytes || part.modified != prev.modified {
                    self.live.insert(key.clone(), now);
                }
                if part.total.is_none() {
                    part.total = prev.total;
                }
                if part.dest == prev.dest {
                    part.existing = prev.existing;
                }
                if destination(key).as_ref() != Some(&prev.dest)
                    && part.dest == destination(key).unwrap_or_default()
                {
                    part.dest = prev.dest.clone();
                    part.existing = prev.existing;
                }
            } else if part.total.is_some()
                || part
                    .modified
                    .and_then(|m| m.elapsed().ok())
                    .is_some_and(|d| d < Duration::from_secs(8))
            {
                self.live.insert(key.clone(), now);
            }
            if part.total.is_some()
                && past.is_some_and(|p| p.bytes > 0 && part.bytes == 0 && p.dest == part.dest)
            {
                part.bytes = past.unwrap().bytes;
            }
            if self
                .live
                .get(key)
                .is_some_and(|t| now.saturating_duration_since(*t) < Duration::from_secs(20))
            {
                view.count += 1;
                view.bytes = view.bytes.saturating_add(part.bytes);
                total = total.zip(part.total).and_then(|(a, b)| a.checked_add(b));
            }
        }
        for (path, prev) in &self.last {
            if files.contains_key(path)
                || !self.live.contains_key(path)
                || !matches!(path.try_exists(), Ok(false))
            {
                continue;
            }
            if let Some(value) = info(&prev.dest) {
                if value.0 > 0
                    && value.0 >= prev.bytes
                    && prev.total.is_none_or(|t| value.0 >= t)
                    && (prev.existing != Some(value)
                        || path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("aria2")))
                {
                    view.finished = Some(prev.dest.clone());
                }
            }
        }
        self.live.retain(|p, _| files.contains_key(p));
        self.last = files;
        view.total = total.filter(|n| *n > 0);
        view
    }
}
struct Worker {
    rx: mpsc::Receiver<Snapshot>,
    stop: mpsc::Sender<()>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}
fn start(ctx: egui::Context) -> Option<Worker> {
    let (tx, rx) = mpsc::sync_channel(2);
    let (stop, halt) = mpsc::channel();
    std::thread::Builder::new()
        .name("jino-downloads".into())
        .spawn(move || {
            #[cfg(windows)]
            let mut sources = BrowserSources::new();
            #[cfg(windows)]
            let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
            let mut scanner = Scanner::default();
            let mut busy = false;
            loop {
                let at = Instant::now();
                #[cfg(windows)]
                let view = {
                    if at >= sources.next {
                        if let Some(root) = &local {
                            sources.refresh(at, root, downloads());
                        } else {
                            sources.folders = downloads().into_iter().collect();
                            sources.next = at + Duration::from_secs(60);
                        }
                    }
                    sources.scan(&mut scanner, at)
                };
                #[cfg(not(windows))]
                let view = scanner.observe(collect(Path::new("Downloads")), at);
                let active = view.count != 0;
                if active || busy || view.finished.is_some() {
                    if tx.send(view).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
                busy = active;
                if !matches!(
                    halt.recv_timeout(Duration::from_millis(if busy { 420 } else { 1200 })),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    break;
                }
            }
        })
        .ok()?;
    Some(Worker { rx, stop })
}
#[derive(Default)]
pub(super) struct Monitor {
    worker: Option<Worker>,
    retry: f64,
    bytes: u64,
    ratio: Option<f32>,
    pub count: usize,
    pub finished: Option<(PathBuf, f64)>,
}
impl Monitor {
    pub fn update(&mut self, ctx: &egui::Context, on: bool, t: f64) {
        if !on {
            if self.worker.is_some() || self.finished.is_some() || self.count > 0 {
                *self = Self::default();
            }
            return;
        }
        if self.worker.is_none() && self.retry <= t {
            self.worker = start(ctx.clone());
            self.retry = t + 30.;
        }
        if let Some(w) = &self.worker {
            while let Ok(snapshot) = w.rx.try_recv() {
                self.count = snapshot.count;
                self.bytes = snapshot.bytes;
                self.ratio = snapshot
                    .total
                    .map(|n| (self.bytes as f32 / n as f32).clamp(0., 0.999));
                if let Some(path) = snapshot.finished {
                    self.finished = Some((path, t + 9.));
                    ctx.request_repaint_after(Duration::from_secs(9));
                }
            }
        }
        self.finished.take_if(|(_, end)| *end <= t);
    }
    pub fn progress(&self, t: f64) -> Option<(Option<f32>, bool)> {
        if self.finished.as_ref().is_some_and(|(_, end)| *end > t) {
            Some((Some(1.), true))
        } else {
            (self.count > 0).then_some((self.ratio, false))
        }
    }
    pub fn amount(&self) -> String {
        if self.bytes >= 1024 * 1024 {
            format!("{:.1} MB", self.bytes as f64 / 1048576.)
        } else {
            format!("{} KB", self.bytes / 1024)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn download_lifecycle_on_disk() {
        let dir = std::env::temp_dir().join(format!(
            "jino-transfer-fixture-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("音乐 demo.zip.crdownload");
        let dest = dir.join("音乐 demo.zip");
        let mut tracker = Scanner::default();
        let now = Instant::now();
        std::fs::write(&file, [0; 123]).unwrap();
        let v = tracker.observe(collect(&dir), now);
        assert_eq!((v.count, v.bytes, v.total), (1, 123, None));
        let mut rows = collect(&dir);
        rows.get_mut(&file).unwrap().total = Some(246);
        assert_eq!(tracker.observe(rows, now).total, Some(246));
        std::fs::write(&file, [0; 246]).unwrap();
        std::fs::rename(&file, &dest).unwrap();
        assert_eq!(
            tracker.observe(collect(&dir), now).finished,
            Some(dest.clone())
        );
        std::fs::write(&file, [2; 52]).unwrap();
        tracker.observe(collect(&dir), now);
        std::fs::remove_file(file).unwrap();
        assert!(tracker.observe(collect(&dir), now).finished.is_none());
        std::fs::remove_file(dest).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}

#[cfg(all(windows, test))]
#[test]
fn edge_custom_folder_detects_temporary_files_and_cancel() {
    let root = std::env::temp_dir().join(format!("jino-edge-{}", browser_time()));
    let dir = root.join("浏览器下载");
    let profile = root.join(r"Microsoft\Edge\User Data\Default");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(
        profile.join("Preferences"),
        serde_json::json!({"download":{"default_directory":dir},"other":{"unused":true}})
            .to_string(),
    )
    .unwrap();
    let mut sources = BrowserSources::new();
    let mut scanner = Scanner::default();
    let now = Instant::now();
    sources.refresh(now, &root, Some(root.join("Downloads")));
    assert!(sources.folders.contains(&dir));
    let tmp = dir.join("测试.zip.crdownload");
    std::fs::write(&tmp, [1; 64]).unwrap();
    assert_eq!(sources.scan(&mut scanner, now).bytes, 64);
    std::fs::remove_file(&tmp).unwrap();
    let view = sources.scan(&mut scanner, now);
    assert_eq!(view.count, 0);
    assert!(view.finished.is_none());
    std::fs::write(&tmp, [1; 200]).unwrap();
    assert_eq!(sources.scan(&mut scanner, now).count, 1);
    let done = dir.join("测试.zip");
    std::fs::rename(&tmp, &done).unwrap();
    assert_eq!(sources.scan(&mut scanner, now).finished, Some(done));
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(all(windows, test))]
#[test]
fn edge_save_as_and_subsecond_completion_use_only_download_metadata() {
    use crate::windows_metadata::*;
    use std::{ffi::CString, ptr::null_mut};
    let root = std::env::temp_dir().join(format!("jino-edge-db-{}", browser_time()));
    std::fs::create_dir_all(&root).unwrap();
    let db = root.join("History");
    let dest = root.join("已完成.zip");
    let file = root.join("未确认 678.crdownload");
    let other = root.join("极小.txt");
    let older = root.join("旧文件.txt");
    let mut sources = BrowserSources::new();
    sources.profiles.push(db.clone());
    let now = Instant::now();
    let mut scanner = Scanner::default();
    let exec = |sql: &str| {
        let path = CString::new(db.to_str().unwrap()).unwrap();
        let sql = CString::new(sql).unwrap();
        let mut handle = null_mut();
        unsafe {
            assert_eq!(
                sqlite3_open_v2(path.as_ptr(), &mut handle, 6, null_mut()),
                0
            );
            let code = sqlite3_exec(handle, sql.as_ptr(), None, null_mut(), null_mut());
            sqlite3_close(handle);
            assert_eq!(code, 0);
        }
    };
    let q = |p: &Path| p.display().to_string().replace('\'', "''");
    std::fs::write(&file, [0; 512]).unwrap();
    std::fs::write(&older, [0; 1]).unwrap();
    exec(&format!("CREATE TABLE downloads(id INTEGER PRIMARY KEY,current_path TEXT,target_path TEXT, received_bytes INTEGER,total_bytes INTEGER,state INTEGER,end_time INTEGER);
        INSERT INTO downloads VALUES(1,'','{}',1,1,1,1),(2,'{}','{}',512,1024,0,0);",q(&older),q(&file),q(&dest)));
    let r = sources.scan(&mut scanner, now);
    assert_eq!(
        (r.bytes, r.total, r.count, r.finished),
        (512, Some(1024), 1, None)
    );
    std::fs::write(&file, [0; 1024]).unwrap();
    std::fs::rename(&file, &dest).unwrap();
    let end = browser_time() + 100;
    exec(&format!(
        "UPDATE downloads SET state=1,end_time={end},received_bytes=1024 WHERE id=2;"
    ));
    assert_eq!(sources.scan(&mut scanner, now).finished, Some(dest));
    std::fs::write(&other, [0; 1]).unwrap();
    exec(&format!(
        "INSERT INTO downloads VALUES(3,'','{}',1,1,1,{});",
        q(&other),
        end + 1
    ));
    assert_eq!(sources.scan(&mut scanner, now).finished, Some(other));
    assert_eq!(sources.scan(&mut scanner, now).finished, None);
    std::fs::remove_dir_all(root).unwrap();
}
