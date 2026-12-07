//! Hardware instruments and transfer rates in the expanded performance page.
use super::*;

mod history;
mod instruments;

use history::Minute;

impl App {
    pub(super) fn performance_overview(&self, c: &Card, reading: &Reading) -> Option<View> {
        let minute = Minute::from_samples(&self.performance.history, Instant::now());
        let mut selected = None;
        for (slot, view) in View::DETAILS.into_iter().enumerate() {
            let is_resource = slot < 3;
            let bounds = if is_resource {
                top_card(slot)
            } else {
                io_card(slot - 3)
            };
            let hue = view_color(view);
            instruments::panel(c, bounds, hue);
            if overview_button(c, view, bounds) {
                selected = Some(view);
            }
            if is_resource {
                self.resource_instrument(c, reading, &minute, slot, view, bounds);
            } else {
                transfer_instrument(c, reading, &minute, view, bounds);
            }
        }
        selected
    }

    fn resource_instrument(
        &self,
        c: &Card,
        r: &Reading,
        minute: &Minute,
        slot: usize,
        view: View,
        [x, y, w, _]: [f32; 4],
    ) {
        let hue = view_color(view);
        let (left, right) = (x + 9.0, x + w - 9.0);
        let width = right - left;
        let peak = minute
            .peak(slot)
            .map(|v| crate::tr!("峰值 {v:.0}%", "Peak {v:.0}%";));
        header(c, left, right, y + 14.0, view, peak.as_deref());
        let value = metric(r, slot)
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(0.0, 100.0));
        let digits = value.map_or_else(|| "—".into(), |v| format!("{v:.0}"));
        let digit_width = c.text(left, y + 49.0, &digits, 25.0, W::Bold, INK, H::Left);
        if value.is_some() {
            c.text(
                left + digit_width + 1.5,
                y + 49.0,
                "%",
                11.5,
                W::Semibold,
                MUTED,
                H::Left,
            );
        }
        instruments::instrument(c, view, right - 14.0, y + 41.0, value);
        let subtitle = match view {
            View::Cpu => {
                let clocks = r.cpu_mhz.map(|n| format!("{:.2} GHz", n / 1000.0));
                let heat = r
                    .cpu_temp
                    .filter(|_| self.settings.performance_temperature)
                    .map(|v| temperature(Some(v)));
                match (clocks, heat) {
                    (Some(freq), Some(temp)) => format!("{freq} · {temp}"),
                    (Some(s), None) | (None, Some(s)) => s,
                    _ => "—".into(),
                }
            }
            View::Gpu => {
                let model = r
                    .gpu_name
                    .trim()
                    .trim_start_matches("NVIDIA ")
                    .trim_start_matches("AMD ");
                if let Some(temp) = r.gpu_temp.filter(|_| self.settings.performance_temperature) {
                    temperature(Some(temp))
                } else if model.is_empty() {
                    "—".into()
                } else {
                    model.into()
                }
            }
            _ => capacity(r.memory),
        };
        c.centered_text(
            left,
            y + 62.0,
            &c.fit(&subtitle, 10.0, W::Regular, width),
            10.0,
            W::Regular,
            MUTED,
            H::Left,
        );
        let chart = [left, y + 73.0, width, 21.0];
        for offset in [0.0, 0.5, 1.0] {
            let grid_y = chart[1] + chart[3] * offset;
            c.seg(
                (left, grid_y),
                (right, grid_y),
                0.6,
                alpha(mix(SURFACE, hue, 0.28), 0.7),
            );
        }
        minute.draw(c, slot, chart, 100.0, hue, true);
        self.overview_breakdown(c, view, r, [left, y + 106.0, width]);
    }

    fn overview_breakdown(&self, c: &Card, view: View, r: &Reading, [left, y, width]: [f32; 3]) {
        let (label, value) = match view {
            View::Cpu => (
                crate::tr!("逻辑处理器", "Threads"),
                if r.cores.is_empty() {
                    "—".into()
                } else {
                    r.cores.len().to_string()
                },
            ),
            View::Gpu => {
                let (memory, shared) = overview_vram(r);
                (
                    if shared {
                        crate::tr!("共享显存", "Shared")
                    } else {
                        crate::tr!("显存", "VRAM")
                    },
                    capacity(memory),
                )
            }
            _ => (
                crate::tr!("可用", "Available"),
                r.memory
                    .map(|(used, total)| bytes(total.saturating_sub(used)))
                    .unwrap_or_else(|| "—".into()),
            ),
        };
        let caption = c.text_w(label, 9.0, W::Regular);
        let right = left + width;
        c.centered_text(left, y, label, 9.0, W::Regular, MUTED, H::Left);
        c.centered_text(
            right,
            y,
            &c.fit(&value, 9.5, W::Semibold, width - caption - 3.0),
            9.5,
            W::Semibold,
            INK,
            H::Right,
        );
        let track_y = y + 8.5;
        if view == View::Cpu {
            let group = r.cores.len().div_ceil(18).max(1);
            let count = r.cores.len().div_ceil(group);
            if count == 0 {
                return;
            }
            let step = width / count as f32;
            for (i, cores) in r.cores.chunks(group).enumerate() {
                let fraction =
                    (cores.iter().sum::<f32>() / (100.0 * cores.len() as f32)).clamp(0.0, 1.0);
                let x = left + i as f32 * step;
                let band = (step - 1.3).max(1.0);
                c.fill(x, track_y, band, 6.0, 1.1, mix(SURFACE, CPU_COLOR, 0.15));
                if fraction > 0.0 {
                    let active = 6.0 * fraction;
                    c.fill(
                        x,
                        track_y + 6.0 - active,
                        band,
                        active,
                        0.8,
                        mix(CPU_COLOR, INK, fraction * 0.22),
                    );
                }
            }
            return;
        }
        let hue = view_color(view);
        c.fill(
            left,
            track_y + 1.0,
            width,
            4.0,
            2.0,
            mix(SURFACE, hue, 0.19),
        );
        if view == View::Gpu {
            if let Some(ratio) = share(overview_vram(r).0).filter(|v| *v > 0.0) {
                c.fill(
                    left,
                    track_y + 1.0,
                    width * ratio.clamp(0.0, 1.0),
                    4.0,
                    2.0,
                    hue,
                );
            }
        } else if let Some((_, total)) = r.memory.filter(|(_, capacity)| *capacity > 0) {
            let mut x = left;
            for (_, size, color) in memory_parts(r).0 {
                let next = (x + width * (size as f64 / total as f64) as f32).min(right);
                if next > x {
                    c.fill(x, track_y + 1.0, next - x, 4.0, 1.5, color);
                }
                x = next;
            }
        }
    }
}

