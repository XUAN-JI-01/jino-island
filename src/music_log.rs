//! Local compatibility diagnostics for media sessions and player executables.
use std::{
    collections::VecDeque,
    sync::{LazyLock, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

pub(crate) fn player_exe(source: &str) -> Option<&'static str> {
    const APPS: &[(&str, &[&str])] = &[
        ("KuGou.exe", &["kugou", "kugou.exe"]),
        (
            "QQMusic.exe",
            &["qqmusic.exe", "qqmusic", "tencent.qqmusic"],
        ),
        ("SodaMusic.exe", &["汽水音乐", "sodamusic.exe"]),
        ("Spotify.exe", &["spotify", "spotify.exe"]),
        ("cloudmusic.exe", &["cloudmusic.exe"]),
        ("kwmusic.exe", &["kwmusic.exe"]),
        ("bodian_pc.exe", &["bodian_pc.exe"]),
    ];
    APPS.iter()
        .find(|(_, ids)| ids.iter().any(|id| source.eq_ignore_ascii_case(id)))
        .map(|(exe, _)| *exe)
        .or_else(|| super::apple_music::is_source(source).then_some("AppleMusic.exe"))
}

fn changed(topic: &str, current: &str) -> bool {
    // A new process ID or driver failure can introduce another category; cap the local cache.
    static LAST: LazyLock<Mutex<VecDeque<(String, String)>>> = LazyLock::new(Default::default);
    let mut entries = LAST.lock().unwrap_or_else(|poison| poison.into_inner());
    if let Some((_, value)) = entries.iter_mut().find(|(key, _)| key == topic) {
        if value == current {
            return false;
        }
        current.clone_into(value);
    } else {
        if entries.len() >= 128 {
            entries.pop_front();
        }
        entries.push_back((topic.into(), current.into()));
    }
    true
}

pub(super) fn append(filename: &str, text: &str) {
    if cfg!(test) {
        return;
    }
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    crate::resources::append_log(
        &crate::model::config_dir().join("diagnostics"),
        filename,
        &format!("{time} {}", text.replace(['\r', '\n'], " ")),
    );
}

pub(crate) fn state(topic: &str, current: &str) {
    if changed(topic, current) {
        append("lyrics.log", &format!("{topic} → {current}"));
    }
}

pub(crate) fn file_version(path: &str) -> String {
    use windows::{
        core::{w, HSTRING},
        Win32::Storage::FileSystem::{
            GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
        },
    };
    fn read(path: &HSTRING) -> Option<[u32; 4]> {
        unsafe {
            let length = GetFileVersionInfoSizeW(path, None);
            if !(1..=1_048_576).contains(&length) {
                return None;
            }
            let mut blob = vec![0u8; length as usize];
            GetFileVersionInfoW(path, 0, length, blob.as_mut_ptr().cast()).ok()?;
            let mut start = std::ptr::null_mut();
            let mut count = 0;
            if !VerQueryValueW(blob.as_ptr().cast(), w!("\\"), &mut start, &mut count).as_bool()
                || start.is_null()
                || (count as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
            {
                return None;
            }
            let data = std::ptr::read_unaligned(start.cast::<VS_FIXEDFILEINFO>());
            if data.dwSignature != 0xFEEF04BD {
                return None;
            }
            let (hi, lo) = (data.dwFileVersionMS, data.dwFileVersionLS);
            Some([hi >> 16, hi & 0xffff, lo >> 16, lo & 0xffff])
        }
    }
    read(&HSTRING::from(path))
        .map(|[a, b, c, d]| format!("{a}.{b}.{c}.{d}"))
        .unwrap_or_else(|| "未知".into())
}

pub(crate) fn player(source: &str) {
    // Resample on a source change. Unknown sources do not cause a process enumeration.
    if !changed("active-media-source", source) {
        return;
    }
    let Some(exe) = player_exe(source) else {
        return;
    };
    let Some((pid, path)) = super::player_process::pids_named(exe)
        .into_iter()
        .find_map(|pid| super::player_process::image_path(pid).map(|path| (pid, path)))
    else {
        return;
    };
    let version = file_version(&path);
    if changed(&format!("{exe}/{pid}"), &version) {
        append(
            "lyrics.log",
            &format!("播放器 · {source} → {exe} 版本{version}"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn states_are_written_only_when_they_change() {
        assert!(changed("测试主题", "已读取"));
        assert!(!changed("测试主题", "已读取"));
        assert!(changed("测试主题", "组件版本不匹配"));
        assert!(changed("测试主题", "已读取"));
        assert!(changed("另一主题", "已读取"));
    }
    #[test]
    fn known_sources_map_to_player_executables() {
        assert_eq!(player_exe("kugou"), Some("KuGou.exe"));
        assert_eq!(player_exe("汽水音乐"), Some("SodaMusic.exe"));
        assert_eq!(player_exe("CloudMusic.exe"), Some("cloudmusic.exe"));
        assert_eq!(player_exe("chrome.exe"), None);
    }
    #[test]
    fn reads_the_version_of_a_system_file() {
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let version = file_version(&format!(r"{system}\System32\kernel32.dll"));
        assert!(
            version.split('.').count() == 4
                && version.split('.').all(|part| part.parse::<u32>().is_ok()),
            "{version}"
        );
        assert_eq!(file_version(r"C:\不存在\nothing.dll"), "未知");
    }
}
