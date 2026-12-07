use super::{mix, Card};
use eframe::egui::{Color32, Mesh, Shape};

const POSITIVE: [f32; 11] = [0.32, 0.65, 1., 1.5, 2.4, 3.4, 4.6, 6.2, 8.2, 11., 16.];
const ROWS: usize = 2 * POSITIVE.len() + 1;
fn height(row: usize) -> f32 {
    match row.cmp(&POSITIVE.len()) {
        std::cmp::Ordering::Less => -POSITIVE[POSITIVE.len() - row - 1],
        std::cmp::Ordering::Greater => POSITIVE[row - POSITIVE.len() - 1],
        _ => 0.,
    }
}
fn gaussian(value: f32) -> f32 {
    (-value.powi(2)).exp()
}
fn edge(t: f32) -> f32 {
    let x = t.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
struct Ink {
    colors: [[f32; 3]; 5],
    gain: [f32; 5],
    filter: f32,
    thick: f32,
    hot: f32,
}
impl Ink {
    fn color(&self, factors: [f32; 5]) -> Color32 {
        let (mut rgb, mut remaining) = ([0f32; 3], 1f32);
        for ((gain, c), factor) in self.gain.iter().zip(&self.colors).zip(factors) {
            let a = (gain * factor).clamp(0., 1.);
            if a <= 0.002 {
                continue;
            }
            for (channel, &v) in rgb.iter_mut().zip(c) {
                *channel += v * a * remaining;
            }
            remaining *= 1. - a;
        }
        let opacity = 1. - remaining;
        if opacity <= 0.0001 {
            return Color32::TRANSPARENT;
        }
        let inv = 1. / opacity;
        let [r, g, b] = rgb.map(|v| (v * inv * 255.).clamp(0., 255.) as u8);
        Color32::from_rgba_unmultiplied(r, g, b, (opacity * 255.) as u8)
    }
    fn filtered(&self, dy: f32, width: f32) -> f32 {
        let v = width * width + self.filter;
        width / v.sqrt() * (-dy * dy / v).exp()
    }
}
struct Column {
    distance: f32,
    back: f32,
    start: f32,
    halo_width: f32,
    band_width: f32,
    core_x: f32,
    core_y: f32,
    needle_x: f32,
}
impl Column {
    fn at(x: f32, begin: f32, head: f32, ink: &Ink) -> Self {
        let distance = head - x;
        let ratio = distance.max(0.) / (30. + 26. * ink.hot);
        let spread = ratio.min(1.);
        Self {
            distance,
            back: (-ratio.powf(1.35)).exp(),
            start: edge((x - begin) / 6.),
            halo_width: (ink.thick * 1.15 + 1.4 * ink.hot) * (0.40 + 0.60 * spread),
            band_width: ink.thick * 0.46 * (0.48 + 0.52 * spread) / 1.2f32.sqrt(),
            core_x: (distance / (ink.thick * 1.1 * (0.60 + 0.40 * spread))).powi(2),
            core_y: ink.thick * 0.9 * (0.5 + 0.5 * spread),
            needle_x: (-1.2 * (distance / (ink.thick * 0.85)).powi(2)).exp(),
        }
    }
    fn pixel(&self, dy: f32, ink: &Ink) -> Color32 {
        let inside = edge(1. - (dy.abs() - self.distance) / 6.);
        let front = inside * self.start;
        let tail = self.back * front;
        let band = ink.filtered(dy, self.band_width);
        let core = (-1.4 * (self.core_x + (dy / self.core_y).powi(2))).exp();
        ink.color([
            tail * gaussian(dy / self.halo_width),
            front * band,
            tail * band,
            inside * core,
            self.needle_x * ink.filtered(dy, ink.thick * 0.32 / 1.2f32.sqrt()),
        ])
    }
}
pub fn chase(c: &Card, start: f32, head: f32, y: f32, thick: f32, tint: Color32, hot: f32) {
    let distance = head - start;
    if !distance.is_finite() || distance < 0.5 {
        return;
    }
    let hot = hot.clamp(0., 1.);
    let pixel = 1. / (c.s * c.ui.ctx().pixels_per_point()).max(0.1);
    let colors = [0.34, 0.46, 0.66, 0.90, 0.97].map(|blend| {
        let col = mix(tint, Color32::WHITE, blend);
        [col.r(), col.g(), col.b()].map(|v| f32::from(v) / 255.)
    });
    let ink = Ink {
        colors,
        hot,
        thick: thick.max(1.),
        filter: pixel * pixel / 6.,
        gain: [
            0.045 + 0.045 * hot,
            0.26 + 0.10 * hot,
            0.16 + 0.16 * hot,
            0.24 + 0.22 * hot,
            0.50 + 0.30 * hot,
        ],
    };
    let back = distance.ceil().max(2.) as usize;
    let cols = back + 11;
    let mut mesh = Mesh::default();
    mesh.vertices.reserve_exact(ROWS * cols);
    mesh.indices.reserve_exact((ROWS - 1) * (cols - 1) * 6);
    for i in 0..cols {
        let x = if i <= back {
            start + distance * i as f32 / back as f32
        } else {
            head + 6. * (i - back) as f32 / 10.
        };
        let column = Column::at(x, start, head, &ink);
        for j in 0..ROWS {
            let dy = height(j);
            mesh.colored_vertex(c.pos(x, y + dy), column.pixel(dy, &ink));
            if i > 0 && j > 0 {
                let bottom = (i * ROWS + j) as u32;
                let left = bottom - ROWS as u32;
                mesh.indices.extend_from_slice(&[
                    left - 1,
                    bottom - 1,
                    bottom,
                    left - 1,
                    bottom,
                    left,
                ]);
            }
        }
    }
    c.painter.add(Shape::mesh(mesh));
}
