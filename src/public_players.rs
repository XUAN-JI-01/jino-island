//! Public Windows media observations. A window caption supplies a title, never a clock.
use super::{MediaKind, NowPlaying};
use std::time::{Duration, Instant};

const PLAYERS: &[(&str, &[&str])] = &[
    (
        "cloudmusic.exe",
        &["网易云音乐", "NetEase Cloud Music", "CloudMusic"],
    ),
    ("KuGou.exe", &["酷狗音乐", "酷狗", "KuGou Music", "KuGou"]),
    (
        "KwMusic.exe",
        &["酷我音乐", "酷我音乐盒", "Kuwo Music", "KWMUSIC"],
    ),
    ("SodaMusic.exe", &["汽水音乐", "Soda Music", "SodaMusic"]),
    ("bodian_pc.exe", &["波点音乐", "Bodian Music", "BoDian"]),
];

pub(super) fn canonical(source: &str) -> Option<&'static str> {
    let id = source.trim();
    PLAYERS
        .iter()
        .find(|(exe, brands)| {
            exe.eq_ignore_ascii_case(id)
                || brands.iter().any(|brand| brand.eq_ignore_ascii_case(id))
        })
        .map(|(exe, _)| *exe)
}

pub(super) fn netease(source: &str) -> bool {
    canonical(source) == Some("cloudmusic.exe")
}

// CloudMusic keeps its ownerless browser host when minimized to the tray.
// Its notification icon and desktop lyric windows may repeat the title.
#[cfg(windows)]
fn eligible(hwnd: windows::Win32::Foundation::HWND, exe: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        if GetWindow(hwnd, GW_OWNER).is_ok() { return false; }
        let visible = IsWindowVisible(hwnd).as_bool();
        if !netease(exe) { return visible; }
        let mut buf = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut buf).max(0) as usize;
        let class = String::from_utf16_lossy(&buf[..n]);
        class == "OrpheusBrowserHost" || (visible && !matches!(class.as_str(), "icon" | "DesktopLyrics"))
    }
}

pub(super) fn label(source: &str) -> Option<&'static str> {
    let exe = canonical(source)?;
    PLAYERS
        .iter()
        .find(|(name, _)| *name == exe)?
        .1
        .first()
        .copied()
}

#[cfg(windows)]
pub(super) fn bring_to_front(source: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let Some(window) = player_window(source) else { return false };
    unsafe {
        if IsIconic(window).as_bool() || !IsWindowVisible(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        SetForegroundWindow(window).as_bool() || GetForegroundWindow() == window
    }
}

#[cfg(windows)]
pub(super) fn player_window(source: &str) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::{
        Foundation::{BOOL, HWND, LPARAM},
        UI::WindowsAndMessaging::*,
    };
    let exe = canonical(source)?;
    let pids = super::player_process::pids_named(exe);
    if pids.is_empty() { return None; }
    struct Target<'a> {
        exe: &'a str,
        pids: &'a [u32],
        window: Option<HWND>,
    }
    unsafe extern "system" fn locate(hwnd: HWND, arg: LPARAM) -> BOOL {
        let target = &mut *(arg.0 as *mut Target<'_>);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if target.pids.contains(&pid) && eligible(hwnd, target.exe) {
            target.window = Some(hwnd);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut target = Target {
        exe,
        pids: &pids,
        window: None,
    };
    unsafe {
        let _ = EnumWindows(
            Some(locate),
            LPARAM(std::ptr::addr_of_mut!(target) as isize),
        );
        target.window
    }
}

pub(super) fn song_caption(source: &str, title: &str) -> Option<String> {
    let brands = PLAYERS
        .iter()
        .find(|(exe, _)| exe.eq_ignore_ascii_case(source))?
        .1;
    let mut title = title.trim();
    if title.is_empty() || title.len() > 1024 || title.chars().any(char::is_control) {
        return None;
    }
    let is_brand = |part: &str| {
        brands
            .iter()
            .any(|brand| brand.eq_ignore_ascii_case(part.trim()))
    };
    let mut branded = false;
    for divider in [" - ", " – ", " — ", " | ", " · "] {
        if let Some((rest, brand)) = title.rsplit_once(divider) {
            if is_brand(brand) {
                title = rest.trim();
                branded = true;
                break;
            }
        }
        if let Some((brand, rest)) = title.split_once(divider) {
            if is_brand(brand) {
                title = rest.trim();
                branded = true;
                break;
            }
        }
    }
    if is_brand(title)
        || title.is_empty()
        || [
            "登录",
            "扫一扫",
            "设置",
            "歌词",
            "桌面歌词",
            "主页",
            "首页",
            "反馈",
            "升级",
            "更新",
            "通知",
            "settings",
            "login",
            "home",
            "desktop lyrics",
            "update",
            "preferences",
        ]
        .iter()
        .any(|word| title.eq_ignore_ascii_case(word))
    {
        return None;
    }
    // A plain arbitrary window title can be a dialog. Accept a player's branded caption,
    // or a track/artist pair, and retain its exact ordering rather than inventing credits.
    let pair = [" - ", " – ", " — ", " · "].iter().any(|d| {
        title
            .split_once(d)
            .is_some_and(|(a, b)| !a.trim().is_empty() && !b.trim().is_empty())
    });
    (branded || pair).then(|| title.to_owned())
}

#[derive(Default)]
pub(super) struct Captions {
    items: Vec<(&'static str, String)>,
    checked: Option<Instant>,
}
impl Captions {
    pub(super) fn refresh(&mut self) {
        if self
            .checked
            .is_some_and(|last| last.elapsed() < Duration::from_secs(if self.items.is_empty() { 3 } else { 1 }))
        {
            return;
        }
        self.checked = Some(Instant::now());
        self.items.clear();
        #[cfg(windows)]
        collect(&mut self.items);
    }
    pub(super) fn title(&self, source: &str) -> Option<&str> {
        let exe = canonical(source)?;
        self.items
            .iter()
            .find(|(candidate, _)| *candidate == exe)
            .map(|(_, title)| title.as_str())
    }
    pub(super) fn fallback(&self, previous: &str) -> Option<NowPlaying> {
        let existing = canonical(previous);
        let (exe, title) = self
            .items
            .iter()
            .find(|(exe, _)| Some(*exe) == existing)
            .or_else(|| self.items.first())?;
        let window_controls = netease(exe);
        let (title, artist) = if window_controls {
            crate::lyrics::split_title_artist(title)
        } else {
            None
        }.unwrap_or_else(|| (title.clone(), String::new()));
        Some(NowPlaying {
            source: (*exe).into(),
            title,
            artist,
            playback_type: MediaKind::Music,
            published: Some(super::Published { window_controls, ..Default::default() }),
            ..Default::default()
        })
    }
}

#[cfg(windows)]
fn collect(out: &mut Vec<(&'static str, String)>) {
    use windows::Win32::{
        Foundation::{BOOL, HWND, LPARAM},
        UI::WindowsAndMessaging::*,
    };
    // Resolve exactly the supported executable names with one process-list snapshot.
    // Unrelated window captions and process command lines are never requested.
    let sources = super::player_process::matching_pids(PLAYERS.iter().map(|(exe, _)| *exe));
    if sources.is_empty() {
        return;
    }
    struct Seen<'a> {
        ids: &'a [(u32, &'static str)],
        items: &'a mut Vec<(&'static str, String)>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> BOOL {
        let state = &mut *(param.0 as *mut Seen<'_>);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let Some((_, exe)) = state.ids.iter().find(|(candidate, _)| *candidate == pid) else {
            return BOOL(1);
        };
        if !eligible(hwnd, exe) || state.items.iter().any(|(found, _)| found == exe) {
            return BOOL(1);
        }
        let mut text = [0u16; 512];
        let count = GetWindowTextW(hwnd, &mut text);
        if count > 0 && (count as usize) < text.len() - 1 {
            if let Some(title) =
                song_caption(exe, &String::from_utf16_lossy(&text[..count as usize]))
            {
                state.items.push((exe, title));
            }
        }
        BOOL(1)
    }
    let mut seen = Seen {
        ids: &sources,
        items: out,
    };
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(std::ptr::addr_of_mut!(seen) as isize));
    }
}

