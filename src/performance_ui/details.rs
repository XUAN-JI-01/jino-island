use super::*;

type Series = fn(&Reading) -> Option<f32>;

fn series(view: View) -> Series {
    match view {
        View::Overview | View::Cpu => |s| s.cpu,
        View::Gpu => |s| s.gpu,
        View::Memory => Reading::ram,
        View::Disk => |s| sum2(s.disk),
        View::Network => |s| s.network[0],
    }
}

fn field(c: &Card, left: f32, right: f32, y: f32, label: &str, value: &str, hue: Color32) {
    let space = (right - left - c.text_w(label, 9., W::Regular) - 5.).max(0.);
    c.text(left, y, label, 9., W::Regular, MUTED, H::Left);
    c.text(
        right,
        y,
        &c.fit(value, 10., W::Semibold, space),
        10.,
        W::Semibold,
        hue,
        H::Right,
    );
}

fn caption(c: &Card, y: f32, name: &str, note: &str) {
    c.text(COL_X, y, name, 9.5, W::Semibold, INK, H::Left);
    let spare = (COL_W - 8. - c.text_w(name, 9.5, W::Semibold)).max(0.);
    c.text(
        RIGHT,
        y,
        &c.fit(note, 9., W::Regular, spare),
        9.,
        W::Regular,
        MUTED,
        H::Right,
    );
}

