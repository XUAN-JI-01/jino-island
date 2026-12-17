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
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod preview;
#[cfg(all(windows, feature = "sdk-material"))]
type Gpu<'a> = Option<&'a eframe::egui_wgpu::RenderState>;
#[cfg(all(windows, not(feature = "sdk-material")))]
type Gpu<'a> = Option<&'a ()>;
mod view;
pub(crate) use view::screen_options;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Preferences {
    pub enabled: bool,
    pub running: bool,
    pub fold: bool,
    pub size: u32,
    // Missing in old profiles. An empty list is an explicit user choice.
    pub pins: Option<Vec<Shortcut>>,
    pub clock: bool,
    pub smart: bool,
    pub system: bool,
    pub buttons:[bool;15],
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
            enabled: false,
            running: true,
            fold: false,
            size: 100,
            pins: None,
            clock: true,
            smart: true,
            system: true,
            buttons:[true,true,true,true,true,true,true,true,true,false,false,false,false,false,false],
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

#[derive(Clone, Debug, PartialEq)]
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
    editor: crate::island_home::ShortcutEditor,
    status: Status,
    reveal: f32,
    local_pointer:Option<egui::Pos2>,
    hover_app: Option<(usize, Rect)>,
    badges: Vec<u16>,
    preview_loaded: bool,
    items: Vec<Item>,
    offset: usize,
    drag: Option<usize>,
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
}
#[cfg(windows)]
enum Job {
    Sample(Vec<PathBuf>, bool),
    Microphone,
    Tray,
    Invoke(String),
    Jump(Shortcut),
}
#[cfg(windows)]
enum Reply {
    Windows(Vec<Window>, Links, Option<bool>),
    Mute(Option<bool>),
    Tray(Vec<tray::Entry>),
    Invoked(bool),
    Jumped(bool),
}
#[cfg(windows)]
struct Live {
    tx: std::sync::mpsc::SyncSender<Job>,
    rx: std::sync::mpsc::Receiver<Reply>,
    region: Option<[i32; 4]>,
    hwnd: isize,
    panel: tray::Panel,
    windows: preview::Preview,
    surface: tray::Surface,
    checked: Option<(Instant, [i32; 4], bool)>,
    dodge: motion::Dodge,
    spring: motion::Spring,
    hover: motion::Hover,
    sampled: Option<Instant>,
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
                let mut targets = Links::new();
                while let Ok(job) = jobs.recv() {
                    let result = match job {
                        Job::Sample(paths, system) => {
                            if paths != last {
                                targets = native::links(&paths);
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
            entered: Instant::now(),
            placement: None,
            hwnd: 0,
            panel: Default::default(),
            windows: Default::default(),
            surface: Default::default(),
            region: None,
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
    Launchpad,Files,Performance,Music,Menu(usize),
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
        let dark = self.settings.settings_theme.dark(self.dabai.colors.dark);
        let festival = self.new_year();
        let classic = self.effective_skin() == crate::model::Skin::Classic;
        let liquid = self.effective_skin() == crate::model::Skin::Liquid;
        let look = Look {
            dark,
            festival,
            classic,
            liquid,
        };
        let timer = self.module_on(FOCUS_PAGE) && self.pomo.running;
        let clock = if timer {
            let s = self.pomo.remaining.ceil().max(0.) as u32;
            format!("{:02}:{:02}", s / 60, s % 60)
        } else {
            clock_text(&env.clock, self.settings.clock_12h)
        };
        let state = &mut self.dabai.taskbar;
        if state.status.date != env.today {
            state.status.date.clone_from(&env.today);
        }
        state.status.volume = env.volume;
        state.status.playing=env.media.playing;
        state.status.battery = env.battery;
        state.status.charging = env.charging;
        if state.live.is_none() {
            state.live = Live::start(ctx);
        }
        let live = state.live.as_mut()?;
        let foreground = native::foreground();
        let changed = live.active != foreground;
        live.active = foreground;
        if state.drag.is_none() || pins != &live.pins {
            if pins != &live.pins {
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
                state.items = group(pins, windows, &links, pref.running, &state.items);
                state.icons.retain(
                    &state
                        .items
                        .iter()
                        .map(|r| r.app.target.clone())
                        .collect::<Vec<_>>(),
                );
            }
            if pins != &live.pins || pref.running != live.running {
                pins.clone_into(&mut live.pins);
                live.running = pref.running;
                live.sampled = None;
                state.items = group(pins, vec![], &Links::new(), false, &[]);
                state.offset = 0;
            }
        }

        let delay = if changed {
            Duration::from_millis(180)
        } else {
            Duration::from_millis(1350)
        };
        if live.sampled.is_none_or(|last| last.elapsed() >= delay) {
            state.status.network=env.network;
            state.status.language=crate::input::State::identity().map(|s|s.layout&1023);
            let links = pins
                .iter()
                .filter(|p| {
                    p.target
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                })
                .map(|p| p.target.clone())
                .collect();
            if live.tx.try_send(Job::Sample(links, pref.system)).is_ok() {
                live.sampled = Some(Instant::now());
            }
        }
        state.badges.clear();
        state.badges.resize(state.items.len(), 0);
        if self.settings.notifications && self.settings.dabai.unread_light {
            for msg in self.desk.inbox.iter().filter(|m| m.unread && !m.quiet) {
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
        let bottom = self.settings.dock != crate::model::Dock::Bottom;
        let baseline = if bottom {
            d.work.bottom.min(d.bottom_edge())
        } else {
            d.work.top
        };
        let mid = d.work.left + (d.work.right - d.work.left) / 2;
        let now = Instant::now();
        let half = (layout.width * scale / 2.).round() as i32;
        let depth = ((layout.height + 9.) * scale).round() as i32;
        let edge = (9. * scale).round() as i32;
        let area = if bottom {
            [mid - half, baseline - depth, mid + half, baseline - edge]
        } else {
            [mid - half, baseline + edge, mid + half, baseline + depth]
        };
        let smart = pref.hidden || (pref.smart && !pref.fold);
        let covered = if smart {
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
        let engaged = state.drag.is_some() || live.panel.open || live.windows.open();
        let over_frame = cursor.is_some_and(|(px, py)| {
            live.placement.zip(live.region).is_some_and(|((x,y,..),[l,t,r,b])| {
                (x+l..x+r).contains(&px) && (y+t..y+b).contains(&py)
            })
        });
        let active = over_frame || pointer.is_some_and(|(dx, dist)| {
            dx < layout.width / 2. + 6. && (-3.0..=layout.height + 16.).contains(&dist)
        });
        let at_edge = pointer
            .is_some_and(|(dx, dist)| dx < layout.width / 2. && (-2.0..=6.0).contains(&dist));
        let hidden = live.dodge.hide(now, pref.hidden || covered, at_edge, active, engaged);
        if !pref.fold
            || engaged
            || (active
                && (live.entered.elapsed().as_secs_f32() <= 0.68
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
        let t = live.spring.advance(ctx, expanded, motion);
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
        let room = if motion { motion::Stretch::room(layout, available) } else { Vec2::ZERO };
        let focus = cursor.filter(|_| over_frame).map(|(px,_)| (px-mid) as f32 / scale + layout.width * 0.5);
        layout.stretch = live.hover.advance(ctx, layout, room, focus, engaged, motion && expanded && t >= 0.999);
        let size = if closed {
            vec2(68., 12.)
        } else {
            vec2(layout.width, layout.height) + room
        };
        let (w, h) = (
            (size.x * scale).round() as i32,
            (size.y * scale).round() as i32,
        );
        let x = mid - w / 2;
        let inset = (9. * scale).round() as i32;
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
        state.hover_app = None;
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
                    state.local_pointer=native::cursor().map(|(px,py)| b.min+vec2((px-x) as f32,(py-y) as f32)/scale)
                        .filter(|p|b.contains(*p));
                    let b = layout.stretch.rect(canvas, layout, bottom);
                    let handle = motion::bounds(b,t,bottom).intersect(canvas);
                    let bounds = motion::pixels(handle, canvas, w, h);
                    dock = [x + bounds[0], y + bounds[1], bounds[2]-bounds[0], bounds[3]-bounds[1]];
                    let live = state.live.as_mut().unwrap();
                    if live.region != Some(bounds) && native::clip(live.hwnd, bounds) {
                        live.region = Some(bounds);
                    }
                    let look = live.surface.sync(
                        ui,
                        handle,
                        gpu,
                        live.hwnd,
                        bounds,
                        (bounds[3] - bounds[1]) as f32 * 0.5,
                        look,
                        key.4,
                    );
                    let colors = view::paint_capsule(ui, handle, look);
                    if t < 0.999 {
                        if folded && ui.rect_contains_pointer(handle) {
                            live.entered = Instant::now();
                            child.request_repaint();
                        }
                        // Scale all icons together with the capsule; keep hit targets
                        // dormant while their rendered positions are changing.
                        let k = ((t - 0.18) / 0.68).clamp(0., 1.);
                        let alpha = k * k * (3. - 2. * k);
                        let center = handle.center();
                        if alpha < 1. {
                            let width=22.*(1.-alpha);
                            ui.painter().rect_filled(Rect::from_center_size(center,vec2(width,2.5)),1.25,crate::paint::alpha(colors.1,1.-alpha));
                        }
                        if alpha > 0. {
                            let s = (handle.width() / b.width()).min(handle.height() / b.height());
                            let transform = egui::emath::TSTransform::new(
                                center.to_vec2() - b.center().to_vec2() * s,
                                s,
                            );
                            ui.with_visual_transform(transform, |ui| {
                                ui.set_opacity(alpha);
                                state.draw(ui, b, layout, colors, foreground, &clock, timer, false);
                            });
                        }
                    } else {
                        action = state.draw(ui, b, layout, colors, foreground, &clock, timer, true);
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
        if action.is_some() || live.panel.open || state.drag.is_some() || t < 0.999 {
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
        let action = action?;

        ctx.request_repaint();
        match action {
            Action::Launchpad=>self.dabai.search.launchpad(),
            Action::Files=>self.show_page(crate::app::SHELF_PAGE),
            Action::Performance=>self.show_page(crate::app::PERFORMANCE_PAGE),
            Action::Music=>self.show_page(crate::app::MUSIC_PAGE),
            Action::Menu(i)=>{
                live.panel.context(state.items.get(i)?,pref.jump_lists,native::cursor().map_or(mid,|v|v.0));
            }
            Action::Network => return Some(Cmd::Open("ms-availablenetworks:".into())),
            Action::Calendar => self.show_page(CALENDAR_PAGE),
            Action::Search => self.dabai.search.request(),
            Action::Start | Action::Desktop | Action::Tasks | Action::Input | Action::Notifications => {
                let key = match action {
                    Action::Start => native::ShellKey::Start,
                    Action::Tasks => native::ShellKey::Tasks,
                    Action::Input => native::ShellKey::Input,
                    Action::Notifications => native::ShellKey::Notifications,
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

#[derive(Clone, Copy)]
struct Look {
    dark: bool,
    festival: bool,
    classic: bool,
    liquid: bool,
}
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
}
impl Layout {
    #[cfg(test)]
    fn new(pref: &Preferences, count: usize, available: f32) -> Self {
        Self::with_power(pref, count, available, false)
    }
    fn with_power(pref: &Preferences, count: usize, available: f32, power: bool) -> Self {
        let zoom = (pref.size.clamp(80,140) as f32 / 100.).min((available/208.).max(0.5));
        let available = available/zoom;
        let pitch = 43.;
        let height = 60.;
        let reserve = if count == 0 { 0. } else { pitch + 42. };
        let room = available - reserve;
        // Position, paint and hit-test from the same enabled set. Reserve
        // a complete app slot plus paging before admitting optional controls.
        let mut left=10.;
        let mut right=56.;
        let mut keys=[0.;15];
        let mut clock=pref.clock && room>=156.;
        if clock {right+=80.;}
        let mut enabled=[false;15];
        let width=|i|if i==13 {64.}else{32.};
        let mut free=room-left-right-10.;
        if pref.system {
            for i in [0,2,4,1,3,5,6,7,8,9,10,11,12,13,14] {
                if pref.buttons[i] && (i!=13 || power) && free>=width(i){
                    enabled[i]=true;free-=width(i);
                }
            }
        }
        for i in 0..3 {
            if enabled[i] {keys[i]=left+16.;left+=32.;}
        }
        left+=10.;
        for i in 3..15 {if enabled[i]{right+=width(i);}}
        if left+right>room && clock {clock=false;right-=80.;}
        let slots_for = |room: f32| (room / pitch).floor().clamp(1., 32.) as usize;
        let overflow = count > slots_for(available - left - right);
        let pager = if overflow { 42. } else { 0. };
        let slots = if overflow {
            slots_for(available - left - right - pager)
        } else {
            count
        };
        let total=left+right+pitch*slots as f32+pager;
        let mut x=total-right+10.;
        for i in [9,10,11,12,13,14,3,4,5,6,7,8]{
            if i==8 && clock {x+=80.;}
            if enabled[i] {keys[i]=x+width(i)*0.5;x+=width(i);}
        }
        Self {
            stretch: Default::default(),
            width: (left + right + pitch * slots as f32 + pager)*zoom,
            height: height*zoom,
            pitch: pitch*zoom,
            zoom,
            slots,
            clock,
            overflow,
            left:left*zoom,
            right:right*zoom,
            system:enabled[4],
            keys:keys.map(|x|x*zoom),
        }
    }
}

#[cfg(test)]
mod tests;
