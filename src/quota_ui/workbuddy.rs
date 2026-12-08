use super::{accent_colors, quota, Account, App, Card, Cmd, State, H, W};
use crate::theme;
use eframe::egui;
use std::time::Duration;

pub(super) const USAGE_SITE: &str = "https://www.workbuddy.cn/profile/plans-usage";

pub(super) fn source_action(display: bool) -> &'static str {
    if display { crate::tr!("使用授权查询", "Use authorized account") }
    else { crate::tr!("从客户端读取积分", "Read from the app") }
}

impl State {
    pub(super) fn workbuddy_login_action(&self, account: &Account) -> Option<&'static str> {
        if quota::workbuddy::uses_display(account) { return None; }
        let slot = account.slot.as_deref().filter(|slot| quota::workbuddy::valid_slot(slot));
        if slot.is_none() {
            return Some(crate::tr!("连接账号", "Connect account"));
        }
        let error = self.stale.get(&account.id)
            .or_else(|| self.rows.get(&account.id).and_then(|r| r.as_ref().err()));
        error.filter(|e| e.as_str() == quota::workbuddy::LOGIN_REQUIRED)
            .map(|_| crate::tr!("重新授权", "Authorize again"))
    }
}

impl App {
    pub(super) fn set_workbuddy_source(&mut self, target: Option<&str>, display: bool, label: &str) -> bool {
        if self.quota.request_pending() {
            self.quota.note = crate::tr!("请先完成或取消正在进行的账号连接", "Finish or cancel the pending connection first").into();
            return false;
        }
        let mut next = self.quota.config.clone();
        let result = next.set_workbuddy_source(target, display, label).and_then(|id| {
            if target.is_none() { next.selected.clone_from(&id); }
            next.save_checked().map(|()| id)
        });
        let id = match result {
            Ok(id) => id,
            Err(reason) => { self.quota.note = reason; return false; }
        };
        let changed = self.quota.change_workbuddy_readings(&next);
        self.quota.config = next;
        self.quota.save_snapshots();
        self.quota.note = if display {
            crate::tr!("已切换到本机 WorkBuddy 的积分钱包", "Now reading the open WorkBuddy wallet")
        } else {
            crate::tr!("已切回此账号的授权查询", "Switched back to this account’s authorization")
        }.into();
        self.quota.detail_account = Some(id);
        if changed.is_empty() { self.pending.push(Cmd::QuotaConnected); }
        else { self.pending.extend(changed.into_iter().map(Cmd::WorkBuddyBindingChanged)); }
        true
    }

