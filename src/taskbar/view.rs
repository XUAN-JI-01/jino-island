use super::*;
use crate::extras::{
    setting_row, settings_card, settings_hint, settings_label, settings_segmented,
};
use egui::{Align2, CursorIcon, Sense};

pub(super) fn ink_text(ui: &Ui, at: egui::Pos2, s: &str, size: f32, color: Color32, w: W) {
    let g = ui
        .painter()
        .layout_job(crate::paint::island_text(s, size, color, w));
    ui.painter()
        .galley(at - g.mesh_bounds.center().to_vec2(), g, color);
}
fn divider(ui: &Ui, x: f32, y: f32, ink: Color32) {
    ui.painter()
        .vline(x, y - 12. ..=y + 12., (1., crate::paint::alpha(ink, 0.19)));
}
fn icon_hit(ui: &Ui, r: Rect, id: &str, key: &str, ink: Color32, live: bool) -> bool {
    let resp = ui.interact(
        r,
        ui.id().with(id),
        if live { Sense::click() } else { Sense::hover() },
    );
    if live && resp.hovered() {
        ui.painter()
            .rect_filled(r.shrink(2.), 14., crate::paint::alpha(ink, 0.10));
    }
    visual::glyph(
        ui,
        key,
        Rect::from_center_size(r.center(), Vec2::splat(18.)),
        ink,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
pub(super) const END_INSET: f32 = 26.;

// Keep the hit targets and their hover surfaces inside the end caps.
fn end_button(center: egui::Pos2) -> Rect {
    Rect::from_center_size(center, vec2(36., 32.))
}

// Use the same silhouette at rest, during folding and in the settings preview.
pub(super) fn paint_capsule(ui: &Ui, b: Rect, look: Look) -> (Color32, Color32) {
    paint_surface(ui, b, look, b.height().min(b.width()) * 0.5)
}
pub(super) fn paint_surface(ui: &Ui, b: Rect, look: Look, radius: f32) -> (Color32, Color32) {
    let p = ui.painter();
    let dark = look.dark || look.festival;
    let contrast = crate::settings_theme::windows_colors(ui.ctx()).contrast;
    let ink = contrast.map_or(
        if dark {
            Color32::WHITE
        } else {
            Color32::from_rgb(19, 30, 51)
        },
        |c| c.text,
    );
    let accent = contrast.map_or(
        if look.festival {
            Color32::from_rgb(255, 217, 129)
        } else if dark {
            visual::SIGNAL
        } else {
            Color32::from_rgb(0, 92, 170)
        },
        |c| c.highlight,
    );
    let fill = contrast.map_or_else(
        || {
            if look.festival {
                Color32::from_rgba_unmultiplied(87, 10, 22, 236)
            } else if look.classic {
                if dark { Color32::BLACK } else { Color32::from_rgb(246, 246, 248) }
            } else if dark {
                let (r, g, b) = crate::glass::GROUND_DARK;
                Color32::from_rgba_unmultiplied(r, g, b, if look.liquid { 87 } else { 145 })
            } else {
                Color32::from_rgba_unmultiplied(248, 248, 250, if look.liquid { 109 } else { 179 })
            }
        },
        |c| c.surface,
    );
    p.rect_filled(b, radius, fill);
    if look.classic && !look.festival && contrast.is_none() {
        return (ink, accent);
    }
    if look.liquid && !look.festival && contrast.is_none() {
        for (inset, a) in [(0.5, 0.44), (1.7, 0.21), (3., 0.08)] {
            p.rect_stroke(
                b.shrink(inset),
                (radius - inset).max(1.),
                (1.3, crate::paint::alpha(Color32::WHITE, a)),
                egui::StrokeKind::Inside,
            );
        }
    }
    if contrast.is_none() {
        let glint = if dark {
            Color32::WHITE
        } else {
            Color32::from_rgb(116, 139, 176)
        };
        let top = b.shrink(1.);
        p.with_clip_rect(Rect::from_min_max(
            b.min,
            b.center() + vec2(b.width() * 0.5, 0.),
        ))
        .rect_stroke(
            top,
            radius - 1.,
            (1., crate::paint::alpha(glint, 0.22)),
            egui::StrokeKind::Inside,
        );
        visual::edge(p, b, radius, dark, 1.);
    } else {
        p.rect_stroke(b, radius, (1., ink), egui::StrokeKind::Inside);
    }
    (ink, accent)
}
impl Runtime {
    pub(super) fn draw(
        &mut self,
        ui: &Ui,
        b: Rect,
        l: Layout,
        colors: (Color32, Color32),
        active: isize,
        time: &str,
        timer: bool,
        live: bool,
    ) -> Option<Action> {
        let p = ui.painter();
        let (ink, accent) = colors;
        let y = b.center().y;
        let at = |x: f32| pos2(b.left() + x, y);
        let box_at = |x: f32, w: f32| Rect::from_center_size(at(x), vec2(w, b.height() - 8.));
        let mut action = None;
        let mut control = |x: f32, width: f32, cmd: Action, label: &str| {
            let id = ui.id().with(("system", x.to_bits()));
            let r = Rect::from_center_size(at(x), vec2(width, 32.));
            let resp = ui.interact(r, id, if live { Sense::click() } else { Sense::hover() });
            let over = live && resp.hovered();
            let value = motion::lift(
                ui,
                id.with("rise"),
                if over { 1. } else { 0. },
                live && crate::bar_layout::animations_enabled(),
            );
            if value > 0.01 {
                p.rect_filled(r.shrink(1.), 15., crate::paint::alpha(ink, 0.10 * value));
            }
            let c = at(x) - vec2(0., value * 1.4);
            system_glyph(ui, c, &cmd, &self.status, ink, accent);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, live, label));
            if live && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                action = Some(cmd);
            }
        };
        if l.launcher {
            control(
                27.,
                30.,
                Action::Start,
                crate::tr!("开始菜单", "Start menu"),
            );
            control(59., 30., Action::Search, crate::tr!("搜索", "Search"));
            divider(ui, b.left() + l.left - 6., y, ink);
        }
        if l.system {
            let right = b.width() - l.right;
            control(
                right + 22.,
                30.,
                Action::Desktop,
                crate::tr!("显示桌面", "Show desktop"),
            );
            control(
                right + 51.,
                26.,
                Action::Tray,
                crate::tr!("小岛托盘", "Island tray"),
            );
            control(
                right + 79.,
                30.,
                Action::Microphone,
                crate::tr!("麦克风静音", "Mute microphone"),
            );
            if l.power {
                control(
                    right + 126.,
                    62.,
                    Action::Power,
                    crate::tr!("电源和电池", "Power and battery"),
                );
            } else {
                control(
                    right + 111.,
                    30.,
                    Action::Volume,
                    crate::tr!("扬声器静音", "Mute speakers"),
                );
            }
        }
        drop(control);
        let n = self.items.len();
        let max_offset = n.saturating_sub(l.slots);
        self.offset = self.offset.min(max_offset);
        let mut start = l.left;
        if l.overflow {
            let wheel = ui.input(|i| i.raw_scroll_delta.y + i.raw_scroll_delta.x);
            if live && ui.rect_contains_pointer(b) && wheel.abs() > 0.1 {
                self.offset = self
                    .offset
                    .saturating_add_signed(if wheel < 0. { 1 } else { -1 })
                    .min(max_offset);
            }
            for (x, forward) in [
                (start + 10., false),
                (start + 31. + l.pitch * l.slots as f32, true),
            ] {
                let r = box_at(x, 20.);
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    if forward { "›" } else { "‹" },
                    egui::FontId::proportional(19.),
                    ink,
                );
                if live
                    && ui
                        .interact(r, ui.id().with(("dock-pager", forward)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                {
                    self.offset = if forward {
                        if self.offset >= max_offset {
                            0
                        } else {
                            (self.offset + l.slots).min(max_offset)
                        }
                    } else if self.offset == 0 {
                        max_offset
                    } else {
                        self.offset.saturating_sub(l.slots)
                    };
                }
            }
            start += 21.;
        }
        let mut hovered = None;
        let mut target = None;
        let motion = crate::bar_layout::animations_enabled() && ui.style().animation_time > 0.;
        let pointer = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|v| live && b.contains(*v));
        for (k, row) in self
            .items
            .iter()
            .enumerate()
            .skip(self.offset)
            .take(l.slots)
        {
            let x = start + (k - self.offset) as f32 * l.pitch + l.pitch / 2.;
            let hit = box_at(x, l.pitch);
            let id = ui.id().with(("dock-app", &row.app.target));
            let resp = ui.interact(
                hit,
                id,
                if live {
                    Sense::click_and_drag()
                } else {
                    Sense::hover()
                },
            );
            let over = live && resp.hovered();
            let selected = row.windows.iter().any(|w| w.handle == active);
            let delta = pointer
                .map(|pos| (hit.center().x - pos.x) / l.pitch)
                .unwrap_or(9.);
            let strength = if delta.abs() < 1.95 {
                (1. + (delta * std::f32::consts::PI / 1.95).cos()) * 0.5
            } else {
                0.
            };
            let pressed = resp.is_pointer_button_down_on();
            let t = motion::lift(
                ui,
                id.with("lift"),
                if pressed { -0.32 } else { strength },
                live && motion,
            )
            .clamp(-0.48, 1.10);
            let slide = motion::lift(
                ui,
                id.with("push"),
                delta.signum() * (delta.abs() * 1.12).min(1.) * (2.1 - delta.abs()).clamp(0., 1.),
                live && motion,
            );
            let pitch = l.pitch;
            let bounce = (self.reveal - 1.).max(0.) * 1.35;
            let size = ((pitch * 0.74).round() * (1. + t * 0.44 + bounce)).min(l.height - 14.);
            let lift = (1. + t * 5.8 + bounce * 6.).min((l.height - size) * 0.5 - 3.);
            let displaced = (x + slide * 7.5).clamp(
                start + size * 0.5,
                start + l.slots as f32 * pitch - size * 0.5,
            );
            let center = at(displaced) - vec2(0., lift);
            let tile = Rect::from_center_size(center, Vec2::splat(size + 3.));
            let icon = Rect::from_center_size(center, Vec2::splat(size));
            if let Some(tex) = self
                .icons
                .get(ui.ctx(), &row.app.target)
                .and_then(|v| v.image)
            {
                p.image(
                    tex.id(),
                    icon,
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                );
            } else {
                let key = match row
                    .app
                    .target
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase()
                    .as_str()
                {
                    "explorer" => "folder-input",
                    "calc" => "blocks",
                    "notepad" => "notebook-pen",
                    _ => "panels-top-left",
                };
                visual::glyph(ui, key, icon.shrink(4.), ink);
            }
            if live
                && self
                    .confirm
                    .as_ref()
                    .is_some_and(|(path, _)| path == &row.app.target)
            {
                let badge = pos2(
                    (icon.right() - 3.).min(hit.right() - 7.),
                    (icon.top() + 3.).max(b.top() + 10.),
                );
                p.circle_filled(badge, 7., Color32::from_rgb(224, 65, 81));
                p.hline(badge.x - 3. ..=badge.x + 3., badge.y, (1.6, Color32::WHITE));
            }
            let count = self.badges.get(k).copied().unwrap_or(0);
            if count > 0 && self.confirm.is_none() {
                let digits = if count > 99 {
                    "99+".into()
                } else {
                    count.to_string()
                };
                let width = 10. + 5. * digits.len() as f32;
                let badge = pos2(
                    (icon.right() - 3.).min(hit.right() - width * 0.5),
                    (icon.top() + 1.).max(b.top() + 10.),
                );
                p.rect_filled(
                    Rect::from_center_size(badge, vec2(width, 15.)),
                    8.,
                    Color32::from_rgb(225, 55, 85),
                );
                ink_text(ui, badge, &digits, 9., Color32::WHITE, W::Bold);
            }
            if !row.windows.is_empty() {
                let marker = pos2(center.x, b.bottom() - 5.8);
                if selected {
                    p.rect_filled(Rect::from_center_size(marker, vec2(13., 3.)), 1.5, accent);
                } else {
                    let multi = row.windows.len() > 1;
                    for i in 0..if multi { 2 } else { 1 } {
                        p.circle_filled(
                            marker + vec2(if multi { -3. + i as f32 * 6. } else { 0. }, 0.),
                            1.8,
                            crate::paint::alpha(ink, 0.79),
                        );
                    }
                }
            }
            if live {
                if over {
                    hovered = Some(row.app.label.as_str());
                }
                if resp.clicked() {
                    action = Some(Action::Launch(k));
                }
                if resp.secondary_clicked() {
                    action = Some(Action::Pin(k));
                }
                if resp.drag_started() {
                    self.drag = row.pin;
                }
                if let (Some(_), Some(pin)) = (self.drag, row.pin) {
                    if ui.input(|i| i.pointer.latest_pos().is_some_and(|p| hit.contains(p))) {
                        target = Some(pin);
                        p.rect_stroke(tile, pitch * 0.28, (1.5, accent), egui::StrokeKind::Inside);
                    }
                }
                resp.on_hover_cursor(CursorIcon::PointingHand);
            }
        }
        if live && self.drag.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            if ui.input(|i| !i.pointer.primary_down()) {
                if let (Some(a), Some(b)) = (self.drag.take(), target) {
                    action = Some(Action::Move(a, b));
                }
            }
        }
        let right = b.width() - 46.;
        if icon_hit(
            ui,
            end_button(at(b.width() - END_INSET)),
            "dock-tune",
            "settings-2",
            ink,
            live,
        ) {
            action = Some(Action::Settings);
        }
        if l.clock {
            let clock_rect = box_at(right - 40., 80.);
            let center = clock_rect.center();
            ink_text(
                ui,
                center - vec2(0., 7.),
                time,
                15.,
                if timer { accent } else { ink },
                W::Bold,
            );
            let detail = if live && self.confirm.is_some() {
                crate::tr!("再按移除", "Unpin?").to_owned()
            } else if let Some(name) = hovered {
                name.to_owned()
            } else if timer {
                crate::tr!("专注中", "Focus").to_owned()
            } else {
                self.status.date.replace('-', ".")
            };
            let mut job =
                crate::paint::island_text(&detail, 10., crate::paint::alpha(ink, 0.8), W::Semibold);
            job.wrap = egui::text::TextWrapping::truncate_at_width(76.);
            let g = p.layout_job(job);
            p.galley(
                center + vec2(0., 8.) - g.mesh_bounds.center().to_vec2(),
                g,
                ink,
            );
            if live
                && ui
                    .interact(clock_rect, ui.id().with("dock-clock"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
            {
                action = Some(Action::Time);
            }
        }
        if n > 0 {
            divider(ui, b.right() - l.right + 6., y, ink);
        }
        action
    }
}

