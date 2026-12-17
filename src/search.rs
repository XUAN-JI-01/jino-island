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
#[derive(Clone, PartialEq, Debug)]
enum Item {
    App(Shortcut),
    Controls,
    Settings(usize),
    File(PathBuf),
}
impl Item {
    fn title(&self) -> &str {
        match self {
            Self::Controls=>crate::tr!("系统控制","Controls"),
            Self::App(a) => &a.label,
            Self::Settings(t) => settings_navigation::result_title(*t),
            Self::File(p) => p.file_name().and_then(|s| s.to_str()).unwrap_or("…"),
        }
    }
    fn kind(&self) -> &str {
        match self {
            Self::Controls=>crate::tr!("控制","Controls"),
            Self::App(_) => crate::tr!("应用", "App"),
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
    launcher:bool,
    start:bool,
    pointer:Option<(i32,i32)>,
    place_passes:u8,
    anchor:Option<(crate::display_layout::Bounds,f32,bool)>,
    grid_page:usize,
    was_focused:bool,
    open: bool,
    first: bool,
    reveal: Option<PathBuf>,
    query: String,
    selection: usize,
    recent: Vec<Item>,
    apps: Vec<Shortcut>,
    files: Vec<PathBuf>,
    icons: crate::taskbar::art::Icons,
    start_menu: Option<mpsc::Receiver<Vec<Shortcut>>>,
    worker: Option<Worker>,
    changed: Option<Instant>,
    pending: bool,
    failed: bool,
}
impl Search {
    pub fn dock_at(&mut self,work:crate::display_layout::Bounds,scale:f32,bottom:bool){self.anchor=Some((work,scale,bottom));}
    pub fn start_panel(&mut self){self.launchpad();self.start=true;}
    pub fn launchpad(&mut self) {
        self.request();
        self.launcher=true;
    }
    pub fn request_at(&mut self,point:Option<(i32,i32)>){
        self.request();
        self.pointer=point.or_else(crate::system::task_windows::cursor);
        self.place_passes=3;
    }
    pub fn request(&mut self) {
        self.pointer=None;
        self.place_passes=0;
        self.launcher=false;self.start=false;self.anchor=None;self.grid_page=0;self.was_focused=false;
        self.open = true;
        self.first = true;
        self.reset();
    }
    fn reset(&mut self) {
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
        if q.is_empty() && !self.launcher {
            return self.recent.clone();
        }
        let mut items = Vec::new();
        for a in pins.iter().chain(&self.apps) {
            let name = a.label.to_lowercase();
            if q.split_whitespace().all(|t| name.contains(t))
                && !items
                    .iter()
                    .any(|v| matches!(v,Item::App(s) if s.target==a.target))
            {
                items.push(Item::App(a.clone()));
            }
        }
        items.sort_by_key(|it| !it.title().to_lowercase().starts_with(&q));
        if self.launcher{return items;}
        items.truncate(12);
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
                self.apps = apps;
                self.start_menu = None;
            }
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
    fn app_grid(&mut self,ui:&mut Ui,pins:&[Shortcut],entered:bool)->Option<Item>{
        use egui::{pos2,Rect,Vec2};
        let items=self.entries(pins);
        let cols=(ui.available_width()/96.).floor().clamp(2.,if self.start{6.}else{8.}) as usize;
        let height=(ui.available_height()-78.).max(70.);
        let rows=(height/88.).floor().clamp(1.,4.) as usize;
        let pitch=(height/rows as f32).clamp(68.,100.);
        let page=cols*rows;
        let pages=items.len().div_ceil(page).max(1);
        let width=ui.available_width();
        let ink=ui.visuals().text_color();
        let back=crate::paint::alpha(ink,0.055);
        let wheel=ui.input(|i|i.raw_scroll_delta.y);
        if wheel.abs()>1.{self.grid_page=self.grid_page.saturating_add_signed(if wheel<0.{1}else{-1});self.selection=self.grid_page.min(pages-1)*page;}
        let mut choice=None;
        ui.horizontal(|ui|{
            ui.strong(if self.start{crate::tr!("开始","Start")}else{crate::tr!("启动台","Launchpad")});
            ui.weak(format!("{} / {}",self.grid_page.min(pages-1)+1,pages));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                if ui.button("›").clicked(){self.grid_page=(self.grid_page+1)%pages;self.selection=self.grid_page*page;}
                if ui.button("‹").clicked(){self.grid_page=(self.grid_page+pages-1)%pages;self.selection=self.grid_page*page;}
            });
        });
        let delta=ui.input(|i|if i.key_pressed(Key::ArrowDown){cols as isize}else if i.key_pressed(Key::ArrowUp){-(cols as isize)}
            else if self.query.is_empty() && i.key_pressed(Key::ArrowRight){1}else if self.query.is_empty() && i.key_pressed(Key::ArrowLeft){-1}else{0});
        self.selection=self.selection.saturating_add_signed(delta).min(items.len().saturating_sub(1));
        if delta!=0{self.grid_page=self.selection/page;}
        self.grid_page=self.grid_page.min(pages-1);
        let (area,_)=ui.allocate_exact_size(vec2(width,rows as f32*pitch),egui::Sense::hover());
        if items.is_empty(){
            ui.painter().text(area.center(),egui::Align2::CENTER_CENTER,if self.start_menu.is_some(){crate::tr!("正在载入应用","Loading apps")}else{crate::tr!("没有找到应用","No applications")},egui::FontId::proportional(14.),ink);
        }
        for (i,it) in items.iter().enumerate().skip(page*self.grid_page).take(page) {
            let Item::App(app)=it else{continue};
            let k=i%page;
            let w=width/cols as f32;
            let mid=area.min+vec2((k%cols) as f32*w+w*0.5,(k/cols) as f32*pitch+pitch*0.5);
            let r=Rect::from_center_size(mid,vec2(w-5.,pitch-5.));
            let res=ui.interact(r,ui.id().with(("app-grid",i)),egui::Sense::click());
            if res.hovered() || i==self.selection{
                ui.painter().rect_filled(r,15.,if res.hovered(){back}else{crate::paint::alpha(crate::settings_theme::selection(ui.ctx()),0.22)});
            }
            let icon=Rect::from_center_size(mid-vec2(0.,10.),Vec2::splat((pitch-36.).min(if self.start{39.}else{48.})));
            if !self.icons.paint(ui,&app.target,icon,if self.start{39.}else{48.},true){crate::visual::glyph(ui,"panels-top-left",icon.shrink(6.),ink);}
            let mut job=crate::paint::island_text(&app.label,12.,ink,crate::theme::W::Regular);
            job.wrap=egui::text::TextWrapping::truncate_at_width(w-14.);
            let g=ui.painter().layout_job(job);
            ui.painter().galley(pos2(mid.x,r.bottom()-13.)-g.mesh_bounds.center().to_vec2(),g,ink);
            if res.on_hover_text(&app.label).clicked() || entered && i==self.selection {choice=Some(it.clone());}
        }
        ui.horizontal_wrapped(|ui|{
            if ui.button(crate::tr!("系统开始菜单","Windows Start")).clicked(){
                crate::system::task_windows::shortcut(crate::system::task_windows::ShellKey::Start);self.open=false;
            }
            if ui.button(crate::tr!("文件管理器","Explorer")).clicked(){choice=Some(Item::File("explorer.exe".into()));}
            if ui.button(crate::tr!("设置","Settings")).clicked(){choice=Some(Item::Settings(0));}
            if self.start && ui.button(crate::tr!("系统控制","Controls")).clicked(){choice=Some(Item::Controls);}
        });
        choice
    }
    fn content(&mut self, ui: &mut Ui, pins: &[Shortcut], index: bool) -> Option<Item> {
        ui.style_mut().center_control_ink = true;
        let index=index && !self.launcher;
        let mut chosen = None;
        let first = self.first;
        let mut entered = false;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 58.).max(120.);
            let edit = ui.add_sized(
                [width, 36.],
                egui::TextEdit::singleline(&mut self.query)
                    .char_limit(120)
                    .hint_text(if self.launcher{crate::tr!("搜索应用","Search apps")}else{crate::tr!("搜索应用、设置和文件","Search apps, settings and files")})
                    .vertical_align(egui::Align::Center),
            );
            if first {
                edit.request_focus();
                self.first = false;
            }
            entered = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if edit.changed() {
                self.grid_page=0;
                self.selection = 0;
                self.files.clear();
                self.pending = false;
                self.failed = false;
                self.changed = (index && !self.query.trim().is_empty()).then(Instant::now);
            }
            if ui.add_sized([48., 36.], egui::Button::new("Esc")).clicked() {
                self.open = false;
            }
        });
        self.poll(ui.ctx(), index && !self.launcher);
        if self.launcher{return self.app_grid(ui,pins,entered);}
        ui.add_space(6.);
        ui.horizontal(|ui| {
            if self.query.trim().is_empty() {
                ui.weak(crate::tr!(
                    "最近打开 · 本次运行",
                    "Recently opened · This session"
                ));
                if !self.recent.is_empty() && ui.small_button(crate::tr!("清空", "Clear")).clicked()
                {
                    self.recent.clear();
                }
            } else {
                ui.weak(if self.failed {
                    crate::tr!("文件索引暂不可用，请稍后重试", "File index unavailable")
                } else if self.changed.is_some() || self.pending {
                    crate::tr!("正在查询 Everything…", "Querying Everything…")
                } else if index {
                    "Everything"
                } else {
                    crate::tr!("应用与设置", "Apps and settings")
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.link(crate::tr!("搜索设置", "Options")).clicked() {
                    chosen = Some(Item::Settings(0));
                }
                if ui.link(crate::tr!("系统搜索", "Windows Search")).clicked() {
                    crate::system::task_windows::shortcut(
                        crate::system::task_windows::ShellKey::Search,
                    );
                    self.open = false;
                }
            });
        });
        ui.add_space(5.);
        let items = self.entries(pins);
        let n = items.len();
        if n == 0 {
            ui.add_space(38.);
            ui.vertical_centered(|ui| {
                ui.label(if self.query.trim().is_empty() {
                    crate::tr!("输入关键词开始搜索", "Type to search")
                } else if self.pending || self.changed.is_some() {
                    crate::tr!("正在查找…", "Searching…")
                } else {
                    crate::tr!("没有找到匹配项", "No results")
                });
                if !index {
                    ui.weak(crate::tr!(
                        "可在搜索设置中开启 Everything 文件搜索",
                        "Enable Everything in search settings to find files."
                    ));
                }
            });
            return chosen;
        }
        self.selection = self.selection.min(n - 1);
        let (up, down) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
        if down {
            self.selection = (self.selection + 1) % n;
        }
        if up {
            self.selection = (self.selection + n - 1) % n;
        }
        if entered {
            chosen = Some(items[self.selection].clone());
        }
        let paths = items
            .iter()
            .filter_map(|it| match it {
                Item::App(app) => Some(app.target.clone()),
                _ => None,
            })
            .collect::<Vec<_>>();
        self.icons.retain(&paths);
        let reveal = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, item) in items.into_iter().enumerate() {
                    let (r, row) = ui
                        .allocate_exact_size(vec2(ui.available_width(), 34.), egui::Sense::click());
                    if (up || down) && i == self.selection {
                        row.scroll_to_me(None);
                    }
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let ink = ui.visuals().text_color();
                    if row.hovered() || i == self.selection {
                        let alpha = if row.hovered() { 44 } else { 28 };
                        ui.painter().rect_filled(
                            r,
                            10.,
                            Color32::from_rgba_unmultiplied(60, 172, 244, alpha),
                        );
                    }
                    let image = egui::Rect::from_center_size(
                        r.left_center() + vec2(19., 0.),
                        vec2(20., 20.),
                    );
                    let icon = match &item {
                        Item::App(a) => {
                            if self.icons.paint(ui, &a.target, image, 20., true) {
                                None
                            } else {
                                Some("panels-top-left")
                            }
                        }
                        Item::Settings(_) | Item::Controls => Some("settings"),
                        Item::File(_) => Some("folder-input"),
                    };
                    if let Some(icon) = icon {
                        crate::visual::glyph(ui, icon, image, ink);
                    }
                    let mut layout = egui::text::LayoutJob::simple_singleline(
                        item.title().to_string(),
                        crate::theme::font(14., crate::theme::W::Semibold),
                        ink,
                    );
                    layout.wrap.max_width = r.width() - 120.;
                    layout.wrap.max_rows = 1;
                    layout.wrap.break_anywhere = true;
                    let title = ui.painter().layout_job(layout);
                    ui.painter().galley(
                        r.left_center() + vec2(38., -title.mesh_bounds.center().y),
                        title,
                        ink,
                    );
                    let sub = ui.painter().layout_no_wrap(
                        item.kind().into(),
                        crate::theme::font(12., crate::theme::W::Regular),
                        ui.visuals().weak_text_color(),
                    );
                    ui.painter().galley(
                        r.right_center() - vec2(sub.size().x + 12., sub.mesh_bounds.center().y),
                        sub,
                        ink,
                    );
                    if row.clicked() {
                        chosen = Some(item.clone());
                    }
                    if let Item::File(path) = &item {
                        if row.secondary_clicked() {
                            return Some(path.clone());
                        }
                        row.on_hover_text(format!("{} · 右键定位", path.display()));
                    }
                }
                None
            })
            .inner;
        if let Some(p) = reveal {
            self.open = false;
            self.reveal = Some(p);
        }
        chosen
    }
}
// The cursor and Windows work areas are both physical desktop pixels.
// Resolve by the whole screen first (the cursor may be over a taskbar).
fn at_pointer(displays:&[crate::display_layout::Display],p:(i32,i32),zoom:f32)->Option<([i32;4],f32)> {
    let d=displays.iter().filter(|d|d.work.right>d.work.left && d.work.bottom>d.work.top && d.bounds.right>d.bounds.left && d.bounds.bottom>d.bounds.top)
        .min_by_key(|d|{
            let b=d.bounds;
            let dx=i64::from(p.0)-i64::from(p.0.clamp(b.left,b.right-1));
            let dy=i64::from(p.1)-i64::from(p.1.clamp(b.top,b.bottom-1));
            dx*dx+dy*dy
        })?;
    let s=d.scale(zoom).max(0.5);
    let b=d.work;
    let axis=|v:i32,lo:i32,hi:i32,extent:f32,anchor:f32|{
        let gap=((10.*s).round() as i32).min((hi-lo)/12);
        let span=((extent*s).round() as i32).min(hi-lo-2*gap).max(1);
        ((v-(anchor*s).round() as i32).clamp(lo+gap,hi-gap-span),span)
    };
    // Put the middle of the search field at the hotkey position.
    let (x,w)=axis(p.0,b.left,b.right,596.,298.);
    let (y,h)=axis(p.1,b.top,b.bottom,444.,38.);
    Some(([x,y,w,h],s))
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
            let (tx, rx) = mpsc::channel();
            state.start_menu = Some(rx);
            let root = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(engine::applications());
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
        let id=egui::ViewportId::from_hash_of(("jino-local-search",state.start,state.launcher));
        let mut size=if state.start{vec2(622.,474.)}else if state.launcher{vec2(836.,584.)}else{vec2(596.,444.)};
        let mut builder=egui::ViewportBuilder::default()
            .with_title(if state.start{"Jino · 开始"}else if state.launcher{"Jino · 启动台"}else{"Jino · 搜索"})
            .with_icon(crate::theme::app_icon()).with_taskbar(false).with_decorations(false)
            .with_transparent(true).with_resizable(false).with_active(true).with_always_on_top();
        let pointer=state.pointer.and_then(|p|at_pointer(&self.displays,p,ctx.zoom_factor()));
        if let Some(([x,y,w,h],s))=pointer {
            size=vec2(w as f32,h as f32)/s;
            builder=builder.with_position(egui::pos2(x as f32/s,y as f32/s));
        }else if let Some((b,s,bottom))=state.anchor {
            let available=vec2((b.right-b.left) as f32,(b.bottom-b.top) as f32)/s;
            size=size.min((available-vec2(28.,116.)).max(vec2(312.,268.)));
            let mut pos=(available-size)*0.5;
            if state.start{pos.y=if bottom{available.y-size.y-94.}else{94.};}
            builder=builder.with_position(egui::pos2(b.left as f32/s+pos.x,b.top as f32/s+pos.y));
        }
        let builder=builder.with_inner_size(size);
        let mut selection = None;
        ctx.show_viewport_immediate(id, builder, |ctx, _| {
            if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape)) {
                state.open = false;
                return;
            }
            // Winit can create a new viewport at the previous display DPI.
            // Reconcile on the first frames only, never chase a moving pointer.
            if state.place_passes>0 {
                if let Some((rect,_))=pointer {
                    crate::system::task_windows::place_search(rect);
                    state.place_passes-=1;
                    if state.place_passes>0 {ctx.request_repaint_of(egui::ViewportId::ROOT);}
                }
            }
            let focused=ctx.input(|i|i.viewport().focused);
            if focused==Some(false) && state.was_focused{state.open=false;return;}
            state.was_focused|=focused==Some(true);
            if state.first {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            let fill = if dark {
                Color32::from_rgb(16, 19, 24)
            } else {
                Color32::from_rgb(247, 249, 252)
            };
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(fill).corner_radius(24.).stroke((1.,Color32::from_white_alpha(36))).inner_margin(18))
                .show(ctx, |ui| {
                    *ui.visuals_mut() = if dark {
                        egui::Visuals::dark()
                    } else {
                        egui::Visuals::light()
                    };
                    ui.style_mut().spacing.interact_size.y = 30.;
                    ui.style_mut().visuals.widgets.inactive.corner_radius =
                        egui::CornerRadius::same(10);
                    selection = state.content(ui, &pins, index);
                });
        });
        if !state.open {
            state.reset();
        }
        if let Some(path) = state.reveal.take() {
            return Some(Cmd::Reveal(path));
        }
        let choice = selection?;
        state.remember(choice.clone());
        state.open = false;
        state.reset();
        ctx.request_repaint();
        match choice {
            Item::Controls=>{self.open_dock_controls();None}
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
fn dock_launchpad_card_grid_is_bounded_at_every_scale(){
    let pins:Vec<_>=(0..48).map(|i|Shortcut{label:format!("示例应用 {i}"),target:format!("example-{i}.exe").into()}).collect();
    for (width,height) in [(534.,446.),(824.,590.)]{
        for dpi in [1.,1.25,1.5,2.]{
            let ctx=egui::Context::default();
            crate::theme::load_fonts(&ctx);
            egui_extras::install_image_loaders(&ctx);

            let mut search=Search::default();
            if width<600.{search.start_panel();}else{search.launchpad();}
            let screen=egui::Rect::from_min_size(egui::Pos2::ZERO,vec2(width,height));
            for i in 0..3 {
                if i==2 {search.grid_page=1;}
                let mut raw=egui::RawInput{screen_rect:Some(screen),..Default::default()};
                raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point=Some(dpi);
                let output=ctx.run(raw,|ctx|{
                    egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(16)).show(ctx,|ui|{
                        ui.spacing_mut().interact_size.y=30.;
                        assert!(search.content(ui,&pins,false).is_none());
                    });
                });
                let labels:Vec<_>=output.shapes.iter().filter_map(|s|match &s.shape{
                    egui::Shape::Text(t) if t.galley.text().starts_with("示例应用")=>Some(t),_=>None
                }).collect();
                assert!(!labels.is_empty() && labels.len()<=32);
                for t in labels {
                    let bounds=t.galley.mesh_bounds.translate(t.pos.to_vec2());
                    assert!(screen.contains_rect(bounds),"{screen:?} {dpi} frame {i} {:?} {bounds:?}",t.galley.text());
                    if i==2{assert_ne!(t.galley.text(),"示例应用 0");}
                }
            }
        }
    }
}

