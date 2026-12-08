use crate::app::ShiftOccasion;
use std::f32::consts::TAU;

pub(super) const DURATION: f32 = 6.2;

#[derive(Clone, Copy, Debug)]
pub(super) struct Placement {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Placement {
    pub fn actor(width: i32, height: i32) -> Self {
        let h = (height as f32 * 0.55)
            .min(width as f32 * 0.86)
            .round()
            .max(5.) as i32;
        let w = (4 * h / 5).max(4);
        Self {
            x: (width - w) / 2,
            y: ((height as f32 * 0.51) as i32 - h / 2).max(0),
            w,
            h,
        }
    }

    pub fn gaze(self, x: i32, y: i32) -> [f32; 2] {
        [
            ((x - self.x) as f32 / self.w as f32 * 2. - 1.).clamp(-1., 1.),
            ((y - self.y) as f32 / self.h as f32 * 2. - 0.66).clamp(-1., 1.),
        ]
    }
}

pub(super) fn opacity(seconds: f32, reduced: bool) -> u8 {
    if reduced {
        return 237;
    }
    let ratio = (seconds / 0.42)
        .min((DURATION - seconds) / 0.52)
        .clamp(0., 1.);
    (237. * ratio * ratio * (3. - 2. * ratio)).round() as u8
}

type RGB = [u8; 3];
fn pack(c: RGB) -> u32 {
    u32::from_be_bytes([0, c[0], c[1], c[2]])
}
fn compose(a: u32, b: RGB, amount: f32) -> u32 {
    let alpha = (amount.clamp(0., 1.) * 256.) as u32;
    let rgb = pack(b);
    let blend = |mask: u32| (((a & mask) * (256 - alpha) + (rgb & mask) * alpha) >> 8) & mask;
    blend(0x00ff00ff) | blend(0x0000ff00)
}

#[derive(Clone, Copy)]
struct Dot {
    x: f32,
    y: f32,
}

struct Surface {
    w: usize,
    h: usize,
    pixels: Vec<u32>,
}

impl Surface {
    fn blank(w: usize, h: usize) -> Option<Self> {
        let len = w.checked_mul(h)?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(len).ok()?;
        pixels.resize(len, 0);
        Some(Self { w, h, pixels })
    }

    fn area(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        mut blend: impl FnMut(f32, f32, u32) -> u32,
    ) {
        let xs =
            (x0.floor().max(0.) as usize).min(self.w)..(x1.ceil().max(0.) as usize).min(self.w);
        let ys =
            (y0.floor().max(0.) as usize).min(self.h)..(y1.ceil().max(0.) as usize).min(self.h);
        if xs.is_empty() || ys.is_empty() {
            return;
        }
        for y in ys {
            let row = &mut self.pixels[y * self.w..(y + 1) * self.w];
            for (i, pixel) in row[xs.clone()].iter_mut().enumerate() {
                *pixel = blend((xs.start + i) as f32 + 0.5, y as f32 + 0.5, *pixel);
            }
        }
    }

    fn point(&self, x: f32, y: f32) -> Dot {
        Dot {
            x: x * self.w as f32,
            y: y * self.h as f32,
        }
    }

    fn glow(&mut self, at: Dot, rx: f32, ry: f32, color: RGB, alpha: f32) {
        if rx < 0.25 || ry < 0.25 {
            return;
        }
        self.area(at.x - rx, at.y - ry, at.x + rx, at.y + ry, |x, y, p| {
            let u = (x - at.x) / rx;
            let v = (y - at.y) / ry;
            let t = (1. - u * u - v * v).max(0.);
            compose(p, color, t * t * alpha)
        });
    }

    fn stroke(&mut self, a: Dot, b: Dot, width: f32, color: RGB, opacity: f32) {
        let radius = width * 0.5;
        let extent = radius + 1.;
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let length = (dx * dx + dy * dy).max(0.0001);
        self.area(
            a.x.min(b.x) - extent,
            a.y.min(b.y) - extent,
            a.x.max(b.x) + extent,
            a.y.max(b.y) + extent,
            |x, y, p| {
                let f = (((x - a.x) * dx + (y - a.y) * dy) / length).clamp(0., 1.);
                let u = x - a.x - f * dx;
                let v = y - a.y - f * dy;
                let coverage = (radius + 0.55 - (u * u + v * v).sqrt()).clamp(0., 1.);
                compose(p, color, coverage * opacity)
            },
        );
    }

