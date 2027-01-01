//! The dock is an independent viewport. It never moves the island or hides Explorer.
#[cfg(windows)]
use crate::system::task_windows as native;
use crate::{
    app::{App, Cmd, Env, CALENDAR_PAGE, FOCUS_PAGE},
    island_home::Shortcut,
    theme::W,
    visual,
};
use eframe::egui::{self, pos2, vec2, Color32, Rect, Ui, Vec2};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
pub(crate) mod art;
mod motion;
pub(crate) use motion::lift as light_spring;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod flyout;
#[cfg(windows)]
mod quick;
#[cfg(windows)]
mod setup;
#[cfg(windows)]
mod preview;
#[cfg(all(windows, feature = "sdk-material"))]
type Gpu<'a> = Option<&'a eframe::egui_wgpu::RenderState>;
#[cfg(all(windows, not(feature = "sdk-material")))]
type Gpu<'a> = Option<&'a ()>;
mod view;
pub(crate) use view::{is_system_stub, system_stub};
pub(crate) use view::screen_options;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Preferences {
    pub enabled: bool,
    pub native_dock: bool,
    pub quick_order:[u8;4],
    pub setup:bool,
    pub glass_tiles:bool,
    pub magnify:bool,
    pub running: bool,
    pub fold: bool,
    pub size: u32,
    pub spacing:u8,
    // Missing in old profiles. An empty list is an explicit user choice.
    pub pins: Option<Vec<Shortcut>>,
    pub clock: bool,
    pub smart: bool,
    pub system: bool,
    pub buttons:[bool;15],
    pub stack: Option<Vec<Shortcut>>,
    pub stack_column:bool,
    pub jump_lists:bool,
    pub win_numbers:bool,
    pub display:String,
    pub scope:u8,
    pub dwell:u32,
    pub hidden:bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: false, native_dock:false,quick_order:[0,1,2,3],setup:false,glass_tiles:false,magnify:true,
            running: true,
            fold: false,
            size: 100, spacing:4,
            pins: None,
            clock: true,
            smart: true,
            system: true,
            buttons:[true,false,true,true,true,true,true,true,true,false,false,false,false,false,false],
            stack:None,stack_column:false,
            jump_lists:true,win_numbers:false,display:"edge".into(),scope:0,dwell:280,hidden:false,
        }
    }
}

