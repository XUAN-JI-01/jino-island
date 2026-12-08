use super::*;

const BREAKDOWN: [f32; 4] = [COL_X, VIZ_Y - 1., COL_W, 28.];

#[derive(Clone, Copy)]
enum Highlight {
    None,
    Part(usize),
    Available,
    Process(usize),
}

fn hit(c: &Card, used: f32, apps: f32) -> Highlight {
    if !c.live {
        return Highlight::None;
    }
    let [x, y, w, h] = BREAKDOWN;
    let Some(p) = c.ui.ctx().pointer_hover_pos().map(|p| c.to_local(p)) else {
        return Highlight::None;
    };
    if !(x..x + w).contains(&p.x) || !(y..y + h).contains(&p.y) {
        return Highlight::None;
    }
    let share = (p.x - x) / w;
    if share >= used {
        Highlight::Available
    } else {
        Highlight::Part(usize::from(share >= apps))
    }
}

fn available_bracket(c: &Card, share: f32, hover: bool) {
    let [x, y, w, h] = BREAKDOWN;
    let start = x + w * share.clamp(0., 1.);
    let end = x + w;
    if end - start <= 6. {
        return;
    }
    let line = y + h + 5.;
    let hue = mix(RAM, NET, 0.75);
    c.path(
        &[
            (start + 1., line - 3.),
            (start + 1., line),
            (end - 1., line),
            (end - 1., line - 3.),
        ],
        1.,
        alpha(hue, if hover { 0.86 } else { 0.55 }),
    );
    if hover {
        c.fill(
            x + 1.,
            y + 1.,
            (start - x - 1.).max(0.),
            h - 2.,
            2.,
            alpha(Color32::BLACK, 0.34),
        );
        c.stroke(
            start + 0.5,
            y + 0.5,
            (end - start - 1.).max(0.),
            h - 1.,
            2.,
            1.,
            alpha(hue, 0.42),
        );
    }
}

impl App {
    pub(super) fn memory_detail(&self, c: &Card, _time: f64) {
        let r = &self.performance.latest;
        let (parts, free) = memory_parts(r);
        let (used, total) = r.memory.unwrap_or_default();
        let available = total.saturating_sub(used);
        let bytes_if_known = |n| r.memory.map_or_else(|| "—".into(), |_| bytes(n));
        dial(
            c,
            View::Memory,
            r.ram(),
            &percent(r.ram()),
            crate::tr!("已用", "Used"),
        );
        left_rows(
            c,
            [
                (crate::tr!("已用", "Used"), bytes_if_known(used), INK),
                (
                    crate::tr!("可用", "Available"),
                    bytes_if_known(available),
                    INK,
                ),
                (crate::tr!("缓存", "Cache"), bytes_if_known(parts[2].1), INK),
                (crate::tr!("总量", "Total"), bytes_if_known(total), INK),
            ],
        );
        let ratio = |n: u64| (n as f32 / total.max(1) as f32).clamp(0., 1.);
        let ctx = c.ui.ctx();
        let used_fraction = if c.live {
            ctx.animate_value_with_time(
                egui::Id::new("performance-memory-available"),
                ratio(used),
                0.5,
            )
        } else {
            ratio(used)
        };
        let offset = self.list_offset(c, View::Memory, r.by_memory.len());
        let row = row_hover(c, LIST_Y, LIST_ROWS, offset, r.by_memory.len());
        let selection = row.map_or_else(
            || hit(c, used_fraction, ratio(parts[0].1)),
            Highlight::Process,
        );
        let active = match selection {
            Highlight::Part(i) => Some(i),
            Highlight::Process(_) => Some(usize::MAX),
            _ => None,
        };
        let note = match selection {
            Highlight::Process(i) => {
                format!("{} {}", r.by_memory[i].name, bytes(r.by_memory[i].memory))
            }
            Highlight::Part(i) => format!("{} {}", parts[i].0, bytes(parts[i].1)),
            _ => crate::tr!("可用 {}","{} available";bytes_if_known(available)),
        };
        caption(
            c,
            VIZ_Y - 7.,
            crate::tr!("内存构成", "Memory breakdown"),
            &note,
        );
        let [x, y, width, height] = BREAKDOWN;
        c.fill(x,y,width,height,2.,alpha(FAINT,0.35));
        let mut start = x;
        for (i, (_, bytes, hue)) in parts.iter().copied().enumerate() {
            let end = (start + width * ratio(bytes)).min(x+width);
            if end > start {
                let opacity = if active.is_none_or(|a| a == i) {0.9} else {0.38};
                c.fill(start,y,(end-start-0.7).max(0.),height,1.5,alpha(hue,opacity));
            }
            start=end;
        }
        let previous = ctx.data_mut(|d| {
            std::mem::replace(
                d.get_temp_mut_or_default(egui::Id::new("detail-memory-row-active")),
                row.is_some(),
            )
        });
        if let Some(i) = row {
            let before = r.by_memory[..i]
                .iter()
                .map(|p| p.memory)
                .fold(0_u64, u64::saturating_add);
            let bounds = [before, before.saturating_add(r.by_memory[i].memory)];
            let [from, to] = std::array::from_fn(|edge| {
                ctx.animate_value_with_time(
                    egui::Id::new(("detail-memory-span", edge)),
                    ratio(bounds[edge].min(parts[0].1)),
                    if previous { 0.14 } else { 0. },
                )
            });
            if to > from { c.fill(x+width*from,y,width*(to-from),height,1.5,RAM); }
        }
        available_bracket(c, used_fraction, matches!(selection, Highlight::Available));
        let rows =
            parts
                .into_iter()
                .chain([(crate::tr!("空闲", "Free"), free, Color32::from_gray(89))]);
        for (i, (name, n, hue)) in rows.enumerate() {
            let bright = match selection {
                Highlight::None => true,
                Highlight::Part(which) => i == which,
                Highlight::Available => i >= 2,
                Highlight::Process(_) => i == 0,
            };
            let left = COL_X + (i % 2) as f32 * COL_W * 0.5;
            let y = VIZ_Y + 44. + (i / 2) as f32 * 16.;
            c.circle(
                left + 3.,
                y - 3.5,
                2.5,
                alpha(hue, if bright { 1. } else { 0.36 }),
            );
            field(
                c,
                left + 10.,
                left + COL_W * 0.5 - 8.,
                y,
                name,
                &bytes_if_known(n),
                if bright { INK } else { FAINT },
            );
        }
        self.usage_trend(c, View::Memory, 188., 28., self.peak(Reading::ram, 60.));
        self.process_list(c, View::Memory, LIST_Y, LIST_ROWS, &r.by_memory);
    }
}
