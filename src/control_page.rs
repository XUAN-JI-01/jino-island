//! Compact system controls. Device work is scheduled by visible, interactive frames only.
use crate::{
    app::{App, Cmd, Env},
    display_layout::Display,
    paint::{Card, H},
    theme::{self, W},
};
use eframe::egui::{self, Color32, WidgetInfo, WidgetType};
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};
// Both orientations use one surface and one split for the ink. Keep these
// colors together through palette mapping, including the light previews.
fn level_surface(c:&Card, rect:[f32;4], fraction:f32, vertical:bool, muted:bool, control:Option<egui::Id>, draw:impl Fn(&Card,Color32)){
    level_with_radius(c,rect,fraction,vertical,muted,control,None,draw)
}
fn level_with_radius(c:&Card, rect:[f32;4], fraction:f32, vertical:bool, muted:bool, control:Option<egui::Id>,sheet:Option<(f32,bool)>, draw:impl Fn(&Card,Color32)){
    use crate::visual::emission::level_white;
    let [x,y,w,h]=rect;
    let r=sheet.map_or(w.min(h)*0.5,|v|v.0);
    let pass=crate::skin_paint::shape_count(c.ui.ctx(),c.painter.layer_id());
    let f=fraction.clamp(0.,1.);
    // Source-over white keeps the same material on the home page and
    // control centre. Any colour under the frost comes from the actual scene.
    let light=sheet.map_or_else(||crate::settings_theme::light_controls(c.ui.ctx()),|v|v.1);
    c.fill(x,y,w,h,r,Color32::from_black_alpha(if sheet.is_some(){if light{50}else{0}}else if light{88}else if vertical{64}else{34}));
    c.fill(x,y,w,h,r,level_white(if sheet.is_some(){42}else if vertical{26}else{16}));
    c.stroke(x,y,w,h,r,0.70,level_white(35));
    let ink=if light{Color32::from_rgb(20,22,26)}else{Color32::WHITE};
    let state=control.and_then(|id|crate::visual::emission::slider_state(c,id,f));
    let held=control.is_some_and(|id|c.live && c.ui.ctx().read_response(id).is_some_and(|r|r.is_pointer_button_down_on()));
    let gain=state.as_ref().map_or(0.,|s|s.gain);
    let margin=r*(if sheet.is_some(){0.}else if vertical{0.215}else{0.225})*(1.-gain);
    let (iw,ih)=(w-2.*margin,h-2.*margin);
    let (lit,rest)=if vertical{
        let cut=if f<=0.{h}else if f>=1.{0.}else{margin+ih*(1.-f)};
        (c.clipped(x,y+cut,w,h-cut),c.clipped(x,y,w,cut))
    }else{
        let cut=if f<=0.{0.}else if f>=1.{w}else{margin+iw*f};
        (c.clipped(x,y,cut,h),c.clipped(x+cut,y,w-cut,h))
    };
    if f>0. {
        lit.fill(x+margin,y+margin,iw,ih,r-margin,level_white(if sheet.is_some(){if muted{82}else{194}}else if held && state.is_none(){86}else if muted{30}else{55}));
    }
    if let Some(state)=state {
        state.paint(c,c.rect(x,y,w,h),vertical,f);
    }
    if f>0. {draw(&lit,if gain>0.54 || light || (sheet.is_some() && !muted){Color32::from_rgb(20,22,26)}else{Color32::WHITE});}
    if f<1. {draw(&rest,ink);}
    crate::skin_paint::tone_since(c.ui.ctx(),c.painter.layer_id(),pass,|ink,_|ink);
}

mod brightness;
use brightness::{Brightness, BrightnessDevice, Screen};
mod proxy;

#[cfg(windows)]
#[path = "control_page/windows.rs"]
mod native;
#[cfg(not(windows))]
mod native {
    use super::*;
    pub(super) fn radios() -> [RadioState; 2] {
        [RadioState::Missing; 2]
    }
    pub(super) fn permission() {}
    pub(super) fn set_radio(_: (), _: usize, _: bool) -> Result<(), &'static str> {
        Err("请在 Windows 上使用无线电控制")
    }
    pub(super) fn brightness(_: &[Screen], _: Option<(&[String], u8)>) -> Reading<Vec<BrightnessDevice>> {
        Reading::new(Vec::new())
    }
}

