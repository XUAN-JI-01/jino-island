//! Storage for daily hydration and the file shelf. Both can upgrade earlier text files in place.
use super::{atomic_write, config_dir, kv_lines};
use std::{
    collections::HashSet,
    fmt::Write,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

const PREFERENCES: &str = "water.txt";
const JOURNAL: &str = "water-extra.txt";
const SHELF: &str = "shelf.txt";
const INITIAL_ML: u32 = 2_000;

/// Avoid rewriting unchanged records. The memory needed to compare a shelf with
/// thousands of entries stays bounded, even when the user saves it repeatedly.
fn matches_disk(path: &Path, bytes: &[u8]) -> io::Result<bool> {
    let mut file = fs::File::open(path)?;
    if file.metadata()?.len() != bytes.len() as u64 {
        return Ok(false);
    }
    let mut buffer = [0; 1024];
    for chunk in bytes.chunks(buffer.len()) {
        let current = &mut buffer[..chunk.len()];
        file.read_exact(current)?;
        if chunk != current {
            return Ok(false);
        }
    }
    Ok(true)
}

fn commit(root: &Path, name: &str, body: &str) -> io::Result<()> {
    let path = root.join(name);
    if matches_disk(&path, body.as_bytes()).unwrap_or(false) {
        return Ok(());
    }
    fs::create_dir_all(root)?;
    atomic_write(&path, body.as_bytes())
}

#[derive(Clone, Debug)]
pub struct Water {
    /// The date of the counters. Older files record this date only in preferences.
    pub start_day: String,
    pub hours: [u32; 24],
    pub drunk_ml: u32,
    pub refills: u32,
    pub bottle_ml: u32,
    pub goal_ml: u32,
    pub remind: bool,
}

impl Default for Water {
    fn default() -> Self {
        Self {
            hours: [0; 24],
            start_day: String::new(),
            drunk_ml: 0,
            refills: 0,
            bottle_ml: INITIAL_ML,
            goal_ml: INITIAL_ML,
            remind: true,
        }
    }
}

impl Water {
    pub fn load(today: &str) -> Self {
        Self::load_at(&config_dir(), today)
    }

    fn load_at(root: &Path, today: &str) -> Self {
        let mut record = Self::default();
        let preferences = fs::read_to_string(root.join(PREFERENCES)).unwrap_or_default();
        for (key, value) in kv_lines(&preferences) {
            match key {
                // Early releases wrote bottle size as a decimal.
                "bottle" => {
                    record.bottle_ml = value
                        .parse::<f32>()
                        .map(|v| v as u32)
                        .unwrap_or(INITIAL_ML)
                        .clamp(50, 6_000)
                }
                "goal" => record.goal_ml = value.parse().unwrap_or(INITIAL_ML).clamp(500, 6_000),
                "start" => value.clone_into(&mut record.start_day),
                _ => {}
            }
        }
        let journal = fs::read_to_string(root.join(JOURNAL)).unwrap_or_default();
        let mut date = None;
        for (key, value) in kv_lines(&journal) {
            match key {
                "day" => date = Some(value),
                "remind" => record.remind = value != "0",
                "hours" => {
                    for (hour, qty) in value.split(',').take(24).enumerate() {
                        record.hours[hour] = qty.trim().parse().unwrap_or_default();
                    }
                }
                "drunk" => record.drunk_ml = value.parse().unwrap_or_default(),
                "refills" => record.refills = value.parse().unwrap_or_default(),
                _ => {}
            }
        }
        let current = date.unwrap_or(&record.start_day) == today;
        if !current {
            record.hours = [0; 24];
            record.drunk_ml = 0;
            record.refills = 0;
        }
        if !current || record.start_day != today {
            today.clone_into(&mut record.start_day);
            let _ = record.persist(root);
        }
        record
    }

    fn persist(&self, root: &Path) -> io::Result<()> {
        let mut journal = String::with_capacity(165);
        let _ = write!(
            journal,
            "day={}\ndrunk={}\nrefills={}\nremind={}\nhours=",
            self.start_day,
            self.drunk_ml,
            self.refills,
            u8::from(self.remind)
        );
        for (h, qty) in self.hours.iter().enumerate() {
            if h > 0 {
                journal.push(',');
            }
            let _ = write!(journal, "{qty}");
        }
        journal.push('\n');
        // Write the dated counters first. Rollover can then recover if the second
        // file is interrupted or a previous release still holds it open.
        commit(root, JOURNAL, &journal)?;
        let preferences = format!(
            "bottle={}\ngoal={}\nstart={}\n",
            self.bottle_ml, self.goal_ml, self.start_day
        );
        commit(root, PREFERENCES, &preferences)
    }

    pub fn save(&self) {
        let _ = self.persist(&config_dir());
    }
    pub fn drink(&mut self, ml: u32, hour: usize) {
        let limit = ml.max(self.goal_ml).saturating_mul(4);
        let previous = self.drunk_ml;
        self.drunk_ml = previous.saturating_add(ml).min(limit);
        let bucket = &mut self.hours[hour.min(23)];
        *bucket = bucket.saturating_add(self.drunk_ml.saturating_sub(previous));
        self.save();
    }
    pub fn percent(&self) -> f32 {
        match self.goal_ml {
            0 => 0.,
            target => (self.drunk_ml.min(target) as f32 / target as f32) * 100.,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Shelf {
    pub items: Vec<PathBuf>,
}

impl Shelf {
    pub fn load() -> Self {
        let text = fs::read_to_string(config_dir().join(SHELF)).unwrap_or_default();
        let mut seen = HashSet::new();
        let items = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(Path::new)
            .filter(|path| seen.insert(*path))
            .map(Path::to_owned)
            .collect();
        Self { items }
    }
    fn persist<'a>(entries: impl IntoIterator<Item = &'a Path>) -> io::Result<()> {
        let mut text = String::new();
        for entry in entries {
            let _ = writeln!(text, "{}", entry.display());
        }
        commit(&config_dir(), SHELF, &text)
    }
    pub fn save(&self) {
        let _ = Self::persist(self.items.iter().map(PathBuf::as_path));
    }
    pub fn add(&mut self, src: &Path) -> io::Result<()> {
        if !src.try_exists()? {
            return Err(io::Error::new(io::ErrorKind::NotFound, "文件不存在"));
        }
        if self.items.iter().any(|entry| entry == src) {
            return Ok(());
        }
        Self::persist(self.items.iter().map(PathBuf::as_path).chain(Some(src)))?;
        self.items.push(src.to_owned());
        Ok(())
    }
    pub fn remove(&mut self, path: &Path) {
        if !self.items.iter().any(|entry| entry == path) {
            return;
        }
        let rest = self
            .items
            .iter()
            .map(PathBuf::as_path)
            .filter(|entry| *entry != path);
        if Self::persist(rest).is_ok() {
            self.items.retain(|entry| entry != path);
        }
    }
    pub fn clear(&mut self) {
        if !self.items.is_empty() && Self::persist([]).is_ok() {
            self.items.clear();
        }
    }
}

pub fn human_size(bytes: u64) -> String {
    let unit = [(1 << 30, "GB"), (1 << 20, "MB"), (1 << 10, "KB")]
        .into_iter()
        .find(|(step, _)| bytes >= *step);
    match unit {
        Some((step, name)) => format!("{:.1} {name}", bytes as f64 / step as f64),
        None => format!("{bytes} B"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeat_save_skips_disk_replacement_and_same_size_changes_are_written() {
        let root = std::env::temp_dir().join(format!("dabai-record-dedup-{}", std::process::id()));
        commit(&root, "sample", "first").unwrap();
        let path = root.join("sample");
        let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        let stamp = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        file.set_modified(stamp).unwrap();
        drop(file);
        let before = fs::metadata(&path).unwrap().modified().unwrap();
        commit(&root, "sample", "first").unwrap();
        assert_eq!(before, fs::metadata(&path).unwrap().modified().unwrap());
        commit(&root, "sample", "other").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "other");
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn undated_legacy_journal_uses_the_preferences_date_and_keeps_reminder_choice() {
        let root = std::env::temp_dir().join(format!("dabai-undated-water-{}", std::process::id()));
        commit(
            &root,
            PREFERENCES,
            "bottle=750.5\ngoal=2500\nstart=2026-12-03\n",
        )
        .unwrap();
        commit(
            &root,
            JOURNAL,
            "hours=24,76\ndrunk=100\nrefills=2\nremind=0\n",
        )
        .unwrap();
        let today = Water::load_at(&root, "2026-12-03");
        assert_eq!(
            (
                today.bottle_ml,
                today.goal_ml,
                today.drunk_ml,
                today.refills
            ),
            (750, 2500, 100, 2)
        );
        assert_eq!(&today.hours[..2], &[24, 76]);
        let tomorrow = Water::load_at(&root, "2026-12-04");
        assert!(!tomorrow.remind);
        assert_eq!(
            (tomorrow.drunk_ml, tomorrow.refills, tomorrow.hours),
            (0, 0, [0; 24])
        );
        for name in [PREFERENCES, JOURNAL] {
            fs::remove_file(root.join(name)).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn interrupted_midnight_write_uses_the_date_of_the_counters() {
        let root =
            std::env::temp_dir().join(format!("dabai-water-rollover-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("water.txt"),
            "bottle=2000\ngoal=1500\nstart=2026-12-03\n",
        )
        .unwrap();
        fs::write(
            root.join("water-extra.txt"),
            "day=2026-12-04\ndrunk=125\nremind=0\nhours=125\n",
        )
        .unwrap();
        let today = Water::load_at(&root, "2026-12-04");
        assert_eq!(
            (today.drunk_ml, today.hours[0], today.remind, today.goal_ml),
            (125, 125, false, 1500)
        );
        fs::write(
            root.join("water-extra.txt"),
            "day=2026-12-03\ndrunk=1500\nremind=0\n",
        )
        .unwrap();
        assert_eq!(Water::load_at(&root, "2026-12-04").drunk_ml, 0);
        for name in ["water.txt", "water-extra.txt"] {
            fs::remove_file(root.join(name)).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }
}