    fn ring(&mut self, at: Dot, radius: f32, squash: f32, width: f32, color: RGB, strength: f32) {
        let d = radius + width + 1.;
        self.area(
            at.x - d,
            at.y - d * squash - 1.,
            at.x + d,
            at.y + d * squash + 1.,
            |x, y, p| {
                let a = x - at.x;
                let b = (y - at.y) / squash;
                let coverage =
                    (0.55 + 0.5 * width - ((a * a + b * b).sqrt() - radius).abs()).clamp(0., 1.);
                compose(p, color, strength * coverage)
            },
        );
    }
}

fn noise(seed: u32) -> f32 {
    let mut v = seed.wrapping_mul(0x7feb352d);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846ca68b);
    ((v ^ (v >> 16)) & 0xffff) as f32 / 65535.
}

pub(super) struct Backdrop {
    pub width: usize,
    pub height: usize,
    scene: ShiftOccasion,
    style: u8,
    pub(super) pay_progress: Option<f32>,
    base: Vec<u32>,
    frame: Surface,
}

impl Backdrop {
    #[cfg(test)]
    pub fn new(w:i32,h:i32,scene:ShiftOccasion)->Option<Self> { Self::styled(w,h,scene,0) }
    pub fn styled(w: i32, h: i32, scene: ShiftOccasion, style: u8) -> Option<Self> {
        if w <= 0 || h <= 0 {
            return None;
        }
        let scale = (1120. / w as f32).min(700. / h as f32).min(1.);
        let (width, height) = (
            (w as f32 * scale).round().max(1.) as usize,
            (h as f32 * scale).round().max(1.) as usize,
        );
        let mut frame = Surface::blank(width, height)?;
        prepare(&mut frame, scene, style);
        let mut base = Vec::new();
        base.try_reserve_exact(frame.pixels.len()).ok()?;
        base.extend_from_slice(&frame.pixels);
        Some(Self {
            width,
            height,
            scene,
            style,
            pay_progress:None,
            base,
            frame,
        })
    }

    pub fn render(&mut self, seconds: f32, reduced: bool, reaction: f32) -> &[u32] {
        self.frame.pixels.copy_from_slice(&self.base);
        match self.scene {
            ShiftOccasion::OffWork => {
                for (i, &(x, y, start, scale, color)) in SHELLS.iter().enumerate() {
                    let age = if reduced {
                        if i % 2 != 0 || i > 4 {
                            continue;
                        }
                        0.50 + 0.07 * i as f32
                    } else {
                        seconds - start
                    };
                    let scale = scale * self.pay_progress.map_or(1., |p| 0.78 + 0.44*p);
                    shell_style(&mut self.frame, i as u32, x, y, age, scale, color, self.style);
                }
            }
            ShiftOccasion::Lunch if self.style == 0 => steam(&mut self.frame, if reduced { 0.7 } else { seconds }),
            kind => motifs(&mut self.frame, kind, self.style, if reduced {0.7} else {seconds}),
        }
        if reaction > 0.01 {
            let center = self.frame.point(0.56, 0.43);
            let color = match self.scene {
                ShiftOccasion::FocusComplete => [252,199,122],
                ShiftOccasion::BreakComplete => [133,227,192],
                ShiftOccasion::Water => [122,222,232],
                ShiftOccasion::Stand => [255,201,124],
                ShiftOccasion::Lunch => [151, 96, 56],
                ShiftOccasion::OffWork => [242, 202, 136],
            };
            let travel = (1. - reaction) * self.height as f32 * 0.072;
            for i in 0..6 {
                let a = i as f32 * TAU / 6.;
                let distance =
                    (0.032 * self.height as f32 + travel) * (if reduced { 0.55 } else { 1. });
                let pt = Dot {
                    x: center.x + a.cos() * distance,
                    y: center.y + a.sin() * distance,
                };
                self.frame.stroke(
                    pt,
                    Dot {
                        x: pt.x + 2.2 * a.cos(),
                        y: pt.y + 2.2 * a.sin(),
                    },
                    1.5,
                    color,
                    reaction * 0.76,
                );
            }
        }
        &self.frame.pixels
    }
}

