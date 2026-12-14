use super::*;
use crate::{
    app::{Env, BLUETOOTH_PAGE, CALENDAR_PAGE, PERFORMANCE_PAGE},
    dabai::Tab,
    desk_ui::icon,
};
use chrono::{Datelike, NaiveDate};
use std::f32::consts::{FRAC_PI_2, TAU};
const AQUA: Color32 = Color32::from_rgb(76, 214, 206);
const CORAL: Color32 = Color32::from_rgb(255, 116, 112);
const GOLD: Color32 = Color32::from_rgb(255, 210, 88);
const LEAF: Color32 = Color32::from_rgb(119, 220, 115);
fn label(c: &Card, x: f32, y: f32, text: &str, size: f32, ink: Color32) {
    c.centered_text(x, y, text, size, W::Semibold, ink, H::Left);
}
fn gauge(c: &Card, x: f32, y: f32, r: f32, t: f32, ink: Color32) {
    c.ring(x, y, r, 3., crate::paint::alpha(ink, 0.20));
    if t > 0. {
        c.arc(x, y, r, -FRAC_PI_2, t.min(1.) * TAU - FRAC_PI_2, 3., ink);
    }
}
fn calendar(c: &Card, d: NaiveDate) {
    let first = d.with_day(1).unwrap();
    let next = first
        .checked_add_months(chrono::Months::new(1))
        .unwrap_or(first);
    let month_days = (next - first).num_days() as u32;
    let year_days = if NaiveDate::from_ymd_opt(d.year(), 2, 29).is_some() {
        366
    } else {
        365
    };
    let left = year_days - d.ordinal();
    label(c, 233., 57., &format!("{:02}", d.day()), 27., CORAL);
    label(c, 268., 51., &format!("{}月", d.month()), 10., theme::WHITE);
    label(
        c,
        268.,
        65.,
        ["周一", "周二", "周三", "周四", "周五", "周六", "周日"]
            [d.weekday().num_days_from_monday() as usize],
        9.,
        theme::GRAY,
    );
    gauge(
        c,
        244.,
        91.,
        8.,
        d.ordinal() as f32 / year_days as f32,
        AQUA,
    );
    label(c, 258., 85., "今年还剩", 8., theme::GRAY);
    label(c, 258., 98., &format!("{left} 天"), 10., AQUA);
    for (k, name) in ["一", "二", "三", "四", "五", "六", "日"]
        .iter()
        .enumerate()
    {
        c.centered_text(
            302. + 14.5 * k as f32,
            45.,
            name,
            7.5,
            W::Regular,
            theme::GRAY,
            H::Center,
        );
    }
    let offset = first.weekday().num_days_from_monday();
    let rows = (month_days + offset).div_ceil(7);
    let step = 53. / (rows - 1) as f32;
    for day in 1..=month_days {
        let i = day + offset - 1;
        let (x, y) = (
            302. + 14.5 * (i % 7) as f32,
            56. + (step * 0.86) * (i / 7) as f32,
        );
        if day == d.day() {
            c.circle(x, y, 5.6, CORAL);
        }
        c.centered_text(
            x,
            y,
            &day.to_string(),
            7.9,
            if day == d.day() { W::Bold } else { W::Regular },
            if day == d.day() {
                theme::WHITE
            } else if day < d.day() {
                theme::GRAY
            } else {
                theme::WHITE
            },
            H::Center,
        );
    }
}
impl State {
    fn disk_usage(&mut self, t: f64, c: &Card, live: bool) -> Option<(u64, u64)> {
        if let Some(rx) = self.disk_pending.as_ref() {
            match rx.try_recv() {
                Ok((total, used)) => {
                    self.storage = Some((t, total, used));
                    self.disk_pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.disk_pending = None;
                    self.storage = Some((t, 0, 0));
                }
                _ => (),
            }
        }
        #[cfg(windows)]
        if live
            && c.live
            && !cfg!(test)
            && self.disk_pending.is_none()
            && self.storage.is_none_or(|(at, _, _)| t - at > 30.)
        {
            let (tx, rx) = std::sync::mpsc::channel();
            let ctx = c.ui.ctx().clone();
            self.disk_pending = Some(rx);
            let _ = std::thread::Builder::new()
                .name("home-storage".into())
                .spawn(move || {
                    let usage = crate::performance::volumes().iter().fold(
                        (0u64, 0u64),
                        |(total, used), v| {
                            (total.saturating_add(v.total), used.saturating_add(v.used))
                        },
                    );
                    let _ = tx.send(usage);
                    ctx.request_repaint();
                });
        }
        self.storage
            .filter(|(_, total, _)| *total > 0)
            .map(|(_, total, used)| (total, used))
    }
}

