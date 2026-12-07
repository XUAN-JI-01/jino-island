//! On-demand access to the personal balance displayed in a visible WorkBuddy wallet.
use crate::smtc::player_process;
use std::time::{Duration, Instant};
use windows::{
    core::{Interface, VARIANT},
    Win32::{
        Foundation::{BOOL, HWND, LPARAM, POINT, RECT, RPC_E_CHANGED_MODE},
        Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        },
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
};

const NO_WINDOW: &str = "请打开 WorkBuddy 客户端，并展开头像菜单中的积分余额。";
const NO_READING: &str =
    "未能从 WorkBuddy 当前可见的钱包读取完整余额，请保持「积分余额」和数字可见。";
const AMBIGUOUS: &str = "有多个可能的积分余额，请只保留要读取的 WorkBuddy 钱包。";

/// Use from a quota worker. Each call owns all COM resources and ends after examining this view.
pub(super) fn read() -> Result<f64, String> {
    let windows = visible_windows();
    if windows.is_empty() {
        return Err(NO_WINDOW.into());
    }
    if windows.len() == 8 {
        return Err(AMBIGUOUS.into());
    }
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if hr.is_err() && hr != RPC_E_CHANGED_MODE {
        return Err(NO_READING.into());
    }
    struct Apartment(bool);
    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }
    let _apartment = Apartment(hr.is_ok());
    let wallet = unsafe { Reader::new() }.map_err(|_| NO_READING.to_owned())?;
    let mut observed = None;
    for window in windows {
        if wallet.expired() {
            return Err(NO_READING.into());
        }
        let values = unsafe { wallet.amounts(&window) }?;
        if !values.is_empty() && !unsafe { window.still_visible() } {
            return Err(NO_READING.into());
        }
        for (heading, value) in values {
            let identified = (window.hwnd, heading, value);
            if observed
                .replace(identified)
                .is_some_and(|previous| previous != identified)
            {
                return Err(AMBIGUOUS.into());
            }
        }
    }
    observed
        .map(|(_, _, cents)| cents as f64 / 100.0)
        .ok_or_else(|| NO_READING.into())
}

#[derive(Clone, Copy)]
struct Window {
    hwnd: HWND,
    pid: u32,
    bounds: Box2,
}
impl Window {
    unsafe fn still_visible(&self) -> bool {
        pid_of(self.hwnd) == self.pid && visible_bounds(self.hwnd) == Some(self.bounds)
    }

    unsafe fn shows(&self, area: Box2) -> bool {
        // IsWindowVisible alone also returns true for a completely covered window.
        [1, 2, 3].into_iter().any(|quarter| {
            let point = POINT {
                x: (area.left + area.width() * quarter / 4) as i32,
                y: (area.top + area.height() / 2) as i32,
            };
            let hit = WindowFromPoint(point);
            !hit.0.is_null() && (hit == self.hwnd || GetAncestor(hit, GA_ROOT) == self.hwnd)
        })
    }
}

unsafe fn pid_of(window: HWND) -> u32 {
    let mut pid = 0;
    GetWindowThreadProcessId(window, Some(&mut pid));
    pid
}

unsafe fn visible_bounds(window: HWND) -> Option<Box2> {
    if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
        return None;
    }
    let mut cloaked = 0u32;
    if DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4).is_ok()
        && cloaked != 0
    {
        return None;
    }
    let mut rect = RECT::default();
    GetWindowRect(window, &mut rect).ok()?;
    Box2::from_rect(rect)
}

