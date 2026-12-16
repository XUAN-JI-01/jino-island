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
mod view;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Preferences {
    pub enabled: bool,
    pub running: bool,
    pub fold: bool,
    pub size: u8,
    pub clock: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: false,
            running: true,
            fold: false,
            size: 1,
            clock: true,
        }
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
    icons: crate::icons::Cache,
    preview_loaded: bool,
    items: Vec<Item>,
    offset: usize,
    drag: Option<usize>,
    confirm: Option<(PathBuf, Instant)>,
    #[cfg(windows)]
    live: Option<Live>,
}
#[cfg(windows)]
struct Live {
    tx: std::sync::mpsc::SyncSender<Vec<PathBuf>>,
    rx: std::sync::mpsc::Receiver<(Vec<Window>, Links)>,
    sampled: Option<Instant>,
    entered: Instant,
    placement: Option<(i32, i32, i32, i32, bool)>,
    active: isize,
    pins: Vec<Shortcut>,
    running: bool,
}
#[cfg(windows)]
impl Live {
    fn start(ctx: &egui::Context) -> Option<Self> {
        use std::sync::mpsc::sync_channel;
        let (tx, jobs) = sync_channel::<Vec<PathBuf>>(1);
        let (done, rx) = sync_channel(1);
        let root = ctx.clone();
        std::thread::Builder::new()
            .name("jino-task-windows".into())
            .spawn(move || {
                let mut last = vec![];
                let mut targets = Links::new();
                while let Ok(paths) = jobs.recv() {
                    if paths != last {
                        targets = native::links(&paths);
                        last = paths;
                    }
                    if done.send((native::scan(), targets.clone())).is_err() {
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
            active: 0,
            pins: vec![],
            running: false,
        })
    }
}

#[derive(Debug, PartialEq)]
enum Action {
    Home,
    Settings,
    Time,
    Launch(usize),
    Pin(usize),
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
        let pref = &self.settings.dabai.taskbar;
        let display = crate::display_layout::selected(&self.displays, &self.settings.display_id);
        if !pref.enabled
            || env.screen_locked
            || env.fullscreen_hidden
            || display.is_none()
            || crate::display_layout::hide_for_fullscreen(true, full, display.map(|d| d.bounds))
        {
            let preview =
                self.settings_open && self.settings_tab == crate::extras::SETTINGS_TAB_DOCK;
            if self.dabai.taskbar.live.is_some() || (!preview && self.dabai.taskbar.preview_loaded)
            {
                self.dabai.taskbar = Runtime::default();
            }
            return None;
        }
        let d = display?;
        let pins = &self.settings.dabai.home_apps;
        let dark = self.settings.settings_theme.dark(self.dabai.colors.dark);
        let festival = self.new_year();
        let classic = self.effective_skin() == crate::model::Skin::Classic;
        let timer = self.module_on(FOCUS_PAGE) && self.pomo.running;
        let clock = if timer {
            let s = self.pomo.remaining.ceil().max(0.) as u32;
            format!("{:02}:{:02}", s / 60, s % 60)
        } else {
            clock_text(&env.clock, self.settings.clock_12h)
        };
        let state = &mut self.dabai.taskbar;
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
            let incoming = live.rx.try_iter().last();
            if let Some((windows, links)) = incoming {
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
                live.pins.clone_from(pins);
                live.running = pref.running;
                live.sampled = None;
                state.items = group(pins, vec![], &Links::new(), false, &[]);
                state.offset = 0;
            }
        }
        if state
            .confirm
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_secs(4))
        {
            state.confirm = None;
        }
        let delay = if changed {
            Duration::from_millis(180)
        } else {
            Duration::from_millis(1350)
        };
        if live.sampled.is_none_or(|last| last.elapsed() >= delay) {
            let links = pins
                .iter()
                .filter(|p| {
                    p.target
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                })
                .map(|p| p.target.clone())
                .collect();
            if live.tx.try_send(links).is_ok() {
                live.sampled = Some(Instant::now());
            }
        }
        let scale = d.scale(ctx.zoom_factor()).max(0.5);
        let available = (d.work.right - d.work.left) as f32 / scale - 24.;
        if available < 208. {
            state.live = None;
            return None;
        }
        let layout = Layout::new(pref, state.items.len(), available);
        let bottom = self.settings.dock != crate::model::Dock::Bottom;
        let baseline = if bottom {
            d.work.bottom.min(d.bottom_edge())
        } else {
            d.work.top
        };
        let mid = d.work.left + (d.work.right - d.work.left) / 2;
        if !pref.fold
            || state.drag.is_some()
            || state.confirm.is_some()
            || native::cursor().is_some_and(|(x, y)| {
                let dist = if bottom { baseline - y } else { y - baseline };
                let half = if live.entered.elapsed().as_secs_f32() > 0.8 {
                    52.
                } else {
                    layout.width / 2. + 5.
                };
                dist >= 0
                    && dist as f32 <= (layout.height + 15.) * scale
                    && ((x - mid).abs() as f32) <= half * scale
            })
        {
            live.entered = Instant::now();
        }
        let folded = pref.fold && live.entered.elapsed().as_secs_f32() > 0.8;
        ctx.request_repaint_after(Duration::from_millis(if pref.fold {
            if folded {
                110
            } else {
                170
            }
        } else {
            850
        }));
        // Keep a stable native window during the transition. Only the
        // painted bounds change until the handle has fully settled.
        let t = ctx.animate_bool_with_time(
            egui::Id::new("dock-expanded"),
            !folded,
            if crate::bar_layout::animations_enabled() {
                0.18
            } else {
                0.
            },
        );
        let closed = folded && t <= 0.001;
        let size = if closed {
            vec2(68., 12.)
        } else {
            vec2(layout.width, layout.height)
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
        let key = (x, y, w, h, self.settings.exclude_from_capture);
        let viewport = egui::ViewportBuilder::default()
            .with_title("Jino · Dock")
            .with_taskbar(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_active(false)
            .with_visible(false)
            .with_always_on_top()
            .with_inner_size(size)
            .with_position([x as f32 / scale, y as f32 / scale]);
        let id = egui::ViewportId::from_hash_of("jino-floating-dock");
        let mut action = None;
        let mut close = false;
        ctx.show_viewport_immediate(id, viewport, |child, _| {
            if child.viewport_id() != id {
                return;
            }
            close = child.input(|i| i.viewport().close_requested());
            let live = state.live.as_mut().unwrap();
            if live.placement != Some(key) && native::place(x, y, w, h, key.4) {
                live.placement = Some(key);
                child.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(child, |ui| {
                    let b = ui.max_rect();
                    if b.width() + 1.5 < size.x || b.height() + 1.5 < size.y {
                        child.request_repaint();
                        return;
                    }
                    let look = Look {
                        dark,
                        festival,
                        classic,
                    };
                    if t < 0.999 {
                        let k = t * t * (3. - 2. * t);
                        let extent = vec2(68., 12.) * (1. - k) + b.size() * k;
                        let center = pos2(
                            b.center().x,
                            if bottom {
                                b.bottom() - extent.y * 0.5
                            } else {
                                b.top() + extent.y * 0.5
                            },
                        );
                        let handle = Rect::from_center_size(center, extent);
                        let (_, ink) = view::paint_capsule(ui, handle, look);
                        let eyes =
                            center + vec2((handle.left() + view::END_INSET - center.x) * k, 0.);
                        visual::eyes(ui.painter(), eyes, ink, 1.45 + k * 0.55);
                        if ui.rect_contains_pointer(handle) {
                            state.live.as_mut().unwrap().entered = Instant::now();
                            child.request_repaint();
                        }
                    } else {
                        action = state.draw(ui, b, layout, look, foreground, &clock, timer, true);
                    }
                });
        });
        if close {
            self.settings.dabai.taskbar.enabled = false;
            self.settings.save();
            ctx.request_repaint();
            return None;
        }
        let action = action?;
        if !matches!(action, Action::Pin(_)) {
            state.confirm = None;
        }
        ctx.request_repaint();
        match action {
            Action::Home => {
                if self.settings.dabai.home_enabled {
                    self.choose_tab(&crate::dabai::Tab::Home);
                    self.open = true;
                    self.forced_open_until = self.t + 4.;
                } else {
                    self.open_home_shortcut_settings();
                }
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
            Action::Pin(i) => {
                let row = state.items.get(i)?;
                if let Some(pin) = row.pin {
                    if !state.confirm.take().is_some_and(|(path, when)| {
                        path == row.app.target && when.elapsed() < Duration::from_secs(4)
                    }) {
                        state.confirm = Some((row.app.target.clone(), Instant::now()));
                        return None;
                    }
                    self.settings.dabai.home_apps.remove(pin);
                } else {
                    let target = row.app.target.clone();
                    self.add_home_shortcuts(vec![target]);
                }
                self.settings.save();
            }
            Action::Move(a, b) => {
                let apps = &mut self.settings.dabai.home_apps;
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
}
#[derive(Clone, Copy)]
struct Layout {
    width: f32,
    height: f32,
    pitch: f32,
    slots: usize,
    clock: bool,
    overflow: bool,
}
impl Layout {
    fn new(pref: &Preferences, count: usize, available: f32) -> Self {
        let pitch = [40., 48., 56.][pref.size.min(2) as usize];
        let clock = pref.clock && available >= 298.;
        let ends = if clock { 176. } else { 110. };
        // Keep even ultrawide displays within the icon cache's working set.
        let slots_for = |room: f32| (room / pitch).floor().clamp(1., 32.) as usize;
        let capacity = slots_for(available - ends);
        let overflow = count > capacity;
        let slots = if overflow {
            slots_for(available - ends - 42.)
        } else {
            count
        };
        let width = ends + pitch * slots as f32 + if overflow { 42. } else { 0. };
        Self {
            width,
            height: pitch + 14.,
            pitch,
            slots,
            clock,
            overflow,
        }
    }
}

#[cfg(test)]
mod tests;
