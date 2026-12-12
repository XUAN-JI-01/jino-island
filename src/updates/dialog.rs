use super::{download, Event, Release, State};
use crate::theme;
use eframe::egui::{self, Color32, Context, RichText, Ui, ViewportCommand};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

#[derive(Copy, Clone, Debug, PartialEq)]
enum Action {
    Later,
    Download,
    Cancel,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_dialog_buttons_follow_download_state_without_launching_a_window() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        crate::locale::set(crate::locale::Language::Chinese);
        let mut tick = 0u32;
        for (phase, package_available, label, expected) in [
            (Phase::Offered, true, "稍后", Some(Action::Later)),
            (Phase::Offered, true, "下载并安装", Some(Action::Download)),
            (Phase::Offered, false, "下载并安装", None),
            (
                Phase::Downloading(0.65),
                true,
                "取消下载",
                Some(Action::Cancel),
            ),
            (Phase::Restarting, true, "正在准备重启…", None),
        ] {
            let release = Release {
                version: "v3.1.0".into(),
                notes: "- 测试记录".into(),
                page: String::new(),
                package: package_available.then(|| super::super::Package {
                    url: String::new(),
                    size: 1,
                    hash: String::new(),
                }),
                retry_at: None,
            };
            let dialog = Dialog {
                release: &release,
                phase,
                logo: egui::TextureId::default(),
                status: "",
            };
            let mut frame = |events| {
                tick += 1;
                let input = egui::RawInput {
                    time: Some(f64::from(tick) / 60.),
                    events,
                    focused: true,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(520., 416.),
                    )),
                    ..Default::default()
                };
                let mut action = None;
                let output = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| action = dialog.content(ui));
                });
                (output, action)
            };
            let _ = frame(vec![]);
            let (output, idle) = frame(vec![]);
            assert_eq!(idle, None);
            let pos = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"));
            frame(vec![egui::Event::PointerMoved(pos)]);
            let click = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(vec![click(true)]);
            assert_eq!(
                frame(vec![click(false)]).1,
                expected,
                "{label}, has package {package_available}"
            );
        }
    }
}
#[derive(Copy, Clone)]
enum Phase {
    Offered,
    Downloading(f32),
    Restarting,
}
struct Dialog<'a> {
    release: &'a Release,
    status: &'a str,
    phase: Phase,
    logo: egui::TextureId,
}
impl Dialog<'_> {
    fn heading(&self, ui: &mut Ui) {
        ui.horizontal(|row| {
            row.image((self.logo, egui::Vec2::splat(50.)));
            row.add_space(5.);
            row.vertical(|text| {
                text.label(
                    RichText::new(crate::tr!(
                        "Jino的小岛有新版本了",
                        "A Jino Island update is available"
                    ))
                    .font(theme::font(21., theme::W::Semibold)),
                );
                text.horizontal(|versions| {
                    let current =
                        option_env!("DAOZAI_BUILD_LABEL").unwrap_or(env!("CARGO_PKG_VERSION"));
                    versions.weak(current);
                    versions.weak("→");
                    versions.colored_label(theme::BLUE, &self.release.version);
                });
            });
        });
    }
    fn notes(&self, ui: &mut Ui) {
        egui::Frame::new()
            .fill(Color32::from_rgb(35, 35, 39))
            .corner_radius(12.)
            .inner_margin(14.)
            .show(ui, |body| {
                body.set_min_width(body.available_width());
                body.label(
                    RichText::new(crate::tr!("本次更新", "What's new"))
                        .size(12.)
                        .color(theme::GRAY),
                );
                egui::ScrollArea::vertical()
                    .id_salt("update-notes")
                    .max_height(96.)
                    .min_scrolled_height(96.)
                    .auto_shrink([false, false])
                    .show(body, |notes| {
                        if self.release.notes.trim().is_empty() {
                            notes.label(crate::tr!("新版本已准备好。", "This release is ready."));
                        }
                        for line in self.release.notes.lines().map(str::trim) {
                            if line.is_empty() {
                                notes.add_space(3.);
                                continue;
                            }
                            if let Some(title) = line.strip_prefix('#') {
                                notes.strong(title.trim_start_matches('#').trim());
                            } else if let Some(item) =
                                line.strip_prefix("- ").or_else(|| line.strip_prefix("* "))
                            {
                                notes.horizontal_wrapped(|item_row| {
                                    item_row.label("•");
                                    item_row.label(item);
                                });
                            } else {
                                notes.label(line);
                            }
                        }
                    });
            });
    }
    fn actions(&self, ui: &mut Ui) -> Option<Action> {
        match self.phase {
            Phase::Downloading(progress) => {
                ui.add(
                    egui::ProgressBar::new(progress)
                        .desired_height(8.)
                        .fill(theme::BLUE),
                );
                ui.horizontal(|row|{
                    let caption=if progress>=1.{crate::tr!("正在校验安装包…","Verifying the download…").into()}else if progress>0.{crate::tr!("正在下载更新 · {:.0}%","Downloading update · {:.0}%";progress*100.)}
                        else{crate::tr!("正在连接下载服务器…","Connecting to the download server…").to_owned()};
                    row.weak(caption);
                    row.button(crate::tr!("取消下载","Cancel download")).clicked().then_some(Action::Cancel)
                }).inner
            }
            Phase::Offered | Phase::Restarting => {
                let ready = matches!(self.phase, Phase::Offered);
                ui.horizontal(|row| {
                    let later = egui::Button::new(crate::tr!("稍后", "Later"))
                        .min_size(egui::vec2(110., 39.));
                    let postpone = row.add_enabled(ready, later).clicked();
                    let label = if ready {
                        crate::tr!("下载并安装", "Download and install")
                    } else {
                        crate::tr!("正在准备重启…", "Preparing to restart…")
                    };
                    let install = egui::Button::new(RichText::new(label).color(theme::WHITE))
                        .fill(theme::BLUE)
                        .min_size(egui::vec2(row.available_width(), 39.));
                    let accepted = row
                        .add_enabled(ready && self.release.package.is_some(), install)
                        .clicked();
                    if postpone {
                        Some(Action::Later)
                    } else {
                        accepted.then_some(Action::Download)
                    }
                })
                .inner
            }
        }
    }
    fn content(&self, ui: &mut Ui) -> Option<Action> {
        ui.spacing_mut().item_spacing = egui::vec2(10., 8.);
        ui.visuals_mut().override_text_color = Some(theme::WHITE);
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Body, theme::font(13., theme::W::Regular));
        ui.style_mut().text_styles.insert(
            egui::TextStyle::Button,
            theme::font(13., theme::W::Semibold),
        );
        self.heading(ui);
        ui.add_space(12.);
        self.notes(ui);
        ui.add_space(4.);
        let status = if self.status.is_empty() {
            crate::tr!(
                "更新后自动重启，设置和记录会保留。",
                "Your settings and history will be available after restart."
            )
        } else {
            self.status
        };
        ui.label(RichText::new(status).color(theme::DIM).size(11.5));
        let choice = self.actions(ui);
        ui.horizontal(|links| {
            let page = &self.release.page;
            links.hyperlink_to(
                crate::tr!("浏览器下载", "Download in browser"),
                self.release.package.as_ref().map_or(page, |p| &p.url),
            );
            links.weak("·");
            links.hyperlink_to(crate::tr!("查看发布说明", "Release notes"), page);
        });
        if self.release.package.is_none() {
            ui.weak(crate::tr!(
                "暂时无法校验更新包，可在发布页下载安装包。",
                "Visit the release page to get the installer."
            ));
        }
        choice
    }
    fn window(&self, ctx: &Context) -> Option<Action> {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let bounds = ui.max_rect().shrink(8.);
                #[cfg(windows)]
                super::clip_update_window(bounds, ctx.pixels_per_point());
                ui.painter().rect(
                    bounds,
                    22.,
                    Color32::from_rgb(25, 25, 28),
                    egui::Stroke::new(1., Color32::from_rgb(55, 55, 61)),
                    egui::StrokeKind::Inside,
                );
                let center = bounds.right_top() + egui::vec2(-28., 25.);
                let close_zone = egui::Rect::from_center_size(center, egui::Vec2::splat(28.));
                let title = egui::Rect::from_min_max(
                    bounds.min,
                    egui::pos2(close_zone.left() - 6., bounds.top() + 42.),
                );
                if ui
                    .interact(title, ui.id().with("update-drag"), egui::Sense::drag())
                    .drag_started()
                {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                let inner = egui::UiBuilder::new().max_rect(bounds.shrink2(egui::Vec2::splat(24.)));
                let action = ui
                    .scope_builder(inner, |content| self.content(content))
                    .inner;
                let close = ui
                    .interact(
                        close_zone,
                        ui.id().with("update-close"),
                        egui::Sense::click(),
                    )
                    .on_hover_text(crate::tr!("关闭", "Close"));
                if close.hovered() {
                    ui.painter().rect_filled(close_zone, 6., theme::BTN_HOVER);
                }
                ui.painter().text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    "×",
                    theme::font(18., theme::W::Regular),
                    theme::GRAY,
                );
                if close.clicked() && !matches!(self.phase, Phase::Restarting) {
                    Some(Action::Later)
                } else {
                    action
                }
            })
            .inner
    }
}
impl State {
    fn start_download(&mut self, ctx: &Context) {
        if self.rx.is_some() {
            return;
        }
        let Some(Ok(Some(version))) = &self.result else {
            return;
        };
        if version.package.is_none() {
            return;
        }
        // Copy notes and URLs once per confirmed download, never once per display frame.
        let version = version.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_flag = Arc::clone(&stop);
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        let task = std::thread::Builder::new()
            .name("dabai-update-download".into())
            .spawn(move || {
                let event = match download(&version, &tx, &worker_flag) {
                    Ok(folder) => Event::Ready(folder),
                    Err(reason) => Event::Failed(reason),
                };
                let _ = tx.send(event);
                wake.request_repaint();
            });
        match task {
            Ok(_) => {
                self.rx = Some(rx);
                self.cancel = Some(stop);
                self.feedback = Some(crate::app::feedback::Action::Updating);
                self.progress = 0.;
                self.message.clear();
            }
            Err(_) => {
                self.feedback = Some(crate::app::feedback::Action::UpdateFailed);
                self.message = crate::tr!(
                    "无法启动下载，请重试。",
                    "Could not start the download. Please retry."
                )
                .into();
            }
        }
    }
    pub(crate) fn dialog_ui(&mut self, ctx: &Context) {
        if !self.dialog_open {
            self.logo = None;
            return;
        }
        let Some(Ok(Some(release))) = &self.result else {
            return;
        };
        let logo = self
            .logo
            .get_or_insert_with(|| {
                let icon = theme::app_icon();
                let pixels = egui::ColorImage::from_rgba_unmultiplied(
                    [icon.width as usize, icon.height as usize],
                    &icon.rgba,
                );
                ctx.load_texture("update-logo", pixels, egui::TextureOptions::LINEAR)
            })
            .id();
        let phase = match (self.cancel.is_some(), self.rx.is_some()) {
            (true, _) => Phase::Downloading(self.progress),
            (false, true) => Phase::Restarting,
            _ => Phase::Offered,
        };
        let focus = std::mem::take(&mut self.focus_requested);
        let view = Dialog {
            release,
            status: &self.message,
            phase,
            logo,
        };
        let shell = egui::ViewportBuilder::default()
            .with_title(crate::tr!("Jino的小岛更新", "Jino Island Update"))
            .with_inner_size([520., 416.])
            .with_icon(theme::app_icon())
            .with_transparent(true)
            .with_decorations(false)
            .with_resizable(false)
            .with_active(true);
        let action = ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("daozai-update"),
            shell,
            |window, _| {
                if focus {
                    window.send_viewport_cmd(ViewportCommand::Minimized(false));
                    window.send_viewport_cmd(ViewportCommand::Focus);
                }
                if window.input(|i| i.viewport().close_requested()) {
                    if !matches!(phase, Phase::Restarting) {
                        return Some(Action::Later);
                    }
                    window.send_viewport_cmd(ViewportCommand::CancelClose);
                }
                if !matches!(phase, Phase::Offered) {
                    window.request_repaint_after(Duration::from_millis(100));
                }
                view.window(window)
            },
        );
        match action {
            Some(Action::Later) => self.dismiss(),
            Some(Action::Download) => self.start_download(ctx),
            Some(Action::Cancel) => {
                if let Some(flag) = &self.cancel {
                    flag.store(true, Ordering::Release);
                }
            }
            None => (),
        }
    }
}
