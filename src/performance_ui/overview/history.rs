use super::super::{alpha, mix, Card, Color32, Reading, INK};
use eframe::egui;
use std::{collections::VecDeque, time::Instant};

const SAMPLES: usize = 60;
const CHANNELS: usize = 7;

#[derive(Clone, Copy, Default)]
struct Frame {
    age: f32,
    value: [Option<f32>; CHANNELS],
}

/// A single pass over the lightweight one-second history supplies all seven plots.
pub(super) struct Minute {
    frames: [Frame; SAMPLES],
    count: usize,
    peaks: [Option<f32>; CHANNELS],
}

impl Minute {
    pub(super) fn from_samples(input: &VecDeque<(Instant, Reading)>, now: Instant) -> Self {
        let mut recording = Self {
            frames: [Frame::default(); SAMPLES],
            count: 0,
            peaks: [None; CHANNELS],
        };
        for (time, sample) in input.iter().skip(input.len().saturating_sub(SAMPLES)) {
            let age = now.saturating_duration_since(*time).as_secs_f32();
            if age > 60.0 {
                continue;
            }
            let value = [
                sample.cpu,
                sample.gpu,
                sample.ram(),
                sample.disk[0],
                sample.disk[1],
                sample.network[0],
                sample.network[1],
            ]
            .map(|v| v.filter(|n| n.is_finite() && *n >= 0.0));
            for (peak, current) in recording.peaks.iter_mut().zip(value) {
                if let Some(v) = current {
                    *peak = Some(peak.map_or(v, |prev| v.max(prev)));
                }
            }
            recording.frames[recording.count] = Frame { age, value };
            recording.count += 1;
        }
        recording
    }

    pub(super) fn peak(&self, channel: usize) -> Option<f32> {
        self.peaks[channel]
    }

    pub(super) fn draw(
        &self,
        c: &Card,
        channel: usize,
        [x, y, w, h]: [f32; 4],
        ceiling: f32,
        hue: Color32,
        area: bool,
    ) {
        if self.peaks[channel].is_none() || ceiling <= 0.0 {
            return;
        }
        let chart = c.clipped(x - 2.8, y - 2.8, w + 5.6, h + 5.6);
        let mut points = Vec::with_capacity(self.count);
        let mut last_age = None;
        let baseline = chart.pos(x, y + h).y;
        for frame in &self.frames[..self.count] {
            let current = frame.value[channel];
            if current.is_none() || last_age.is_some_and(|prev: f32| prev - frame.age > 2.5) {
                finish_run(&chart, &mut points, baseline, hue, area);
            }
            last_age = current.map(|v| {
                points.push(chart.pos(
                    x + w * (1.0 - frame.age / 60.0),
                    y + h * (1.0 - (v / ceiling).clamp(0.0, 1.0)),
                ));
                frame.age
            });
        }
        let tip = points
            .last()
            .copied()
            .filter(|_| last_age.is_some_and(|age| age <= 2.5));
        finish_run(&chart, &mut points, baseline, hue, area);
        if area {
            if let Some(p) = tip {
                chart
                    .painter
                    .circle_filled(p, 2.75 * chart.s, alpha(hue, 0.17));
                chart
                    .painter
                    .circle_filled(p, 1.25 * chart.s, mix(hue, INK, 0.4));
            }
        }
    }
}

fn finish_run(c: &Card, points: &mut Vec<egui::Pos2>, baseline: f32, hue: Color32, area: bool) {
    if points.is_empty() {
        return;
    }
    if points.len() == 1 {
        c.painter.circle_filled(points[0], 0.7 * c.s, hue);
        points.clear();
        return;
    }
    if area {
        let mut wash = egui::Mesh::default();
        let edge = alpha(hue, 0.22);
        for (i, p) in points.iter().enumerate() {
            wash.colored_vertex(*p, edge);
            wash.colored_vertex(egui::pos2(p.x, baseline), Color32::TRANSPARENT);
            if i > 0 {
                let k = 2 * i as u32;
                wash.add_triangle(k - 2, k - 1, k);
                wash.add_triangle(k, k - 1, k + 1);
            }
        }
        c.painter.add(egui::Shape::mesh(wash));
    }
    let weight = if area { 1.25 } else { 0.9 };
    c.painter.add(egui::Shape::line(
        std::mem::take(points),
        egui::Stroke::new(weight * c.s, hue),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn peaks_respect_missing_sensors_directions_and_time_window() {
        let now = Instant::now();
        let mut samples = VecDeque::new();
        for (age, cpu, rx, tx) in [
            (65., 99., 80., 100.),
            (15., 13., 7., 17.),
            (0., 23., 3., 21.),
        ] {
            samples.push_back((
                now - Duration::from_secs_f32(age),
                Reading {
                    cpu: Some(cpu),
                    network: [Some(rx), Some(tx)],
                    ..Default::default()
                },
            ));
        }
        let minute = Minute::from_samples(&samples, now);
        assert_eq!(minute.count, 2);
        assert_eq!(
            minute.peaks,
            [Some(23.), None, None, None, None, Some(7.), Some(21.)]
        );
    }
}
