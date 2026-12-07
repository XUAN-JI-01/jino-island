//! Keep the last complete OpenGL frame at its original desktop location through a resize.
use super::{capture, outline, placement, Crop, Phase, Window, WindowUpdateTimings, RESIZING_CROP};
use crate::crop_front_buffer::{mask_outside_rect, read_front};
use std::time::Instant;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::WindowsAndMessaging::{SWP_FRAMECHANGED, SWP_NOCOPYBITS};

pub(super) const BRIDGE_LABEL: &str = "Jino的小岛裁剪过渡窗口";
pub(super) const INVALID_REGION: (i32, i32, i32, i32) = (i32::MIN, 0, 0, 0);
pub(super) fn from_edges(edges: (i32, i32, i32, i32)) -> RECT {
    let (left, top, right, bottom) = edges;
    RECT {
        left,
        top,
        right,
        bottom,
    }
}
// During WM_NCCALCSIZE the window can be observed at either origin. Include the
// visible bounds relative to both origins until the new front buffer is complete.
fn temporary_clip(old: RECT, new: RECT, old_local: RECT, frame: RECT) -> RECT {
    let old_on_canvas = placement::translated(old_local, old.left, old.top);
    let range = |a0: i32, a1: i32, b0: i32, b1: i32, p: i32, q: i32| {
        (
            a0.min(b0).saturating_sub(p.max(q)),
            a1.max(b1).saturating_sub(p.min(q)),
        )
    };
    let (left, right) = range(
        old_on_canvas.left,
        old_on_canvas.right,
        frame.left,
        frame.right,
        old.left,
        new.left,
    );
    let (top, bottom) = range(
        old_on_canvas.top,
        old_on_canvas.bottom,
        frame.top,
        frame.bottom,
        old.top,
        new.top,
    );
    RECT {
        left,
        top,
        right,
        bottom,
    }
}
struct ResizeNotice(Option<(HWND, bool)>);
impl ResizeNotice {
    fn enter(hwnd: HWND) -> Self {
        Self(RESIZING_CROP.replace(Some((hwnd, false))))
    }
    fn recorded(&self) -> bool {
        matches!(RESIZING_CROP.get(), Some((_, true)))
    }
}
impl Drop for ResizeNotice {
    fn drop(&mut self) {
        RESIZING_CROP.set(self.0);
    }
}
impl Crop {
    fn retire_bridge(&mut self, owner: HWND) {
        if std::mem::take(&mut self.bridge_visible) {
            if let Some(bridge) = self.bridge.as_mut() {
                bridge.detach(owner);
            }
        }
    }
}
impl Window {
    pub fn begin_crop_frame(&mut self, front_ready: bool) {
        self.crop.front.ready = front_ready;
        if front_ready {
            self.crop.retire_bridge(self.hwnd);
        }
        self.crop.discard_idle_pixels(Instant::now());
    }
    fn prepare_front(&mut self, dimensions: [i32; 2], trace: &mut WindowUpdateTimings) -> bool {
        let [w, h] = dimensions;
        if w <= 0 || h <= 0 || !self.crop.front.ready || self.crop.bridge_visible {
            return false;
        }
        let Some(gl) = self.crop.gl.as_ref() else {
            return false;
        };
        let now = Instant::now();
        self.crop.front.used = Some(now);
        let result = read_front(gl, w, h, &mut self.crop.front.pixels);
        trace.record(Phase::Readback, now.elapsed());
        result
    }
    fn paint_bridge(&mut self, dimensions: [i32; 2]) -> bool {
        let [w, h] = dimensions;
        if !mask_outside_rect(&mut self.crop.front.pixels, w, h, from_edges(self.region)) {
            return false;
        }
        if self.crop.bridge.is_none() {
            let Ok(bridge) = crate::layered::Layered::new() else {
                return false;
            };
            self.apply_capture_to_new_window(bridge.display(), BRIDGE_LABEL);
            self.crop.bridge = Some(bridge);
        }
        let targets: capture::Targets = self.capture_targets();
        let owner = self.hwnd;
        let buffer = &self.crop.front.pixels;
        let bridge = self.crop.bridge.as_mut().expect("created crop bridge");
        self.capture_exclusion
            .render(targets, None, || {
                bridge.cover(owner, [w as usize, h as usize], buffer)
            })
            .unwrap_or(false)
    }
    pub(super) fn cover_previous_frame(
        &mut self,
        current: RECT,
        trace: &mut WindowUpdateTimings,
    ) -> bool {
        let dimensions = placement::size(current);
        if !self.prepare_front(dimensions, trace) {
            return false;
        }
        let submit = Instant::now();
        let shown = self.paint_bridge(dimensions);
        trace.record(Phase::Bridge, submit.elapsed());
        let visible = shown && {
            let sync = Instant::now();
            let ok = unsafe { DwmFlush() }.is_ok();
            trace.record(Phase::Flush, sync.elapsed());
            ok
        };
        self.crop.bridge_visible = visible;
        if !visible {
            if let Some(bridge) = self.crop.bridge.as_mut() {
                bridge.detach(self.hwnd);
            }
        }
        visible
    }
    pub(super) fn resize_crop(
        &mut self,
        desktop: RECT,
        current: RECT,
        target: RECT,
        frame: RECT,
        trace: &mut WindowUpdateTimings,
    ) -> bool {
        if !self.cover_previous_frame(current, trace) {
            return false;
        }
        let clip = temporary_clip(current, target, from_edges(self.region), frame);
        if !outline::Region::rect(clip).is_some_and(|r| r.install(self.hwnd, false)) {
            return false;
        }
        self.glass = None;
        self.region = (clip.left, clip.top, clip.right, clip.bottom);
        let notification = ResizeNotice::enter(self.hwnd);
        let dest = placement::translated(target, desktop.left, desktop.top);
        if !placement::position(self.hwnd, dest, SWP_FRAMECHANGED) {
            return false;
        }
        self.crop.applied = Some(target).filter(|r| Some(*r) != self.crop.full);
        self.crop.managed_surface = true;
        if !notification.recorded() {
            self.crop.requested.take();
            self.crop.supported = false;
        }
        true
    }
    pub(super) fn restore_full_canvas(&mut self, desktop: RECT) -> bool {
        self.crop.retire_bridge(self.hwnd);
        if !placement::position(self.hwnd, desktop, SWP_NOCOPYBITS) {
            return false;
        }
        self.crop.canvas_changed = false;
        self.crop.applied.take();
        self.region = INVALID_REGION;
        self.glass.take();
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_and_new_screen_positions_both_fit_the_temporary_clip() {
        let from = from_edges((20, 7, 123, 91));
        let next = from_edges((10, 21, 180, 120));
        let local = from_edges((2, 3, 97, 82));
        let frame = from_edges((16, 14, 172, 113));
        let r = temporary_clip(from, next, local, frame);
        let old = placement::translated(local, from.left, from.top);
        for p in [from, next] {
            let bounds = placement::translated(r, p.left, p.top);
            for shape in [old, frame] {
                assert!(
                    bounds.left <= shape.left
                        && bounds.top <= shape.top
                        && bounds.right >= shape.right
                        && bounds.bottom >= shape.bottom
                );
            }
        }
    }
    #[test]
    fn early_exit_restores_previous_resize_notice() {
        let outer = HWND(42 as *mut _);
        let inner = HWND(43 as *mut _);
        let guard = ResizeNotice::enter(outer);
        RESIZING_CROP.set(Some((outer, true)));
        {
            let nested = ResizeNotice::enter(inner);
            assert!(!nested.recorded());
        }
        assert!(guard.recorded());
        drop(guard);
        assert!(RESIZING_CROP.get().is_none());
    }
}
