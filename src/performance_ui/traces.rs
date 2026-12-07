use super::*;

const DISCONTINUITY: f32 = 2.5;

impl App {
    pub(super) fn peak(&self, read: impl Fn(&Reading) -> Option<f32>, seconds: f32) -> Option<f32> {
        let now = Instant::now();
        self.performance
            .history
            .iter()
            .rev()
            .take_while(|(stamp, _)| now.saturating_duration_since(*stamp).as_secs_f32() <= seconds)
            .filter_map(|(_, sample)| read(sample).filter(|v| v.is_finite()))
            .max_by(f32::total_cmp)
    }

    pub(super) fn throughput_scale(
        &self,
        read: impl Fn(&Reading) -> [Option<f32>; 2],
        floor: f32,
    ) -> f32 {
        let highest = self.peak(
            |sample| read(sample).into_iter().flatten().reduce(f32::max),
            60.,
        );
        highest.map_or(floor, |rate| floor.max(rate * 1.15))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn plot(
        &self,
        c: &Card,
        read: impl Fn(&Reading) -> Option<f32>,
        box_: [f32; 4],
        seconds: f32,
        max: f32,
        ink: Color32,
        width: f32,
        fill: f32,
        down: bool,
        glow: bool,
    ) -> Option<(f32, f32)> {
        if seconds <= 0.0 || max <= 0.0 {
            return None;
        }
        let [x, y, w, h] = box_;
        let level = if down { y } else { y + h };
        let amplitude = if down { h } else { -h };
        let now = Instant::now();
        let count = self.performance.history.len();
        let mut path = Vec::with_capacity(count.min(seconds.ceil() as usize + 1));
        let mut preceding = None;
        let mut tip = None;
        for (stamp, sample) in &self.performance.history {
            let age = now.saturating_duration_since(*stamp).as_secs_f32();
            if age > seconds {
                continue;
            }
            let value = read(sample).filter(|v| v.is_finite());
            let separated = preceding.is_some_and(|older: f32| older - age >= DISCONTINUITY);
            if separated || value.is_none() {
                stroke_run(c, &path, level, ink, width, fill, glow);
                path.clear();
            }
            if let Some(value) = value {
                let point = (
                    x + w * (1.0 - age / seconds),
                    level + amplitude * (value / max).clamp(0., 1.),
                );
                path.push(point);
                if age <= DISCONTINUITY {
                    tip = Some(point);
                }
            }
            preceding = value.map(|_| age);
        }
        stroke_run(c, &path, level, ink, width, fill, glow);
        tip
    }
}

fn stroke_run(
    c: &Card,
    points: &[(f32, f32)],
    base: f32,
    hue: Color32,
    width: f32,
    shade: f32,
    glow: bool,
) {
    if let [p] = points {
        c.circle(p.0, p.1, width * 0.6, hue);
        return;
    }
    if points.len() < 2 {
        return;
    }
    if shade > 0.0 {
        let mut mesh = egui::Mesh::default();
        mesh.vertices.reserve_exact(2 * points.len());
        mesh.indices.reserve_exact(6 * (points.len() - 1));
        for (i, &(x, y)) in points.iter().enumerate() {
            mesh.colored_vertex(c.pos(x, base), Color32::TRANSPARENT);
            mesh.colored_vertex(c.pos(x, y), alpha(hue, shade));
            if i > 0 {
                let b = 2 * i as u32;
                mesh.indices
                    .extend_from_slice(&[b - 2, b - 1, b, b, b - 1, b + 1]);
            }
        }
        c.painter.add(egui::Shape::mesh(mesh));
    }
    if glow {
        neon(c, points, width, hue)
    } else {
        c.path(points, width, hue);
    }
}
