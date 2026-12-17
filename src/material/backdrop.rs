//! A glass frame is rendered from a small patch of the windows behind the capsule.
//! Coordinates are physical desktop pixels until the final egui viewport conversion.
use eframe::egui::{self, Rect};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

#[path = "window_sources.rs"]
mod sources;
#[path = "desktop.rs"]
mod desktop;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl ScreenRect {
    fn edges(left: i32, top: i32, right: i32, bottom: i32) -> Option<Self> {
        let width = right.checked_sub(left)?;
        let height = bottom.checked_sub(top)?;
        (width > 0 && height > 0).then_some(Self {
            x: left,
            y: top,
            width,
            height,
        })
    }

    fn native(r: RECT) -> Option<Self> {
        Self::edges(r.left, r.top, r.right, r.bottom)
    }

    fn end_x(self) -> i32 {
        self.x.saturating_add(self.width)
    }
    fn end_y(self) -> i32 {
        self.y.saturating_add(self.height)
    }

    fn intersect(self, other: Self) -> Option<Self> {
        Self::edges(
            self.x.max(other.x),
            self.y.max(other.y),
            self.end_x().min(other.end_x()),
            self.end_y().min(other.end_y()),
        )
    }

    fn stride(self) -> usize {
        self.width as usize * 4
    }

    fn data_size(self) -> Option<usize> {
        usize::try_from(self.width)
            .ok()?
            .checked_mul(usize::try_from(self.height).ok()?)?
            .checked_mul(4)
    }

    fn pixel_offset(self, x: i32, y: i32) -> usize {
        ((y - self.y) as usize * self.width as usize + (x - self.x) as usize) * 4
    }

    // Return the visible rectangles after an opaque window covers this piece of desktop.
    fn outside(self, cover: Self, out: &mut Vec<Self>) {
        let Some(cut) = self.intersect(cover) else {
            out.push(self);
            return;
        };
        let strips = [
            Self::edges(self.x, self.y, self.end_x(), cut.y),
            Self::edges(self.x, cut.end_y(), self.end_x(), self.end_y()),
            Self::edges(self.x, cut.y, cut.x, cut.end_y()),
            Self::edges(cut.end_x(), cut.y, self.end_x(), cut.end_y()),
        ];
        out.extend(strips.into_iter().flatten());
    }
}

/// Capacity is in pixels. Rounding the two axes differently avoids reallocating while the
/// capsule animates. A collapsed capsule immediately gives back an expanded card's surface.
pub(super) fn texture_capacity(size: [u32; 2], limit: u32, old: Option<[u32; 2]>) -> [u32; 2] {
    let [w, h] = size;
    if let Some([width, height]) = old {
        let reusable = width >= w
            && height >= h
            && u64::from(width) * u64::from(height)
                <= (u64::from(w) * u64::from(h)).saturating_mul(2);
        if reusable {
            return [width, height];
        }
    }
    let bucket = |n: u32, q: u32| n.max((n.saturating_add(q - 1).min(limit) / q) * q);
    [bucket(w, 32), bucket(h, 8)]
}

/// Called only when the next operation overwrites every byte. Releasing an oversized
/// backing allocation needs no pixel copy and cannot expose an older desktop.
fn prepare_patch(bytes: &mut Vec<u8>, required: usize) {
    let capacity = bytes.capacity();
    if capacity.saturating_sub(required) >= 256 * 1024 && capacity > required.saturating_mul(3) {
        *bytes = Vec::with_capacity(required);
    }
    bytes.resize(required, 0);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub screen: ScreenRect,
    pub body: [f32; 4],
    pub pixels_per_point: f32,
}

impl Geometry {
    pub fn for_window(
        hwnd: HWND,
        body: Rect,
        capture: Rect,
        scale: f32,
    ) -> Result<Option<(Self, Rect)>, String> {
        let mut client = RECT::default();
        let mut origin = POINT::default();
        unsafe {
            GetClientRect(hwnd, &mut client).map_err(|e| format!("无法读取窗口边界：{e}"))?;
            if !ClientToScreen(hwnd, &mut origin).as_bool() {
                return Ok(None);
            }
        }
        if !body.is_finite() || !capture.is_finite() || !scale.is_finite() || scale <= 0.0 {
            return Ok(None);
        }
        let mid = body.center() * scale;
        let monitor = unsafe {
            MonitorFromPoint(
                POINT {
                    x: origin.x + mid.x.round() as i32,
                    y: origin.y + mid.y.round() as i32,
                },
                MONITOR_DEFAULTTONEAREST,
            )
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            return Ok(None);
        }
        let screen = info.rcMonitor;
        let visible = Rect::from_min_max(
            egui::pos2(
                (screen.left - origin.x).max(client.left) as f32 / scale,
                (screen.top - origin.y).max(client.top) as f32 / scale,
            ),
            egui::pos2(
                (screen.right - origin.x).min(client.right) as f32 / scale,
                (screen.bottom - origin.y).min(client.bottom) as f32 / scale,
            ),
        );
        let viewport = capture.intersect(visible);
        Ok(Self::from_rects(body, viewport, (origin.x, origin.y), scale).map(|g| (g, viewport)))
    }

