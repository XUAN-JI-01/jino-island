use super::{
    egui, settings_apply_style, settings_navigation, settings_tab_module, settings_tab_title, App,
    Brush, Color32, SETTINGS_TAB_APPEARANCE, SETTINGS_TAB_HOME, SETTINGS_TAB_PAGES,
    SETTINGS_TAB_POSITION, SETTINGS_TAB_PRIVACY, SETTINGS_TAB_WIRELESS,
};
use crate::app::{
    CALENDAR_PAGE, MAIL_PAGE, PAYROLL_PAGE, PERFORMANCE_PAGE, QUOTA_PAGE, WEATHER_PAGE,
};
use crate::model::Settings;
use egui::{Ui, ViewportCommand, ViewportId};
use std::sync::Arc;

fn window_options() -> egui::ViewportBuilder {
    egui::ViewportBuilder::default()
        .with_inner_size([880., 680.])
        .with_min_inner_size([600., 450.])
        .with_window_level(egui::WindowLevel::Normal)
        .with_icon(crate::theme::app_icon())
        .with_title(crate::tr!(
            "Jino的小岛设置",
            "Jino的小岛 Settings"
        ))
        .with_active(false)
        .with_visible(false)
}
struct ViewStyle {
    base: Arc<egui::Style>,
    styled: Arc<egui::Style>,
    dark: bool,
    accent: Color32,
}
fn window_style(
    ctx: &egui::Context,
    base: &Arc<egui::Style>,
    dark: bool,
    accent: Color32,
) -> Arc<egui::Style> {
    let key = egui::Id::new("settings-semantic-style");
    if let Some(previous) = ctx.data(|d| d.get_temp::<Arc<ViewStyle>>(key)) {
        if previous.dark == dark && previous.accent == accent && Arc::ptr_eq(&previous.base, base) {
            return previous.styled.clone();
        }
    }
    let mut styled = (**base).clone();
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.selection.bg_fill = accent.gamma_multiply(0.35);
    visuals.selection.stroke.color = accent;
    visuals.hyperlink_color = accent;
    visuals.widgets.noninteractive.bg_stroke = if dark {
        egui::Stroke::NONE
    } else {
        egui::Stroke::new(1., Color32::from_rgb(226, 229, 234))
    };
    styled.visuals = visuals;
    let styled = Arc::new(styled);
    ctx.data_mut(|d| {
        d.insert_temp(
            key,
            Arc::new(ViewStyle {
                base: base.clone(),
                styled: styled.clone(),
                dark,
                accent,
            }),
        )
    });
    styled
}
impl App {
    pub fn settings_ui(&mut self, ctx: &egui::Context, autostart: bool) {
        if !self.module_on(MAIL_PAGE) {
            self.mail.form.open = false;
            self.mail.form.password.clear();
        }
        if !self.module_on(CALENDAR_PAGE) {
            self.calendar.form.dismiss_add_dialog();
        }
        if !self.module_on(QUOTA_PAGE) && self.quota.connect_open {
            self.quota_close_connection();
        }
        if !self.settings_open {
            self.window_layout().close();
            self.weather_source.close();
            return;
        }
        let id = ViewportId::from_hash_of("daozai-settings");
        let focus = std::mem::take(&mut self.settings_focus_requested);
        let opening = self.window_layout().open();
        ctx.show_viewport_immediate(id, window_options(), |ctx, _| {
            if !opening || !self.window_layout().restore(ctx, &self.displays) {
                self.window_layout().observe(ctx);
            }
            let system = crate::settings_theme::windows_colors(ctx);
            #[cfg(all(windows, not(test)))]
            crate::settings_window::caption_backdrop(ctx, opening, system.contrast.is_some());
            let dark = if let Some(contrast) = system.contrast {
                egui::Rgba::from(contrast.surface).intensity()
                    < egui::Rgba::from(contrast.text).intensity()
            } else {
                self.settings.settings_theme.dark(system.dark)
            };
            let base = ctx.style();
            ctx.set_style(window_style(ctx, &base, dark, system.accent(dark)));
            let theme_id = egui::Id::new("settings-native-dark");
            let was_dark = ctx.data(|d| d.get_temp::<bool>(theme_id));
            if opening || was_dark != Some(dark) {
                ctx.send_viewport_cmd(ViewportCommand::SetTheme(if dark {
                    egui::SystemTheme::Dark
                } else {
                    egui::SystemTheme::Light
                }));
                ctx.data_mut(|d| d.insert_temp(theme_id, dark));
            }
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
            if focus {
                for command in [
                    ViewportCommand::Visible(true),
                    ViewportCommand::Minimized(false),
                    ViewportCommand::Focus,
                ] {
                    ctx.send_viewport_cmd(command);
                }
            }
            if ctx.input(|i| i.viewport().close_requested()) {
                self.settings_open = false;
                self.quota_close_connection();
                self.calendar.form.dismiss_add_dialog();
                self.mail.form.open = false;
                self.mail.form.password.clear();
            }
            // Retain one small structured snapshot for an open window. Idle frames compare the
            // fields directly, including lists, without allocating two formatted copies.
            let saved_id = egui::Id::new("settings-saved-values");
            let previous = ctx
                .data_mut(|d| d.get_temp::<Arc<Settings>>(saved_id))
                .unwrap_or_else(|| {
                    let snapshot = Arc::new(self.settings.clone());
                    ctx.data_mut(|d| d.insert_temp(saved_id, snapshot.clone()));
                    snapshot
                });
            self.settings_sidebar(ctx);
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(Brush::Surface.get(ctx))
                        .inner_margin(egui::Margin::symmetric(22, 16)),
                )
                .show(ctx, |ui| {
                    settings_apply_style(ui);
                    if focus {
                        settings_navigation::dismiss_search(ctx);
                    }
                    if settings_navigation::toolbar(self, ui, opening) {
                        return;
                    }
                    ui.add_space(8.);
                    self.settings_heading(ui);
                    ui.add_space(10.);
                    self.settings_body(ui, autostart);
                });
            self.avoidance.dialog(ctx, &mut self.settings);
            if *previous != self.settings {
                self.settings.save();
                ctx.request_repaint_of(ViewportId::ROOT);
                ctx.data_mut(|d| d.insert_temp(saved_id, Arc::new(self.settings.clone())));
            }
            if !self.settings_open {
                ctx.data_mut(|d| {
                    d.remove::<Arc<Settings>>(saved_id);
                    d.remove::<Arc<ViewStyle>>(egui::Id::new("settings-semantic-style"));
                });
            }
            ctx.set_style(base);
        });
        if !self.settings_open {
            self.window_layout().close();
        }
        if self.settings_open && self.module_on(WEATHER_PAGE) {
            self.weather_tutorial_ui(ctx);
        } else {
            self.weather_source.close();
        }
    }
    fn settings_heading(&mut self, ui: &mut Ui) {
        let heading = |ui: &Ui, text: &str| {
            egui::RichText::new(text)
                .font(crate::theme::font(25.,crate::theme::W::Bold))
                .strong()
                .color(Brush::Text.get(ui.ctx()))
        };
        ui.horizontal(|ui| {
            ui.label(heading(ui, settings_tab_title(self.settings_tab)));
            if self.settings_tab == SETTINGS_TAB_PRIVACY {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .link(crate::tr!("恢复默认颜色", "Restore default colors"))
                        .clicked()
                    {
                        self.settings.dabai.indicator_colors = Default::default();
                    }
                });
            }
        });
    }
    fn settings_body(&mut self, ui: &mut Ui, autostart: bool) {
        let tab = self.settings_tab;
        let scroll = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt(("settings-scroll", tab));
        scroll.show(ui, |ui| {
            ui.set_width((ui.available_width() - 12.).max(240.));
            match tab {
                0 => self.general_preferences(ui, autostart),
                1 => self.music_preferences(ui),
                2 => self.focus_preferences(ui),
                3 => self.health_preferences(ui),
                4 => self.task_preferences(ui),
                5 => self.shelf_preferences(ui),
                super::SETTINGS_TAB_CLIPBOARD => self.clipboard_preferences(ui),
                6 | 7 => self.messaging_preferences(ui),
                8 => self.calendar_preferences(ui),
                11 => {
                    let on = self.settings_feature_header(
                        ui,
                        QUOTA_PAGE,
                        crate::tr!(
                            "每 3 分钟自动更新剩余额度",
                            "Refresh remaining usage every 3 minutes"
                        ),
                    );
                    ui.add_space(4.);
                    ui.add_enabled_ui(on, |ui| {
                        self.quota_settings(ui);
                    });
                }
                12 => {
                    let on = self.settings_feature_header(
                        ui,
                        WEATHER_PAGE,
                        crate::tr!(
                            "当地天气与七日预报",
                            "Local weather and a seven-day forecast"
                        ),
                    );
                    ui.add_space(4.);
                    ui.add_enabled_ui(on, |ui| self.weather_settings(ui));
                }
                15 => {
                    let on = self.settings_feature_header(
                        ui,
                        PERFORMANCE_PAGE,
                        crate::tr!(
                            "查看硬件负载和实时吞吐量",
                            "Hardware load and throughput in real time"
                        ),
                    );
                    ui.add_enabled_ui(on, |ui| self.performance_settings(ui));
                }
                19 => self.agent_settings(ui),
                20 => {
                    let on = self.settings_feature_header(
                        ui,
                        PAYROLL_PAGE,
                        crate::tr!(
                            "按月薪与实际排班估算",
                            "Estimate earnings from your salary and work schedule"
                        ),
                    );
                    ui.add_enabled_ui(on, |ui| self.payroll_settings(ui));
                }
                SETTINGS_TAB_WIRELESS => self.wireless_preferences(ui),
                SETTINGS_TAB_PAGES => self.page_preferences(ui),
                super::SETTINGS_TAB_MARKET => self.market_settings(ui),
                SETTINGS_TAB_APPEARANCE => self.appearance_preferences(ui),
                SETTINGS_TAB_POSITION => self.position_preferences(ui),
                SETTINGS_TAB_HOME => self.home_shortcut_settings(ui),
                super::SETTINGS_TAB_DOCK => self.taskbar_settings(ui),
                SETTINGS_TAB_PRIVACY => self.privacy_indicator_settings(ui),
                _ => self.about_settings(ui),
            }
            if let Some(module) = settings_tab_module(tab).filter(|&p| p != MAIL_PAGE) {
                self.settings_sidebar_preference(ui, module);
            }
        });
    }
}
