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

const ACCENT: Color32 = crate::visual::SIGNAL;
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
    #[cfg(test)]
    fixture: bool,
}
impl Default for State {
    fn default() -> Self {
        #[cfg(all(windows, not(test)))]
        proxy::resume();
        Self {
            radios: Default::default(), brightness: Default::default(), proxy: Default::default(),
            proxy_preference: None, switching_radio: None, brightness_action:None, slider_preview: [None; 2],
            #[cfg(test)] fixture: false,
        }
    }
}
impl State {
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

fn switch_track(c: &Card, x: f32, cy: f32, on: bool, enabled: bool) {
    let tint = if !enabled { theme::DIM } else if on { ACCENT } else { theme::GRAY };
    c.stroke(x, cy - 7.5, 26.0, 15.0, 7.5, 1.0, tint);
    if on { c.fill(x, cy - 7.5, 26.0, 15.0, 7.5, tint); }
    c.circle(x + if on { 19.5 } else { 6.5 }, cy, 4.4, if on { theme::BLUE_DEEP } else { tint });
}

fn radio_tile(
    c: &Card,
    index: usize,
    state: RadioState,
    pending: Option<usize>,
    cmds: &mut Vec<Cmd>,
) -> Option<bool> {
    let busy = pending.is_some();
    let x = if index == 0 { 35.0 } else { 214.0 };
    let y = 65.0;
    let shape = c.hit(x, y, 134.0, 43.0, ("system-radio", index));
    let settings = c
        .hit(x + 136.0, y, 33.0, 43.0, ("system-radio-settings", index))
        .on_hover_text(format!("打开{}设置", RADIO_LABELS[index]));
    shape.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            !busy && state.target().is_some(),
            format!("{} {}", RADIO_LABELS[index], state.text()),
        )
    });
    settings
        .widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("{}设置", RADIO_LABELS[index])));
    let on = state == RadioState::On;
    let fill = if on {
        Color32::from_rgba_unmultiplied(104, 181, 244, if shape.hovered() { 52 } else { 38 })
    } else {
        Color32::from_white_alpha(if shape.hovered() { 26 } else { 15 })
    };
    if on || shape.hovered() {
        c.fill(x,y,169.,43.,21.5,fill);
    }
    if shape.has_focus() || settings.has_focus() {
        c.stroke(x, y, 169.0, 43.0, 7.0, 1.0, ACCENT);
    }
    let tint = if on { ACCENT } else { theme::GRAY };
    c.circle(x+17.,y+21.5,13.,crate::paint::alpha(tint,0.16));
    glyph(c, index, x + 17.0, y + 21.5, tint);
    repaint_text(
        c,
        x + 34.0,
        y + 13.4,
        RADIO_LABELS[index],
        12.0,
        W::Semibold,
        theme::WHITE,
    );
    repaint_text(
        c,
        x + 34.0,
        y + 29.2,
        if pending == Some(index) {
            "切换中"
        } else {
            state.text()
        },
        10.5,
        W::Regular,
        tint,
    );
    if state.target().is_some() {
        switch_track(c, x + 92.0, y + 21.5, on, !busy);
    } else {
        c.seg((x + 101.0, y + 21.5), (x + 110.0, y + 21.5), 1.3, theme::DIM);
    }
    c.seg(
        (x + 135.0, y + 10.0),
        (x + 135.0, y + 33.0),
        1.0,
        Color32::from_white_alpha(30),
    );
    c.path(
        &[
            (x + 148.0, y + 17.5),
            (x + 152.0, y + 21.5),
            (x + 148.0, y + 25.5),
        ],
        1.4,
        if settings.hovered() {
            theme::WHITE
        } else {
            theme::GRAY
        },
    );
    if c.live && settings.clicked() {
        open_settings(cmds, RADIO_URIS[index]);
    }
    if c.live && shape.clicked() && !busy {
        state.target()
    } else {
        None
    }
}

struct LevelReading<'a> {
    value: Option<u8>,
    minimum: u8,
    muted: bool,
    busy: bool,
    scope_visible: bool,
    mixed: Option<&'a str>,
}