const RADIO_POLL: Duration = Duration::from_secs(12);
const BRIGHTNESS_POLL: Duration = Duration::from_secs(25);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum RadioState {
    #[default]
    Pending,
    On,
    Off,
    Mixed,
    Locked,
    Missing,
    Unknown,
}
impl RadioState {
    fn target(self) -> Option<bool> {
        match self {
            Self::On => Some(false),
            Self::Off | Self::Mixed => Some(true),
            _ => None,
        }
    }
    fn text(self) -> &'static str {
        match self {
            Self::Pending => "读取中",
            Self::On => "开启",
            Self::Off => "关闭",
            Self::Mixed => "部分开启",
            Self::Locked => "硬件锁定",
            Self::Missing => "无设备",
            Self::Unknown => "不可用",
        }
    }
}

struct Reading<T> {
    value: T,
    error: Option<&'static str>,
}
impl<T> Reading<T> {
    fn new(value: T) -> Self {
        Self { value, error: None }
    }
}

/// Each device family owns one single-flight job. A slow monitor cannot block radio switches.
struct Worker<T> {
    value: T,
    task: Option<Receiver<Reading<T>>>,
    completed: Option<Instant>,
    error: Option<&'static str>,
    writing: bool,
}
impl<T: Default> Default for Worker<T> {
    fn default() -> Self {
        Self {
            value: T::default(),
            task: None,
            completed: None,
            error: None,
            writing: false,
        }
    }
}
impl<T: Send + 'static> Worker<T> {
    fn due(&self, interval: Duration) -> bool {
        self.task.is_none() && self.completed.is_none_or(|at| at.elapsed() >= interval)
    }
    fn run(&mut self, ctx: &egui::Context, writing: bool, work: impl FnOnce() -> Reading<T> + Send + 'static) {
        if self.writing || (self.task.is_some() && !writing) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.writing = writing;
        self.task = Some(rx);
        if std::thread::Builder::new()
            .name("island-control".into())
            .spawn(move || {
                let _ = tx.send(work());
                ctx.request_repaint();
            })
            .is_err()
        {
            self.task = None;
            self.writing = false;
            self.completed = Some(Instant::now());
            self.error = Some("系统正忙，请稍后再试");
        }
    }
    fn collect(&mut self) {
        let Some(rx) = &self.task else { return };
        match rx.try_recv() {
            Ok(report) => {
                self.value = report.value;
                self.error = report.error;
            }
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => self.error = Some("暂时无法读取系统状态"),
        }
        self.task = None;
        self.writing = false;
        self.completed = Some(Instant::now());
    }
}

