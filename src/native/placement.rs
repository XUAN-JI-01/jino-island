//! Convert the drawn canvas to physical desktop coordinates before moving any HWND.
use super::{zorder, Layering, Window};
use crate::{app, display_layout as display, model::Dock, side_dock as side};
use eframe::egui::Vec2;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    SetWindowPos, SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
};

pub(super) fn size(r: RECT) -> [i32; 2] {
    [
        r.right.saturating_sub(r.left),
        r.bottom.saturating_sub(r.top),
    ]
}
pub(super) fn translated(r: RECT, dx: i32, dy: i32) -> RECT {
    RECT {
        left: r.left.saturating_add(dx),
        right: r.right.saturating_add(dx),
        top: r.top.saturating_add(dy),
        bottom: r.bottom.saturating_add(dy),
    }
}
pub(super) fn position(window: HWND, r: RECT, extra: SET_WINDOW_POS_FLAGS) -> bool {
    let [w, h] = size(r);
    if w <= 0 || h <= 0 {
        return false;
    }
    unsafe {
        SetWindowPos(
            window,
            None,
            r.left,
            r.top,
            w,
            h,
            SWP_NOACTIVATE | SWP_NOZORDER | extra,
        )
    }
    .is_ok()
}

struct Canvas {
    origin: (i32, i32),
    local: RECT,
    wide: Option<(f32, f32)>,
}
impl Canvas {
    fn at(
        dock: Dock,
        screen: display::Bounds,
        scale: f32,
        offset: f32,
        oled: (i32, i32),
        drag: Vec2,
        width: f32,
    ) -> Option<Self> {
        if !scale.is_finite() || scale <= 0. || !drag.is_finite() || !width.is_finite() {
            return None;
        }
        let width = width.max(app::WIN_W);
        let vertical = dock.is_side();
        let (mut origin, extent, size) = if vertical {
            let logical = (side::SIDE_W, side::SIDE_H);
            (
                display::side_origin(screen, dock, logical, side::SIDE_HALF_EXTENT, scale, offset)?,
                side::SIDE_HALF_EXTENT,
                logical,
            )
        } else {
            (
                display::horizontal_origin_for_width(screen, dock, scale, offset, width)?,
                display::horizontal_half_extent(width),
                (width + (app::CANVAS_W - app::WIN_W), app::WIN_H),
            )
        };
        let (before, after) = display::shift_slack(screen, scale, extent, offset, dock);
        let (axis, delta) = if vertical {
            (&mut origin.1, oled.1)
        } else {
            (&mut origin.0, oled.0)
        };
        *axis = axis.saturating_add(delta.clamp(-before, after));
        let to_px = |v: f32| (v * scale).round() as i32;
        origin.0 = origin.0.saturating_add(to_px(drag.x));
        origin.1 = origin.1.saturating_add(to_px(drag.y));
        let local = RECT {
            right: to_px(size.0),
            bottom: to_px(size.1),
            ..Default::default()
        };
        (local.right > 0 && local.bottom > 0).then_some(Self {
            origin,
            local,
            wide: (!vertical && width > app::WIN_W).then_some((width, scale)),
        })
    }
    fn screen(&self, crop: Option<RECT>) -> RECT {
        translated(crop.unwrap_or(self.local), self.origin.0, self.origin.1)
    }
}
fn centered_growth(before: RECT, after: RECT) -> Option<i32> {
    let [w, h] = size(before);
    let [next_w, next_h] = size(after);
    let shift = i64::from(after.left) - i64::from(before.left);
    if w >= next_w
        || h != next_h
        || before.top != after.top
        || (shift + (i64::from(next_w) - i64::from(w)) / 2).abs() > 1
    {
        return None;
    }
    i32::try_from(shift).ok()
}
impl Window {
    pub fn place_on_display(
        &mut self,
        scale: f32,
        bounds: display::Bounds,
        offset: f32,
        dock: Dock,
        shift: (i32, i32),
        drag: Vec2,
        horizontal_width: f32,
    ) -> bool {
        let Some(canvas) = Canvas::at(dock, bounds, scale, offset, shift, drag, horizontal_width)
        else {
            return false;
        };
        let Some(old) = zorder::bounds(self.hwnd) else {
            return false;
        };
        let next = canvas.screen(self.crop.applied);
        if old != next {
            let flags = if size(old) == size(next) {
                SWP_NOSIZE
            } else {
                SET_WINDOW_POS_FLAGS::default()
            };
            if !position(self.hwnd, next, flags) {
                return false;
            }
            if offset == 0. && self.crop.applied.is_none() && !dock.is_side() {
                if let (Some(dx), Layering::Active(overlay)) =
                    (centered_growth(old, next), &mut self.layering)
                {
                    overlay.keep_frame_position_after_widening(dx);
                }
            }
        }
        let old_canvas = self.crop.full.replace(canvas.local);
        self.crop.canvas_changed |= self.crop.applied.is_some() && old_canvas != Some(canvas.local);
        self.crop.wide_placement = canvas.wide;
        let measured = self.canvas_rect();
        self.crop
            .drag_wake
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .canvas = measured;
        true
    }
    pub fn paint_offset(&self) -> Option<[i32; 2]> {
        if !self.crop.managed_surface {
            return None;
        }
        let r = self.crop.applied.unwrap_or_default();
        Some([r.left, r.top])
    }
    pub(super) fn canvas_rect(&self) -> Option<RECT> {
        let client = zorder::bounds(self.hwnd)?;
        Some(match self.crop.full {
            None => client,
            Some(logical) => {
                let [x, y] = self.paint_offset().unwrap_or_default();
                translated(
                    logical,
                    client.left.saturating_sub(x),
                    client.top.saturating_sub(y),
                )
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn monitor() -> display::Bounds {
        display::Bounds {
            left: -2560,
            top: -320,
            right: 0,
            bottom: 1120,
        }
    }
    #[test]
    fn negative_dpi_desktop_keeps_the_contact_axis_and_scales_drag_once() {
        for scale in [1., 1.25, 1.5, 2.] {
            for dock in [Dock::Top, Dock::Bottom, Dock::Left, Dock::Right] {
                let base =
                    Canvas::at(dock, monitor(), scale, 0., (0, 0), Vec2::ZERO, app::WIN_W).unwrap();
                let moved = Canvas::at(
                    dock,
                    monitor(),
                    scale,
                    0.,
                    (3, -4),
                    Vec2::new(12., -8.),
                    app::WIN_W,
                )
                .unwrap();
                let (ox, oy) = base.origin;
                assert_eq!(
                    moved.origin,
                    (
                        ox + (12. * scale).round() as i32 + if dock.is_side() { 0 } else { 3 },
                        oy + (-8. * scale).round() as i32 + if dock.is_side() { -4 } else { 0 }
                    )
                );
                let crop = RECT {
                    left: 31,
                    top: 10,
                    right: 240,
                    bottom: 57,
                };
                assert_eq!(size(moved.screen(Some(crop))), [209, 47]);
            }
        }
    }
    #[test]
    fn center_alignment_requires_growth_on_the_same_baseline() {
        let a = RECT {
            left: -500,
            top: -7,
            right: -100,
            bottom: 43,
        };
        let b = RECT {
            left: -512,
            top: -7,
            right: -89,
            bottom: 43,
        };
        assert_eq!(centered_growth(a, b), Some(-12));
        assert_eq!(centered_growth(b, a), None);
        assert_eq!(centered_growth(a, translated(b, 3, 0)), None);
        assert_eq!(centered_growth(a, translated(b, 0, 1)), None);
        assert!(Canvas::at(Dock::Top, monitor(), f32::NAN, 0., (0, 0), Vec2::ZERO, 800.).is_none());
    }
}
