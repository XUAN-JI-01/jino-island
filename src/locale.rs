//! Shared UI language. The tray and the island read the same selection.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum Language {
    #[default]
    Chinese,
    English,
}
impl Language {
    pub(crate) fn key(self) -> &'static str {
        if self == Self::English {
            "en"
        } else {
            "zh-CN"
        }
    }
    pub(crate) fn parse(code: &str) -> Self {
        if code == "en" {
            Self::English
        } else {
            Self::Chinese
        }
    }
}
#[cfg(not(test))]
mod selection {
    use super::Language;
    use std::sync::atomic::{AtomicBool, Ordering};
    static USE_EN: AtomicBool = AtomicBool::new(false);
    pub fn set(value: Language) {
        USE_EN.store(matches!(value, Language::English), Ordering::Relaxed);
    }
    pub fn is_english() -> bool {
        USE_EN.load(Ordering::Relaxed)
    }
}
#[cfg(test)]
mod selection {
    use super::Language;
    use std::cell::Cell;
    thread_local!(
        static CURRENT: Cell<Language> = const { Cell::new(Language::Chinese) };
    );
    pub fn set(value: Language) {
        CURRENT.set(value);
    }
    pub fn is_english() -> bool {
        matches!(CURRENT.get(), Language::English)
    }
}
pub use selection::{is_english, set};
#[doc(hidden)]
pub fn wording(zh: &'static str, en: &'static str) -> &'static str {
    if is_english() {
        en
    } else {
        zh
    }
}
#[macro_export]
macro_rules! tr {
    ($zh:literal,$en:literal $(,)?)=>{$crate::locale::wording($zh,$en)};
    ($zh:literal,$en:literal;$($arg:tt)*)=>{
        match $crate::locale::is_english() {
            true=>format!($en,$($arg)*),false=>format!($zh,$($arg)*),
        }
    };
}