fn prepare(canvas: &mut Surface, scene: ShiftOccasion, style:u8) {
    let w = canvas.w as f32;
    let h = canvas.h as f32;
    let (top, bottom) = match scene {
        ShiftOccasion::OffWork => ([11, 17, 35], [29, 37, 58]),
        ShiftOccasion::FocusComplete => ([41,30,34], [86,55,35]),
        ShiftOccasion::BreakComplete => ([18,40,42], [35,78,70]),
        ShiftOccasion::Water => ([13,43,62], [32,94,112]),
        ShiftOccasion::Stand => ([47,38,67], [117,74,74]),
        ShiftOccasion::Lunch => [
            ([222,199,163],[192,154,123]), ([240,207,183],[203,153,135]),
            ([248,217,170],[207,157,103]), ([225,232,199],[155,191,159]),
            ([235,230,209],[173,197,178]), ([235,222,196],[193,172,146]),
        ][(style%6) as usize],
    };
    for (y, row) in canvas.pixels.chunks_exact_mut(canvas.w).enumerate() {
        row.fill(compose(pack(top), bottom, y as f32 / h));
    }
    match scene {
        ShiftOccasion::OffWork => {
            canvas.glow(
                canvas.point(0.25, 0.32),
                w * 0.48,
                h * 0.62,
                [51, 46, 88],
                0.59,
            );
            canvas.glow(
                canvas.point(0.79, 0.67),
                w * 0.52,
                h * 0.58,
                [37, 74, 79],
                0.59,
            );
            for i in 0..93 {
                let p = canvas.point(noise(17 * i + 2), noise(17 * i + 3) * 0.85);
                canvas.stroke(
                    p,
                    p,
                    0.5 + 1.15 * noise(17 * i + 4),
                    [166, 185, 195],
                    0.14 + 0.38 * noise(17 * i + 5),
                );
            }
            canvas.glow(
                canvas.point(0.5, 0.765),
                h * 0.22,
                h * 0.035,
                [3, 8, 19],
                0.86,
            );
        }
        ShiftOccasion::FocusComplete | ShiftOccasion::BreakComplete => {
            let glow = if scene == ShiftOccasion::FocusComplete { [175,111,64] } else { [62,149,122] };
            canvas.glow(canvas.point(0.48,0.65),w*0.65,h*0.74,glow,0.55);
        }
        ShiftOccasion::Water | ShiftOccasion::Stand => {
            let ink = if scene==ShiftOccasion::Water { [38,137,150] } else { [181,104,82] };
            canvas.glow(canvas.point(0.2,0.76),w*0.60,h*0.67,ink,0.65);
        }
        ShiftOccasion::Lunch if style != 0 => {
            canvas.glow(canvas.point(0.75,0.27),w*0.44,h*0.60,[255,245,213],0.52);
        }
        ShiftOccasion::Lunch => {
            canvas.glow(
                canvas.point(0.46, 0.29),
                w * 0.59,
                h * 0.64,
                [239, 222, 182],
                0.8,
            );
            canvas.glow(
                canvas.point(0.92, 0.07),
                w * 0.4,
                h * 0.73,
                [223, 170, 105],
                0.6,
            );
            // Cloth stripes stay at the edges and leave the face and eyes clear.
            for i in 0..11 {
                let x = -h * 0.65 + i as f32 * h * 0.058;
                canvas.stroke(
                    Dot { x, y: h },
                    Dot {
                        x: x + h * 0.37,
                        y: h * 0.51,
                    },
                    (h * 0.003).max(1.),
                    [136, 114, 91],
                    0.15,
                );
            }
            let plate = canvas.point(0.006, 0.72);
            let radius = h * 0.245;
            canvas.glow(plate, radius * 1.15, radius * 0.82, [250, 226, 178], 0.87);
            for (r, width, alpha) in [(1., 0.006, 0.44), (0.94, 0.003, 0.38), (0.75, 0.003, 0.34)] {
                canvas.ring(plate, radius * r, 0.73, h * width, [148, 118, 87], alpha);
            }
            let saucer = canvas.point(0.92, 0.72);
            canvas.ring(saucer, h * 0.13, 0.47, h * 0.0035, [136, 106, 77], 0.38);
            canvas.ring(
                Dot {
                    x: saucer.x,
                    y: saucer.y - h * 0.055,
                },
                h * 0.076,
                0.46,
                h * 0.008,
                [247, 222, 171],
                0.98,
            );
            canvas.glow(
                canvas.point(0.5, 0.775),
                h * 0.20,
                h * 0.031,
                [112, 88, 70],
                0.46,
            );
        }
    }
}

