//! Seed a new private workspace before any app workers or UI contexts can exist.
use std::{
    fs, io,
    path::PathBuf,
    process,
    time::{SystemTime, UNIX_EPOCH},
};

pub(crate) struct Profile {
    directory: PathBuf,
    base: PathBuf,
    pub drop_file: PathBuf,
}

impl Profile {
    pub(crate) fn create() -> io::Result<Self> {
        let base = fs::canonicalize(std::env::temp_dir())?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let mut nonce = 0u64;
        let directory = loop {
            let candidate = base.join(format!("dabai-record-{}-{stamp}-{nonce}", process::id()));
            match fs::create_dir(&candidate) {
                Ok(()) => break candidate,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => nonce += 1,
                Err(e) => return Err(e),
            }
        };
        let files = directory.join("samples");
        let store = directory.join("app");
        let profile = Self {
            drop_file: files.join("会议记录.md"),
            directory,
            base,
        };
        fs::create_dir(&store)?;
        fs::create_dir(&files)?;
        let mut shelf = String::new();
        for (name, contents) in [
            ("设计说明.md", "测试项目的设计要点。\n"),
            ("本周任务.txt", "校对示例图标\n"),
            ("主题颜色.csv", "name,colour\nmint,#63e0bc\n"),
        ] {
            let file = files.join(name);
            fs::write(&file, contents)?;
            shelf.push_str(&file.to_string_lossy());
            shelf.push('\n');
        }
        let directory = files.join("参考素材");
        fs::create_dir(&directory)?;
        shelf.push_str(&directory.to_string_lossy());
        shelf.push('\n');
        fs::write(store.join("shelf.txt"), shelf)?;
        fs::write(&profile.drop_file, "# 演示记录\n确认交互细节。\n")?;
        fs::write(
            store.join("todo.txt"),
            "o|-|整理桌面素材\nx|2026-10-28|确认本周日程\n",
        )?;
        fs::write(
            store.join("water.txt"),
            "bottle=2000\ngoal=2000\nstart=2026-10-28\n",
        )?;
        let hours = (0..24)
            .map(|h| {
                match h {
                    9 => 250,
                    11 => 300,
                    13 => 200,
                    _ => 0,
                }
                .to_string()
            })
            .collect::<Vec<_>>()
            .join(",");
        fs::write(
            store.join("water-extra.txt"),
            format!("drunk=750\nrefills=0\nremind=1\nhours={hours}\n"),
        )?;
        // Preserve this redirection in the exporter before App::new reads preferences.
        let prefs = serde_json::json!({"local_activity":false,"privacy_lights":false,"agent_sound":false,
            "jimeng_enabled":false,"check_releases":false,"inbox_qq":true});
        let defaults = include_str!("../../../assets/capsule-defaults.txt");
        fs::write(store.join("settings.txt"),format!(
            "{defaults}\npet=1\nminimal=0\nsettings_theme=dark\nread_notifications=1\nsystem_notify=0\ndabai={prefs}\n"))?;
        std::env::set_var("DAOZAI_DATA_DIR", store);
        let home = profile.directory.join("profile");
        fs::create_dir(&home)?;
        for key in [
            "USERPROFILE",
            "HOME",
            "APPDATA",
            "LOCALAPPDATA",
            "CODEX_HOME",
            "CLAUDE_CONFIG_DIR",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
        ] {
            std::env::set_var(key, &home);
        }
        Ok(profile)
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        if let Ok(path) = fs::canonicalize(&self.directory) {
            if path == self.directory && path.parent() == Some(self.base.as_path()) {
                let _ = fs::remove_dir_all(path);
            }
        }
    }
}