fn header(c: &Card, left: f32, right: f32, y: f32, view: View, note: Option<&str>) {
    let hue = view_color(view);
    c.circle(left + 2.0, y, 3.25, alpha(hue, 0.12));
    c.circle(left + 2.0, y, 1.9, hue);
    let start = left + 9.0;
    // The complete category name takes priority in a narrow translated layout.
    let label = view.label();
    c.centered_text(start, y, label, 11.0, W::Semibold, INK, H::Left);
    if let Some(note) = note {
        let free = right - start - c.text_w(label, 11.0, W::Semibold) - 3.0;
        if free >= c.text_w(note, 8.75, W::Regular) {
            c.centered_text(right, y, note, 8.75, W::Regular, MUTED, H::Right);
        }
    }
}

fn transfer_instrument(c: &Card, r: &Reading, minute: &Minute, view: View, [x, y, w, h]: [f32; 4]) {
    let disk = view == View::Disk;
    let (values, labels, first) = if disk {
        (
            r.disk,
            [crate::tr!("读", "Read"), crate::tr!("写", "Write")],
            3,
        )
    } else {
        (
            r.network,
            [crate::tr!("下行", "Down"), crate::tr!("上行", "Up")],
            5,
        )
    };
    let note = if disk {
        r.disk_active
            .map(|v| crate::tr!("活动 {v:.0}%","Active {v:.0}%";))
    } else {
        r.link_speed.map(link)
    };
    let left = x + 9.0;
    header(c, left, x + w - 9.0, y + 12.0, view, note.as_deref());
    let width = (w - 25.0) * 0.5;
    let max = minute
        .peak(first)
        .unwrap_or(0.0)
        .max(minute.peak(first + 1).unwrap_or(0.0))
        .max(1.0)
        * 1.12;
    for i in 0..2 {
        let col_x = left + i as f32 * (width + 7.0);
        let hue = if i == 0 {
            view_color(view)
        } else {
            secondary(view_color(view))
        };
        let number = speed(values[i]);
        let label = labels[i];
        let label_width = c.text_w(label, 9.0, W::Semibold);
        let budget = width - label_width - 3.0;
        let measure = if c.text_w(&number, 11.0, W::Semibold) <= budget {
            11.0
        } else {
            10.0
        };
        c.centered_text(col_x, y + 30.0, label, 9.0, W::Semibold, hue, H::Left);
        c.centered_text(
            col_x + label_width + 3.0,
            y + 30.0,
            &c.fit(&number, measure, W::Semibold, budget),
            measure,
            W::Semibold,
            INK,
            H::Left,
        );
        minute.draw(
            c,
            first + i,
            [col_x, y + 40.0, width, h - 45.0],
            max,
            hue,
            false,
        );
    }
}

fn overview_vram(r: &Reading) -> (Option<(u64, u64)>, bool) {
    let shared = r.shared_memory.is_some()
        && r.video_memory
            .is_none_or(|(_, size)| size < 512 * 1_048_576);
    if shared {
        (r.shared_memory, true)
    } else {
        (r.video_memory, false)
    }
}

fn overview_button(c: &Card, view: View, [x, y, w, h]: [f32; 4]) -> bool {
    let action = c
        .hit(x, y, w, h, ("performance-card", view.key()))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    action
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, c.live, view.label()));
    let (hover, press) = c.hover_t(&action);
    if hover > 0.0 || press > 0.0 {
        c.fill(
            x + 1.0,
            y + 1.0,
            w - 2.0,
            h - 2.0,
            9.0,
            alpha(view_color(view), 0.06 * hover + 0.06 * press),
        );
    }
    if action.has_focus() {
        c.stroke(
            x + 1.0,
            y + 1.0,
            w - 2.0,
            h - 2.0,
            9.0,
            1.0,
            view_color(view),
        );
    }
    action.clicked()
}
