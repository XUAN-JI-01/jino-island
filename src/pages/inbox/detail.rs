use super::*;

impl App {
    pub(crate) fn mail_detail(&mut self, c: &Card, raw: &mail::Item, commands: &mut Vec<Cmd>) {
        let item = self.display_row(raw);
        let hidden = self.mail_code_hidden(raw);
        let uid = item.uid;
        c.fill(36., 36., 347., 188., 11., theme::CARD);
        let back = c.hit(330., 42., 44., 14., ("mail-back", uid));
        c.text(
            374.,
            50.,
            crate::tr!("返回", "Back"),
            10.5,
            W::Regular,
            if c.hover_t(&back).0 > 0.5 {
                theme::WHITE
            } else {
                theme::GRAY
            },
            H::Right,
        );
        if back.clicked() {
            self.mail.open_uid = None;
            return;
        }
        self.detail_toolbar(c, &item, raw);
        fitted(
            c,
            46.,
            73.,
            &item.subject,
            328.,
            13.5,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        c.hit(46., 58., 328., 20., ("mail-subject", &item.account, uid))
            .on_hover_text(&item.subject);
        let address = crate::tr!("收件邮箱：{name}","To: {name}";name=item.account);
        fitted(
            c,
            46.,
            92.,
            &address,
            230.,
            10.,
            W::Regular,
            Color32::from_gray(175),
            H::Left,
        );
        c.hit(46., 80., 230., 16., ("mail-account", &item.account, uid))
            .on_hover_text(address);
        c.text(
            374.,
            92.,
            &item.time,
            10.,
            W::Regular,
            Color32::from_gray(170),
            H::Right,
        );
        let lines = self.mail_body_lines(&item);
        let mut ui = scroll_ui(
            c,
            egui::Id::new(("mail-content", &item.account, uid, c.live)),
            Rect::from_min_max(Pos2::new(46., 104.), Pos2::new(374., 194.)),
            6.,
        );
        let scroll = egui::ScrollArea::vertical()
            .id_salt(("mail-body", &item.account, uid))
            .auto_shrink([false, false])
            .max_height(90. * c.s)
            .show(&mut ui, |ui| {
                if !lines.is_empty() {
                    crate::mail_reader::body_ui(ui, &lines, 11.5 * c.s);
                } else if item.links.is_empty() {
                    let empty = crate::tr!("（这封邮件没有正文）", "(This email has no body)");
                    ui.label(
                        egui::RichText::new(empty)
                            .font(c.font(12., W::Regular))
                            .color(theme::DIM),
                    );
                }
                for link in &item.links {
                    let caption = format!("{} ↗", c.fit(&link.label, 12., W::Regular, 295.));
                    let label = egui::RichText::new(caption)
                        .font(c.font(12., W::Regular))
                        .color(theme::BLUE);
                    if ui
                        .add(egui::Link::new(label))
                        .on_hover_text(&link.url)
                        .clicked()
                    {
                        commands.push(Cmd::OpenUrl(link.url.clone()));
                    }
                }
            });
        if c.live {
            self.content_scroll = Some((scroll.id, scroll.state.offset.y));
        }
        let status = &self.mail.manage.message;
        if !status.is_empty() {
            fitted(
                c,
                46.,
                229.,
                status,
                130.,
                8.,
                W::Regular,
                theme::GRAY,
                H::Left,
            );
            c.hit(44., 219., 132., 15., "mail-detail-status")
                .on_hover_text(status);
        }
        c.seg((46., 199.), (374., 199.), 0.6, Color32::from_gray(48));
        if hidden {
            c.text(
                46.,
                214.,
                crate::tr!(
                    "验证码已隐藏（不代表失效）",
                    "Code hidden. It may still be valid."
                ),
                11.,
                W::Regular,
                theme::GRAY,
                H::Left,
            );
            c.text(
                374.,
                214.,
                crate::tr!("查看 15 秒", "Reveal for 15s"),
                10.5,
                W::Regular,
                theme::BLUE,
                H::Right,
            );
            if c.hit(290., 200., 86., 24., ("mail-reveal", uid)).clicked() {
                self.reveal_mail_code(raw);
            }
            return;
        }
        if let Some(event) = &item.meeting {
            let ignored = self.mail_event_ignored(event);
            let (state, action, ink) = if ignored {
                (
                    crate::tr!("已忽略", "Ignored"),
                    crate::tr!("恢复日程", "Restore"),
                    theme::DIM,
                )
            } else {
                (
                    crate::tr!("日程", "Event"),
                    crate::tr!("忽略日程", "Ignore"),
                    theme::GREEN,
                )
            };
            c.text(
                46.,
                214.,
                &format!("{state} · {}", event.at),
                10.5,
                W::Regular,
                ink,
                H::Left,
            );
            c.text(374., 214., action, 10.5, W::Regular, theme::GRAY, H::Right);
            if c.hit(316., 200., 60., 24., ("mail-ignore-event", uid))
                .on_hover_text(&event.title)
                .clicked()
            {
                self.toggle_mail_event(event);
            }
            return;
        }
        if let Some(code) = &item.code {
            let caption = crate::tr!("验证码 {code}","Code {code}";);
            let w = c.text(46., 214., &caption, 13., W::Semibold, theme::GREEN, H::Left);
            let hint = c.text(
                52. + w,
                214.,
                crate::tr!("点击复制", "Click to copy"),
                10.5,
                W::Regular,
                theme::DIM,
                H::Left,
            );
            if c.hit(42., 200., w + 14. + hint, 24., ("mail-detail-code", uid))
                .clicked()
            {
                commands.push(Cmd::Copy(code.clone()));
                self.code_copied(code);
            }
        }
    }
    fn detail_toolbar(&mut self, c: &Card, item: &mail::Item, raw: &mail::Item) {
        let folder = self.mail.manage.folder();
        let trash = folder == Folder::Trash;
        let ready = self.mail_ready(&item.account, folder);
        let seen = self.mail_seen(raw, folder) == Some(true);
        let uid = item.uid;
        fitted(
            c,
            46.,
            50.,
            &item.from,
            112.,
            11.5,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        let change = if trash {
            crate::tr!("恢复", "Restore")
        } else if seen {
            crate::tr!("标为未读", "Mark unread")
        } else {
            crate::tr!("标为已读", "Mark read")
        };
        c.text(
            215.,
            50.,
            change,
            9.,
            W::Regular,
            if ready { theme::BLUE } else { theme::DIM },
            H::Right,
        );
        let mut action = None;
        if c.hit(166., 39., 50., 18., ("mail-detail-seen", uid))
            .clicked()
            && ready
        {
            action = Some(if trash {
                Action::Move { uid }
            } else {
                Action::Read { uid, seen: !seen }
            });
        }
        if !trash {
            c.text(
                252.,
                50.,
                crate::tr!("删除", "Delete"),
                9.,
                W::Regular,
                if ready { theme::RED } else { theme::DIM },
                H::Right,
            );
            if c.hit(220., 39., 35., 18., ("mail-detail-delete", uid))
                .on_hover_text(delete_hint(self.settings.mail_sync_operations))
                .clicked()
                && ready
            {
                action = Some(Action::Move { uid });
            }
        }
        if let Some(action) = action {
            self.mail_manage_request(Some(&item.account), folder, action);
        }
        let reader = c
            .hit(266., 42., 60., 14., ("mail-read", &item.account, uid))
            .on_hover_text(crate::tr!(
                "在独立窗口阅读完整正文",
                "Read the full message in a separate window"
            ));
        c.text(
            324.,
            50.,
            crate::tr!("阅读全文", "Open email"),
            10.5,
            W::Regular,
            if reader.hovered() {
                theme::BLUE
            } else {
                theme::GRAY
            },
            H::Right,
        );
        if reader.clicked() {
            self.mail_open_reader(raw);
        }
    }
}