fn motifs(c: &mut Surface, kind: ShiftOccasion, style:u8, t:f32) {
    let h=c.h as f32;
    for side in [0.,1.] {
        let x=0.18+side*0.64;
        let phase=t*0.65+side;
        let p=c.point(x,0.61+phase.sin()*0.012);
        let pt=|dx:f32,dy:f32|Dot{x:p.x+dx*h,y:p.y+dy*h};
        let ink=[97,83,64];
        match (kind,style) {
            (ShiftOccasion::Lunch,1) => {
                for (dx,dy,rx,ry) in [(-0.06,0.,0.058,0.82),(0.055,-0.035,0.046,0.52),(0.055,0.04,0.046,0.52)] {
                    c.ring(pt(dx,dy),h*rx,ry,2.,ink,0.64);
                }
                for n in 0..5 { c.glow(pt(-0.08+n as f32*0.009,0.),h*0.007,h*0.017,[250,248,226],1.); }
            }
            (ShiftOccasion::Lunch,2) => {
                c.ring(p,h*0.108,0.46,2.3,ink,0.72);
                for n in 0..4 { c.ring(pt(0.,0.005),h*(0.026+n as f32*0.016),0.40,1.4,[185,126,47],0.8); }
                for d in [0.,0.013] { c.stroke(pt(0.012+d,0.),pt(0.104+d,-0.114),2.,ink,0.9); }
            }
            (ShiftOccasion::Lunch,3) => {
                for n in 0..8 {
                    let d=n as f32*0.03-0.10;
                    c.stroke(pt(d,-0.10),pt(d,0.11),h*0.007,[79,136,103],0.38);
                    c.stroke(pt(-0.10,d),pt(0.11,d),h*0.007,[79,136,103],0.38);
                }
            }
            (ShiftOccasion::Lunch,4) => {
                for (dx,dy) in [(-0.045,0.035),(0.044,-0.035)] {
                    let points=[pt(dx,dy-0.059),pt(dx+0.062,dy+0.042),pt(dx-0.062,dy+0.042)];
                    for i in 0..3 { c.stroke(points[i],points[(i+1)%3],3.,[78,103,89],0.82); }
                    c.stroke(pt(dx,dy+0.008),pt(dx,dy+0.04),h*0.019,[64,88,72],0.93);
                }
            }
            (ShiftOccasion::Lunch,_) => {
                c.ring(pt(0.065,0.),h*0.03,0.74,2.,ink,0.84);
                c.glow(p,h*0.066,h*0.044,[254,243,210],1.);
                c.ring(p,h*0.065,0.65,2.2,ink,0.88);
                c.ring(pt(0.,0.055),h*0.085,0.16,1.6,ink,0.5);
            }
            (ShiftOccasion::FocusComplete,_) => {
                // A finished clock with a check at its centre.
                let ink = [252,200,135];
                c.ring(p,h*0.082,1.,2.,ink,0.8);
                for i in 0..12 {
                    let a = i as f32 * TAU / 12.;
                    c.stroke(pt(0.070*a.cos(),0.070*a.sin()),pt(0.077*a.cos(),0.077*a.sin()),1.5,ink,0.72);
                }
                c.stroke(pt(-0.035,0.),pt(-0.009,0.025),2.8,ink,0.96);
                c.stroke(pt(-0.009,0.025),pt(0.045,-0.032),2.8,ink,0.96);
            }
            (ShiftOccasion::BreakComplete,_) => {
                let ink = [153,233,205];
                let breath = 0.083 + 0.007*phase.sin();
                c.ring(p,h*breath,1.,1.8,ink,0.6);
                c.stroke(pt(-0.019,-0.033),pt(0.033,0.),2.8,ink,0.93);
                c.stroke(pt(0.033,0.),pt(-0.019,0.033),2.8,ink,0.93);
                c.stroke(pt(-0.019,0.033),pt(-0.019,-0.033),2.8,ink,0.93);
            }
            (ShiftOccasion::Water,0) => for n in 0..4 {
                let a=(phase*0.25+n as f32/4.).fract();
                c.ring(p,h*(0.018+0.145*a),0.47,1.8,[150,232,237],0.85*(1.-a));
            },
            (ShiftOccasion::Water, style) => for n in 0..12 {
                let a=(phase*0.18+noise(n+12)).fract();
                let at=pt((noise(n+51)-0.5)*0.23,if style==1 {a*0.44-0.22} else {0.22-a*0.44});
                if style==1 { c.stroke(at,Dot{x:at.x-h*0.009,y:at.y+h*0.026},1.8,[147,220,232],0.68); }
                else { c.ring(at,h*(0.005+0.015*noise(n+8)),1.,1.5,[175,237,232],0.76); }
            },
            (ShiftOccasion::Stand,0) => for n in 0..4 {
                let y=n as f32*0.035;
                let mid=pt(0.,-0.10+y+phase.sin()*0.018);
                c.stroke(pt(-0.10,y),mid,2.,[255,205,156],0.65);
                c.stroke(mid,pt(0.10,y),2.,[255,205,156],0.65);
            },
            (ShiftOccasion::Stand,1) => for n in 0..6 {
                let at=pt(if n%2==0 {-0.035} else {0.035},0.14-n as f32*0.060);
                c.glow(at,h*0.016,h*0.031,[255,220,180],0.64+0.26*(phase-n as f32).cos());
            },
            (ShiftOccasion::Stand,_) => {
                c.glow(p,h*0.074,h*0.074,[252,196,130],0.97);
                for n in 0..14 {
                    let a=n as f32*TAU/14.; let r=0.102+phase.sin()*0.009;
                    c.stroke(pt(r*a.cos(),r*a.sin()),pt((r+0.021)*a.cos(),(r+0.021)*a.sin()),2.,[255,219,168],0.76);
                }
            }
            _=>{}
        }
    }
}