    pub fn from_rects(body: Rect, capture: Rect, origin: (i32, i32), scale: f32) -> Option<Self> {
        if !body.is_finite() || !capture.is_finite() || !scale.is_finite() || scale <= 0.0 {
            return None;
        }
        let lo = (capture.min * scale).round();
        let hi = (capture.max * scale).round();
        let screen = ScreenRect::edges(
            origin.0.checked_add(lo.x as i32)?,
            origin.1.checked_add(lo.y as i32)?,
            origin.0.checked_add(hi.x as i32)?,
            origin.1.checked_add(hi.y as i32)?,
        )?;
        Some(Self {
            screen,
            body: [
                body.min.x * scale - lo.x,
                body.min.y * scale - lo.y,
                body.width() * scale,
                body.height() * scale,
            ],
            pixels_per_point: scale,
        })
    }

    fn brightness(self, pixels: &[u8]) -> Option<f32> {
        let [x, y, width, height] = self.body;
        let left = x.floor().max(0.) as usize;
        let top = y.floor().max(0.) as usize;
        let right = (x + width).ceil().min(self.screen.width as f32) as usize;
        let bottom = (y + height).ceil().min(self.screen.height as f32) as usize;
        if right <= left || bottom <= top || pixels.len() != self.screen.data_size()? {
            return None;
        }
        // Each cell has equal area in the visible body. The capture padding, title
        // bar of an underlying app and sparse highlights must not set every label.
        let columns = (right - left).min(23);
        let rows = (bottom - top).min(19);
        let mut sum = 0u32;
        let mut count = 0u32;
        for row in 0..rows {
            let y = top + (2 * row + 1) * (bottom - top) / (2 * rows);
            for col in 0..columns {
                let x = left + (2 * col + 1) * (right - left) / (2 * columns);
                let pixel = &pixels[y * self.screen.stride() + 4 * x..][..4];
                if pixel[3] >= 192 || pixel[3] == sources::PAPER_WEIGHT {
                    sum += 54 * u32::from(pixel[2]) + 183 * u32::from(pixel[1]) + 19 * u32::from(pixel[0]);
                    count += 1;
                }
            }
        }
        (count != 0).then(|| sum as f32 / (count * 256 * 255) as f32)
    }
}

pub struct CleanPlate {
    pub geometry: Geometry,
    pub bgra: Vec<u8>,
    pub brightness: f32,
    pub(crate) revision: u64,
}

#[derive(Default)]
pub struct Backdrop {
    sources: sources::WindowsBehind,
    desktop: desktop::Source,
    plate: Option<CleanPlate>,
    scratch: Vec<u8>,
    generation: u64,
    valid: bool,
    from_desktop: bool,
    missing_since: Option<Instant>,
    reported_missing: bool,
}

impl Backdrop {
    pub(super) fn current(&mut self, g: Geometry) -> Option<&CleanPlate> {
        let plate = self.plate.as_mut().filter(|p| p.geometry.screen == g.screen)?;
        if plate.geometry.body != g.body {
            let level = g.brightness(&plate.bgra);
            self.valid = level.is_some();
            if let Some(level) = level {
                plate.brightness = level;
            }
            plate.geometry = g;
        }
        self.valid.then_some(plate)
    }

