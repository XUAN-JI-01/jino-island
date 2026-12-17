use super::*;
use crate::{paint, smtc::Transport};
use egui::Key;
const TOP: f32 = 67.;
const END: f32 = 179.;
const ROW: f32 = 205.;
const HOLD: f64 = 0.46;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Detail {
    Radio(usize),
    Proxy,
}
pub(super) enum Press {
    None,
    Tap,
    Details,
}

// A held button fires on crossing the threshold. Consume the release even
// when a new surface replaces the original before the pointer comes up.
fn press(c: &Card, r: &egui::Response, x: f32, y: f32, radius: f32) -> Press {
    let ctx = c.ui.ctx();
    if !c.live {
        return Press::None;
    }
    let id = r.id.with("control-detail");
    let (down, age, still, inside, pressed) = c.ui.input(|i| {
        let p = &i.pointer;
        (
            p.primary_down(),
            p.press_start_time().map_or(0., |t| i.time - t),
            p.press_origin()
                .zip(p.interact_pos())
                .is_some_and(|(a, b)| a.distance(b) < 5.)
                && !r.dragged(),
            p.interact_pos().is_some_and(|v| r.rect.contains(v)),
            p.primary_pressed(),
        )
    });
    if pressed {
        ctx.data_mut(|d| d.remove::<bool>(id));
    }
    if r.secondary_clicked() || r.has_focus() && c.ui.input(|i| i.key_pressed(Key::F10)) {
        return Press::Details;
    }
    let used = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if r.is_pointer_button_down_on() && down && inside && still && !used {
        if age >= HOLD {
            ctx.data_mut(|d| d.insert_temp(id, true));
            ctx.request_repaint();
            return Press::Details;
        }
        if age > 0.09 {
            let start = -std::f32::consts::FRAC_PI_2;
            c.arc(
                x,
                y,
                radius,
                start,
                start + std::f32::consts::TAU * ((age - 0.09) / (HOLD - 0.09)) as f32,
                1.55,
                ACCENT,
            );
        }
        ctx.request_repaint_after(Duration::from_millis(15));
    }
    if !used && r.clicked() {
        Press::Tap
    } else {
        Press::None
    }
}
fn pill(c: &Card, x: f32, y: f32, w: f32, h: f32, active: bool, hot: bool) {
    let a = if active { ACCENT } else { theme::WHITE };
    c.fill(
        x,
        y,
        w,
        h,
        h * 0.5,
        paint::alpha(
            a,
            if active {
                0.15
            } else if hot {
                0.13
            } else {
                0.073
            },
        ),
    );
    c.stroke(
        x,
        y,
        w,
        h,
        h * 0.5,
        0.8,
        paint::alpha(
            a,
            if hot {
                0.38
            } else if active {
                0.21
            } else {
                0.11
            },
        ),
    );
}
pub(super) fn radio_tile(c: &Card, index: usize, state: RadioState, busy: bool) -> Press {
    let (x, y) = (143., TOP + 60. * index as f32);
    let name = RADIO_LABELS[index];
    let r = c
        .hit(x, y, 103., 52., ("system-radio", index))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("{name} · 点击切换，长按或右键打开选项"));
    let on = state == RadioState::On;
    r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, !busy, on, name));
    pill(c, x, y, 103., 52., on, r.hovered() || r.has_focus());
    let (h, p) = c.hover_t(&r);
    c.circle(
        x + 24.,
        y + 26.,
        16. + h - 1.4 * p,
        if on {
            ACCENT
        } else {
            paint::alpha(theme::WHITE, 0.085)
        },
    );
    glyph(
        c,
        index,
        x + 24.,
        y + 26.,
        if on {
            Color32::from_rgb(10, 36, 55)
        } else {
            theme::WHITE
        },
    );
    c.centered_text(
        x + 47.,
        y + 18.,
        name,
        11.,
        W::Semibold,
        theme::WHITE,
        H::Left,
    );
    c.centered_text(
        x + 47.,
        y + 34.,
        if busy { "切换中" } else { state.text() },
        10.,
        W::Regular,
        if on { ACCENT } else { theme::GRAY },
        H::Left,
    );
    press(c, &r, x + 24., y + 26., 19.)
}
pub(super) fn radio_detail(c: &Card, index: usize, cmds: &mut Vec<Cmd>) -> bool {
    let header = c.shifted(0., crate::desk_ui::HEADER);
    header.card_heading(RADIO_LABELS[index]);
    if header.card_action(
        crate::paint::island_frame::LEAD,
        46.,
        "radio-back",
        crate::tr!("返回", "Back"),
        c.live,
        false,
    ) || c.live && c.ui.input(|i| i.key_pressed(Key::Escape))
    {
        return true;
    }
    let rows = if index == 0 {
        [
            ("可用网络", "wifi", "ms-availablenetworks:"),
            (
                "管理已知网络",
                "panels-top-left",
                "ms-settings:network-wifisettings",
            ),
            ("WLAN 设置", "settings", RADIO_URIS[0]),
        ]
    } else {
        [
            ("蓝牙与设备", "bluetooth", RADIO_URIS[1]),
            (
                "设备管理",
                "panels-top-left",
                "ms-settings:connecteddevices",
            ),
            ("声音设备", "headphones", "ms-settings:sound"),
        ]
    };
    for (i, (label, icon, uri)) in rows.into_iter().enumerate() {
        let y = 74. + i as f32 * 49.;
        let r = c
            .hit(48., y, 323., 39., ("radio-option", index, i))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        pill(c, 48., y, 323., 39., false, r.hovered() || r.has_focus());
        crate::desk_ui::icon(c, icon, 64., y + 11.5, 16., ACCENT);
        c.centered_text(
            94.,
            y + 19.5,
            label,
            12.,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        if c.live && r.clicked() {
            open_settings(cmds, uri);
            return true;
        }
    }
    false
}

pub(super) struct ReadingLevel<'a> {
    pub value: Option<u8>,
    pub minimum: u8,
    pub busy: bool,
    pub muted: bool,
    pub mixed: Option<&'a str>,
}
pub(super) enum Slide {
    None,
    Value(u8),
    Details,
}
pub(super) fn vertical(c: &Card, index: usize, a: ReadingLevel, preview: &mut Option<u8>) -> Slide {
    let (x, name, ink) = if index == 0 {
        (319., "音量", ACCENT)
    } else {
        (274., "亮度", Color32::from_rgb(255, 191, 93))
    };
    let w = 38.;
    let r = c
        .hit_drag(
            x - w / 2.,
            TOP,
            w,
            END - TOP,
            ("system-control-level", index),
        )
        .on_hover_cursor(egui::CursorIcon::ResizeVertical)
        .on_hover_text(format!("{name} · 上下滑动调节，长按或右键查看更多"));
    let old = a.value.unwrap_or(0);
    let ready = !a.busy && a.value.is_some() && c.live;
    r.widget_info(|| WidgetInfo::slider(ready, old.into(), name));
    pill(
        c,
        x - w / 2.,
        TOP,
        w,
        END - TOP,
        false,
        r.hovered() || r.has_focus(),
    );
    let mut result = Slide::None;
    let dragging = r.dragged() || r.drag_stopped();
    // Once the detail view has opened, do not interpret later motion as a level change.
    let consumed =
        c.ui.ctx()
            .data(|d| d.get_temp::<bool>(r.id.with("control-detail")))
            .unwrap_or(false);
    if consumed {
        *preview = None;
    }
    if ready && !consumed && (dragging || r.clicked()) {
        if let Some(p) = r.interact_pointer_pos() {
            let t = ((END - 9. - c.to_local(p).y) / (END - TOP - 18.)).clamp(0., 1.);
            *preview = Some(a.minimum + (t * (100 - a.minimum) as f32).round() as u8);
        }
    }
    let v = preview.unwrap_or(old);
    let fill = if a.muted && preview.is_none() {
        0.
    } else {
        v as f32 / 100.
    };
    let y = END - fill * (END - TOP);
    if fill > 0. {
        c.clipped(x - w / 2., y, w, END - y).fill(
            x - w / 2.,
            TOP,
            w,
            END - TOP,
            w * 0.5,
            paint::alpha(ink, 0.76),
        );
    }
    let label = if a.value.is_none() {
        if a.busy {
            "…".to_string()
        } else {
            "—".to_string()
        }
    } else if preview.is_none() && a.muted {
        "静音".to_string()
    } else if preview.is_none() && a.mixed.is_some() {
        "混合".to_string()
    } else {
        format!("{v}%")
    };
    let contrast = |at: f32| {
        if at > y + 1. {
            Color32::from_rgb(14, 31, 40)
        } else {
            theme::WHITE
        }
    };
    c.centered_text(x, 85., &label, 10., W::Semibold, contrast(85.), H::Center);
    glyph(c, index + 2, x, 160., contrast(160.));
    let gesture = press(c, &r, x, 160., 13.);
    if matches!(gesture, Press::Details) || (!ready && matches!(gesture, Press::Tap)) {
        result = Slide::Details;
    } else if ready {
        if !consumed && (r.drag_stopped() || matches!(gesture, Press::Tap)) {
            if let Some(v) = preview.take() {
                result = Slide::Value(v);
            }
        }
        if r.has_focus() {
            let next = c.ui.input(|i| {
                if i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowLeft) {
                    Some(old.saturating_sub(2).max(a.minimum))
                } else if i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowRight) {
                    Some(old.saturating_add(2).min(100))
                } else if i.key_pressed(Key::Home) {
                    Some(a.minimum)
                } else if i.key_pressed(Key::End) {
                    Some(100)
                } else {
                    None
                }
            });
            if let Some(v) = next {
                result = Slide::Value(v);
            }
        }
    }
    if !r.is_pointer_button_down_on() || !ready {
        *preview = None;
    }
    result
}

