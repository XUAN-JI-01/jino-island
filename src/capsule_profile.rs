//! User data belongs to the Windows account, independently of install location or version.
use std::{fs, io::{self, Write}, path::{Path, PathBuf}, sync::atomic::{AtomicU64, Ordering}};

const DIRECTORY: &str = "Jino.Island";
const DEFAULTS: &[u8] = include_bytes!("../assets/capsule-defaults.txt");
const BACKUP: &str = "settings.previous.txt";
const IMPORT: &str = "settings.imported.txt";
static SERIAL: AtomicU64 = AtomicU64::new(0);

fn windows_account_data() -> Option<PathBuf> {
    let absolute_env = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    if let Some(dir) = absolute_env("LOCALAPPDATA") { return Some(dir); }
    #[cfg(windows)]
    unsafe {
        use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::{FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath}};
        if let Ok(wide) = SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DEFAULT, None) {
            let path = wide.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(wide.0.cast()));
            if let Some(dir) = path.filter(|p| p.is_absolute()) { return Some(dir); }
        }
    }
    if let Some(profile) = absolute_env("USERPROFILE") { return Some(profile.join("AppData/Local")); }
    #[cfg(not(windows))] {
        if let Some(dir) = absolute_env("XDG_DATA_HOME") { return Some(dir); }
        if let Some(home) = absolute_env("HOME") { return Some(home.join(".local/share")); }
    }
    None
}

pub(super) fn local_user_data() -> PathBuf {
    // Used for diagnostics and temporary update downloads as well. Normal startup verifies
    // the account directory before allowing the application to create or edit preferences.
    windows_account_data().unwrap_or_else(std::env::temp_dir)
}

fn resolve_explicit_root() -> io::Result<Option<PathBuf>> {
    std::env::var_os("DAOZAI_DATA_DIR").filter(|v| !v.is_empty())
        .map(|value| std::path::absolute(PathBuf::from(value))).transpose()
}

pub(super) fn explicit_root() -> Option<PathBuf> { resolve_explicit_root().ok().flatten() }

pub(super) fn root() -> PathBuf {
    explicit_root().unwrap_or_else(|| local_user_data().join(DIRECTORY))
}

pub(super) fn prepare() -> io::Result<()> {
    if let Some(dir) = resolve_explicit_root()? { return prepare_at(&dir, &[]); }
    let account = windows_account_data().ok_or_else(|| io::Error::other("无法定位当前 Windows 账户的数据目录，已暂停启动。"))?;
    let destination = account.join(DIRECTORY);
    import_dabai_preferences(&account, &destination)?;
    let mut legacy = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_owned)) {
        legacy.push(dir.join(DIRECTORY));
    }
    // A relative data directory was used when LOCALAPPDATA was missing. Only import from
    // a directory associated with our executable, never an arbitrary shell working folder.
    if let Ok(dir) = std::env::current_dir() {
        if dir.join("Jino的小岛.exe").is_file() { legacy.push(dir.join(DIRECTORY)); }
    }
    prepare_at(&account.join(DIRECTORY), &legacy)
}

fn import_dabai_preferences(account: &Path, destination: &Path) -> io::Result<()> {
    let previous = account.join("WorkIsland.Daozai").join("settings.txt");
    if !destination.join("settings.txt").exists() && previous.is_file() {
        if let Ok(Some(bytes)) = read_settings(&previous) {
            fs::create_dir_all(&destination)?;
            install_new(&destination.join("settings.txt"), |file| file.write_all(&bytes))?;
        }
    }
    Ok(())
}

fn link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        return meta.file_attributes() & 0x400 != 0;
    }
    #[cfg(not(windows))] { meta.file_type().is_symlink() }
}