pub(super) fn clock(
    position: i64,
    start: i64,
    end: i64,
    updated: i64,
    now: i64,
    playing: bool,
    rate: f64,
) -> Option<(f64, f64)> {
    const UNIT: f64 = 10_000_000.0;
    const EPOCH: i64 = 116444736000000000;
    let duration = end.checked_sub(start)?;
    let relative = position.checked_sub(start)?;
    if duration <= 0
        || relative < 0
        || relative > duration
        || updated <= EPOCH
        || (playing && (!rate.is_finite() || rate <= 0.0))
    {
        return None;
    }
    let age = now.checked_sub(updated)?;
    if age < -10_000_000 || (playing && age > 864_000_000_000) {
        return None;
    }
    let span = duration as f64 / UNIT;
    let elapsed = if playing {
        age.max(0) as f64 / UNIT * rate
    } else {
        0.0
    };
    Some(((relative as f64 / UNIT + elapsed).min(span), span))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn netease_tray_splits_credits_without_inventing_a_clock() {
        let captions = Captions {
            items: vec![("cloudmusic.exe", "清晨 - A/B".into())],
            ..Default::default()
        };
        let media = captions.fallback("CloudMusic").unwrap();
        assert_eq!((media.title.as_str(), media.artist.as_str()), ("清晨", "A/B"));
        assert!(media.published.unwrap().window_controls);
        assert!(!media.has_timeline() && !media.status_known() && !media.can_seek());
    }
    #[test]
    fn old_desktop_title_carries_no_guessed_status_or_timeline() {
        let captions = Captions {
            items: vec![("KwMusic.exe", "Song - Artist".into())],
            ..Default::default()
        };
        let media = captions.fallback("酷我音乐").unwrap();
        assert_eq!(media.title, "Song - Artist");
        assert!(media.is_music());
        assert!(!media.has_timeline() && !media.can_seek() && !media.status_known());
        for (exe, labels) in PLAYERS {
            assert_eq!(
                song_caption(exe, &format!("北海 - {}", labels[0])).as_deref(),
                Some("北海")
            );
            assert_eq!(
                song_caption(exe, "风声 - 乐团").as_deref(),
                Some("风声 - 乐团")
            );
            assert!(song_caption(exe, labels[0]).is_none());
            assert!(song_caption(exe, "设置").is_none());
        }
    }
    #[test]
    fn a_published_windows_clock_requires_position_range_and_event_time() {
        let t = 133_456_789_000_000_000;
        for row in [
            (0, 0, 0, t, t),
            (0, 0, 700, 0, t),
            (20, 30, 50, t, t),
            (60, 30, 50, t, t),
        ] {
            assert!(clock(row.0, row.1, row.2, row.3, row.4, true, 1.0).is_none());
        }
        assert_eq!(
            clock(20_000_000, 0, 1_000_000_000, t, t + 20_000_000, true, 1.5),
            Some((5.0, 100.0))
        );
        assert_eq!(
            clock(20_000_000, 0, 1_000_000_000, t, t + 20_000_000, false, 1.5),
            Some((2.0, 100.0))
        );
        assert_eq!(
            clock(25_000_000, 5_000_000, 1_005_000_000, t, t, false, 1.0),
            Some((2.0, 100.0))
        );
    }
}
