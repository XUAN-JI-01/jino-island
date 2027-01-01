//! 系统性能的常驻读数、硬件详情与设置。总览绘制位于 overview。
mod overview;
mod meters;
mod program_icons;
mod resident;
use meters::glass_bar;
use program_icons::program_icon;
mod details;
mod traces;
use crate::{
    app::{App, PERFORMANCE_PAGE},
    paint::{alpha, mix, Card, H},
    performance::{BarStyle, CustomColumn, Metric, Process, Reading, View},
    theme::W,
};
use eframe::egui::{self, Color32, Pos2};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// ---------- 配色：每类硬件一种主色，次级读数（上传、写入）取主色的浅色 ----------
const COLORS: [Color32; 3] = [
    Color32::from_rgb(99, 218, 207),
    Color32::from_rgb(171, 156, 245),
    Color32::from_rgb(233, 189, 117),
];
pub(crate) const CPU_COLOR: Color32 = COLORS[0];
const GPU: Color32 = COLORS[1];
const RAM: Color32 = COLORS[2];
const LETTERS: [&str; 3] = ["C", "G", "M"];
const INK: Color32 = Color32::from_rgb(236, 240, 244);
const MUTED: Color32 = Color32::from_rgb(150, 158, 168);
const FAINT: Color32 = Color32::from_rgb(98, 104, 114);
const SURFACE: Color32 = Color32::from_rgb(24, 26, 30);
const RAISED: Color32 = Color32::from_rgb(36, 39, 45);
const GRID: Color32 = Color32::from_rgb(44, 48, 55);
const DISK: Color32 = Color32::from_rgb(240, 146, 170);
const NET: Color32 = Color32::from_rgb(110, 178, 250);
const HOT: Color32 = Color32::from_rgb(255, 128, 102);
const KERNEL: Color32 = Color32::from_rgb(246, 138, 108);

/// 展开页高度：总览要像一块小屏，比其它页高。
pub(crate) const PAGE_H: f32 = 360.0;
pub(crate) const OVERVIEW_H:f32=IO_Y+IO_H+14.0;
/// 正文左右边界（导航箭头之间）。
const LEFT: f32 = 37.0;
const RIGHT: f32 = 381.0;
// 总览的三张硬件仪表与两张传输卡共用左右基线。
const CARD_GAP: f32 = crate::paint::island_frame::PANEL_GAP as f32;
const TOP_Y: f32 = 36.0;
const TOP_H: f32 = 128.0;
const IO_Y: f32 = TOP_Y + TOP_H + CARD_GAP;
const IO_H: f32 = 56.0;
// 详情页：页签条
const TAB_Y: f32 = 36.0;
const TAB_H: f32 = 44.0;
const TAB_GAP: f32 = 5.0;
// 详情页：左列大环与读数，右列主视图与列表
const SIDE_R: f32 = 141.0;
const COL_X: f32 = 161.0;
const COL_W: f32 = RIGHT - COL_X;
const VIZ_Y: f32 = 104.0;
const VIZ_H: f32 = 96.0;
const LIST_Y: f32 = VIZ_Y + VIZ_H + 34.0;
/// 列表行距。
const ROW: f32 = 18.0;
const BODY_BOTTOM: f32 = 344.0;
const GB: f64 = 1073741824.0;
/// 颗粒闪烁的刷新间隔：只在展开页可见时按这个节奏重绘，不跑满帧。
const SHIMMER: Duration = Duration::from_millis(90);

fn tab_w() -> f32 {
    (RIGHT - LEFT - TAB_GAP * 4.) / 5.
}
fn card_column(index: usize, count: usize, top: f32, height: f32) -> [f32; 4] {
    let (x, width) = crate::paint::island_frame::panel_column(index, count);
    [x, top, width, height]
}

fn top_card(index: usize) -> [f32; 4] {
    card_column(index,3,TOP_Y,TOP_H)
}
fn io_card(index: usize) -> [f32; 4] {
    card_column(index, 2, IO_Y, IO_H)
}
const BACK: [f32; 4] = [81.0, 10.0, 26.0, 18.0];