fn prepare_at(root: &Path, old_roots: &[PathBuf]) -> io::Result<()> {
    fs::create_dir_all(root)?;
    let canonical = root.canonicalize()?;
    let imported = root.join(".legacy-profile-imported");
    let snapshot = root.join(BACKUP);
    let settings = root.join("settings.txt");
    if !old_roots.is_empty() && !imported.try_exists()? {
        let mut found = false;
        for source in old_roots {
            let meta = match fs::symlink_metadata(source) {
                Ok(meta) => meta,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            if link(&meta) || !meta.is_dir() { continue; }
            let path = source.canonicalize()?;
            if path.starts_with(&canonical) || canonical.starts_with(&path) { continue; }
            if !source.join("settings.txt").is_file() { continue; }
            // A prior launch may already have seeded the destination. Keep the identical
            // factory file intact but make the recovered choices take precedence on load.
            if read_settings(&settings)?.as_deref() == Some(DEFAULTS) {
                let legacy_settings = source.join("settings.txt");
                if !link(&fs::symlink_metadata(&legacy_settings)?) {
                    if let Some(old) = read_settings(&legacy_settings)?.filter(|bytes| bytes != DEFAULTS) {
                        install_new(&root.join(IMPORT), |file| file.write_all(&old))?;
                    }
                }
            }
            copy_missing(source, root)?;
            found = true;
            break;
        }
        if found { install_new(&imported, |file| file.write_all(b"1\n"))?; }
    }

    // Existing bytes win. If an earlier first launch was interrupted, use the last complete
    // settings snapshot before considering the factory file. Never truncate settings to seed it.
    if !settings.try_exists()? {
        match read_optional(&snapshot)? {
            Some(bytes) if valid_settings(&bytes) => install_new(&settings, |out| out.write_all(&bytes))?,
            Some(_) => return Err(damaged_settings()),
            None => install_new(&settings, |out| out.write_all(DEFAULTS))?,
        }
    }
    let version = root.join(".profile-version");
    let current = env!("CARGO_PKG_VERSION");
    let primary = read_optional(&settings)?;
    let bytes = resolve_settings(root, primary.as_deref())?
        .ok_or_else(damaged_settings)?;
    let old = read_optional(&version)?;
    if old.as_deref() != Some(current.as_bytes()) {
        super::atomic_write(&snapshot, &bytes)?;
        super::atomic_write(&version, current.as_bytes())?;
    }
    Ok(())
}

fn copy_missing(source: &Path, target: &Path) -> io::Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".profile-version" || name == ".legacy-profile-imported" || name == IMPORT || name.to_string_lossy().ends_with(".tmp") { continue; }
        let from = entry.path();
        let to = target.join(name);
        let meta = fs::symlink_metadata(&from)?;
        if link(&meta) { continue; }
        match fs::symlink_metadata(&to) {
            Ok(existing) => {
                if !link(&existing) && existing.is_dir() && meta.is_dir() { copy_missing(&from, &to)?; }
                continue;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        if meta.is_dir() {
            fs::create_dir_all(&to)?;
            if !link(&fs::symlink_metadata(&to)?) { copy_missing(&from, &to)?; }
        } else if meta.is_file() {
            install_new(&to, |out| io::copy(&mut fs::File::open(&from)?, out).map(drop))?;
        }
    }
    Ok(())
}

/// Publish complete data exactly once even when two program instances initialize a profile.
fn install_new(path: &Path, fill: impl FnOnce(&mut fs::File) -> io::Result<()>) -> io::Result<()> {
    let (tmp, mut file) = loop {
        let name = format!(".dabai-import-{}-{}.tmp", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed));
        let tmp = path.with_file_name(name);
        match fs::OpenOptions::new().create_new(true).write(true).open(&tmp) {
            Ok(file) => break (tmp, file),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let filled = fill(&mut file).and_then(|_| file.sync_all());
    drop(file);
    let result = filled.and_then(|_| publish_new(&tmp, path));
    let _ = fs::remove_file(tmp);
    result.or_else(|e| if e.kind() == io::ErrorKind::AlreadyExists { Ok(()) } else { Err(e) })
}

#[cfg(windows)]
fn publish_new(tmp: &Path, path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{core::PCWSTR, Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH}};
    let a: Vec<_> = tmp.as_os_str().encode_wide().chain(Some(0)).collect();
    let b: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe { MoveFileExW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr()), MOVEFILE_WRITE_THROUGH) }
        .map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xffff))
}
#[cfg(not(windows))]
fn publish_new(tmp: &Path, path: &Path) -> io::Result<()> { fs::hard_link(tmp, path) }

fn read_settings(path: &Path) -> io::Result<Option<Vec<u8>>> {
    Ok(read_optional(path)?.filter(|bytes| valid_settings(bytes)))
}

fn read_optional(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn damaged_settings() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "无法读取有效设置。原设置文件已保留，请在数据目录检查 settings.txt 和 settings.previous.txt。")
}

fn valid_settings(bytes: &[u8]) -> bool {
    !bytes.contains(&0) && std::str::from_utf8(bytes).is_ok_and(|s| s.trim_start_matches('\u{feff}').lines()
        .any(|line| line.split_once('=').is_some_and(|(key, _)| !key.trim().is_empty())))
}

