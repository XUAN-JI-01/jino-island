use super::*;

#[derive(Clone, Copy)]
enum Rail {
    Across,
    Down,
}

fn read_rate(m: Metric, r: &Reading) -> Option<f32> {
    match m {
        Metric::Download => r.network[0],
        Metric::Upload => r.network[1],
        Metric::Read => r.disk[0],
        Metric::Write => r.disk[1],
        _ => None,
    }
}

fn value(m: Metric, r: &Reading, rail: Rail) -> String {
    use Metric::*;
    let gap = match rail {
        Rail::Across => " ",
        Rail::Down => "",
    };
    match m {
        Cpu => percent(r.cpu),
        Gpu => percent(r.gpu),
        Ram => percent(r.ram()),
        GpuTemp | CpuTemp => {
            let temp = if m == CpuTemp { r.cpu_temp } else { r.gpu_temp };
            temp.filter(|v| v.is_finite())
                .map_or_else(|| "—".into(), |v| format!("{v:.0}°C"))
        }
        Vram => r
            .video_memory
            .map_or_else(|| "—".into(), |(n, _)| format!("{:.1}{gap}GB", n as f64 / GB)),
        _ => Rate::measured(read_rate(m, r)).map_or_else(
            || "—".into(),
            |rate| {
                let unit = match rail {
                    Rail::Across => rate.unit,
                    Rail::Down => rate.unit.strip_suffix("B/s").unwrap_or(rate.unit),
                };
                rate.text(gap, unit)
            },
        ),
    }
}

fn fitted_size(c: &Card, text: &str, size: f32, room: f32) -> f32 {
    let measured = c.text_w(text, size, W::Bold);
    if room >= measured || measured <= 0. {
        size
    } else {
        size * room.max(1.) / measured
    }
}

fn ring_reading(c: &Card, r: &Reading, i: usize, origin: Pos2, rail: Rail) {
    let level = metric(r, i);
    let hue = COLORS[i];
    gauge(c, origin.x, origin.y, 7., 2.2, level, hue, false);
    c.centered_text(origin.x, origin.y, LETTERS[i], 7.5, W::Bold, hue, H::Center);
    let (dx, dy, align) = match rail {
        Rail::Across => (11., 0., H::Left),
        Rail::Down => (0., 14., H::Center),
    };
    let metric = [Metric::Cpu, Metric::Gpu, Metric::Ram][i];
    let group = match rail {
        Rail::Across => "resident-performance",
        Rail::Down => "side-performance",
    };
    c.rolling((group, metric.bit())).resident_value(
        origin.x + dx,
        origin.y + dy,
        &percent(level),
        crate::theme::WHITE,
        align,
    );
}

fn rate_pair(c: &Card, r: &Reading, pair: [Metric; 2], bounds: [f32; 2], y: f32, rail: Rail, large: bool) {
    let (label_size, value_size, step) = match rail {
        Rail::Down => (7.5, 8.5, 11.),
        Rail::Across if large => (11., 10.5, 11.5),
        Rail::Across => (8.5, 9.5, 11.5),
    };
    for (i, m) in pair.into_iter().enumerate() {
        let text = value(m, r, rail);
        let line = y + i as f32 * step;
        let size = if matches!(rail, Rail::Down) {
            fitted_size(c, &text, value_size, 22.)
        } else {
            value_size
        };
        c.centered_text(
            bounds[0],
            line,
            m.rate_label().unwrap_or_else(|| m.label()),
            label_size,
            W::Bold,
            metric_color(m),
            H::Left,
        );
        c.rolling(("resident-performance-rate", m.bit(), matches!(rail, Rail::Down)))
            .centered_text(bounds[1], line, &text, size, W::Bold, INK, H::Right);
    }
}

