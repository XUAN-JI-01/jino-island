//! Control Center for the native Dock. Coordinates are in logical points.
//! All targets, text baselines and icons are derived from one four-column grid.
use super::*;
use crate::{
    paint::{self, alpha},
    smtc::Transport,
};
use egui::{pos2, vec2, CursorIcon, Rect, Response};

pub(crate) const WIDTH: f32 = 400.;
pub(crate) const HEIGHT: f32 = 472.;
const PAD: f32 = 24.;
const GAP: f32 = 12.;
const TILE: f32 = (WIDTH - 2. * PAD - 3. * GAP) * 0.25;
const STEP: f32 = TILE + GAP;
const WIDE: f32 = TILE + STEP;
const TOP: f32 = PAD;
const TALL: f32 = 156.;
const ROW: f32 = TOP + TALL + GAP;
const SHORT: f32 = (TALL - GAP) * 0.5;
const EDIT: f32 = ROW + TALL + GAP;
const FOOT: f32 = EDIT + 28. + GAP;
const R: f32 = 19.;
const fn col(i: usize) -> f32 {
    PAD + i as f32 * STEP
}
type Area = [f32; 4];
pub(crate) type Art = Option<([usize; 2], egui::TextureId)>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Power {
    Lock,
    Sleep,
    Restart,
    Off,
}
impl Power {
    fn name(self) -> &'static str {
        match self {
            Self::Lock => crate::tr!("锁屏", "Lock"),
            Self::Sleep => crate::tr!("睡眠", "Sleep"),
            Self::Restart => crate::tr!("重启", "Restart"),
            Self::Off => crate::tr!("关机", "Shut down"),
        }
    }
}
pub(crate) enum Pick {
    Command(Cmd),
    Music,
    Settings,
    Order([u8; 4]),
    Power(Power),
}
fn open(uri: &str) -> Pick {
    Pick::Command(Cmd::Open(uri.into()))
}

