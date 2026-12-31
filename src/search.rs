//! The dock and the optional global shortcut open the same local launcher.
use crate::{
    app::{App, Cmd},
    extras::settings_navigation,
    island_home::Shortcut,
};
use eframe::egui::{self, vec2, Color32, Key, Ui};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};
mod engine;
mod panel;
mod start;
#[cfg(test)]
mod tests;
use panel::{Action, Page};
#[derive(Clone, PartialEq, Debug)]
enum Item {
    Guide,
    Clipboard,
    Files,
    SystemStart,
    SystemSearch,
    App(Shortcut),
    Controls,
    Settings(usize),
    File(PathBuf),
}
impl Item {
    fn title(&self) -> &str {
        match self {
            Self::Guide => crate::tr!("全局搜使用指南", "Search guide"),
            Self::Clipboard => crate::tr!("剪贴板历史", "Clipboard history"),
            Self::Files => crate::tr!("文件快速搜索", "Quick file search"),
            Self::SystemStart => crate::tr!("系统开始菜单", "Windows Start"),
            Self::SystemSearch => crate::tr!("系统搜索", "Windows Search"),
            Self::Controls => crate::tr!("系统控制", "Controls"),
            Self::App(a) => &a.label,
            Self::Settings(t) => settings_navigation::result_title(*t),
            Self::File(p) => p.file_name().and_then(|s| s.to_str()).unwrap_or("…"),
        }
    }
    fn kind(&self) -> &str {
        match self {
            Self::Guide => crate::tr!("快速上手", "Get started"),
            Self::Clipboard => crate::tr!("剪贴板管理", "Clipboard"),
            Self::Files => crate::tr!("文件搜索", "File search"),
            Self::SystemStart | Self::SystemSearch | Self::Controls => {
                crate::tr!("系统指令", "Command")
            }
            Self::App(_) => crate::tr!("本地应用", "Local app"),
            Self::Settings(_) => crate::tr!("设置", "Settings"),
            Self::File(_) => crate::tr!("文件", "File"),
        }
    }
}
struct Worker {
    tx: mpsc::Sender<String>,
    rx: mpsc::Receiver<(String, std::io::Result<Vec<PathBuf>>)>,
}
impl Worker {
    fn start(ctx: egui::Context) -> Self {
        let (tx, inbox) = mpsc::channel::<String>();
        let (out, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut index = engine::Index::default();
            while let Ok(mut q) = inbox.recv() {
                for v in inbox.try_iter() {
                    q = v
                }
                if q.is_empty() {
                    continue;
                }
                let files = index.lookup(&q);
                if out.send((q, files)).is_err() {
                    break;
                }
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        });
        Self { tx, rx }
    }
}
#[derive(Default)]
pub(crate) struct Search {
    pub conflict: bool,
    start: bool,
    pointer: Option<(i32, i32)>,
    place_passes: u8,
    anchor: Option<(crate::display_layout::Bounds, f32, bool)>,
    page: Page,
    keep_open: bool,
    focus_input: bool,
    actions: Vec<Action>,
    action_index: usize,
    menu: start::Menu,
    scroll_home: bool,
    was_focused: bool,
    open: bool,
    first: bool,
    reveal: Option<PathBuf>,
    query: String,
    selection: usize,
    recent: Vec<Item>,
    apps: Vec<Shortcut>,
    files: Vec<PathBuf>,
    icons: crate::taskbar::art::Icons,
    start_menu: Option<mpsc::Receiver<start::Catalog>>,
    worker: Option<Worker>,
    changed: Option<Instant>,
    pending: bool,
    failed: bool,
}
impl Search {
    pub fn dock_at(&mut self, work: crate::display_layout::Bounds, scale: f32, bottom: bool) {
        self.anchor = Some((work, scale, bottom));
    }
    pub fn start_panel(&mut self) {
        self.request();
        self.start = true;
    }
    pub fn request_at(&mut self, point: Option<(i32, i32)>) {
        self.request();
        self.pointer = point.or_else(crate::system::task_windows::cursor);
        self.place_passes = 3;
    }
    pub fn request(&mut self) {
        self.pointer = None;
        self.place_passes = 0;
        self.start = false;
        self.anchor = None;
        self.was_focused = false;
        self.open = true;
        self.keep_open = false;
        self.first = true;
        self.reset();
    }
    fn reset(&mut self) {
        self.page = Page::Home;
        self.actions.clear();
        self.focus_input = true;
        self.scroll_home = true;
        self.query.clear();
        self.files.clear();
        self.failed = false;
        self.selection = 0;
        self.pending = false;
        self.changed = None;
        if let Some(w) = &self.worker {
            let _ = w.tx.send(String::new());
        }
    }
    fn remember(&mut self, item: Item) {
        self.recent.retain(|it| it != &item);
        self.recent.insert(0, item);
        self.recent.truncate(10);
    }
    fn entries(&self, pins: &[Shortcut]) -> Vec<Item> {
        let q = self.query.trim().to_lowercase();
        if self.page == Page::Files {
            return self.files.iter().cloned().map(Item::File).collect();
        }
        if q.is_empty() {
            return self.recent.clone();
        }
        let mut items = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for a in pins.iter().chain(&self.apps) {
            let name = a.label.to_lowercase();
            if q.split_whitespace().all(|t| name.contains(t)) && seen.insert(&a.target) {
                items.push(Item::App(a.clone()));
            }
        }
        items.sort_by_key(|it| !it.title().to_lowercase().starts_with(&q));
        items.truncate(12);
        for (item, keywords) in [
            (Item::Clipboard, "clipboard 剪贴板历史"),
            (Item::Files, "files 文件快速搜索"),
            (Item::Controls, "controls 系统控制"),
            (Item::SystemStart, "windows start 系统开始菜单"),
            (Item::SystemSearch, "windows search 系统搜索"),
            (Item::Guide, "help 全局搜使用指南"),
        ] {
            if keywords.contains(&q) {
                items.push(item);
            }
        }
        items.extend(
            settings_navigation::matches(&q, |_| true)
                .into_iter()
                .map(Item::Settings),
        );
        items.extend(self.files.iter().cloned().map(Item::File));
        items
    }
    fn poll(&mut self, ctx: &egui::Context, index: bool) {
        if let Some(rx) = &self.start_menu {
            if let Ok(apps) = rx.try_recv() {
                self.menu.invalidate();
                self.apps = apps.apps;
                self.menu.added = apps.added;
                self.start_menu = None;
            }
        }
        if self.start_menu.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        if !index {
            return;
        }
        if self
            .changed
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(185))
        {
            self.changed = None;
            let worker = self
                .worker
                .get_or_insert_with(|| Worker::start(ctx.clone()));
            self.pending = worker.tx.send(self.query.clone()).is_ok();
            self.failed = !self.pending;
        }
        if let Some(w) = &self.worker {
            for (q, r) in w.rx.try_iter() {
                if q == self.query {
                    self.pending = false;
                    self.failed = r.is_err();
                    self.files = r.unwrap_or_default();
                }
            }
        }
        if self.pending || self.changed.is_some() {
            ctx.request_repaint_after(Duration::from_millis(70));
        }
    }
}

