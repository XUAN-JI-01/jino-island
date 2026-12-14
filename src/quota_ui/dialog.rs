use super::{
    claude_local_notice, connection_group, connection_name, official_action, quota,
    settings_control_row, App, Cmd, Provider, State,
};
use eframe::egui::{self, Ui};
use std::time::Duration;

impl State {
    pub(super) fn request_pending(&self) -> bool {
        self.jimeng_login.is_some() || self.api_connecting.is_some() || self.deepseek_connecting.is_some() || self.workbuddy_connecting.is_some()
    }
    fn switch_service(&mut self, next: Provider) {
        let same_relay = self.provider.relay() && next.relay();
        self.provider = next;
        self.relay_user_token = false;
        self.relay_script = if next == Provider::RelayCustom {
            quota::relay::script::DEFAULT_SCRIPT.to_owned()
        } else {
            String::new()
        };
        for field in [
            &mut self.api_key,
            &mut self.deepseek_key,
            &mut self.kimi_handshake,
            &mut self.relay_access_token,
            &mut self.relay_user_id,
            &mut self.note,
        ] {
            field.clear();
        }
        if !same_relay {
            self.source.clear();
        }
    }
}
fn service_picker(ui: &mut Ui, state: &mut State) {
    let enabled = !state.request_pending();
    let group = connection_group(state.provider);
    ui.add_enabled_ui(enabled && state.connect_target.is_none(), |ui| {
        settings_control_row(ui, crate::tr!("服务", "Service"), 56., |ui| {
            egui::ComboBox::from_id_salt("quota-provider")
                .selected_text(connection_name(group))
                .show_ui(ui, |ui| {
                    for candidate in Provider::ALL {
                        if connection_group(candidate) == candidate
                            && ui
                                .selectable_label(group == candidate, connection_name(candidate))
                                .clicked()
                            && candidate != group
                        {
                            state.relay_manual = false;
                            state.switch_service(candidate);
                        }
                    }
                })
                .response
        });
    });
    if !state.provider.relay() {
        return;
    }
    if !state.relay_user_token {
        ui.add_enabled_ui(enabled, |ui| {
            ui.collapsing(crate::tr!("高级设置", "Advanced"), |ui| {
                let auto = crate::tr!("自动识别（推荐）", "Auto-detect (recommended)");
                let chosen = if state.relay_manual {
                    state.provider.display_name()
                } else {
                    auto
                };
                settings_control_row(ui, crate::tr!("站点类型", "Site type"), 76., |ui| {
                    egui::ComboBox::from_id_salt("relay-protocol")
                        .selected_text(chosen)
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(!state.relay_manual, auto).clicked() {
                                state.relay_manual = false;
                                if state.provider != Provider::NewApi {
                                    state.switch_service(Provider::NewApi);
                                }
                            }
                            for kind in [
                                Provider::RelayGeneral,
                                Provider::NewApi,
                                Provider::Sub2Api,
                                Provider::RelayCustom,
                                Provider::OneApi,
                            ] {
                                if ui
                                    .selectable_label(
                                        state.relay_manual && state.provider == kind,
                                        kind.display_name(),
                                    )
                                    .clicked()
                                {
                                    state.relay_manual = true;
                                    if kind != state.provider {
                                        state.switch_service(kind);
                                    }
                                }
                            }
                        })
                        .response
                });
            })
        });
    }
    if state.provider == Provider::NewApi {
        ui.add_enabled_ui(enabled, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::tr!("连接方式", "Connection"));
                let prior = state.relay_user_token;
                ui.selectable_value(&mut state.relay_user_token, false, "API Key");
                ui.selectable_value(
                    &mut state.relay_user_token,
                    true,
                    crate::tr!("用户 Token（账户余额）", "User token (account balance)"),
                );
                if prior != state.relay_user_token {
                    state.api_key.clear();
                    state.relay_user_id.clear();
                    state.relay_access_token.clear();
                    state.note.clear();
                }
            })
        });
    }
}