fn left_rows(c: &Card, rows: impl IntoIterator<Item = (&'static str, String, Color32)>) {
    for (index, (label, value, hue)) in rows.into_iter().enumerate() {
        field(
            c,
            LEFT,
            SIDE_R,
            180. + 24. * index as f32,
            label,
            &value,
            hue,
        );
    }
}

fn dial(c: &Card, view: View, amount: Option<f32>, text: &str, label: &str) {
    let shown = amount.map(|v| {
        if c.live {
            c.ui.ctx()
                .animate_value_with_time(egui::Id::new(("detail-dial", view.key())), v, 0.4)
        } else {
            v
        }
    });
    let hue = view_color(view);
    c.centered_text(LEFT, VIZ_Y - 7., label, 10., W::Semibold, MUTED, H::Left);
    c.centered_text(LEFT, VIZ_Y + 21., text, if text.len() <= 5 { 29. } else { 22. }, W::Bold, INK, H::Left);
    let width = SIDE_R - LEFT;
    let usable = shown.map(|v| v.clamp(0.,100.) / 100.);
    let ramp = matches!(view, View::Cpu | View::Gpu);
    let slots = if ramp {10} else {16};
    let cell = width/slots as f32;
    let baseline=VIZ_Y+46.;
    for i in 0..slots {
        let at=i as f32/slots as f32;
        let height=if ramp {4.+12.*at} else {7.};
        let x=LEFT+cell*i as f32;
        let top=baseline-height;
        let tint=mix(hue,INK,at*0.23);
        c.fill(x,top,cell-1.2,height,1.,alpha(tint,0.25));
        let fill=usable.map_or(0.,|n|((n-at)*slots as f32).clamp(0.,1.));
        if fill>0. {c.fill(x,top,(cell-1.2)*fill,height,1.,tint);}
    }
    if let Some(n)=usable {
        let x=LEFT+width*n;
        c.poly(&[(x,baseline+1.),(x-2.4,baseline+4.8),(x+2.4,baseline+4.8)],INK);
    }
    if view!=View::Network {
        c.centered_text(LEFT,baseline+11.,"0",7.25,W::Regular,MUTED,H::Left);
        c.centered_text(SIDE_R,baseline+11.,"100%",7.25,W::Regular,MUTED,H::Right);
    }
}

fn load_track(c: &Card, [x, y, w, h]: [f32;4], fraction: f32, color: Color32) {
    c.fill(x, y+h/2.-2., w, 4., 2., alpha(color, 0.18));
    if fraction > 0. { c.fill(x, y+h/2.-2., w*fraction.clamp(0.,1.), 4., 2., color); }
}

impl App {
    pub(super) fn performance_detail(&self, c: &Card, view: View, time: f64) -> Option<View> {
        let (fade, mut action) = self.resource_tabs(c, view);
        let [x, y, w, h] = BACK;
        let back = c
            .hit(x, y - 3., w, h + 6., "performance-back")
            .on_hover_text(crate::tr!("返回总览", "Back to overview"));
        let hover = c.hover_t(&back).0;
        c.fill(x, y, w, h, h * 0.5, mix(SURFACE, RAISED, hover));
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        c.path(
            &[(cx + 1.5, cy - 3.5), (cx - 2., cy), (cx + 1.5, cy + 3.5)],
            1.6,
            mix(MUTED, INK, hover),
        );
        if back.clicked() {
            action = Some(View::Overview);
        }
        let pane = c.faded(fade);
        match view {
            View::Overview | View::Cpu | View::Gpu => self.processor_detail(&pane, view, time),
            View::Memory => self.memory_detail(&pane, time),
            View::Network | View::Disk => self.io_detail(&pane, view, time),
        }
        action
    }

    fn resource_tabs(&self, c: &Card, view: View) -> (f32, Option<View>) {
        let selected = View::DETAILS
            .iter()
            .position(|tab| *tab == view)
            .unwrap_or(0) as f32;
        let pos = c.ui.ctx().animate_value_with_time(
            egui::Id::new("performance-tab-slide"),
            selected,
            0.22,
        );
        let stride = tab_w() + TAB_GAP;
        let w = tab_w();
        let accent = view_color(view);
        let sx = LEFT + pos * stride;
        c.fill(sx+3., TAB_Y+TAB_H-1., w-6., 2., 1., accent);
        let r = &self.performance.latest;
        let mut next = None;
        for (i, tab) in View::DETAILS.iter().copied().enumerate() {
            let x = LEFT + stride * i as f32;
            let strength = (1. - (i as f32 - pos).abs()).clamp(0., 1.);
            let col = view_color(tab);
            let hit = c.hit(x, TAB_Y, w, TAB_H, ("performance-view", i));
            if hit.clicked() && tab != view {
                next = Some(tab);
            }
            if i > 0 { c.seg((x-2.,TAB_Y+5.), (x-2.,TAB_Y+TAB_H-6.), 0.6, alpha(INK,0.18)); }
            if hit.hovered() { c.fill(x+6., TAB_Y+1., w-12., 1., 0.5, alpha(col,0.6)); }
            c.circle(x + 8., TAB_Y + 10., 2., col);
            c.centered_text(
                x + 14.,
                TAB_Y + 10.,
                tab.label(),
                9.,
                W::Regular,
                mix(MUTED, INK, strength),
                H::Left,
            );
            let read = series(tab);
            let (text, scale) = match tab {
                View::Network => (
                    speed(read(r)),
                    self.throughput_scale(|s| s.network, 64_000.),
                ),
                View::Disk => (
                    speed(read(r)),
                    self.throughput_scale(|s| [sum2(s.disk), None], 1_000_000.),
                ),
                _ => (percent(read(r)), 100.),
            };
            let font = if matches!(tab, View::Disk | View::Network) {
                10.5
            } else {
                12.5
            };
            c.text(
                x + 7.,
                TAB_Y + 28.,
                &c.fit(&text, font, W::Bold, w - 11.),
                font,
                W::Bold,
                INK,
                H::Left,
            );
            self.plot(
                c,
                read,
                [x + 7., TAB_Y + 32., w - 14., 8.],
                60.,
                scale,
                alpha(col, 0.55 + 0.45 * strength),
                1.,
                strength * 0.22,
                false,
                false,
            );
        }
        (1. - 0.85 * (pos - selected).abs().min(1.), next)
    }

    fn usage_trend(&self, c: &Card, view: View, top: f32, height: f32, peak: Option<f32>) {
        let end = top + height;
        let color = view_color(view);
        let domain = (peak.unwrap_or(100.).max(series(view)(&self.performance.latest).unwrap_or(0.)).clamp(1.,100.) / 10.).ceil() * 10.;
        let note = peak
            .map(|n| crate::tr!("量程 {domain:.0}% · 峰值 {n:.0}%","Scale {domain:.0}% · Peak {n:.0}%";))
            .unwrap_or_default();
        caption(c, top - 7., crate::tr!("最近一分钟", "Last minute"), &note);
        for level in [top + height * 0.5, end] {
            c.seg((COL_X, level), (RIGHT, level), 0.7, GRID);
        }
        if let Some((x, y)) = self.plot(
            c,
            series(view),
            [COL_X, top, COL_W, height],
            60.,
            domain,
            color,
            1.45,
            0.27,
            false,
            true,
        ) {
            c.circle(x, y, 2.1, mix(color, INK, 0.28));
        }
    }

    fn processor_detail(&self, c: &Card, view: View, time: f64) {
        let r = &self.performance.latest;
        let gpu = view == View::Gpu;
        let value = series(view)(r);
        let peak = self.peak(series(view), 60.);
        let color = view_color(view);
        dial(c, view, value, &percent(value), crate::tr!("占用", "Usage"));
        let heat = if gpu { r.gpu_temp } else { r.cpu_temp };
        let heat_row = self.settings.performance_temperature.then(|| {
            (
                crate::tr!("温度", "Temperature"),
                temperature(heat),
                temperature_color(heat),
            )
        });
        let peak_row = (crate::tr!("一分钟峰值", "Peak (1 min)"), percent(peak), INK);
        self.usage_trend(c, view, VIZ_Y, 56., peak);
        if gpu {
            let usage =
                |m: Option<(u64, u64)>| m.map_or_else(|| "—".into(), |(used, _)| bytes(used));
            left_rows(
                c,
                heat_row.into_iter().chain([
                    (
                        crate::tr!("专用显存", "Dedicated GPU memory"),
                        usage(r.video_memory),
                        INK,
                    ),
                    (
                        crate::tr!("共享显存", "Shared GPU memory"),
                        usage(r.shared_memory),
                        INK,
                    ),
                    peak_row,
                ]),
            );
            caption(c, 180., crate::tr!("引擎", "Engines"), "");
            let engines = &r.gpu_engines[..r.gpu_engines.len().min(4)];
            if engines.is_empty() {
                c.text(
                    COL_X,
                    198.,
                    crate::tr!(
                        "显卡驱动没有提供引擎信息",
                        "Your GPU driver provides no engine data"
                    ),
                    9.,
                    W::Regular,
                    MUTED,
                    H::Left,
                );
            }
            for (i, &(engine, load)) in engines.iter().enumerate() {
                let y = 198. + ROW * i as f32;
                field(c, COL_X, RIGHT, y, engine, &percent(Some(load)), INK);
                let rect = [COL_X + 52., y - 9., COL_W - 96., 9.];
                load_track(c, rect, load / 100., color);
            }
            let top = 206. + engines.len().max(1) as f32 * ROW;
            caption(
                c,
                top,
                if r.gpu_name.is_empty() {
                    crate::tr!("显卡型号未知", "Unknown GPU model")
                } else {
                    &r.gpu_name
                },
                crate::tr!("显存", "GPU memory"),
            );
            let memories = [
                (crate::tr!("专用", "Dedicated"), r.video_memory),
                (crate::tr!("共享", "Shared"), r.shared_memory),
            ];
            for (i, (name, mem)) in memories.into_iter().enumerate() {
                let y = top + ROW * (i + 1) as f32;
                field(c, COL_X, RIGHT, y, name, &capacity(mem), INK);
                load_track(c, [COL_X + 43., y-9., COL_W-124., 9.], share(mem).unwrap_or(0.), color);
            }
        } else {
            let clock = r
                .cpu_mhz
                .map_or_else(|| "—".into(), |mhz| format!("{:.2} GHz", mhz / 1000.));
            let user = value
                .zip(r.cpu_kernel)
                .map(|(cpu, kernel)| (cpu - kernel).max(0.));
            left_rows(
                c,
                heat_row.into_iter().chain([
                    (crate::tr!("频率", "Clock"), clock, INK),
                    (crate::tr!("用户态", "User"), percent(user), INK),
                    (crate::tr!("内核态", "Kernel"), percent(r.cpu_kernel), INK),
                    peak_row,
                ]),
            );
            let title = if r.cores.is_empty() {
                crate::tr!("逻辑处理器", "Logical CPUs").to_string()
            } else {
                crate::tr!("逻辑处理器 · {}","Logical CPUs · {}";r.cores.len())
            };
            let busiest = r
                .cores
                .iter()
                .copied()
                .reduce(f32::max)
                .map(|v| crate::tr!("最忙的核 {v:.0}%","Busiest core {v:.0}%";))
                .unwrap_or_default();
            caption(c, 180., &title, &busiest);
            self.core_bars(c, [COL_X, 187., COL_W, 25.], 32, Some(time));
            self.process_list(c, View::Cpu, LIST_Y, LIST_ROWS, &r.by_cpu);
        }
    }

    fn process_list(&self, c: &Card, view: View, y: f32, rows: usize, processes: &[Process]) {
        let memory = view == View::Memory;
        let scrollable = memory || view == View::Cpu;
        let label = match view {
            View::Memory => crate::tr!("占用内存最多的程序", "Top apps by memory"),
            View::Disk => crate::tr!("读写最多的程序", "Top apps by disk I/O"),
            _ => crate::tr!("占用最高的程序", "Top apps by CPU"),
        };
        caption(c, y, label, "");
        if processes.is_empty() {
            c.text(
                COL_X,
                y + 20.,
                crate::tr!("正在统计…", "Collecting data…"),
                10.,
                W::Regular,
                FAINT,
                H::Left,
            );
            return;
        }
        let amount = |p: &Process| match view {
            View::Memory => p.memory as f32,
            View::Disk => p.io,
            _ => p.cpu,
        };
        let limit = amount(&processes[0]).max(0.001);
        let offset = if scrollable {
            self.list_offset(c, view, processes.len())
        } else {
            0.
        };
        let hover = row_hover(c, y, rows, offset, processes.len());
        let color = view_color(view);
        let window = c.clipped(COL_X - 6., y + 7., COL_W + 12., rows as f32 * ROW);
        let first = offset.floor() as usize;
        let end = (first + rows + usize::from(scrollable)).min(processes.len());
        for (rank, program) in (first..end).zip(&processes[first..end]) {
            let base = y + 20. + (rank as f32 - offset) * ROW;
            if hover == Some(rank) {
                window.fill(COL_X - 4., base - 13., COL_W + 8., 17., 4., RAISED);
            }
            program_icon(&window, COL_X, base - 11., 13., program, color);
            window.text(
                COL_X + 18.,
                base,
                &window.fit(&program.name, 10., W::Regular, 96.),
                10.,
                W::Regular,
                INK,
                H::Left,
            );
            let x = COL_X + 117.;
            let ratio = (amount(program) / limit).clamp(0., 1.);
            window.fill(x, base - 5., 48., 3., 1.5, alpha(color, 0.16));
            window.fill(
                x,
                base - 5.,
                (48. * ratio).max(1.),
                3.,
                1.5,
                mix(color, SURFACE, (rank as f32 * 0.12).min(0.45)),
            );
            let number = match view {
                View::Memory => bytes(program.memory),
                View::Disk => speed(Some(program.io)),
                _ => format!("{:.1}%", program.cpu),
            };
            window.text(RIGHT, base, &number, 10., W::Bold, INK, H::Right);
        }
        if scrollable && processes.len() > rows {
            let height = rows as f32 * ROW - 4.;
            let thumb = (height * rows as f32 / processes.len() as f32).max(12.);
            let top = y + 9. + (height - thumb) * offset / (processes.len() - rows) as f32;
            c.fill(RIGHT + 7., y + 9., 2., height, 1., alpha(INK, 0.08));
            c.fill(
                RIGHT + 7.,
                top,
                2.,
                thumb,
                1.,
                alpha(color, if hover.is_some() { 0.75 } else { 0.42 }),
            );
        }
    }

    fn io_detail(&self, c: &Card, view: View, time: f64) {
        let r = &self.performance.latest;
        let network = view == View::Network;
        let read: fn(&Reading) -> [Option<f32>; 2] =
            if network { |s| s.network } else { |s| s.disk };
        let [incoming, outgoing] = read(r);
        let color = view_color(view);
        let peak = self.peak(series(view), 60.);
        let peak_label = crate::tr!("一分钟峰值", "Peak (1 min)");
        if network {
            let (number, unit) = speed_parts(incoming);
            let sweep = incoming.map(|rate| (rate.max(1e3) / 1e3).log10() * 100. / 6.);
            dial(
                c,
                view,
                sweep,
                &number,
                &crate::tr!("{unit} 下载","{unit} download";),
            );
            let rate = [incoming, outgoing].into_iter().flatten().reduce(f32::max);
            let used = r
                .link_speed
                .filter(|&b| b > 0)
                .zip(rate)
                .map(|(b, r)| (800. * r / b as f32).min(100.));
            left_rows(
                c,
                [
                    (crate::tr!("上传", "Upload"), speed(outgoing), INK),
                    (
                        crate::tr!("链路", "Link"),
                        r.link_speed.map_or_else(|| "—".into(), link),
                        INK,
                    ),
                    (crate::tr!("链路占用", "Link usage"), percent(used), INK),
                    (peak_label, speed(peak), INK),
                ],
            );
        } else {
            dial(
                c,
                view,
                r.disk_active,
                &percent(r.disk_active),
                crate::tr!("活动时间", "Active time"),
            );
            left_rows(
                c,
                [
                    (crate::tr!("读取", "Read"), speed(incoming), INK),
                    (crate::tr!("写入", "Write"), speed(outgoing), INK),
                    (crate::tr!("合计", "Total"), speed(sum2(read(r))), INK),
                    (peak_label, speed(peak), INK),
                ],
            );
        }
        let scale = self.throughput_scale(read, if network { 64_000. } else { 1_000_000. });
        caption(
            c,
            VIZ_Y - 7.,
            if network {
                crate::tr!("下载 ↑   上传 ↓", "Download ↑   Upload ↓")
            } else {
                crate::tr!("读取 ↑   写入 ↓", "Read ↑   Write ↓")
            },
            &crate::tr!("刻度 {}","Scale {}";speed(Some(scale))),
        );
        let half = if network { VIZ_H * 0.5 } else { 28. };
        for lane in 0..2 {
            let lower = lane == 1;
            let top = VIZ_Y + if lower { half + 1. } else { 0. };
            self.plot(
                c,
                |s| read(s)[lane],
                [COL_X, top, COL_W, half - 1.],
                60.,
                scale,
                if lower { secondary(color) } else { color },
                1.4,
                if lower { 0.22 } else { 0.32 },
                lower,
                true,
            );
        }
        c.seg((COL_X, VIZ_Y + half), (RIGHT, VIZ_Y + half), 0.9, GRID);
        if network {
            caption(
                c,
                LIST_Y,
                crate::tr!("网卡启用以来", "Since adapter started"),
                "",
            );
            let totals = r.net_total;
            let fields = [
                (crate::tr!("已接收", "Received"), totals.map(|n| n[0])),
                (crate::tr!("已发送", "Sent"), totals.map(|n| n[1])),
                (
                    crate::tr!("合计", "Total"),
                    totals.map(|n| n[0].saturating_add(n[1])),
                ),
            ];
            for (i, (label, n)) in fields.into_iter().enumerate() {
                let y = LIST_Y + 20. + ROW * i as f32;
                c.fill(
                    COL_X,
                    y - 8.,
                    3.,
                    9.,
                    1.5,
                    [color, secondary(color), FAINT][i],
                );
                field(
                    c,
                    COL_X + 9.,
                    RIGHT,
                    y,
                    label,
                    &n.map_or_else(|| "—".into(), bytes),
                    INK,
                );
            }
        } else {
            let extra = r.volumes.len().saturating_sub(3);
            let note = if extra > 0 {
                crate::tr!("另有 {extra} 个分区","{extra} more volumes";)
            } else {
                String::new()
            };
            caption(c, 180., crate::tr!("本地分区", "Local volumes"), &note);
            if r.volumes.is_empty() {
                c.text(
                    COL_X,
                    198.,
                    crate::tr!("正在统计…", "Collecting data…"),
                    10.,
                    W::Regular,
                    FAINT,
                    H::Left,
                );
            }
            for (i, v) in r.volumes.iter().take(3).enumerate() {
                let y = 198. + i as f32 * ROW;
                let share = share(Some((v.used, v.total))).unwrap_or(0.);
                let letter = format!("{}:", v.letter);
                field(
                    c,
                    COL_X,
                    RIGHT,
                    y,
                    &letter,
                    &capacity(Some((v.used, v.total))),
                    INK,
                );
                glass_bar(
                    c,
                    [COL_X + 20., y - 10., 110., 12.],
                    &[(share, if share >= 0.9 { HOT } else { color })],
                    None,
                    r.disk_active.unwrap_or(0.) / 100.,
                    time,
                    23 + i as u32,
                    &letter,
                );
            }
            let y = 204. + r.volumes.len().clamp(1, 3) as f32 * ROW;
            let rows = (((BODY_BOTTOM - y - 30.) / ROW).floor() as usize + 1).min(5);
            self.process_list(c, view, y, rows, &r.by_io);
        }
    }
}

mod memory;
