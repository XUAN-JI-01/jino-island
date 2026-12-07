//! Local text history. Windows entries flagged as sensitive never reach this store.
use serde::{
    de::{SeqAccess, Visitor},
    Deserializer,
};
use std::{
    fmt,
    io::Read,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
};
pub const MAX_PINNED: usize = 20;
pub const MAX_RECENT: usize = 30;
pub const MAX_CHARS: usize = 20_000;
const MAX_FILE: usize = (MAX_PINNED + MAX_RECENT) * (MAX_CHARS * 6 + 512) + 2;

#[derive(serde::Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    pub text: String,
    pub at: String,
    pub pinned: bool,
}
#[derive(Default, Debug)]
pub struct History {
    pub items: Vec<Clip>,
    pub version: u64,
    path: Option<PathBuf>,
}
fn fits(text: &str) -> bool {
    !text.trim().is_empty() && text.chars().nth(MAX_CHARS).is_none()
}
struct Stored;
impl<'de> Visitor<'de> for Stored {
    type Value = Vec<Clip>;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an array of saved clipboard entries")
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut rows: S) -> Result<Vec<Clip>, S::Error> {
        let mut entries = Vec::new();
        while entries.len() < MAX_PINNED + MAX_RECENT {
            let Some(row) = rows.next_element::<serde_json::Value>()? else {
                return Ok(entries);
            };
            let serde_json::Value::Object(mut map) = row else {
                continue;
            };
            let Some(serde_json::Value::String(text)) = map.remove("text") else {
                continue;
            };
            if !fits(&text) {
                continue;
            }
            let at = match map.remove("at") {
                Some(serde_json::Value::String(at)) => at,
                _ => String::new(),
            };
            let pinned = map.get("pinned").and_then(|v| v.as_bool()).unwrap_or(true);
            entries.push(Clip { text, at, pinned });
        }
        while rows.next_element::<serde::de::IgnoredAny>()?.is_some() {}
        Ok(entries)
    }
}
impl History {
    pub fn push(&mut self, text: &str, at: &str) -> bool {
        if !fits(text) || self.items.first().is_some_and(|v| v.text == text) {
            return false;
        }
        let item = if let Some(i) = self.items.iter().position(|v| v.text == text) {
            let mut prior = self.items.remove(i);
            prior.at.clear();
            prior.at.push_str(at);
            prior
        } else {
            Clip {
                text: text.into(),
                at: at.into(),
                pinned: false,
            }
        };
        self.items.insert(0, item);
        let mut recent_slots = 0..MAX_RECENT;
        self.items
            .retain(|item| item.pinned || recent_slots.next().is_some());
        self.changed();
        true
    }
    pub fn remove(&mut self, index: usize) {
        if index < self.items.len() {
            self.items.remove(index);
            self.changed();
        }
    }
    pub fn clear_recent(&mut self) {
        self.items.retain(|v| v.pinned);
        self.changed();
    }
    pub fn toggle_pin(&mut self, index: usize) -> bool {
        let Some(value) = self.items.get(index).map(|v| !v.pinned) else {
            return false;
        };
        if value && self.items.iter().filter(|v| v.pinned).count() >= MAX_PINNED {
            return false;
        }
        self.items[index].pinned = value;
        self.changed();
        true
    }
    fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec(&self.items).expect("string and boolean history fields are serializable")
    }
    pub fn from_json(raw: &[u8]) -> Self {
        if raw.len() > MAX_FILE {
            return Self::default();
        }
        let mut parser = serde_json::Deserializer::from_slice(raw);
        match parser.deserialize_seq(Stored) {
            Ok(items) if parser.end().is_ok() => Self {
                items,
                ..Default::default()
            },
            _ => Self::default(),
        }
    }
    pub fn load() -> Self {
        Self::load_from(crate::model::config_dir().join("clipboard.json"))
    }
    fn load_from(path: PathBuf) -> Self {
        let mut bytes = Vec::new();
        let read = std::fs::File::open(&path)
            .and_then(|f| f.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes));
        let mut history = if read.is_ok() {
            Self::from_json(&bytes)
        } else {
            Self::default()
        };
        history.path = Some(path);
        history
    }
    fn changed(&mut self) {
        self.version = self.version.wrapping_add(1);
        if let Some(path) = &self.path {
            if let Some(dir) = path.parent() {
                if std::fs::create_dir_all(dir).is_ok() {
                    let _ = crate::model::atomic_write(path, &self.to_json());
                }
            }
        }
    }
}

#[derive(Clone)]
pub struct Shared {
    pub history: Arc<Mutex<History>>,
    pub enabled: Arc<AtomicBool>,
}
impl Shared {
    pub fn new(enabled: bool) -> Self {
        Self {
            history: Arc::new(Mutex::new(History::load())),
            enabled: Arc::new(AtomicBool::new(enabled)),
        }
    }
    pub fn lock(&self) -> MutexGuard<'_, History> {
        self.history.lock().unwrap_or_else(|p| p.into_inner())
    }
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }
    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Release);
    }
    fn record_update(&self, text: &str, own: bool) -> bool {
        !own && self.record(text)
    }
    pub fn record(&self, text: &str) -> bool {
        if !self.is_enabled() {
            return false;
        }
        let mut items = self.lock();
        self.is_enabled() && items.push(text, &chrono::Local::now().format("%H:%M").to_string())
    }
}
impl Default for Shared {
    fn default() -> Self {
        Self::new(true)
    }
}
pub fn preview(text: &str) -> String {
    let mut out = String::new();
    for part in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(part);
    }
    out
}
#[cfg(windows)]
mod win;
#[cfg(windows)]
const HISTORY_COPY_FORMAT: &str = "Daozai.ClipboardHistoryCopy";
#[cfg(windows)]
pub fn copy_history(text: &str) -> bool {
    let Some(marker) = clipboard_win::register_format(HISTORY_COPY_FORMAT) else {
        return false;
    };
    let Ok(_guard) = clipboard_win::Clipboard::new_attempts(10) else {
        return false;
    };
    clipboard_win::raw::set_string(text)
        .and_then(|()| clipboard_win::raw::set_without_clear(marker.get(), &[1]))
        .is_ok()
}
pub struct Watcher {
    #[cfg(windows)]
    stop: Arc<win::Stop>,
}
#[cfg(windows)]
impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.request();
    }
}
#[cfg(windows)]
pub fn watch(shared: Shared, repaint: impl Fn() + Send + 'static) -> Option<Watcher> {
    let stop: Arc<win::Stop> = Default::default();
    let worker = Arc::clone(&stop);
    std::thread::Builder::new()
        .name("capsule-clipboard".into())
        .spawn(move || {
            let _ = win::run(shared, Box::new(repaint), &worker);
        })
        .ok()?;
    Some(Watcher { stop })
}
#[cfg(not(windows))]
pub fn watch(_shared: Shared, _repaint: impl Fn() + Send + 'static) -> Option<Watcher> {
    Some(Watcher {})
}
#[cfg(test)]
mod tests;