impl App {
    pub(crate) fn taskbar_settings(&mut self, ui: &mut Ui) {
        let look = Look {
            dark: ui.visuals().dark_mode,
            festival: self.new_year(),
            classic: self.effective_skin() == crate::model::Skin::Classic,
            liquid: self.effective_skin() == crate::model::Skin::Liquid,
        };
        let pref = &mut self.settings.dabai.taskbar;
        let pins = &self.settings.dabai.home_apps;
        let state = &mut self.dabai.taskbar;
        settings_card(ui, |ui| {
            setting_row(ui,crate::tr!("显示悬浮任务栏","Show floating dock"),crate::tr!("跟随小岛所在屏幕，保留 Windows 任务栏。全屏时自动隐藏。","Follows the island’s screen, keeps the Windows taskbar, and hides in full screen."),&mut pref.enabled);
            let (b, _) = ui.allocate_exact_size(vec2(ui.available_width(), 100.), Sense::hover());
            ui.painter().rect_filled(
                b,
                12.,
                if look.dark {
                    Color32::from_rgb(32, 49, 74)
                } else {
                    Color32::from_rgb(211, 225, 244)
                },
            );
            let mut preview = Runtime {
                icons: std::mem::take(&mut state.icons),
                ..Default::default()
            };
            preview.status = state.status.clone();
            if preview.status.date.is_empty() {
                preview.status.date = chrono::Local::now().format("%Y-%m-%d").to_string();
            }
            let layout = Layout::with_power(
                pref,
                pins.len(),
                b.width() - 12.,
                preview.status.battery.is_some(),
            );
            preview.items = group(pins, vec![], &Links::new(), false, &[]);
            let bounds = Rect::from_center_size(b.center(), vec2(layout.width, layout.height));
            let colors = paint_capsule(ui, bounds, look);
            let time = chrono::Local::now().format("%H:%M").to_string();
            preview.draw(ui, bounds, layout, colors, 0, &time, false, false);
            state.icons = preview.icons;
            state.preview_loaded = true;
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::tr!("图标大小", "Icon size"));
                settings_segmented(
                    ui,
                    &mut pref.size,
                    &[
                        (0, crate::tr!("紧凑", "Small")),
                        (1, crate::tr!("标准", "Medium")),
                        (2, crate::tr!("宽松", "Large")),
                    ],
                    56.,
                );
            });
        });
        settings_label(ui, crate::tr!("显示与交互", "Behaviour"));
        settings_card(ui, |ui| {
            setting_row(
                ui,
                crate::tr!("正在运行", "Running apps"),
                crate::tr!(
                    "在固定应用后显示其他窗口，同一应用合并显示。",
                    "Group other open windows after pinned apps."
                ),
                &mut pref.running,
            );
            let mut mode = if pref.fold {
                1u8
            } else if pref.smart {
                0
            } else {
                2
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::tr!("显示方式", "Visibility"));
                settings_segmented(
                    ui,
                    &mut mode,
                    &[
                        (0, crate::tr!("智能避让", "Dodge")),
                        (1, crate::tr!("自动收起", "Fold")),
                        (2, crate::tr!("始终显示", "Always")),
                    ],
                    84.,
                );
            });
            pref.fold = mode == 1;
            pref.smart = mode == 0;
            settings_hint(
                ui,
                match mode {
                    1 => crate::tr!(
                        "移开鼠标后收为短条，悬停展开。",
                        "Folds into a small handle until hovered."
                    ),
                    2 => crate::tr!(
                        "保持在窗口上方，全屏和锁屏时隐藏。",
                        "Stays above windows except in full screen and on lock."
                    ),
                    _ => crate::tr!(
                        "窗口遮挡时隐藏。鼠标移到任务栏所在的工作区边缘，稍停即可唤出。",
                        "Move to the work area edge to reveal the dock when covered."
                    ),
                },
            );
            setting_row(
                ui,
                crate::tr!("系统入口", "System controls"),
                crate::tr!(
                    "开始、搜索、显示桌面、托盘和麦克风。无电池时显示音量。",
                    "Start, search, desktop, tray, microphone and battery or sound."
                ),
                &mut pref.system,
            );
            setting_row(
                ui,
                crate::tr!("时钟与专注", "Clock and focus"),
                crate::tr!(
                    "显示日期与时间，点击打开日历。专注时显示倒计时。",
                    "Click for calendar. During focus, show the timer."
                ),
                &mut pref.clock,
            );
        });
        settings_label(ui, crate::tr!("固定应用", "Pinned apps"));
        settings_card(ui, |ui| {
            settings_hint(ui,crate::tr!("与主页共用快捷应用。拖动排序，右键固定，连续右键两次取消固定。点击正在运行的应用可切换窗口，再点单个活动窗口可最小化。","Shared with Home. Drag to reorder, right-click to pin or right-click twice to unpin. Click to switch windows or minimise a single active window."));
            if ui
                .button(crate::tr!("管理快捷应用", "Manage shortcuts"))
                .clicked()
            {
                self.open_home_shortcut_settings();
            }
        });
    }
}

