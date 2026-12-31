//! Optional layers for the resident surface. All state is local to this island.
use crate::{
    app::{App, Cmd, Env, Phase},
    bar_layout,
    extras::{Alert, AlertSource, SystemHud, WirelessEvent},
    paint::Card,
};
use eframe::egui::{self, pos2, vec2, Color32, Rect};
use serde::{Deserialize, Serialize};
use std::time::Duration;
mod studio;
mod festival;
pub(crate) use festival::silk;
pub(crate) const NEW_YEAR:u8=4;
mod transfers;
mod winter;
// The leading edge has its own clock. Reading time must not slow down the reveal.
fn message_fill(age: f64) -> f32 {
    let t = (age / 1.05).clamp(0., 1.) as f32;
    t * (1. + 0.45 * (1. - t))
}
#[test]
fn message_light_reaches_the_edge_before_reading_ends() {
    assert_eq!(message_fill(-1.), 0.);
    assert!(message_fill(0.4) > 0.45 && message_fill(0.4) < 0.55);
    assert!(message_fill(0.8) > 0.6);
    assert_eq!(message_fill(1.05), 1.);
    assert_eq!(message_fill(message_duration(true)), 1.);
}
pub(crate) fn message_duration(lit:bool)->f64{if lit {7.75}else{2.75}}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub access: crate::quick_access::Options,
    pub overview: Option<bool>,
    pub board: Option<Vec<[u16;5]>>,
    pub active: bool,
    pub ambient: bool,
    pub strip_light:bool,
    pub immersive_light:bool,
    pub edge_particles:bool,
    pub screen_time:bool,
    pub search_key:bool,
    pub index_files:bool,
    pub message_light: bool,
    pub quiet: bool,
    pub downloads: bool,
    pub pack: u8,
    pub winter: bool,
    pub snow: bool,
    pub depth: u8,
    pub forecast: bool,
    pub warnings: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            access: Default::default(),
            overview: None,
            board: None,
            active: false,
            ambient: false,
            strip_light:false,
            immersive_light:true,
            edge_particles:true,
            screen_time:false,
            search_key:false,
            index_files:false,
            message_light: true,
            quiet: false,
            downloads: false,
            pack: 0,
            winter: false,
            snow: true,
            depth: 2,
            forecast: true,
            warnings: false,
        }
    }
}
#[derive(Default)]
pub(crate) struct State {
    pub warning:crate::weather_ui::hazards::State,
    pub quick:crate::quick_access::State,
    pub trial: Option<(u8, f64)>,
    pub message_at: Option<f64>,
    phase: f32,
    load: f32,
    cpu: f32,
    next: f64,
    prev: Option<(u64, u64)>,
    light: f32,
    pub(crate) brand: Option<[Color32; 3]>,
    #[cfg(test)] pub(crate) test_transfer:Option<f64>,
    downloads: transfers::Monitor,
    winter: winter::Winter,
}
fn system_load(prev: &mut Option<(u64, u64)>) -> Option<f32> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::{Foundation::FILETIME, System::Threading::GetSystemTimes};
        let mut idle = FILETIME::default();
        let mut kernel = idle;
        let mut user = idle;
        GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()?;
        let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        let total = ticks(kernel) + ticks(user);
        let idle = ticks(idle);
        let (t, i) = prev.replace((total, idle))?;
        return (total > t)
            .then(|| (1. - idle.saturating_sub(i) as f32 / (total - t) as f32).clamp(0., 1.));
    }
    #[cfg(not(windows))]
    {
        let _ = prev;
        None
    }
}
pub(super) fn color(a: Color32, b: Color32, u: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * u.clamp(0., 1.)) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}
fn palette(pack: u8, l: f32) -> [Color32; 3] {
    let rgb = Color32::from_rgb;
    match pack {
        1 => [rgb(23, 51, 105), rgb(48, 196, 230), rgb(134, 114, 251)],
        _ => [
            rgb(18, 27, 50),
            color(rgb(56, 213, 201), rgb(60, 97, 239), l),
            color(rgb(140, 102, 255), rgb(244, 103, 137), l),
        ],
    }
}
impl App {
    pub fn active_only(&self) -> bool {
        self.settings.dabai.atmosphere.active
    }
    pub fn toggle_active_only(&mut self) {
        let on = !self.active_only();
        self.settings.dabai.atmosphere.active = on;
        self.dabai.idle_fold = Default::default();
        self.settings.save();
        self.say(if on {
            crate::tr!("简洁模式已开启", "Active items only")
        } else {
            crate::tr!("已恢复常驻布局", "Resident layout restored")
        });
    }
    pub(crate) fn focus_quiet(&self) -> bool {
        self.settings.dabai.atmosphere.quiet && self.pomo.running && self.pomo.phase == Phase::Focus
    }
    pub(crate) fn priority_alert(a: &Alert) -> bool {
        a.meeting.is_some()
            || a.health().is_some()
            || matches!(a.source, AlertSource::MailCode(..))
            || matches!(
                a.title.as_str(),
                "天气预警" | "专注计时"
                    | "会议提醒"
                    | "待办到时间了"
                    | "电量偏低"
                    | "电池电量偏低"
                    | "打印已取消"
            )
            || matches!(a.bluetooth, Some((_, WirelessEvent::LowBattery)))
            || matches!(
                a.hud(),
                Some(
                    SystemHud::Volume
                        | SystemHud::CapsLock
                        | SystemHud::NumLock
                        | SystemHud::InputLanguage
                )
            )
    }
    pub(crate) fn new_year(&self) -> bool {
        // 1, 2, 3 were the retired color packs. Never opt an existing user into a new skin.
        self.settings.dabai.atmosphere.pack == NEW_YEAR ||
            self.atmosphere.trial.is_some_and(|(id,end)|id==NEW_YEAR && self.t<end)
    }
    pub(crate) fn preview_festival(&self,p:&egui::Painter,b:Rect){
        festival::silk(p,b,b.height()*0.5,false);
        festival::ornaments(p,b);
    }
    pub fn ambient_enabled(&self) -> bool { self.settings.dabai.atmosphere.ambient }
    pub(crate) fn festival_margin(&self) -> f32 {
        if self.new_year() && !self.side() && self.notice.is_none() && self.dabai.peek.is_none() &&
            !self.download_banner() && self.resident.target.width+72.<=self.resident_limit() {72.} else {0.}
    }
    pub(crate) fn advance_atmosphere(&mut self, ctx: &egui::Context, env: &Env) {
        let on = self.ambient_enabled();
        let prefs = &self.settings.dabai.atmosphere;
        let state = &mut self.atmosphere;
        if state.trial.is_some_and(|(_, until)| env.t >= until) {
            state.trial = None;
        }
        let festive=prefs.pack==NEW_YEAR || state.trial.is_some_and(|(id,end)|id==NEW_YEAR && env.t<end);
        if let Some((_,end))=state.trial {
            ctx.request_repaint_after(Duration::from_secs_f64((end-env.t).clamp(0.,30.)));
        }
        if !festive {state.winter.until=0.;}
        let live = !env.screen_locked && !env.fullscreen_hidden;
        let motion = live && bar_layout::animations_enabled() && ctx.style().animation_time > 0.;
        if on && live {
            if env.t >= state.next {
                state.cpu = system_load(&mut state.prev).unwrap_or(0.);
                state.next = env.t + 1.2;
            }
            state.load = crate::anim::approach(state.load, state.cpu, 2., self.dt);
            state.light = crate::anim::approach(
                state.light,
                env.backdrop.map_or(0.2, crate::glass::rel_luminance).sqrt(),
                2.2,
                self.dt,
            );
        }
        if motion {
            state.phase =
                (state.phase + self.dt * (0.82 + if on {state.load * 1.65} else {0.})) % std::f32::consts::TAU;
        }
        state
            .downloads
            .update(ctx, prefs.downloads && !env.screen_locked, env.t);
        state.winter.update(ctx, prefs, env, motion && festive, self.dt);
    }
    pub(crate) fn transfer_idle(&self) -> bool {
        self.transfer().is_none()
    }
    fn transfer(&self) -> Option<(Option<f32>, bool)> {
        let s = &self.atmosphere;
        #[cfg(test)]
        if let Some(end) = s.test_transfer.filter(|end| *end>self.t) {
            let t = ((self.t + 7. - end) / 5.5).clamp(0., 1.) as f32;
            return Some((Some(t), t >= 1.));
        }
        if !self.settings.dabai.atmosphere.downloads {
            return None;
        }
        s.downloads.progress(self.t)
    }
    pub(crate) fn download_link(&self)->bool{self.download_banner() && self.transfer().is_some_and(|v|v.1)}
    pub(crate) fn download_banner(&self) -> bool {
        !self.open
            && !self.side()
            && self.notice.is_none()
            && self.dabai.peek.is_none()
            && !self.dabai.hidden
            && !self.focus_quiet()
            && self.transfer().is_some_and(|(_, done)| {
                done || (!self.settings.minimal
                    && !self.pomo.running
                    && !self.media.playing
                    && self.resident_session_title().is_none())
            })
    }
    pub(crate) fn download_action(&mut self, c: &Card, b: Rect, cmds: &mut Vec<Cmd>) {
        if !self.download_banner() || b.height() < 22. || b.width() < 134. {
            return;
        }
        let Some((progress, done)) = self.transfer() else {
            return;
        };
        let label = if done {
            "下载完成".to_owned()
        } else if self.atmosphere.downloads.count > 1 {
            format!("下载中 · {} 项", self.atmosphere.downloads.count)
        } else {
            "正在下载".to_owned()
        };
        let right = if done {
            "查看 ›".to_string()
        } else if let Some(p) = progress {
            format!("{}%", (p * 100.).floor() as u32)
        } else {
            self.atmosphere.downloads.amount()
        };
        let panel = c.shifted(b.left() - c.origin.x, b.top() - c.origin.y);
        let y = b.height() * 0.5;
        use crate::{
            paint::H,
            theme::{W, WHITE},
        };
        let x = 24.;
        let ink = if done {
            Color32::from_rgb(117, 255, 176)
        } else {
            WHITE
        };
        if done {
            panel.seg((x - 5., y), (x - 1., y + 4.), 2., ink);
            panel.seg((x - 1., y + 4.), (x + 6., y - 4.), 2., ink);
        } else {
            panel.seg((x, y - 7.), (x, y + 3.), 1.8, ink);
            for a in [-1., 1.] {
                panel.seg((x + 4. * a, y - 1.), (x, y + 3.), 1.8, ink);
            }
            panel.seg((x - 6., y + 6.), (x + 6., y + 6.), 1.8, ink);
        }
        panel.centered_text(
            42.,
            y,
            &panel.fit(&label, 12., W::Semibold, (b.width() - 115.).max(30.)),
            12.,
            W::Semibold,
            WHITE,
            H::Left,
        );
        panel.centered_text(b.width() - 17., y, &right, 11.5, W::Semibold, ink, H::Right);
        if done {
            let button = panel
                .hit(0., 0., b.width(), b.height(), "locate-download")
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if panel.capsule_activated(&button) {
                if let Some((path, _)) = self.atmosphere.downloads.finished.take() {
                    cmds.push(Cmd::Reveal(path));
                }
            }
        }
    }
    pub(crate) fn paint_atmosphere(
        &mut self,
        p: &egui::Painter,
        b: Rect,
        r: f32,
        env: &Env,
        strip: bool,
    ) {
        let state = &self.atmosphere;
        let motion = bar_layout::animations_enabled() && p.ctx().style().animation_time > 0.;
        let peek = self.dabai.peek.is_some();
        let notice = self.notice.as_ref().or_else(|| self.hud_notice.as_ref().filter(|_|self.hud_alpha>0.02));
        let popup = (peek || notice.is_some()) && self.settings.dabai.atmosphere.message_light && motion;
        let total = self.phase_secs(self.pomo.phase);
        let focus = !self.open && self.module_on(crate::app::FOCUS_PAGE)
            && total > 0. && (self.pomo.running || self.pomo.remaining < total);
        let transfer = self.transfer().filter(|_|!self.focus_quiet());
        // A completed download owns its brief action banner. The running timer
        // otherwise keeps its progress until a higher priority notice arrives.
        let timer = focus && !self.download_link();
        let progress = if peek || notice.is_some() {None}
            else if timer {Some((Some((1. - self.pomo.remaining / total).clamp(0.,1.)),false))}
            else {transfer};
        let festive = self.new_year();
        if b.width() < 3. || b.height() < 3. {
            return;
        }
        let glow = if strip {self.settings.dabai.atmosphere.strip_light} else {self.ambient_enabled()};
        let decorated=festive && !strip && !self.open && self.festival_margin()>0. && b.height()>=26. && b.height()<40.
            && b.width()>=self.resident.target.width+68.;
        if festive {festival::silk(p,b,r,self.glassy());}
        if glow || popup || progress.is_some() {
            let stopped = progress.is_some_and(|v| v.1);
            let frozen = stopped || (timer && !self.pomo.running && !popup);
            if motion && !frozen {
                let delay = if state.load>0.65 {60} else if strip && !popup && progress.is_none() {83}
                    else if popup {32} else {40};
                p.ctx().request_repaint_after(Duration::from_millis(delay));
            }
            let rgb=Color32::from_rgb;
            let base=if festive {festival::WARM} else {palette(0,state.light)};
            let pal = if popup {
                let fallback=[rgb(54,29,90),rgb(249,167,106),rgb(247,122,230)];
                if peek {state.brand.unwrap_or(fallback)}
                else {notice.map_or(fallback, |a| notice_colors(a,fallback))}
            } else if stopped {
                [rgb(9,75,46),rgb(49,234,142),rgb(155,246,154)]
            } else if timer {
                if self.pomo.phase==Phase::Focus {
                    [rgb(90,19,27),rgb(255,76,76),rgb(255,157,76)]
                } else {[rgb(6,59,49),rgb(47,209,128),rgb(95,221,213)]}
            } else if progress.is_some() {palette(1,state.light)} else {base};
            let phase=if frozen || !motion {0.} else {state.phase};
            let fill=if peek && popup { state.message_at.map(|at|message_fill(env.t - at)) } else {None};
            wash(p,b,r,pal,phase,progress,popup,strip,fill);
        }
        if decorated {festival::ornaments(p,b);}
        else if festive && self.open && !strip && !popup && b.height()>120. {
            let placement = match self.desk.view {
                crate::capsule_desk::View::Controls => festival::Placement::Wide,
                crate::capsule_desk::View::Original if self.page==crate::app::FOCUS_PAGE && self.subpage.is_none() => festival::Placement::Timer,
                _ => festival::Placement::Gutters,
            };
            festival::card_art(p,b,placement);
        }
        self.atmosphere
            .winter
            .paint(p, b, env, self.settings.dabai.atmosphere.snow);
    }
}
fn notice_colors(a:&Alert, default:[Color32;3])->[Color32;3] {
    use SystemHud::*;
    use WirelessEvent::*;
    let rgb=Color32::from_rgb;
    if let Some(client)=a.messenger() {
        return crate::message_source::Source::Client(client).sweep().unwrap_or(default);
    }
    let green=[rgb(10,56,46),rgb(33,218,123),rgb(101,244,199)];
    let amber=[rgb(72,33,22),rgb(255,107,69),rgb(255,194,77)];
    let blue=[rgb(15,42,94),rgb(57,152,255),rgb(82,229,230)];
    if a.title=="天气预警" {
        let tone=crate::weather_ui::hazards::color(&a.body);
        return [color(Color32::BLACK,tone,0.24),tone,color(tone,rgb(255,174,85),0.26)];
    }
    if let Some((_,state))=a.bluetooth {
        return match state {Charging|Full|Connected|ReceiverInserted=>green,
            LowBattery|CriticalBattery=>amber,_=>[rgb(28,38,55),rgb(129,153,180),rgb(94,126,170)]};
    }
    if a.health().is_some() {return blue;}
    match a.hud() {
        Some(PowerConnected|FullPower)=>green,
        Some(OnBattery)=>amber,
        Some(Music)=>[rgb(47,23,76),rgb(255,99,149),rgb(162,115,254)],
        Some(Peripheral) if a.title=="打印已取消"=>amber,
        Some(Peripheral) if a.title=="打印完成"=>green,
        Some(Network|Bluetooth|Volume|Peripheral)=>blue,
        Some(CapsLock|NumLock|InputLanguage)=>[rgb(25,28,62),rgb(104,128,250),rgb(118,210,255)],
        None if a.title=="专注计时" || a.title.contains("电量偏低")=>amber,
        None=>default,
    }
}
// A low-resolution ribbon mesh follows the analytic end caps. No blur buffers.
fn wash(
    p: &egui::Painter,
    b: Rect,
    r: f32,
    pal: [Color32; 3],
    phase: f32,
    download: Option<(Option<f32>, bool)>,
    popup: bool,
    strip: bool,
    message:Option<f32>,
) {
    let side = b.height() > b.width();
    let (w, h) = if side {
        (b.height(), b.width())
    } else {
        (b.width(), b.height())
    };
    let r = r.clamp(0., h * 0.5);
    let n = (w / 3.).ceil().clamp(26., 132.) as u32;
    let mut mesh = egui::Mesh::default();
    let at = |x: f32, y: f32| {
        if side {
            b.left_top() + vec2(y, x)
        } else {
            b.left_top() + vec2(x, y)
        }
    };
    let wave = |u: f32| 0.5 + 0.5 * u.sin();
    let crest = phase.sin() * 0.42 + 0.5;
    for j in 0..=n {
        let u = j as f32 / n as f32;
        let x = u * w;
        let d = (r - x.min(w - x)).max(0.);
        let inset = (r - (r * r - d * d).max(0.).sqrt() + 0.65).min(h / 2.);
        let arc = wave(phase * 2. + u * 8.);
        for k in 0..=6 {
            let v = k as f32 / 6.;
            let y = inset + v * (h - inset * 2.);
            let edge = (v * 2. - 1.).abs();
            let chroma = wave(u * 5. + phase + v * 1.2);
            let hot = color(pal[1], pal[2], chroma);
            let (rgb, alpha) = if let Some(done)=message {
                let front=done*1.08 - 0.035 + 0.013*(phase*2.5+v*4.2).sin();
                let d=u-front;
                let f=(0.5-d*8.).clamp(0.,1.);
                let filled=f*f*(3.-2.*f);
                let glint=(-d*d*360.).exp();
                (color(pal[0],hot,0.38+0.32*edge+0.16*arc+0.12*glint),
                 filled*(0.38+0.32*edge+0.06*arc)+glint*0.23)
            }else if popup {
                // Counter-moving lobes travel along the rim. Keep the centre dark
                // and never mix the source colour with a white specular stripe.
                let bend = (v-0.5) * (u*5. + phase).cos();
                let a = wave(u*7.1 - 2.*phase + bend*1.6);
                let b = wave(u*10.4 + phase + v*2.3);
                let tide = 0.20 + 0.54*a*a + 0.26*b;
                (color(pal[0],hot,0.45+0.55*tide),
                    (0.10 + edge*edge*0.57)*tide + 0.025)
            } else if let Some((level, done)) = download {
                let line = level.unwrap_or(crest);
                let dist = u - line
                    + if done {
                        0.
                    } else {
                        0.012 * (v * 6. + phase * 3.).sin()
                    };
                let fill = if level.is_some() {
                    (0.5 - dist * 90.).clamp(0., 1.)
                } else {
                    (-dist * dist * 36.).exp()
                };
                let lip = if done {
                    0.
                } else {
                    (-dist * dist * 590.).exp()
                };
                (
                    color(pal[0], hot, (edge * 0.5 + arc * 0.22 + lip * 0.6).min(1.)),
                    fill * (0.60 + 0.22 * edge) + 0.31 * lip + if done {0.} else {edge*edge*(0.05+0.19*arc)},
                )
            } else {
                let rib = (v - 0.3 - 0.38 * arc).abs();
                let lens = (1. - (u - crest).abs() * 1.8).max(0.);
                (
                    color(
                        pal[0],
                        hot,
                        (0.14 + edge * 0.36 + 0.31 * lens - 0.19 * rib).clamp(0., 1.),
                    ),
                    0.27
                        + edge * edge * (0.08 + 0.22 * arc)
                        + 0.08 * lens,
                )
            };
            let a = (alpha
                * if strip {
                    1.24
                } else if h > 72. {
                    0.68
                } else {
                    1.
                })
            .clamp(0., 1.);
            mesh.colored_vertex(
                at(x, y),
                Color32::from_rgba_unmultiplied(rgb.r(), rgb.g(), rgb.b(), (255. * a) as u8),
            );
            if j > 0 && k > 0 {
                let z = j * 7 + k;
                mesh.add_triangle(z - 8, z - 7, z);
                mesh.add_triangle(z - 8, z, z - 1);
            }
        }
    }
    p.add(mesh);
}

#[test]
fn hover_zones_old_settings_keep_light_and_particles_independent(){
    let mut v:Preferences=serde_json::from_str(r#"{"edge_particles":false}"#).unwrap();
    assert!(v.immersive_light && !v.edge_particles);
    v.immersive_light=false;
    v.edge_particles=true;
    let saved:Preferences=serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap();
    assert!(!saved.immersive_light && saved.edge_particles);
}
