use serde_json::Value;
use std::{
    fs::{self, DirEntry, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

/// Process name, registered link scheme and per-user extension directory.
pub(super) const EDITORS: &[(&str, &str, &str)] = &[
    ("code", "vscode", ".vscode"),
    ("code - insiders", "vscode-insiders", ".vscode-insiders"),
    ("cursor", "cursor", ".cursor"),
    ("windsurf", "windsurf", ".windsurf"),
    ("vscodium", "vscodium", ".vscode-oss"),
    ("trae", "trae", ".trae"),
    ("kiro", "kiro", ".kiro"),
];

pub(super) fn is_session_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn entries(dir: &Path) -> impl Iterator<Item = DirEntry> {
    fs::read_dir(dir).into_iter().flatten().flatten()
}

fn read_metadata(path: &Path) -> Option<Value> {
    const LIMIT: u64 = 1024 * 1024;
    let file = File::open(path).ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || info.len() > LIMIT {
        return None;
    }
    let mut bytes = Vec::with_capacity(info.len() as usize);
    file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

pub(super) fn extension_installed_with(dir: &Path, extension: &str) -> bool {
    let disabled = read_metadata(&dir.join(".obsolete")).unwrap_or(Value::Null);
    let prefix = format!("{}-", extension.to_ascii_lowercase());
    entries(dir).any(|item| {
        let name = item.file_name();
        let Some(name) = name.to_str() else {
            return false;
        };
        let normalized = name.to_ascii_lowercase();
        let versioned = normalized
            .strip_prefix(&prefix)
            .and_then(|version| version.as_bytes().first())
            .is_some_and(u8::is_ascii_digit);
        versioned
            && disabled.get(name).and_then(Value::as_bool) != Some(true)
            && item.path().is_dir()
    })
}

pub(super) fn claude_desktop_roots() -> Vec<PathBuf> {
    let mut roots: Vec<_> = std::env::var_os("APPDATA")
        .map(|dir| PathBuf::from(dir).join("Claude"))
        .into_iter()
        .collect();
    if let Some(dir) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        roots.extend(entries(&dir.join("Claude-Data")).map(|item| item.path()));
        roots.extend(
            entries(&dir.join("Packages"))
                .filter(|item| {
                    item.file_name()
                        .to_str()
                        .is_some_and(|name| name.starts_with("Claude_"))
                })
                .map(|item| {
                    item.path()
                        .join("LocalCache")
                        .join("Roaming")
                        .join("Claude")
                }),
        );
    }
    roots
}

pub(super) fn claude_entrypoint(config: &Path, id: &str) -> Option<String> {
    if !is_session_id(id) {
        return None;
    }
    let filename = format!("{id}.jsonl");
    entries(&config.join("projects")).find_map(|project| {
        const WINDOW: u64 = 64 * 1024;
        let mut file = File::open(project.path().join(&filename)).ok()?;
        let info = file.metadata().ok()?;
        if !info.is_file() {
            return None;
        }
        file.seek(SeekFrom::Start(info.len().saturating_sub(WINDOW)))
            .ok()?;
        let mut tail = Vec::new();
        file.take(WINDOW).read_to_end(&mut tail).ok()?;
        tail.rsplit(|byte| *byte == b'\n').find_map(|line| {
            let record: Value = serde_json::from_slice(line).ok()?;
            record.get("entrypoint")?.as_str().map(str::to_owned)
        })
    })
}

pub(super) fn desktop_session_id(root: &Path, id: &str) -> Option<String> {
    if !is_session_id(id) {
        return None;
    }
    let accounts = root.join("claude-code-sessions");
    let metadata = entries(&accounts)
        .flat_map(|account| entries(&account.path()))
        .flat_map(|organization| entries(&organization.path()));
    let mut latest: Option<(i64, String)> = None;
    for item in metadata {
        let path = item.path();
        let matching_file = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            && path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|name| name.starts_with("local_"));
        if !matching_file {
            continue;
        }
        let Some(record) = read_metadata(&path) else {
            continue;
        };
        if record["isArchived"] == true
            || !["cliSessionId", "lastAssistantCliSessionId"]
                .iter()
                .any(|key| record[*key].as_str() == Some(id))
        {
            continue;
        }
        let Some(local) = record["sessionId"].as_str() else {
            continue;
        };
        let valid = local.strip_prefix("local_").is_some_and(|tail| {
            (1..=64).contains(&tail.len())
                && tail.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        });
        let timestamp = record["lastActivityAt"].as_i64().unwrap_or(0);
        if valid
            && latest
                .as_ref()
                .is_none_or(|(previous, _)| timestamp > *previous)
        {
            latest = Some((timestamp, local.to_owned()));
        }
    }
    latest.map(|(_, id)| id)
}

#[cfg(test)]
mod tests {
    use super::is_session_id;

    #[test]
    fn identifiers_are_safe_inside_a_filename_and_a_client_link() {
        for id in ["session_A-7", "a", &"b".repeat(128)] {
            assert!(is_session_id(id));
        }
        for id in [
            "",
            "../old",
            r"..\old",
            "chat?other=1",
            "C:other",
            "a%2fz",
            &"a".repeat(129),
        ] {
            assert!(!is_session_id(id));
        }
    }
}
