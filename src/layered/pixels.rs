use eframe::{egui::Rect, egui_wgpu::capture::ReadbackRegion};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant},
};

pub const AMBIENT_READBACK: Duration = Duration::from_millis(33);

pub fn image_hash(size: [usize; 2], rgba: &[u8]) -> u64 {
    let mut hash = DefaultHasher::new();
    size.hash(&mut hash);
    hash.write(rgba);
    hash.finish()
}
pub(super) fn bytes([w, h]: [usize; 2]) -> Option<usize> {
    w.checked_mul(h)?.checked_mul(4).filter(|&n| n > 0)
}
pub fn has_real_alpha(size: [usize; 2], rgba: &[u8]) -> bool {
    if bytes(size) != Some(rgba.len()) {
        return false;
    }
    let stride = size[0] * 4;
    [3, stride - 1, rgba.len() - stride + 3, rgba.len() - 1]
        .into_iter()
        .any(|i| rgba[i] != 255)
}

pub fn readback_region(
    surface: [u32; 2],
    bounds: Rect,
    pixels_per_point: f32,
) -> Option<ReadbackRegion> {
    if !bounds.is_positive()
        || !bounds.is_finite()
        || !pixels_per_point.is_finite()
        || pixels_per_point <= 0.
    {
        return None;
    }
    fn axis(min: f32, max: f32, scale: f32, limit: u32) -> (u32, u32) {
        let to_grid = |cells: f32| (128. * cells).clamp(0., limit as f32) as u32;
        let start = to_grid(((min * scale - 2.) / 128.).floor());
        let end = to_grid(((max * scale + 2.) / 128.).ceil());
        (start, end.saturating_sub(start))
    }
    let (x, w) = axis(bounds.min.x, bounds.max.x, pixels_per_point, surface[0]);
    let (y, h) = axis(bounds.min.y, bounds.max.y, pixels_per_point, surface[1]);
    let size = [w, h];
    if w == 0 || h == 0 || size == surface {
        return None;
    }
    Some(ReadbackRegion {
        surface,
        origin: [x, y],
        size,
    })
}
pub fn readback_delay(
    last: Option<Instant>,
    now: Instant,
    interactive: bool,
    pace: Duration,
) -> Option<Duration> {
    if interactive {
        return None;
    }
    (last?.checked_add(pace.max(AMBIENT_READBACK))?)
        .checked_duration_since(now)
        .filter(|d| !d.is_zero())
}

type Vertex = (f32, f32);
fn crossings(vertices: &[Vertex], height: f32, cuts: &mut Vec<(f32, i32)>) {
    cuts.clear();
    let mut prev = *vertices.last().unwrap();
    for &next in vertices {
        if (next.1 <= height) != (prev.1 <= height) {
            let fraction = (height - prev.1) / (next.1 - prev.1);
            cuts.push((
                prev.0 + fraction * (next.0 - prev.0),
                if next.1 > prev.1 { 1 } else { -1 },
            ));
        }
        prev = next;
    }
    cuts.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
}
fn deposit(row: &mut [f32], left: usize, start: f32, end: f32) {
    let first = start.max(left as f32);
    let last = end.min((left + row.len()) as f32);
    if last <= first {
        return;
    }
    for x in first.floor() as usize..last.ceil() as usize {
        row[x - left] += (last.min((x + 1) as f32) - first.max(x as f32)) * 0.25;
    }
}
pub fn coverage_mask([width, height]: [usize; 2], polygons: &[Vec<Vertex>]) -> Vec<u8> {
    let Some(length) = width.checked_mul(height) else {
        return Vec::new();
    };
    let mut result = vec![0u8; length];
    if length == 0 {
        return result;
    }
    let mut cuts = Vec::new();
    let mut row = Vec::new();
    for poly in polygons.iter().filter(|v| v.len() >= 3) {
        let (mut xmin, mut xmax, mut ymin, mut ymax) = (
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
        );
        for &(x, y) in poly {
            xmin = xmin.min(x);
            xmax = xmax.max(x);
            ymin = ymin.min(y);
            ymax = ymax.max(y);
        }
        let left = (xmin.floor() as usize).min(width);
        let right = (xmax.ceil() as usize).min(width);
        let top = (ymin.floor() as usize).min(height);
        let bottom = (ymax.ceil() as usize).min(height);
        if left >= right || top >= bottom {
            continue;
        }
        row.resize(right - left, 0.);
        for y in top..bottom {
            row.fill(0.);
            for advance in [0.125, 0.375, 0.625, 0.875] {
                crossings(poly, y as f32 + advance, &mut cuts);
                let (mut winding, mut start) = (0, 0.);
                for &(x, step) in &cuts {
                    if winding == 0 {
                        start = x;
                    }
                    winding += step;
                    if winding == 0 {
                        deposit(&mut row, left, start, x);
                    }
                }
            }
            let dst = &mut result[y * width + left..y * width + right];
            for (pixel, alpha) in dst.iter_mut().zip(&row) {
                *pixel = (*pixel).max((alpha * 255.).round() as u8);
            }
        }
    }
    result
}
pub fn apply_mask(rgba: &[u8], mask: &[u8], out: &mut Vec<u8>) {
    let length = (rgba.len() / 4).min(mask.len()) * 4;
    out.clear();
    if out.capacity() > length.saturating_mul(3).max(256 * 1024) {
        out.shrink_to(length);
    }
    out.reserve(length);
    for (src, &a) in rgba.chunks_exact(4).zip(mask) {
        out.extend_from_slice(&[src[0].min(a), src[1].min(a), src[2].min(a), a]);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn odd_pixel_count_includes_the_last_pixel() {
        let first = vec![0; 12];
        let mut last = first.clone();
        last[11] = 255;
        assert_ne!(image_hash([3, 1], &first), image_hash([3, 1], &last));
        assert!(!has_real_alpha([usize::MAX, 2], &[]));
    }
    #[test]
    fn empty_mask_releases_an_old_card_sized_allocation() {
        let mut dst = vec![40; 1_200_000];
        apply_mask(&[12; 128], &[40; 32], &mut dst);
        assert_eq!(dst.len(), 128);
        assert!(dst.capacity() < 1024);
    }
}
