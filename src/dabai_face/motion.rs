//! Authored actions on the fixed LED grid. Every cell is off or fully opaque.
use super::{CellPose, Color32, Duration};

fn timing(id: usize) -> Option<(f32, f32)> {
    Some(match id {
        0 | 32 => (5.2, 1.35),
        4 => (2.6, 1.02),
        6 => (3.0, 0.70),
        7 => (2.1, 1.65),
        13 => (19., 1.04),
        11 | 18 | 22 | 33 => (3.7, 0.85),
        80..=83 | 88 => (3.6, 2.45),
        25 | 27 | 29 | 43..=45 | 51 | 74 | 77 | 84 | 103 | 111 | 121 | 123 | 143 | 153 | 158 => (4.2, 1.9),
        _ => super::transition::idle_timing(id),
    })
}
pub(super) fn wake(id: usize, time: f64) -> Duration {
    let Some((period, active)) = timing(id) else {
        return Duration::MAX;
    };
    let phase = time.rem_euclid(f64::from(period)) as f32;
    let wake=|phase:f32,active:f32,period:f32| if phase<active {1./18.}else{(period-phase).max(0.015)};
    if id == 13 { return Duration::from_secs_f32(wake(phase,active,period)); }
    let (p,a)=super::transition::idle_timing(id);
    Duration::from_secs_f32(wake(phase,active,period).min(wake(time.rem_euclid(f64::from(p)) as f32,a,p)))
}
pub(super) struct Lights {
    pub(super) id: usize,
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
            if self.id == 4 && y <= 5 && base.a() != 0 && !pose.glint.contains(&Some((x as u8,y as u8))) {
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
                        return palette(116,213,255);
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
            13 if (0.22..0.82).contains(&t) => {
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
            11 | 18 | 22 | 33 if cell > b'1' && t < 0.85 => {
                // Keep the silhouette solid while the coloured accents brighten.
                let beat = (std::f32::consts::PI * t / 0.85).sin().powi(2);
                return crate::paint::mix(base, palette(255, 244, 205), 0.54 * beat);
            }
            _ => {}
        }
        base
    }
}

/// Animate the object on the same fixed grid. Changes here are confined to
/// accessory cells, so blinking can't erase a symbol or move the whole face.
pub(super) fn accessories(frame: &mut super::transition::Frame, id: usize, time: f64, dark: bool) {
    let Some((period, active)) = timing(id) else { return };
    let phase = time.rem_euclid(f64::from(period)) as f32;
    if phase >= active { return; }
    let t = phase / active;
    let clear = Color32::TRANSPARENT;
    let sky = if dark { Color32::from_rgb(70,109,123) } else { Color32::from_rgb(141,218,247) };
    let light = if dark { Color32::from_rgb(120,110,91) } else { Color32::from_rgb(255,241,175) };
    match id {
        80 | 81 | 83 | 88 => {
            // Drizzle falls in drops, heavy rain slants, flakes drift, hail bounces.
            frame[7*15..].fill(clear);
            let tick = (phase * match id { 80=>5.,81=>9.,83=>3.,_=>6. }) as usize;
            for (k, x) in [2, 5, 8, 12].into_iter().enumerate() {
                let row = (tick + k*2) % 4;
                match id {
                    80 if row < 3 => frame[(7+row)*15+x]=sky,
                    81 => {
                        for dy in 0..3 {
                            if (dy+4-row)%4 < 2 {frame[(7+dy)*15 + x+1-dy/2]=sky;}
                        }
                    }
                    83 => {
                        let y=7+row.min(2);
                        let x=x+usize::from((tick+k)%4<2);
                        frame[y*15+x]=sky;
                        if row==1 {
                            for offset in [1,15] { frame[y*15+x-offset]=sky; frame[y*15+x+offset]=sky; }
                        }
                    }
                    88 => {
                        let y=7+[0,1,2,1][row];
                        frame[y*15+x]=sky;
                        frame[y*15+x+1]=sky;
                    }
                    _=>{}
                }
            }
        }
        82 => {
            let flash=(0.22..0.31).contains(&t) || (0.36..0.41).contains(&t);
            if flash {
                for p in &mut frame[5*15..] {
                    if p.a()!=0 && *p!=sky { *p=light; }
                }
            }
        }
        84 => {
            for (y, delta) in [(0,1), (6,14), (8,1)] {
                frame[y*15..(y+1)*15].rotate_right((delta*(t*5.) as usize)%15);
            }
        }
        25 | 27 | 29 | 43..=45 | 51 | 74 | 77 | 103 | 111 | 121 | 123 | 143 | 153 | 158 => {
            let white=if dark { Color32::from_gray(32) } else { Color32::WHITE };
            for (i,c) in frame.iter_mut().enumerate() {
                if *c==white || c.a()==0 { continue; }
                let (x,y)=((i%15) as f32,(i/15) as f32);
                let wave = match id {
                    27 => 1.-((x-18.*t).abs()/3.).min(1.),
                    29 | 51 | 111 => 1.-((y-10.+13.*t).abs()/2.8).min(1.),
                    43..=45 => 1.-((x-7.-10.*(t*2.).fract()).abs()/2.).min(1.),
                    103 | 153 => {
                        let a=(y-4.).atan2(x-6.)/std::f32::consts::TAU;
                        1.-(7.*((a-t+0.5).rem_euclid(1.)-0.5).abs()).min(1.)
                    }
                    121 => 1.-((y-10.*t).abs()/2.).min(1.),
                    158 => 1.-((y-9.+t*6.).abs()/2.).min(1.),
                    74 => if (x<7.) == ((t*8.) as usize%2==0) { 1. } else { 0. },
                    _ => (t*2.*std::f32::consts::PI).sin().powi(2),
                };
                *c=crate::paint::mix(*c,light,wave*0.74);
            }
        }
        _=>{}
    }
}