fn view_color(view: View) -> Color32 {
    match view {
        View::Cpu | View::Overview => CPU_COLOR,
        View::Gpu => GPU,
        View::Memory => RAM,
        View::Disk => DISK,
        View::Network => NET,
    }
}
fn secondary(color: Color32) -> Color32 {
    mix(color, INK, 0.5)
}
fn percent(value: Option<f32>) -> String {
    value.filter(|n| n.is_finite()).map_or_else(|| "—".into(), |n| format!("{n:.0}%"))
}
struct Rate { value: f32, unit: &'static str, decimals: usize }

impl Rate {
    fn measured(raw: Option<f32>) -> Option<Self> {
        let raw = raw.filter(|n| n.is_finite() && *n >= 0.)?;
        let (factor,unit) = if raw<1000. { (1., "B/s") }
            else if raw<1e6 { (1e3,"KB/s") } else if raw<1e9 { (1e6,"MB/s") } else { (1e9,"GB/s") };
        let value = raw / factor;
        Some(Self { value, unit, decimals: usize::from(factor>1. && value<100.) })
    }
    fn text(&self, separator: &str, unit: &str) -> String {
        format!("{:.*}{separator}{unit}",self.decimals,self.value)
    }
}
pub(crate) fn speed(value: Option<f32>) -> String {
    Rate::measured(value).map_or_else(||"—".into(), |r|r.text(" ",r.unit))
}
/// 速率拆成数字和单位，大环中心分两行排。
fn speed_parts(value: Option<f32>) -> (String, &'static str) {
    Rate::measured(value).map_or_else(||("—".into(),""), |r|(r.text("",""),r.unit))
}
/// 字节数，按 Windows 的习惯用 1024 进制、写作 GB / MB。
fn bytes(n: u64) -> String {
    let (shift, unit, digits) = match n {
        0..=1_048_575 => (10,"KB",0),
        1_048_576..=1_073_741_823 => (20,"MB",0),
        1_073_741_824..=1_099_511_627_775 => (30,"GB",usize::from(n < 100*(1u64<<30))),
        _ => (40,"TB",1),
    };
    format!("{:.*} {unit}",digits,n as f64/(1u64<<shift) as f64)
}
pub(crate) fn capacity(value: Option<(u64, u64)>) -> String {
    let Some((used,total)) = value else { return "—".into() };
    let digits=usize::from((total as f64)<100.*GB);
    format!("{:.*} / {:.*} GB",digits,used.min(total) as f64/GB,digits,total as f64/GB)
}
fn link(bits: u64) -> String {
    if bits >= 1_000_000_000 { format!("{:.1} Gbps", bits as f64 / 1e9) } else { format!("{:.0} Mbps", bits as f64 / 1e6) }
}
/// 内存构成：程序（已用减去内核常驻）、内核、缓存（可随时回收，在可用里），以及剩下的空闲。
pub(crate) fn memory_parts(r: &Reading) -> ([(&'static str, u64, Color32); 3], u64) {
    let (used, total) = r.memory.unwrap_or((0, 0));
    let occupied=used.min(total);
    let kernel=occupied.min(r.memory_kernel.unwrap_or(0));
    let available=total-occupied;
    let free=r.memory_free.unwrap_or_else(||available.saturating_sub(r.memory_cache.unwrap_or(0))).min(available);
    let cache_color=mix(mix(RAM,NET,0.75),SURFACE,0.5);
    ([(crate::tr!("程序", "Apps"),occupied-kernel,RAM),
      (crate::tr!("内核", "Kernel"),kernel,KERNEL),
      (crate::tr!("缓存", "Cache"),available-free,cache_color)],free)
}
fn share(value: Option<(u64, u64)>) -> Option<f32> {
    let (used,total)=value?;
    (total>0).then(||used.min(total) as f32/total as f32)
}
fn temperature_color(reading: Option<f32>) -> Color32 {
    match reading.filter(|t| t.is_finite()) {
        Some(t) if t >= 85.0 => HOT,
        Some(t) if t >= 75.0 => RAM,
        _ => INK,
    }
}

fn temperature(reading: Option<f32>) -> String {
    reading.filter(|v| v.is_finite())
        .map_or_else(|| "—".into(), |v| format!("{v:.0} °C"))
}

fn metric(reading: &Reading, index: usize) -> Option<f32> {
    match index {
        0 => reading.cpu,
        1 => reading.gpu,
        2 => reading.ram(),
        _ => None,
    }
}

fn sum2(values: [Option<f32>; 2]) -> Option<f32> {
    values.into_iter().flatten().reduce(|a, b| a + b)
}

fn metric_color(m: Metric) -> Color32 {
    match m {
        Metric::Cpu | Metric::CpuTemp => CPU_COLOR,
        Metric::Gpu | Metric::Vram | Metric::GpuTemp => GPU,
        Metric::Ram => RAM,
        Metric::Download => NET,
        Metric::Upload => secondary(NET),
        Metric::Read => DISK,
        Metric::Write => secondary(DISK),
    }
}

/// 环形占用：从正上方顺时针走，两端圆头，进度弧始终落在轨道里；
/// `glow` 时弧中间再走一道细亮芯，末端一颗亮点，光都收在轨道宽度以内，不往外溢。
fn gauge(c: &Card, x: f32, y: f32, r: f32, width: f32, value: Option<f32>, color: Color32, glow: bool) {
    c.track(x, y, r, width, alpha(color, 0.12));
    let Some(v) = value.map(|v| v.clamp(0., 100.) / 100.).filter(|v| *v > 0.004) else {
        return;
    };
    let start = -FRAC_PI_2;
    let end = start + v * TAU;
    let (sine, cosine) = end.sin_cos();
    let tip = egui::pos2(x + r * cosine, y + r * sine);
    let cap = width * 0.5;
    c.arc(x, y, r, start, end, width, color);
    c.circle(x, y - r, cap, color);
    c.circle(tip.x, tip.y, cap, color);
    if glow {
        c.arc(x, y, r, start, end, width * 0.3, alpha(mix(color, Color32::WHITE, 0.45), 0.55));
        c.glow(tip.x, tip.y, cap, alpha(mix(color, Color32::WHITE, 0.4), 0.6));
        c.circle(tip.x, tip.y, width * 0.2, mix(color, Color32::WHITE, 0.75));
    }
}

/// 鼠标落在右列哪一行程序上（行从 `y + 20` 起、行距 `ROW`；可见 `rows` 行，已滚过 `offset` 行，共 `total` 行）。
/// 整个列表区连成一片按最近的行算，行与行之间没有空隙，快速扫过时不会短暂落空。返回在整个列表里的名次。
fn row_hover(c: &Card, y: f32, rows: usize, offset: f32, total: usize) -> Option<usize> {
    if !c.live { return None; }
    let visible = rows.min(total);
    let pointer = c.to_local(c.ui.ctx().pointer_hover_pos()?);
    let start = y + 6.5;
    let bounds = egui::Rect::from_min_max(
        egui::pos2(COL_X - 5., start),
        egui::pos2(RIGHT + 5., start + visible as f32 * ROW),
    );
    if visible == 0 || !bounds.contains(pointer) || pointer.x >= bounds.right() || pointer.y >= bounds.bottom() {
        return None;
    }
    let row = (pointer.y - start) / ROW + offset;
    Some((row.max(0.) as usize).min(total - 1))
}

/// CPU、内存详情的程序列表一屏几行；更多的名次滚动查看。
const LIST_ROWS: usize = 5;

/// 可滚动程序列表占的区域（页面坐标）：滚轮落在这里只滚列表，不翻页。
pub(crate) fn list_area() -> egui::Rect {
    egui::Rect::from_min_size(Pos2::new(COL_X - 6., LIST_Y + 7.), egui::vec2(RIGHT - COL_X + 18., LIST_ROWS as f32 * ROW))
}

/// 霓虹折线：宽而淡的光、中等的光、亮芯三层叠出来。
fn neon(c: &Card, pts: &[(f32, f32)], width: f32, color: Color32) {
    c.path(pts, width * 4.5, alpha(color, 0.06));
    c.path(pts, width * 2.2, alpha(color, 0.16));
    c.path(pts, width, mix(color, Color32::WHITE, 0.18));
}

impl App {
    pub(crate) fn performance_card_height(&self) -> f32 {
        let r = &self.performance.latest;
        match self.performance_view() {
            View::Overview => OVERVIEW_H,
            View::Cpu | View::Memory => {
                let count = if self.performance_view()==View::Cpu { r.by_cpu.len() } else { r.by_memory.len() };
                (LIST_Y + 20. + ROW * count.clamp(1, LIST_ROWS) as f32).max(288.)
            }
            View::Gpu => 261. + ROW * r.gpu_engines.len().clamp(1,4) as f32,
            View::Disk | View::Network => PAGE_H,
        }
    }

    pub(crate) fn performance_on_bar(&self) -> bool {
        self.module_on(PERFORMANCE_PAGE) && self.settings.show_performance && !self.effective_minimal()
            && (self.settings.performance_bar != BarStyle::Custom || self.settings.performance_visible_metrics() != 0)
    }
    /// 岛内当前显示的页面：先看岛内的临时选择，没有就用设置里的。
    pub(crate) fn performance_view(&self) -> View {
        self.performance.view.unwrap_or(self.settings.performance_view)
    }

    /// 当前详情页的程序列表还能往下滚几行；不是 CPU、内存详情或列表不满一屏时为 0。
    pub(crate) fn performance_list_max(&self) -> usize {
        let count = match self.performance_view() {
            View::Cpu => self.performance.latest.by_cpu.len(),
            View::Memory => self.performance.latest.by_memory.len(),
            _ => 0,
        };
        count.saturating_sub(LIST_ROWS)
    }

    fn list_offset(&self, c: &Card, view: View, len: usize) -> f32 {
        let target = self.performance.list_first.min(len.saturating_sub(LIST_ROWS)) as f32;
        c.scroll_position(("performance-list-offset",view.key()),target).clamp(0.,len.saturating_sub(LIST_ROWS) as f32)
    }

    // ---------- 展开页 ----------

    pub(crate) fn page_performance(&mut self, c: &Card) {
        let ctx = c.ui.ctx().clone();
        let t = ctx.input(|i| i.time);
        let view = self.performance_view();
        if c.live && view != View::Overview {
            ctx.request_repaint_after(SHIMMER);
        }
        // 换到别的详情页时程序列表回到顶部；同一页收起再展开还停在原处。
        if view != self.performance.list_view {
            self.performance.list_view = view;
            self.performance.list_first = 0;
        }
        self.performance.list_first = self.performance.list_first.min(self.performance_list_max());
        // 总览 ↔ 详情切换时整页交叉淡入，并有一点缩放，像推进去 / 退出来。
        // 动画状态不区分可交互与否：展开到一半（只画不交互）和展开完成共用一份，重新展开时不会从旧值再跳一次。
        let duration = if crate::bar_layout::animations_enabled() { 0.26 } else { 0.0 };
        let depth = ctx.animate_bool_with_time(egui::Id::new("performance-depth"), view != View::Overview, duration);
        if depth < 1.0 {
            let alpha = (1.0 - depth).powi(2);
            let layer = c.faded(alpha).scaled(209.5, PAGE_H / 2.0, 1.0 + 0.04 * depth);
            let layer = if view == View::Overview { layer } else { layer.ghost() };
            if let Some(next) = self.performance_overview(&layer, &self.performance.latest) {
                self.performance.view = Some(next);
            }
        }
        if depth > 0.0 {
            let layer = c.faded(depth * depth).scaled(209.5, PAGE_H / 2.0, 0.96 + 0.04 * depth);
            let layer = if view == View::Overview { layer.ghost() } else { layer };
            let shown = if view == View::Overview { self.performance.last_detail } else { view };
            if let Some(next) = self.performance_detail(&layer, shown, t) {
                self.performance.view = Some(next);
            }
        }
        if view != View::Overview {
            self.performance.last_detail = view;
        }
    }

    // ---------- 设置页 ----------

    /// 设置里的样式缩略：一段岛身，里面直接画常驻样式本身，宽的样式整体缩小。
    fn performance_style_preview(&self, ui: &egui::Ui, style: BarStyle, rect: egui::Rect, order: &[Metric]) {
        if !ui.is_rect_visible(rect) || !rect.is_positive() { return; }
        let metrics = self.settings.performance_visible_metrics();
        let width = 18.0 + style.width(metrics, order).max(40.0);
        let scale = (rect.width() / width).min(rect.height() / 30.0).min(1.0);
        let area = egui::Rect::from_center_size(rect.center(), egui::vec2(width, 30.0) * scale);
        let painter = ui.painter();
        painter.rect_filled(area, area.height() * 0.5, Color32::BLACK);
        if metrics == 0 && matches!(style, BarStyle::Custom) {
            painter.circle_stroke(area.center(), 5.0 * scale, (1.4 * scale, FAINT));
        } else {
            let mut canvas = Card::new(ui, area.min, area);
            canvas.s = scale;
            self.paint_performance_style(&canvas.ghost(), width * 0.5, style, order);
        }
    }

    fn performance_metric_settings(&mut self, ui: &mut egui::Ui) -> smallvec::SmallVec<[Metric; 16]> {
        const GAP: f32 = 6.;
        const CHIP_HEIGHT: f32 = 34.;
        let mut order: smallvec::SmallVec<[Metric; 16]> =
            Metric::ordered(&self.settings.performance_metric_order).collect();
        let width = ui.available_width();
        let columns = (((width + GAP) / (148. + GAP)) as usize).clamp(1, 5);
        let rows = order.len().div_ceil(columns);
        let size = egui::vec2((width + GAP) / columns as f32 - GAP, CHIP_HEIGHT);
        let stride = size + egui::vec2(GAP, GAP);
        let (grid, _) = ui.allocate_exact_size(egui::vec2(width, stride.y * rows as f32 - GAP), egui::Sense::hover());
        let slot = |index: usize| {
            let offset = egui::vec2((index % columns) as f32 * stride.x, (index / columns) as f32 * stride.y);
            egui::Rect::from_min_size(grid.min + offset, size)
        };
        let ctx = ui.ctx().clone();
        let (released_primary, primary_down, escape, pressed_at) = ui.input(|input| (
            input.pointer.button_released(egui::PointerButton::Primary),
            input.pointer.primary_down(), input.key_pressed(egui::Key::Escape), input.pointer.press_origin(),
        ));
        let finished = released_primary && !escape;
        let gesture = if finished { ctx.drag_stopped_id() } else if primary_down && !escape { ctx.dragged_id() } else { None };
        let monitor_temperature = self.settings.performance_temperature;
        let available = |m: Metric| monitor_temperature || (m.bit() & Metric::TEMPERATURE_MASK) == 0;
        let source = gesture.and_then(|id| order.iter().position(|&m| metric_chip_id(m) == id && available(m)));
        let mut floating = None;
        if let (Some(index), Some(cursor)) = (source.filter(|_| ui.is_enabled()), ctx.pointer_interact_pos()) {
            let item = order[index];
            let margin = GAP * 0.5;
            if grid.expand(margin).intersect(ui.clip_rect()).contains(cursor) {
                let cell = cursor - grid.min + egui::Vec2::splat(margin);
                let column = ((cell.x / stride.x) as usize).min(columns - 1);
                let target = (((cell.y / stride.y) as usize) * columns + column).min(order.len() - 1);
                if index != target {
                    if index < target { order[index..=target].rotate_left(1); }
                    else { order[target..=index].rotate_right(1); }
                    if finished {
                        self.settings.performance_metric_order.clear();
                        self.settings.performance_metric_order.extend_from_slice(&order);
                        ctx.request_repaint_of(egui::ViewportId::ROOT);
                    }
                }
            }
            if !finished {
                let travel = cursor - pressed_at.unwrap_or(cursor);
                floating = Some((item, slot(index).translate(travel)));
            }
        }
        let drag_edge = crate::settings_theme::accent(&ctx);
        let mut unavailable = ui.painter().clone();
        unavailable.multiply_opacity(0.48);
        for (index, &metric) in order.iter().enumerate() {
            let rect = slot(index);
            let enabled = available(metric);
            let mut response = if enabled {
                ui.interact(rect, metric_chip_id(metric), egui::Sense::click_and_drag())
                    .on_hover_cursor(egui::CursorIcon::Grab)
            } else {
                ui.interact(rect, metric_chip_id(metric), egui::Sense::hover()).on_hover_text(crate::tr!("先开启温度监测", "Enable temperature monitoring first"))
            };
            if response.clicked() {
                self.settings.performance_metrics ^= metric.bit();
                response.mark_changed();
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
            let on = self.settings.performance_metrics & metric.bit() != 0;
            crate::extras::setting_switch_info(ui,&response,on,metric.label(),ui.is_enabled() && enabled);
            if let Some((_, ghost)) = floating.filter(|(m, _)| *m == metric) {
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                ui.painter().rect_filled(rect, 14., alpha(drag_edge, 0.16));
                ui.painter().rect_stroke(rect, 14., egui::Stroke::new(1.5, drag_edge), egui::StrokeKind::Inside);
                let layer = egui::LayerId::new(egui::Order::Tooltip, metric_chip_id(metric));
                let painter = ctx.layer_painter(layer);
                paint_metric_chip(ui, &painter, &response, ghost, metric, on);
                painter.rect_stroke(ghost, 14., egui::Stroke::new(1.5, drag_edge), egui::StrokeKind::Inside);
            } else {
                let painter = if enabled { ui.painter() } else { &unavailable };
                paint_metric_chip(ui, painter, &response, rect, metric, on);
                crate::extras::settings_focus_ring(ui,&response);
            }
        }
        let hint = if self.settings.performance_visible_metrics() == 0 {
            crate::tr!("打开指标开关后显示在灵动胶囊。", "Turn on the metrics to show in the capsule.")
        } else {
            crate::tr!("拖动调整顺序，预览显示已开启的指标。", "Drag to reorder. The preview shows the enabled metrics.")
        };
        let footer = egui::Layout::right_to_left(egui::Align::Center);
        let footer_size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(footer_size, footer, |ui| {
            let reset = egui::Button::new(crate::tr!("恢复默认顺序", "Restore default order")).small();
            let response = ui.add_enabled(order.as_slice() != Metric::ALL.as_slice(), reset);
            crate::extras::settings_focus_ring(ui, &response);
            if response.clicked() {
                self.settings.performance_metric_order.clear();
                order = smallvec::SmallVec::from_slice(&Metric::ALL);
                ctx.request_repaint_of(egui::ViewportId::ROOT);
                ui.ctx().request_repaint();
            }
            let remaining = ui.available_width();
            ui.allocate_ui_with_layout(egui::vec2(remaining, 0.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                crate::extras::settings_hint(ui, hint);
            });
        });
        order
    }

    pub(crate) fn performance_settings(&mut self, ui: &mut egui::Ui) {
        use crate::extras::{setting_row, settings_card, settings_label, settings_segmented};
        use crate::settings_theme::{accent, Brush};
        let ctx = ui.ctx().clone();
        settings_card(ui, |ui| {
            if setting_row(ui, crate::tr!("温度监测", "Temperature monitoring"), crate::tr!("CPU 读取运行中的 Core Temp，取最高核心温度。显卡温度通过 Windows 显卡接口读取，取决于驱动支持。", "CPU temperature comes from the hottest core reported by Core Temp. GPU temperature uses the Windows graphics interface and depends on driver support."), &mut self.settings.performance_temperature) {
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        });
        settings_label(ui, crate::tr!("常驻显示", "Persistent display"));
        settings_card(ui, |ui| {
            self.resident_link(ui,self.settings.show_performance);
            ui.separator();
            ui.add_enabled_ui(self.settings.show_performance, |ui| {
                ui.spacing_mut().item_spacing.y = 6.;
                let highlight = accent(&ctx);
                let label_colors = [Brush::Text.get(&ctx), Brush::SecondaryText.get(&ctx)];
                for style in BarStyle::ALL {
                    let selected = self.settings.performance_bar == style;
                    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 46.), egui::Sense::click());
                    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let surface = if response.hovered() { Brush::HoveredControl } else { Brush::Control };
                    let fill = surface.get(&ctx);
                    ui.painter().rect_filled(rect, 4., if selected { mix(fill, highlight, 0.12) } else { fill });
                    response.widget_info(|| egui::WidgetInfo::selected(
                        egui::WidgetType::RadioButton, ui.is_enabled(), selected, style.label(),
                    ));
                    if selected {
                        ui.painter().rect_stroke(rect, 4., egui::Stroke::new(1., highlight), egui::StrokeKind::Inside);
                    }
                    crate::extras::settings_focus_ring(ui, &response);
                    for (caption, baseline, font, tint) in [
                        (style.label(), 15.0, 13.0, label_colors[0]),
                        (style.summary(), 32.0, 11.0, label_colors[1]),
                    ] {
                        ui.painter().text(rect.min + egui::vec2(12.0, baseline), egui::Align2::LEFT_CENTER,
                            caption, egui::FontId::proportional(font), tint);
                    }
                    let preview = egui::Rect::from_min_max(egui::pos2(rect.left() + 128., rect.top() + 6.), egui::pos2(rect.right() - 10., rect.bottom() - 6.));
                    if response.clicked() && !selected {
                        self.settings.performance_bar = style;
                    }
                    let order = (style == BarStyle::Custom && self.settings.performance_bar == BarStyle::Custom)
                        .then(|| self.performance_metric_settings(ui));
                    if preview.width() > 40. && ui.is_rect_visible(preview) {
                        self.performance_style_preview(ui, style, preview, order.as_deref().unwrap_or(&self.settings.performance_metric_order));
                    }
                }
                let explanation = match self.settings.performance_bar {
                    BarStyle::Custom => "",
                    BarStyle::Gauges => crate::tr!("依次显示 CPU、显卡和内存占用率。", "Shows CPU, GPU, and memory usage."),
                    BarStyle::Cores => crate::tr!("显示处理器占用率，每个逻辑处理器一根柱，按负载升高；核心较多时相邻的合成一根。", "Shows CPU load by logical processor. Systems with many cores group nearby processors into a bar."),
                    BarStyle::Pulse => crate::tr!("显示 CPU 占用率和最近 16 秒的负载曲线。", "Shows CPU usage and the last 16 seconds of load."),
                    BarStyle::Dashboard => crate::tr!("横向并排显示负载曲线、三项占用率、网速和磁盘读写；侧边停靠时同样的内容竖着排。", "Shows load history, usage, network speed, and disk I/O. The side dock stacks the metrics vertically."),
                    BarStyle::Network => crate::tr!("分别显示物理网卡的下载与上传速度。", "Shows download and upload speeds for the physical network adapter."),
                };
                if !explanation.is_empty() {
                    crate::extras::settings_hint(ui, explanation);
                }
            });
        });
        settings_label(ui, crate::tr!("展开页", "Expanded page"));
        settings_card(ui, |ui| {
            let ideal: f32 = if crate::locale::is_english() { 56. } else { 44. };
            let item_width = ideal.min((ui.available_width() / View::ALL.len() as f32).max(24.0));
            settings_segmented(ui, &mut self.settings.performance_view, &View::ALL.map(|v| (v, v.label())), item_width);
            crate::extras::settings_hint(ui, crate::tr!("展开时先显示的页面。总览里点卡片进入详情，标题旁的返回键回到总览；移开鼠标收起后再展开，仍停在刚才的页面，点常驻指标或切到其它页面后从这里开始。硬件未提供的读数显示为 —。", "Choose the page to open first. Click a card for details and the back button to return to Overview. Reopening after moving the pointer away keeps the last view. Missing hardware readings appear as —."));
            crate::extras::settings_hint(ui, crate::tr!("程序排行和分区容量只在展开页打开时统计，收起后停止。", "App rankings and volume capacities update while the expanded page is open."));
        });
    }
}

fn metric_chip_id(metric: Metric) -> egui::Id {
    egui::Id::new(("performance-metric", metric.bit()))
}

fn paint_metric_chip(ui: &egui::Ui, painter: &egui::Painter, response: &egui::Response, rect: egui::Rect, metric: Metric, on: bool) {
    use crate::settings_theme::Brush;
    if response.hovered() || response.dragged() {
        painter.rect_filled(rect, 4., Brush::HoveredControl.get(ui.ctx()));
    }
    let center = rect.right_center() - egui::vec2(crate::extras::SETTINGS_SWITCH_W / 2. + 4., 0.);
    let label_clip = egui::Rect::from_min_max(rect.min, egui::pos2(center.x - crate::extras::SETTINGS_SWITCH_W / 2. - 4., rect.max.y));
    painter.circle_filled(rect.left_center() + egui::vec2(7.,0.), 3., metric_color(metric));
    painter.with_clip_rect(painter.clip_rect().intersect(label_clip)).text(
        rect.left_center() + egui::vec2(15.,0.), egui::Align2::LEFT_CENTER, metric.label(),
        egui::FontId::proportional(12.), Brush::Text.get(ui.ctx()));
    crate::extras::paint_setting_switch(ui, painter, response, on, center);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw_program_icons(ctx: &egui::Context, names: &[usize]) -> egui::FullOutput {
        let image = std::sync::Arc::new(egui::ColorImage::new([1, 1], Color32::WHITE));
        ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let card = Card::new(ui, Pos2::ZERO, ui.max_rect());
                for name in names {
                    let process = Process {
                        name: format!("App-{name}"),
                        icon: Some(image.clone()),
                        ..Default::default()
                    };
                    program_icon(&card, 0., 0., 13., &process, INK);
                }
            });
        })
    }

    fn program_icon_textures(ctx: &egui::Context) -> std::collections::HashMap<String, egui::TextureId> {
        ctx.tex_manager()
            .read()
            .allocated()
            .filter_map(|(&id, meta)| meta.name.strip_prefix("performance-icon-").map(|name| (name.to_owned(), id)))
            .collect()
    }

    #[test]
    fn performance_program_icons_evict_least_recently_used_textures() {
        let ctx = egui::Context::default();
        for index in 0..64 {
            draw_program_icons(&ctx, &[index]);
        }
        let original = program_icon_textures(&ctx);
        assert_eq!(original.len(), 64);
        let output = draw_program_icons(&ctx, &[0, 64]);
        let current = program_icon_textures(&ctx);
        assert_eq!(current.len(), 64);
        assert_eq!(current["app-0"], original["app-0"]);
        assert!(!current.contains_key("app-1"));
        assert!(output.textures_delta.free.contains(&original["app-1"]));
        assert!(current.contains_key("app-64"));
    }

    #[test]
    fn performance_program_icons_hold_evicted_drawn_textures_until_next_pass() {
        let ctx = egui::Context::default();
        let names: Vec<_> = (0..65).collect();
        let first = draw_program_icons(&ctx, &names);
        let used = program_icon_textures(&ctx);
        assert_eq!(used.len(), names.len());
        assert!(!first.textures_delta.free.contains(&used["app-0"]));
        let second = draw_program_icons(&ctx, &[]);
        assert!(second.textures_delta.free.contains(&used["app-0"]));
        assert_eq!(program_icon_textures(&ctx).len(), 64);
    }

    /// 可用 = 缓存 + 空闲，悬停、图例和左栏三处用的是同一组数，任何读数下都对得上。
    #[test]
    fn memory_cache_and_free_always_add_up_to_available() {
        let gb = 1u64 << 30;
        for (free, cache) in [(Some(gb), Some(9 * gb)), (Some(20 * gb), None), (None, Some(9 * gb)), (None, Some(gb)), (Some(0), None)] {
            let r = Reading { memory: Some((12 * gb, 16 * gb)), memory_free: free, memory_cache: cache, memory_kernel: Some(gb), ..Default::default() };
            let (parts, free) = memory_parts(&r);
            assert_eq!(parts[2].1 + free, 4 * gb, "缓存 {} + 空闲 {free} 应等于可用", parts[2].1);
            assert_eq!(parts[0].1 + parts[1].1, 12 * gb);
        }
    }
}

#[test]
fn panel_grid_performance_rows_span_the_home_grid() {
    use crate::paint::island_frame::{PANEL_INSET, PANEL_END};
    for scale in [1_f32, 1.25, 1.5, 2.] {
        for row in [vec![top_card(0), top_card(1), top_card(2)], vec![io_card(0), io_card(1)]] {
            let mut next = PANEL_INSET as f32;
            for [x, _, w, _] in row {
                assert_eq!((x * scale).round(), (next * scale).round());
                next = x + w + CARD_GAP;
            }
            assert_eq!(((next - CARD_GAP) * scale).round(), (PANEL_END as f32 * scale).round());
        }
    }
}