    pub(super) fn workbuddy_authorization_form(&mut self, ui: &mut egui::Ui) {
        let state = &mut self.quota;
        if state.workbuddy_connecting.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(crate::tr!("请在浏览器中完成 WorkBuddy 授权", "Finish authorizing WorkBuddy in your browser"));
                if ui.button(crate::tr!("取消", "Cancel")).clicked() {
                    state.workbuddy_connecting.take();
                    state.note = crate::tr!("已取消此次授权", "Authorization canceled").into();
                }
            });
            ui.ctx().request_repaint_after(Duration::from_millis(150));
            return;
        }
        ui.label(crate::tr!(
            "授权后可定期查询账号积分，也可以读取本机 WorkBuddy 中打开的积分钱包。",
            "Authorize this account for periodic credit checks, or read the open wallet in WorkBuddy on this PC."
        ));
        let mut use_window = false;
        ui.horizontal_wrapped(|ui| {
            if ui.button(crate::tr!("登录并授权", "Sign in and authorize")).clicked() {
                let expected = state.connect_target.as_deref()
                    .and_then(|id| state.config.accounts.iter().find(|a| a.id == id))
                    .and_then(|a| a.slot.as_deref())
                    .filter(|slot| quota::workbuddy::valid_slot(slot))
                    .map(str::to_owned);
                state.note.clear();
                state.workbuddy_connecting = Some(quota::workbuddy::Connect::start(state.alias.clone(), expected));
                ui.ctx().request_repaint();
            }
            if ui.button(crate::tr!("官方用量页", "Official usage")).clicked() {
                self.pending.push(Cmd::OpenUrl(USAGE_SITE.into()));
            }
            use_window = ui.button(source_action(false)).clicked();
        });
        if use_window {
            let target = state.connect_target.clone();
            let label = state.alias.clone();
            if self.set_workbuddy_source(target.as_deref(), true, &label) { self.quota_close_connection(); }
        }
    }

    pub(super) fn workbuddy_credit_card(&mut self, c: &Card, header: &Card, index: usize) {
        let state = &self.quota;
        let account = &state.config.accounts[index];
        let display = quota::workbuddy::uses_display(account);
        let reading = state.rows.get(&account.id);
        let credits = reading.and_then(|r| r.as_ref().ok()).and_then(|s| s.credits.as_ref());
        let needs_login = state.workbuddy_login_action(account);
        let issue = state.stale.get(&account.id)
            .or_else(|| reading.and_then(|r| r.as_ref().err()));
        let amount = credits.map(|r| crate::jimeng::amount(r.remaining)).unwrap_or_else(|| "—".into());
        let mut groups: Vec<_> = credits.into_iter().flat_map(|r| &r.packages).take(if display { 2 } else { 3 })
            .map(|(name, n)| (name.clone(), crate::jimeng::amount(*n))).collect();
        if display {
            let from_image = reading.and_then(|r| r.as_ref().ok()).is_some_and(super::from_wallet_image);
            let name = if from_image { crate::tr!("钱包截图", "Wallet image") } else { crate::tr!("当前客户端账号", "Current app account") };
            groups.insert(0, (crate::tr!("积分来源", "Source").into(), name.into()));
        }
        let tint = accent_colors(&state.config, account)[1];
        let message = if let Some(reason) = issue {
            reason.as_str()
        } else if display && credits.is_none() {
            crate::tr!("请在 WorkBuddy 中打开积分钱包", "Open the credits wallet in WorkBuddy")
        } else if needs_login.is_some() {
            crate::tr!("授权后可查看该账号的积分", "Authorize to see this account’s credits")
        } else if credits.is_none() {
            crate::tr!("等待更新积分", "Waiting for credits")
        } else {
            ""
        };
        crate::jimeng::summary(c, crate::tr!("可用积分", "Available credits"), &amount, message, &groups, tint);
        if !display && credits.is_none() && needs_login.is_none() && issue.is_some() {
            crate::jimeng::footer(c, &account.id, crate::tr!("已授权", "Authorized"), message, theme::GRAY);
        }

        let y = crate::jimeng::FOOTER_Y;
        let busy = state.busy.contains(&account.id);
        let primary = c.hit(211., y - 10., 62., 20., ("workbuddy-credit-action", &account.id));
        let source = c.hit(275., y - 10., crate::jimeng::RIGHT - 275., 20., ("workbuddy-credit-source", &account.id));
        let settings = header.hit(81., 8., 55., 21., ("workbuddy-credit-settings", &account.id));
        let label = needs_login.unwrap_or_else(|| if busy {
            crate::tr!("更新中…", "Updating…")
        } else {
            crate::tr!("刷新积分", "Refresh")
        });
        c.centered_text(242., y, label, 10.5, W::Semibold, if primary.hovered() { tint } else { theme::WHITE }, H::Center);
        c.centered_text(crate::jimeng::RIGHT, y, source_action(display), 10.5, W::Semibold, if source.hovered() { tint } else { theme::WHITE }, H::Right);
        header.centered_text(108.5, 18.5, crate::tr!("接入设置", "Settings"), 10., W::Regular, if settings.hovered() { theme::WHITE } else { theme::GRAY }, H::Center);
        if source.clicked() {
            let id = account.id.clone();
            self.set_workbuddy_source(Some(&id), !display, "");
        } else if settings.clicked() || (primary.clicked() && needs_login.is_some()) {
            let id = account.id.clone();
            self.quota.detail_account = Some(id.clone());
            self.open_feature_settings(6);
            if primary.clicked() {
                self.quota_open_connection(Some(id));
            }
        } else if primary.clicked() && !busy {
            self.pending.push(Cmd::QuotaRefresh);
        }
    }
}
