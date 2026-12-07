//! The shortcut is stored as text. Convert it to the exact Win32 virtual keys expected by the messenger.
#[derive(Debug, Default, Clone, Copy, Eq, PartialEq)]
pub enum WechatWakeMethod {
    #[default]
    Tray = 0,
    Shortcut = 1,
}
impl WechatWakeMethod {
    pub(super) fn key(self) -> &'static str {
        if self == Self::Shortcut {
            "shortcut"
        } else {
            "tray"
        }
    }
    pub(super) fn parse(value: &str) -> Self {
        match value {
            "shortcut" => Self::Shortcut,
            _ => Self::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) struct WechatWakeShortcut {
    pub(crate) key: u16,
    pub(crate) modifiers: u8,
}
impl WechatWakeShortcut {
    pub(crate) const ALT: u8 = 1;
    pub(crate) const CTRL: u8 = 2;
    pub(crate) const SHIFT: u8 = 4;
    fn virtual_key(name: &str) -> Option<u16> {
        if let [byte] = name.as_bytes() {
            if byte.is_ascii_alphanumeric() {
                return Some(u16::from(byte.to_ascii_uppercase()));
            }
        }
        let number = name
            .strip_prefix('F')
            .or_else(|| name.strip_prefix('f'))?
            .parse::<u16>()
            .ok()?;
        (1..=12).contains(&number).then(|| 0x70 + number - 1)
    }
    pub(crate) fn parse(value: &str) -> Option<Self> {
        let (mut base, primary) = value.rsplit_once(['+', '＋'])?;
        let key = Self::virtual_key(primary.trim())?;
        base = base.trim();
        let supported = [
            ("Alt", Self::ALT),
            ("Ctrl", Self::CTRL),
            ("Control", Self::CTRL),
            ("Shift", Self::SHIFT),
        ];
        let modifiers = base.split(['+', '＋']).try_fold(0, |bits, token| {
            let (_, mask) = supported
                .iter()
                .find(|(label, _)| token.trim().eq_ignore_ascii_case(label))?;
            (bits & *mask == 0).then_some(bits | *mask)
        })?;
        if key == 0x73 && modifiers & Self::ALT != 0 {
            return None;
        }
        Some(Self { key, modifiers })
    }
}