impl App {
    pub(crate) fn overview_mode(&self) -> bool {
        self.settings
            .dabai
            .atmosphere
            .overview
            .unwrap_or(self.settings.dabai.home_widgets == [8, 4, 1, 0])
    }
    pub(super) fn switch_home_layout(&mut self, overview: bool) {
        self.dabai.home.scroll = 0.;
        self.dabai.home.leave_face(self.t);
        self.settings.dabai.atmosphere.overview = Some(overview);
        self.settings.save();
    }
    pub(super) fn home_layout_switch(&mut self, c: &Card, overview: bool) {
        let (x, y, title) = if overview {
            (375., 185., crate::tr!("自定义", "Edit"))
        } else {
            (209.5, 142., crate::tr!("信息概览", "Overview"))
        };
        let r = c
            .hit(x - 30., y - 8., 60., 16., "home-layout")
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        c.centered_text(
            x,
            y,
            title,
            9.5,
            W::Semibold,
            if r.hovered() {
                theme::WHITE
            } else {
                theme::GRAY
            },
            H::Center,
        );
        if r.clicked() {
            self.switch_home_layout(!overview);
        }
        if !overview {
            for (cx, key, text) in [
                (137., 0, crate::tr!("自动对齐", "Align")),
                (282., 1, crate::tr!("管理组件", "Widgets")),
            ] {
                let a = c
                    .hit(cx - 31., y - 8., 62., 16., ("home-tools", key))
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                c.centered_text(
                    cx,
                    y,
                    text,
                    9.5,
                    W::Semibold,
                    if a.hovered() {
                        theme::WHITE
                    } else {
                        theme::GRAY
                    },
                    H::Center,
                );
                if a.clicked() {
                    if key == 1 {
                        self.open_home_shortcut_settings();
                    } else {
                        self.settings.dabai.home_tile_positions.clear();
                        self.dabai.home.scroll = 0.;
                        self.settings.save();
                    }
                }
            }
        }
    }
    pub(super) fn overview(&mut self, c: &Card, env: &Env, cmds: &mut Vec<Cmd>) {
        let perf = self.module_on(PERFORMANCE_PAGE);
        let mut next = None;
        for (k, (x, y, w, h, page)) in [
            (17., 35., 89., 92., None),
            (112., 35., 107., 37., None),
            (112., 78., 107., 49., Some(PERFORMANCE_PAGE)),
            (17., 133., 202., 35., Some(PERFORMANCE_PAGE)),
            (225., 35., 177., 76., Some(CALENDAR_PAGE)),
            (225., 117., 114., 51., Some(PERFORMANCE_PAGE)),
            (345., 117., 57., 51., Some(BLUETOOTH_PAGE)),
        ]
        .into_iter()
        .enumerate()
        {
            let mut over = false;
            if let Some(page) = page.filter(|p| self.module_on(*p)) {
                let hit = c
                    .hit(x, y, w, h, ("overview-tile", k))
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                over = hit.hovered();
                if hit.clicked() {
                    next = Some(Tab::Page(page));
                }
            }
            if over {
                let tint = match k {
                    4 => CORAL,
                    5 => GOLD,
                    3 => LEAF,
                    _ => AQUA,
                };
                c.fill(x, y, w, h, 11., crate::paint::alpha(tint, 0.075));
            }
        }
        if self.settings.dabai.controls_enabled {
            self.dabai.controls.home_levels(
                c,
                env,
                cmds,
                &self.displays,
                self.settings.dabai.brightness_target.as_deref(),
            );
        } else {
            icon(c, "sliders-horizontal", 53., 58., 18., theme::GRAY);
            c.centered_text(
                61.,
                94.,
                "控制已关闭",
                10.,
                W::Regular,
                theme::GRAY,
                H::Center,
            );
        }
        c.centered_text(
            149.,
            53.,
            env.clock.get(..5).unwrap_or(&env.clock),
            21.,
            W::Bold,
            theme::WHITE,
            H::Center,
        );
        let small = c
            .shifted(195. - 209.5, 53.5 - 89.)
            .scaled(209.5, 89., 0.173);
        self.home_portrait(&small, 209.5);
        let m = &self.performance;
        let cpu = m.latest.cpu.filter(|_| perf);
        let blue = Color32::from_rgb(112, 180, 255);
        c.fill(121., 87., 10., 10., 3., blue);
        c.fill(123., 89., 6., 6., 1., Color32::from_rgb(32, 81, 142));
        for j in 0..3 {
            c.seg(
                (123. + j as f32 * 3., 85.),
                (123. + j as f32 * 3., 87.),
                1.,
                blue,
            );
            c.seg(
                (123. + j as f32 * 3., 97.),
                (123. + j as f32 * 3., 99.),
                1.,
                blue,
            );
        }
        label(c, 137., 92., "CPU", 10., theme::GRAY);
        label(
            c,
            120.,
            111.,
            &cpu.map_or_else(|| "—".into(), |v| format!("{v:.0}%")),
            17.,
            theme::WHITE,
        );
        if let Some(mhz) = m.latest.cpu_mhz.filter(|v| *v > 0. && perf) {
            c.centered_text(
                210.,
                92.,
                &format!("{:.1} GHz", mhz / 1000.),
                9.,
                W::Regular,
                theme::GRAY,
                H::Right,
            );
        }
        for (k, (_, sample)) in m.history.iter().rev().take(10).enumerate() {
            if let Some(v) = sample.cpu.filter(|_| perf) {
                let h = 2. + (v / 100.).clamp(0., 1.) * 16.;
                c.fill(
                    207. - k as f32 * 4.5,
                    119. - h,
                    3.,
                    h,
                    1.5,
                    if v > 80. { CORAL } else { blue },
                );
            }
        }
        let (title, value, color) = if let Some(n) = env.battery {
            (
                if env.charging {
                    "正在充电"
                } else {
                    "电池电量"
                },
                Some(n as f32),
                if n < 20 && !env.charging { CORAL } else { LEAF },
            )
        } else {
            ("内存占用", m.latest.ram().filter(|_| perf), AQUA)
        };
        label(c, 28., 144., title, 10., theme::WHITE);
        c.centered_text(
            208.,
            144.,
            &value.map_or_else(|| "—".into(), |n| format!("{n:.0}%")),
            11.,
            W::Bold,
            color,
            H::Right,
        );
        c.fill(28., 155., 180., 5., 2.5, crate::paint::alpha(color, 0.18));
        if let Some(n) = value.filter(|n| *n > 0.) {
            c.fill(28., 155., (n * 1.8).clamp(2., 180.), 5., 2.5, color);
        }
        if let Ok(date) = NaiveDate::parse_from_str(&env.today, "%Y-%m-%d") {
            calendar(c, date);
        }
        let usage = self.dabai.home.disk_usage(
            self.t,
            c,
            perf && !env.recording && !env.screen_locked && !env.fullscreen_hidden,
        );
        let ratio = usage.map(|(total, used)| used as f32 / total as f32);
        gauge(c, 249., 142.5, 15., ratio.unwrap_or_default(), GOLD);
        c.centered_text(
            249.,
            142.5,
            &ratio.map_or_else(|| "—".into(), |v| format!("{:.0}%", v * 100.)),
            9.,
            W::Semibold,
            GOLD,
            H::Center,
        );
        label(c, 272., 133., "可用空间", 9., theme::GRAY);
        let bytes = usage.map(|(t, u)| t.saturating_sub(u) as f64 / 1073741824.);
        let free = bytes.map_or_else(
            || "—".into(),
            |n| {
                if n >= 1024. {
                    format!("{:.1} TB", n / 1024.)
                } else {
                    format!("{n:.0} GB")
                }
            },
        );
        label(
            c,
            272.,
            150.,
            &c.fit(&free, 12., W::Bold, 62.),
            12.,
            theme::WHITE,
        );
        if let Some(d) = self
            .wireless_devices
            .iter()
            .find(|d| d.connected && self.module_on(BLUETOOTH_PAGE))
        {
            crate::extras::device_icon(c, d.icon_kind(), 363.5, 124., 20.);
            let name = self.settings.dabai.wireless_name(&d.id, &d.name);
            c.centered_text(
                373.5,
                155.,
                &c.fit(name, 9., W::Semibold, 49.),
                9.,
                W::Semibold,
                theme::WHITE,
                H::Center,
            );
        } else {
            icon(c, "bluetooth", 365., 125., 17., theme::GRAY);
            c.centered_text(373.5, 155., "设备", 9.5, W::Regular, theme::GRAY, H::Center);
        }
        self.overview_apps(c, cmds);
        self.home_layout_switch(c, true);
        if let Some(tab) = next {
            self.choose_tab(&tab);
        }
    }
    fn overview_apps(&mut self, c: &Card, cmds: &mut Vec<Cmd>) {
        let n = self.settings.dabai.home_apps.len();
        if n == 0 {
            label(c, 32., 185., "＋ 添加快捷应用", 11., theme::GRAY);
            if c.hit(20., 173., 130., 24., "home-empty").clicked() {
                self.open_home_shortcut_settings();
            }
            return;
        }
        let pages = n.div_ceil(4);
        self.dabai.home.page = self.dabai.home.page.min(pages - 1);
        if pages > 1 {
            for (x, dir, label) in [(23., -1, "‹"), (337., 1, "›")] {
                c.centered_text(x, 185., label, 15., W::Semibold, theme::GRAY, H::Center);
                if c.hit(x - 8., 173., 16., 24., ("home-page", dir)).clicked() {
                    self.dabai.home.page =
                        (self.dabai.home.page as isize + dir).rem_euclid(pages as isize) as usize;
                }
            }
        }
        let width = 296. / n.min(4) as f32;
        for i in 0..n.min(4) {
            let Some(app) = self
                .settings
                .dabai
                .home_apps
                .get(4 * self.dabai.home.page + i)
                .cloned()
            else {
                break;
            };
            let x = 32. + i as f32 * width;
            let r = c
                .hit(x, 173., width, 24., ("home-app", i))
                .on_hover_text(&app.label)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let title = c.fit(&app.label, 10., W::Regular, width - 26.);
            let cx = x + (width - c.text_w(&title, 10., W::Regular) - 21.) * 0.5 + 8.;
            if !self.system_file_icon(c, &app.target, cx, 185., 16.) {
                shortcut_fallback(&c.scaled(cx, 185., 0.8), &app.target, cx, 185.);
            }
            c.centered_text(
                cx + 13.,
                185.,
                &title,
                10.,
                W::Regular,
                if r.hovered() { AQUA } else { theme::WHITE },
                H::Left,
            );
            if r.clicked() {
                cmds.push(Cmd::Open(app.target));
            }
        }
    }
}
