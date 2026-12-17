//! The tray is a sibling viewport, independent of Explorer's flyout.
use super::*;
use crate::display_layout::Bounds;
use windows::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON},
        WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE},
    },
};

#[derive(Default)]
pub(super) struct Surface {
    #[cfg(feature = "sdk-material")]
    lens: Option<Box<crate::material::Runtime>>,
    #[cfg(feature = "sdk-material")]
    lens_retry: Option<Instant>,
    layer: Option<crate::composition::Backdrop>,
    retry: Option<Instant>,
    exclude: Option<bool>,
}
impl Surface {
    pub(super) fn sync(
        &mut self,
        ui: &Ui,
        rect: Rect,
        gpu: Gpu<'_>,
        handle: isize,
        bounds: [i32; 4],
        radius: f32,
        mut look: Look,
        exclude: bool,
    ) -> Look {
        if look.classic
            || look.festival
            || crate::settings_theme::windows_colors(ui.ctx())
                .contrast
                .is_some()
        {
            *self = Self::default();
            return look;
        }
        #[cfg(feature = "sdk-material")]
        if let Some(gpu) = gpu.filter(|_| look.liquid) {
            if self.lens.is_none() && self.lens_retry.is_none_or(|until| Instant::now() >= until) {
                let spec = crate::material::Builtin::liquid();
                self.lens = crate::material::Runtime::load(gpu, spec.source, spec.options)
                    .ok()
                    .map(Box::new);
                self.lens_retry = Some(Instant::now() + Duration::from_secs(30));
            }
            if let Some(lens) = &mut self.lens {
                let ctx = ui.ctx();
                let layer = crate::material::Layer::reserve(
                    ui.painter(),
                    ui.max_rect(),
                    rect,
                    None,
                    &[],
                    radius / ctx.pixels_per_point(),
                    0.,
                    None,
                    crate::model::Dock::Bottom,
                    None,
                    egui::Shape::Noop,
                );
                let omitted = [self.layer.as_ref().map(|l| l.hwnd()), None, None, None];
                let time = ctx.input(|i| i.time);
                match lens.finish_surface(
                    ctx,
                    HWND(handle as _),
                    &omitted,
                    layer,
                    ui.rect_contains_pointer(rect),
                    time,
                    native::cursor(),
                ) {
                    Ok(delay) => {
                        if let Some(delay) = delay {
                            ctx.request_repaint_after(delay);
                        }
                        let state = lens.appearance();
                        if state.ready {
                            self.layer = None;
                            self.exclude = None;
                            look.dark = !state.light;
                            return look;
                        }
                    }
                    Err(_) => {
                        self.lens = None;
                        self.lens_retry = Some(Instant::now() + Duration::from_secs(30));
                    }
                }
            }
        } else {
            self.lens = None;
            self.lens_retry = None;
        }
        // Older GPUs and disabled Windows effects use the same frosted/solid fallback.
        look.liquid = false;
        self.frost(handle, bounds, radius, exclude);
        look
    }
    fn frost(&mut self, handle: isize, [l, t, r, b]: [i32; 4], radius: f32, exclude: bool) {
        if !crate::native::allow_auxiliary_glass() || r <= l || b <= t {
            self.layer = None;
            self.exclude = None;
            return;
        }
        if self.retry.is_some_and(|d| Instant::now() < d) {
            return;
        }
        let shape = crate::app::BlurPiece {
            x: l as f32,
            y: t as f32,
            w: (r - l) as f32,
            h: (b - t) as f32,
            radius,
        };
        if self.layer.is_none() {
            self.layer = crate::composition::Backdrop::new().ok();
        }
        if let Some(layer) = &mut self.layer {
            if self.exclude != Some(exclude) {
                unsafe {
                    let _ = SetWindowDisplayAffinity(
                        layer.hwnd(),
                        if exclude {
                            WDA_EXCLUDEFROMCAPTURE
                        } else {
                            WDA_NONE
                        },
                    );
                }
                self.exclude = Some(exclude);
            }
            if layer.show(HWND(handle as _), &[shape], None).is_ok() {
                return;
            }
        }
        self.layer = None;
        self.exclude = None;
        self.retry = Some(Instant::now() + Duration::from_secs(30));
    }
}