// The cursor and Windows work areas are both physical desktop pixels.
// Resolve by the whole screen first (the cursor may be over a taskbar).
fn at_pointer(
    displays: &[crate::display_layout::Display],
    p: (i32, i32),
    zoom: f32,
) -> Option<([i32; 4], f32)> {
    let d = displays
        .iter()
        .filter(|d| {
            d.work.right > d.work.left
                && d.work.bottom > d.work.top
                && d.bounds.right > d.bounds.left
                && d.bounds.bottom > d.bounds.top
        })
        .min_by_key(|d| {
            let b = d.bounds;
            let dx = i64::from(p.0) - i64::from(p.0.clamp(b.left, b.right - 1));
            let dy = i64::from(p.1) - i64::from(p.1.clamp(b.top, b.bottom - 1));
            dx * dx + dy * dy
        })?;
    let s = d.scale(zoom).max(0.5);
    let b = d.work;
    let axis = |v: i32, lo: i32, hi: i32, extent: f32, anchor: f32| {
        let gap = ((10. * s).round() as i32).min((hi - lo) / 12);
        let span = ((extent * s).round() as i32).min(hi - lo - 2 * gap).max(1);
        (
            (v - (anchor * s).round() as i32).clamp(lo + gap, hi - gap - span),
            span,
        )
    };
    // Put the middle of the search field at the hotkey position.
    let (x, w) = axis(p.0, b.left, b.right, 800., 400.);
    let (y, h) = axis(p.1, b.top, b.bottom, 600., 34.);
    Some(([x, y, w, h], s))
}

