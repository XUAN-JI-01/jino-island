// The transition surface consumes a top-down, premultiplied RGBA view. Keep that
// contract local so a failed readback can never be mistaken for a valid frame.
use eframe::glow::{self, HasContext};
use windows::Win32::Foundation::RECT;

struct Raster {
    pitch: usize,
    bytes: usize,
}

impl Raster {
    fn new(width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let pitch = usize::try_from(width).ok()?.checked_mul(4)?;
        Some(Self {
            pitch,
            bytes: pitch.checked_mul(height as usize)?,
        })
    }
}

struct ReadBuffer<'a> {
    gl: &'a glow::Context,
    original: u32,
}

impl Drop for ReadBuffer<'_> {
    fn drop(&mut self) {
        unsafe {
            self.gl.read_buffer(self.original);
        }
    }
}

fn readable_default_surface(gl: &glow::Context, dims: [i32; 2], pitch: usize) -> bool {
    if gl.version().is_embedded || gl.version().major < 3 {
        return false;
    }
    unsafe {
        if gl.get_error() != glow::NO_ERROR {
            return false;
        }
        let mut viewport = [0; 4];
        gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
        if viewport != [0, 0, dims[0], dims[1]] {
            return false;
        }
        let alignment = gl.get_parameter_i32(glow::PACK_ALIGNMENT);
        let packed = matches!(alignment, 1 | 2 | 4 | 8) && pitch % alignment as usize == 0;
        const UNUSED: [u32; 5] = [
            glow::READ_FRAMEBUFFER_BINDING,
            glow::PIXEL_PACK_BUFFER_BINDING,
            glow::PACK_ROW_LENGTH,
            glow::PACK_SKIP_ROWS,
            glow::PACK_SKIP_PIXELS,
        ];
        packed
            && gl.get_parameter_i32(glow::DOUBLEBUFFER) != 0
            && UNUSED.into_iter().all(|p| gl.get_parameter_i32(p) == 0)
            && gl.get_error() == glow::NO_ERROR
    }
}

#[derive(Default)]
struct Coverage {
    seen: bool,
    hole: bool,
}

impl Coverage {
    fn inspect(&mut self, row: &[u8]) -> bool {
        row.chunks_exact(4).all(|px| {
            let alpha = px[3];
            self.seen |= alpha != 0;
            self.hole |= alpha != 255;
            px[0].max(px[1]).max(px[2]) <= alpha
        })
    }
}

fn top_down(pixels: &mut [u8], pitch: usize) -> bool {
    let middle = (pixels.len() / pitch / 2) * pitch;
    let (upper, rest) = pixels.split_at_mut(middle);
    let (center, lower) = rest.split_at_mut(rest.len() - middle);
    let mut coverage = Coverage::default();
    if !coverage.inspect(center) {
        return false;
    }
    for (first, last) in upper
        .chunks_exact_mut(pitch)
        .zip(lower.rchunks_exact_mut(pitch))
    {
        if !coverage.inspect(first) || !coverage.inspect(last) {
            return false;
        }
        first.swap_with_slice(last);
    }
    coverage.seen && coverage.hole
}

pub(crate) fn read_front(gl: &glow::Context, w: i32, h: i32, out: &mut Vec<u8>) -> bool {
    let Some(layout) = Raster::new(w, h) else {
        return false;
    };
    if !readable_default_surface(gl, [w, h], layout.pitch) {
        return false;
    }
    if out
        .try_reserve_exact(layout.bytes.saturating_sub(out.len()))
        .is_err()
    {
        return false;
    }
    // A driver which declines the read must never expose a previous transition.
    out.clear();
    out.resize(layout.bytes, 0);
    unsafe {
        let restore = ReadBuffer {
            gl,
            original: gl.get_parameter_i32(glow::READ_BUFFER) as u32,
        };
        gl.read_buffer(glow::FRONT);
        if gl.get_error() != glow::NO_ERROR {
            return false;
        }
        gl.read_pixels(
            0,
            0,
            w,
            h,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelPackData::Slice(Some(out)),
        );
        let ok = gl.get_error() == glow::NO_ERROR;
        drop(restore);
        if !ok || gl.get_error() != glow::NO_ERROR {
            return false;
        }
    }
    top_down(out, layout.pitch)
}

pub(crate) fn mask_outside_rect(raw: &mut [u8], w: i32, h: i32, clip: RECT) -> bool {
    let Some(layout) = Raster::new(w, h) else {
        return false;
    };
    if layout.bytes != raw.len() {
        return false;
    }
    let x = (clip.left.clamp(0, w) as usize * 4)..(clip.right.clamp(0, w) as usize * 4);
    let y = (clip.top.clamp(0, h) as usize * layout.pitch)
        ..(clip.bottom.clamp(0, h) as usize * layout.pitch);
    if x.is_empty() || y.is_empty() {
        raw.fill(0);
        return false;
    }
    let (above, remainder) = raw.split_at_mut(y.start);
    let (inside, below) = remainder.split_at_mut(y.len());
    above.fill(0);
    below.fill(0);
    let mut visible = false;
    for row in inside.chunks_exact_mut(layout.pitch) {
        let (left, remainder) = row.split_at_mut(x.start);
        let (content, right) = remainder.split_at_mut(x.len());
        left.fill(0);
        right.fill(0);
        visible |= content.chunks_exact(4).any(|p| p[3] != 0);
    }
    visible
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_a_three_row_premultiplied_image() {
        let mut bytes = [0, 0, 0, 0, 12, 4, 3, 16, 255, 1, 3, 255];
        assert!(top_down(&mut bytes, 4));
        assert_eq!(bytes, [255, 1, 3, 255, 12, 4, 3, 16, 0, 0, 0, 0]);
        assert!(!top_down(&mut [4, 0, 0, 1], 4));
        assert!(!top_down(&mut [0, 0, 0, 255], 4));
        assert!(!top_down(&mut [0; 4], 4));
    }

    #[test]
    fn clips_both_axes_and_measures_the_surviving_alpha() {
        let mut data = [24; 4 * 3 * 2];
        let rect = RECT {
            left: 1,
            top: -3,
            right: 6,
            bottom: 1,
        };
        assert!(mask_outside_rect(&mut data, 3, 2, rect));
        assert_eq!(&data[..4], &[0; 4]);
        assert_eq!(&data[4..12], &[24; 8]);
        assert_eq!(&data[12..], &[0; 12]);
        assert!(!mask_outside_rect(
            &mut data,
            3,
            2,
            RECT { left: 7, ..rect }
        ));
        assert_eq!(data, [0; 24]);
    }
}