pub(crate) struct State {
    radios: Worker<[RadioState; 2]>,
    brightness: Brightness,
    proxy: Worker<proxy::View>,
    proxy_preference: Option<proxy::Client>,
    switching_radio: Option<usize>,
    brightness_action: Option<crate::app::feedback::Action>,
    slider_preview: [Option<u8>; 2],
    menu:Option<Detail>,
    #[cfg(test)]
    fixture: bool,
}
impl Default for State {
    fn default() -> Self {
        #[cfg(all(windows, not(test)))]
        proxy::resume();
        Self {
            radios: Default::default(), brightness: Default::default(), proxy: Default::default(),
            proxy_preference: None, switching_radio: None, brightness_action:None, slider_preview: [None; 2],menu:None,
            #[cfg(test)] fixture: false,
        }
    }
}
impl State {
    #[cfg(test)]
    pub(crate) fn preview_menu(&mut self,proxy:bool) {
        self.menu=Some(if proxy{Detail::Proxy}else{Detail::Radio(0)});
    }
    #[cfg(test)]
    pub(crate) fn preview(wlan: bool, bluetooth: bool, devices: &[(&str, &str, Option<u8>, bool)], clash: bool) -> Self {
        let mut s = Self {
            fixture: true,
            ..Self::default()
        };
        s.radios.value = [wlan, bluetooth].map(|on| if on { RadioState::On } else { RadioState::Off });
        s.brightness.worker.value = devices.iter().map(|&(id, label, value, software)| BrightnessDevice {
            id: id.into(), label: label.into(), value, software, error: None,
        }).collect();
        if clash { s.proxy.value = proxy::View::preview(); }
        s
    }
    fn refresh_home(&mut self, ctx: &egui::Context, displays: &[Display]) {
        #[cfg(test)]
        if self.fixture {
            return;
        }
        self.radios.collect();
        if !self.radios.writing {
            self.switching_radio = None;
        }
        if self.brightness.refresh(ctx, displays) {
            self.slider_preview[1] = None;
        }
        if self.radios.due(RADIO_POLL) {
            self.radios.run(ctx, false, || Reading::new(native::radios()));
        }
        ctx.request_repaint_after(RADIO_POLL);
    }
    fn refresh(&mut self, ctx: &egui::Context, displays: &[Display]) {
        #[cfg(test)]
        if self.fixture {return;}
        self.refresh_home(ctx,displays);
        self.proxy.collect();
        if self.proxy.due(RADIO_POLL) {
            let preferred = self.proxy_preference;
            self.proxy.run(ctx, false, move || proxy::inspect(preferred, None));
        }
        ctx.request_repaint_after(RADIO_POLL);
    }
    fn radio(&mut self, ctx: &egui::Context, index: usize, on: bool) {
        #[cfg(test)]
        if self.fixture {
            self.radios.value[index] = if on { RadioState::On } else { RadioState::Off };
            return;
        }
        let permission = native::permission();
        self.switching_radio = Some(index);
        self.radios.run(ctx, true, move || {
            let mut error = native::set_radio(permission, index, on).err();
            let mut actual = native::radios();
            let desired = if on { RadioState::On } else { RadioState::Off };
            if error.is_none() && actual[index] != desired {
                // Hardware and policy can override an accepted async request. Confirm the observed state.
                for _ in 0..3 {
                    std::thread::sleep(Duration::from_millis(120));
                    actual = native::radios();
                    if actual[index] == desired {
                        break;
                    }
                }
                if actual[index] != desired {
                    error = Some("设备未确认切换，请检查硬件开关或系统设置");
                }
            }
            Reading { value: actual, error }
        });
    }
    fn set_brightness(&mut self, ctx: &egui::Context, target: Option<&str>, value: u8) {
        let value = value.clamp(self.brightness.minimum(target), 100);
        let ids = self.brightness.writable_ids(target);
        if ids.is_empty() { return; }
        #[cfg(test)]
        if self.fixture {
            for device in &mut self.brightness.worker.value {
                if ids.contains(&device.id) { device.value = Some(value); }
            }
            return;
        }
        self.brightness.queue_write(ctx, ids, value);
    }
    fn system_proxy(&mut self, ctx: &egui::Context, change: proxy::Change) {
        #[cfg(test)]
        if self.fixture {
            self.proxy.value.switch = Some(proxy::Switch::Ready { endpoint: change.endpoint, on: change.on });
            return;
        }
        self.proxy_preference = Some(change.client);
        self.proxy.run(ctx, true, move || proxy::inspect(Some(change.client), Some(change)));
    }
}

const RADIO_URIS: [&str; 2] = ["ms-settings:network-wifi", "ms-settings:bluetooth"];
const RADIO_LABELS: [&str; 2] = ["WLAN", "蓝牙"];

fn repaint_text(c: &Card, x: f32, y: f32, text: &str, size: f32, weight: W, color: Color32) {
    c.centered_text(x, y, text, size, weight, color, H::Left);
}
fn glyph(c: &Card, key: usize, x: f32, y: f32, color: Color32) {
    match key {
        0 => {
            for (r, min_y) in [(8.0, 0.0), (5.0, 3.0)] {
                let a: Vec<_> = (0..=12)
                    .map(|i| {
                        let t = std::f32::consts::PI * (1.22 + 0.56 * i as f32 / 12.0);
                        (x + r * t.cos(), y + 3.5 + min_y * 0.08 + r * t.sin())
                    })
                    .collect();
                c.path(&a, 1.45, color);
            }
            c.circle(x, y + 3.1, 1.35, color);
        }
        1 => crate::desk_ui::icon(c, "bluetooth", x - 8.0, y - 8.0, 16.0, color),
        2 => {
            c.path(
                &[
                    (x - 6.5, y - 2.5),
                    (x - 3.0, y - 2.5),
                    (x + 0.5, y - 5.6),
                    (x + 0.5, y + 5.6),
                    (x - 3.0, y + 2.5),
                    (x - 6.5, y + 2.5),
                    (x - 6.5, y - 2.5),
                ],
                1.35,
                color,
            );
            c.path(
                &[
                    (x + 3.2, y - 3.6),
                    (x + 4.7, y - 2.0),
                    (x + 5.2, y),
                    (x + 4.7, y + 2.0),
                    (x + 3.2, y + 3.6),
                ],
                1.35,
                color,
            );
        }
        _ => {
            c.ring_centered(x, y, 3.2, 1.35, color);
            for i in 0..8 {
                let (dy, dx) = (std::f32::consts::TAU * i as f32 / 8.0).sin_cos();
                c.seg(
                    (x + dx * 5.1, y + dy * 5.1),
                    (x + dx * 6.8, y + dy * 6.8),
                    1.25,
                    color,
                );
            }
        }
    }
}
fn open_settings(cmds: &mut Vec<Cmd>, uri: &str) {
    cmds.push(Cmd::Open(uri.into()));
}