impl App {
    pub fn search_viewport(&mut self, ctx: &egui::Context, locked: bool) -> Option<Cmd> {
        let state = &mut self.dabai.search;
        let index = self.settings.dabai.atmosphere.index_files;
        if !index {
            state.worker = None;
            state.files.clear();
            state.pending = false;
            state.changed = None;
            state.failed = false;
            state.recent.retain(|it| !matches!(it, Item::File(_)));
        }
        if locked && state.open {
            state.open = false;
            state.reset();
        }
        if !state.open {
            return None;
        }
        if state.first {
            state.menu.load();
            let (tx, rx) = mpsc::channel();
            state.start_menu = Some(rx);
            let root = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(start::Catalog::scan());
                root.request_repaint();
            });
        }
        let mut pins = self.settings.dabai.home_apps.clone();
        if let Some(extra) = &self.settings.dabai.taskbar.pins {
            pins.extend(extra.iter().cloned());
        }
        let dark = self
            .settings
            .settings_theme
            .dark(crate::settings_theme::system_dark(ctx));
        let id = egui::ViewportId::from_hash_of(("jino-local-search", state.start));
        let mut size = if state.start {
            vec2(820., 866.)
        } else {
            vec2(800., 600.)
        };
        let mut builder = egui::ViewportBuilder::default()
            .with_title(if state.start {
                "Jino · 开始"
            } else {
                "Jino · 搜索"
            })
            .with_icon(crate::theme::app_icon())
            .with_taskbar(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_active(true)
            .with_always_on_top();
        let pointer = state
            .pointer
            .and_then(|p| at_pointer(&self.displays, p, ctx.zoom_factor()));
        if let Some(([x, y, w, h], s)) = pointer {
            size = vec2(w as f32, h as f32) / s;
            builder = builder.with_position(egui::pos2(x as f32 / s, y as f32 / s));
        } else if let Some((b, s, bottom)) = state.anchor {
            let available = vec2((b.right - b.left) as f32, (b.bottom - b.top) as f32) / s;
            let clearance = if state.start {
                94_f32.min(available.y * 0.17)
            } else {
                14.
            };
            size = size.min((available - vec2(28., clearance + 14.)).max(vec2(1., 1.)));
            let mut pos = (available - size) * 0.5;
            if state.start {
                pos.y = if bottom {
                    available.y - size.y - clearance
                } else {
                    clearance
                };
            }
            builder = builder.with_position(egui::pos2(
                b.left as f32 / s + pos.x,
                b.top as f32 / s + pos.y,
            ));
        }
        let builder = builder.with_inner_size(size);
        let mut selection = None;
        ctx.show_viewport_immediate(id, builder, |ctx, _| {
            if ctx.input(|i| i.viewport().close_requested())
                || (ctx.input(|i| i.key_pressed(Key::Escape)) && !state.back())
            {
                state.open = false;
                return;
            }
            // Winit can create a new viewport at the previous display DPI.
            // Reconcile on the first frames only, never chase a moving pointer.
            if state.place_passes > 0 {
                if let Some((rect, _)) = pointer {
                    crate::system::task_windows::place_search(rect);
                    state.place_passes -= 1;
                    if state.place_passes > 0 {
                        ctx.request_repaint_of(egui::ViewportId::ROOT);
                    }
                }
            }
            let focused = ctx.input(|i| i.viewport().focused);
            if focused == Some(false) && state.was_focused && !state.keep_open {
                state.open = false;
                return;
            }
            state.was_focused |= focused == Some(true);
            if state.first {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            selection = state.draw_panel(ctx, &pins, index, dark);
        });
        if !state.open {
            state.reset();
        }
        if let Some(path) = state.reveal.take() {
            return Some(Cmd::Reveal(path));
        }
        let choice = selection?;
        if matches!(choice, Item::App(_) | Item::File(_) | Item::Settings(_)) {
            state.remember(choice.clone());
        }
        state.open = state.keep_open;

        state.reset();
        ctx.request_repaint();
        match choice {
            Item::Guide | Item::Files => None, // Handled within the panel.
            Item::Clipboard => {
                if self.settings.clipboard_history {
                    self.show_clipboard();
                } else {
                    self.settings_tab = crate::extras::SETTINGS_TAB_CLIPBOARD;
                    self.open_settings();
                }
                None
            }
            Item::SystemStart | Item::SystemSearch => {
                use crate::system::task_windows::{shortcut, ShellKey};
                shortcut(if choice == Item::SystemStart {
                    ShellKey::Start
                } else {
                    ShellKey::Search
                });
                None
            }
            Item::Controls => {
                self.open_dock_controls();
                None
            }
            Item::App(a) => Some(Cmd::Open(a.target)),
            Item::File(p) => Some(Cmd::Open(p)),
            Item::Settings(tab) => {
                self.settings_tab = tab;
                self.open_settings();
                None
            }
        }
    }
}
#[test]
fn search_recent_and_routing() {
    let mut s = Search::default();
    for i in 0..15 {
        s.remember(Item::File(PathBuf::from(format!("item{i}"))));
    }
    s.remember(Item::File(PathBuf::from("item9")));
    assert_eq!(s.entries(&[]).len(), 10);
    assert_eq!(s.entries(&[])[0].title(), "item9");
    s.query = "天气".into();
    assert!(s.entries(&[]).contains(&Item::Settings(12)));
    s.query = "test".into();
    let pin = Shortcut {
        label: "TEST".into(),
        target: "test.exe".into(),
    };
    assert_eq!(
        s.entries(&[pin.clone(), pin]),
        vec![Item::App(Shortcut {
            label: "TEST".into(),
            target: "test.exe".into()
        })]
    );
}

