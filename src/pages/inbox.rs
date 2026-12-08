//! Inbox display and local navigation; a message action is bound to both the account and the UID.
use super::*;
use crate::mail_manage::{Action, Folder};
use std::borrow::Cow;
mod detail;
#[derive(Default)]
struct Scope {
    account: Option<String>,
    since: Option<chrono::NaiveDate>,
    extension: bool,
    unread_count: bool,
}
impl Scope {
    fn accepts(&self, item: &mail::Item) -> bool {
        self.account
            .as_ref()
            .is_none_or(|a| a.eq_ignore_ascii_case(&item.account))
            && self.since.is_none_or(|day| {
                item.received_unix
                    .and_then(|s| chrono::DateTime::from_timestamp(s, 0))
                    .is_some_and(|d| d.with_timezone(&chrono::Local).date_naive() >= day)
            })
    }
}
fn fitted(
    c: &Card,
    x: f32,
    y: f32,
    s: &str,
    room: f32,
    sz: f32,
    weight: W,
    ink: Color32,
    h: H,
) -> f32 {
    c.text(x, y, &c.fit(s, sz, weight, room), sz, weight, ink, h)
}
fn short_time(item: &mail::Item) -> &str {
    item.time.rsplit(' ').next().unwrap_or_default()
}
fn scroll_ui(c: &Card, id: egui::Id, bounds: Rect, gap: f32) -> egui::Ui {
    let rect = c.rect(bounds.min.x, bounds.min.y, bounds.width(), bounds.height());
    let build = egui::UiBuilder::new()
        .max_rect(rect)
        .style(c.ui.style().clone())
        .layer_id(c.painter.layer_id());
    let mut ui = egui::Ui::new(c.ui.ctx().clone(), id, build);
    ui.set_opacity(c.painter.opacity());
    ui.set_clip_rect(rect.intersect(c.painter.clip_rect()));
    if !c.live {
        ui.disable();
    }
    let spacing = ui.spacing_mut();
    spacing.item_spacing.y = gap * c.s;
    spacing.scroll.bar_width = 4. * c.s;
    spacing.scroll.floating = false;
    ui
}
fn delete_hint(sync: bool) -> &'static str {
    if sync {
        crate::tr!("移到邮箱回收站", "Move to account trash")
    } else {
        crate::tr!("移到本机回收站，不更改邮箱", "Move to local trash")
    }
}
enum RowAction {
    Open,
    Manage(Action),
}
impl App {
    fn visible_code(&self) -> Option<&mail::Item> {
        if !self.settings.mail_code || self.mail.manage.trash_open {
            return None;
        }
        self.mail.code_item().filter(|i| !self.mail_code_hidden(i))
    }
    pub(crate) fn mail_list_bounds(&self) -> Rect {
        Rect::from_min_max(
            Pos2::new(
                if self.visible_code().is_some() {
                    182.
                } else {
                    36.
                },
                54.,
            ),
            Pos2::new(380., 122.),
        )
    }
    fn display_row<'m>(&self, raw: &'m mail::Item) -> Cow<'m, mail::Item> {
        if self.mail_code_hidden(raw) {
            Cow::Owned(self.display_mail(raw))
        } else {
            Cow::Borrowed(raw)
        }
    }
    pub(crate) fn page_mail(&mut self, c: &Card, _env: &Env, commands: &mut Vec<Cmd>) {
        c.section([33.,32.,352.,92.],theme::CYAN,true);
        if self.mail.accounts.is_empty() {
            crate::desk_ui::icon(c,"mail",331.,46.,30.,paint::alpha(theme::CYAN,0.7));
            self.mail_setup_prompt(c);
            return;
        }
        self.mail_manage_tick();
        if let Some((email, uid)) = &self.mail.open_uid {
            if let Some(found) = self
                .mail_rows()
                .iter()
                .find(|m| m.uid == *uid && m.account.eq_ignore_ascii_case(email))
                .cloned()
            {
                self.mail_detail(c, &found, commands);
                return;
            }
            self.mail.open_uid = None;
        }
        self.mail_list(c);
        if self.mail.open_uid.is_none() {
            if let Some(value) = self.visible_code().and_then(|raw| self.code_tile(c, raw)) {
                self.code_copied(&value);
                commands.push(Cmd::Copy(value));
            }
        }
    }
    fn mail_list(&mut self, c: &Card) {
        let scope = self.inbox_scope(c);
        let bounds = self.mail_list_bounds();
        let folder = self.mail.manage.folder();
        if self.mail_filters(c, &scope, bounds.left(), folder) {
            return;
        }
        let unread_only = self.mail.manage.unread_only && folder == Folder::Inbox;
        let indices = self
            .mail_rows()
            .iter()
            .enumerate()
            .filter_map(|(i, m)| {
                (scope.accepts(m) && (!unread_only || self.mail_seen(m, folder) == Some(false)))
                    .then_some(i)
            })
            .collect::<Vec<_>>();
        if indices.is_empty() {
            let status = if !self.mail.manage.pending.is_empty() {
                crate::tr!("正在同步邮件…", "Syncing email…")
            } else if folder == Folder::Trash {
                crate::tr!("回收站为空", "Trash is empty")
            } else if unread_only {
                crate::tr!("没有未读邮件", "No unread email")
            } else {
                crate::tr!("还没有收到邮件", "No email yet")
            };
            c.text(
                bounds.left() + 6.,
                80.,
                status,
                11.,
                W::Regular,
                theme::GRAY,
                H::Left,
            );
            return;
        }
        let condensed = bounds.left() < 100.;
        let height = if condensed { 21.5 } else { 34. };
        let width = bounds.width() - 12.;
        let mut ui = scroll_ui(c, egui::Id::new(("mail-list", c.live)), bounds, 0.);
        ui.visuals_mut().widgets.inactive.bg_fill = Color32::from_gray(80);
        let mut operation = None;
        let area = egui::ScrollArea::vertical()
            .id_salt((
                "mail-list-scroll",
                folder == Folder::Trash,
                self.mail.manage.unread_only,
                scope.account.as_deref(),
                scope.since,
            ))
            .max_height(bounds.height() * c.s)
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible);
        let view = area.show_rows(&mut ui, height * c.s, indices.len(), |ui, visible| {
            for slot in visible {
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(width * c.s, height * c.s),
                    egui::Sense::hover(),
                );
                let mut row = Card::new(ui, rect.min, ui.clip_rect());
                row.s = c.s;
                row.live = c.live;
                let selected = indices[slot];
                let raw = &self.mail_rows()[selected];
                let hovered = ui
                    .ctx()
                    .pointer_hover_pos()
                    .is_some_and(|p| rect.contains(p) && ui.clip_rect().contains(p));
                if let Some(act) =
                    self.inbox_row(&row, raw, width, height, condensed, hovered, folder)
                {
                    operation = Some((selected, act));
                }
            }
        });
        if c.live {
            self.content_scroll = Some((view.id, view.state.offset.y));
        }
        if let Some((index, act)) = operation {
            let raw = self.mail_rows()[index].clone();
            match act {
                RowAction::Open => self.mail_open(&raw),
                RowAction::Manage(action) => {
                    self.mail_manage_request(Some(&raw.account), folder, action)
                }
            }
        }
    }
    fn mail_setup_prompt(&mut self, c: &Card) {
        c.text(
            42.,
            60.,
            crate::tr!("还没有邮箱", "No email accounts"),
            13.,
            W::Bold,
            theme::WHITE,
            H::Left,
        );
        fitted(
            c,
            42.,
            77.,
            crate::tr!(
                "在设置 → 邮箱里添加；授权码只存进系统凭据管理器",
                "Add an account in Settings → Email."
            ),
            344.,
            10.5,
            W::Regular,
            theme::GRAY,
            H::Left,
        );
        let glass = self.glassy();
        let (button, plate) = paint::material_capsule(
            c,
            42.,
            88.,
            84.,
            26.,
            "mail-setup",
            theme::BTN,
            theme::BTN_HOVER,
            glass.then_some((self.glass_controls_ready(), 0.16, 0.42)),
            #[cfg(all(windows, feature = "sdk-material"))]
            ControlRole::MailSetup,
        );
        plate.text(
            if glass { 84. } else { 58. },
            105.,
            crate::tr!("去添加", "Add account"),
            size::BODY,
            W::Regular,
            theme::WHITE,
            if glass { H::Center } else { H::Left },
        );
        if button.clicked() {
            self.open_mail_settings();
        }
    }
    fn code_tile(&self, c: &Card, item: &mail::Item) -> Option<String> {
        if self.glassy() {
            paint::glass_chip(c, 36., 36., 140., 86., 11., 0.05);
        } else {
            c.fill(36., 36., 140., 86., 11., theme::CARD);
        }
        let value = item.code.as_deref().unwrap_or("••••••");
        let size = 23. * (120. / c.text_w(value, 23., W::Bold)).min(1.);
        c.text(
            46.,
            51.,
            crate::tr!("验证码", "Code"),
            10.5,
            W::Regular,
            theme::GRAY,
            H::Left,
        );
        fitted(
            c,
            166.,
            51.,
            &item.from,
            78.,
            10.5,
            W::Semibold,
            theme::WHITE,
            H::Right,
        );
        c.text(46., 75., value, size, W::Bold, theme::GREEN, H::Left);
        fitted(
            c,
            46.,
            91.,
            &item.subject,
            120.,
            10.5,
            W::Regular,
            Color32::from_gray(190),
            H::Left,
        );
        c.text(
            46.,
            108.,
            crate::tr!("点击复制", "Click to copy"),
            10.5,
            W::Regular,
            theme::DIM,
            H::Left,
        );
        c.text(
            166.,
            108.,
            short_time(item),
            10.,
            W::Regular,
            theme::GRAY,
            H::Right,
        );
        let source = c.hit(42., 38., 128., 16., "mail-code-source");
        if source.hovered() {
            crate::quota_ui::bar_tooltip(
                source,
                crate::tr!("来自：{from}\n{subject}\n收件邮箱：{account}\n{time}","From: {from}\n{subject}\nTo: {account}\n{time}";from=item.from,subject=item.subject,account=item.account,time=item.time),
            );
        }
        let hit = c.hit(40., 56., 132., 38., ("mail-code", item.uid));
        if hit.hovered() {
            crate::quota_ui::bar_tooltip(
                hit.clone(),
                crate::tr!("复制 {from} 的验证码","Copy code from {from}";from=item.from),
            );
        }
        hit.clicked().then(|| value.to_owned())
    }
    fn inbox_scope(&mut self, c: &Card) -> Scope {
        let extension: Option<(String, crate::mail_manage_ui::MailView)> = None;
        let Some((owner, layout)) = extension else {
            self.mail.manage.view_account = None;
            return Scope {
                unread_count: true,
                ..Scope::default()
            };
        };
        let active = self
            .mail
            .accounts
            .iter()
            .filter(|a| a.enabled)
            .collect::<Vec<_>>();
        let slots = active.len() + 1;
        let mut index = self
            .mail
            .manage
            .view_account
            .as_ref()
            .filter(|(name, _)| name == &owner)
            .and_then(|(_, email)| {
                active
                    .iter()
                    .position(|a| a.email.eq_ignore_ascii_case(email))
            })
            .map_or(0, |idx| idx + 1);
        for (left, label, step, hint) in [
            (
                176.,
                "‹",
                slots - 1,
                crate::tr!("上一个邮箱", "Previous account"),
            ),
            (339., "›", 1, crate::tr!("下一个邮箱", "Next account")),
        ] {
            c.text(left + 8., 135., label, 12., W::Bold, theme::BLUE, H::Center);
            if c.hit(
                left,
                123.,
                16.,
                16.,
                ("mail-view-account-step", left as i32),
            )
            .on_hover_text(hint)
            .clicked()
            {
                index = (index + step) % slots;
            }
        }
        let account = index.checked_sub(1).map(|i| active[i].email.clone());
        let all = crate::tr!("全部邮箱", "All accounts");
        let label = account.as_deref().map_or(all, |email| {
            layout
                .aliases
                .get(&email.to_ascii_lowercase())
                .map_or(email, String::as_str)
        });
        fitted(
            c,
            267.,
            135.,
            label,
            144.,
            9.,
            W::Regular,
            theme::WHITE,
            H::Center,
        );
        let hit = c.hit(193., 123., 145., 16., "mail-view-account-current");
        if hit.hovered() {
            let suffix = layout.start_date.map_or(
                String::new(),
                |date| crate::tr!(" · {date} 起"," · From {date}";),
            );
            hit.on_hover_text(crate::tr!("{email}（{current}/{slots}）{suffix}","{email} ({current}/{slots}){suffix}";email=account.as_deref().unwrap_or(all),current=index+1));
        }
        self.mail.manage.view_account = account.as_ref().map(|email| (owner, email.clone()));
        Scope {
            account,
            since: layout.start_date,
            extension: true,
            unread_count: layout.show_unread,
        }
    }
    fn mail_filters(&mut self, c: &Card, scope: &Scope, left: f32, folder: Folder) -> bool {
        let trash = folder == Folder::Trash;
        let sync = self.settings.mail_sync_operations;
        if trash {
            let count = self
                .mail
                .manage
                .trash
                .iter()
                .filter(|m| scope.accepts(m))
                .count();
            let label = if sync {
                crate::tr!("回收站", "Trash")
            } else {
                crate::tr!("本机回收站", "Local trash")
            };
            c.text(
                left + 6.,
                47.,
                &format!("{label} {count}"),
                10.5,
                W::Semibold,
                theme::WHITE,
                H::Left,
            );
            c.text(
                375.,
                47.,
                crate::tr!("返回邮件", "Back"),
                10.,
                W::Regular,
                theme::BLUE,
                H::Right,
            );
            if c.hit(322., 33., 56., 19., "mail-trash-back").clicked() {
                self.mail_toggle_trash();
                return true;
            }
        } else {
            let mut count = 0;
            let mut unseen = 0;
            for raw in self.mail.recent.iter().filter(|m| scope.accepts(m)) {
                count += 1;
                if self.mail_seen(raw, folder) == Some(false) {
                    unseen += 1;
                }
            }
            for (x, unread, id, label) in [
                (
                    left,
                    false,
                    "mail-all",
                    crate::tr!("全部 {count}","All {count}";),
                ),
                (
                    left + 56.,
                    true,
                    "mail-unread",
                    if scope.unread_count {
                        crate::tr!("未读 {unseen}","Unread {unseen}";)
                    } else {
                        crate::tr!("未读", "Unread").into()
                    },
                ),
            ] {
                let on = self.mail.manage.unread_only == unread;
                if on {
                    c.fill(x, 33., 52., 19., 6., theme::BTN);
                }
                c.text(
                    x + 26.,
                    47.,
                    &label,
                    10.,
                    W::Semibold,
                    if on { theme::WHITE } else { theme::GRAY },
                    H::Center,
                );
                if c.hit(x, 33., 52., 19., id)
                    .on_hover_text(crate::tr!(
                        "当前加载的最近邮件",
                        "Recent emails loaded on this device"
                    ))
                    .clicked()
                {
                    self.mail.manage.unread_only = unread;
                }
            }
            c.text(
                307.,
                46.,
                if sync {
                    crate::tr!("同步", "Synced")
                } else {
                    crate::tr!("仅本机", "Local only")
                },
                8.,
                W::Regular,
                theme::DIM,
                H::Center,
            );
            let batch = (!scope.extension || (scope.account.is_some() && scope.since.is_none()))
                && self.mail.accounts.iter().any(|a| {
                    a.enabled
                        && scope
                            .account
                            .as_ref()
                            .is_none_or(|email| email.eq_ignore_ascii_case(&a.email))
                        && self.mail_ready(&a.email, folder)
                });
            let hint = if scope.extension && scope.since.is_some() {
                crate::tr!(
                    "有日期筛选时不支持批量标记，请逐封操作",
                    "With a date filter, mark each email individually"
                )
            } else if scope.extension && scope.account.is_none() {
                crate::tr!("请先选择具体邮箱", "Select an email account first")
            } else if !sync {
                crate::tr!(
                    "仅将当前范围内Jino的小岛已加载的邮件标为已读，不更改邮箱",
                    "Mark loaded messages in this view as read on this device"
                )
            } else if scope.extension {
                crate::tr!(
                    "将当前邮箱的未读邮件全部标为已读，并同步到邮箱",
                    "Mark all messages in this account as read and sync to the server"
                )
            } else {
                crate::tr!(
                    "将已连接邮箱的未读邮件全部标为已读",
                    "Mark all connected accounts as read"
                )
            };
            c.text(
                375.,
                47.,
                crate::tr!("全部已读", "Read all"),
                10.,
                W::Regular,
                if batch { theme::BLUE } else { theme::DIM },
                H::Right,
            );
            if c.hit(325., 33., 53., 19., "mail-read-all")
                .on_hover_text(hint)
                .clicked()
                && batch
            {
                self.mail_manage_request(scope.account.as_deref(), folder, Action::ReadAll);
            }
            let trash_button = c
                .hit(359., 122., 22., 17., "mail-trash")
                .on_hover_text(crate::tr!("回收站", "Trash"));
            crate::mail_manage_ui::trash_icon(
                c,
                370.,
                130.,
                if trash_button.hovered() {
                    theme::WHITE
                } else {
                    theme::GRAY
                },
            );
            if trash_button.clicked() {
                self.mail_toggle_trash();
                return true;
            }
        }
        let message = &self.mail.manage.message;
        if !message.is_empty() {
            fitted(
                c,
                42.,
                134.,
                message,
                125.,
                8.,
                W::Regular,
                theme::GRAY,
                H::Left,
            );
            let status = c.hit(40., 123., 130., 16., "mail-manage-status");
            if status.hovered() {
                status.clone().on_hover_text(crate::tr!("{message}\n点击刷新邮件状态","{message}\nClick to refresh email status";));
            }
            if status.clicked() {
                self.mail_manage_request(None, folder, Action::Load);
            }
        }
        false
    }
    fn inbox_row(
        &self,
        c: &Card,
        raw: &mail::Item,
        width: f32,
        height: f32,
        compact: bool,
        over: bool,
        folder: Folder,
    ) -> Option<RowAction> {
        let item = self.display_row(raw);
        let hidden = self.mail_code_hidden(raw);
        let read = self.mail_seen(raw, folder);
        let ready = self.mail_ready(&item.account, folder);
        let trash = folder == Folder::Trash;
        let ink = if read == Some(true) {
            theme::GRAY
        } else {
            theme::WHITE
        };
        let uid = item.uid;
        let account = item.account.as_str();
        let hit = c.hit(0., 0., width, height - 1., ("mail-row", uid, account));
        if over {
            c.fill(0., 0., width, height - 1., 5., Color32::from_gray(29));
        }
        if !trash && read == Some(false) {
            c.circle(5., if compact { 10.5 } else { 8. }, 2.1, theme::BLUE);
        }
        if compact {
            fitted(c, 12., 14., &item.from, 57., 11., W::Semibold, ink, H::Left);
            let room = (width - 128. - if hidden { 32. } else { 0. }).max(10.);
            let used = fitted(
                c,
                76.,
                14.,
                &item.subject,
                room,
                10.5,
                W::Regular,
                if read == Some(true) {
                    theme::GRAY
                } else {
                    Color32::from_gray(210)
                },
                H::Left,
            );
            if hidden {
                c.fill(80. + used, 5., 29., 12., 3., theme::BTN);
                c.text(
                    94.5 + used,
                    14.,
                    crate::tr!("已隐藏", "Hidden"),
                    8.,
                    W::Regular,
                    theme::GRAY,
                    H::Center,
                );
            }
        } else {
            fitted(
                c,
                12.,
                12.,
                &item.from,
                width - 65.,
                11.,
                W::Semibold,
                ink,
                H::Left,
            );
            fitted(
                c,
                12.,
                27.,
                &item.subject,
                width - 20.,
                10.,
                W::Regular,
                theme::GRAY,
                H::Left,
            );
        }
        let y = if compact { 10. } else { 8. };
        let mut act = None;
        if trash {
            c.text(
                width - 5.,
                y + 4.,
                crate::tr!("恢复", "Restore"),
                10.,
                W::Regular,
                if ready { theme::BLUE } else { theme::DIM },
                H::Right,
            );
            if c.hit(width - 39., 0., 36., 20., ("mail-restore", uid, account))
                .clicked()
                && ready
            {
                act = Some(Action::Move { uid });
            }
        } else if over && ready {
            let seen = read == Some(true);
            c.ring(width - 35., y, 4.7, 1.1, theme::GRAY);
            paint::check(
                c,
                width - 35.,
                y,
                6.,
                if seen { 1. } else { 0. },
                1.1,
                theme::GRAY,
            );
            if c.hit(width - 45., 0., 20., 20., ("mail-seen", uid, account))
                .on_hover_text(if seen {
                    crate::tr!("标为未读", "Mark unread")
                } else {
                    crate::tr!("标为已读", "Mark read")
                })
                .clicked()
            {
                act = Some(Action::Read { uid, seen: !seen });
            }
            let bin = c
                .hit(width - 24., 0., 21., 20., ("mail-delete", uid, account))
                .on_hover_text(delete_hint(self.settings.mail_sync_operations));
            crate::mail_manage_ui::trash_icon(
                c,
                width - 14.,
                y,
                if bin.hovered() {
                    theme::RED
                } else {
                    theme::GRAY
                },
            );
            if bin.clicked() {
                act = Some(Action::Move { uid });
            }
        } else {
            c.text(
                width - 6.,
                y + 4.,
                short_time(&item),
                10.,
                W::Regular,
                theme::GRAY,
                H::Right,
            );
        }
        c.seg(
            (6., height - 0.5),
            (width - 6., height - 0.5),
            0.5,
            Color32::from_gray(40),
        );
        if hit.hovered() {
            crate::quota_ui::bar_tooltip(
                hit.clone(),
                crate::tr!("{from}\n{subject}\n收件邮箱：{account}\n{time}","{from}\n{subject}\nTo: {account}\n{time}";from=item.from,subject=item.subject,time=item.time),
            );
        }
        act.map(RowAction::Manage)
            .or_else(|| hit.clicked().then_some(RowAction::Open))
    }
}
