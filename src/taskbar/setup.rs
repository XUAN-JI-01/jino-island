//! First run and Settings share the same live, hoverable native Dock preview.
use super::*;
use crate::{
    display_layout::Display,
    locale::Language,
    model::{Settings, Skin},
    paint::{alpha, Card, H},
};
const WIDE: f32 = 556.;
const HIGH: f32 = 462.;
const LAST: usize = 4;
const X: f32 = 36.;
const RIGHT: f32 = WIDE - X;
const WHITE: Color32 = Color32::WHITE;
const MUTED: Color32 = Color32::from_rgb(186, 196, 213);
#[derive(Default)]
pub(super) struct Guide {
    pub(super) page: usize,
    placed: Option<(i32, i32, i32, i32, bool)>,
}
fn choice(
    c: &Card,
    y: f32,
    tag: &str,
    label: &str,
    options: &[&str],
    selected: usize,
    accent: Color32,
) -> usize {
    c.centered_text(X, y, label, 14., W::Semibold, WHITE, H::Left);
    let span = 322.;
    let mut result = selected;
    let start = RIGHT - span;
    c.fill(
        start,
        y - 19.,
        span,
        38.,
        14.,
        Color32::from_white_alpha(15),
    );
    let w = (span - 8.) / options.len() as f32;
    for (i, name) in options.iter().enumerate() {
        let x = start + 4. + i as f32 * w;
        let r = c
            .hit(x, y - 16., w, 32., ("setup", tag, i))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = i == selected;
        if on || r.hovered() {
            c.fill(
                x,
                y - 15.,
                w,
                30.,
                10.,
                if on {
                    alpha(accent, 0.32)
                } else {
                    Color32::from_white_alpha(20)
                },
            );
        }
        if on {
            c.stroke(x, y - 15., w, 30., 10., 0.8, alpha(accent, 0.60));
        }
        c.centered_text(
            x + w / 2.,
            y,
            &c.fit(name, 13., W::Semibold, w - 8.),
            13.,
            W::Semibold,
            if on { WHITE } else { MUTED },
            H::Center,
        );
        r.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, *name)
        });
        if r.clicked() {
            result = i;
        }
    }
    result
}
fn action(c: &Card, x: f32, w: f32, id: usize, text: &str, accent: Option<Color32>) -> bool {
    let y = 411.;
    let r = c
        .hit(x, y - 21., w, 42., ("setup-button", id))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let (hover, press) = c.hover_t(&r);
    let b = c.scaled(x + w / 2., y, 1. + 0.02 * hover - 0.045 * press);
    let bg = accent.unwrap_or(Color32::from_white_alpha(if r.hovered() { 36 } else { 18 }));
    let ink = if accent.is_some() && (bg.r() as u32 * 3 + bg.g() as u32 * 6 + bg.b() as u32) > 1560
    {
        Color32::from_gray(16)
    } else {
        WHITE
    };
    b.fill(x, y - 21., w, 42., 16., bg);
    b.centered_text(x + w / 2., y, text, 14., W::Semibold, ink, H::Center);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text));
    r.clicked()
}
impl Guide {
    // A full-screen application can temporarily remove this viewport.
    // Re-attach to the new HWND when Windows restores the desktop.
    pub(super) fn suspend(&mut self) {
        self.placed = None;
    }
    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        d: &Display,
        prefs: &mut Settings,
        state: &mut Runtime,
    ) -> bool {
        let screen = d.work;
        let (w, h) = (screen.right - screen.left, screen.bottom - screen.top);
        let scale = d.scale(ctx.zoom_factor()).max(0.5);
        let k = scale
            .min((w - 32) as f32 / WIDE)
            .min((h - 32) as f32 / HIGH)
            .max(0.35);
        let (width, height) = ((k * WIDE).round() as i32, (k * HIGH).round() as i32);
        let (x, y) = (screen.left + (w - width) / 2, screen.top + (h - height) / 2);
        let title = "Jino · Dock Setup";
        let id = egui::ViewportId::from_hash_of(title);
        let builder = egui::ViewportBuilder::default()
            .with_title(title)
            .with_taskbar(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_active(false)
            .with_visible(false)
            .with_inner_size([width as f32 / scale, height as f32 / scale])
            .with_position([x as f32 / scale, y as f32 / scale]);
        let mut done = false;
        ctx.show_viewport_immediate(id, builder, |child, _| {
            if child.viewport_id() != id {
                return;
            }
            let key = (x, y, width, height, prefs.exclude_from_capture);
            if self.placed != Some(key) {
                if native::place(
                    title,
                    x,
                    y,
                    width,
                    height,
                    key.4,
                    true,
                    Some((native::Popup::Tray, (52. * k) as i32)),
                )
                .is_none()
                {
                    ctx.request_repaint();
                    return;
                }
                self.placed = Some(key);
                child.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(child, |ui| {
                    done = self.draw(ui, prefs, state)
                        || child.input(|i| i.viewport().close_requested());
                });
        });
        if done {
            ctx.request_repaint();
        }
        done
    }
    pub(super) fn draw(&mut self, ui: &Ui, prefs: &mut Settings, state: &mut Runtime) -> bool {
        let b = ui.max_rect();
        let scale = (b.width() / WIDE).min(b.height() / HIGH);
        let c = Card::new(ui, b.min, b).scaled(0., 0., scale);
        let accent = crate::settings_theme::windows_colors(ui.ctx()).accent(true);
        let page = self.page;
        c.fill(0., 0., WIDE, HIGH, 26., Color32::from_rgb(24, 28, 36));
        c.stroke(0., 0., WIDE, HIGH, 26., 1., Color32::from_white_alpha(50));
        c.fill(X, 25., 50., 28., 14., Color32::from_rgb(7, 9, 13));
        visual::eyes(&c.painter, c.pos(X + 25., 39.), WHITE, 3. * scale);
        c.centered_text(X + 61., 39., "Jino Dock", 14., W::Bold, WHITE, H::Left);
        let mut x = RIGHT - 80.;
        for n in 0..=LAST {
            let size = if n == page { 24. } else { 6. };
            c.fill(
                x,
                36.,
                size,
                6.,
                3.,
                if n == page {
                    accent
                } else {
                    Color32::from_white_alpha(64)
                },
            );
            x += size + 8.;
        }
        let (title, note) = match page {
            0 => (
                crate::tr!("欢迎使用 Jino Dock", "Welcome to Jino Dock"),
                crate::tr!(
                    "小岛在上，程序坞在下。试试把指针移到下方的图标上。",
                    "Move your pointer over the icons below to try the Dock."
                ),
            ),
            1 => (
                crate::tr!("选择玻璃外观", "Choose your glass"),
                crate::tr!(
                    "小岛和程序坞共用一种材质，切换时一起变化。",
                    "The island and Dock share the same glass material."
                ),
            ),
            2 => (
                crate::tr!("调整图标和动效", "Icons and motion"),
                crate::tr!(
                    "悬停时相邻图标会让位，移开后回到原处。",
                    "Hover to magnify an app and move its neighbors aside."
                ),
            ),
            3 => (
                crate::tr!("安排程序坞的位置", "Place your Dock"),
                crate::tr!(
                    "跟随边缘时，在目标屏幕的底部稍停即可切换。",
                    "Pause at a display’s bottom edge to move the Dock there."
                ),
            ),
            _ => (
                crate::tr!("程序坞已就绪", "Your Dock is ready"),
                crate::tr!(
                    "点击网络或音量打开控制中心，点击时间查看日历。",
                    "Click network or volume for controls, or the clock for Calendar."
                ),
            ),
        };
        c.centered_text(X, 89., title, 26., W::Bold, WHITE, H::Left);
        c.centered_text(X, 126., note, 13.5, W::Regular, MUTED, H::Left);
        let p = &mut prefs.dabai.taskbar;
        let toggles = [crate::tr!("关", "Off"), crate::tr!("开", "On")];
        match page {
            0 => {
                let language = choice(
                    &c,
                    180.,
                    "language",
                    crate::tr!("界面语言", "Language"),
                    &["简体中文", "English"],
                    (prefs.language == Language::English) as usize,
                    accent,
                );
                let next = if language == 1 {
                    Language::English
                } else {
                    Language::Chinese
                };
                if prefs.language != next {
                    prefs.language = next;
                    crate::locale::set(next);
                    ui.ctx().request_repaint();
                }
                c.centered_text(
                    X,
                    228.,
                    crate::tr!(
                        "完成后，右键点击程序坞空白处可随时调整。",
                        "Right-click the Dock background later to change settings."
                    ),
                    13.,
                    W::Regular,
                    MUTED,
                    H::Left,
                );
            }
            1 => {
                let skins = [Skin::Liquid, Skin::GlassDark, Skin::GlassLight];
                let current = skins.iter().position(|v| *v == prefs.skin).unwrap_or(3);
                let index = choice(
                    &c,
                    173.,
                    "glass",
                    crate::tr!("玻璃外观", "Material"),
                    &[
                        crate::tr!("液态玻璃", "Liquid"),
                        crate::tr!("深色", "Dark"),
                        crate::tr!("浅色", "Light"),
                    ],
                    current,
                    accent,
                );
                if index != current {
                    prefs.skin = skins[index];
                    prefs.glass_blur = prefs.skin == Skin::GlassDark;
                    prefs.dabai.atmosphere.pack = 0;
                    ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                }
                p.glass_tiles = choice(
                    &c,
                    225.,
                    "tiles",
                    crate::tr!("玻璃图标", "Glass tiles"),
                    &toggles,
                    p.glass_tiles as usize,
                    accent,
                ) == 1;
            }
            2 => {
                let sizes = [85, 100, 115];
                let old = sizes.iter().position(|v| *v == p.size).unwrap_or(3);
                let val = choice(
                    &c,
                    173.,
                    "size",
                    crate::tr!("图标大小", "Icon size"),
                    &[
                        crate::tr!("小", "Small"),
                        crate::tr!("中", "Medium"),
                        crate::tr!("大", "Large"),
                    ],
                    old,
                    accent,
                );
                if old != val {
                    p.size = sizes[val];
                }
                p.magnify = choice(
                    &c,
                    225.,
                    "magnify",
                    crate::tr!("悬停放大", "Magnification"),
                    &toggles,
                    p.magnify as usize,
                    accent,
                ) == 1;
            }
            3 => {
                let displays = ["edge", "", "all"];
                let old = displays.iter().position(|v| *v == p.display).unwrap_or(3);
                let val = choice(
                    &c,
                    173.,
                    "display",
                    crate::tr!("显示屏", "Display"),
                    &[
                        crate::tr!("跟随边缘", "Follow edge"),
                        crate::tr!("主屏", "Primary"),
                        crate::tr!("所有屏幕", "All screens"),
                    ],
                    old,
                    accent,
                );
                if old != val {
                    p.display = displays[val].into();
                }
                let old = if p.hidden {
                    3
                } else if p.fold {
                    2
                } else if p.smart {
                    1
                } else {
                    0
                };
                let val = choice(
                    &c,
                    225.,
                    "visibility",
                    crate::tr!("显示方式", "Visibility"),
                    &[
                        crate::tr!("常驻", "Always"),
                        crate::tr!("避让", "Dodge"),
                        crate::tr!("收起", "Fold"),
                        crate::tr!("隐藏", "Hide"),
                    ],
                    old,
                    accent,
                );
                p.smart = val == 1;
                p.fold = val == 2;
                p.hidden = val == 3;
            }
            _ => {
                for (i, (key, label)) in [
                    (
                        "grip-vertical",
                        crate::tr!(
                            "按住图标拖动排序，右键管理应用。",
                            "Hold and drag to reorder. Right-click an app for options."
                        ),
                    ),
                    (
                        "settings-2",
                        crate::tr!(
                            "在控制中心点击铅笔，再点两个快捷按钮即可互换位置。",
                            "Use the pencil in Control Center, then tap two tiles to swap."
                        ),
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    let y = 177. + 44. * i as f32;
                    crate::desk_ui::icon(&c, key, X, y - 10., 20., accent);
                    c.centered_text(X + 32., y, label, 13., W::Regular, WHITE, H::Left);
                }
            }
        }
        let look = Look::new(
            prefs.skin,
            !matches!(prefs.skin, Skin::GlassLight | Skin::Cream),
        )
        .preview();
        view::preview_dock(
            ui,
            c.rect(X, 263., RIGHT - X, 103.),
            look,
            p,
            state,
            (prefs.dabai.wave_rgb, prefs.dabai.wave_flow),
        );
        let back = action(
            &c,
            X,
            98.,
            0,
            if page == 0 {
                crate::tr!("跳过", "Skip")
            } else {
                crate::tr!("上一步", "Back")
            },
            None,
        );
        let next = action(
            &c,
            RIGHT - 128.,
            128.,
            1,
            if page == LAST {
                crate::tr!("完成", "Finish")
            } else if page == 0 {
                crate::tr!("开始设置", "Start setup")
            } else {
                crate::tr!("下一步", "Next")
            },
            Some(accent),
        );
        if back && page > 0 {
            self.page -= 1;
        }
        if next && page < LAST {
            self.page += 1;
        }
        if next || back {
            ui.ctx().request_repaint();
        }
        (back && page == 0) || (next && page == LAST)
    }
}
