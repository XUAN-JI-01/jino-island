use super::*;

fn edge(c: &Card, [x, y, w, h]: [f32; 4], round: f32, hue: Color32, lit: bool) {
    let accent = if lit { mix(hue, INK, 0.22) } else { hue };
    c.stroke(
        x + 0.5,
        y + 0.5,
        (w - 1.).max(0.),
        (h - 1.).max(0.),
        round,
        0.8,
        alpha(accent, if lit { 0.7 } else { 0.25 }),
    );
    if w > 2. * round + 1. {
        c.seg(
            (x + round, y + h - 1.),
            (x + w - round, y + h - 1.),
            1.,
            alpha(accent, if lit { 0.8 } else { 0.15 }),
        );
    }
}

/// A single mesh covers the cells in each illuminated region, including hundreds of cells in the memory bar.
fn grain(
    c: &Card,
    [x, y, w, h]: [f32; 4],
    clip: [f32; 4],
    hue: Color32,
    time: f64,
    load: f32,
    seed: u32,
    dim: f32,
) {
    let [left, top, width, height] = clip;
    if width < 1. || height < 1. || w < 2. || h < 2. {
        return;
    }
    const SPACING: f32 = 3.;
    let across = (w / SPACING).floor() as u32;
    let tall = (h / SPACING).floor() as u32;
    let ox = x + (w - SPACING * across as f32) * 0.5 + SPACING * 0.5;
    let oy = y + (h - SPACING * tall as f32) * 0.5 + SPACING * 0.5;
    let first = ((left - ox) / SPACING).ceil().max(0.) as u32;
    let last = (((left + width - ox) / SPACING).floor() as i32 + 1).clamp(0, across as i32) as u32;
    let first_y = ((top - oy) / SPACING).ceil().max(0.) as u32;
    let last_y = (((top + height - oy) / SPACING).floor() as i32 + 1).clamp(0, tall as i32) as u32;
    let cells = last.saturating_sub(first) as usize * last_y.saturating_sub(first_y) as usize;
    if cells == 0 {
        return;
    }
    let mut dots = egui::Mesh::default();
    dots.vertices.reserve_exact(4 * cells);
    dots.indices.reserve_exact(6 * cells);
    let energy = load.clamp(0., 1.);
    for row in first_y..last_y {
        let cy = oy + row as f32 * SPACING;
        let density = 0.08 + (0.18 + 0.62 * energy) * ((cy - top) / height).clamp(0., 1.);
        for col in first..last {
            let cx = ox + col as f32 * SPACING;
            let corner_x = (x + 2.6 - cx).max(cx - (x + w - 2.6)).max(0.);
            let corner_y = (y + 2.6 - cy).max(cy - (y + h - 2.6)).max(0.);
            if corner_x * corner_x + corner_y * corner_y > 3.8 {
                continue;
            }
            let mut pattern =
                (row + 1).wrapping_mul(0x1b873593) ^ (col + seed).wrapping_mul(0x6b43a9b5);
            pattern ^= pattern.rotate_right(13).wrapping_mul(0x27d4eb2d);
            let bright = (pattern >> 16) as f32 / 65535.;
            let ink = if load >= 0. && bright < density {
                let phase = (pattern & 1023) as f64 * (std::f64::consts::TAU / 1024.);
                let beat = (0.5 + 0.5 * (time * (1.0 + energy as f64 * 2.7) + phase).sin()) as f32;
                alpha(
                    mix(hue, INK, 0.18 + 0.35 * beat),
                    dim * (0.42 + 0.51 * beat),
                )
            } else {
                alpha(hue, dim * 0.085)
            };
            dots.add_colored_rect(c.rect(cx - 0.75, cy - 0.75, 1.5, 1.5), ink);
        }
    }
    if !dots.indices.is_empty() {
        c.painter.add(egui::Shape::mesh(dots));
    }
}

fn surface(
    c: &Card,
    shape: [f32; 4],
    clip: [f32; 4],
    hue: Color32,
    energy: f32,
    time: f64,
    seed: u32,
    dim: f32,
) {
    let [x, y, w, h] = shape;
    let [left, top, width, height] = clip;
    if width <= 0. || height <= 0. {
        return;
    }
    let mask = c.clipped(left, top, width, height);
    let radius = 3_f32.min(w * 0.22).min(h * 0.22);
    mask.vgrad(
        x,
        y,
        w,
        h,
        radius,
        alpha(hue, 0.055 * dim),
        alpha(hue, 0.23 * dim),
    );
    grain(&mask, shape, clip, hue, time, energy, seed, dim);
    edge(&mask, shape, radius, alpha(hue, dim), true);
}

