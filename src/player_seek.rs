//! Seek in a published accessibility control when the media session lacks transport support.
use windows::{
    core::{Interface, VARIANT},
    Win32::{
        Foundation::{BOOL, HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::Gdi::ScreenToClient,
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::{
            Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::IsWindowEnabled,
            WindowsAndMessaging::*,
        },
    },
};

use super::player_process;

pub(super) fn seconds(label: &str) -> Option<f64> {
    let mut parts = label.trim().rsplit(':');
    let parse = |part: &str| {
        (!part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| part.parse::<u32>().ok())
            .flatten()
            .map(f64::from)
    };
    let ss = parse(parts.next()?)?;
    let mm = parse(parts.next()?)?;
    let hh = match parts.next() {
        Some(hours) if mm < 60.0 => parse(hours)?,
        Some(_) => return None,
        None => 0.0,
    };
    (ss < 60.0 && parts.next().is_none()).then_some(3600.0 * hh + 60.0 * mm + ss)
}

fn point(bounds: RECT, position: f64, duration: f64, inset: f64) -> Option<POINT> {
    if !duration.is_finite()
        || duration <= 0.0
        || !(0.0..=duration).contains(&position)
        || !inset.is_finite()
        || inset < 0.0
        || bounds.bottom <= bounds.top
    {
        return None;
    }
    let width = f64::from(bounds.right) - f64::from(bounds.left);
    let travel = width - 2.0 * inset;
    if travel <= 10.0 {
        return None;
    }
    let x = f64::from(bounds.left) + inset + travel * (position / duration);
    Some(POINT {
        x: (x.round() as i32).min(bounds.right - 1),
        y: (i64::from(bounds.top) + (i64::from(bounds.bottom) - i64::from(bounds.top)) / 2) as i32,
    })
}

#[derive(Copy, Clone, PartialEq)]
enum Player {
    Qq,
    Apple,
}
impl Player {
    fn from_id(source: &str) -> Option<Self> {
        if super::is_qqmusic(source) {
            return Some(Self::Qq);
        }
        super::apple_music::is_source(source).then_some(Self::Apple)
    }
    unsafe fn accepts_window(self, window: HWND) -> bool {
        if !IsWindowVisible(window).as_bool()
            || GetWindow(window, GW_OWNER).is_ok()
            || GetWindowTextLengthW(window) <= 0
        {
            return false;
        }
        let mut buffer = [0u16; 100];
        let (count, selector, executable) = match self {
            Self::Apple => (
                GetWindowTextW(window, &mut buffer),
                "Apple Music",
                "AppleMusic.exe",
            ),
            Self::Qq => (
                GetClassNameW(window, &mut buffer),
                "TXGuiFoundation",
                "QQMusic.exe",
            ),
        };
        if count <= 0
            || !buffer[..count as usize]
                .iter()
                .copied()
                .eq(selector.encode_utf16())
        {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        player_process::image_is(pid, executable)
    }
    unsafe fn window(self) -> Option<HWND> {
        struct Search {
            player: Player,
            window: Option<HWND>,
        }
        unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> BOOL {
            let search = &mut *(param.0 as *mut Search);
            if search.player.accepts_window(hwnd) {
                search.window = Some(hwnd);
                return BOOL(0);
            }
            BOOL(1)
        }
        let mut search = Search {
            player: self,
            window: None,
        };
        let _ = EnumWindows(Some(visit), LPARAM(std::ptr::addr_of_mut!(search) as isize));
        search
            .window
            .filter(|window| IsWindowEnabled(*window).as_bool())
    }
}

unsafe fn qq_timeline(
    ui: &IUIAutomation,
    root: &IUIAutomationElement,
    duration: f64,
) -> Option<RECT> {
    let condition = ui
        .CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_TextControlTypeId.0),
        )
        .ok()?;
    let labels = root.FindAll(TreeScope_Descendants, &condition).ok()?;
    let walker = ui.ControlViewWalker().ok()?;
    let any_child = ui.CreateTrueCondition().ok()?;
    // The QQ transport exposes elapsed time, timeline, and total time as adjacent siblings.
    for index in 0..labels.Length().ok()? {
        let Ok(total) = labels.GetElement(index) else {
            continue;
        };
        let time =
            |element: &IUIAutomationElement| seconds(&element.CurrentName().ok()?.to_string());
        if !time(&total).is_some_and(|seconds| (seconds - duration).abs() < 1.5) {
            continue;
        }
        let Ok(container) = walker.GetParentElement(&total) else {
            continue;
        };
        let Ok(children) = container.FindAll(TreeScope_Children, &any_child) else {
            continue;
        };
        if children.Length().ok() != Some(3) {
            continue;
        }
        let (Ok(elapsed), Ok(timeline), Ok(end)) = (
            children.GetElement(0),
            children.GetElement(1),
            children.GetElement(2),
        ) else {
            continue;
        };
        if time(&elapsed).is_none()
            || !ui
                .CompareElements(&end, &total)
                .is_ok_and(|same| same.as_bool())
        {
            continue;
        }
        let (Ok(left), Ok(bounds), Ok(right)) = (
            elapsed.CurrentBoundingRectangle(),
            timeline.CurrentBoundingRectangle(),
            total.CurrentBoundingRectangle(),
        ) else {
            continue;
        };
        if left.right <= bounds.left
            && bounds.right <= right.left
            && bounds.right.saturating_sub(bounds.left) > 40
            && (1..=60).contains(&bounds.bottom.saturating_sub(bounds.top))
        {
            return Some(bounds);
        }
    }
    None
}