fn level(
    c: &Card,
    index: usize,
    cy: f32,
    reading: LevelReading<'_>,
    preview: &mut Option<u8>,
    cmds: &mut Vec<Cmd>,
) -> Option<u8> {
    let LevelReading { value, minimum, muted, busy, scope_visible, mixed } = reading;
    let name = if index == 0 { "音量" } else { "亮度" };
    let left = 131.0;
    let right = if scope_visible { 315.0 } else { 333.0 };
    glyph(
        c,
        index + 2,
        50.0,
        if scope_visible { cy - 8.0 } else { cy },
        if value.is_some() { theme::WHITE } else { theme::DIM },
    );
    repaint_text(c, 65.0, if scope_visible { cy - 8.0 } else { cy }, name, 12.0, W::Semibold, theme::WHITE);
    let Some(value) = value else {
        *preview = None;
        let link = c.hit(
            212.0,
            cy - 14.0,
            160.0,
            28.0,
            ("system-unavailable-settings", index),
        );
        link.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("打开{name}设置")));
        let status = if busy {
            "读取中…"
        } else if index == 0 {
            "无音频设备"
        } else {
            "显示器未提供亮度调节"
        };
        c.centered_text(329.0, cy, status, 10.5, W::Regular, theme::GRAY, H::Right);
        crate::desk_ui::icon(c, "arrow-up-right", 345.0, cy - 7.0, 14.0, ACCENT);
        if c.live && link.clicked() {
            open_settings(
                cmds,
                if index == 0 {
                    "ms-settings:sound"
                } else {
                    "ms-settings:display"
                },
            );
        }
        return None;
    };
    let r = c.hit_drag(
        left - 5.0,
        cy - 15.0,
        right - left + 10.0,
        30.0,
        ("system-control-level", index),
    );
    r.widget_info(|| WidgetInfo::slider(!busy, f64::from(value), name));
    let mut commit = None;
    if c.live && !busy {
        if r.is_pointer_button_down_on() || r.drag_stopped() || r.clicked() {
            if let Some(p) = r.interact_pointer_pos() {
                let fraction = ((c.to_local(p).x - left) / (right - left)).clamp(0.0, 1.0);
                *preview = Some(minimum + (fraction * f32::from(100 - minimum)).round() as u8);
            }
        }
        if r.drag_stopped() || r.clicked() {
            commit = preview.take();
        }
        if r.has_focus() {
            let next = c.ui.input(|i| {
                if i.key_pressed(egui::Key::ArrowLeft) {
                    Some(value.saturating_sub(2).max(minimum))
                } else if i.key_pressed(egui::Key::ArrowRight) {
                    Some(value.saturating_add(2).min(100))
                } else if i.key_pressed(egui::Key::Home) {
                    Some(minimum)
                } else if i.key_pressed(egui::Key::End) {
                    Some(100)
                } else {
                    None
                }
            });
            if next.is_some() {
                commit = next;
            }
        }
    }
    if !r.is_pointer_button_down_on() && !r.dragged() {
        *preview = None;
    }
    let v = commit.or(*preview).unwrap_or(value);
    let x = left + (right - left) * f32::from(v.saturating_sub(minimum)) / f32::from(100 - minimum);
    c.fill(
        left,
        cy - 1.6,
        right - left,
        3.2,
        1.6,
        Color32::from_white_alpha(52),
    );
    if v > minimum {
        c.fill(left, cy - 1.6, x - left, 3.2, 1.6, ACCENT);
    }
    c.circle(x, cy, 5.4, theme::WHITE);
    c.circle(x, cy, if r.hovered() { 3.6 } else { 2.9 }, ACCENT);
    let text = if preview.is_none() && commit.is_none() && (muted || mixed.is_some()) {
        mixed.unwrap_or("静音").to_owned()
    } else {
        format!("{v}%")
    };
    c.tabular_text(375.0, cy, &text, 11.0, W::Semibold, theme::WHITE, H::Right);
    commit
}
impl App {
    pub(crate) fn draw_controls(&mut self, c: &Card, env: &Env, cmds: &mut Vec<Cmd>) {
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
        if state.brightness.picker { return state.brightness.draw_picker(c, target); }
        c.section_heading(33.,48.,"settings-2","系统控制",ACCENT);
        let settings = c
            .hit(310.0, 35.0, 74.0, 23.0, "open-windows-settings")
            .on_hover_text("打开 Windows 设置");
        settings.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Windows 设置"));
        c.centered_text(
            365.0,
            47.0,
            "Windows 设置",
            10.5,
            W::Regular,
            theme::GRAY,
            H::Right,
        );
        crate::desk_ui::icon(
            c,
            "arrow-up-right",
            370.0,
            40.0,
            13.0,
            if settings.hovered() {
                theme::WHITE
            } else {
                theme::GRAY
            },
        );
        if settings.clicked() && c.live {
            open_settings(cmds, "ms-settings:");
        }
        for index in 0..2 {
            if let Some(target) = radio_tile(c, index, state.radios.value[index], state.switching_radio, cmds) {
                state.radio(ctx, index, target);
            }
        }
        if let Some(v) = level(
            c,
            0,
            131.0,
            LevelReading { value: env.volume.map(|(v, _)| v.min(100) as u8), minimum: 0,
                muted: env.volume.is_some_and(|(_, m)| m), busy: false, scope_visible: false, mixed: None },
            &mut state.slider_preview[0],
            cmds,
        ) {
            cmds.push(Cmd::SetVolume(v.into()));
        }
        let selected = target.as_deref();
        let (value, mixed) = state.brightness.levels(selected);
        let scope_visible = state.brightness.show_scope(selected);
        if scope_visible { state.brightness.scope_button(c, selected); }
        if let Some(v) = level(
            c,
            1,
            170.0,
            LevelReading { value, minimum: state.brightness.minimum(selected), muted: false, busy: state.brightness.busy(value), scope_visible, mixed: mixed.as_deref() },
            &mut state.slider_preview[1],
            cmds,
        ) {
            if let Some(old) = value.filter(|old| *old != v) {
                use crate::app::feedback::Action;
                state.brightness_action = Some(if v > old { Action::Brighter } else { Action::Dimmer });
            }
            state.set_brightness(ctx, selected, v);
        }
        if let (Some(client), Some(status)) = (state.proxy.value.selected, state.proxy.value.switch) {
            repaint_text(c, 38.0, 209.0, "系统代理", 12.0, W::Semibold, theme::WHITE);
            let another = state.proxy.value.next();
            let source = c.fit(client.name(), 11.0, W::Regular, 125.0);
            repaint_text(c, 101.0, 209.0, &source, 11.0, W::Regular, theme::GRAY);
            if let Some(next) = another {
                let right = 101.0 + c.text_w(&source, 11.0, W::Regular);
                crate::desk_ui::icon(c, "chevron-right", right + 2.0, 203.5, 11.0, theme::GRAY);
                let select = c.hit(96.0, 194.0, right - 80.0, 30.0, "system-proxy-client")
                    .on_hover_text(format!("切换到 {}", next.name()));
                select.widget_info(|| WidgetInfo::labeled(WidgetType::Button, !state.proxy.writing, "切换代理客户端"));
                if select.has_focus() { c.stroke(96.0, 195.0, right - 80.0, 28.0, 4.0, 1.0, ACCENT); }
                if c.live && select.clicked() && !state.proxy.writing {
                    state.proxy_preference = Some(next);
                    state.proxy.run(ctx, true, move || proxy::inspect(Some(next), None));
                }
            }
            let on = matches!(status, proxy::Switch::Ready { on: true, .. });
            let enabled = matches!(status, proxy::Switch::Ready { .. }) && !state.proxy.writing;
            let (label, hint) = match status {
                _ if state.proxy.writing => ("切换中", "正在确认 Windows 代理状态"),
                proxy::Switch::Ready { on: true, .. } => ("已开启", "关闭此客户端的 Windows 系统代理"),
                proxy::Switch::Ready { on: false, .. } => ("已关闭", "启用此客户端的 Windows 系统代理"),
                proxy::Switch::Locked(reason) => (reason, reason),
            };
            c.centered_text(341.0, 209.0, &c.fit(label, 10.5, W::Regular, 105.0), 10.5, W::Regular,
                if on { ACCENT } else { theme::GRAY }, H::Right);
            let toggle = c.hit(345.0, 194.0, 38.0, 30.0, "enable-system-proxy").on_hover_text(hint);
            toggle.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, on, format!("启用 {} 的系统代理", client.name())));
            if toggle.has_focus() { c.stroke(345.0, 195.0, 38.0, 28.0, 5.0, 1.0, ACCENT); }
            switch_track(c, 351.0, 209.0, on, enabled);
            if let proxy::Switch::Ready { endpoint, .. } = status {
                if c.live && enabled && toggle.clicked() {
                    state.system_proxy(ctx, proxy::Change { client, endpoint, on: !on });
                }
            }
        }
        let brightness_notice = state.brightness.notice(selected);
        if let Some(error) = state.radios.error.or(brightness_notice.as_deref()).or(state.proxy.error) {
            let y = if state.proxy.value.selected.is_none() { 205.0 } else { 232.0 };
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
        fn click(&mut self, x: f32, y: f32) -> Vec<Cmd> {
            assert!(self.pointer(x, y, true).is_empty());
            self.pointer(x, y, false)
        }
    }
    #[test]
    fn v3_controls_card_routes_radio_and_settings_hits_to_distinct_targets() {
        let mut h = Harness::new();
        h.frame(vec![]);
        assert!(h.click(91.0, 88.0).is_empty());
        assert_eq!(h.state.radios.value, [RadioState::Off, RadioState::Off]);
        assert_eq!(h.click(366.0, 87.0), [Cmd::Open("ms-settings:bluetooth".into())]);
        assert_eq!(h.state.radios.value, [RadioState::Off, RadioState::Off]);
        h.click(269.0, 88.0);
        assert_eq!(h.state.radios.value, [RadioState::Off, RadioState::On]);
        h.click(365.0, 208.0);
        assert!(matches!(h.state.proxy.value.switch, Some(proxy::Switch::Ready { on: true, .. })));
        h.click(365.0, 208.0);
        assert!(matches!(h.state.proxy.value.switch, Some(proxy::Switch::Ready { on: false, .. })));
        h.state.proxy.value = proxy::View::default();
        h.frame(vec![]);
        assert!(h.click(365.0, 208.0).is_empty());
        assert_eq!(h.state.proxy.value, proxy::View::default());
        assert!(
            h.state.radios.task.is_none() && h.state.brightness.worker.task.is_none() && h.state.proxy.task.is_none()
        );
    }
    #[test]
    fn v3_controls_sliders_commit_on_release_and_do_not_act_on_hidden_cards() {
        let mut h = Harness::new();
        h.frame(vec![]);
        h.pointer(160.0, 131.0, true);
        assert!(h
            .frame(vec![egui::Event::PointerMoved(egui::pos2(232.0, 131.0))])
            .is_empty());
        assert_eq!(h.pointer(232.0, 131.0, false), [Cmd::SetVolume(50)]);
        h.click(333.0, 170.0);
        assert_eq!(h.state.brightness.levels(None).0, Some(100));
        h.state.brightness.worker.value[0].value = None;
        h.frame(vec![]);
        assert_eq!(h.click(345.0, 170.0), [Cmd::Open("ms-settings:display".into())]);
        h.live = false;
        h.frame(vec![]);
        assert!(h.click(90.0, 88.0).is_empty());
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
        h.click(73.0, 177.0);
        h.frame(vec![]);
        assert!(h.state.brightness.picker);
        h.click(151.0, 148.0); // All, internal, external, projector
        assert_eq!(h.target.as_deref(), Some("external"));
        assert_eq!(h.saved_selections, 1);
        h.frame(vec![]);
        h.click(223.0, 170.0);
        assert_eq!(h.state.brightness.levels(Some("external")).0, Some(50));
        assert_eq!(h.state.brightness.levels(Some("panel")).0, Some(64));

        h.state.brightness.worker.value.retain(|d| d.id != "external");
        h.frame(vec![]);
        assert!(h.state.brightness.writable_ids(h.target.as_deref()).is_empty());
        assert!(h.state.brightness.notice(h.target.as_deref()).unwrap().contains("已断开"));
        h.click(162.0, 170.0);
        assert_eq!(h.state.brightness.levels(Some("panel")).0, Some(64));
        h.state.brightness.worker.value.insert(0, BrightnessDevice {
            id: "external".into(), label: "重连".into(), value: Some(48), software: false, error: None,
        });
        assert_eq!(h.state.brightness.levels(h.target.as_deref()).0, Some(48));
        h.click(73.0, 177.0);
        h.frame(vec![]);
        h.click(151.0, 79.0);
        assert!(h.target.is_none());
        assert_eq!(h.saved_selections, 2);
        h.frame(vec![]);
        h.click(315.0, 170.0);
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
        h.click(131.0, 170.0);
        assert_eq!(h.state.brightness.levels(None), (Some(10), None));
        h.target = Some("panel".into());
        h.frame(vec![]);
        h.click(131.0, 170.0);
        assert_eq!(h.state.brightness.levels(Some("panel")).0, Some(0));
        assert_eq!(h.state.brightness.levels(Some("external")).0, Some(10));
        h.target = Some("external".into());
        h.frame(vec![]);
        h.click(315.0, 170.0);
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