impl App {
    fn custom_column(&self, c: &Card, column: CustomColumn, left: f32) {
        let width = column.width();
        let r = &self.performance.latest;
        let CustomColumn(first, second) = column;
        if let Some(other) = second {
            for (m, y) in [(first, 9.5), (other, 21.)] {
                let caption = m.rate_label().unwrap_or_else(|| m.label());
                let text = value(m, r, Rail::Across);
                let room = width - 9. - c.text_w(caption, 8., W::Semibold);
                c.centered_text(left + 2., y, caption, 8., W::Semibold, metric_color(m), H::Left);
                c.rolling(("resident-performance", m.bit())).centered_text(
                    left + width - 4.,
                    y,
                    &text,
                    fitted_size(c, &text, 9., room),
                    W::Bold,
                    INK,
                    H::Right,
                );
            }
        } else {
            let x = left + width * 0.5;
            let number = value(first, r, Rail::Across);
            c.centered_text(
                x,
                8.5,
                first.label(),
                8.,
                W::Semibold,
                metric_color(first),
                H::Center,
            );
            c.rolling(("resident-performance", first.bit())).centered_text(
                x,
                20.5,
                &number,
                fitted_size(c, &number, 12., width - 8.),
                W::Bold,
                INK,
                H::Center,
            );
        }
    }

    fn cpu_trace_with_tip(&self, c: &Card, area: [f32; 4]) {
        let [x, y, w, h] = area;
        c.seg((x, y + h + 0.5), (x + w, y + h + 0.5), 1., GRID);
        if let Some((tx, ty)) = self.plot(c, |r| r.cpu, area, 16., 100., CPU_COLOR, 1.5, 0.4, false, false) {
            c.circle(tx, ty, 1.5, CPU_COLOR);
        }
    }

    pub(crate) fn paint_performance_bar(&self, c: &Card, x: f32) {
        self.paint_performance_style(
            c,
            x,
            self.settings.performance_bar,
            &self.settings.performance_metric_order,
        );
    }

    pub(super) fn paint_performance_style(&self, c: &Card, x: f32, style: BarStyle, order: &[Metric]) {
        let mask = self.settings.performance_visible_metrics();
        let left = x - 0.5 * style.width(mask, order);
        let r = &self.performance.latest;
        match style {
            BarStyle::Custom => {
                let mut edge = left;
                for col in BarStyle::custom_columns(mask, order) {
                    let w = col.width();
                    self.custom_column(c, col, edge);
                    edge += w;
                }
            }
            BarStyle::Network => rate_pair(
                c,
                r,
                Metric::RATE_PAIRS[0],
                [x - 40., x + 40.],
                9.5,
                Rail::Across,
                true,
            ),
            BarStyle::Cores | BarStyle::Pulse => {
                let (tx, graph) = if style == BarStyle::Pulse {
                    (x - 38., [x - 3., 7., 40., 15.])
                } else {
                    (left + 2., [left + 40., 6., 64., 18.])
                };
                c.centered_text(tx, 8.5, "CPU", 8., W::Semibold, CPU_COLOR, H::Left);
                c.rolling(("resident-performance", Metric::Cpu.bit())).centered_text(tx, 20.5, &percent(r.cpu), 12., W::Bold, INK, H::Left);
                if style == BarStyle::Cores {
                    self.core_bars(c, graph, 16, None);
                } else {
                    self.cpu_trace_with_tip(c, graph);
                }
            }
            BarStyle::Gauges | BarStyle::Dashboard => {
                let wide = style == BarStyle::Dashboard;
                let first = left + if wide { 38. } else { 9. };
                for i in 0..COLORS.len() {
                    ring_reading(c, r, i, egui::pos2(first + 49. * i as f32, 15.), Rail::Across);
                }
                if wide {
                    self.plot(
                        c,
                        |r| r.cpu,
                        [left, 8., 26., 14.],
                        16.,
                        100.,
                        CPU_COLOR,
                        1.4,
                        0.35,
                        false,
                        false,
                    );
                    for (i, pair) in Metric::RATE_PAIRS.into_iter().enumerate() {
                        let edge = left + 178. + i as f32 * BarStyle::RATE_WIDTH;
                        c.seg((edge - 4., 8.), (edge - 4., 22.), 1., GRID);
                        rate_pair(c, r, pair, [edge, edge + 60.], 9.5, Rail::Across, false);
                    }
                }
            }
        }
    }