#[derive(Default)]
pub(crate) struct Sheet {
    order: [u8; 4],
    editing: bool,
    selection: Option<usize>,
    confirming: Option<Power>,
    wireless: Worker<Option<String>>,
}
fn ssid() -> Option<String> {
    use windows::Networking::Connectivity::NetworkInformation;
    let profile = NetworkInformation::GetInternetConnectionProfile().ok()?;
    if !profile.IsWlanConnectionProfile().ok()? {
        return None;
    }
    let name = profile
        .WlanConnectionProfileDetails()
        .ok()?
        .GetConnectedSsid()
        .ok()?
        .to_string();
    (!name.trim().is_empty()).then_some(name)
}
fn button(c: &Card, a: Area, tag: usize, name: &str) -> Response {
    let [x, y, w, h] = a;
    let r = c
        .hit(x, y, w, h, ("dock-sheet", tag))
        .on_hover_cursor(CursorIcon::PointingHand);
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, c.live, name));
    r
}
fn tile(c: &Card, area: Area, ink: Color32, hot: bool, active: Option<Color32>) {
    let [x, y, w, h] = area;
    let r = R.min(h * 0.5);
    let face = active.unwrap_or_else(|| alpha(ink, if hot { 0.25 } else { 0.17 }));
    c.fill(x, y, w, h, r, face);
    c.stroke(
        x,
        y,
        w,
        h,
        r,
        0.8,
        alpha(ink, if hot { 0.46 } else { 0.25 }),
    );
    crate::visual::press_light::card_face(c, Rect::from_min_size(pos2(x, y), vec2(w, h)));
}
fn arc(c: &Card, x: f32, y: f32, r: f32, from: f32, to: f32, ink: Color32) {
    let points: Vec<_> = (0..=24)
        .map(|i| {
            let a = (from + (to - from) * i as f32 / 24.).to_radians();
            (x + r * a.cos(), y + r * a.sin())
        })
        .collect();
    c.path(&points, 1.8, ink);
}
fn power_icon(c: &Card, mode: Power, x: f32, y: f32, ink: Color32) {
    match mode {
        Power::Lock => {
            c.stroke(x - 5.7, y - 0.8, 11.4, 8., 1.7, 1.8, ink);
            arc(c, x, y - 3., 3.8, 180., 360., ink);
            for dx in [-3.8, 3.8] {
                c.seg((x + dx, y - 3.), (x + dx, y - 0.5), 1.8, ink);
            }
        }
        Power::Sleep => {
            arc(c, x, y, 6.7, 17., 253., ink);
            arc(c, x + 4.6, y - 4.6, 6.76, 74., 196., ink);
        }
        Power::Restart => {
            arc(c, x, y, 6.5, -137., 167., ink);
            c.path(
                &[(x - 5., y - 7.5), (x - 5., y - 3.2), (x - 0.8, y - 3.2)],
                1.8,
                ink,
            );
        }
        Power::Off => {
            arc(c, x, y + 0.7, 6.5, -52., 232., ink);
            c.seg((x, y - 7.2), (x, y - 0.7), 1.9, ink);
        }
    }
}
fn small_icon(c: &Card, key: u8, x: f32, y: f32, ink: Color32) {
    match key {
        0 => {
            for i in [-1., 1.] {
                for j in [-1., 1.] {
                    c.path(
                        &[
                            (x + 4. * i, y + 8. * j),
                            (x + 8. * i, y + 8. * j),
                            (x + 8. * i, y + 4. * j),
                        ],
                        2.,
                        ink,
                    );
                }
            }
            c.ring_centered(x, y, 3., 1.9, ink);
        }
        1 => crate::desk_ui::icon(c, "bluetooth", x - 12., y - 12., 24., ink),
        2 => {
            c.path(
                &[
                    (x - 9., y - 2.8),
                    (x - 5., y - 2.8),
                    (x, y - 7.),
                    (x, y + 7.),
                    (x - 5., y + 2.8),
                    (x - 9., y + 2.8),
                    (x - 9., y - 2.8),
                ],
                1.9,
                ink,
            );
            for j in [-1., 1.] {
                c.seg((x + 4., y + j * 2.6), (x + 9., y - j * 2.6), 1.8, ink);
            }
        }
        _ => crate::desk_ui::icon(c, "settings-2", x - 12., y - 12., 24., ink),
    }
}
fn media(c: &Card, env: &Env, art: Art, ink: Color32, accent: Color32, pick: &mut Option<Pick>) {
    let x = col(2);
    let inset = x + 15.;
    let has = !env.media.title.trim().is_empty();
    let r = button(c, [x, TOP, WIDE, 104.], 2, crate::tr!("音乐", "Music"));
    tile(c, [x, TOP, WIDE, TALL], ink, r.hovered(), None);
    if r.clicked() {
        *pick = Some(Pick::Music);
    }
    if let Some(([w, h], tex)) = art.filter(|_| has) {
        let side = w.min(h) as f32;
        let uv = Rect::from_center_size(
            pos2(0.5, 0.5),
            vec2(side / w.max(1) as f32, side / h.max(1) as f32),
        );
        c.painter.add(
            egui::epaint::RectShape::filled(
                c.rect(inset, TOP + 14., 42., 42.),
                10. * c.s,
                Color32::WHITE,
            )
            .with_texture(tex, uv),
        );
    } else {
        c.fill(inset, TOP + 14., 42., 42., 10., alpha(accent, 0.36));
        crate::desk_ui::icon(c, "music-2", inset + 9., TOP + 23., 24., ink);
    }
    let moving = has
        && env.media.playing
        && crate::bar_layout::animations_enabled()
        && c.ui.style().animation_time > 0.;
    let phase = if moving {
        c.ui.ctx().request_repaint_after(Duration::from_millis(32));
        c.ui.input(|i| i.time) as f32 * 7.
    } else {
        0.
    };
    for i in 0..5 {
        let h = if has {
            8. + (phase + i as f32 * 0.9).sin().abs() * 13.
        } else {
            5.
        };
        c.fill(
            x + WIDE - 39. + i as f32 * 5.,
            TOP + 35. - h / 2.,
            3.2,
            h,
            1.6,
            if has { accent } else { alpha(ink, 0.6) },
        );
    }
    let title = if has {
        env.media.title.as_str()
    } else {
        crate::tr!("未在播放", "Not playing")
    };
    let sub = if has {
        env.media.artist.as_str()
    } else {
        crate::tr!("打开音乐卡片", "Open Music")
    };
    c.centered_text(
        inset,
        TOP + 72.,
        &c.fit(title, 13., W::Semibold, WIDE - 30.),
        13.,
        W::Semibold,
        ink,
        H::Left,
    );
    c.centered_text(
        inset,
        TOP + 92.,
        &c.fit(sub, 11.5, W::Regular, WIDE - 30.),
        11.5,
        W::Regular,
        alpha(ink, 0.74),
        H::Left,
    );
    let caps = env.media.published;
    for (i, (cmd, allowed, label)) in [
        (
            Transport::Prev,
            caps.is_none_or(|p| p.previous || p.window_controls),
            crate::tr!("上一首", "Previous"),
        ),
        (
            Transport::Toggle,
            caps.is_none_or(|p| p.toggle || p.window_controls),
            crate::tr!("播放或暂停", "Play or pause"),
        ),
        (
            Transport::Next,
            caps.is_none_or(|p| p.next || p.window_controls),
            crate::tr!("下一首", "Next"),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let px = x + WIDE * 0.5 + (i as f32 - 1.) * 51.;
        let py = TOP + 128.;
        let r = button(c, [px - 23., py - 20., 46., 40.], 3 + i, label);
        let fg = if !has || !allowed {
            alpha(ink, 0.42)
        } else {
            ink
        };
        let (hover, push) = c.hover_t(&r);
        let b = c.scaled(px, py, 1. + hover * 0.12 - push * 0.16);
        if i == 1 {
            paint::play_pause(&b, px, py, 16., if env.media.playing { 1. } else { 0. }, fg);
        } else {
            paint::skip(
                &b.scaled(px, py, 0.75),
                px,
                py,
                if i == 0 { -1. } else { 1. },
                fg,
            );
        }
        if has && allowed && r.clicked() {
            *pick = Some(Pick::Command(Cmd::Media(cmd)));
        }
    }
}

fn meter(
    c: &Card,
    index: usize,
    light: bool,
    state: &mut State,
    target: Option<&str>,
    env: &Env,
    pick: &mut Option<Pick>,
) {
    let bright = index == 0;
    let x = col(index);
    let mid = x + TILE * 0.5;
    let r = c
        .hit_drag(x, ROW, TILE, TALL, ("dock-meter", index))
        .on_hover_cursor(CursorIcon::ResizeVertical);
    let old = if bright {
        state.brightness.levels(target).0
    } else {
        env.volume.map(|v| v.0.min(100) as u8)
    };
    let muted = !bright && env.volume.is_some_and(|v| v.1);
    let min = if bright {
        state.brightness.minimum(target)
    } else {
        0
    };
    let ready = old.is_some() && (!bright || !state.brightness.busy(old));
    let name = if bright {
        crate::tr!("亮度", "Brightness")
    } else {
        crate::tr!("音量", "Volume")
    };
    r.widget_info(|| WidgetInfo::slider(ready, old.unwrap_or(0).into(), name));
    let wheel = if r.hovered() {
        c.ui.input(|i| i.raw_scroll_delta.y)
    } else {
        0.
    };
    let mut current = old;
    if ready && (r.dragged() || r.drag_stopped() || r.clicked()) {
        if let Some(pt) = r.interact_pointer_pos() {
            current = Some(
                (((ROW + TALL - 6. - c.to_local(pt).y) / (TALL - 12.) * 100.).round() as u8)
                    .clamp(min, 100),
            );
        }
    } else if ready && wheel.abs() > 0.01 {
        current =
            old.map(|v| (v as i32 + if wheel > 0. { 2 } else { -2 }).clamp(min as i32, 100) as u8);
    }
    let label = current.map_or_else(|| "—".to_owned(), |v| format!("{v}%"));
    level_with_radius(
        c,
        [x, ROW, TILE, TALL],
        current.unwrap_or(0) as f32 / 100.,
        true,
        muted,
        ready.then_some(r.id),
        Some((R, light)),
        |b, fg| {
            b.centered_text(mid, ROW + 22., &label, 12., W::Semibold, fg, H::Center);
            let y = ROW + TALL - 26.;
            if muted {
                small_icon(b, 2, mid, y, fg);
            } else {
                glyph(
                    &b.scaled(mid, y, 1.32),
                    if bright { 3 } else { 2 },
                    mid,
                    y,
                    fg,
                );
            }
        },
    );
    let details = if bright {
        "ms-settings:display"
    } else {
        "ms-settings:sound"
    };
    if r.secondary_clicked() || (old.is_none() && r.clicked()) {
        *pick = Some(open(details));
    } else if ready && (r.clicked() || r.drag_stopped() || wheel.abs() > 0.01) {
        if let Some(v) = current {
            if bright {
                state.set_brightness(c.ui.ctx(), target, v);
            } else {
                *pick = Some(Pick::Command(Cmd::SetVolume(v as u32)));
            }
        }
    }
}
impl Sheet {
    pub(crate) fn new(mut order: [u8; 4]) -> Self {
        let mut sorted = order;
        sorted.sort_unstable();
        if sorted != [0, 1, 2, 3] {
            order = [0, 1, 2, 3];
        }
        Self {
            order,
            ..Default::default()
        }
    }
    fn radio(&self, state: &mut State, c: &Card, index: usize, pick: &mut Option<Pick>) {
        if state.radios.writing {
            return;
        }
        if let Some(on) = state.radios.value[index].target() {
            state.radio(c.ui.ctx(), index, on);
        } else {
            *pick = Some(open(if index == 0 {
                "ms-settings:network-wifi"
            } else {
                "ms-settings:bluetooth"
            }));
        }
    }
    pub(crate) fn draw(
        &mut self,
        ui: &egui::Ui,
        b: Rect,
        (ink, accent): (Color32, Color32),
        state: &mut State,
        displays: &[Display],
        target: Option<&str>,
        env: &Env,
        art: Art,
        age: f32,
        bottom: bool,
    ) -> Option<Pick> {
        let scale = (b.width() / WIDTH).min(b.height() / HEIGHT);
        let ctx = ui.ctx();
        let f = (age / 0.30).clamp(0., 1.);
        let ease = 1. - (1. - f).powi(3) * (f * 5.3).cos();
        let origin = b.center() - vec2(WIDTH, HEIGHT) * scale * 0.5;
        let mut c = Card::new(ui, origin, b)
            .scaled(0., 0., scale)
            .scaled(
                WIDTH * 0.5,
                if bottom { HEIGHT } else { 0. },
                0.938 + 0.062 * ease,
            )
            .faded((age / 0.115).min(1.));
        c.live = age >= 0.10;
        let mut pick = None;
        let stage = crate::skin_paint::shape_count(ctx, c.painter.layer_id());
        let on_accent = if accent.r() as u32 * 3 + accent.g() as u32 * 6 + accent.b() as u32 > 1620
        {
            Color32::from_gray(18)
        } else {
            Color32::WHITE
        };
        if let Some(mode) = self.confirming {
            c.centered_text(
                200.,
                179.,
                &format!("{}?", mode.name()),
                22.,
                W::Bold,
                ink,
                H::Center,
            );
            c.centered_text(
                200.,
                214.,
                crate::tr!("请先保存正在处理的内容", "Save your work before continuing"),
                13.,
                W::Regular,
                alpha(ink, 0.78),
                H::Center,
            );
            for (i, label) in [crate::tr!("取消", "Cancel"), mode.name()]
                .into_iter()
                .enumerate()
            {
                let x = col(i * 2);
                let a = [x, 254., WIDE, 48.];
                let r = button(&c, a, 30 + i, label);
                tile(&c, a, ink, r.hovered(), (i == 1).then_some(accent));
                c.centered_text(
                    x + WIDE / 2.,
                    278.,
                    label,
                    14.,
                    W::Semibold,
                    if i == 1 { on_accent } else { ink },
                    H::Center,
                );
                if r.clicked() {
                    self.confirming = None;
                    if i == 1 {
                        pick = Some(Pick::Power(mode));
                    }
                }
            }
            return pick;
        }
        state.refresh_home(ctx, displays);
        self.wireless.collect();
        if !cfg!(test) && self.wireless.due(Duration::from_secs(3)) {
            self.wireless.run(ctx, false, || Reading::new(ssid()));
        }
        let wifi = state.radios.value[0];
        let on = wifi == RadioState::On;
        let a = [PAD, TOP, WIDE, TALL];
        let mx = PAD + WIDE * 0.5;
        let r = button(&c, [PAD, TOP, WIDE, 91.], 0, "Wi-Fi");
        let more = button(
            &c,
            [PAD, TOP + 91., WIDE, TALL - 91.],
            1,
            crate::tr!("选择网络", "Choose a network"),
        );
        tile(&c, a, ink, r.hovered() || more.hovered(), None);
        c.circle(
            mx,
            TOP + 52.,
            26.,
            if on { accent } else { alpha(ink, 0.16) },
        );
        crate::desk_ui::icon(
            &c,
            if on { "wifi" } else { "wifi-off" },
            mx - 14.,
            TOP + 38.,
            28.,
            if on { on_accent } else { ink },
        );
        let name = self.wireless.value.as_deref().filter(|_| on);
        let status = if state.switching_radio == Some(0) {
            crate::tr!("切换中", "Switching")
        } else if name.is_some() {
            crate::tr!("Wi-Fi · 已连接", "Wi-Fi · Connected")
        } else if on {
            crate::tr!("已开启 · 选择网络", "On · Select network")
        } else if wifi == RadioState::Off {
            crate::tr!("已关闭", "Off")
        } else if wifi == RadioState::Pending {
            crate::tr!("读取中", "Checking")
        } else {
            crate::tr!("网络设置", "Network settings")
        };
        c.centered_text(
            mx,
            TOP + 112.,
            &c.fit(name.unwrap_or("Wi-Fi"), 14., W::Semibold, WIDE - 20.),
            14.,
            W::Semibold,
            ink,
            H::Center,
        );
        c.centered_text(
            mx,
            TOP + 134.,
            status,
            11.5,
            W::Regular,
            alpha(ink, 0.76),
            H::Center,
        );
        if r.clicked() {
            self.radio(state, &c, 0, &mut pick);
        }
        if more.clicked() || more.secondary_clicked() || r.secondary_clicked() {
            pick = Some(open("ms-availablenetworks:"));
        }
        media(&c, env, art, ink, accent, &mut pick);
        for i in 0..2 {
            meter(&c, i, ink.r() < 128, state, target, env, &mut pick);
        }
        let muted = env.volume.is_some_and(|v| v.1);
        let labels = [
            crate::tr!("截图", "Capture"),
            if state.switching_radio == Some(1) {
                crate::tr!("切换中", "Switching")
            } else {
                crate::tr!("蓝牙", "Bluetooth")
            },
            if muted {
                crate::tr!("取消静音", "Unmute")
            } else {
                crate::tr!("静音", "Mute")
            },
            crate::tr!("设置", "Settings"),
        ];
        for (i, key) in self.order.into_iter().enumerate() {
            let x = col(2 + i % 2);
            let y = ROW + (i / 2) as f32 * (SHORT + GAP);
            let a = [x, y, TILE, SHORT];
            let label = labels[key as usize];
            let r = button(&c, a, 6 + i, label);
            let active = if self.editing {
                self.selection == Some(i)
            } else {
                (key == 1 && state.radios.value[1] == RadioState::On) || (key == 2 && muted)
            };
            tile(&c, a, ink, r.hovered(), active.then_some(accent));
            let fg = if active { on_accent } else { ink };
            let mx = x + TILE * 0.5;
            let (hover, press) = c.hover_t(&r);
            small_icon(
                &c.scaled(mx, y + 26., 1. + 0.06 * hover - 0.1 * press),
                key,
                mx,
                y + 26.,
                fg,
            );
            c.centered_text(mx, y + 56., label, 11.5, W::Semibold, fg, H::Center);
            if self.editing {
                c.stroke(
                    x + 3.,
                    y + 3.,
                    TILE - 6.,
                    SHORT - 6.,
                    R - 3.,
                    1.2,
                    alpha(fg, 0.7),
                );
                if r.clicked() {
                    if let Some(other) = self.selection.take() {
                        self.order.swap(other, i);
                    } else {
                        self.selection = Some(i);
                    }
                }
            } else if r.secondary_clicked() {
                pick = Some(open(match key {
                    0 => "ms-settings:easeofaccess-keyboard",
                    1 => "ms-settings:bluetooth",
                    2 => "ms-settings:sound",
                    _ => "ms-settings:",
                }));
            } else if r.clicked() {
                match key {
                    0 => pick = Some(open("ms-screenclip:")),
                    1 => self.radio(state, &c, 1, &mut pick),
                    2 => {
                        pick = Some(if env.volume.is_some() {
                            Pick::Command(Cmd::ToggleMute)
                        } else {
                            open("ms-settings:sound")
                        })
                    }
                    _ => pick = Some(Pick::Settings),
                }
            }
        }
        let a = if self.editing {
            [84., EDIT, 232., 28.]
        } else {
            [172., EDIT, 56., 28.]
        };
        let edit = button(&c, a, 10, crate::tr!("编辑快捷按钮", "Edit shortcuts"));
        tile(&c, a, ink, edit.hovered(), self.editing.then_some(accent));
        if self.editing {
            c.centered_text(
                200.,
                EDIT + 14.,
                crate::tr!(
                    "依次点击两个按钮交换位置 · 完成",
                    "Tap two tiles to swap · Done"
                ),
                12.,
                W::Semibold,
                on_accent,
                H::Center,
            );
        } else {
            let y = EDIT + 14.;
            c.path(
                &[
                    (194., y + 6.),
                    (195., y + 2.),
                    (203., y - 6.),
                    (206., y - 3.),
                    (198., y + 5.),
                    (194., y + 6.),
                ],
                1.7,
                ink,
            );
            c.seg((201., y - 4.), (204., y - 1.), 1.5, ink);
        }
        if edit.clicked() {
            self.editing = !self.editing;
            self.selection = None;
            if !self.editing {
                pick = Some(Pick::Order(self.order));
            }
        }
        for (i, mode) in [Power::Lock, Power::Sleep, Power::Restart, Power::Off]
            .into_iter()
            .enumerate()
        {
            let x = col(i);
            let a = [x, FOOT, TILE, 48.];
            let r = button(&c, a, 11 + i, mode.name());
            tile(&c, a, ink, r.hovered(), None);
            let mx = x + TILE * 0.5;
            power_icon(&c, mode, mx, FOOT + 16., ink);
            c.centered_text(mx, FOOT + 36., mode.name(), 11., W::Regular, ink, H::Center);
            if r.clicked() {
                self.confirming = Some(mode);
            }
        }
        crate::visual::press_light::paint(
            ctx,
            c.painter.layer_id(),
            stage,
            b,
            ui.id().with("dock-controls"),
            ui.input(|i| i.pointer.hover_pos()),
            c.live
                && crate::settings_theme::windows_colors(ctx)
                    .contrast
                    .is_none(),
            ink.r() < 128,
        );
        pick
    }
}
