use super::account_forms::{input, modal, status};
use super::{
    egui, setting_choices, setting_row, settings_card, settings_color, settings_control_row,
    settings_hint, settings_label, App, Cmd,
};
use crate::app::CALENDAR_PAGE;
use crate::calendar::{self, Config, Provider};
use egui::{Color32, Ui};

impl App {
    pub(super) fn calendar_preferences(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 4.;
        let active = self.settings_feature_header(
            ui,
            CALENDAR_PAGE,
            crate::tr!(
                "月历、邮件邀请与工作日程",
                "Calendar, email invitations, and work events"
            ),
        );
        ui.add_enabled_ui(active, |ui| {
            settings_label(ui, crate::tr!("设置", "Settings"));
            settings_card(ui, |ui| {
                let prefs = &mut self.settings;
                setting_row(
                    ui,
                    crate::tr!("自动同步", "Auto Sync"),
                    crate::tr!(
                        "每 5 分钟更新日程；关闭后可点「立即同步」",
                        "Refresh events every 5 minutes. You can also sync manually."
                    ),
                    &mut prefs.calendar_auto_sync,
                );
                ui.separator();
                setting_choices(
                    ui,
                    crate::tr!("会议提前", "Alert Lead"),
                    &mut prefs.mail_ics,
                    [5, 15, 30],
                    crate::tr!("分钟", " min"),
                );
                settings_hint(
                    ui,
                    crate::tr!(
                        "与邮件中的会议邀请共用提醒，同一场会议只提醒一次。",
                        "Calendar and email invitations share one alert per meeting."
                    ),
                );
            });
            settings_label(ui, crate::tr!("日历账号", "Calendar Account"));
            settings_card(ui, |ui| self.calendar_account_card(ui));
        });
        if self.calendar.form.open {
            let ctx = ui.ctx().clone();
            if modal(
                egui::Id::new("settings-calendar-add").with("modal"),
                &ctx,
                460.,
                crate::tr!("添加日历", "Add Calendar"),
                |ui| self.calendar_account_editor(ui),
            ) {
                self.calendar.form.dismiss_add_dialog();
            }
        }
    }
    fn calendar_account_card(&mut self, ui: &mut Ui) {
        if let Some(config) = &self.calendar.config {
            let provider = config.provider;
            let n = self.calendar.events.len();
            let when = &self.calendar.last_sync;
            let caption = crate::tr!("{} · 最后同步 {}","{} · Last synced {}";provider.label(),if when.is_empty(){"—"}else{when});
            let summary = match (
                self.calendar.connected,
                self.calendar.failures,
                n,
                self.calendar.warning.is_empty(),
            ) {
                (true, _, 0, false) => {
                    crate::tr!("● 已连接 · 日程同步不完整", "● Connected · Incomplete sync").into()
                }
                (true, _, _, _) => {
                    crate::tr!("● 已连接 · 未来 24 小时 {n} 个日程","● Connected · {n} events in the next 24 hours";)
                }
                (_, 0, _, _) => crate::tr!("● 正在连接…", "● Connecting…").into(),
                _ => {
                    crate::tr!("● 上次连接失败 · 已知 {n} 个日程","● Last connection failed · {n} known events";)
                }
            };
            let status_ink = if self.calendar.connected {
                settings_color(
                    ui.ctx(),
                    Color32::from_rgb(120, 220, 160),
                    Color32::from_rgb(24, 121, 64),
                )
            } else {
                settings_color(
                    ui.ctx(),
                    Color32::from_rgb(240, 180, 110),
                    Color32::from_rgb(145, 89, 12),
                )
            };
            ui.horizontal(|ui| {
                let (box_rect, _) =
                    ui.allocate_exact_size(egui::Vec2::splat(28.), egui::Sense::hover());
                ui.painter()
                    .rect_filled(box_rect, 7., Color32::from_rgb(51, 112, 255));
                ui.painter().text(
                    box_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    provider.label().chars().next().unwrap_or('日'),
                    egui::FontId::proportional(13.),
                    Color32::WHITE,
                );
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    ui.label(&caption);
                    ui.label(egui::RichText::new(summary).size(11.5).color(status_ink));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !self.calendar.testing,
                            egui::Button::new(crate::tr!("断开", "Disconnect")),
                        )
                        .clicked()
                    {
                        self.pending.push(Cmd::CalendarForget);
                    }
                    if ui.button(crate::tr!("立即同步", "Sync Now")).clicked() {
                        self.calendar.note = crate::tr!("正在同步…", "Syncing…").into();
                        self.calendar.note_error = false;
                        self.pending.push(Cmd::CalendarSync);
                    }
                });
            });
            let month = self.calendar.view.month;
            if let Some(feed) = self.calendar.feeds.iter().find(|f| &f.config == config) {
                let tracking = &feed.month;
                if tracking.loading {
                    settings_hint(
                        ui,
                        crate::tr!("正在同步本月日程…", "Syncing this month's events…"),
                    );
                } else if !tracking.error.is_empty() {
                    status(
                        ui,
                        &crate::tr!("本月同步失败：{}","Monthly sync failed: {}";tracking.error),
                        true,
                    );
                } else if tracking.loaded == Some(month) {
                    let complete = if tracking.warning.is_empty() {
                        crate::tr!("已同步", "Synced")
                    } else {
                        crate::tr!("已读取", "Loaded")
                    };
                    settings_hint(
                        ui,
                        &crate::tr!("{} {} {} 个日程","{} · {} · Events: {}";month.format("%Y-%m"),complete,tracking.events.len()),
                    );
                }
                if !tracking.warning.is_empty() {
                    status(
                        ui,
                        &crate::tr!("本月部分日程未同步：{}","Some events this month did not sync: {}";tracking.warning),
                        false,
                    );
                }
            }
            if !self.calendar.warning.is_empty() {
                status(
                    ui,
                    &crate::tr!("同步提示：{}","Sync notice: {}";self.calendar.warning),
                    false,
                );
            }
            status(ui, &self.calendar.error, true);
            ui.separator();
        } else {
            settings_hint(
                ui,
                crate::tr!(
                    "还没有连接日历。添加飞书、钉钉等日历，或导入 .ics 文件。",
                    "Connect a calendar such as Feishu or DingTalk, or import an .ics file."
                ),
            );
        }
        ui.horizontal(|ui| {
            let action = if self.calendar.config.is_some() {
                crate::tr!("更换日历", "Change Calendar")
            } else {
                crate::tr!("＋ 添加日历", "＋ Add Calendar")
            };
            if ui.button(action).clicked() {
                self.calendar.form.show_add_dialog();
            }
            if ui
                .button(crate::tr!("导入 .ics 文件", "Import .ics"))
                .clicked()
            {
                self.pending.push(Cmd::CalendarImport);
            }
        });
        status(ui, &self.calendar.import_note, false);
    }
    fn calendar_platforms(&mut self, ui: &mut Ui) {
        settings_label(ui, crate::tr!("选择日历平台", "Calendar Provider"));
        let fill = settings_color(
            ui.ctx(),
            Color32::from_rgb(29, 29, 31),
            Color32::from_rgb(236, 239, 244),
        );
        egui::Frame::new().fill(fill).corner_radius(8.).inner_margin(3).show(ui,|ui|{
            ui.spacing_mut().item_spacing.x=2.;ui.set_min_width(ui.available_width());
            let width=((ui.available_width()-4.)/3.).max(80.);
            for row in Provider::ALL.chunks(3){ui.horizontal(|ui|{for &provider in row{
                let chosen=self.calendar.form.provider==provider;
                let color=if chosen{settings_color(ui.ctx(),Color32::from_rgb(81,81,85),Color32::from_rgb(208,217,231))}else{Color32::TRANSPARENT};
                let btn=egui::Button::new(provider.label()).fill(color).stroke(egui::Stroke::NONE).corner_radius(6.);
                let hit=ui.add_enabled_ui(!self.calendar.testing,|ui|ui.add_sized([width,30.],btn)).inner;
                let hint=match provider{Provider::ICloud=>crate::tr!("苹果日历：Apple ID + App 专用密码","Apple Calendar: Use your Apple ID and an app-specific password"),Provider::Custom=>crate::tr!("任意 CalDAV 日历：Nextcloud、群晖、Fastmail 等","Any CalDAV calendar, including Nextcloud, Synology, and Fastmail"),Provider::Exchange=>crate::tr!("公司自建或第三方 Exchange 日历（ActiveSync），只读同步","Read-only sync for company or third-party Exchange calendars (ActiveSync)"),_=>""};
                let hit=if hint.is_empty(){hit}else{hit.on_hover_text(hint)};
                if hit.clicked()&&!chosen{self.select_calendar_provider(provider);}
            }});}
        });
    }
    fn calendar_account_editor(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 6.;
        self.calendar_platforms(ui);
        ui.add_space(7.);
        let form = &mut self.calendar.form;
        let provider = form.provider;
        if provider.custom_server() {
            input(
                ui,
                crate::tr!("服务器", "Server"),
                &mut form.server,
                provider.server_hint(),
                None,
            );
        } else {
            settings_control_row(ui, crate::tr!("服务器", "Server"), 56., |ui| {
                ui.add(egui::Label::new(provider.server()).wrap())
            });
        }
        settings_label(ui, crate::tr!("连接账号", "Connect Account"));
        if input(
            ui,
            crate::tr!("用户名", "Username"),
            &mut form.username,
            crate::tr!(
                "输入用户名或粘贴账号信息",
                "Enter a username or paste account details"
            ),
            None,
        )
        .changed()
        {
            if let Some((user, secret)) = calendar::parse_paste(&form.username) {
                form.username = user;
                form.password = secret;
                self.calendar.note = crate::tr!(
                    "已从粘贴内容中填入用户名和密码",
                    "Filled in the username and password from the pasted text"
                )
                .into();
                self.calendar.note_error = false;
            }
        }
        input(
            ui,
            crate::tr!("密码", "Password"),
            &mut form.password,
            crate::tr!(
                "输入平台生成的密码",
                "Enter the password generated by your provider"
            ),
            Some(&mut form.show),
        );
        let title = if form.guide_open {
            crate::tr!(
                "如何获取用户名和密码？（点击收起）",
                "How do I get my username and password? ▴"
            )
        } else {
            crate::tr!(
                "如何获取用户名和密码？",
                "How do I get my username and password?"
            )
        };
        if ui.link(title).clicked() {
            form.guide_open = !form.guide_open;
        }
        if form.guide_open {
            for (i, text) in provider.guide().iter().enumerate() {
                settings_hint(ui, &format!("{}. {text}", i + 1));
            }
        }
        ui.add_space(9.);
        let busy = self.calendar.testing;
        let name = if busy {
            crate::tr!("正在测试连接…", "Testing connection…")
        } else {
            crate::tr!("测试并保存", "Test and Save")
        };
        let button = egui::Button::new(egui::RichText::new(name).strong().color(Color32::WHITE))
            .corner_radius(7.)
            .fill(if busy {
                ui.visuals().weak_text_color()
            } else {
                Color32::from_rgb(45, 105, 165)
            });
        if ui
            .add_enabled_ui(!busy, |ui| ui.add_sized([130., 32.], button))
            .inner
            .clicked()
        {
            self.validate_calendar_account();
        }
        settings_hint(ui,crate::tr!("连接成功后保存，密码存储在 Windows 凭据管理器中。","After a successful connection, the password is saved in Windows Credential Manager."));
        status(ui, &self.calendar.note, self.calendar.note_error);
    }
    fn validate_calendar_account(&mut self) {
        let form = &mut self.calendar.form;
        let provider = form.provider;
        let user = form.username.trim();
        let server = if provider.custom_server() {
            calendar::normalize_server(&form.server)
        } else {
            None
        };
        let error = if provider.custom_server() && server.is_none() {
            Some(crate::tr!(
                "请填写以 https:// 开头的 CalDAV 服务器地址",
                "Enter a CalDAV server URL starting with https://."
            ))
        } else if user.is_empty() {
            Some(crate::tr!("请先填用户名", "Enter a username."))
        } else if form.password.is_empty() {
            Some(crate::tr!("请先填密码", "Enter a password."))
        } else {
            None
        };
        self.calendar.note_error = error.is_some();
        if let Some(reason) = error {
            self.calendar.note = reason.into();
            return;
        }
        let account = Config {
            server,
            provider,
            href: None,
            username: user.into(),
        };
        self.calendar.testing = true;
        form.close_after_save = true;
        self.calendar.test_password.clone_from(&form.password);
        self.calendar.note = crate::tr!("正在连接日历…", "Connecting to calendar…").into();
        self.pending
            .push(Cmd::CalendarTest(account, form.password.clone()));
    }
}