pub(super) fn tank(
    c: &Card,
    shape: [f32; 4],
    value: Option<f32>,
    hue: Color32,
    time: f64,
    seed: u32,
) {
    let [x, y, w, h] = shape;
    let radius = 3_f32.min(w * 0.22);
    c.fill(x, y, w, h, radius, alpha(hue, 0.045));
    edge(c, shape, radius, hue, false);
    grain(c, shape, shape, hue, time, -1., seed, 1.);
    if let Some(level) = value
        .filter(|v| v.is_finite() && *v > 0.4)
        .map(|v| (v * 0.01).min(1.))
    {
        let rise = (h * level).max(1.5).min(h);
        let top = y + h - rise;
        surface(c, shape, [x, top, w, rise], hue, level, time, seed, 1.);
        if level < 0.995 && w > 2. {
            c.seg(
                (x + 1., top + 0.7),
                (x + w - 1., top + 0.7),
                1.2,
                mix(hue, INK, 0.4),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn glass_bar(
    c: &Card,
    rect: [f32; 4],
    portions: &[(f32, Color32)],
    focus: Option<usize>,
    energy: f32,
    time: f64,
    seed: u32,
    key: &str,
) {
    let [x, y, w, h] = rect;
    let radius = 3_f32.min(h * 0.22);
    c.fill(x, y, w, h, radius, Color32::from_rgb(25, 29, 34));
    edge(c, rect, radius, MUTED, false);
    grain(c, rect, rect, MUTED, time, -1., seed, 1.);
    let mut cursor = x;
    let mut previous = None;
    for (index, &(fraction, hue)) in portions.iter().enumerate() {
        let target = fraction.clamp(0., 1.);
        let shown = if c.live {
            c.ui.ctx().animate_value_with_time(
                egui::Id::new(("detail-band", key, index)),
                target,
                0.5,
            )
        } else {
            target
        };
        let right = (cursor + shown * w).min(x + w);
        if right - cursor < 0.5 {
            continue;
        }
        let strength = if focus.is_some_and(|i| i != index) {
            0.3
        } else {
            1.
        };
        surface(
            c,
            rect,
            [cursor, y, right - cursor, h],
            hue,
            energy,
            time,
            seed.wrapping_add(index as u32 * 97),
            strength,
        );
        if let Some(prior) = previous {
            c.seg(
                (cursor - 1., y + 1.5),
                (cursor - 1., y + h - 1.5),
                1.,
                alpha(prior, 0.62),
            );
            c.seg((cursor, y + 1.), (cursor, y + h - 1.), 1., SURFACE);
            c.seg(
                (cursor + 1., y + 1.5),
                (cursor + 1., y + h - 1.5),
                1.,
                alpha(hue, strength * 0.62),
            );
        }
        previous = Some(alpha(hue, strength));
        cursor = right;
    }
    if let Some(line) = previous.filter(|_| cursor < x + w - 1.) {
        c.seg(
            (cursor, y + 1.5),
            (cursor, y + h - 1.5),
            1.3,
            mix(line, INK, 0.3),
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn glass_span(
    c: &Card,
    rect: [f32; 4],
    from: f32,
    to: f32,
    hue: Color32,
    energy: f32,
    time: f64,
    seed: u32,
) {
    let [x, y, w, h] = rect;
    let left = x + w * from.clamp(0., 1.);
    let right = x + w * to.clamp(0., 1.);
    if right - left < 0.5 {
        return;
    }
    surface(
        c,
        rect,
        [left, y, right - left, h],
        hue,
        energy.max(0.6),
        time,
        seed,
        1.,
    );
    for x in [left, right] {
        c.seg((x, y + 1.5), (x, y + h - 1.5), 1.4, mix(hue, INK, 0.55));
    }
}

impl App {
    pub(super) fn core_bars(&self, c: &Card, rect: [f32; 4], maximum: usize, rich: Option<f64>) {
        let values = &self.performance.latest.cores;
        let cohort = values.len().div_ceil(maximum.clamp(1, 32)).max(1);
        let count = if values.is_empty() {
            8
        } else {
            values.len().div_ceil(cohort)
        };
        let bucket =
            |entries: &[f32]| entries.iter().copied().sum::<f32>() / entries.len().max(1) as f32;
        let mut peaks = [0_f32; 32];
        if rich.is_some() && !values.is_empty() {
            let now = Instant::now();
            for (_, reading) in
                self.performance.history.iter().rev().take_while(|(t, _)| {
                    now.saturating_duration_since(*t) < Duration::from_secs(10)
                })
            {
                if reading.cores.len() == values.len() {
                    for (out, entries) in peaks.iter_mut().zip(reading.cores.chunks(cohort)) {
                        *out = out.max(bucket(entries));
                    }
                }
            }
        }
        let [left, top, width, height] = rect;
        let step = width / count as f32;
        let bar_width = (step * 0.62).max(1.5);
        for i in 0..count {
            let start = (i * cohort).min(values.len());
            let value = bucket(&values[start..(start + cohort).min(values.len())]);
            let x = left + (i as f32 + 0.5) * step - bar_width * 0.5;
            if let Some(time) = rich {
                let shown = if c.live {
                    c.ui.ctx().animate_value_with_time(
                        egui::Id::new(("detail-core", i)),
                        value,
                        0.4,
                    )
                } else {
                    value
                };
                let color = mix(CPU_COLOR, HOT, ((shown - 85.) / 15.).clamp(0., 1.));
                tank(
                    c,
                    [x, top, bar_width, height],
                    Some(shown),
                    color,
                    time,
                    11 + i as u32 * 7,
                );
                if height > 12. && peaks[i] > shown + 3. {
                    let y = top + height - (peaks[i] * 0.01 * height).clamp(1.5, height - 1.5);
                    c.seg((x + 1., y), (x + bar_width - 1., y), 1., alpha(INK, 0.75));
                }
            } else {
                let fraction = (value * 0.01).clamp(0., 1.);
                c.fill(
                    x,
                    top,
                    bar_width,
                    height,
                    0.5 * bar_width,
                    mix(SURFACE, CPU_COLOR, 0.09),
                );
                if fraction > 0.01 {
                    let lit = (height * fraction).max(bar_width).min(height);
                    c.vgrad(
                        x,
                        top + height - lit,
                        bar_width,
                        lit,
                        0.5 * bar_width,
                        mix(CPU_COLOR, INK, 0.32),
                        alpha(CPU_COLOR, 0.58),
                    );
                }
            }
        }
    }
}