fn visible_windows() -> Vec<Window> {
    struct Enumeration {
        clients: Vec<u32>,
        webviews: Vec<u32>,
        windows: Vec<Window>,
    }
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        let state = &mut *(data.0 as *mut Enumeration);
        let pid = pid_of(hwnd);
        let mut linked = state.clients.contains(&pid);
        if !linked && state.webviews.contains(&pid) {
            let mut owner = hwnd;
            for _ in 0..4 {
                let Ok(next) = GetWindow(owner, GW_OWNER) else {
                    break;
                };
                if next.0.is_null() || next == owner {
                    break;
                }
                if state.clients.contains(&pid_of(next)) {
                    linked = true;
                    break;
                }
                owner = next;
            }
        }
        if linked {
            if let Some(bounds) = visible_bounds(hwnd) {
                state.windows.push(Window { hwnd, pid, bounds });
            }
        }
        BOOL::from(state.windows.len() < 8)
    }
    let mut state = Enumeration {
        clients: Vec::new(),
        webviews: Vec::new(),
        windows: Vec::new(),
    };
    for (pid, name) in player_process::matching_pids([
        "WorkBuddy.exe",
        "WorkBuddy-app.exe",
        "msedgewebview2.exe",
    ]) {
        if name == "msedgewebview2.exe" {
            state.webviews.push(pid);
        } else {
            state.clients.push(pid);
        }
    }
    if !state.clients.is_empty() {
        let _ = unsafe {
            EnumWindows(
                Some(each),
                LPARAM((&mut state as *mut Enumeration) as isize),
            )
        };
    }
    state.windows
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Box2 {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}
impl Box2 {
    fn from_rect(rect: RECT) -> Option<Self> {
        (rect.left < rect.right && rect.top < rect.bottom).then_some(Self {
            left: rect.left.into(),
            top: rect.top.into(),
            right: rect.right.into(),
            bottom: rect.bottom.into(),
        })
    }
    fn height(self) -> i64 {
        self.bottom - self.top
    }
    fn width(self) -> i64 {
        self.right - self.left
    }
    fn contains(self, other: Self) -> bool {
        self.left <= other.left
            && self.top <= other.top
            && self.right >= other.right
            && self.bottom >= other.bottom
    }
    fn is_wallet_panel(self, heading: Self) -> bool {
        let h = heading.height();
        self.contains(heading)
            && self.width() >= heading.width()
            && self.width() <= 38 * h
            && self.height() <= 30 * h
    }
    fn near_amount(self, number: Self) -> bool {
        let h = self.height();
        if number.width() > 18 * h || number.height() * 2 < h || number.height() > 4 * h {
            return false;
        }
        let center_delta = (number.top + number.bottom - self.top - self.bottom).abs();
        let alongside = center_delta <= h
            && number.left >= self.right - 2
            && number.left - self.right <= 12 * h;
        let below = number.top >= self.bottom - h / 4
            && number.top - self.bottom <= 2 * h
            && number.right > self.left - h
            && number.left <= self.right
            && (number.left - self.left).abs() <= 4 * h;
        alongside || below
    }
}

fn cents(label: &str) -> Option<u64> {
    let text = label.trim();
    let text = text.strip_suffix("积分").unwrap_or(text).trim_end();
    if text.is_empty() || text.len() > 20 {
        return None;
    }
    let (whole, fraction) = match text.split_once('.') {
        None => (text, 0),
        Some((whole, rest)) => {
            let frac = match rest.as_bytes() {
                [a] if a.is_ascii_digit() => (a - b'0') * 10,
                [a, b] if a.is_ascii_digit() && b.is_ascii_digit() => (a - b'0') * 10 + (b - b'0'),
                _ => return None,
            };
            (whole, u64::from(frac))
        }
    };
    let mut groups = whole.split(',');
    let first = groups.next()?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if !digits(first)
        || (first.starts_with('0') && whole != "0")
        || (whole.contains(',') && first.len() > 3)
    {
        return None;
    }
    let mut amount: u64 = first.parse().ok()?;
    for group in groups {
        if group.len() != 3 || !digits(group) {
            return None;
        }
        amount = amount.checked_mul(1000)?.checked_add(group.parse().ok()?)?;
    }
    // Keep cent precision when converted to the f64 quota representation.
    let total = amount.checked_mul(100)?.checked_add(fraction)?;
    (total <= (1u64 << 53) - 1).then_some(total)
}

#[derive(Default)]
struct Evidence {
    purchase_action: bool,
    purchase_caption: bool,
    plan_label: bool,
    plan_badge: bool,
    shared_account: bool,
}
impl Evidence {
    fn identifies_wallet(&self) -> bool {
        !self.shared_account
            && (self.purchase_action
                || (self.plan_label && (self.plan_badge || self.purchase_caption)))
    }
}

