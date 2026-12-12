//! Authored actions on the fixed LED grid. Every cell is off or fully opaque.
use super::{CellPose, Color32, Duration};

fn timing(id: usize) -> Option<(f32, f32)> {
    Some(match id {
        0 | 32 => (5.2, 1.35),
        4 => (2.6, 1.02),
        6 => (3.0, 0.70),
        7 => (2.1, 1.65),
        13 => (2.8, 1.10),
        11 | 18 | 22 | 33 => (3.7, 0.85),
        _ => return None,
    })
}
pub(super) fn wake(id: usize, time: f64) -> Duration {
    let Some((period, active)) = timing(id) else {
        return Duration::MAX;
    };
    let phase = time.rem_euclid(f64::from(period)) as f32;
    Duration::from_secs_f32(if phase < active {
        1. / 18.
    } else {
        (period - phase).max(0.015)
    })
}
/// Switch complete cells in a spatial order. The last part of the old face
/// remains visible until the feature taking its place has been drawn.
pub(super) fn switch_at(to: usize, x: usize, y: usize, cell: u8) -> f32 {
    let x = x as f32;
    let y = y as f32;
    let fine = (x * 0.009 + y * 0.006).fract();
    match to {
        6 if cell == b'3' => 0.76 + fine,
        6 => 0.12 + 0.055 * y + 0.035 * (7. - (x - 7.).abs()) + fine,
        13 if cell == b'2' => 0.08 + 0.045 * y + 0.012 * (x - 6.).abs(),
        13 => 0.48 + 0.035 * y + fine,
        4 => {
            0.18 + 0.085 * ((if x < 7. { x - 3. } else { x - 11. }).abs() + (y - 3.).abs()).min(7.)
                + fine
        }
        7 if cell == b'4' => 0.42 + 0.045 * y,
        _ => 0.025 + 0.093 * y + 0.009 * x,
    }
    .clamp(0.03, 0.97)
}

pub(super) struct Lights {
    id: usize,
    phase: Option<f32>,
}
impl Lights {
    pub(super) fn new(id: usize, time: Option<f64>) -> Self {
        let phase =
            timing(id).and_then(|(period, _)| Some(time?.rem_euclid(f64::from(period)) as f32));
        Self { id, phase }
    }
    pub(super) fn pixel(&self, pose: &CellPose, x: usize, y: usize, dark: bool) -> Color32 {
        let base = pose.pixel(x, y, dark);
        let Some(t) = self.phase else {
            if self.id == 4 && y <= 5 && base.a() != 0 {
                return if dark {
                    Color32::from_rgb(127, 82, 100)
                } else {
                    Color32::from_rgb(255, 164, 201)
                };
            }
            return base;
        };
        let cell = pose.pattern[y][x];
        let off = Color32::TRANSPARENT;
        let palette = |r: u8, g: u8, b: u8| {
            if dark {
                Color32::from_rgb(r / 2, g / 2, b / 2)
            } else {
                Color32::from_rgb(r, g, b)
            }
        };
        match self.id {
            0 | 32 if t < 1.35 && cell == b'1' && base.a() != 0 => {
                for (eye, &[l, top, r, bottom]) in pose.eyes.iter().enumerate() {
                    let (l, r, top, bottom) =
                        (l as usize, r as usize, top as usize, bottom as usize);
                    if x < l || x > r || y < top || y > bottom {
                        continue;
                    }
                    let height = bottom - top + 1;
                    let index = if x == l { y - top } else { height + bottom - y };
                    let chasing = ((t * 13.) as usize + eye * 2) % (height * 2);
                    if index == chasing {
                        return off;
                    }
                }
            }
            4 if y <= 5 => {
                let eye = usize::from(x >= 7);
                let dx = (x as i16 - if eye == 0 { 3 } else { 11 }).abs();
                let contraction = if (0.08..0.24).contains(&t) || (0.48..0.62).contains(&t) {
                    2
                } else if (0.0..0.33).contains(&t) || (0.40..0.72).contains(&t) {
                    1
                } else {
                    0
                };
                let shape = match contraction {
                    2 => matches!((dx, y), (1, 2) | (0..=1, 3) | (0, 4)),
                    1 => cell == b'1' && dx < 2 && y <= 4,
                    _ => cell == b'1',
                };
                let lid = pose.lids[eye];
                if !shape || (lid > 0.45 && y < 3) || (lid > 0.82 && y > 3) {
                    return off;
                }
                return if t < 0.32 {
                    palette(255, 116, 170)
                } else if t < 0.72 {
                    palette(255, 144, 191)
                } else {
                    palette(255, 164, 201)
                };
            }
            7 if y >= 5 && matches!(x, 2 | 3 | 11 | 12) && (cell == b'4' || cell == b'0') => {
                let left = x < 7;
                let local = (t - if left { 0.05 } else { 0.59 }).rem_euclid(2.1);
                let head = 5 + (local * 4.8) as usize;
                let main = x == if left { 2 } else { 12 };
                if (main && y == head && head <= 9)
                    || (y == 5 && local > 1.50 && main)
                    || (y == head.saturating_sub(1) && main && head <= 8 && local > 0.24)
                    || (!main && y == 5 && local > 1.82)
                {
                    return palette(141, 218, 247);
                }
                return off;
            }
            13 if (0.18..0.39).contains(&t) || (0.65..0.90).contains(&t) => {
                for (eye, &[l, top, r, bottom]) in pose.eyes.iter().enumerate() {
                    if x >= l as usize
                        && x <= r as usize
                        && y >= top as usize
                        && y <= bottom as usize
                    {
                        if pose.lids[eye] > 0.45 {
                            return base;
                        }
                        let smile = if y == top as usize {
                            x == (usize::from(l) + usize::from(r)) / 2
                        } else {
                            x == usize::from(l) || x == usize::from(r)
                        };
                        return if smile {
                            if dark {
                                Color32::from_gray(32)
                            } else {
                                Color32::WHITE
                            }
                        } else {
                            off
                        };
                    }
                }
            }
            6 if cell == b'3' && t < 0.70 => {
                if t < 0.14 && y == 0 {
                    return off;
                }
                return palette(255, if t < 0.36 { 84 } else { 113 }, 84);
            }
            11 | 18 | 22 | 33
                if cell > b'1' && t < 0.85 && (x + 2 * y) % 7 == (t * 10.) as usize % 7 =>
            {
                return off
            }
            _ => {}
        }
        base
    }
}
