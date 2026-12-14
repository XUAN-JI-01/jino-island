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
pub(crate) const NEW_YEAR:u8=4;
mod transfers;
mod winter;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub access: crate::quick_access::Options,
    pub overview: Option<bool>,
    pub active: bool,
    pub ambient: bool,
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
            active: false,
            ambient: false,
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
    pub tour: Option<(usize, f64)>,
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
        if motion && (on || prefs.downloads) {
            state.phase =
                (state.phase + self.dt * (0.56 + state.load * 2.8)) % std::f32::consts::TAU;
        }
        state
            .downloads
            .update(ctx, prefs.downloads && !env.screen_locked, env.t);
        state.winter.update(ctx, prefs, env, motion && festive, self.dt);
        if env.screen_locked
            || env.fullscreen_hidden
            || self.page != crate::app::WEATHER_PAGE
            || !self.open
        {
            state.tour = None;
        }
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
            && !self.browser_minimal_active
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
        let sweep = state
            .message_at
            .filter(|_| {
                (self.dabai.peek.is_some() && self.settings.dabai.atmosphere.message_light)
            })
            .map(|at| ((self.t - at) / 1.55) as f32)
            .filter(|v| (0.0..=1.0).contains(v) && motion);
        let download = self
            .transfer()
            .filter(|_| self.notice.is_none() && self.dabai.peek.is_none() && !self.focus_quiet());
        let festive = self.new_year();
        if b.width() < 3. || b.height() < 3. {
            return;
        }
        let glow = self.ambient_enabled() && self.notice.is_none() && self.dabai.peek.is_none();
        let decorated=festive && !strip && !self.open && self.festival_margin()>0. && b.height()>=26. && b.height()<40.
            && b.width()>=self.resident.target.width+68.;
        if festive {festival::silk(p,b,r,self.glassy());}
        if glow || sweep.is_some() || download.is_some() {
            let stopped = download.is_some_and(|v| v.1);
            if motion && (glow || sweep.is_some() || (download.is_some() && !stopped)) {
                p.ctx()
                    .request_repaint_after(Duration::from_millis(if sweep.is_some() {
                        24
                    } else if strip || state.load > 0.65 {
                        50
                    } else {
                        40
                    }));
            }
            let mut pal = if festive {festival::WARM} else {palette(0, state.light)};
            if stopped {
                pal = [
                    Color32::from_rgb(9, 75, 46),
                    Color32::from_rgb(49, 234, 142),
                    Color32::from_rgb(155, 246, 154),
                ]
            } else if download.is_some() {
                pal = palette(1, state.light);
            } else if sweep.is_some() {
                pal = state.brand.unwrap_or([
                    Color32::from_rgb(54, 29, 90),
                    Color32::from_rgb(249, 167, 106),
                    Color32::from_rgb(247, 122, 230),
                ])
            }
            wash(p, b, r, pal, state.phase, download, sweep, strip);
        }
        if decorated {festival::ornaments(p,b);}
        self.atmosphere
            .winter
            .paint(p, b, env, self.settings.dabai.atmosphere.snow);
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
    sweep: Option<f32>,
    strip: bool,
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
            b.left_bottom() + vec2(y, -x)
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
            let (rgb, alpha) = if let Some(t) = sweep {
                let offset = u - (1.55 * t - 0.27) + 0.065 * (v - 0.5);
                let tail = (-(offset * offset) * 22.).exp();
                let flash = (-(offset * offset) * 540.).exp();
                (
                    color(hot, Color32::WHITE, flash * 0.58),
                    tail * (0.075 + edge * edge * 0.36) + flash * (0.085 + edge * edge * 0.33),
                )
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
                    (-dist * dist * 1800.).exp()
                };
                (
                    color(pal[0], hot, (edge * 0.5 + arc * 0.22 + lip * 0.6).min(1.)),
                    fill * (0.65 + 0.25 * edge) + 0.4 * lip,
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