fn resolve_settings<'a>(profile: &Path, primary: Option<&'a [u8]>) -> io::Result<Option<std::borrow::Cow<'a, [u8]>>> {
    use std::borrow::Cow;
    if primary == Some(DEFAULTS) {
        if let Some(imported) = read_settings(&profile.join(IMPORT))? { return Ok(Some(Cow::Owned(imported))); }
    }
    if let Some(bytes) = primary.filter(|bytes| valid_settings(bytes)) { return Ok(Some(Cow::Borrowed(bytes))); }
    if let Some(snapshot) = read_settings(&profile.join(BACKUP))? { return Ok(Some(Cow::Owned(snapshot))); }
    if primary.is_some() { return Err(damaged_settings()); }
    Ok(None)
}

pub(super) fn preferences(profile: &Path) -> Vec<(String, String)> {
    let Ok(primary) = read_optional(&profile.join("settings.txt")) else { return Vec::new() };
    resolve_settings(profile, primary.as_deref()).ok().flatten()
        .map_or_else(Vec::new, |data| super::parse_kv(std::str::from_utf8(&data).unwrap()))
}

/// Preserve keys owned by newer versions through normal edit/save cycles and downgrades.
/// Reordered shortcuts and work breaks are identified by their target or time range.
fn keep_extensions(current: &mut serde_json::Value, old: &serde_json::Value) -> bool {
    use serde_json::Value;
    let mut changed = false;
    match (current, old) {
        (Value::Object(fields), Value::Object(previous)) => {
            for (name, value) in previous {
                match fields.get_mut(name) {
                    Some(field) => changed |= keep_extensions(field, value),
                    None => { fields.insert(name.clone(), value.clone()); changed = true; }
                }
            }
        }
        (Value::Array(items), Value::Array(previous)) => {
            for item in items.iter_mut().filter(|v| v.is_object()) {
                let same = |v: &&Value| {
                    item.get("target").is_some_and(|id| v.get("target") == Some(id)) ||
                    item.get("from").is_some_and(|id| v.get("from") == Some(id) && item.get("to") == v.get("to"))
                };
                if let Some(prior) = previous.iter().find(same) { changed |= keep_extensions(item, prior); }
            }
        }
        _ => {}
    }
    changed
}

#[cfg(test)]
pub(super) fn save_preferences(profile: &Path, pairs: &[(String, String)]) -> io::Result<()> {
    use std::fmt::Write as _;
    let mut text = String::new();
    for (key, value) in pairs { let _ = writeln!(text, "{key}={value}"); }
    save_document(profile, &text)
}