#[cfg(windows)]
pub(crate) mod dock_sheet;
mod deck;
pub(crate) use deck::control_face;
use deck::*;
impl App {
    pub(crate) fn draw_controls(&mut self, c: &Card, env: &Env, cmds: &mut Vec<Cmd>) {
        let dashboard=!self.dabai.controls.brightness.picker && self.dabai.controls.menu.is_none();
        if dashboard {self.control_media(c,cmds);}
        if self.dabai.controls.draw(c, env, cmds, &self.displays, &mut self.settings.dabai.brightness_target) {
            self.settings.save();
        }
        if let Some(action) = self.dabai.controls.brightness_action.take() { self.feedback(action); }
    }
}
mod home;
impl State {
    fn draw(&mut self, c: &Card, env: &Env, cmds: &mut Vec<Cmd>, displays: &[Display], target: &mut Option<String>) -> bool {
        let ctx = c.ui.ctx();
        let state = self;
        if c.live && !env.recording {
            state.refresh(ctx, displays);
        }
        if state.brightness.picker {return state.brightness.draw_picker(c,target);}
        if let Some(menu)=state.menu {
            let close = match menu {
                Detail::Radio(i) => radio_detail(c,i,cmds),
                Detail::Proxy => state.proxy_detail(c,cmds),
            };
            if close { state.menu=None; }
            return false;
        }
        let header=c.shifted(0.,crate::desk_ui::HEADER);
        header.card_heading(crate::tr!("系统控制","Controls"));
        if header.card_action(crate::paint::island_frame::END-78.,78.,"open-windows-settings",crate::tr!("系统设置","Settings"),c.live,false){
            open_settings(cmds,"ms-settings:");
        }
        for index in 0..2{
            let v=state.radios.value[index];
            match radio_tile(c,index,v,state.switching_radio.is_some()){
                Press::Details=>state.menu=Some(Detail::Radio(index)),
                Press::Tap if state.switching_radio.is_none()=>{
                    if let Some(on)=v.target(){state.radio(ctx,index,on)}else{state.menu=Some(Detail::Radio(index));}
                }
                _=>{}
            }
        }
        let selected=target.as_deref();
        let (value,mixed)=state.brightness.levels(selected);
        let scope=state.brightness.show_scope(selected);
        for (index,reading) in [
            ReadingLevel{value:env.volume.map(|(v,_)|v.min(100) as u8),minimum:0,busy:false,muted:env.volume.is_some_and(|v|v.1),mixed:None},
            ReadingLevel{value,minimum:state.brightness.minimum(selected),busy:state.brightness.busy(value),muted:false,mixed:mixed.as_deref()},
        ].into_iter().enumerate(){
            match vertical(c,index,reading,&mut state.slider_preview[index]){
                Slide::Value(v) if index==0=>cmds.push(Cmd::SetVolume(v.into())),
                Slide::Value(v)=>{
                    if let Some(old)=value.filter(|old|*old!=v){
                        use crate::app::feedback::Action;
                        state.brightness_action=Some(if v>old{Action::Brighter}else{Action::Dimmer});
                    }
                    state.set_brightness(ctx,selected,v);
                }
                Slide::Details if index==1 && scope=>state.brightness.picker=true,
                Slide::Details=>open_settings(cmds,if index==0{"ms-settings:sound"}else{"ms-settings:display"}),
                _=>{}
            }
        }
        state.shortcuts(c,env,cmds);
        let brightness_notice = state.brightness.notice(selected).filter(|_| value.is_none());
        if let Some(error) = state.radios.error.or(brightness_notice.as_deref()).or(state.proxy.error) {
            let y = 233.;
            repaint_text(c, 36.0, y, &c.fit(error, 10.0, W::Regular, 345.0), 10.0, W::Regular, theme::GRAY);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Harness {
        ctx: egui::Context,
        state: State,
        target: Option<String>,
        saved_selections: usize,
        env: Env,
        live: bool,
        t: f64,
    }
    impl Harness {
        fn new() -> Self {
            let ctx = egui::Context::default();
            theme::load_fonts(&ctx);
            egui_extras::install_image_loaders(&ctx);
            Self {
                ctx,
                state: State::preview(true, false, &[("panel", "显示器 1", Some(64),false)], true),
                target: None,
                saved_selections: 0,
                env: Env {
                    volume: Some((38, false)),
                    ..Env::default()
                },
                live: true,
                t: 0.0,
            }
        }
        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<Cmd> {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(419.0, 248.0));
            let mut cmds = Vec::new();
            self.t += 1.0 / 60.0;
            let _ = self.ctx.run(
                egui::RawInput {
                    time: Some(self.t),
                    screen_rect: Some(rect),
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let mut c = Card::new(ui, egui::Pos2::ZERO, rect);
                            c.live = self.live;
                            if self.state.draw(&c, &self.env, &mut cmds, &[], &mut self.target) {
                                self.saved_selections += 1;
                            }
                        });
                },
            );
            cmds
        }
        fn pointer(&mut self, x: f32, y: f32, pressed: bool) -> Vec<Cmd> {
            let pos = egui::pos2(x, y);
            self.frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ])
        }
        fn hold(&mut self,x:f32,y:f32) {
            assert!(self.pointer(x,y,true).is_empty());
            for _ in 0..35 { assert!(self.frame(vec![]).is_empty()); }
            assert!(self.pointer(x,y,false).is_empty());
        }
        fn click(&mut self, x: f32, y: f32) -> Vec<Cmd> {
            assert!(self.pointer(x, y, true).is_empty());
            self.pointer(x, y, false)
        }
    }
    #[test]
    fn v3_controls_card_routes_radio_and_settings_hits_to_distinct_targets() {
        let mut h = Harness::new();
        h.frame(vec![]);
        assert!(h.click(181.0, 90.0).is_empty());
        assert_eq!(h.state.radios.value, [RadioState::Off, RadioState::Off]);
        h.hold(185.,151.);
        assert_eq!(h.state.menu,Some(Detail::Radio(1)));
        assert_eq!(h.click(169.,90.), [Cmd::Open("ms-settings:bluetooth".into())]);
        h.frame(vec![]);
        assert_eq!(h.state.radios.value, [RadioState::Off, RadioState::Off]);
        h.click(185.0, 151.0);
        assert_eq!(h.state.radios.value, [RadioState::Off, RadioState::On]);
        h.click(365.0, 208.0);
        assert!(matches!(h.state.proxy.value.switch, Some(proxy::Switch::Ready { on: true, .. })));
        h.click(365.0, 208.0);
        assert!(matches!(h.state.proxy.value.switch, Some(proxy::Switch::Ready { on: false, .. })));
        h.state.proxy.value = proxy::View::default();
        h.frame(vec![]);
        assert_eq!(h.click(365.,208.),[Cmd::Open("ms-settings:network-proxy".into())]);
        assert_eq!(h.state.proxy.value, proxy::View::default());
        assert!(
            h.state.radios.task.is_none() && h.state.brightness.worker.task.is_none() && h.state.proxy.task.is_none()
        );
    }
    #[test]
    fn long_press_opens_choices_without_changing_the_network() {
        let mut h=Harness::new();
        h.frame(vec![]);
        h.hold(365.,205.);
        assert_eq!(h.state.menu,Some(Detail::Proxy));
        assert_eq!(h.state.proxy.value,proxy::View::preview());
        assert!(h.click(48.,crate::desk_ui::HEADER+19.).is_empty());
        assert!(h.state.menu.is_none());
        h.frame(vec![]);
        h.hold(185.,90.);
        assert_eq!(h.state.menu,Some(Detail::Radio(0)));
        assert_eq!(h.state.radios.value[0],RadioState::On);
        assert_eq!(h.click(173.,90.),[Cmd::Open("ms-availablenetworks:".into())]);
        assert!(h.state.menu.is_none());
    }

    #[test]
    fn volume_hold_then_motion_never_sets_volume() {
        let mut h = Harness::new();
        h.frame(vec![]);
        assert!(h.pointer(319.,145.,true).is_empty());
        let mut cmds=vec![];
        for _ in 0..35 {cmds.extend(h.frame(vec![]));}
        assert_eq!(cmds,[Cmd::Open("ms-settings:sound".into())]);
        assert!(h.frame(vec![egui::Event::PointerMoved(egui::pos2(319.,93.))]).is_empty());
        assert!(h.pointer(319.,93.,false).is_empty());
        assert_eq!(h.click(319.,123.),[Cmd::SetVolume(50)]);
    }

    #[test]
    fn v3_controls_sliders_commit_on_release_and_do_not_act_on_hidden_cards() {
        let mut h = Harness::new();
        h.frame(vec![]);
        h.pointer(319.0, 145.0, true);
        assert!(h
            .frame(vec![egui::Event::PointerMoved(egui::pos2(319.0, 123.0))])
            .is_empty());
        assert_eq!(h.pointer(319.0, 123.0, false), [Cmd::SetVolume(50)]);
        h.click(274.0, 74.0);
        assert_eq!(h.state.brightness.levels(None).0, Some(100));
        h.state.brightness.worker.value[0].value = None;
        h.frame(vec![]);
        assert_eq!(h.click(274.0, 89.0), [Cmd::Open("ms-settings:display".into())]);
        h.live = false;
        h.frame(vec![]);
        assert!(h.click(181.0, 90.0).is_empty());
        assert_eq!(h.state.radios.value[0], RadioState::On);
    }

    #[test]
    fn v3_controls_picker_routes_single_and_group_writes_and_survives_disconnection() {
        let mut h = Harness::new();
        for (id, value) in [("external", Some(24)), ("projector", None)] {
            h.state.brightness.worker.value.push(BrightnessDevice {
                id: id.into(), label: id.into(), value, software: false, error: None,
            });
        }
        h.frame(vec![]);
        assert_eq!(h.state.brightness.levels(None), (Some(44), Some("24–64%".into())));
        assert_eq!(h.state.brightness.writable_ids(None), ["panel", "external"]);
        h.hold(274.,127.);
        h.frame(vec![]);
        assert!(h.state.brightness.picker);
        h.click(151.0, 148.0); // All, internal, external, projector
        assert_eq!(h.target.as_deref(), Some("external"));
        assert_eq!(h.saved_selections, 1);
        h.frame(vec![]);
        h.click(274.0, 123.0);
        assert_eq!(h.state.brightness.levels(Some("external")).0, Some(50));
        assert_eq!(h.state.brightness.levels(Some("panel")).0, Some(64));

        h.state.brightness.worker.value.retain(|d| d.id != "external");
        h.frame(vec![]);
        assert!(h.state.brightness.writable_ids(h.target.as_deref()).is_empty());
        assert!(h.state.brightness.notice(h.target.as_deref()).unwrap().contains("已断开"));
        h.click(274.0, 145.0);
        assert_eq!(h.state.brightness.levels(Some("panel")).0, Some(64));
        h.state.brightness.worker.value.insert(0, BrightnessDevice {
            id: "external".into(), label: "重连".into(), value: Some(48), software: false, error: None,
        });
        assert_eq!(h.state.brightness.levels(h.target.as_deref()).0, Some(48));
        h.hold(274.,127.);
        h.frame(vec![]);
        h.click(151.0, 79.0);
        assert!(h.target.is_none());
        assert_eq!(h.saved_selections, 2);
        h.frame(vec![]);
        h.click(274.0, 74.0);
        assert_eq!(h.state.brightness.levels(None), (Some(100), None));
        assert_eq!(h.state.brightness.levels(Some("projector")).0, None);
        assert_eq!(h.saved_selections, 2);
    }

    #[test]
    fn v3_controls_remember_brightness_target_independently_of_island_location() {
        let prior: crate::dabai::Preferences = serde_json::from_str("{}").unwrap();
        assert!(prior.brightness_target.is_none());
        let mut preferences = prior;
        preferences.brightness_target = Some("physical-monitor-id".into());
        let saved = serde_json::to_string(&preferences).unwrap();
        let loaded: crate::dabai::Preferences = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded.brightness_target, preferences.brightness_target);
    }

    #[test]
    fn v3_controls_software_dimming_floor_applies_only_to_affected_targets() {
        let mut h = Harness::new();
        h.state.brightness.worker.value.push(BrightnessDevice {
            id: "dim:external".into(), label: "外接屏".into(), value: Some(100), software: true, error: None,
        });
        h.frame(vec![]);
        h.click(274.0, 174.0);
        assert_eq!(h.state.brightness.levels(None), (Some(10), None));
        h.target = Some("panel".into());
        h.frame(vec![]);
        h.click(274.0, 174.0);
        assert_eq!(h.state.brightness.levels(Some("panel")).0, Some(0));
        assert_eq!(h.state.brightness.levels(Some("external")).0, Some(10));
        h.target = Some("external".into());
        h.frame(vec![]);
        h.click(274.0, 74.0);
        assert_eq!(h.state.brightness.levels(h.target.as_deref()).0, Some(100));
        assert_eq!(h.state.brightness.writable_ids(h.target.as_deref()), ["dim:external"]);
        let monitor = &mut h.state.brightness.worker.value[1];
        monitor.id = "external".into();
        monitor.software = false;
        monitor.value = Some(46);
        assert_eq!(h.state.brightness.levels(h.target.as_deref()).0, Some(46));
        assert_eq!(h.state.brightness.writable_ids(h.target.as_deref()), ["external"]);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "optional read-only Windows device probe"]
    fn v3_controls_readonly_device_probe() {
        let radios = native::radios();
        let screens = crate::display_layout::connected();
        let devices = screens.iter().map(|d| Screen::from_display(d, screens.len() == 1)).collect::<Vec<_>>();
        let brightness = native::brightness(&devices, None).value;
        let proxy = proxy::inspect(None, None).value;
        eprintln!(
            "WLAN {:?}, Bluetooth {:?}, physical displays {}, brightness available {}, system proxy {:?}",
            radios[0],
            radios[1],
            brightness.len(), brightness.iter().filter(|d| d.value.is_some()).count(),
            proxy
        );
        for device in &brightness {
            eprintln!("{} · {:?} · {}", device.label, device.value, device.error.unwrap_or(if device.software { "软件调暗" } else { "硬件可调" }));
        }
        assert_ne!(radios[0], RadioState::Pending);
        assert_ne!(radios[1], RadioState::Pending);
        assert!(brightness.iter().all(|d| d.value.is_none_or(|v| v <= 100)));
        let mut ids = std::collections::HashSet::new();
        assert!(brightness.iter().all(|d| !d.id.is_empty() && ids.insert(&d.id)));
    }
}