#[test]
fn pointer_search_keeps_the_input_on_the_requested_monitor(){
    use crate::display_layout::{Bounds,Display};
    let screen=|left,top,width,height,dpi|{
        let b=Bounds{left,top,right:left+width,bottom:top+height};
        Display{id:String::new(),label:String::new(),bounds:b,work:Bounds{top:top+32,bottom:b.bottom-56,..b},
            auto_bottom:0,primary:left==0 && top==0,dpi}
    };
    let screens=[screen(0,0,1920,1080,96),screen(-2560,-240,2560,1440,144),
        screen(0,-1080,1920,1080,120),screen(1920,0,1024,768,192)];
    for d in &screens{
        let b=d.bounds;
        let work=d.work;
        for zoom in [1.,1.25,1.5,2.] {
            for x in [b.left,b.right-1,(b.left+b.right)/2]{
                for y in [b.top,b.bottom-1,b.top+180] {
                    let ([px,py,w,h],s)=at_pointer(&screens,(x,y),zoom).unwrap();
                    assert_eq!(s,d.scale(zoom));
                    assert!(px>=work.left && py>=work.top && px+w<=work.right && py+h<=work.bottom);
                    if w as f32==596.*s && x==(b.left+b.right)/2{
                        assert!((px+w/2-x).abs()<=1);
                    }
                }
            }
        }
    }
    assert_eq!(at_pointer(&screens,(860,270),1.).unwrap().0,[562,232,596,444]);
    assert!(at_pointer(&[],(860,270),1.).is_none());
}
