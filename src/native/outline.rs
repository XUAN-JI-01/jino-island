//! Packed shape records are both the change key and the Win32 clipping input. No point array is needed for a polygon once it has been packed.
use super::{HWND, POINT, RECT};
use crate::app::GlassShape;
use std::borrow::Cow;
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreatePolygonRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, OffsetRgn,
    SetWindowRgn, HRGN, RGN_COPY, RGN_OR, WINDING,
};
const POLYGON: i32 = -1;
const ROUND: i32 = -2;
pub(super) fn points(shape: &GlassShape) -> Cow<'_, [eframe::egui::Pos2]> {
    match shape {
        GlassShape::Outline(p) => Cow::Borrowed(p),
        _ => Cow::Owned(shape.outline()),
    }
}
pub(super) fn encode(shapes: &[GlassShape], scale: f32, out: &mut Vec<i32>) {
    out.clear();
    if !scale.is_finite() || scale <= 0. {
        return;
    }
    let pixel = |v: f32| (v * scale).round() as i32;
    for shape in shapes {
        if let GlassShape::Round(rect, radius) = shape {
            if rect.is_finite() && radius.is_finite() {
                out.extend([
                    ROUND,
                    pixel(rect.left()),
                    pixel(rect.top()),
                    pixel(rect.right()),
                    pixel(rect.bottom()),
                    pixel(radius * 2.),
                ]);
            }
            continue;
        }
        let outline = points(shape);
        if outline.len() < 3 || outline.iter().any(|p| !p.is_finite()) {
            continue;
        }
        let Ok(count) = i32::try_from(outline.len()) else {
            continue;
        };
        out.reserve(2 + outline.len() * 2);
        out.extend([POLYGON, count]);
        for p in outline.iter() {
            out.extend([pixel(p.x), pixel(p.y)]);
        }
    }
}
#[cfg(test)]
pub(super) fn glass_key(shapes: &[GlassShape], scale: f32) -> Vec<i32> {
    let mut output = Vec::new();
    encode(shapes, scale, &mut output);
    output
}
pub(super) struct Region(HRGN);
impl Drop for Region {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0);
        }
    }
}
impl Region {
    fn own(raw: HRGN) -> Option<Self> {
        if raw.0.is_null() {
            None
        } else {
            Some(Self(raw))
        }
    }
    pub(super) fn rect(r: RECT) -> Option<Self> {
        Self::own(unsafe { CreateRectRgn(r.left, r.top, r.right, r.bottom) })
    }
    pub(super) fn raw(&self) -> HRGN {
        self.0
    }
    fn join(&self, other: &Self) -> bool {
        unsafe { CombineRgn(self.0, self.0, other.0, RGN_OR).0 != 0 }
    }
    pub(super) fn install(self, hwnd: HWND, redraw: bool) -> bool {
        if unsafe { SetWindowRgn(hwnd, self.0, redraw) } == 0 {
            return false;
        }
        std::mem::forget(self);
        true
    }
    #[cfg(test)]
    fn release(self) -> HRGN {
        let value = self.0;
        std::mem::forget(self);
        value
    }
    fn offset(&self, x: i32, y: i32) -> bool {
        unsafe { OffsetRgn(self.0, x, y).0 != 0 }
    }
    fn dilate(&self) -> bool {
        let Some(work) = Self::rect(RECT::default()) else {
            return false;
        };
        // Four 1-pixel sweeps repeated twice are the square two-pixel antialias margin.
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            for _ in 0..2 {
                if unsafe { CombineRgn(work.0, self.0, HRGN::default(), RGN_COPY).0 } == 0
                    || !work.offset(dx, dy)
                    || !self.join(&work)
                {
                    return false;
                }
            }
        }
        true
    }
}
fn gdi_coord(value: i32) -> bool {
    (-(1 << 26)..(1 << 26)).contains(&value)
}
fn assemble(mut buffer: &[i32]) -> Option<Region> {
    let mut result: Option<Region> = None;
    while let Some((&tag, tail)) = buffer.split_first() {
        let part = match tag {
            POLYGON => {
                let (&count, tail) = tail.split_first()?;
                let n = usize::try_from(count).ok()?;
                let len = n.checked_mul(2)?;
                let words = tail.get(..len)?;
                buffer = &tail[len..];
                if n < 3 {
                    continue;
                }
                if words.iter().any(|v| !gdi_coord(*v)) {
                    return None;
                }
                const {
                    assert!(std::mem::size_of::<POINT>() == 2 * std::mem::size_of::<i32>());
                    assert!(std::mem::align_of::<POINT>() == std::mem::align_of::<i32>());
                    assert!(std::mem::offset_of!(POINT, y) == std::mem::size_of::<i32>());
                }
                // POINT is repr(C) with two consecutive i32 coordinates; the validated records outlive this synchronous GDI call.
                let points =
                    unsafe { std::slice::from_raw_parts(words.as_ptr().cast::<POINT>(), n) };
                Region::own(unsafe { CreatePolygonRgn(points, WINDING) })?
            }
            ROUND => {
                let [left, top, right, bottom, diameter] =
                    *<&[i32; 5]>::try_from(tail.get(..5)?).ok()?;
                buffer = &tail[5..];
                if left >= right || top >= bottom {
                    continue;
                }
                let right = right.checked_add(1)?;
                let bottom = bottom.checked_add(1)?;
                if ![left, top, right, bottom, diameter]
                    .into_iter()
                    .all(gdi_coord)
                    || diameter < 0
                {
                    return None;
                }
                Region::own(unsafe {
                    CreateRoundRectRgn(left, top, right, bottom, diameter, diameter)
                })?
            }
            _ => return None,
        };
        if let Some(prior) = &result {
            if !prior.join(&part) {
                return None;
            }
        } else {
            result = Some(part);
        }
    }
    result
}
#[cfg(test)]
pub(super) unsafe fn glass_region(key: &[i32]) -> Option<HRGN> {
    assemble(key).map(Region::release)
}
pub(super) fn apply_outline_with_feather(
    hwnd: HWND,
    key: &[i32],
    redraw: bool,
    feather: bool,
    origin: [i32; 2],
) -> bool {
    let Some(region) = assemble(key) else {
        return false;
    };
    if feather && !region.dilate() {
        return false;
    }
    if origin != [0, 0] {
        let Some((dx, dy)) = origin[0].checked_neg().zip(origin[1].checked_neg()) else {
            return false;
        };
        if !region.offset(dx, dy) {
            return false;
        }
    }
    region.install(hwnd, redraw)
}
#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::PtInRegion;
    #[test]
    fn malformed_and_truncated_records_never_install_a_partial_outline() {
        let start = [ROUND, 0, 0, 4, 4, 2];
        for tail in [
            vec![17],
            vec![ROUND],
            vec![ROUND, 1, 1, 2, 2],
            vec![POLYGON, -3],
            vec![POLYGON, i32::MAX, 0, 0],
            vec![POLYGON, 3, 1, 1, 2, 1],
            vec![ROUND, 0, 0, i32::MAX, 10, 1],
        ] {
            let mut data = start.to_vec();
            data.extend(tail);
            assert!(assemble(&data).is_none());
        }
        assert!(assemble(&[]).is_none());
        assert!(assemble(&[POLYGON, 2, 0, 0, 5, 0]).is_none());
        assert!(assemble(&[ROUND, 20, 20, 20, 25, 1]).is_none());
    }
    #[test]
    fn feather_is_the_two_physical_pixel_dilation_of_each_original_pixel() {
        let key = [POLYGON, 3, 3, 5, 19, 11, 4, 23, ROUND, 30, 6, 44, 22, 11];
        let ref_region = assemble(&key).unwrap();
        let padded = assemble(&key).unwrap();
        assert!(padded.dilate());
        for y in 0..29 {
            for x in 0..48 {
                let covers = |r: &Region, x, y| unsafe { PtInRegion(r.raw(), x, y).as_bool() };
                let expanded =
                    (-2..=2).any(|dy| (-2..=2).any(|dx| covers(&ref_region, x + dx, y + dy)));
                assert_eq!(covers(&padded, x, y), expanded, "pixel {x},{y}");
            }
        }
    }
}