impl App {
    pub(super) fn quota_connect_window(&mut self, ctx: &egui::Context) {
        if !self.quota.connect_open {
            return;
        }
        let reconnect = self.quota.connect_target.is_some();
        let title = match reconnect {
            true => crate::tr!("重新连接账号", "Reconnect account"),
            false => crate::tr!("添加账号", "Add account"),
        };
        let width = (ctx.screen_rect().width() - 32.).clamp(160., 440.);
        let viewport = (ctx.screen_rect().height() - 140.).max(130.);
        let long = self.quota.provider == Provider::RelayCustom;
        let mut closed = false;
        egui::Window::new(title)
            .id(egui::Id::new("quota-connect-window"))
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .default_width(width)
            .frame(crate::extras::settings_modal_frame(ctx))
            .show(ctx, |ui| {
                crate::extras::settings_apply_style(ui);
                if crate::extras::settings_modal_title(ui, title) {
                    closed = true;
                    return;
                }
                ui.set_max_width(width);
                if long {
                    ui.set_min_height((viewport - 20.).clamp(120., 560.));
                }
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.spacing_mut().item_spacing.y = 9.;
                egui::ScrollArea::vertical()
                    .max_height(viewport.min(if long { 640. } else { 460. }))
                    .show(ui, |ui| {
                        service_picker(ui, &mut self.quota);
                        settings_control_row(ui, crate::tr!("备注", "Label"), 56., |ui| {
                            ui.add_enabled_ui(self.quota.workbuddy_connecting.is_none(), |ui| {
                                ui.add_sized(
                                    [ui.available_width(), 27.],
                                    egui::TextEdit::singleline(&mut self.quota.alias)
                                        .vertical_align(egui::Align::Center)
                                        .hint_text(crate::tr!(
                                            "例如：个人、工作、备用",
                                            "e.g. Personal, Work, Backup"
                                        )),
                                )
                            }).inner
                        });
                        closed = self.connection_options(ui);
                        if !self.quota.note.is_empty() {
                            ui.add_space(8.);
                            let color = crate::settings_theme::color(
                                ctx,
                                egui::Color32::from_rgb(112, 190, 255),
                                egui::Color32::from_rgb(24, 94, 160),
                            );
                            egui::Frame::new()
                                .fill(color.gamma_multiply(0.12))
                                .stroke(egui::Stroke::new(1., color.gamma_multiply(0.4)))
                                .corner_radius(8)
                                .inner_margin(10.)
                                .show(ui, |ui| {
                                    ui.set_min_width((ui.available_width() - 1.).max(0.));
                                    ui.label(
                                        egui::RichText::new(&self.quota.note)
                                            .size(13.)
                                            .color(color),
                                    );
                                });
                        }
                    });
            });
        if closed {
            self.quota_close_connection();
        }
    }
    fn connection_options(&mut self, ui: &mut Ui) -> bool {
        let source = self.quota.provider;
        if let Some(url) = source.official_usage_page() {
            ui.label(crate::tr!(
                "此来源的额度可在官方账户页面查看。",
                "Usage for this source is available on its official account page."
            ));
            return self.shortcut_actions(ui, url);
        }
        match source {
            Provider::Jimeng => return self.jimeng_profile_form(ui),
            Provider::WorkBuddy => self.workbuddy_authorization_form(ui),
            Provider::DeepSeek => self.deepseek_options(ui),
            Provider::Kimi => return self.kimi_options(ui),
            Provider::Claude => return self.claude_options(ui),
            Provider::Antigravity => return self.antigravity_options(ui),
            p if p.api_key() => self.account_api_form(ui),
            _ => self.quota_file_form(ui),
        }
        false
    }
    fn shortcut_actions(&mut self, ui: &mut Ui, url: &'static str) -> bool {
        ui.horizontal_wrapped(|ui| {
            if ui.button(official_action()).clicked() {
                self.pending.push(Cmd::OpenUrl(url.into()));
            }
            if self.quota.connect_target.is_none()
                && ui
                    .button(crate::tr!("添加官方入口", "Add official shortcut"))
                    .clicked()
            {
                self.add_official_quota_source();
                return true;
            }
            false
        })
        .inner
    }
    fn deepseek_options(&mut self, ui: &mut Ui) {
        let s = &mut self.quota;
        ui.label(crate::tr!(
            "查询 API 账户余额，密钥仅保存在本机。",
            "See your API account balance. The key is stored on this device."
        ));
        if s.deepseek_connecting.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::tr!("正在连接 DeepSeek…", "Connecting to DeepSeek…"));
                if ui.button(crate::tr!("取消", "Cancel")).clicked() {
                    s.deepseek_connecting.take();
                    s.note =
                        crate::tr!("已取消，未保存密钥", "Canceled. The key was discarded.").into();
                }
            });
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            return;
        }
        ui.add_sized(
            [ui.available_width(), 27.],
            egui::TextEdit::singleline(&mut s.deepseek_key)
                .password(true)
                .hint_text(crate::tr!("粘贴 API Key", "Paste API key")),
        );
        if ui
            .add_enabled(
                !s.deepseek_key.trim().is_empty(),
                egui::Button::new(crate::tr!("验证并连接", "Verify and connect")),
            )
            .clicked()
        {
            s.note.clear();
            s.deepseek_connecting = Some(quota::deepseek::Connect::start(
                s.alias.clone(),
                std::mem::take(&mut s.deepseek_key),
            ));
        }
    }
    fn antigravity_options(&mut self, ui: &mut Ui) -> bool {
        ui.label(crate::tr!(
            "读取当前 Antigravity CLI 登录账号的额度。请先在官方 CLI 中登录。",
            "Sign in through the official Antigravity CLI to read the current account's quota."
        ));
        let mut finished = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(crate::tr!("连接本机 CLI", "Connect to local CLI"))
                .clicked()
            {
                let mut candidate = self.quota.config.clone();
                let result = candidate
                    .connect_antigravity(&self.quota.alias)
                    .and_then(|id| candidate.save_checked().map(|()| id));
                match result {
                    Err(reason) => self.quota.note = reason,
                    Ok(id) => {
                        self.quota.config = candidate;
                        self.quota.rows.remove(&id);
                        self.quota.stale.remove(&id);
                        self.quota.busy.remove(&id);
                        self.quota.save_snapshots();
                        self.quota.note = if self.quota.connect_target.is_some() {
                            crate::tr!("已重新连接 Antigravity", "Antigravity reconnected")
                        } else {
                            crate::tr!(
                                "已添加 Antigravity 额度来源",
                                "Antigravity quota source added"
                            )
                        }
                        .into();
                        self.pending.push(Cmd::QuotaConnected);
                        finished = true;
                    }
                }
            }
            if ui
                .button(crate::tr!("安装或更新 CLI", "Install or update CLI"))
                .clicked()
            {
                self.pending
                    .push(Cmd::OpenUrl(quota::antigravity::INSTALL_URL.into()));
            }
        });
        finished
    }
    fn kimi_options(&mut self, ui: &mut Ui) -> bool {
        ui.label(crate::tr!("在 Kimi Code 终端运行 kimi web --json，粘贴它输出的连接 JSON。临时授权仅用于当前运行期间读取额度。","Run kimi web --json in Kimi Code, then paste the connection JSON. Its temporary authorization reads usage during this run."));
        let s = &mut self.quota;
        ui.add(
            egui::TextEdit::singleline(&mut s.kimi_handshake)
                .password(true)
                .hint_text("kimi web --json"),
        );
        if ui
            .add_enabled(
                !s.kimi_handshake.trim().is_empty(),
                egui::Button::new(crate::tr!("连接本机会话", "Connect local session")),
            )
            .clicked()
        {
            let input = std::mem::take(&mut s.kimi_handshake);
            let result = quota::kimi_session::Connection::parse(&input).and_then(|link| {
                quota::kimi_session::connect(
                    &mut s.config,
                    s.connect_target.as_deref(),
                    &s.alias,
                    link,
                )
            });
            match result {
                Err(reason) => s.note = reason,
                Ok(id) => {
                    s.rows.remove(&id);
                    s.stale.remove(&id);
                    self.pending.push(Cmd::QuotaConnected);
                    return true;
                }
            }
        }
        self.shortcut_actions(ui, quota::kimi_session::SITE)
    }
    fn claude_options(&mut self, ui: &mut Ui) -> bool {
        ui.label(claude_local_notice());
        if ui
            .button(crate::tr!("启用 Code 状态栏", "Enable Code status line"))
            .clicked()
        {
            let s = &mut self.quota;
            s.note = match s.config.connect_claude_code(&s.alias) {
                Err(reason) => reason,
                Ok(0) => crate::tr!(
                    "已启用。请在 Claude Code 完成一次对话，然后点击「识别本机账号」。",
                    "Enabled. Complete a Claude Code turn, then choose Detect local accounts."
                )
                .into(),
                Ok(_) => {
                    self.pending.push(Cmd::QuotaConnected);
                    crate::tr!("Claude Code 已连接", "Claude Code connected").into()
                }
            };
        }
        let closed = self.shortcut_actions(ui, quota::claude::SITE);
        ui.collapsing(
            crate::tr!("导入状态栏额度文件", "Import status-line usage"),
            |ui| self.quota_file_form(ui),
        );
        closed
    }
}