pub(super) fn save_document(profile: &Path, settings: &str) -> io::Result<()> {
    use std::{borrow::Cow, collections::HashSet, fmt::Write as _};
    static WRITERS: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _writer = WRITERS.lock().unwrap_or_else(|e| e.into_inner());
    fs::create_dir_all(profile)?;
    let primary = profile.join("settings.txt");
    let raw = read_optional(&primary)?;
    let previous = resolve_settings(profile, raw.as_deref())?;
    if previous.as_deref() == Some(settings.as_bytes()) && raw.as_deref() == previous.as_deref() { return Ok(()); }
    let mut body = Cow::Borrowed(settings);
    if let Some(bytes) = previous.as_deref() {
        let old = std::str::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let keys: HashSet<&str> = super::kv_lines(settings).map(|(key, _)| key).collect();
        let mut extensions = String::new();
        let mut old_island = None;
        for (key, value) in super::kv_lines(old) {
            if key == "dabai" && keys.contains(key) { old_island = Some(value); }
            if !keys.contains(key) { let _ = writeln!(extensions, "{key}={value}"); }
        }
        let new_island = super::kv_lines(settings).find(|(key, _)| *key == "dabai").map(|(_, value)| value);
        let mut merged = None;
        if let Some((saved, new)) = old_island.zip(new_island).filter(|(a, b)| a != b) {
            if let (Ok(prior), Ok(mut updated)) = (serde_json::from_str(saved), serde_json::from_str(new)) {
                if keep_extensions(&mut updated, &prior) { merged = Some(updated); }
            }
        }
        // Unknown keys may include older aliases. Canonical entries must come after them.
        if !extensions.is_empty() || merged.is_some() {
            extensions.reserve(settings.len());
            for line in settings.lines() {
                let Some((key, _)) = line.split_once('=') else { continue };
                if key == "dabai" {
                    if let Some(ref value) = merged {
                        let _ = writeln!(extensions, "{key}={value}");
                        continue;
                    }
                }
                extensions.push_str(line);
                extensions.push('\n');
            }
            body = Cow::Owned(extensions);
        }
    }
    if raw.as_deref() == Some(body.as_bytes()) { return Ok(()); }
    if let Some(bad) = raw.as_ref().filter(|b| !valid_settings(b)) {
        let digest = ring::digest::digest(&ring::digest::SHA256, bad);
        let id: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        install_new(&profile.join(format!("settings.damaged-{id}.txt")), |out| out.write_all(bad))?;
    }
    if profile.join(".profile-version").try_exists()? {
        if let Some(previous) = previous { super::atomic_write(&profile.join(BACKUP), &previous)?; }
    }
    super::atomic_write(&primary, body.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        let root = std::env::temp_dir().join(format!("dabai-profile-{}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&root).unwrap(); root
    }

    #[test]
    fn jino_imports_previous_preferences_once_and_preserves_account_files() {
        let account = temp();
        let previous = account.join("WorkIsland.Daozai");
        let destination = account.join(DIRECTORY);
        fs::create_dir_all(&previous).unwrap();
        fs::write(previous.join("settings.txt"), b"skin=liquid\n").unwrap();
        fs::write(previous.join("ai-quota.json"), b"fixture").unwrap();
        import_dabai_preferences(&account, &destination).unwrap();
        assert_eq!(fs::read(destination.join("settings.txt")).unwrap(), b"skin=liquid\n");
        fs::write(destination.join("settings.txt"), b"skin=classic\n").unwrap();
        import_dabai_preferences(&account, &destination).unwrap();
        assert_eq!(fs::read(destination.join("settings.txt")).unwrap(), b"skin=classic\n");
        assert!(!destination.join("ai-quota.json").exists());
        assert_eq!(fs::read(previous.join("settings.txt")).unwrap(), b"skin=liquid\n");
        fs::remove_dir_all(account).unwrap();
    }

    #[test]
    fn upgrade_profile_recovers_all_old_data_without_overwriting_current_choices() {
        let test = temp(); let root = test.join("local").join(DIRECTORY);
        let legacy = test.join("old-dir").join(DIRECTORY);
        fs::create_dir_all(legacy.join("credentials")).unwrap();
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("settings.txt"), b"skin=frosted\n").unwrap();
        fs::write(legacy.join("settings.txt"), b"skin=liquid\n").unwrap();
        fs::write(legacy.join("ai-quota.json"), b"test accounts").unwrap();
        fs::write(legacy.join("credentials/test.slot"), b"test fixture").unwrap();
        std::thread::scope(|s| {
            for _ in 0..3 { s.spawn(|| prepare_at(&root, std::slice::from_ref(&legacy)).unwrap()); }
        });
        assert_eq!(fs::read(root.join("settings.txt")).unwrap(), b"skin=frosted\n");
        assert_eq!(fs::read(root.join("ai-quota.json")).unwrap(), b"test accounts");
        assert_eq!(fs::read(root.join("credentials/test.slot")).unwrap(), b"test fixture");
        assert!(legacy.join("credentials/test.slot").exists());
        fs::remove_file(root.join("ai-quota.json")).unwrap();
        prepare_at(&root, &[legacy]).unwrap();
        assert!(!root.join("ai-quota.json").exists());
        fs::remove_dir_all(test).unwrap();
    }

    #[test]
    fn upgrade_profile_uses_previous_settings_before_seeding_and_survives_partial_copy() {
        let test = temp(); let root = test.join("profile"); fs::create_dir(&root).unwrap();
        fs::write(root.join(BACKUP), b"pet=0\n").unwrap();
        let err = install_new(&root.join("settings.txt"), |f| { f.write_all(b"partial")?; Err(io::Error::other("interrupted")) });
        assert!(err.is_err()); assert!(!root.join("settings.txt").exists());
        prepare_at(&root, &[]).unwrap();
        assert_eq!(preferences(&root), vec![("pet".into(),"0".into())]);
        fs::write(root.join("settings.txt"), [0xff,0xfe]).unwrap();
        assert_eq!(preferences(&root), vec![("pet".into(),"0".into())]);
        assert_eq!(fs::read(root.join(BACKUP)).unwrap(), b"pet=0\n");
        fs::remove_dir_all(test).unwrap();
    }

    #[test]
    fn upgrade_profile_restores_real_choices_over_a_factory_seed_and_keeps_original() {
        let test = temp();
        let root = test.join("active"); let old = test.join("legacy");
        fs::create_dir_all(&root).unwrap(); fs::create_dir_all(&old).unwrap();
        fs::write(root.join("settings.txt"), DEFAULTS).unwrap();
        fs::write(old.join("settings.txt"), b"skin=liquid\n").unwrap();
        prepare_at(&root, &[old.clone()]).unwrap();
        assert_eq!(fs::read(root.join("settings.txt")).unwrap(), DEFAULTS);
        assert_eq!(preferences(&root), vec![("skin".into(), "liquid".into())]);
        save_preferences(&root, &[("skin".into(), "classic".into())]).unwrap();
        prepare_at(&root, &[old.clone()]).unwrap();
        assert_eq!(preferences(&root), vec![("skin".into(), "classic".into())]);
        assert_eq!(fs::read(old.join("settings.txt")).unwrap(), b"skin=liquid\n");
        fs::remove_dir_all(test).unwrap();
    }

    #[test]
    fn upgrade_profile_recovers_nested_choices_and_round_trips_unknown_keys() {
        let root = temp();
        let dabai = serde_json::json!({
            "quota":false,"home_enabled":false,"edge_delay":"obsolete",
            "toolbar":["Home",false,"Agent"],"next_feature":true,
            "payroll":{"monthly":7299.5,"start":"08:00","display":"obsolete","future_rate":18}
        });
        fs::write(root.join("settings.txt"),format!("skin=liquid\nshort_minutes=4\nfuture_key=setting=v1\ndabai={dabai}\n")).unwrap();
        prepare_at(&root, &[]).unwrap();
        let mut prefs = super::super::read_dabai_preferences(&dabai.to_string()).unwrap();
        assert!(!prefs.quota && !prefs.home_enabled);
        assert_eq!(prefs.payroll.monthly, 7299.5);
        assert_eq!(prefs.toolbar, ["Home", "Agent"]);
        assert_eq!(prefs.edge_delay, crate::dabai::Preferences::default().edge_delay);
        for enabled in [true, false] {
            prefs.home_enabled = enabled;
            save_preferences(&root, &[("skin".into(), "frosted".into()), ("rest_minutes".into(), "8".into()), ("dabai".into(), serde_json::to_string(&prefs).unwrap())]).unwrap();
            let durations: Vec<_> = preferences(&root).into_iter().filter(|(k, _)| k == "rest_minutes" || k == "short_minutes").collect();
            assert_eq!(durations.last().unwrap().1, "8");
            let entries: std::collections::HashMap<_, _> = preferences(&root).into_iter().collect();
            assert_eq!(entries["future_key"], "setting=v1");
            let data: serde_json::Value = serde_json::from_str(&entries["dabai"]).unwrap();
            assert_eq!(data["home_enabled"], enabled);
            assert_eq!(data["next_feature"], true);
            assert_eq!(data["payroll"]["future_rate"], 18);
            assert_eq!(data["payroll"]["start"], "08:00");
            assert!(data["payroll"]["display"].is_u64());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn upgrade_profile_refuses_unrecoverable_or_inaccessible_data_and_keeps_bad_bytes() {
        let root = temp(); let primary = root.join("settings.txt");
        let bad = [0xff, 0x01];
        fs::write(&primary, bad).unwrap();
        let update = &[("skin".into(), "frosted".into())];
        assert!(prepare_at(&root, &[]).is_err());
        assert!(save_preferences(&root, update).is_err());
        assert_eq!(fs::read(&primary).unwrap(), bad);
        fs::write(root.join(BACKUP), b"skin=liquid\n").unwrap();
        prepare_at(&root, &[]).unwrap();
        save_preferences(&root, update).unwrap();
        assert_eq!(fs::read(root.join(BACKUP)).unwrap(), b"skin=liquid\n");
        assert!(fs::read_dir(&root).unwrap().filter_map(Result::ok).any(|f| f.file_name().to_string_lossy().starts_with("settings.damaged-") && fs::read(f.path()).unwrap() == bad));
        fs::remove_file(&primary).unwrap(); fs::create_dir(&primary).unwrap();
        assert!(prepare_at(&root, &[]).is_err());
        assert!(save_preferences(&root, update).is_err());
        assert!(primary.is_dir());
        fs::remove_dir_all(root).unwrap();
    }
}