    fn performance_entry(&mut self, c: &Card, rect: egui::Rect, id: &'static str) {
        let button = c.hit(rect.left(), rect.top(), rect.width(), rect.height(), id);
        let hint = crate::tr!("打开系统性能", "Open Performance");
        if crate::quota_ui::bar_tooltip(button, hint.into()).clicked() {
            self.performance.view.take();
            self.show_page(PERFORMANCE_PAGE);
        }
    }

    pub(crate) fn performance_bar(&mut self, c: &Card, x: f32) {
        self.paint_performance_bar(c, x);
        let w = self.settings.performance_bar.width(
            self.settings.performance_visible_metrics(),
            &self.settings.performance_metric_order,
        );
        self.performance_entry(
            c,
            egui::Rect::from_center_size(egui::pos2(x, 15.), egui::vec2(w, 30.)),
            "performance-open",
        );
    }

    pub(crate) fn side_performance(&mut self, c: &Card, x: f32, y: f32, height: f32) {
        let rect = egui::Rect::from_center_size(egui::pos2(x, y), egui::vec2(32., height));
        let top = rect.top();
        let r = &self.performance.latest;
        let bounds = [x - 15., x + 16.];
        let style = self.settings.performance_bar;
        match style {
            BarStyle::Custom => {
                let rows = BarStyle::custom_side_rows(
                    self.settings.performance_visible_metrics(),
                    &self.settings.performance_metric_order,
                );
                for (row, CustomColumn(first, next)) in rows.enumerate() {
                    let ty = top + 6. + row as f32 * 23.;
                    if let Some(other) = next {
                        rate_pair(c, r, [first, other], bounds, ty, Rail::Down, false);
                    } else {
                        let text = value(first, r, Rail::Down);
                        c.centered_text(
                            x,
                            ty,
                            first.label(),
                            7.5,
                            W::Semibold,
                            metric_color(first),
                            H::Center,
                        );
                        c.rolling(("side-performance", first.bit())).centered_text(
                            x,
                            ty + 10.,
                            &text,
                            fitted_size(c, &text, 10., 30.),
                            W::Bold,
                            INK,
                            H::Center,
                        );
                    }
                }
            }
            BarStyle::Network => rate_pair(c, r, Metric::RATE_PAIRS[0], bounds, top + 11., Rail::Down, false),
            BarStyle::Gauges | BarStyle::Dashboard => {
                let full = style == BarStyle::Dashboard;
                let first = top + if full { 31. } else { 9. };
                for i in 0..COLORS.len() {
                    ring_reading(c, r, i, egui::pos2(x, first + i as f32 * 30.), Rail::Down);
                }
                if full {
                    self.plot(
                        c,
                        |r| r.cpu,
                        [x - 14., top + 3., 28., 12.],
                        16.,
                        100.,
                        CPU_COLOR,
                        1.4,
                        0.35,
                        false,
                        false,
                    );
                    for (i, pair) in Metric::RATE_PAIRS.into_iter().enumerate() {
                        rate_pair(c, r, pair, bounds, top + 120. + i as f32 * 25., Rail::Down, false);
                    }
                    for dy in [19., 112.] {
                        c.seg((x - 12., top + dy), (x + 12., top + dy), 1., GRID);
                    }
                }
            }
            BarStyle::Pulse | BarStyle::Cores => {
                c.centered_text(x, top + 6., "CPU", 7.5, W::Semibold, CPU_COLOR, H::Center);
                c.rolling(("side-performance", Metric::Cpu.bit())).centered_text(x, top + 17., &percent(r.cpu), 10., W::Bold, INK, H::Center);
                if style == BarStyle::Pulse {
                    self.cpu_trace_with_tip(c, [x - 14., top + 27., 28., 15.]);
                } else {
                    self.core_bars(c, [x - 13., top + 27., 26., 16.], 6, None);
                }
            }
        }
        self.performance_entry(c, rect, "side-performance");
    }
}
