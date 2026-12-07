use super::*;
use windows::Win32::Graphics::Gdi::{GetWindowRgnBox, NULLREGION, RGN_ERROR};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;

pub(super) fn bounds(window: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(window, &mut r) }.ok().map(|_| r)
}
fn overlap(a: RECT, b: RECT) -> Option<RECT> {
    let r = RECT {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    };
    (r.left < r.right && r.top < r.bottom).then_some(r)
}
fn higher(start: HWND) -> impl Iterator<Item = HWND> {
    let mut curr = start;
    std::iter::from_fn(move || {
        let next = unsafe { GetWindow(curr, GW_HWNDPREV) }.ok()?;
        if next == curr || next == start {
            return None;
        }
        curr = next;
        Some(next)
    })
    .take(16384)
}
fn raise(window: HWND) -> bool {
    unsafe {
        SetWindowPos(
            window,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        )
    }
    .is_ok()
}
unsafe fn has_visible_region(hwnd: HWND) -> bool {
    IsWindowVisible(hwnd).as_bool() && GetWindowRgnBox(hwnd, &mut RECT::default()) != NULLREGION
}
pub(super) unsafe fn top_bar_above(
    hwnd: HWND,
    screen: crate::display_layout::Bounds,
    target: Option<RECT>,
) -> bool {
    if !IsWindowVisible(hwnd).as_bool() {
        return false;
    }
    let Some(full) = bounds(hwnd) else {
        return false;
    };
    let current = if let Some(requested) = target {
        if !has_visible_region(hwnd) {
            return false;
        }
        let Some(area) = overlap(full, requested) else {
            return false;
        };
        area
    } else {
        full
    };
    let w = i64::from(screen.right) - i64::from(screen.left);
    let h = i64::from(screen.bottom) - i64::from(screen.top);
    let forbidden = (WS_EX_LAYERED | WS_EX_TRANSPARENT).0 as isize;
    higher(hwnd).any(|other| {
        let flags = GetWindowLongPtrW(other, GWL_EXSTYLE);
        if flags & WS_EX_TOPMOST.0 as isize == 0
            || flags & forbidden == forbidden
            || !IsWindowEnabled(other).as_bool()
            || !IsWindowVisible(other).as_bool()
        {
            return false;
        }
        let Some(r) = bounds(other) else {
            return false;
        };
        r.top <= screen.top
            && r.bottom > screen.top
            && (i64::from(r.bottom) - i64::from(r.top)) <= h / 8
            && (i64::from(r.right) - i64::from(r.left)) >= w / 2
            && overlap(r, current).is_some()
    })
}
impl Window {
    pub(super) fn screen_rect(&self, r: eframe::egui::Rect, scale: f32) -> Option<RECT> {
        if !scale.is_finite() || scale <= 0. || !r.is_finite() {
            return None;
        }
        let canvas = self.canvas_rect()?;
        let physical = |base: i32, x: f32| base.saturating_add((x * scale).round() as i32);
        Some(RECT {
            left: physical(canvas.left, r.left()),
            right: physical(canvas.left, r.right()),
            top: physical(canvas.top, r.top()),
            bottom: physical(canvas.top, r.bottom()),
        })
    }
    pub fn clip_fullscreen_layers(&mut self, strip: Option<eframe::egui::Rect>, scale: f32) {
        let target = strip.map(|s| self.screen_rect(s, scale).unwrap_or_default());
        if let Some(bridge) = &mut self.crop.bridge {
            bridge.clip_to_screen(target);
        }
        if let Layering::Active(layer) = &mut self.layering {
            layer.clip_to_screen(target);
        }
    }
    pub fn keep_strip_visible(&mut self, strip: eframe::egui::Rect, scale: f32) -> bool {
        if !strip.is_positive() || !unsafe { has_visible_region(self.hwnd) } {
            return false;
        }
        let Some(target) = self.screen_rect(strip, scale) else {
            return false;
        };
        let own = self.capture_targets();
        let blocked = higher(self.hwnd).any(|other| {
            if own.iter().flatten().any(|layer| layer.hwnd == other) {
                return false;
            }
            let Some(rect) = bounds(other) else {
                return false;
            };
            if overlap(rect, target).is_none()
                || !unsafe { crate::system::visible_desktop_window(other) }
            {
                return false;
            }
            let mut region = RECT::default();
            let kind = unsafe { GetWindowRgnBox(other, &mut region) };
            if kind == RGN_ERROR {
                return true;
            }
            if kind == NULLREGION {
                return false;
            }
            let world = RECT {
                left: rect.left.saturating_add(region.left),
                right: rect.left.saturating_add(region.right),
                top: rect.top.saturating_add(region.top),
                bottom: rect.top.saturating_add(region.bottom),
            };
            overlap(world, target).is_some()
        });
        if !blocked || !raise(self.hwnd) {
            return false;
        }
        if let Layering::Active(layer) = &mut self.layering {
            layer.sync(self.hwnd, true);
        }
        if let Some(bridge) = self
            .crop
            .bridge
            .as_mut()
            .filter(|_| self.crop.bridge_visible)
        {
            bridge.sync(self.hwnd, true);
        }
        true
    }
    pub fn keep_above_top_bar(
        &mut self,
        display: crate::display_layout::Bounds,
        notice: Option<(eframe::egui::Rect, f32)>,
    ) {
        let target = match notice {
            Some((r, s)) => {
                let Some(t) = self.screen_rect(r, s) else {
                    return;
                };
                Some(t)
            }
            None => None,
        };
        if unsafe { top_bar_above(self.hwnd, display, target) } && raise(self.hwnd) {
            if let Layering::Active(layer) = &mut self.layering {
                layer.sync(self.hwnd, true);
            }
        }
    }
}