impl App {
    pub(super) fn control_media(&mut self, c: &Card, cmds: &mut Vec<Cmd>) {
        let has = self.media.is_music();
        let open = c
            .hit(30., TOP, 104., 76., "control-media")
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("打开音乐");
        c.instrument(30., TOP, 104., END - TOP, ACCENT, false, open.hovered());
        let cover = c.rect(40., 76., 30., 30.);
        if let Some((image, texture)) = self.music_artwork.as_ref().filter(|_| has) {
            let [w, h] = image.size;
            let side = w.min(h).max(1) as f32;
            let uv = egui::Rect::from_center_size(
                egui::pos2(0.5, 0.5),
                egui::vec2(side / w.max(1) as f32, side / h.max(1) as f32),
            );
            c.painter.add(
                egui::epaint::RectShape::filled(cover, 7. * c.s, Color32::WHITE)
                    .with_texture(texture.id(), uv),
            );
        } else {
            c.fill(40., 76., 30., 30., 8., paint::alpha(ACCENT, 0.18));
            crate::desk_ui::icon(c, "music-2", 46., 82., 18., ACCENT);
        }
        if has {
            paint::playback_bars(c, 109., 91., self.t, self.media.playing, ACCENT);
        }
        let title = if has {
            &self.media.title[..]
        } else {
            crate::tr!("未在播放", "Not playing")
        };
        c.centered_text(
            40.,
            118.,
            &c.fit(title, 11.5, W::Semibold, 84.),
            11.5,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        if has {
            c.centered_text(
                40.,
                134.,
                &c.fit(&self.media.artist, 10., W::Regular, 84.),
                10.,
                W::Regular,
                theme::GRAY,
                H::Left,
            );
        }
        let caps = self.media.published;
        for (i, (cmd, label, ok)) in [
            (
                Transport::Prev,
                "上一首",
                caps.is_none_or(|p| p.previous || p.window_controls),
            ),
            (
                Transport::Toggle,
                "播放或暂停",
                caps.is_none_or(|p| p.toggle || p.window_controls),
            ),
            (
                Transport::Next,
                "下一首",
                caps.is_none_or(|p| p.next || p.window_controls),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 52. + i as f32 * 30.;
            let r = c
                .hit(x - 13., 146., 26., 26., ("quick-track", i))
                .on_hover_text(label);
            let (hover, push) = c.hover_t(&r);
            let b = c.scaled(x, 159., 1. + hover * 0.07 - push * 0.08);
            let fg = if has && ok { theme::WHITE } else { theme::DIM };
            if i == 1 {
                paint::play_pause(
                    &b,
                    x,
                    159.,
                    11.,
                    if self.media.playing { 1. } else { 0. },
                    fg,
                );
            } else {
                paint::skip(
                    &b.scaled(x, 159., 0.63),
                    x,
                    159.,
                    if i == 0 { -1. } else { 1. },
                    fg,
                );
            }
            if c.live && has && ok && r.clicked() {
                cmds.push(Cmd::Media(cmd));
            }
        }
        if open.clicked() && c.live {
            self.show_page(crate::app::MUSIC_PAGE);
        }
    }
}
impl State {
    pub(super) fn proxy_detail(&mut self, c: &Card, cmds: &mut Vec<Cmd>) -> bool {
        let header = c.shifted(0., crate::desk_ui::HEADER);
        header.card_heading(crate::tr!("系统代理", "Proxy"));
        if header.card_action(
            crate::paint::island_frame::LEAD,
            46.,
            "proxy-back",
            crate::tr!("返回", "Back"),
            c.live,
            false,
        ) || c.live && c.ui.input(|i| i.key_pressed(Key::Escape))
        {
            return true;
        }
        if header.card_action(
            crate::paint::island_frame::END - 78.,
            78.,
            "proxy-settings",
            crate::tr!("系统设置", "Settings"),
            c.live,
            false,
        ) {
            open_settings(cmds, "ms-settings:network-proxy");
            return true;
        }
        let view = self.proxy.value;
        let can_switch = view.next().is_some() && !self.proxy.writing;
        let active = matches!(view.switch, Some(proxy::Switch::Ready { on: true, .. }));
        let hint = if active {
            crate::tr!(
                "先关闭代理，再选择其他客户端",
                "Turn off the proxy before switching clients"
            )
        } else if can_switch {
            crate::tr!("选择要控制的客户端", "Choose a client")
        } else if view.selected.is_some() {
            crate::tr!("当前客户端", "Current client")
        } else {
            crate::tr!("未检测到可用客户端", "No clients available")
        };
        c.centered_text(209.5, 76., hint, 10., W::Regular, theme::GRAY, H::Center);
        for (i, client) in view.available().enumerate() {
            let y = 90. + i as f32 * 36.;
            let selected = Some(client) == view.selected;
            let r = c.hit(48., y, 323., 31., ("system-client", client as u8));
            let enabled = c.live && (can_switch || selected);
            pill(
                c,
                48.,
                y,
                323.,
                31.,
                selected,
                enabled && (r.hovered() || r.has_focus()),
            );
            c.centered_text(
                65.,
                y + 15.5,
                client.name(),
                11.,
                W::Semibold,
                if selected {
                    ACCENT
                } else if enabled {
                    theme::WHITE
                } else {
                    theme::GRAY
                },
                H::Left,
            );
            if selected {
                c.path(
                    &[(341., y + 15.5), (345., y + 19.5), (353., y + 11.5)],
                    1.7,
                    ACCENT,
                );
            }
            if enabled && r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                if !selected {
                    self.proxy_preference = Some(client);
                    self.proxy
                        .run(c.ui.ctx(), true, move || proxy::inspect(Some(client), None));
                }
                return true;
            }
        }
        false
    }
    pub(super) fn shortcuts(&mut self, c: &Card, env: &Env, cmds: &mut Vec<Cmd>) {
        let muted = env.volume.is_some_and(|v| v.1);
        for (y, label, key) in [
            (92., if muted { "取消静音" } else { "静音" }, "mute"),
            (154., "夜间模式", "night"),
        ] {
            let x = 368.;
            let r = c
                .hit(x - 21., y - 21., 42., 42., ("control", key))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(label);
            let active = key == "mute" && muted;
            let ink = if active { ACCENT } else { theme::WHITE };
            pill(
                c,
                x - 20.,
                y - 20.,
                40.,
                40.,
                active,
                r.hovered() || r.has_focus(),
            );
            if key == "mute" {
                glyph(c, 2, x, y, ink);
                c.seg((x - 7., y - 8.), (x + 7., y + 8.), 1.7, ink);
                if c.live && r.clicked() {
                    if env.volume.is_some() {
                        cmds.push(Cmd::ToggleMute)
                    } else {
                        open_settings(cmds, "ms-settings:sound")
                    }
                }
            } else {
                c.path(
                    &[
                        (x + 7., y + 3.),
                        (x + 5., y + 6.),
                        (x + 1., y + 7.),
                        (x - 3., y + 6.),
                        (x - 6., y + 3.),
                        (x - 7., y - 1.),
                        (x - 5., y - 5.),
                        (x - 2., y - 7.),
                        (x - 2., y - 3.),
                        (x, y + 1.),
                        (x + 3., y + 3.),
                        (x + 7., y + 3.),
                    ],
                    1.4,
                    ink,
                );
                if c.live && r.clicked() {
                    open_settings(cmds, "ms-settings:nightlight");
                }
            }
        }
        let proxy = self.proxy.value.selected.zip(self.proxy.value.switch);
        for (x, w, icon, label, uri) in [
            (30., 104., "headphones", "声音", "ms-settings:sound"),
            (143., 103., "zap", "电源", "ms-settings:powersleep"),
            (
                255.,
                133.,
                "ethernet-port",
                "系统代理",
                "ms-settings:network-proxy",
            ),
        ] {
            let is_proxy = label == "系统代理";
            let on = is_proxy && matches!(proxy, Some((_, proxy::Switch::Ready { on: true, .. })));
            let r = c
                .hit(x, ROW - 17., w, 34., uri)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let r = if let Some((client, status)) = proxy.filter(|_| is_proxy) {
                let hint = match status {
                    proxy::Switch::Locked(reason) => reason,
                    _ if on => "已开启",
                    _ => "已关闭",
                };
                r.on_hover_text(format!("{} · {hint} · 长按或右键查看客户端", client.name()))
            } else {
                r.on_hover_text(format!("打开{label}设置"))
            };
            pill(c, x, ROW - 17., w, 34., on, r.hovered() || r.has_focus());
            let x0 = x + (w - c.text_w(label, 11., W::Semibold) - 22.) / 2.;
            let color = if on { ACCENT } else { theme::WHITE };
            crate::desk_ui::icon(c, icon, x0, ROW - 7.5, 15., color);
            c.centered_text(x0 + 22., ROW, label, 11., W::Semibold, color, H::Left);
            if !c.live {
                continue;
            }
            if let Some((client, status)) = proxy.filter(|_| is_proxy) {
                match press(c, &r, x0 + 7.5, ROW, 12.) {
                    Press::Details => self.menu = Some(Detail::Proxy),
                    Press::Tap if !self.proxy.writing => {
                        if let proxy::Switch::Ready { endpoint, .. } = status {
                            self.system_proxy(
                                c.ui.ctx(),
                                proxy::Change {
                                    client,
                                    endpoint,
                                    on: !on,
                                },
                            );
                        } else {
                            open_settings(cmds, uri);
                        }
                    }
                    _ => {}
                }
            } else if is_proxy {
                match press(c, &r, x0 + 7.5, ROW, 12.) {
                    Press::Details => self.menu = Some(Detail::Proxy),
                    Press::Tap => open_settings(cmds, uri),
                    _ => {}
                }
            } else if r.clicked() {
                open_settings(cmds, uri);
            }
        }
    }
}
