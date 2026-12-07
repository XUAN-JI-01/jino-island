use super::account_forms::{input, mail_tabs, modal, status};
use super::{
    egui, mail_connection_choice, setting_choices, setting_row, settings_advanced, settings_card,
    settings_control_row, settings_hint, settings_label, App, Cmd,
};
use crate::app::MAIL_PAGE;
use crate::mail::{secrets, Account, Provider};
use egui::Ui;
enum Action {
    Remove(usize),
    Test(usize),
}
impl App {
    pub(super) fn mail_preferences(&mut self, ui: &mut Ui) {
        mail_tabs(ui, &mut self.settings_tab);
        let active = self.settings_feature_header(
            ui,
            MAIL_PAGE,
            crate::tr!(
                "新邮件提醒与验证码；岛上歌词模式显示右侧图标",
                "Mail and verification code alerts, with an icon next to island lyrics"
            ),
        );
        ui.add_enabled_ui(active, |ui| {
            settings_label(ui, crate::tr!("设置", "Settings"));
            settings_card(ui, |ui| self.mail_delivery_preferences(ui));
            ui.horizontal(|ui| {
                settings_label(ui, crate::tr!("邮箱账号", "Mail Accounts"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::BOTTOM), |ui| {
                    if ui
                        .button(crate::tr!("＋ 添加邮箱", "＋ Add Account"))
                        .clicked()
                    {
                        self.mail.form.open = true;
                    }
                });
            });
            settings_card(ui, |ui| self.mail_account_list(ui));
        });
        if self.mail.form.open {
            let ctx = ui.ctx().clone();
            if modal(
                egui::Id::new("settings-mail-add"),
                &ctx,
                440.,
                crate::tr!("添加邮箱", "Add Mail Account"),
                |ui| self.mail_account_editor(ui),
            ) {
                self.mail.form.open = false;
                self.mail.form.use_windows_proxy = false;
                self.mail.form.password.clear();
                self.mail.form.show = false;
            }
        }
    }
    fn mail_delivery_preferences(&mut self, ui: &mut Ui) {
        let settings = &mut self.settings;
        setting_row(
            ui,
            crate::tr!("仅提醒验证码邮件", "Only Alert for Verification Codes"),
            crate::tr!(
                "所有邮箱共用。其他邮件静默收进列表，可随时查看。",
                "Applies to all accounts. Other mail still appears in the inbox."
            ),
            &mut settings.mail_code_only_notifications,
        );
        ui.separator();
        setting_row(
            ui,
            crate::tr!("验证码高亮", "Highlight Verification Codes"),
            crate::tr!(
                "识别到验证码时在岛上放大显示，点击即复制",
                "Show a large code on the island. Click to copy."
            ),
            &mut settings.mail_code,
        );
        ui.separator();
        ui.add_enabled_ui(settings.mail_code,|ui|setting_row(ui,crate::tr!("避让时弹出验证码","Show Codes While Hidden"),crate::tr!("自动避让时短暂显示新收到的验证码，点击即可复制","Briefly show new codes even when the island hides automatically. Click to copy."),&mut settings.mail_code_popup));
        ui.separator();
        let change=ui.add_enabled_ui(self.mail.manage.pending.is_empty(),|ui|setting_row(ui,crate::tr!("同步邮件操作到邮箱","Sync Mail Changes"),crate::tr!("已读、删除和恢复同步到邮箱；关闭时只整理本机记录。","Sync read, delete and restore operations to the mail server. Earlier local changes stay local."),&mut settings.mail_sync_operations)).inner;
        ui.separator();
        ui.horizontal(|ui|{
            ui.vertical(|ui|{ui.label(crate::tr!("会议提前","Meeting Alert Lead Time"));settings_hint(ui,&crate::tr!("{} 分钟 · 与日程共用","{} min · Shared with Calendar";settings.mail_ics));});
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{if ui.button(crate::tr!("在日程中设置 ›","Open Calendar Settings ›")).clicked(){self.settings_tab=8;}});
        });
        settings_advanced(ui, "settings-mail-advanced", |ui| {
            let unit = crate::tr!("秒", "s");
            setting_choices(
                ui,
                crate::tr!("验证码隐藏", "Hide Codes"),
                &mut settings.mail_code_hide_seconds,
                [30, 60, 300],
                unit,
            );
            settings_hint(ui,crate::tr!("有效期较短的验证码提前隐藏。手动查看后 15 秒再次隐藏。","Codes with a shorter expiration hide sooner. Revealed codes hide again after 15 seconds."));
            setting_choices(
                ui,
                crate::tr!("检查间隔", "Check Interval"),
                &mut settings.mail_interval,
                [60, 120, 300],
                unit,
            );
            settings_hint(ui,crate::tr!("支持推送的邮箱实时收信；间隔只用于不支持推送的邮箱。","Accounts with push get mail in real time. This interval applies to the other accounts."));
        });
        if change {
            self.mail_manage_mode_changed();
        }
    }
    fn mail_account_list(&mut self, ui: &mut Ui) {
        if self.mail.accounts.is_empty() {
            settings_hint(
                ui,
                crate::tr!(
                    "还没有邮箱。点「＋ 添加邮箱」，保存后自动连接。",
                    "Add a mail account to connect."
                ),
            );
        }
        let mut action = None;
        let mut dirty = false;
        for i in 0..self.mail.accounts.len() {
            if i != 0 {
                ui.separator();
            }
            let state = self.mail.status_of(&self.mail.accounts[i].email).label();
            let account = &mut self.mail.accounts[i];
            ui.push_id((&account.email, i), |ui| {
                ui.label(&account.email);
                settings_hint(ui, &format!("{} · {state}", account.provider.label()));
                if account.provider == Provider::Gmail
                    && mail_connection_choice(
                        ui,
                        ("mail-account-connection", account.email.as_str()),
                        &mut account.use_windows_proxy,
                    )
                {
                    dirty = true;
                    let email = &account.email;
                    self.mail.note =
                        crate::tr!("{email}：连接方式已更新","{email}: Connection updated";);
                }
                dirty |= setting_row(
                    ui,
                    crate::tr!("接收此账户的新邮件", "Receive new mail from this account"),
                    "",
                    &mut account.enabled,
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_sized([66., 30.], egui::Button::new(crate::tr!("测试", "Test")))
                        .clicked()
                    {
                        action = Some(Action::Test(i));
                    }
                    if ui
                        .add_sized([66., 30.], egui::Button::new(crate::tr!("删除", "Remove")))
                        .clicked()
                    {
                        action = Some(Action::Remove(i));
                    }
                });
            });
        }
        if let Some(act) = action {
            match act {
                Action::Remove(i) => {
                    let removed = self.mail.accounts.remove(i);
                    let email = removed.email.as_str();
                    secrets::delete(&removed.credential_key());
                    self.mail.status.remove(&email.to_ascii_lowercase());
                    self.mail.note = crate::tr!("{email}：已移除，凭据已从系统凭据管理器删除","{email}: Account and stored credentials removed";);
                    dirty = true;
                }
                Action::Test(i) => {
                    let target = self.mail.accounts[i].clone();
                    match target.endpoint().and_then(|_| {
                        secrets::load(&target.credential_key())
                            .map_err(|reason| format!("{}：{reason}", target.email))
                    }) {
                        Ok(password) => self.test_mail_account(target, password),
                        Err(reason) => self.mail.note = reason,
                    }
                }
            }
        }
        if dirty {
            self.mail_accounts_changed();
        }
        status(ui, &self.mail.note, false);
    }
    fn test_mail_account(&mut self, account: Account, password: String) {
        let email = &account.email;
        self.mail.note = crate::tr!("{email}：正在测试连接…","{email}: Testing connection…";);
        self.mail.testing = Some(email.clone());
        self.pending.push(Cmd::MailTest(account, password));
    }
    fn mail_account_editor(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 8.;
        let form = &mut self.mail.form;
        settings_control_row(ui, crate::tr!("邮箱服务", "Provider"), 56., |ui| {
            egui::ComboBox::from_id_salt("mail-provider")
                .width(if crate::locale::is_english() {
                    188.
                } else {
                    160.
                })
                .selected_text(form.provider.label())
                .show_ui(ui, |ui| {
                    for provider in Provider::ALL {
                        ui.selectable_value(&mut form.provider, provider, provider.label());
                    }
                })
                .response
        });
        let provider = form.provider;
        ui.strong(if provider == Provider::Microsoft {
            crate::tr!("连接微软邮箱", "Connect a Microsoft Account")
        } else {
            crate::tr!(
                "获取授权码或专用密码",
                "Get an app password or authorization code"
            )
        });
        settings_hint(ui, provider.hint());
        let (name, url) = provider.setup_link();
        if !url.is_empty() && ui.link(name).clicked() {
            self.pending.push(Cmd::OpenUrl(url.into()));
        }
        if provider == Provider::Microsoft {
            status(ui, &self.mail.note, false);
            return;
        }
        if provider == Provider::Custom {
            input(
                ui,
                crate::tr!("IMAP 主机", "IMAP Host"),
                &mut form.custom.host,
                "",
                None,
            );
            settings_control_row(ui, crate::tr!("TLS 端口", "TLS Port"), 80., |ui| {
                ui.add(egui::DragValue::new(&mut form.custom.port).range(1..=65535))
            });
            input(
                ui,
                crate::tr!("登录用户名", "Username"),
                &mut form.custom.username,
                crate::tr!("留空使用邮箱地址", "Leave blank to use your email address"),
                None,
            );
        }
        input(
            ui,
            crate::tr!("邮箱", "Email"),
            &mut form.email,
            crate::tr!("输入邮箱地址", "Enter email address"),
            None,
        );
        let gmail = provider == Provider::Gmail;
        if gmail {
            mail_connection_choice(ui, "mail-form-connection", &mut form.use_windows_proxy);
        }
        let target = Account {
            email: form.email.trim().into(),
            provider,
            enabled: true,
            custom: (provider == Provider::Custom).then(|| form.custom.clone()),
            use_windows_proxy: gmail && form.use_windows_proxy,
        };
        let supported = !target.requires_microsoft_oauth();
        if !supported {
            settings_hint(ui, Provider::Microsoft.hint());
        }
        let submit = ui
            .add_enabled_ui(supported, |ui| {
                input(
                    ui,
                    crate::tr!("授权码", "App Password"),
                    &mut form.password,
                    crate::tr!("输入邮箱授权码", "Enter mail app password"),
                    Some(&mut form.show),
                );
                let choice = ui
                    .horizontal(|ui| {
                        let try_it = ui
                            .button(crate::tr!("测试连接", "Test Connection"))
                            .clicked();
                        let save = ui
                            .button(crate::tr!("保存并开始监控", "Save and Connect"))
                            .clicked();
                        if try_it {
                            Some(false)
                        } else if save {
                            Some(true)
                        } else {
                            None
                        }
                    })
                    .inner;
                settings_hint(
                    ui,
                    crate::tr!(
                        "授权码存储在 Windows 凭据管理器中。",
                        "App passwords are stored in Windows Credential Manager."
                    ),
                );
                choice
            })
            .inner;
        if let Some(save) = submit {
            self.commit_new_mail_account(target, save);
        }
        status(ui, &self.mail.note, false);
    }
    fn commit_new_mail_account(&mut self, target: Account, save: bool) {
        if !target.email.contains('@') {
            self.mail.note = crate::tr!("请先填邮箱地址", "Enter an email address.").into();
            return;
        }
        if let Err(why) = target.endpoint() {
            self.mail.note = why;
            return;
        }
        if self.mail.form.password.is_empty() {
            self.mail.note = crate::tr!(
                "请先填授权码（不是邮箱登录密码）",
                "Enter an app password or authorization code."
            )
            .into();
            return;
        }
        if !save {
            self.test_mail_account(target, self.mail.form.password.clone());
            return;
        }
        if let Err(why) = secrets::save(&target.credential_key(), &self.mail.form.password) {
            self.mail.note = why;
            return;
        }
        let email = &target.email;
        self.mail.note = crate::tr!("{email}：已保存，正在连接…","{email}: Saved. Connecting…";);
        match self
            .mail
            .accounts
            .iter_mut()
            .find(|a| a.email.eq_ignore_ascii_case(&target.email))
        {
            Some(slot) => *slot = target,
            None => self.mail.accounts.push(target),
        }
        self.mail.form.password.clear();
        self.mail_accounts_changed();
    }
}
