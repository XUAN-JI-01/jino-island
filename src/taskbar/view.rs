use super::*;
use crate::extras::{
    setting_row, settings_card, settings_hint, settings_label, settings_segmented,
};
use egui::{Align2, CursorIcon, Sense};

fn ink_text(ui: &Ui, at: egui::Pos2, s: &str, size: f32, color: Color32, w: W) {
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
            } else if dark {
                Color32::from_rgba_unmultiplied(5, 8, 15, if look.classic { 239 } else { 166 })
            } else {
                Color32::from_rgba_unmultiplied(244, 248, 255, if look.classic { 245 } else { 202 })
            }
        },
        |c| c.surface,
    );
    let radius = b.height().min(b.width()) * 0.5;
    p.rect_filled(b, radius, fill);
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
            (1., crate::paint::alpha(glint, 0.13)),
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
        look: Look,
        active: isize,
        time: &str,
        timer: bool,
        live: bool,
    ) -> Option<Action> {
        let p = ui.painter();
        let (ink, accent) = paint_capsule(ui, b, look);
        let y = b.center().y;
        let at = |x: f32| pos2(b.left() + x, y);
        let box_at = |x: f32, w: f32| Rect::from_center_size(at(x), vec2(w, b.height() - 8.));
        let mut action = None;
        let home = ui.interact(
            end_button(at(END_INSET)),
            ui.id().with("dock-home"),
            if live { Sense::click() } else { Sense::hover() },
        );
        let eye_hover = live && home.hovered();
        p.rect_filled(
            Rect::from_center_size(at(END_INSET), vec2(32., 26.)),
            13.,
            crate::paint::alpha(accent, if eye_hover { 0.26 } else { 0.12 }),
        );
        let eye = if eye_hover { ink } else { accent };
        visual::eyes(p, at(END_INSET), eye, 2.);
        if home.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            action = Some(Action::Home);
        }
        divider(ui, b.left() + 48., y, ink);
        let n = self.items.len();
        let max_offset = n.saturating_sub(l.slots);
        self.offset = self.offset.min(max_offset);
        let mut start = 54.;
        if l.overflow {
            let wheel = ui.input(|i| i.raw_scroll_delta.y + i.raw_scroll_delta.x);
            if live && ui.rect_contains_pointer(b) && wheel.abs() > 0.1 {
                self.offset = self
                    .offset
                    .saturating_add_signed(if wheel < 0. { 1 } else { -1 })
                    .min(max_offset);
            }
            for (x, forward) in [(64., false), (85. + l.pitch * l.slots as f32, true)] {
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
            let t = if live && motion {
                ui.ctx().animate_bool_with_time(id.with("lift"), over, 0.16)
            } else {
                u8::from(over) as f32
            };
            let center = at(x) - vec2(0., 1. + t * 2.);
            let pitch = l.pitch;
            let size = (pitch * 0.69).round() + t * 3.
                - if resp.is_pointer_button_down_on() {
                    1.5
                } else {
                    0.
                };
            let tile = Rect::from_center_size(center, Vec2::splat(pitch - 3.));
            if selected || t > 0.001 {
                p.rect_filled(
                    tile,
                    pitch * 0.28,
                    crate::paint::alpha(
                        if selected { accent } else { ink },
                        if selected { 0.16 + 0.08 * t } else { 0.1 * t },
                    ),
                );
            }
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
                let badge = icon.right_top() + vec2(-2., 3.);
                p.circle_filled(badge, 7., Color32::from_rgb(224, 65, 81));
                p.hline(badge.x - 3. ..=badge.x + 3., badge.y, (1.6, Color32::WHITE));
            }
            if !row.windows.is_empty() {
                let marker = pos2(center.x, b.bottom() - 5.5);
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
        let mut right = b.width() - 49.;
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
            let clock_rect = box_at(right - 33., 66.);
            if live && self.confirm.is_some() {
                ink_text(
                    ui,
                    clock_rect.center(),
                    crate::tr!("再按移除", "Unpin?"),
                    10.,
                    ink,
                    W::Semibold,
                );
            } else if let Some(name) = hovered {
                let mut job = crate::paint::island_text(name, 12., ink, W::Semibold);
                job.wrap = egui::text::TextWrapping::truncate_at_width(64.);
                let g = p.layout_job(job);
                p.galley(
                    clock_rect.center() - g.mesh_bounds.center().to_vec2(),
                    g,
                    ink,
                );
            } else {
                ink_text(
                    ui,
                    clock_rect.center(),
                    time,
                    15.,
                    if timer { accent } else { ink },
                    W::Bold,
                );
            }
            if live
                && ui
                    .interact(clock_rect, ui.id().with("dock-clock"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
            {
                action = Some(Action::Time);
            }
            right -= 66.;
        }
        if n > 0 {
            divider(ui, b.left() + right, y, ink);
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
            let mut layout = Layout::new(pref, pins.len(), b.width() - 12.);
            let count = if layout.overflow {
                ((b.width() - 12. - if layout.clock { 176. } else { 110. }) / layout.pitch)
                    .floor()
                    .max(0.) as usize
            } else {
                pins.len()
            };
            let show = count.min(pins.len()).min(32);
            layout = Layout::new(pref, show, b.width() - 12.);
            preview.items = group(&pins[..show], vec![], &Links::new(), false, &[]);
            let bounds = Rect::from_center_size(b.center(), vec2(layout.width, layout.height));
            preview.draw(ui, bounds, layout, look, 0, "09:41", false, false);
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
            setting_row(
                ui,
                crate::tr!("离开后收起", "Auto-hide"),
                crate::tr!(
                    "移开鼠标后收成短条，靠近短条时展开。",
                    "Move away to fold. Hover over the handle to expand."
                ),
                &mut pref.fold,
            );
            setting_row(
                ui,
                crate::tr!("时钟与专注", "Clock and focus"),
                crate::tr!(
                    "点击时钟打开日历，专注时显示倒计时。",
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