const SHELLS: &[(f32, f32, f32, f32, RGB)] = &[
    (0.20, 0.36, 0.60, 0.94, [242, 192, 131]),
    (0.78, 0.27, 1.27, 1.0, [156, 210, 205]),
    (0.69, 0.40, 2.04, 0.68, [227, 164, 179]),
    (0.14, 0.54, 2.80, 0.75, [155, 184, 223]),
    (0.83, 0.48, 3.43, 1.12, [242, 196, 133]),
    (0.27, 0.23, 4.37, 1.02, [199, 167, 222]),
    (0.73, 0.38, 4.95, 0.93, [138, 204, 190]),
];

fn shell_style(canvas: &mut Surface, index: u32, x: f32, y: f32, age: f32, scale: f32, color: RGB, style:u8) {
    let origin = canvas.point(x, y);
    let h = canvas.h as f32;
    if (-0.50..0.).contains(&age) {
        let lead = (-age / 0.50).powi(2) * h * 0.44;
        let tip = Dot {
            x: origin.x + lead * 0.03,
            y: origin.y + lead,
        };
        canvas.stroke(
            tip,
            Dot {
                x: tip.x + 0.4,
                y: tip.y + 0.018 * h,
            },
            1.25,
            color,
            0.70,
        );
        return;
    }
    if !(0.0..1.66).contains(&age) {
        return;
    }
    let alpha = (1. - age / 1.66).powf(0.85);
    canvas.glow(
        origin,
        (h * 0.08 * scale).max(1.),
        (h * 0.066 * scale).max(1.),
        color,
        0.19 * alpha,
    );
    for n in 0..41 {
        let seed = index * 327 + n * 13;
        let a = (n as f32 + 0.43 * noise(seed + 2)) * TAU / 41.;
        let reach = h * (0.095 + 0.10 * noise(seed + 4)) * scale;
        let spot = |t: f32| {
            let radius = reach * (1. - (-2.5 * t).exp());
            let (dx,dy,gravity) = match style {
                1 => (a.cos()*0.88, -a.sin().abs(), 0.13),
                2 => { let r = if n%2==0 { 1. } else { 0.58 }; (a.cos()*r, a.sin()*r*0.8,0.015) },
                3 => ((a+t*1.7).cos(),(a+t*1.7).sin(),0.015),
                4 => (a.sin().powi(3),-(13.*a.cos()-5.*(2.*a).cos()-2.*(3.*a).cos()-(4.*a).cos())/16.,0.016),
                5 => { let fan=a*0.41+0.28; (fan.cos()*1.1,-fan.sin(),0.043) },
                _ => (a.cos(),a.sin(),0.036),
            };
            let radius=if matches!(style,2|4) { h*0.15*scale*(1.-(-2.5*t).exp()) } else {radius};
            Dot { x: origin.x+dx*radius, y: origin.y+dy*radius+h*gravity*t*t }
        };
        let end = spot(age);
        let middle = spot((age - 0.13).max(0.));
        let tail = spot((age - 0.37).max(0.));
        canvas.stroke(tail, middle, 1.25, color, alpha * 0.63);
        canvas.stroke(
            middle,
            end,
            1.6 + noise(seed) * 0.74,
            color,
            alpha.min(1.).sqrt(),
        );
        if n % 3 == 0 {
            canvas.stroke(end, end, 2.4, [249, 227, 184], alpha.sqrt());
        }
    }
}