impl State {
    pub(crate) fn dock_level(&self, target:Option<&str>)->Option<u8>{ self.brightness.levels(target).0 }
}

#[test]
fn white_meter_has_split_ink_and_complete_ends(){
    let ctx=egui::Context::default();
    for vertical in [true,false]{
        for fraction in [0.,0.05,0.38,0.5,0.67,0.85,1.] {
            let mut samples=Vec::new();
            let frame=ctx.run(Default::default(),|ctx|{
                egui::CentralPanel::default().show(ctx,|ui|{
                    samples.clear();
                    let c=Card::new(ui,egui::Pos2::ZERO,ui.clip_rect());
                    let area=if vertical{[40.,40.,38.,112.]}else{[40.,40.,58.,14.]};
                    let lines=std::cell::RefCell::new(Vec::new());
                    level_surface(&c,area,fraction,vertical,false,None,|part,ink|{
                        lines.borrow_mut().push((part.painter.clip_rect(),ink));
                    });
                    samples=lines.into_inner();
                });
            });
            assert_eq!(samples.len(),if fraction>0. && fraction<1.{2}else{1});
            if samples.len()==2{
                let (a,b)=(samples[0].0,samples[1].0);
                assert!((if vertical{a.top()-b.bottom()}else{a.right()-b.left()}).abs()<0.001);
                assert!(samples.iter().all(|s|s.1==Color32::WHITE));
            }
            if fraction>0.{
                let face=frame.shapes.iter().find_map(|s|match &s.shape {
                    egui::Shape::Rect(r) if r.fill.to_array()==[55,55,55,55]=>Some(r.rect),_=>None
                }).expect("neutral translucent inset");
                assert!(face.left()>40. && face.top()>40.);
                assert!(face.right()<if vertical{78.}else{98.});
            }
        }
    }
}