#[cfg(all(test, windows, feature = "sdk-material"))]
#[test]
fn search_results_render_in_one_view() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    egui_extras::install_image_loaders(&ctx);
    let mut state = Search::default();
    state.query = "天气".into();
    state.files = vec![
        PathBuf::from("天气观察日记.txt"),
        PathBuf::from("天气周报.xlsx"),
    ];
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(538., 446.));
    let mut raster = crate::preview_raster::Raster::new(538, 446);
    for i in 0..4 {
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::new()
                            .fill(Color32::from_rgb(16, 19, 24))
                            .inner_margin(16),
                    )
                    .show(ctx, |ui| {
                        ui.style_mut().spacing.interact_size.y = 30.;
                        ui.style_mut().visuals.widgets.inactive.corner_radius =
                            egui::CornerRadius::same(10);
                        assert!(state.content(ui, &[], true).is_none());
                    });
            },
        );
        raster.update_textures(&out.textures_delta);
        if i == 3 {
            assert!(out.shapes.iter().any(
                |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()=="天气周报.xlsx")
            ));
            if let Some(dir) = std::env::var_os("CAPSULE_DESK_SHOTS") {
                raster.buf.fill([0.20, 0.24, 0.32, 1.]);
                raster.draw(
                    &ctx.tessellate(out.shapes, out.pixels_per_point),
                    out.pixels_per_point,
                );
                let mut rgba = Vec::new();
                raster.to_rgba8(&mut rgba);
                image::save_buffer(
                    std::path::Path::new(&dir).join("local-search.png"),
                    &rgba,
                    raster.w as u32,
                    raster.h as u32,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
        }
        raster.free_textures(&out.textures_delta);
    }
}