fn steam(canvas: &mut Surface, seconds: f32) {
    let h = canvas.h as f32;
    let base = canvas.point(0.92, 0.635);
    for thread in 0..3 {
        let draw = |t: f32| Dot {
            x: base.x
                + ((thread as f32 - 1.) * 0.022
                    + (t * 4.2 + seconds * 0.83 + thread as f32 * 1.7).sin() * 0.012)
                    * h,
            y: base.y - t * h * (0.105 + thread as f32 * 0.011),
        };
        for n in 1..15 {
            let t = n as f32 / 14.;
            canvas.stroke(
                draw((n - 1) as f32 / 14.),
                draw(t),
                (h * 0.004).max(1.),
                [252, 234, 197],
                (1. - t) * 0.60,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reduced_fireworks_are_steady_and_keep_the_subject_area_free() {
        let mut art = Backdrop::new(1000, 500, ShiftOccasion::OffWork).unwrap();
        let first = art.render(0.9, true, 0.).to_vec();
        assert_eq!(first, art.render(4.1, true, 0.));
        assert_ne!(first, art.render(1.1, false, 0.));
        assert_eq!(first[250 * 1000 + 500], art.base[250 * 1000 + 500]);
    }

    #[test]
    fn all_reminder_styles_render_distinct_frames() {
        use std::{collections::HashSet,hash::{DefaultHasher,Hasher,Hash}};
        for (kind,count) in [(ShiftOccasion::OffWork,6),(ShiftOccasion::Lunch,6),(ShiftOccasion::Water,3),(ShiftOccasion::Stand,3),(ShiftOccasion::FocusComplete,1),(ShiftOccasion::BreakComplete,1)] {
            let mut seen=HashSet::new();
            for style in 0..count {
                let mut art=Backdrop::styled(480,270,kind,style).unwrap();
                let pixels=art.render(1.48,false,0.);
                let mut hash=DefaultHasher::new();pixels.hash(&mut hash);
                assert!(seen.insert(hash.finish()),"{kind:?} {style}");
                if let Some(dir)=std::env::var_os("DABAI_SCENE_REVIEW_DIR") {
                    let rgb:Vec<u8>=pixels.iter().flat_map(|x|[(x>>16) as u8,(x>>8) as u8,*x as u8]).collect();
                    image::save_buffer(std::path::Path::new(&dir).join(format!("scene-{kind:?}-{style}.png")), &rgb,480,270,image::ColorType::Rgb8).unwrap();
                }
            }
        }
    }

    #[test]
    fn wide_and_portrait_displays_keep_the_entire_character_visible() {
        for (w, h) in [(360, 800), (1920, 1080), (5120, 1440)] {
            let r = Placement::actor(w, h);
            assert!(r.x >= 0 && r.y >= 0 && r.x + r.w <= w && r.y + r.h <= h);
            assert_eq!(r.w, 4 * r.h / 5);
            let mut bg = Backdrop::new(w, h, ShiftOccasion::Lunch).unwrap();
            assert!(bg.render(1., false, 0.).len() <= 1120 * 700);
        }
        assert_eq!(opacity(0., false), 0);
        assert_eq!(opacity(DURATION, false), 0);
        assert_eq!(opacity(3., false), 237);
    }
}
