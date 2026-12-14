//! Opt-in, bounded observation. Only temporary download entries and the active
//! download projection are inspected. URLs, cookies and file payloads are never read.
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
#[cfg(windows)]
fn totals(parts: &mut Files) {
    if !parts.keys().any(|p| {
        p.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("crdownload"))
    }) {
        return;
    }
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return;
    };
    for dir in [
        r"Google\Chrome\User Data",
        r"Microsoft\Edge\User Data",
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
            let db = profile.path().join("History");
            let Some(rows)=crate::windows_metadata::rows::<4>(&db,
                c"SELECT current_path,target_path,received_bytes,total_bytes FROM downloads WHERE state=0 AND total_bytes>0 ORDER BY id DESC LIMIT 64",&[]) else {continue};
            for [tmp, dest, now, total] in rows {
                let (Ok(n), Ok(max)) = (now.parse::<u64>(), total.parse::<u64>()) else {
                    continue;
                };
                if max == 0 || n > max {
                    continue;
                }
                for (path, part) in parts.iter_mut() {
                    if path.to_string_lossy().eq_ignore_ascii_case(&tmp)
                        || part.dest.to_string_lossy().eq_ignore_ascii_case(&dest)
                    {
                        if part.bytes < max {
                            part.bytes = part.bytes.max(n)
                        } else {
                            part.bytes = n;
                        }
                        part.total = Some(max);
                    }
                }
            }
        }
    }
}
#[derive(Default)]
struct Scanner {
    last: Files,
    live: HashMap<PathBuf, Instant>,
    totals_at: Option<Instant>,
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
                part.existing = prev.existing;
            } else if part
                .modified
                .and_then(|m| m.elapsed().ok())
                .is_some_and(|d| d < Duration::from_secs(8))
            {
                self.live.insert(key.clone(), now);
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
            let Some(folder) = downloads() else {
                return;
            };
            #[cfg(not(windows))]
            let folder = PathBuf::from("Downloads");
            let mut scanner = Scanner::default();
            let mut busy = false;
            loop {
                let at = Instant::now();
                let mut files = collect(&folder);
                if !files.is_empty()
                    && scanner
                        .totals_at
                        .is_none_or(|t| at.duration_since(t) >= Duration::from_secs(3))
                {
                    #[cfg(windows)]
                    totals(&mut files);
                    scanner.totals_at = Some(at);
                }
                let view = scanner.observe(files, at);
                let active = view.count != 0;
                if active || busy || view.finished.is_some() {
                    if tx.send(view).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
                busy = active;
                if !matches!(
                    halt.recv_timeout(Duration::from_millis(if busy { 550 } else { 1600 })),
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
                    self.finished = Some((path, t + 7.));
                    ctx.request_repaint_after(Duration::from_secs(7));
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
