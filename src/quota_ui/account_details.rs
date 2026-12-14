use super::{
    accent_colors, claude_local_notice, color_picker, official_action, quota, relay_card,
    snapshot_details, Accent, Account, App, Cmd, Provider, Snapshot,
};
use crate::extras::setting_row;
use chrono::{DateTime, Local};
use eframe::egui::{self, Color32, Ui};

fn caption(ui: &mut Ui, text: impl Into<String>, size: f32) {
    ui.label(
        egui::RichText::new(text)
            .size(size)
            .color(ui.visuals().weak_text_color()),
    );
}
fn balance_line(ui: &mut Ui, title: &str, number: String, detail: String) {
    ui.horizontal_wrapped(|ui| {
        caption(ui, title, 11.0);
        ui.label(egui::RichText::new(number).size(20.0).strong());
        if !detail.is_empty() {
            caption(ui, detail, 11.0);
        }
    });
}
fn reading_stats(ui: &mut Ui, account: &Account, usage: &Snapshot, accent: Color32) {
    if account.provider.api_key()
        || matches!(account.provider, Provider::Doubao | Provider::Antigravity)
    {
        let text = snapshot_details(usage);
        if !text.is_empty() {
            ui.label(text);
        }
        return;
    }
    if let Some(points) = &usage.credits {
        let details = points
            .packages
            .iter()
            .map(|(name, n)| format!("{name} {}", crate::jimeng::amount(*n)))
            .collect::<Vec<_>>()
            .join(" · ");
        balance_line(
            ui,
            crate::tr!("可用积分", "Available credits"),
            points.full(),
            details,
        );
        return;
    }
    if let Some(wallet) = &usage.wallet {
        let label = if wallet.available {
            crate::tr!("可用余额", "Available balance")
        } else {
            crate::tr!("余额不可用", "Balance unavailable")
        };
        let account = wallet.primary();
        let foot = crate::tr!("充值 {} · 赠送 {}","Paid {} · Bonus {}";account.full(account.topped_up),account.full(account.granted));
        balance_line(ui, label, account.full(account.total), foot);
        return;
    }
    let meters = usage.rings();
    if meters.is_empty() {
        return;
    }
    ui.horizontal_top(|ui|{
        ui.spacing_mut().item_spacing.x=12.;
        let available=(ui.available_width()-12.*(meters.len()-1) as f32).max(1.)/meters.len() as f32;
        for meter in meters{
            ui.allocate_ui_with_layout(egui::vec2(available,30.),egui::Layout::top_down(egui::Align::Min),|ui|{
                ui.label(egui::RichText::new(crate::tr!("{}  剩余 {}","{}  {} left";meter.display_label(),meter.value_text())).size(11.));
                ui.add(egui::ProgressBar::new((meter.remaining/100.).clamp(0.,1.)).desired_width(available).desired_height(3.).fill(accent));
            });
        }
    });
}
fn update_hint(
    ui: &mut Ui,
    account: &Account,
    snapshot: Option<&Snapshot>,
    error: Option<&str>,
    pending: bool,
) {
    if account.provider == Provider::ZCode {
        ui.add(egui::Label::new(quota::ZCODE_RECONNECT).wrap());
    } else if !account.enabled {
        caption(ui, crate::tr!("已暂停监控", "Monitoring paused"), 11.);
    } else if let Some(message) = error {
        let color = crate::settings_theme::color(
            ui.ctx(),
            Color32::from_rgb(231, 175, 108),
            Color32::from_rgb(151, 94, 28),
        );
        ui.add(egui::Label::new(egui::RichText::new(message).size(11.).color(color)).wrap());
    } else if snapshot.is_none() {
        caption(
            ui,
            if pending {
                crate::tr!("正在查询额度…", "Checking quota…")
            } else {
                crate::tr!("等待更新", "Waiting to update")
            },
            11.,
        );
    }
}
fn usage_or_install(
    provider: Provider,
    reading: Option<&Snapshot>,
    err: Option<&str>,
) -> Option<(&'static str, &'static str)> {
    match provider {
        Provider::WorkBuddy => Some((crate::tr!("官方用量页", "Official usage"), super::workbuddy::USAGE_SITE)),
        Provider::Claude => Some((official_action(), quota::claude::SITE)),
        Provider::Kimi => Some((official_action(), quota::kimi_session::SITE)),
        Provider::Antigravity => {
            let url = reading
                .and_then(|s| s.antigravity.as_ref())
                .and_then(|s| s.mode)
                .and_then(|mode| mode.url());
            if let Some(url) = url {
                return Some((crate::tr!("查看官方用量", "Official usage"), url));
            }
            if err.is_some_and(|s| {
                [
                    quota::antigravity::CLI_MISSING,
                    quota::antigravity::CLI_OLD,
                    quota::antigravity::CLI_UNTRUSTED,
                ]
                .contains(&s)
            }) {
                return Some((
                    crate::tr!("安装或更新 CLI", "Install or update CLI"),
                    quota::antigravity::INSTALL_URL,
                ));
            }
            None
        }
        _ => None,
    }
}
impl App {
    pub(super) fn quota_account_details(
        &mut self,
        ui: &mut Ui,
        account: &mut Account,
        remove: &mut Option<String>,
        reconnect: &mut Option<String>,
        switch_wallet: &mut Option<(String, bool)>,
    ) {
        let state = &mut self.quota;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(crate::tr!("名称", "Name")).size(12.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let unlocked = !state.request_pending();
                if account.provider==Provider::Jimeng {
                    if ui.add_enabled_ui(unlocked,|ui|crate::jimeng::profiles::clear_button(ui,&account.id)).inner{*remove=Some(account.id.clone());}
                }else if ui
                    .add_enabled(unlocked, egui::Button::new(crate::tr!("移除", "Remove")))
                    .clicked()
                {
                    *remove = Some(account.id.clone());
                }
                if ui
                    .selectable_label(
                        state.config.selected == account.id,
                        crate::tr!("当前", "Current"),
                    )
                    .clicked()
                {
                    state.config.selected.clone_from(&account.id);
                }
                ui.add_sized(
                    [ui.available_width().max(55.), 26.],
                    egui::TextEdit::singleline(&mut account.alias)
                        .hint_text(crate::tr!("账号名称", "Account name")),
                )
                .on_hover_text(crate::tr!("直接修改账号名称", "Edit the account name"));
            });
        });
        if let Some(url) = account.official_usage_page() {
            if account.provider == Provider::Kimi
                && ui
                    .button(crate::tr!("连接本机会话", "Connect local session"))
                    .clicked()
            {
                state.provider = Provider::Kimi;
                state.connect_target = Some(account.id.clone());
                state.alias.clone_from(&account.alias);
                state.note.clear();
                state.kimi_handshake.clear();
                state.connect_open = true;
            }
            setting_row(
                ui,
                crate::tr!("显示此来源", "Show this source"),
                "",
                &mut account.enabled,
            );
            setting_row(
                ui,
                crate::tr!("常驻岛上", "Pin on island"),
                "",
                &mut account.pinned,
            );
            if ui.button(official_action()).clicked() {
                self.pending.push(Cmd::OpenUrl(url.into()));
            }
            return;
        }
        if account.provider.relay() {
            let saved = state.config.relay_icon(account);
            let mut edited = saved;
            relay_card::icon_picker(ui, account, &mut edited);
            if saved != edited {
                state.config.set_relay_icon(account, edited);
            }
        }
        let display = quota::workbuddy::uses_display(account);
        if account.provider == Provider::WorkBuddy {
            ui.horizontal_wrapped(|ui| {
                let caption_text = if display {
                    crate::tr!("积分来源 · 当前客户端账号", "Credits source · Current WorkBuddy account")
                } else {
                    crate::tr!("积分来源 · 授权账号", "Credits source · Authorized account")
                };
                caption(ui, caption_text, 12.);
                if ui.add_enabled(!state.request_pending(), egui::Button::new(super::workbuddy::source_action(display))).clicked() {
                    *switch_wallet = Some((account.id.clone(), !display));
                }
            });
            if display {
                caption(ui, crate::tr!("在本机 WorkBuddy 中打开积分钱包即可读取。关闭钱包后保留上次读数和时间。",
                    "Open the credits wallet in WorkBuddy on this PC. Closing it keeps the last reading and time."), 11.);

            }
        }
        let outcome = state.rows.get(&account.id);
        let usage = outcome.and_then(|result| result.as_ref().ok());
        let error = state
            .stale
            .get(&account.id)
            .or_else(|| outcome.and_then(|v| v.as_ref().err()))
            .map(String::as_str);
        let pending = state.busy.contains(&account.id);
        let login = if account.provider == Provider::WorkBuddy {
            state.workbuddy_login_action(account)
        } else {
            None
        };
        if let Some(v) = usage {
            reading_stats(ui, account, v, accent_colors(&state.config, account)[0]);
        }
        if account.enabled && login.is_some() && error.is_none() {
            caption(ui, crate::tr!("授权后，岛上会显示此账号的积分", "Authorize this account to show its credits on the island"), 11.);
        } else {
            update_hint(ui, account, usage, error, pending);
        }
        setting_row(ui, crate::tr!("监控", "Monitor"), "", &mut account.enabled);
        setting_row(
            ui,
            crate::tr!("常驻岛上", "Pin on island"),
            "",
            &mut account.pinned,
        );
        ui.horizontal_wrapped(|ui| {
            let refresh = if error.is_some() {
                crate::tr!("重试", "Retry")
            } else {
                crate::tr!("刷新", "Refresh")
            };
            if account.provider != Provider::ZCode
                && ui
                    .add_enabled(!pending && login.is_none(), egui::Button::new(refresh))
                    .clicked()
            {
                self.pending.push(Cmd::QuotaRefresh);
            }
            let action = if account.provider == Provider::WorkBuddy {
                login.unwrap_or(crate::tr!("重新授权", "Authorize again"))
            } else {
                crate::tr!("重新连接", "Reconnect")
            };
            if !display && ui.button(action).clicked() {
                *reconnect = Some(account.id.clone());
            }
            if let Some((name, link)) = usage_or_install(account.provider, usage, error).filter(|_| !display) {
                if ui.button(name).clicked() {
                    self.pending.push(Cmd::OpenUrl(link.into()));
                }
            }
            if let Some(m) = usage.and_then(|s| DateTime::from_timestamp(s.at, 0)) {
                let format = match account.provider {
                    Provider::WorkBuddy if display && usage.is_some_and(super::from_wallet_image) =>
                        crate::tr!("截图读数 %m-%d %H:%M", "From image %m-%d %H:%M"),
                    Provider::WorkBuddy if display => crate::tr!("上次读取 %m-%d %H:%M", "Last read %m-%d %H:%M"),
                    Provider::Claude => {
                        crate::tr!("%m-%d %H:%M 本地记录", "Local record %m-%d %H:%M")
                    }
                    _ => crate::tr!("%H:%M 更新", "Updated %H:%M"),
                };
                caption(ui, m.with_timezone(&Local).format(format).to_string(), 10.);
            }
        });
        if !account.provider.balance() || matches!(account.provider, Provider::WorkBuddy|Provider::Jimeng) {
            let saved = state
                .config
                .colors
                .get(&account.id)
                .copied()
                .unwrap_or_default();
            let mut chosen = saved;
            color_picker(ui, account.provider, &mut chosen);
            if chosen != saved {
                match chosen {
                    Accent::Brand => {
                        state.config.colors.remove(&account.id);
                    }
                    other => {
                        state.config.colors.insert(account.id.clone(), other);
                    }
                }
            }
        }
        if account.provider == Provider::Claude {
            ui.separator();
            ui.label(
                egui::RichText::new(crate::tr!("本地读取说明", "About local records"))
                    .size(12.)
                    .strong(),
            );
            caption(ui, claude_local_notice(), 12.);
        }
    }
}