#[derive(Clone)]
pub(super) enum Entry {
    Button(String, Option<PathBuf>),
    Window(Window),
}
impl Entry {
    fn label(&self) -> String {
        match self {
            Self::Button(n, _) => n
                .lines()
                .next()
                .unwrap_or_default()
                .trim()
                .chars()
                .take(40)
                .collect(),
            Self::Window(w) => w
                .path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        }
    }
    fn icon(&self) -> Option<&Path> {
        match self {
            Self::Button(_, p) => p.as_deref(),
            Self::Window(w) => Some(&w.path),
        }
    }
}
// The shell doesn't always expose dormant icons before its first overflow.
// Only use live, checked app windows as secondary targets; never launch a cached path.
pub(super) fn entries() -> Vec<Entry> {
    let mut windows = native::scan();
    windows.sort_by(|a, b| a.path.cmp(&b.path));
    windows.dedup_by(|a, b| a.path == b.path);
    let buttons = crate::wechat::dock_buttons();
    let mut list = Vec::new();
    for name in &buttons {
        if buttons.iter().filter(|s| s == &name).count() != 1 {
            continue;
        }
        let key = name.lines().next().unwrap_or_default().to_lowercase();
        let icon = windows
            .iter()
            .find(|w| {
                let stem = w
                    .path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase();
                (stem.len() >= 3 && key.starts_with(&stem))
                    || matches!(stem.as_str(), "wechat" | "weixin") && key.starts_with("微信")
                    || stem == "dingtalk" && key.starts_with("钉钉")
            })
            .map(|w| w.path.clone());
        list.push(Entry::Button(name.clone(), icon));
    }
    if list.is_empty() {
        list.extend(windows.into_iter().map(Entry::Window))
    }
    list
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) open: bool,
    rows: Option<Vec<Entry>>,
    away: Option<Instant>,
    page: usize,
    surface: Surface,
    placement: Option<(i32, i32, i32, i32, bool)>,
    icons: crate::icons::Cache,
    handle: isize,
}
const PAGE: usize = 10;
fn position(anchor: i32, y: i32, h: i32, bottom: bool, scale: f32, work: Bounds) -> [i32; 4] {
    let gap = (7. * scale).round() as i32;
    let w = ((288. * scale).round() as i32).min((work.right - work.left - 2 * gap).max(1));
    let ph = ((193. * scale).round() as i32).min((work.bottom - work.top - h - 4 * gap).max(1));
    let px = (anchor - w / 2).clamp(work.left + gap, (work.right - gap - w).max(work.left + gap));
    let py = if bottom { y - gap - ph } else { y + h + gap };
    [px, py, w, ph]
}
impl Panel {
    pub(super) fn begin(&mut self) {
        *self = Self {
            open: true,
            ..Default::default()
        };
    }
    pub(super) fn close(&mut self) {
        if self.open {
            *self = Self::default();
        }
    }
    pub(super) fn loaded(&mut self, rows: Vec<Entry>) {
        if self.open {
            self.rows = Some(rows)
        }
    }
    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        anchor: i32,
        dy: i32,
        dh: i32,
        bottom: bool,
        scale: f32,
        work: Bounds,
        exclude: bool,
        look: Look,
        gpu: Gpu<'_>,
    ) -> Option<Entry> {
        let [x, y, w, h] = position(anchor, dy, dh, bottom, scale, work);
        let margin = (12. * scale) as i32;
        let inside = native::cursor().is_some_and(|(px, py)| {
            (x - margin..x + w + margin).contains(&px)
                && (y.min(dy) - margin..(y + h).max(dy + dh) + margin).contains(&py)
        });
        let esc = unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0 };
        if inside {
            self.away = None
        }
        if esc
            || (!inside
                && (unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 }
                    || self.away.get_or_insert_with(Instant::now).elapsed()
                        > Duration::from_millis(380)))
        {
            self.close();
            ctx.request_repaint();
            return None;
        }
        ctx.request_repaint_after(Duration::from_millis(48));
        let size = vec2(w as f32 / scale, h as f32 / scale);
        let builder = egui::ViewportBuilder::default()
            .with_title("Jino · Tray")
            .with_taskbar(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_active(false)
            .with_visible(false)
            .with_inner_size(size)
            .with_position([x as f32 / scale, y as f32 / scale]);
        let id = egui::ViewportId::from_hash_of("jino-tray-popup");
        let mut close = false;
        let mut chosen = None;
        ctx.show_viewport_immediate(id, builder, |child, _| {
            if child.viewport_id() != id {
                return;
            }
            let key = (x, y, w, h, exclude);
            if self.placement != Some(key) {
                let Some(hwnd) = native::place(
                    x,
                    y,
                    w,
                    h,
                    exclude,
                    true,
                    Some((40. * scale).round() as i32),
                ) else {
                    return;
                };
                self.placement = Some(key);
                self.handle = hwnd;
                child.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
            close = child.input(|i| i.viewport().close_requested());
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(child, |ui| {
                    let look = self.surface.sync(
                        ui,
                        ui.max_rect(),
                        gpu,
                        self.handle,
                        [0, 0, w, h],
                        20. * scale,
                        look,
                        exclude,
                    );
                    chosen = self.paint(ui, look, &mut close);
                });
        });
        if close || chosen.is_some() {
            self.close();
            ctx.request_repaint();
        }
        chosen
    }
    pub(super) fn paint(&mut self, ui: &mut Ui, look: Look, close: &mut bool) -> Option<Entry> {
        let b = ui.max_rect();
        let (ink, accent) = view::paint_surface(ui, b, look, 20.);
        let dim = crate::paint::alpha(ink, 0.72);
        let title = if matches!(
            self.rows.as_ref().and_then(|v| v.first()),
            Some(Entry::Window(_))
        ) {
            crate::tr!("运行中的应用", "Running apps")
        } else {
            crate::tr!("小岛托盘", "Island tray")
        };
        let at = |x: f32, y: f32| b.min + vec2(x * b.width() / 288., y * b.height() / 193.);
        let hit = |x: f32, y: f32, w: f32, h: f32, id: usize| {
            ui.interact(
                Rect::from_center_size(at(x, y), vec2(w * b.width() / 288., h * b.height() / 193.)),
                ui.id().with(("tray", id)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
        };
        view::ink_text(ui, at(144., 22.), title, 14., ink, W::Bold);
        view::ink_text(ui, at(262., 22.), "×", 18., dim, W::Regular);
        *close |= hit(262., 22., 32., 30., PAGE).clicked();
        let Some(rows) = &self.rows else {
            view::ink_text(
                ui,
                at(144., 100.),
                crate::tr!("正在获取图标…", "Loading icons…"),
                12.,
                dim,
                W::Regular,
            );
            return None;
        };
        if rows.is_empty() {
            view::ink_text(
                ui,
                at(144., 100.),
                crate::tr!("暂无可用图标", "No icons available"),
                13.,
                dim,
                W::Regular,
            );
            return None;
        }
        let pages = rows.len().div_ceil(PAGE);
        let scroll = ui.input(|i| i.raw_scroll_delta.y);
        let mut caption = None;
        if pages > 1 {
            for (i, x, label) in [(0, 24., "‹"), (1, 264., "›")] {
                view::ink_text(ui, at(x, 169.), label, 17., ink, W::Semibold);
                if hit(x, 169., 34., 30., PAGE + 1 + i).clicked()
                    || (i == 0 && scroll > 0.)
                    || (i == 1 && scroll < 0.)
                {
                    self.page = (self.page + if i == 0 { pages - 1 } else { 1 }) % pages;
                }
            }
            caption = Some(format!("{} / {}", self.page + 1, pages));
        }
        for (i, row) in rows.iter().skip(self.page * PAGE).take(PAGE).enumerate() {
            let x = 40. + (i % 5) as f32 * 52.;
            let y = 67. + (i / 5) as f32 * 53.;
            let resp = hit(x, y, 49., 49., i);
            let label = row.label();
            if resp.hovered() {
                caption = Some(label.clone());
            }
            let t = motion::lift(
                ui,
                resp.id.with("hover"),
                if resp.hovered() { 1. } else { 0. },
                crate::bar_layout::animations_enabled(),
            );
            let center = at(x, y) - vec2(0., 2. * t);
            ui.painter().circle_filled(
                center,
                21. + t,
                crate::paint::alpha(if resp.hovered() { accent } else { ink }, 0.085 + 0.12 * t),
            );
            if let Some(tex) = row
                .icon()
                .and_then(|path| self.icons.get(ui.ctx(), path))
                .and_then(|v| v.image)
            {
                ui.painter().image(
                    tex.id(),
                    Rect::from_center_size(center, Vec2::splat(25. + t * 3.)),
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                );
            } else {
                let mark = label.chars().take(2).collect::<String>();
                view::ink_text(ui, center, &mark, 13. + t, accent, W::Bold);
            }
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
            if resp.clicked() {
                return Some(row.clone());
            }
        }
        if let Some(mut label) = caption {
            if label.chars().count() > 15 {
                label = label.chars().take(14).collect::<String>() + "…";
            }
            view::ink_text(ui, at(144., 169.), &label, 12., dim, W::Semibold);
        } else {
            view::ink_text(ui,at(144.,169.), &crate::tr!("{} 个应用","{} apps"; rows.len()),11.,dim,W::Regular);
        }
        None
    }
}

#[test]
fn popup_bounds_respect_work_area_and_edge() {
    let d = Bounds {
        left: -1920,
        top: 0,
        right: 0,
        bottom: 1040,
    };
    for scale in [1., 1.25, 1.5, 2.] {
        for bottom in [true, false] {
            let dy = if bottom { 880 } else { 10 };
            let [x, y, w, h] = position(-83, dy, 128, bottom, scale, d);
            assert!(x >= d.left && x + w <= d.right && y >= d.top && y + h <= d.bottom);
            assert!(if bottom { y + h < dy } else { y > dy + 128 });
        }
    }
}

#[test]
fn paged_tray_selects_visible_item_and_respects_classic_tone() {
    use egui::Event;
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let b = Rect::from_min_size(pos2(0., 0.), vec2(288., 193.));
    for dark in [true, false] {
        let look = Look { dark, classic: true, liquid: false, festival: false };
        let mut panel = Panel::default();
        panel.begin();
        panel.loaded((0..=PAGE).map(|i| Entry::Button(format!("App {i}"), None)).collect());
        let mut click = |pos| {
            let mut selected = None;
            let mut close = false;
            for press in [None, Some(true), Some(false)] {
                let mut events = vec![Event::PointerMoved(pos)];
                if let Some(pressed) = press {
                    events.push(Event::PointerButton {
                        button: egui::PointerButton::Primary, pos, pressed, modifiers: Default::default()
                    });
                }
                let out = ctx.run(egui::RawInput {screen_rect: Some(b), events, ..Default::default()}, |ctx| {
                    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                        selected = panel.paint(ui, look, &mut close);
                    });
                });
                let expected = if dark { Color32::BLACK } else { Color32::from_rgb(246, 246, 248) };
                assert!(out.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Rect(r) if r.rect==b && r.fill==expected)));
            }
            (selected.map(|v|v.label()),close)
        };
        assert_eq!(click(pos2(40.,67.)), (Some("App 0".to_owned()),false));
        assert_eq!(click(pos2(264.,169.)), (None,false));
        assert_eq!(click(pos2(40.,67.)), (Some(format!("App {PAGE}")),false));
        assert_eq!(click(pos2(262.,22.)), (None,true));
    }
}
