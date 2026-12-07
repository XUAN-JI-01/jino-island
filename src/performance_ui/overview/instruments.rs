//! Small readouts use distinct shapes so colour isn't the only way to identify a resource.
use super::super::{alpha, mix, Card, Color32, View, CPU_COLOR, GPU, INK, RAM, SURFACE};

pub(super) fn panel(c: &Card, [x, y, w, h]: [f32; 4], hue: Color32) {
    crate::paint::instrument_panel(c,[x,y,w,h],hue);
    c.fill(x+5.,y+6.,2.,(h-12.).min(12.),1.,hue);
}

pub(super) fn instrument(c: &Card, view: View, x: f32, y: f32, percent: Option<f32>) {
    let fill = percent.map(|v| (v / 100.0).clamp(0.0, 1.0));
    match view {
        View::Cpu => dial(c, x, y, fill),
        View::Gpu => matrix(c, x, y, fill.unwrap_or(0.0)),
        View::Memory => memory_layers(c, x, y, fill.unwrap_or(0.0)),
        _ => {}
    }
}

fn dial(c: &Card, x: f32, y: f32, fill: Option<f32>) {
    let from = 140_f32.to_radians();
    let sweep = 260_f32.to_radians();
    let polar = |angle: f32, radius: f32| (x + angle.cos() * radius, y + angle.sin() * radius);
    c.circle(x, y, 13.7, mix(SURFACE, CPU_COLOR, 0.045));
    c.arc(
        x,
        y,
        11.0,
        from,
        from + sweep,
        1.7,
        mix(SURFACE, CPU_COLOR, 0.24),
    );
    for tick in 0..=8 {
        let angle = from + sweep * tick as f32 / 8.0;
        c.seg(
            polar(angle, 12.8),
            polar(angle, if tick % 2 == 0 { 14.4 } else { 13.7 }),
            0.7,
            mix(SURFACE, CPU_COLOR, 0.52),
        );
    }
    if let Some(load) = fill {
        let angle = from + sweep * load;
        if load > 0.0 {
            c.arc(x, y, 11.0, from, angle, 1.8, CPU_COLOR);
        }
        c.seg((x, y), polar(angle, 8.8), 1.2, mix(CPU_COLOR, INK, 0.55));
        c.circle(x, y, 1.85, CPU_COLOR);
        c.circle(x, y, 0.7, INK);
    }
}

fn matrix(c: &Card, x: f32, y: f32, fraction: f32) {
    // Pins, a recessed die, and 25 cells give even low loads a visible level.
    let case = mix(SURFACE, GPU, 0.32);
    for i in -1..=1 {
        let offset = i as f32 * 4.6;
        c.seg((x - 13.8, y + offset), (x - 10.9, y + offset), 1.0, case);
        c.seg((x + 10.9, y + offset), (x + 13.8, y + offset), 1.0, case);
        c.seg((x + offset, y - 13.8), (x + offset, y - 10.9), 1.0, case);
        c.seg((x + offset, y + 10.9), (x + offset, y + 13.8), 1.0, case);
    }
    c.fill(x - 10.8, y - 10.8, 21.6, 21.6, 3.0, mix(SURFACE, GPU, 0.04));
    c.stroke(x - 10.8, y - 10.8, 21.6, 21.6, 3.0, 0.9, case);
    let cells = fraction * 25.0;
    for i in 0..25 {
        let level = (cells - i as f32).clamp(0.0, 1.0);
        let ink = mix(mix(SURFACE, GPU, 0.21), mix(GPU, INK, 0.22), level);
        c.fill(
            x - 8.2 + (i % 5) as f32 * 3.45,
            y + 5.65 - (i / 5) as f32 * 3.45,
            2.65,
            2.65,
            0.6,
            ink,
        );
    }
}

fn memory_layers(c: &Card, x: f32, y: f32, fraction: f32) {
    // Each bank represents a third of capacity. A partially used bank fills continuously.
    let empty = mix(SURFACE, RAM, 0.15);
    for bank in 0..3 {
        let cy = y + 5.75 - bank as f32 * 4.9;
        let left = (x - 13.5, cy);
        let back = (x - 2.5, cy - 5.0);
        let right = (x + 13.5, cy - 1.9);
        let front = (x + 2.5, cy + 3.1);
        let occupied = (fraction * 3.0 - bank as f32).clamp(0.0, 1.0);
        let at = |a: (f32, f32), b: (f32, f32)| {
            (a.0 + (b.0 - a.0) * occupied, a.1 + (b.1 - a.1) * occupied)
        };
        let shade = mix(empty, RAM, 0.09);
        c.poly(
            &[
                left,
                front,
                (front.0, front.1 + 2.0),
                (left.0, left.1 + 2.0),
            ],
            shade,
        );
        c.poly(
            &[
                front,
                right,
                (right.0, right.1 + 2.0),
                (front.0, front.1 + 2.0),
            ],
            mix(SURFACE, RAM, 0.12),
        );
        c.poly(&[left, back, right, front], empty);
        if occupied > 0.0 {
            let far = at(back, right);
            let near = at(left, front);
            c.poly(&[left, back, far, near], mix(RAM, INK, 0.07));
            c.seg(left, near, 0.8, mix(RAM, INK, 0.48));
        }
        c.seg(front, right, 0.7, mix(empty, RAM, 0.50));
    }
}