unsafe fn set_apple_position(
    ui: &IUIAutomation,
    root: &IUIAutomationElement,
    position: f64,
    duration: f64,
) -> Option<()> {
    let id = ui
        .CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("LCDScrubber"))
        .ok()?;
    let element = root.FindFirst(TreeScope_Descendants, &id).ok()?;
    let range: IUIAutomationRangeValuePattern = element
        .GetCurrentPattern(UIA_RangeValuePatternId)
        .ok()?
        .cast()
        .ok()?;
    let minimum = range.CurrentMinimum().ok()?;
    let maximum = range.CurrentMaximum().ok()?;
    if range.CurrentIsReadOnly().ok()?.as_bool()
        || minimum != 0.0
        || !maximum.is_finite()
        || (maximum - duration).abs() >= 1.5
        || !(minimum..=maximum).contains(&range.CurrentValue().ok()?)
        || !(minimum..=maximum).contains(&position)
    {
        return None;
    }
    range.SetValue(position).ok()
}

unsafe fn click_bar(window: HWND, mut screen: POINT) -> Option<()> {
    if !ScreenToClient(window, &mut screen).as_bool()
        || screen.x < 0
        || screen.y < 0
        || screen.x > i16::MAX.into()
        || screen.y > i16::MAX.into()
    {
        return None;
    }
    let mut rect = RECT::default();
    GetClientRect(window, &mut rect).ok()?;
    if !IsIconic(window).as_bool() && (screen.x >= rect.right || screen.y >= rect.bottom) {
        return None;
    }
    let coords = LPARAM(((screen.y as u32) << 16 | screen.x as u32) as isize);
    let send = |event, keys| {
        SendMessageTimeoutW(
            window,
            event,
            WPARAM(keys),
            coords,
            SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            500,
            None,
        )
        .0 != 0
    };
    if !send(WM_MOUSEMOVE, 0) {
        return None;
    }
    let pressed = send(WM_LBUTTONDOWN, 1);
    let released = send(WM_LBUTTONUP, 0);
    (pressed && released).then_some(())
}

struct DpiScope(DPI_AWARENESS_CONTEXT);
impl Drop for DpiScope {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                SetThreadDpiAwarenessContext(self.0);
            }
        }
    }
}
pub(super) fn seek(source: &str, position: f64, duration: f64) -> bool {
    let Some(player) = Player::from_id(source) else {
        return false;
    };
    if !duration.is_finite() || duration <= 0.0 || !(0.0..=duration).contains(&position) {
        return false;
    }
    let run = || unsafe {
        let _dpi = DpiScope(SetThreadDpiAwarenessContext(
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        ));
        let window = player.window()?;
        let ui: IUIAutomation =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        if let Ok(timeouts) = ui.cast::<IUIAutomation2>() {
            let _ = timeouts.SetConnectionTimeout(800);
            let _ = timeouts.SetTransactionTimeout(800);
        }
        let root = ui.ElementFromHandle(window).ok()?;
        match player {
            Player::Apple => set_apple_position(&ui, &root, position, duration),
            Player::Qq => click_bar(
                window,
                point(qq_timeline(&ui, &root, duration)?, position, duration, 5.0)?,
            ),
        }
    };
    run().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn progress_coordinates_follow_control_bounds_and_reject_invalid_input() {
        for left in [-31000, 100, 2300] {
            let r = RECT {
                left,
                top: 500,
                right: left + 260,
                bottom: 524,
            };
            assert_eq!(point(r, 0.0, 200.0, 5.0).unwrap().x, left + 5);
            assert_eq!(point(r, 100.0, 200.0, 5.0).unwrap().x, left + 130);
            assert_eq!(point(r, 200.0, 200.0, 5.0).unwrap().x, left + 255);
            assert_eq!(point(r, 200.0, 200.0, 0.0).unwrap().x, r.right - 1);
            for p in [f64::NAN, -1.0, 201.0] {
                assert!(point(r, p, 200.0, 5.0).is_none());
            }
            assert!(point(r, 0.0, 0.0, 5.0).is_none());
        }
        assert_eq!(seconds(" 04:41"), Some(281.0));
        assert_eq!(seconds("01:02:03"), Some(3723.0));
        for text in ["播放", "04:99", "", "1:2:3:4"] {
            assert!(seconds(text).is_none());
        }
    }
}