fn system_glyph(
    ui: &Ui,
    c: egui::Pos2,
    cmd: &Action,
    status: &Status,
    ink: Color32,
    accent: Color32,
) {
    let p = ui.painter();
    let at = |x, y| c + vec2(x, y);
    let line = |a, b| p.line_segment([a, b], (1.65, ink));
    let stroke = egui::StrokeKind::Inside;
    match cmd {
        Action::Start => {
            for dy in [-5., 5.] {
                for dx in [-5., 5.] {
                    p.rect_filled(
                        Rect::from_center_size(at(dx, dy), Vec2::splat(8.5)),
                        2.,
                        accent,
                    );
                }
            }
        }
        Action::Search => {
            p.circle_stroke(at(-1.5, -1.5), 6.4, (1.9, ink));
            line(at(3., 3.), at(8., 8.));
        }
        Action::Desktop => {
            p.rect_stroke(
                Rect::from_center_size(at(0., -1.8), vec2(18., 13.)),
                3.,
                (1.6, ink),
                stroke,
            );
            line(at(-5., 8.), at(5., 8.));
            line(at(0., 4.), at(0., 8.));
        }
        Action::Tray => {
            p.add(egui::Shape::line(
                vec![at(-5., 2.), at(0., -3.), at(5., 2.)],
                (1.9, ink),
            ));
        }
        Action::Microphone => {
            let col = match status.mic {
                Some(true) => Color32::from_rgb(255, 105, 121),
                None => crate::paint::alpha(ink, 0.6),
                _ => ink,
            };
            p.rect_filled(Rect::from_center_size(at(0., -3.), vec2(6.6, 11.)), 4., col);
            let mut v = vec![at(-6., -2.)];
            for i in 0..=16 {
                let a = i as f32 * std::f32::consts::PI / 16.;
                v.push(at(-6. * a.cos(), -1. + 6. * a.sin()));
            }
            v.push(at(6., -2.));
            p.add(egui::Shape::line(v, (1.6, col)));
            p.line_segment([at(0., 5.), at(0., 8.5)], (1.6, col));
            if status.mic == Some(true) {
                p.line_segment([at(-8., -8.), at(8., 8.)], (2., col));
            }
        }
        Action::Power => {
            let n = status.battery.unwrap_or(0).min(100);
            let col = if status.charging {
                Color32::from_rgb(62, 207, 123)
            } else if n <= 20 {
                Color32::from_rgb(255, 172, 67)
            } else {
                ink
            };
            let r = Rect::from_center_size(at(-17., 0.), vec2(19., 11.));
            p.rect_stroke(r, 3., (1.2, crate::paint::alpha(ink, 0.8)), stroke);
            p.rect_filled(Rect::from_center_size(at(-5.7, 0.), vec2(1.8, 5.)), 1., ink);
            let mut fill = r.shrink(2.);
            fill.max.x = fill.min.x + fill.width() * n as f32 / 100.;
            if n > 0 {
                p.rect_filled(fill, 1., col);
            }
            if status.charging {
                visual::glyph(
                    ui,
                    "zap",
                    Rect::from_center_size(r.center(), Vec2::splat(12.)),
                    Color32::from_rgb(11, 53, 38),
                );
            }
            ink_text(ui, at(14., 0.), &format!("{n}%"), 11., ink, W::Semibold);
        }
        Action::Volume => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    at(-9., -3.),
                    at(-6., -3.),
                    at(-1., -7.),
                    at(-1., 7.),
                    at(-6., 3.),
                    at(-9., 3.),
                ],
                ink,
                egui::Stroke::NONE,
            ));
            if status.volume.is_some_and(|v| !v.1) {
                for radius in [5., 8.] {
                    let pts = (0..=10)
                        .map(|i| {
                            let a = (i as f32 - 5.) * 0.18;
                            at(radius * a.cos(), radius * a.sin())
                        })
                        .collect();
                    p.add(egui::Shape::line(pts, (1.5, ink)));
                }
            } else {
                line(at(3., -3.), at(9., 3.));
                line(at(3., 3.), at(9., -3.));
            }
        }
        _ => {}
    }
}
