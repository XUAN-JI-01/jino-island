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
        if matches!(look.skin, crate::model::Skin::Classic | crate::model::Skin::Cream)
            || look.festival
            || crate::settings_theme::windows_colors(ui.ctx())
                .contrast
                .is_some()
        {
            *self = Self::default();
            return look;
        }
        #[cfg(feature = "sdk-material")]
        if let Some((gpu, spec)) = gpu.zip(Look::spec(look.skin)) {
            if self.lens.is_none() && self.lens_retry.is_none_or(|until| Instant::now() >= until) {
                self.lens = crate::material::Runtime::load(gpu, spec.source, spec.options)
                    .ok()
                    .map(Box::new);
                self.lens_retry = Some(Instant::now() + Duration::from_secs(30));
            }
            if let Some(lens) = &mut self.lens {
                let ctx = ui.ctx();
                let mut layer = crate::material::Layer::reserve(
                    ui.painter(),
                    ui.max_rect(),
                    rect,
                    None,
                    &[],
                    (rect.size().min_elem() * 0.5).min(radius / ctx.pixels_per_point()),
                    look.expansion,
                    None,
                    look.dock,
                    None,
                    egui::Shape::Noop,
                );
                layer.contour = look.contour;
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
                    true,
                ) {
                    Ok(delay) => {
                        if let Some(delay) = delay {
                            ctx.request_repaint_after(delay);
                            ctx.request_repaint_after_for(delay,egui::ViewportId::ROOT);
                        }
                        let state = lens.appearance();
                        if state.ready {
                            self.layer = None;
                            self.exclude = None;
                            look.gpu_ready = true;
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
        // Keep the island recovery plate until a local capture succeeds.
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
            x: l as f32+1.,
            y: t as f32+1.,
            w: (r-l-2).max(1) as f32,
            h: (b-t-2).max(1) as f32,
            radius:(radius-1.).max(1.),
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
    Command(PathBuf,Choice),
    Recent(PathBuf,PathBuf),
    Button(String, Option<PathBuf>),
    Window(Window),
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub(super) enum Choice { Jump,Launch,Pin,Unpin,Admin,Properties,Close }
impl Choice {
    fn text(self)->&'static str {
        match self {
            Self::Jump=>crate::tr!("Windows 跳转列表","Windows Jump List"),
            Self::Launch=>crate::tr!("打开","Open"),
            Self::Pin=>crate::tr!("固定到任务栏","Pin to Dock"),
            Self::Unpin=>crate::tr!("取消固定","Unpin"),
            Self::Admin=>crate::tr!("以管理员身份运行","Run as administrator"),
            Self::Properties=>crate::tr!("属性","Properties"),
            Self::Close=>crate::tr!("关闭窗口","Close windows"),
        }
    }
}
impl Entry {
    fn label(&self) -> String {
        match self {
            Self::Command(_,c)=>c.text().into(),
            Self::Recent(_,p)=>p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned(),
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
            Self::Command(p,_)=>Some(p),
            Self::Recent(_,p)=>Some(p),
            Self::Button(_, p) => p.as_deref(),
            Self::Window(w) => Some(&w.path),
        }
    }
}
fn normal(name:&str)->String {name.chars().filter(|c|c.is_alphanumeric()).flat_map(char::to_lowercase).collect()}
// The shell doesn't always expose dormant icons before its first overflow.
// Only use live, checked app windows as secondary targets; never launch a cached path.
pub(super) fn entries() -> Vec<Entry> {
    let mut windows = native::scan();
    windows.sort_by(|a, b| a.path.cmp(&b.path));
    windows.dedup_by(|a, b| a.path == b.path);
    let buttons = crate::wechat::dock_buttons();
    let mut icons=Vec::new();
    if !buttons.is_empty(){
        let mut paths:Vec<_>=windows.iter().map(|w|w.path.clone()).collect();
        for pid in crate::messenger::windows::parent_processes().into_keys(){
            if let Some(path)=crate::smtc::player_process::image_path(pid).filter(|s|!s.starts_with(r"\\")){
                paths.push(PathBuf::from(path));
            }
        }
        paths.sort();paths.dedup();
        let keys:Vec<_>=buttons.iter().map(|n|normal(n)).collect();
        for path in paths {
            let stem=normal(&path.file_stem().unwrap_or_default().to_string_lossy());
            let mut add=|s:&str|{
                let key=normal(s);
                if (key.chars().count()>=3 || !key.is_ascii() && key.chars().count()>=2 || key=="qq") && keys.iter().any(|s|s.starts_with(&key)){
                    icons.push((key,path.clone()));
                }
            };
            add(&stem);
            let alias=match stem.as_str(){
                "wechat"|"weixin"=>"微信","qqpctray"|"qqpcmgr"=>"腾讯电脑管家",
                "dingtalk"=>"钉钉","cloudmusic"=>"网易云音乐","sunloginclient"=>"向日葵",
                "securityhealthsystray"=>"Windows安全中心","clashverge"=>"Clash","msedge"=>"Microsoft Edge",
                _ if stem.starts_with("jino")=>"Jino",_=>"",
            };
            add(alias);
            if !path.starts_with(r"C:\Windows") && !stem.is_empty() {
                let s=path.to_string_lossy();
                for field in ["FileDescription","ProductName"]{
                    if let Some(label)=unsafe{crate::messenger::windows::version_label(&s,field)}{add(&label);}
                }
            }
        }
    }
    let mut list = Vec::new();
    for name in &buttons {
        if buttons.iter().filter(|s| s == &name).count() != 1 {
            continue;
        }
        let key=normal(name.lines().next().unwrap_or_default());
        let icon=icons.iter().filter(|(label,_)|key.starts_with(label)).max_by_key(|(label,_)|label.len()).map(|(_,path)|path.clone());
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
    pub(super) menu:Option<(String,i32)>,
    bottom:bool,
    rows: Option<Vec<Entry>>,
    away: Option<Instant>,
    page: usize,
    surface: Surface,
    placement: Option<(i32, i32, i32, i32, bool)>,
    icons: art::Icons,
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
    pub(super) fn context(&mut self,row:&Item,jump:bool,x:i32){
        self.begin();
        self.menu=Some((row.app.label.clone(),x));
        let mut actions=vec![];
        if jump {actions.push(Choice::Jump);}
        actions.push(Choice::Launch);
        actions.push(if row.pin.is_some(){Choice::Unpin}else{Choice::Pin});
        if row.app.target.extension().is_some_and(|e|e.eq_ignore_ascii_case("lnk")||e.eq_ignore_ascii_case("exe")) {actions.push(Choice::Admin);}
        actions.push(Choice::Properties);
        if !row.windows.is_empty(){actions.push(Choice::Close);}
        self.rows=Some(actions.into_iter().map(|c|Entry::Command(row.app.target.clone(),c)).collect());
    }
    pub(super) fn add_recent(&mut self,target:&Path,docs:Vec<PathBuf>){
        if self.menu.is_none(){return;}
        let Some(entries)=self.rows.as_mut() else{return;};
        if !matches!(entries.first(),Some(Entry::Command(path,Choice::Jump)) if path==target){return;}
        entries.retain(|e|!matches!(e,Entry::Recent(..)));
        entries.extend(docs.into_iter().take(4).map(|p|Entry::Recent(target.to_owned(),p)));
    }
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
        if self.open && self.menu.is_none() {
            self.rows = Some(rows)
        }
    }
    pub(super) fn show(
        &mut self,
        suffix:&str,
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
        let [x, mut y, w, mut h] = position(self.menu.as_ref().map_or(anchor,|v|v.1), dy, dh, bottom, scale, work);
        self.bottom=bottom;
        if self.menu.is_some(){
            let gap=(8.*scale) as i32;
            let room=if bottom{dy-work.top}else{work.bottom-dy-dh};
            let count=self.rows.as_ref().map_or(0,|rows|rows.len());
            h=(((46.+count as f32*32.)*scale).round() as i32).min((room-2*gap).max(1));
            y=if bottom{dy-h-gap}else{dy+dh+gap};
        }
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
        let title=format!("Jino · Tray{suffix}");
        let builder = egui::ViewportBuilder::default()
            .with_title(&title)
            .with_taskbar(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_active(false)
            .with_visible(false)
            .with_inner_size(size)
            .with_position([x as f32 / scale, y as f32 / scale]);
        let id = egui::ViewportId::from_hash_of(&title);
        let mut close = false;
        let mut chosen = None;
        ctx.show_viewport_immediate(id, builder, |child, _| {
            if child.viewport_id() != id {
                return;
            }
            let key = (x, y, w, h, exclude);
            if self.placement != Some(key) {
                let Some(hwnd) = native::place(
                    &title,
                    x,
                    y,
                    w,
                    h,
                    exclude,
                    true,
                    Some((native::Popup::Tray, (40. * scale).round() as i32)),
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
        if let Some((title,_))=&self.menu{
            let mut job=crate::paint::island_text(title,13.,ink,W::Bold);
            job.wrap=egui::text::TextWrapping::truncate_at_width((b.width()-40.).max(1.));
            let g=ui.painter().layout_job(job);
            let top=b.center_top()+vec2(0.,18.);
            ui.painter().galley(top-g.mesh_bounds.center().to_vec2(),g,ink);
            let rows=self.rows.as_ref()?;
            let pitch=((b.height()-42.)/rows.len().max(1) as f32).clamp(1.,32.);
            // Add asynchronous destinations on the side away from the dock.
            // This keeps every command under the same pointer during discovery.
            let recent=rows.iter().filter(|e|matches!(e,Entry::Recent(..))).count();
            for (i,row) in rows.iter().enumerate(){
                let k=if self.bottom{(i+recent)%rows.len()}else{i};
                let center=b.center_top()+vec2(0.,36.+(k as f32+0.5)*pitch);
                let r=Rect::from_center_size(center,vec2(b.width()-18.,pitch));
                let hit=ui.interact(r,ui.id().with(("dock-command",i)),egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                if hit.hovered(){ui.painter().rect_filled(r,8.,crate::paint::alpha(accent,0.21));}
                let color=if matches!(row,Entry::Recent(..)){accent}else{ink};
                let mut job=crate::paint::island_text(&row.label(),12.,color,W::Semibold);
                job.wrap=egui::text::TextWrapping::truncate_at_width((r.width()-20.).max(1.));
                let g=ui.painter().layout_job(job);
                ui.painter().galley(center-g.mesh_bounds.center().to_vec2(),g,color);
                if hit.clicked(){return Some(row.clone());}
            }
            return None;
        }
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
            let rect=Rect::from_center_size(center, Vec2::splat(26. + t * 4.));
            if !row.icon().is_some_and(|path|self.icons.paint(ui,path,rect,26.,t.abs()<0.001)) {
                visual::glyph(ui,"panels-top-left",rect.shrink(2.),accent);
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
        let look = Look::new(crate::model::Skin::Classic, dark);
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