fn amount_in_panel<'a>(
    heading: Box2,
    panel: Box2,
    evidence: &Evidence,
    candidates: impl IntoIterator<Item = (Box2, &'a str)>,
) -> Result<Option<u64>, String> {
    if !panel.is_wallet_panel(heading) || !evidence.identifies_wallet() {
        return Ok(None);
    }
    let mut read = None;
    for (rect, text) in candidates {
        if panel.contains(rect) && heading.near_amount(rect) {
            if let Some(value) = cents(text) {
                if read
                    .replace((rect, value))
                    .is_some_and(|prior| prior != (rect, value))
                {
                    return Err(AMBIGUOUS.into());
                }
            }
        }
    }
    Ok(read.map(|(_, value)| value))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn box_at(x: i64, y: i64, width: i64, height: i64) -> Box2 {
        Box2 {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        }
    }
    fn read_fixture(heading: Box2, panel: Box2, number: Box2, text: &str) -> Option<u64> {
        let wallet = Evidence {
            purchase_action: true,
            ..Default::default()
        };
        amount_in_panel(heading, panel, &wallet, [(number, text)]).unwrap()
    }
    #[test]
    fn reads_well_formed_balance_including_zero_and_independent_credit_examples() {
        for (input, expected) in [
            ("12,804.75", 1_280_475),
            ("0", 0),
            ("0.00", 0),
            ("7.5", 750),
            (" 215.60 积分 ", 21_560),
            ("1,000,000", 100_000_000),
        ] {
            assert_eq!(cents(input), Some(expected), "{input}");
        }
    }
    #[test]
    fn rejects_partial_amounts_grouping_errors_prices_counts_and_abbreviations() {
        for bad in [
            "",
            " ",
            "12,00.00",
            "2,000,00",
            "12.34.5",
            "8.",
            "99.9k",
            "¥ 25",
            "20.00 元",
            "1.15万",
            "2 / 18",
            "-2",
            "+4",
            "1e2",
            "2.001",
            "旧余额 109",
            "全套餐",
            "0,100",
            "9 000",
            "9123456789123456789",
            "Infinity",
            "1积分（赠送）",
        ] {
            assert_eq!(cents(bad), None, "{bad}");
        }
    }
    #[test]
    fn accepts_only_adjacent_or_directly_below_at_both_dpi_and_negative_desktop_origins() {
        for scale in [1_i64, 2] {
            let rect = |x: i64, y: i64, w: i64, h: i64| {
                box_at((x - 720) * scale, (y - 320) * scale, w * scale, h * scale)
            };
            let heading = rect(28, 70, 64, 16);
            let panel = rect(4, 4, 275, 180);
            for number in [rect(30, 91, 92, 29), rect(108, 68, 83, 20)] {
                assert_eq!(read_fixture(heading, panel, number, "615.21"), Some(61_521));
            }
            for other_row in [
                rect(30, 135, 90, 20),
                rect(170, 92, 82, 23),
                rect(32, 19, 70, 24),
                rect(265, 68, 50, 16),
            ] {
                assert_eq!(read_fixture(heading, panel, other_row, "345"), None);
            }
        }
    }
    #[test]
    fn no_cross_window_markers_document_or_mixed_wallet_numbers() {
        let heading = box_at(20, 36, 68, 16);
        let panel = box_at(5, 4, 260, 155);
        let number = box_at(20, 57, 84, 23);
        for proof in [
            Evidence::default(),
            Evidence {
                plan_label: true,
                ..Default::default()
            },
            Evidence {
                purchase_caption: true,
                ..Default::default()
            },
            Evidence {
                purchase_action: true,
                plan_label: true,
                shared_account: true,
                ..Default::default()
            },
        ] {
            assert_eq!(
                amount_in_panel(heading, panel, &proof, [(number, "82.34")]),
                Ok(None)
            );
        }
        let proof = Evidence {
            plan_label: true,
            plan_badge: true,
            ..Default::default()
        };
        assert_eq!(
            amount_in_panel(
                heading,
                panel,
                &proof,
                [(number, "82.34"), (number, "82.34")]
            ),
            Ok(Some(8234))
        );
        assert!(amount_in_panel(
            heading,
            panel,
            &proof,
            [(number, "82.34"), (number, "82.33")]
        )
        .is_err());
        assert!(amount_in_panel(
            heading,
            panel,
            &proof,
            [(number, "82.34"), (box_at(95, 36, 73, 18), "82.34")]
        )
        .is_err());
        assert_eq!(
            read_fixture(heading, box_at(0, 0, 1440, 1000), number, "82.34"),
            None
        );
        assert_eq!(
            read_fixture(heading, box_at(500, 0, 280, 150), number, "82.34"),
            None
        );
        let malformed = RECT {
            left: 4,
            top: 2,
            right: 3,
            bottom: 40,
        };
        assert_eq!(Box2::from_rect(malformed), None);
    }
}

struct Reader {
    ui: IUIAutomation,
    walker: IUIAutomationTreeWalker,
    heading: IUIAutomationCondition,
    markers: IUIAutomationCondition,
    text: IUIAutomationCondition,
    deadline: Instant,
}

unsafe fn exact_names(
    ui: &IUIAutomation,
    names: &[&str],
) -> windows::core::Result<IUIAutomationCondition> {
    let exact = |name: &str| ui.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(name));
    let mut group = exact(names[0])?;
    for name in &names[1..] {
        group = ui.CreateOrCondition(&group, &exact(name)?)?;
    }
    Ok(group)
}

unsafe fn accessible_bounds(element: &IUIAutomationElement) -> Option<Box2> {
    if element.CurrentIsOffscreen().ok()?.as_bool() {
        return None;
    }
    Box2::from_rect(element.CurrentBoundingRectangle().ok()?)
}