impl Preferences {
    pub(crate) fn initialize(&mut self, home: &[Shortcut]) {
        self.pins.get_or_insert_with(||home.to_vec());
        self.size = match self.size {
            0 => 85, 1 => 100, 2 => 115,
            value => crate::model::island_size_value(value),
        };
    }
    fn apps(&mut self)->&mut Vec<Shortcut>{
        self.pins.get_or_insert_with(crate::island_home::defaults)
    }
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub(crate) struct Window {
    pub handle: isize,
    pub pid: u32,
    pub path: PathBuf,
}
#[derive(Clone, Debug)]
struct Item {
    pin: Option<usize>,
    app: Shortcut,
    windows: Vec<Window>,
}
type Links = HashMap<PathBuf, PathBuf>;
fn matches(path: &Path, exe: &Path) -> bool {
    if crate::avoidance::same_app(&path.to_string_lossy(), &exe.to_string_lossy()) {
        return true;
    }
    if !exe.file_name().is_some_and(|f| {
        f.eq_ignore_ascii_case("calculatorapp.exe") || f.eq_ignore_ascii_case("notepad.exe")
    }) {
        return false;
    }
    let Ok(win) = std::env::var("SystemRoot") else {
        return false;
    };
    let dir = Path::new(&win).join("System32");
    // System launchers for these two inbox apps have different package executables.
    let name = exe.file_name().unwrap_or_default().to_string_lossy();
    let s = exe.to_string_lossy().to_ascii_lowercase();
    s.contains(r"\windowsapps\")
        && ((path == dir.join("calc.exe")
            && s.contains(r"\microsoft.windowscalculator_")
            && name.eq_ignore_ascii_case("calculatorapp.exe"))
            || (path == dir.join("notepad.exe")
                && s.contains(r"\microsoft.windowsnotepad_")
                && name.eq_ignore_ascii_case("notepad.exe")))
}
fn group(
    pins: &[Shortcut],
    windows: Vec<Window>,
    links: &Links,
    running: bool,
    old: &[Item],
) -> Vec<Item> {
    let mut rows: Vec<_> = pins
        .iter()
        .enumerate()
        .map(|(i, app)| Item {
            pin: Some(i),
            app: app.clone(),
            windows: vec![],
        })
        .collect();
    for w in windows {
        if let Some(row) = rows.iter_mut().find(|row| {
            let path = &row.app.target;
            matches(links.get(path).unwrap_or(path), &w.path)
        }) {
            row.windows.push(w);
        } else if running {
            let target = w.path.clone();
            let label = target
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            rows.push(Item {
                pin: None,
                app: Shortcut { label, target },
                windows: vec![w],
            });
        }
    }
    // Never reorder buttons just because their windows changed Z order.
    rows[pins.len()..].sort_by_key(|row| {
        old.iter()
            .position(|r| r.app.target == row.app.target)
            .unwrap_or(usize::MAX)
    });
    for row in &mut rows {
        row.windows.sort_by_key(|w| w.handle);
    }
    rows
}
#[derive(Default)]
pub(crate) struct Runtime {
    mirrors:HashMap<String,Runtime>,
    following:String,
    edge_since:Option<(String,Instant)>,
    icons: art::Icons,
    lifts: motion::Lifts,
    wave: Option<motion::Wave>,
    last_click: Option<(egui::Id, f64)>,
    editor: crate::island_home::ShortcutEditor,
    status: Status,
    reveal: f32,
    local_pointer:Option<egui::Pos2>,
    hover_app: Option<(usize, Rect)>,
    tooltip: Option<(String,f64)>,
    lift_rect: Option<Rect>,
    name_rect: Option<Rect>,
    top_edge: bool,
    preview_open: bool,
    wheel_level: Option<(u32,Instant)>,
    meter: Option<(bool,u32,Instant)>,
    brightness: Option<u8>,
    stack_open: bool,

    badges: Vec<u16>,
    badge_refresh:Option<Instant>,
    preview_loaded: bool,
    #[cfg(windows)]
    guide:setup::Guide,
    preview_hover: motion::Hover,
    items: Vec<Item>,
    offset: usize,
    drag: Option<motion::Drag>,
    sorting: motion::Sorting,
    #[cfg(windows)]
    live: Option<Live>,
}
#[derive(Clone, Default)]
struct Status {
    date: String,
    volume: Option<(u32, bool)>,
    battery: Option<u8>,
    charging: bool,
    mic: Option<bool>,
    network:Option<bool>,
    language:Option<usize>,
    playing:bool,
    music_volume:Option<u32>,
    notices:usize,
    level:Option<(bool,u32)>,
    wave:([u8;3],bool),
}
#[cfg(windows)]
enum Job {
    Sample(Vec<PathBuf>, bool),
    Microphone,
    Tray,
    Invoke(String),
    Jump(Shortcut),
    Documents(PathBuf,Option<Window>),
}
#[cfg(windows)]
enum Reply {
    Windows(Vec<Window>, std::sync::Arc<Links>, Option<bool>),
    Mute(Option<bool>),
    Tray(Vec<tray::Entry>),
    Invoked(bool),
    Jumped(bool),
    Recent(PathBuf,Vec<PathBuf>),
}
#[cfg(windows)]
struct Live {
    tx: std::sync::mpsc::SyncSender<Job>,
    rx: std::sync::mpsc::Receiver<Reply>,
    region: Option<[i32; 4]>,
    spill:[Option<[i32;4]>;14],
    hwnd: isize,
    fly:flyout::Flyout,
    quick:quick::Quick,
    panel: tray::Panel,
    windows: preview::Preview,
    surface: tray::Surface,
    checked: Option<(Instant, [i32; 4], bool)>,
    dodge: motion::Dodge,
    spring: motion::Spring,
    hover: motion::Hover,
    sampled: Option<Instant>,
    window_key:Option<egui::Id>,
    entered: Instant,
    placement: Option<(i32, i32, i32, i32, bool, bool)>,
    active: isize,
    pins: Vec<Shortcut>,
    running: bool,
}
#[cfg(windows)]
impl Live {
    fn start(ctx: &egui::Context) -> Option<Self> {
        use std::sync::mpsc::sync_channel;
        let (tx, jobs) = sync_channel::<Job>(3);
        let (done, rx) = sync_channel(4);
        let root = ctx.clone();
        std::thread::Builder::new()
            .name("jino-task-windows".into())
            .spawn(move || {
                let mut last = vec![];
                let mut targets = std::sync::Arc::new(Links::new());
                while let Ok(job) = jobs.recv() {
                    let result = match job {
                        Job::Sample(paths, system) => {
                            if paths != last {
                                targets = std::sync::Arc::new(native::links(&paths));
                                last = paths;
                            }
                            Reply::Windows(
                                native::scan(),
                                targets.clone(),
                                if system {
                                    native::microphone(false)
                                } else {
                                    None
                                },
                            )
                        }
                        Job::Microphone => Reply::Mute(native::microphone(true)),
                        Job::Tray => Reply::Tray(tray::entries()),
                        Job::Documents(path,w)=>{
                            let files=native::destinations(&path,w.as_ref());
                            Reply::Recent(path,files)
                        }
                        Job::Jump(app)=>Reply::Jumped(crate::wechat::show_task_menu(&app.label,&app.target)),
                        Job::Invoke(key) => Reply::Invoked(crate::wechat::invoke_dock_button(&key)),
                    };
                    if done.send(result).is_err() {
                        break;
                    }
                    root.request_repaint_of(egui::ViewportId::ROOT);
                }
            })
            .ok()?;
        Some(Self {
            tx,
            rx,
            sampled: None,
            window_key:None,
            entered: Instant::now(),
            placement: None,
            hwnd: 0,
            panel: Default::default(),
            windows: Default::default(),
            surface: Default::default(),
            quick:Default::default(),fly:Default::default(),spill:[None;14],region: None,
            checked: None,
            dodge: Default::default(),
            spring: Default::default(),
            hover: Default::default(),
            active: 0,
            pins: vec![],
            running: false,
        })
    }
}

#[derive(Debug, PartialEq)]
enum Action {
    Files,Performance,Music,Menu(usize),SetVolume(u32),PlayerVolume(u32),Drop(usize,Vec<PathBuf>),
    Start,
    Search,
    Desktop,
    Tasks,
    Network,
    Input,
    Notifications,
    Calendar,
    Tray,
    Microphone,
    Power,
    Volume,
    Settings,
    Time,
    Launch(usize),
    Move(usize, usize),
}
impl App {
    #[cfg(windows)]
    pub fn taskbar_ui(
        &mut self,
        ctx: &egui::Context,
        env: &Env,
        full: Option<crate::display_layout::Bounds>,
    ) -> Option<Cmd> {
        self.taskbar_viewport(ctx, env, full, None)
    }
    #[cfg(windows)]
    pub fn taskbar_viewport(
        &mut self,
        ctx: &egui::Context,
        env: &Env,
        full: Option<crate::display_layout::Bounds>,
        gpu: Gpu<'_>,
    ) -> Option<Cmd> {
        let setup_visible=self.settings.dabai.taskbar.setup && !env.screen_locked &&
            !env.fullscreen_hidden && !crate::display_layout::hide_for_fullscreen(true,full,
                crate::display_layout::selected(&self.displays,&self.settings.display_id).map(|d|d.bounds));
        if !setup_visible {self.dabai.taskbar.guide.suspend();}
        if setup_visible {
            if let Some(d)=crate::display_layout::selected(&self.displays,&self.settings.display_id){
                let state=&mut self.dabai.taskbar;
                let mut guide=std::mem::take(&mut state.guide);
                if guide.show(ctx,d,&mut self.settings,state){
                    self.settings.dabai.taskbar.setup=false;
                    self.settings.save();
                }else{state.guide=guide;}
            }
        }
        let pref=&self.settings.dabai.taskbar;
        let state=&mut self.dabai.taskbar;
        let off=!pref.enabled || env.screen_locked || self.displays.is_empty();
        if off {
            crate::input::dock_count(0);
            if state.live.is_some() || !state.mirrors.is_empty() || (state.preview_loaded && !(self.settings_open && self.settings_tab==crate::extras::SETTINGS_TAB_DOCK)) {
                *state=Runtime::default();
            }
            return None;
        }
        if pref.display=="edge" {
            let hover=native::cursor().and_then(|(x,y)|self.displays.iter().find(|d|{
                let b=d.bounds;
                (b.left..b.right).contains(&x) && ((b.bottom-5..b.bottom).contains(&y) || (d.work.bottom-5..d.work.bottom).contains(&y))
            }));
            if let Some(d)=hover.filter(|d|d.id!=state.following && !crate::display_layout::hide_for_fullscreen(true,full,Some(d.bounds))) {
                let now=Instant::now();
                if !state.edge_since.as_ref().is_some_and(|(id,_)|id==&d.id){state.edge_since=Some((d.id.clone(),now));}
                if state.edge_since.as_ref().unwrap().1.elapsed()>=Duration::from_millis(pref.dwell.clamp(80,1500) as u64){
                    state.following=d.id.clone();
                    state.edge_since=None;
                }
            }else{state.edge_since=None;}
            if self.displays.len()>1 {ctx.request_repaint_after(Duration::from_millis(48));}
        }
        let target=match pref.display.as_str(){
            "edge" if state.following.is_empty()=>&self.settings.display_id,
            "edge"=>&state.following,
            "island"=>&self.settings.display_id,
            "all"=> "",
            s=>s
        };
        let main=crate::display_layout::selected(&self.displays,target)?.clone();
        let others:Vec<_>=self.displays.iter().filter(|d|pref.display=="all" && d.id!=main.id).cloned().collect();
        let mut mirrors=std::mem::take(&mut state.mirrors);
        mirrors.retain(|id,_|others.iter().any(|d|&d.id==id));
        let visible=|d:&crate::display_layout::Display| !(env.fullscreen_hidden && full.is_none()) && !crate::display_layout::hide_for_fullscreen(true,full,Some(d.bounds));
        let keys=pref.win_numbers && full.is_none() && visible(&main);
        crate::input::dock_count(if keys {state.items.len().min(9)}else{0});
        let number=crate::input::dock_key().filter(|_|keys);
        if keys {ctx.request_repaint_after(Duration::from_millis(40));}
        if let Some(i)=number {
            if let Some(row)=state.items.get(i) {
                let current=native::foreground();
                if let Some(w)=row.windows.get(row.windows.iter().position(|w|w.handle==current).map_or(0,|n|(n+1)%row.windows.len())){
                    native::activate(w,row.windows.len()==1 && w.handle==current);
                }else{self.pending.push(Cmd::Open(row.app.target.clone()));}
            }
        }
        let mut result=if visible(&main){self.dock_on(ctx,env,&main,gpu)}else{self.dabai.taskbar.live=None;None};
        for d in others {
            if !visible(&d) {mirrors.remove(&d.id);continue;}
            let mirror=mirrors.entry(d.id.clone()).or_default();
            std::mem::swap(mirror,&mut self.dabai.taskbar);
            let next=self.dock_on(ctx,env,&d,gpu);
            std::mem::swap(mirror,&mut self.dabai.taskbar);
            if let Some(cmd)=next {if result.is_some(){self.pending.push(cmd);}else{result=Some(cmd);}}
        }
        self.dabai.taskbar.mirrors=mirrors;
        result
    }

    #[cfg(windows)]
    fn dock_on(&mut self,ctx:&egui::Context,env:&Env,d:&crate::display_layout::Display,gpu:Gpu<'_>)->Option<Cmd>{
        let pref=&self.settings.dabai.taskbar;
        let suffix=if pref.display=="all" && !d.primary {format!(" · {:?}",egui::Id::new(&d.id))}else{String::new()};
        let title=format!("Jino · Dock{suffix}");
        let pins = pref.pins.as_deref().unwrap_or_default();
        let mut look = self.auxiliary_capsule(false);
        let timer = self.module_on(FOCUS_PAGE) && self.pomo.running;
        let clock = if timer {
            let s = self.pomo.remaining.ceil().max(0.) as u32;
            format!("{:02}:{:02}", s / 60, s % 60)
        } else {
            clock_text(&env.clock, self.settings.clock_12h)
        };
        let particles=self.settings.dabai.atmosphere.edge_particles && self.dabai.colors.contrast.is_none();
        let state = &mut self.dabai.taskbar;
        if state.status.date != env.today {
            state.status.date.clone_from(&env.today);
        }
        let bright=self.dabai.controls.dock_level(self.settings.dabai.brightness_target.as_deref());
        if let (Some(old),Some(v))=(state.brightness,bright) {
            if old!=v {state.meter=Some((true,v as u32,Instant::now()));}
        }
        if let (Some(old),Some(v))=(state.status.volume,env.volume) {
            if old!=v {state.meter=Some((false,if v.1{0}else{v.0},Instant::now()));}
        }
        state.brightness=bright;
        state.status.level=state.meter.filter(|m|m.2.elapsed().as_millis()<1500).map(|(sun,n,_)|(sun,n));
        if state.status.level.is_some(){ctx.request_repaint_after(Duration::from_millis(45));}
        state.status.wave=(self.settings.dabai.wave_rgb,self.settings.dabai.wave_flow);
        let show_badges=self.settings.notifications && self.settings.dabai.unread_light;
        state.status.volume = env.volume;
        state.status.playing=env.media.playing;
        state.status.music_volume=self.music_volume_ui.map(|v|v.0);
        state.status.battery = env.battery;
        state.status.charging = env.charging;
        if state.live.is_none() {
            state.live = Live::start(ctx);
        }
        let live = state.live.as_mut()?;
        let foreground = native::foreground();
        let changed = live.active != foreground;
        // Defer a periodic refresh during a reveal, but never block the
        // initial scan or a foreground change on the transition.
        let in_transition=live.spring.value()>0. && live.spring.value()<1.;
        live.active = foreground;
        let pins_changed=pins!=&live.pins;
        if state.drag.is_none() || pins_changed {
            if pins_changed {
                state.drag = None;
            }
            let mut incoming = None;
            for reply in live.rx.try_iter() {
                match reply {
                    Reply::Windows(windows, links, mic) => {
                        incoming = Some((windows, links));
                        state.status.mic = mic;
                    }
                    Reply::Mute(Some(muted)) => state.status.mic = Some(muted),
                    Reply::Mute(None) => return Some(Cmd::Open("ms-settings:sound".into())),
                    Reply::Tray(entries) => live.panel.loaded(entries),
                    Reply::Invoked(false) => {
                        self.say(crate::tr!(
                            "托盘图标已变化或暂不可用，请重新打开",
                            "Tray icon unavailable. Reopen the tray."
                        ));
                        return None;
                    }
                    Reply::Recent(p,docs)=>if pref.jump_lists && live.panel.open{live.panel.add_recent(&p,docs);},
                    Reply::Jumped(false)=>{
                    self.say(crate::tr!("Windows 未提供此应用的跳转列表","Windows Jump List unavailable for this app"));
                    return None;
                }
                Reply::Invoked(true)|Reply::Jumped(true) => {}
                }
            }
            if let Some((mut windows, links)) = incoming {
                if pref.scope==2 || (pref.scope==1 && !d.primary) {
                    windows.retain(|w|native::on_display(w,d.bounds));
                }
                // Z order, handle, PID, executable or a re-resolved shortcut
                // can change the grouping. A foreground change alone cannot.
                let key=egui::Id::new((&windows,pins.iter().map(|p|links.get(&p.target)).collect::<Vec<_>>()));
                if live.window_key!=Some(key){
                    state.items=group(pins,windows,&links,pref.running,&state.items);
                    state.icons.retain(&state.items.iter().map(|r|r.app.target.clone()).collect::<Vec<_>>());
                    live.window_key=Some(key);
                    state.badge_refresh=None;
                }
            }
            if pins_changed || pref.running != live.running {
                pins.clone_into(&mut live.pins);
                live.running = pref.running;
                live.sampled = None;
                live.window_key=None;
                state.badge_refresh=None;
                state.items = group(pins, vec![], &Links::new(), false, &[]);
                state.offset = 0;
            }
        }

        let delay = if changed {
            Duration::from_millis(180)
        } else {
            Duration::from_millis(1350)
        };
        if live.sampled.is_none_or(|last| last.elapsed()>=delay && (changed || !in_transition || last.elapsed()>=Duration::from_secs(2))) {
            state.status.network=env.network;
            state.status.language=if pref.system && pref.buttons[5]{crate::input::State::identity().map(|s|s.layout&1023)}else{None};
            let links = pins
                .iter()
                .filter(|p| {
                    p.target
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                })
                .map(|p| p.target.clone())
                .collect();
            if live.tx.try_send(Job::Sample(links, pref.system && pref.buttons[11])).is_ok() {
                live.sampled = Some(Instant::now());
            }
        }
        // Resolve unread message sources at most eight times a second.
        // Never rescan every notification for each spring frame.
        if !show_badges || self.desk.inbox.is_empty(){
            state.badges.clear();
            state.status.notices=0;
            state.badge_refresh=None;
        }else if state.badge_refresh.is_none_or(|t|t.elapsed()>=Duration::from_millis(125))
            || state.badges.len()!=state.items.len(){
            state.badge_refresh=Some(Instant::now());
            state.badges.clear();
            state.badges.resize(state.items.len(),0);
            state.status.notices=0;
            for msg in self.desk.inbox.iter().filter(|m| m.unread && !m.quiet) {
                state.status.notices+=1;
                let crate::capsule_desk::Target::Windows {
                    app_id,
                    client,
                    unread,
                    ..
                } = &msg.target
                else {
                    continue;
                };
                let source = (*client)
                    .or_else(|| unread.map(|u| u.source))
                    .or_else(|| crate::messenger::Messenger::from_notification_id(app_id));
                let Some(source) = source else { continue };
                if let Some(index) = state.items.iter().position(|r| {
                    let bin = r.windows.first().map_or(&r.app.target, |w| &w.path);
                    bin.file_name().is_some_and(|name| {
                        source
                            .adapter()
                            .process_names
                            .iter()
                            .any(|x| name.eq_ignore_ascii_case(x))
                    }) || (r
                        .app
                        .target
                        .extension()
                        .is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
                        && source
                            .adapter()
                            .display_names
                            .iter()
                            .any(|name| r.app.label.eq_ignore_ascii_case(name)))
                }) {
                    state.badges[index] = state.badges[index].saturating_add(1);
                }
            }
        }
        let scale = d.scale(ctx.zoom_factor()).max(0.5);
        let available = (d.work.right - d.work.left) as f32 / scale - 24.;
        if available < 208. {
            state.live = None;
            return None;
        }
        let mut layout = Layout::with_power(pref, state.items.len(), available, env.battery.is_some());
        layout.liquid = look.skin == crate::model::Skin::Liquid && !look.festival;
        let bottom = self.settings.dock != crate::model::Dock::Bottom;
        look.dock = if bottom { crate::model::Dock::Bottom } else { crate::model::Dock::Top };
        let baseline = if bottom {
            d.work.bottom.min(d.bottom_edge())
        } else {
            d.work.top
        };
        let mid = d.work.left + (d.work.right - d.work.left) / 2;
        let now = Instant::now();
        let half = (layout.width * scale / 2.).round() as i32;
        let depth = ((layout.height + layout.gap) * scale).round() as i32;
        let edge = (layout.gap * scale).round() as i32;
        let area = if bottom {
            [mid - half, baseline - depth, mid + half, baseline - edge]
        } else {
            [mid - half, baseline + edge, mid + half, baseline + depth]
        };
        let smart = pref.hidden || (pref.smart && !pref.fold);
        let covered = if smart && !pref.hidden {
            if changed
                || live.checked.is_none_or(|(at, last, _)| {
                    last != area || at.elapsed() >= Duration::from_millis(220)
                })
            {
                live.checked = Some((now, area, native::occupied(area)));
            }
            live.checked.is_some_and(|(_, _, hit)| hit)
        } else {
            live.checked = None;
            false
        };
        let cursor = native::cursor();
        let pointer = cursor.map(|(x, y)| {
            (
                (x - mid).abs() as f32 / scale,
                if bottom {
                    (baseline - y) as f32 / scale
                } else {
                    (y - baseline) as f32 / scale
                },
            )
        });
        if !layout.system && live.panel.menu.is_none() {
            live.panel.close();
        }
        if !pref.native_dock || [6,12,14].iter().all(|i|layout.keys[*i]==0.){live.quick.close();}
        state.stack_open=live.fly.open || live.quick.open;
        let engaged = state.stack_open || state.drag.is_some() || live.panel.open || live.windows.open();
        let over_frame = cursor.is_some_and(|(px, py)| {
            live.placement.zip(live.region).is_some_and(|((x,y,..),[l,t,r,b])| {
                (x+l..x+r).contains(&px) && (y+t..y+b).contains(&py)
            })
        });
        let over_lift=cursor.is_some_and(|(px,py)|live.placement.is_some_and(|(x,y,..)|{
            live.spill.iter().enumerate().any(|(index,area)| index!=1 && area.is_some_and(|[l,t,r,b]|
                (x+l..x+r).contains(&px) && (y+t..y+b).contains(&py)))
        }));
        let active = over_frame || over_lift || pointer.is_some_and(|(dx, dist)| {
            dx < layout.width / 2. + 6. && (-3.0..=layout.height + 16.).contains(&dist)
        });
        let at_edge = pointer
            .is_some_and(|(dx, dist)| dx < layout.width / 2. && (-2.0..=6.0).contains(&dist));
        let hidden = live.dodge.hide(now, pref.hidden || covered, at_edge, active, engaged);
        if !pref.fold
            || engaged
            || (active
                && (over_frame || over_lift || live.entered.elapsed().as_secs_f32() <= 0.68
                    || pointer.is_some_and(|(dx, d)| dx < 50. && d < 27.)))
        {
            live.entered = now;
        }
        let folded = pref.fold && live.entered.elapsed().as_secs_f32() > 0.68;
        ctx.request_repaint_after(Duration::from_millis(
            if active && !hidden && !folded && crate::bar_layout::animations_enabled() {
                32
            } else if hidden || folded || live.dodge.waiting() {
                48
            } else if smart || pref.fold {
                135
            } else {
                820
            },
        ));
        let expanded = !(folded || hidden);
        let motion = crate::bar_layout::animations_enabled() && ctx.style().animation_time > 0.;
        let t = live.spring.advance(ctx, expanded, hidden, motion);
        let closed = !expanded && t == 0.;
        if closed && hidden {
            // Omitting the child viewport removes its HWND and input surface.
            live.windows.close();
            live.placement = None;
            live.surface = Default::default();
            live.hwnd = 0;
            live.region = None;
            return None;
        }
        let raised = !smart || ((pref.hidden || covered) && !hidden);
        state.reveal = t;
        // Clip a stable native envelope instead of reallocating the swapchain
        // on every spring frame. Only the rounded visible region accepts input.
        let room = motion::Stretch::room(layout, available);
        let focus = cursor.filter(|_| expanded && state.drag.is_none() && (over_frame || over_lift)).map(|(px,_)| (px-mid) as f32 / scale + layout.width * 0.5);
        layout.stretch = live.hover.advance(ctx, layout, focus, engaged && state.drag.is_none(), motion);
        // Keep the backing surface and the input coordinate system fixed even
        // at rest. Only the clip shrinks to the 68 x 12 folded handle.
        let size=vec2(layout.width,layout.height)+room;
        let (w, h) = (
            (size.x * scale).round() as i32,
            (size.y * scale).round() as i32,
        );
        let x = mid - w / 2;
        let inset = (layout.gap * scale).round() as i32;
        let y = if bottom {
            baseline - h - inset
        } else {
            baseline + inset
        };
        let key = (x, y, w, h, self.settings.exclude_from_capture, raised);
        let viewport = egui::ViewportBuilder::default()
            .with_title(&title)
            .with_taskbar(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_active(false)
            .with_visible(false)
            .with_inner_size(size)
            .with_position([x as f32 / scale, y as f32 / scale]);
        let id = egui::ViewportId::from_hash_of(("jino-floating-dock",&suffix));
        let mut action = None;
        let mut close = false;
        let mut dock = [x, y, w, h];
        state.top_edge=!bottom;
        state.preview_open=live.windows.open() || live.panel.open || state.stack_open;
        state.hover_app = None;
        state.lift_rect=None;
        state.name_rect=None;
        ctx.show_viewport_immediate(id, viewport, |child, _| {
            if child.viewport_id() != id {
                return;
            }
            close = child.input(|i| i.viewport().close_requested());
            let live = state.live.as_mut().unwrap();
            if live.placement != Some(key) {
                let Some(handle) = native::place(&title,x, y, w, h, key.4, raised, None) else {
                    child.request_repaint_after(Duration::from_millis(150));
                    return;
                };
                live.hwnd = handle;
                live.placement = Some(key);
                live.region = Some([0, 0, w, h]);
                child.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(child, |ui| {
                    let canvas = ui.max_rect();
                    let b = canvas;
                    if b.width() + 1.5 < size.x || b.height() + 1.5 < size.y {
                        child.request_repaint();
                        return;
                    }
                    // Keep hover continuous across the curved ends and the gaps.
                    // Only real egui responses dispatch commands.
                    state.local_pointer=cursor.map(|(px,py)| b.min+vec2((px-x) as f32,(py-y) as f32)/scale)
                        .filter(|p|b.contains(*p));
                    let b = layout.stretch.rect(canvas, layout, bottom);
                    let handle = motion::visible(canvas,b,t,bottom);
                    if motion && t != (if expanded {1.} else {0.}) {
                        child.request_repaint();
                        child.request_repaint_of(egui::ViewportId::ROOT);
                    }
                    let bounds = motion::pixels(handle, canvas, w, h);
                    dock = [x + bounds[0], y + bounds[1], bounds[2]-bounds[0], bounds[3]-bounds[1]];
                    let mut surface=look.with_expansion(t);
                    if motion && expanded && t>=0.99 && !look.festival
                        && crate::settings_theme::windows_colors(ui.ctx()).contrast.is_none() {
                        surface.contour=state.profile(ui,layout);
                    } else {state.wave=None;}
                    let live = state.live.as_mut().unwrap();
                    let look = live.surface.sync(
                        ui,
                        handle,
                        gpu,
                        live.hwnd,
                        bounds,
                        (bounds[3] - bounds[1]) as f32 * 0.5,
                        surface,
                        key.4,
                    );
                    let colors = view::paint_capsule(ui, handle, look);
                    crate::visual::emission::configure(child, particles && motion && expanded && t >= 0.99);
                    if folded && ui.rect_contains_pointer(handle) {
                        live.entered = Instant::now();
                        child.request_repaint();
                        child.request_repaint_of(egui::ViewportId::ROOT);
                    }
                    action=state.draw_transition(ui,b,handle,layout,colors,foreground,&clock,timer,expanded);
                    let live=state.live.as_mut().unwrap();
                    let mut ext=[None;14];
                    ext[0]=state.lift_rect;
                    ext[1]=state.name_rect;
                    motion::cover(look.contour,handle,&mut ext[2..]);
                    let spill=ext.map(|rect|rect.map(|r|motion::pixels(r.intersect(canvas),canvas,w,h)));
                    if (live.region!=Some(bounds) || live.spill!=spill) && native::clip(live.hwnd,bounds,spill) {
                        live.region=Some(bounds);
                        live.spill=spill;
                    }
                });
        });
        if close {
            self.settings.dabai.taskbar.enabled = false;
            self.settings.save();
            ctx.request_repaint();
            return None;
        }
        let live = state.live.as_mut()?;
        if action.is_some() && action != Some(Action::Tray) {
            live.panel.close();
        }
        if action.is_some() || live.panel.open || state.stack_open || state.drag.is_some() || !expanded || t < 0.99 {
            live.windows.close();
        } else {
            let target = state.hover_app.map(|(idx, rect)| (idx, x + (rect.center().x * scale).round() as i32));
            if let Some(selected) = live.windows.show(
                &suffix,
                ctx, &state.items, target, dock, bottom, scale, d.work, key.4, look, gpu,
            ) {
                if !native::activate(&selected, false) {
                    live.sampled = None;
                    self.say(crate::tr!("窗口已变化，请重试", "Window unavailable. Try again."));
                }
                return None;
            }
        }
        if live.panel.open {
            let anchor = dock[0] + (layout.stretch.local(layout.keys[4]) * scale).round() as i32;
            if let Some(entry) = live
                .panel
                .show(&suffix,ctx, anchor, dock[1], dock[3], bottom, scale, d.work, key.4, look, gpu)
            {
                match entry {
                    tray::Entry::Command(target,choice)=>{
                        use tray::Choice;
                        let i=state.items.iter().position(|row|row.app.target==target)?;
                        let row=&state.items[i];
                        match choice {
                            Choice::Jump=>{
                                if live.tx.try_send(Job::Jump(row.app.clone())).is_err(){self.say(crate::tr!("系统正忙","System busy"));}
                            }
                            Choice::Launch=>return Some(Cmd::Open(target)),
                            Choice::Admin|Choice::Properties=>{
                                if !native::app_verb(&target,choice==Choice::Admin){self.say(crate::tr!("操作取消或不可用","Cancelled or unavailable"));}
                            }
                            Choice::Close=>{for w in &row.windows {native::request_close(w);}live.sampled=None;}
                            Choice::Pin|Choice::Unpin=>{
                                let apps=self.settings.dabai.taskbar.apps();
                                if choice==Choice::Pin && !apps.iter().any(|a|a.target==target){state.editor.add(apps,vec![target]);}
                                else if choice==Choice::Unpin {apps.retain(|a|a.target!=target);}
                                self.settings.save();
                            }
                        }
                    }
                    tray::Entry::Button(name, _) => {
                        if live.tx.try_send(Job::Invoke(name)).is_err() {
                            self.say(crate::tr!("托盘正忙，请重试", "Tray busy. Try again."));
                        }
                    }
                    tray::Entry::Recent(app,file)=>{
                        if !pref.jump_lists{return None;}
                        if file.is_dir(){return Some(Cmd::Open(file));}
                        if !native::open_documents(&app,&[file]){self.say(crate::tr!("此项目已移动或应用不支持直接打开","Item moved or unavailable"));}
                    }
                    tray::Entry::Window(win) => {
                        if !native::activate(&win, false) {
                            self.say(crate::tr!(
                                "窗口已变化，请重试",
                                "Window unavailable. Try again."
                            ));
                        }
                    }
                }
                return None;
            }
        }
        if live.quick.open && action.is_none(){
            use crate::control_page::dock_sheet::Pick;
            let anchor=dock[0]+((layout.width-layout.right*0.5)*scale).round() as i32;
            let pick=live.quick.show(&suffix,ctx,anchor,dock,bottom,scale,d.work,key.4,look,gpu,particles,
                &mut self.dabai.controls,&self.displays,self.settings.dabai.brightness_target.as_deref(),
                env,self.music_artwork.as_ref().map(|(img,tex)|(img.size,tex.id())));
            match pick? {
                Pick::Command(cmd)=>return Some(cmd),
                Pick::Music=>self.show_page(crate::app::MUSIC_PAGE),
                Pick::Settings=>{self.settings_tab=crate::extras::SETTINGS_TAB_DOCK;self.open_settings();}
                Pick::Order(order)=>{self.settings.dabai.taskbar.quick_order=order;self.settings.save();}
                Pick::Power(mode)=>if !quick::perform(mode){self.say(crate::tr!("系统未能执行此操作","Windows could not complete the action"));},
            }
            return None;
        }
        if live.fly.open && action.is_none(){
            let index=if live.fly.notices{8}else{3};
            let anchor=dock[0]+(layout.stretch.local(layout.keys[index])*scale).round() as i32;
            if let Some(pick)=live.fly.show(&suffix,ctx,anchor,dock,bottom,scale,d.work,key.4,look,gpu,pref,&self.desk,self.settings.notifications) {
                match pick {
                    flyout::Pick::File(path,middle)=>{
                        if middle && path.is_dir(){
                            if let Some(root)=std::env::var_os("SystemRoot"){
                                if std::process::Command::new(PathBuf::from(root).join("explorer.exe")).arg("/n,").arg(&path).spawn().is_ok(){return None;}
                            }
                        }
                        return Some(Cmd::Open(path));
                    }
                    flyout::Pick::Message(id)=>{self.open_dock_controls();self.choose_tab(&crate::dabai::Tab::Messages);self.desk.select_message(id);}
                    flyout::Pick::Settings=>{self.settings_tab=crate::extras::SETTINGS_TAB_DOCK;self.open_settings();}
                    flyout::Pick::Read=>self.desk.read_all_messages(),
                    flyout::Pick::Windows=>{let _=native::shortcut(native::ShellKey::Notifications);}
                }
            }
            return None;
        }
        let action = action?;
        if !matches!(action,Action::Files|Action::Notifications){live.fly.open=false;}

        ctx.request_repaint();
        if pref.native_dock && matches!(action,Action::Network|Action::Volume|Action::Performance) {
            live.quick.toggle(pref.quick_order);
            return None;
        }
        live.quick.close();
        if matches!(action,Action::Start|Action::Search) {
            let launch=&mut self.dabai.search;
            match action{Action::Start=>launch.start_panel(),_=>launch.request()}
            launch.dock_at(d.work,scale,bottom);
            return None;
        }
        match action {
            Action::Files|Action::Notifications=>live.fly.toggle(action==Action::Notifications),
            Action::PlayerVolume(n)=>return Some(Cmd::MusicVolume(crate::smtc::Transport::SetVolume(n),env.media.source.clone())),
            Action::Performance=>self.open_dock_controls(),
            Action::SetVolume(v)=>return Some(Cmd::SetVolume(v)),
            Action::Drop(i,files)=>{
                let row=state.items.get(i)?;
                if !native::open_documents(&row.app.target,&files) {self.say(crate::tr!("请拖到可打开文件的应用上","Drop onto a compatible application"));}
            }
            Action::Music=>self.show_page(crate::app::MUSIC_PAGE),
            Action::Menu(i)=>{
                let row=state.items.get(i)?;
                live.panel.context(row,pref.jump_lists,native::cursor().map_or(mid,|v|v.0));
                if pref.jump_lists{let _=live.tx.try_send(Job::Documents(row.app.target.clone(),row.windows.first().cloned()));}
            }
            Action::Network => return Some(Cmd::Open("ms-availablenetworks:".into())),
            Action::Calendar => self.show_page(CALENDAR_PAGE),
            Action::Search => self.dabai.search.request(),
            Action::Start=>self.dabai.search.start_panel(),
            Action::Desktop | Action::Tasks | Action::Input => {
                let key = match action {

                    Action::Tasks => native::ShellKey::Tasks,
                    Action::Input => native::ShellKey::Input,

                    _ => native::ShellKey::Desktop,
                };
                if !native::shortcut(key) {
                    self.say(crate::tr!(
                        "请松开组合键后再试",
                        "Release modifier keys and try again"
                    ));
                }
            }
            Action::Tray | Action::Microphone => {
                let job = if action == Action::Tray {
                    if live.panel.open {
                        live.panel.close();
                        return None;
                    }
                    live.panel.begin();
                    Job::Tray
                } else {
                    Job::Microphone
                };
                if live.tx.try_send(job).is_err() {
                    live.panel.close();
                    self.say(crate::tr!(
                        "系统正忙，请稍后再试",
                        "System busy. Try again shortly."
                    ));
                }
            }
            Action::Power => return Some(Cmd::Open("ms-settings:powersleep".into())),
            Action::Volume => {
                return Some(if state.status.volume.is_some() {
                    Cmd::ToggleMute
                } else {
                    Cmd::Open("ms-settings:sound".into())
                })
            }
            Action::Time => self.show_page(if timer { FOCUS_PAGE } else { CALENDAR_PAGE }),
            Action::Settings => {
                self.settings_tab = crate::extras::SETTINGS_TAB_DOCK;
                self.open_settings();
            }
            Action::Launch(i) => {
                let row = state.items.get(i)?;
                let count = row.windows.len();
                if count == 0 {
                    return Some(Cmd::Open(row.app.target.clone()));
                }
                let current = row.windows.iter().position(|w| w.handle == foreground);
                let next = current.map_or(0, |j| (j + 1) % count);
                if !native::activate(&row.windows[next], count == 1 && current.is_some()) {
                    state.live.as_mut()?.sampled = None;
                    self.say(crate::tr!(
                        "暂时无法切换窗口",
                        "Cannot switch to this window"
                    ));
                }
            }

            Action::Move(a, b) => {
                let apps = self.settings.dabai.taskbar.apps();
                if a != b && a < apps.len() && b < apps.len() {
                    let app = apps.remove(a);
                    apps.insert(b, app);
                    // Preserve running windows, badges and page while committing once.
                    let state=&mut self.dabai.taskbar;
                    if state.items.len()>=apps.len() {
                        let item=state.items.remove(a);
                        state.items.insert(b,item);
                        for (idx,item) in state.items[..apps.len()].iter_mut().enumerate(){item.pin=Some(idx);}
                        if state.badges.len()>=apps.len(){
                            let badge=state.badges.remove(a);
                            state.badges.insert(b,badge);
                        }
                        if let Some(live)=&mut state.live {
                            live.pins.clone_from(apps);
                            live.window_key=None;
                        }
                    }
                    self.settings.save();
                }
            }
        }
        None
    }
}

fn clock_text(time: &str, twelve: bool) -> String {
    let Some(value) = time.get(..5).filter(|s| s.is_ascii()) else {
        return "--:--".into();
    };
    if twelve {
        if let Some(h) = value.get(..2).and_then(|s| s.parse::<u8>().ok()) {
            return format!("{}{}", (h as u16 + 11) % 12 + 1, &value[2..]);
        }
    }
    value.into()
}

use crate::app::Capsule as Look;
#[derive(Clone, Copy)]
struct Layout {
    stretch: motion::Stretch,
    width: f32,
    height: f32,
    pitch: f32,
    slots: usize,
    clock: bool,
    overflow: bool,
    zoom: f32,
    left: f32,
    right: f32,
    system: bool,
    keys:[f32;15],
    clock_x:f32,
    liquid:bool,
    native_dock:bool,
    glass_tiles:bool,
    magnify:bool,
    gap:f32,
}
impl Layout {
    #[cfg(test)]
    fn new(pref: &Preferences, count: usize, available: f32) -> Self {
        Self::with_power(pref, count, available, false)
    }
    fn gain(self) -> f32 { if self.liquid {0.46} else {0.65} }
    fn with_power(pref: &Preferences, count: usize, available: f32, power: bool) -> Self {
        let (height,gap)=metrics(available+24.);
        let zoom=(height/60.*pref.size.clamp(80,140) as f32/100.).min(available/208.);
        let budget=available/zoom;
        let mut enabled=[false;15];
        let clock=pref.clock && budget>=if count==0{116.}else{226.};
        let native=pref.native_dock;
        let clock_width=if native {70.}else{96.};
        let reserve=if native {6.}else{0.};
        let mut free=budget-20.-reserve-if count>0 {90.}else{0.}-if clock{clock_width}else{0.};
        if pref.system {
            // Slot 1 was the grid launcher. Leave its saved bit unused so
            // existing users keep the mapping for Search and all later keys.
            for i in [0,2,4,3,5,6,7,8,9,10,11,12,13,14] {
                let w=Self::key_width(i,native);
                if pref.buttons[i] && (i!=13 || power) && free>=w {free-=w; enabled[i]=true;}
            }
        }
        let mut keys=[0.;15];
        let mut left=10.;
        for i in [0,2] {
            if enabled[i] { keys[i]=left+26.;left+=52.; }
        }
        let right=10.+reserve+(3..15).filter(|i|enabled[*i]).map(|i|Self::key_width(i,native)).sum::<f32>()+if clock{clock_width}else{0.};
        let room=budget-left-right;
        let preferred=if native {46.}else{48.}+pref.spacing.clamp(2,40) as f32;
        let pitch=if count==0{preferred}else{(room/count as f32).clamp(40.,preferred)};
        let overflow=count>32 || pitch*count as f32>room+0.001;
        let pager=if overflow {42.}else{0.};
        let slots=if overflow {((room-pager)/pitch).floor().clamp(1.,32.) as usize}else{count};
        let end=left+slots as f32*pitch+pager;
        let mut x=end+reserve;
        let mut clock_x=0.;
        for i in if native {[9,11,3,4,5,6,7,14,12,13,8,10]}else{[9,11,12,13,14,3,4,5,6,7,8,10]} {
            if i==8 && clock {clock_x=x+clock_width*0.5;x+=clock_width;}
            if enabled[i]{let w=Self::key_width(i,native);keys[i]=x+w*0.5;x+=w;}
        }
        Self {stretch: Default::default(),width:(end+right)*zoom,height:60.*zoom,pitch:pitch*zoom,
            zoom,slots,clock,overflow,left:left*zoom,right:right*zoom,system:enabled[4],
            keys:keys.map(|x|x*zoom),clock_x:clock_x*zoom,native_dock:native,glass_tiles:pref.glass_tiles,magnify:pref.magnify,liquid:false,gap:gap*pref.size.clamp(80,140) as f32/100.}
    }
    fn fit(mut self,area:egui::Vec2)->Self{
        let ratio=(area.x/self.width).min(area.y/self.height).clamp(0.01,1.);
        for v in [&mut self.width,&mut self.height,&mut self.left,&mut self.right,&mut self.zoom,&mut self.pitch,&mut self.clock_x,&mut self.gap]{
            *v*=ratio;
        }
        self.keys=self.keys.map(|x|x*ratio);
        self
    }
    fn key_width(i:usize,native:bool)->f32 {match i{13=>72.,10=>18.,12|14 if native=>28.,_=>52.}}
    fn icon(self)->f32 {
        if self.native_dock {(46.*self.zoom).min(self.pitch-4.*self.zoom)}else{34.*self.zoom}
    }
}
impl Runtime {
    fn draw_transition(&mut self,ui:&mut Ui,b:Rect,handle:Rect,layout:Layout,colors:(Color32,Color32),
                       foreground:isize,clock:&str,timer:bool,expanded:bool)->Option<Action>{
        let t=self.reveal;
        if expanded && t>=0.99 {
            return self.draw(ui,b,layout,colors,foreground,clock,timer,true);
        }
        // The outer transform follows the capsule. Each icon enters in turn
        // while hit targets stay dormant until the layout is stable.
        let k = ((t - 0.16) / 0.74).clamp(0., 1.);
        let alpha = k * k * (3. - 2. * k);
        let center = handle.center();
        if alpha < 1. {
            let width=22.*(1.-alpha);
            ui.painter().rect_filled(Rect::from_center_size(center,vec2(width,2.5)),1.25,crate::paint::alpha(colors.1,1.-alpha));
        }
        if alpha > 0. {
            let scale=(handle.width()/b.width()).min(handle.height()/b.height()).min(1.);
            let u=((t-0.86)/0.13).clamp(0.,1.);
            let s=scale+(1.-scale)*u*u*(3.-2.*u);
            let transform = egui::emath::TSTransform::new(
                center.to_vec2() - b.center().to_vec2() * s,
                s,
            );
            ui.with_visual_transform(transform, |ui| {
                ui.set_opacity(alpha);
                self.draw(ui, b, layout, colors, foreground, clock, timer, false);
            });
        }
        None
    }
}

fn metrics(width:f32)->(f32,f32) {
    if width<1280.{(52.,8.)}else if width<1680.{(60.,12.)}
    else if width<2400.{(64.,12.)}else{(68.,16.)}
}
#[cfg(test)]
mod scale_tests {
    #[test]
    fn dock_adaptive_dimensions() {
        for (width,h,g) in [(1024.,52.,8.),(1440.,60.,12.),(1920.,64.,12.),(2560.,68.,16.)] {
            assert_eq!(super::metrics(width),(h,g));
        }

    }
}

#[cfg(test)]
mod tests;

#[cfg(all(windows,test))]
mod native_tests;