    pub(super) fn capture(
        &mut self,
        hwnd: HWND,
        omissions: &[Option<HWND>; 4],
        geometry: Geometry,
    ) -> Result<Option<&CleanPlate>, &str> {
        let rect = geometry.screen;
        let len = rect
            .data_size()
            .filter(|&n| n <= 128 * 1024 * 1024)
            .ok_or("材质取样区域过大")?;
        self.scratch.clear();
        prepare_patch(&mut self.scratch, len);
        let cached=self.valid && self.from_desktop && self.plate.as_ref().is_some_and(|p|p.geometry.screen==rect);
        match self.desktop.capture(hwnd,omissions,rect,&mut self.scratch,cached) {
            desktop::Frame::Unchanged => return Ok(self.current(geometry)),
            desktop::Frame::Fresh => {
                self.from_desktop = true;
                self.sources = Default::default();
            }
            desktop::Frame::Fallback => {
                self.from_desktop = false;
                self.sources.paint(hwnd, omissions, rect, &mut self.scratch, Instant::now());
            }
        }
        let previous = self.plate.get_or_insert_with(|| CleanPlate {
            bgra: Vec::new(),
            geometry,
            brightness: 0.5,
            revision: 0,
        });
        if previous.geometry.screen != rect || previous.bgra != self.scratch {
            std::mem::swap(&mut previous.bgra, &mut self.scratch);
            self.generation = self.generation.wrapping_add(1);
            previous.revision = self.generation;
        }
        previous.geometry = geometry;
        let sampled = geometry.brightness(&previous.bgra);
        self.valid = sampled.is_some();
        if self.valid {
            if self.reported_missing {
                super::log("窗口取样已恢复，重新使用 GPU 折射和逐像素文字取色");
            }
            self.missing_since = None;
            self.reported_missing = false;
        } else {
            let since = self.missing_since.get_or_insert_with(Instant::now);
            if !self.reported_missing && since.elapsed() >= Duration::from_secs(2) {
                super::log("当前区域未提供有效画面，使用备用材质并继续重试窗口取样");
                self.reported_missing = true;
            }
        }
        if let Some(level) = sampled {
            previous.brightness = level;
        }
        Ok(self.valid.then_some(previous))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn occlusion_partition_keeps_only_visible_pixels() {
        let r = ScreenRect::edges(-10, 2, 20, 10).unwrap();
        let cover = ScreenRect::edges(-7, 0, 6, 6).unwrap();
        let mut pieces = Vec::new();
        r.outside(cover, &mut pieces);
        for y in r.y..r.end_y() {
            for x in r.x..r.end_x() {
                let p = ScreenRect::edges(x, y, x + 1, y + 1).unwrap();
                assert_eq!(
                    pieces
                        .iter()
                        .filter(|tile| tile.intersect(p).is_some())
                        .count(),
                    usize::from(cover.intersect(p).is_none())
                );
            }
        }
    }

    #[test]
    fn desktop_tint_is_valid_without_an_opaque_capture() {
        let r = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(40., 32.));
        for scale in [1., 1.25, 1.5, 2.] {
            let g = Geometry::from_rects(r, r, (-1920, 80), scale).unwrap();
            let mut data = vec![0; g.screen.data_size().unwrap()];
            assert!(g.brightness(&data).is_none());
            for px in data.chunks_exact_mut(4) {
                px.copy_from_slice(&[255, 255, 255, sources::PAPER_WEIGHT]);
            }
            assert_eq!(g.brightness(&data), Some(1.));
        }
    }

    #[test]
    fn collapsing_releases_oversized_desktop_buffers() {
        let open = 460 * 300 * 4;
        let closed = 360 * 32 * 4;
        let mut pixels = vec![217; open];
        prepare_patch(&mut pixels, closed);
        assert_eq!(pixels.len(), closed);
        assert!(pixels.capacity() <= closed * 2);
        assert!(pixels.iter().all(|&v| v == 0));
        let at_small_size = pixels.as_ptr();
        prepare_patch(&mut pixels, closed - 4);
        assert_eq!(pixels.as_ptr(), at_small_size);
    }

    #[test]
    fn crop_preserves_negative_coordinates_and_fractional_scale() {
        let body = Rect::from_min_max(egui::pos2(20., 8.), egui::pos2(80., 32.));
        let crop = Rect::from_min_max(egui::pos2(10.2, 4.7), egui::pos2(90.4, 40.));
        let data = Geometry::from_rects(body, crop, (-1200, 200), 1.5).unwrap();
        assert_eq!(
            (
                data.screen.x,
                data.screen.y,
                data.screen.width,
                data.screen.height
            ),
            (-1185, 207, 121, 53)
        );
        assert_eq!(data.body, [15., 5., 90., 36.]);
    }

    #[test]
    fn card_tone_follows_the_visible_body_instead_of_its_title_bar_or_padding() {
        let viewport = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(512., 320.));
        let card = Rect::from_min_max(egui::pos2(32., 4.), egui::pos2(480., 310.));
        let geometry = Geometry::from_rects(card, viewport, (-512, 0), 1.).unwrap();
        let mut bgra = vec![255; 512 * 320 * 4];
        for y in 92..310 {
            for x in 32..480 {
                let i = (y * 512 + x) * 4;
                bgra[i..i + 4].copy_from_slice(&[32, 32, 32, 255]);
            }
        }
        let tone = geometry.brightness(&bgra).unwrap();
        assert!(tone < 0.42, "bright header biased card tone to {tone}");
        let capsule = Rect::from_min_max(egui::pos2(60., 12.), egui::pos2(452., 45.));
        let small = Geometry::from_rects(capsule, viewport, (-512, 0), 1.).unwrap();
        let mut backdrop = Backdrop {
            valid: true, plate: Some(CleanPlate { geometry, brightness: tone, revision: 4, bgra }),
            ..Default::default()
        };
        assert_eq!(backdrop.current(small).unwrap().brightness, 1.);
        assert_eq!(backdrop.current(geometry).unwrap().brightness, tone);
    }

    #[test]
    fn protected_or_unavailable_pixels_do_not_bias_the_text_colour() {
        let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(32., 24.));
        let g = Geometry::from_rects(rect, rect, (0, 0), 1.).unwrap();
        assert_eq!(g.brightness(&[0, 0, 0, 0].repeat(32 * 24)), None);
        assert_eq!(
            g.brightness(&[255, 255, 255, 255].repeat(32 * 24)),
            Some(1.)
        );
    }
}