impl Reader {
    unsafe fn new() -> windows::core::Result<Self> {
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        if let Ok(timeouts) = ui.cast::<IUIAutomation2>() {
            timeouts.SetConnectionTimeout(350)?;
            timeouts.SetTransactionTimeout(450)?;
        }
        Ok(Self {
            walker: ui.ControlViewWalker()?,
            heading: exact_names(&ui, &["积分余额", "个人积分余额"])?,
            markers: exact_names(
                &ui,
                &[
                    "购买积分",
                    "套餐",
                    "体验版",
                    "个人版",
                    "专业版",
                    "团队版",
                    "企业版",
                    "团队积分",
                    "企业积分",
                    "组织积分",
                    "团队积分余额",
                    "企业积分余额",
                ],
            )?,
            text: ui.CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_TextControlTypeId.0),
            )?,
            deadline: Instant::now() + Duration::from_secs(3),
            ui,
        })
    }
    fn expired(&self) -> bool {
        Instant::now() >= self.deadline
    }

    /// A cap is a refusal condition: sampling the first N controls could hide a second balance.
    unsafe fn matching(
        &self,
        parent: &IUIAutomationElement,
        by: &IUIAutomationCondition,
        cap: i32,
    ) -> Result<Vec<IUIAutomationElement>, String> {
        if self.expired() {
            return Err(NO_READING.into());
        }
        let list = parent
            .FindAll(TreeScope_Descendants, by)
            .map_err(|_| NO_READING.to_owned())?;
        let count = list.Length().map_err(|_| NO_READING.to_owned())?;
        if !(0..=cap).contains(&count) {
            return Err(NO_READING.into());
        }
        (0..count)
            .map(|i| list.GetElement(i).map_err(|_| NO_READING.to_owned()))
            .collect()
    }
    unsafe fn evidence(
        &self,
        panel: &IUIAutomationElement,
        bounds: Box2,
        window: &Window,
    ) -> Result<Evidence, String> {
        let mut proof = Evidence::default();
        for marker in self.matching(panel, &self.markers, 20)? {
            if !accessible_bounds(&marker).is_some_and(|r| bounds.contains(r) && window.shows(r)) {
                continue;
            }
            let role = marker.CurrentControlType().ok();
            let name = marker.CurrentName().ok().map(|label| label.to_string());
            match name.as_deref() {
                Some("购买积分") => {
                    proof.purchase_caption = true;
                    let is_action = |id| {
                        id == Some(UIA_ButtonControlTypeId)
                            || id == Some(UIA_HyperlinkControlTypeId)
                    };
                    proof.purchase_action |= is_action(role)
                        || self
                            .walker
                            .GetParentElement(&marker)
                            .ok()
                            .and_then(|parent| parent.CurrentControlType().ok())
                            .is_some_and(|id| is_action(Some(id)));
                }
                Some("套餐") => proof.plan_label = true,
                Some("体验版" | "个人版" | "专业版") => proof.plan_badge = true,
                Some(
                    "团队版" | "企业版" | "团队积分" | "企业积分" | "组织积分" | "团队积分余额"
                    | "企业积分余额",
                ) => proof.shared_account = true,
                _ => {}
            }
        }
        Ok(proof)
    }

    unsafe fn amounts(&self, window: &Window) -> Result<Vec<(Box2, u64)>, String> {
        let mut amounts = Vec::new();
        if !window.still_visible() {
            return Ok(amounts);
        }
        let Ok(root) = self.ui.ElementFromHandle(window.hwnd) else {
            return Ok(amounts);
        };
        for label in self.matching(&root, &self.heading, 8)? {
            let Some(heading) = accessible_bounds(&label)
                .filter(|r| window.bounds.contains(*r) && window.shows(*r))
            else {
                continue;
            };
            let mut element = label;
            for _ in 0..6 {
                let Ok(panel) = self.walker.GetParentElement(&element) else {
                    break;
                };
                let reached_window = self
                    .ui
                    .CompareElements(&panel, &root)
                    .is_ok_and(|same| same.as_bool());
                if let Some(bounds) = accessible_bounds(&panel) {
                    if !window.bounds.contains(bounds) || !bounds.is_wallet_panel(heading) {
                        break;
                    }
                    let proof = self.evidence(&panel, bounds, window)?;
                    if proof.identifies_wallet() {
                        let mut candidates = Vec::new();
                        for node in self.matching(&panel, &self.text, 64)? {
                            if self.expired() {
                                return Err(NO_READING.into());
                            }
                            if let Some(rect) = accessible_bounds(&node).filter(|r| {
                                bounds.contains(*r) && heading.near_amount(*r) && window.shows(*r)
                            }) {
                                if let Ok(name) = node.CurrentName() {
                                    candidates.push((rect, name.to_string()));
                                }
                            }
                        }
                        if let Some(value) = amount_in_panel(
                            heading,
                            bounds,
                            &proof,
                            candidates.iter().map(|(r, s)| (*r, s.as_str())),
                        )? {
                            amounts.push((heading, value));
                        }
                        break;
                    }
                }
                if reached_window {
                    break;
                }
                element = panel;
            }
        }
        Ok(amounts)
    }
}
