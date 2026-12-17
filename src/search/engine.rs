//! Everything runs on demand. Keep a separate index when the normal instance is absent.
use super::*;
use std::{
    io::{self, Cursor, Read},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
};
use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::*};

fn known(id: windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok()?;
        let path = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0.cast()));
        path
    }
}
pub(super) fn applications() -> Vec<Shortcut> {
    fn scan(dir: &Path, depth: usize, out: &mut Vec<Shortcut>) {
        if depth > 8 || out.len() >= 4096 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for ent in entries.flatten() {
            let p = ent.path();
            use std::os::windows::fs::MetadataExt;
            let Ok(m) = ent.metadata() else {
                continue;
            };
            if m.file_attributes() & 0x400 != 0 {
                continue;
            }
            if m.is_dir() {
                scan(&p, depth + 1, out);
            } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                let label = p
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                out.push(Shortcut { label, target: p });
            }
        }
    }
    let mut list = Vec::new();
    for base in [FOLDERID_Programs, FOLDERID_CommonPrograms]
        .into_iter()
        .filter_map(known)
    {
        scan(&base, 0, &mut list);
    }
    list.sort_by_cached_key(|a| a.label.to_lowercase());
    list
}
const ARCHIVE: &[u8] = include_bytes!("../../assets/everything/everything.zip");
const CLIENT: &[u8] = include_bytes!("../../assets/everything/es.zip");
fn extract(dir: &Path, zip: &[u8], name: &str) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let mut z = zip::ZipArchive::new(Cursor::new(zip))?;
    let mut bytes = Vec::new();
    z.by_name(name)?.read_to_end(&mut bytes)?;
    let path = dir.join(name);
    if !path.try_exists()? {
        std::fs::write(&path, &bytes)?;
    }
    if std::fs::read(&path)? != bytes {
        return Err(io::Error::other("Invalid Everything binary"));
    }
    Ok(path)
}
fn query_args(q: &str) -> Vec<String> {
    // Each term is an Everything group. Never pass an executable option as input.
    q.split_whitespace()
        .map(|t| t.replace(['<', '>', '"', '\0'], ""))
        .filter(|s| !s.is_empty())
        .map(|s| format!("<{s}>"))
        .collect()
}
fn config(folders: &[PathBuf]) -> String {
    let list = folders
        .iter()
        .map(|p| format!("\"{}\"", p.to_string_lossy().replace('\\', "\\\\")))
        .collect::<Vec<_>>()
        .join(",");
    let monitor = vec!["1"; folders.len()].join(",");
    format!("[Everything]\napp_data=0\nrun_as_admin=0\nshow_tray_icon=0\ncheck_for_updates_on_startup=0\nauto_include_fixed_volumes=0\nauto_include_removable_volumes=0\nauto_include_fixed_refs_volumes=0\nauto_include_removable_refs_volumes=0\nfolders={list}\nfolder_monitor_changes={monitor}\n")
}
#[derive(Default)]
pub(super) struct Index {
    own: Option<Child>,
    group: Option<std::os::windows::io::OwnedHandle>,
}
// Only the private index is attached to this process. A user-owned instance
// stays entirely outside the job and is never stopped on exit.
fn bind(child: &Child) -> io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::{Foundation::HANDLE, System::JobObjects::*};
    unsafe {
        let job = CreateJobObjectW(None, windows::core::PCWSTR::null())?;
        let guard = OwnedHandle::from_raw_handle(job.0);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&limits) as u32,
        )?;
        AssignProcessToJobObject(job, HANDLE(child.as_raw_handle()))?;
        Ok(guard)
    }
}
fn command(path: &Path) -> Command {
    let mut c = Command::new(path);
    c.current_dir(path.parent().unwrap())
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}
fn client(es: &Path, instance: Option<&str>, terms: &[String]) -> io::Result<Vec<PathBuf>> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let out = es.with_file_name(format!("results-{}-{stamp}.txt", std::process::id()));
    let mut c = command(es);
    if let Some(id) = instance {
        c.args(["-instance", id]);
    }
    c.args(["-timeout", "1200", "-n", "24", "-utf8-bom", "-export-txt"])
        .arg(&out)
        .args(terms);
    let result = (|| {
        let mut job = c.spawn()?;
        let start = Instant::now();
        while job.try_wait()?.is_none() {
            if start.elapsed() > Duration::from_secs(3) {
                let _ = job.kill();
                let _ = job.wait();
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        if !job.wait()?.success() {
            return Err(io::Error::other("Everything unavailable"));
        }
        let data = std::fs::read_to_string(&out)?;
        Ok(data
            .trim_start_matches('\u{feff}')
            .lines()
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .take(24)
            .collect())
    })();
    let _ = std::fs::remove_file(out);
    result
}
impl Index {
    pub(super) fn lookup(&mut self, q: &str) -> io::Result<Vec<PathBuf>> {
        let terms = query_args(q);
        if terms.is_empty() {
            return Ok(vec![]);
        }
        let dir = crate::model::config_dir().join("Everything-1.4.1.1032");
        let es = extract(&dir, CLIENT, "es.exe")?;
        let id = format!("Jino-{}", std::process::id());
        if !self
            .own
            .as_mut()
            .is_some_and(|job| matches!(job.try_wait(), Ok(None)))
        {
            if let Ok(v) = client(&es, None, &terms) {
                return Ok(v);
            }
            let exe = extract(&dir, ARCHIVE, "everything.exe")?;
            extract(&dir, ARCHIVE, "Everything.lng")?;
            let dirs: Vec<_> = [FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads]
                .into_iter()
                .filter_map(known)
                .collect();
            if dirs.is_empty() {
                return Err(io::ErrorKind::NotFound.into());
            }
            let ini = dir.join("Jino.ini");
            std::fs::write(&ini, config(&dirs))?;
            self.own = Some(
                command(&exe)
                    .args(["-instance", &id, "-config"])
                    .arg(ini)
                    .arg("-db")
                    .arg(dir.join("Jino.db"))
                    .arg("-startup")
                    .spawn()?,
            );
            if let Some(child) = self.own.as_mut() {
                self.group = bind(child).ok();
            }
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(100));
                if let Ok(v) = client(&es, Some(&id), &terms) {
                    return Ok(v);
                }
            }
            return Err(io::ErrorKind::TimedOut.into());
        }
        client(&es, Some(&id), &terms)
    }
}
impl Drop for Index {
    fn drop(&mut self) {
        if let Some(mut proc) = self.own.take() {
            if matches!(proc.try_wait(), Ok(None)) {
                let _ = proc.kill();
                let _ = proc.wait();
            }
        }
    }
}
#[test]
fn terms_cannot_be_export_options() {
    assert_eq!(
        query_args("设计 -export-txt /exit 笔记"),
        ["<设计>", "<-export-txt>", "</exit>", "<笔记>"]
    );
    assert!(config(&[r"D:\Files".into()]).contains(r"D:\\Files"));
}
#[test]
#[ignore = "Only with the isolated, named QA folder instance"]
fn utf8_query_in_sandbox() {
    let dir = PathBuf::from(std::env::var_os("JINO_SEARCH_SANDBOX").unwrap());
    let es = extract(&dir, CLIENT, "es.exe").unwrap();
    let files = client(&es, Some("JinoTest150"), &query_args("jino147 测试文档")).unwrap();
    assert!(files.iter().any(|p| p.ends_with("jino147-测试文档.txt")));
}