#[test]
fn start_grid_is_bounded_at_every_scale() {
    let pins: Vec<_> = (0..48)
        .map(|i| Shortcut {
            label: format!("示例应用 {i}"),
            target: format!("example-{i}.exe").into(),
        })
        .collect();
    for (width, height) in [(534., 446.), (824., 590.)] {
        for dpi in [1., 1.25, 1.5, 2.] {
            let ctx = egui::Context::default();
            crate::theme::load_fonts(&ctx);
            egui_extras::install_image_loaders(&ctx);

            let mut search = Search::default();
            search.start_panel();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(width, height));
            for i in 0..3 {
                if i == 2 {
                    search.visit(Page::Group(5));
                }
                let mut raw = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                raw.viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(dpi);
                let output = ctx.run(raw, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new().inner_margin(16))
                        .show(ctx, |ui| {
                            ui.spacing_mut().interact_size.y = 30.;
                            assert!(search.content(ui, &pins, false).is_none());
                        });
                });
                let labels: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text().starts_with("示例应用") => {
                            Some(t)
                        }
                        _ => None,
                    })
                    .collect();
                assert!(!labels.is_empty() && labels.len() <= 48);
                for t in labels {
                    let bounds = t.galley.mesh_bounds.translate(t.pos.to_vec2());
                    assert!(
                        screen.contains_rect(bounds),
                        "{screen:?} {dpi} frame {i} {:?} {bounds:?}",
                        t.galley.text()
                    );
                }
            }
        }
    }
}

#[test]
fn pointer_search_keeps_the_input_on_the_requested_monitor() {
    use crate::display_layout::{Bounds, Display};
    let screen = |left, top, width, height, dpi| {
        let b = Bounds {
            left,
            top,
            right: left + width,
            bottom: top + height,
        };
        Display {
            id: String::new(),
            label: String::new(),
            bounds: b,
            work: Bounds {
                top: top + 32,
                bottom: b.bottom - 56,
                ..b
            },
            auto_bottom: 0,
            primary: left == 0 && top == 0,
            dpi,
        }
    };
    let screens = [
        screen(0, 0, 1920, 1080, 96),
        screen(-2560, -240, 2560, 1440, 144),
        screen(0, -1080, 1920, 1080, 120),
        screen(1920, 0, 1024, 768, 192),
    ];
    for d in &screens {
        let b = d.bounds;
        let work = d.work;
        for zoom in [1., 1.25, 1.5, 2.] {
            for x in [b.left, b.right - 1, (b.left + b.right) / 2] {
                for y in [b.top, b.bottom - 1, b.top + 180] {
                    let ([px, py, w, h], s) = at_pointer(&screens, (x, y), zoom).unwrap();
                    assert_eq!(s, d.scale(zoom));
                    assert!(
                        px >= work.left
                            && py >= work.top
                            && px + w <= work.right
                            && py + h <= work.bottom
                    );
                    if w as f32 == 800. * s && x == (b.left + b.right) / 2 {
                        assert!((px + w / 2 - x).abs() <= 1);
                    }
                }
            }
        }
    }
    assert_eq!(
        at_pointer(&screens, (860, 270), 1.).unwrap().0,
        [460, 236, 800, 600]
    );
    assert!(at_pointer(&[], (860, 270), 1.).is_none());
}
