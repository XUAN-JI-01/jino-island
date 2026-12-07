//! Native reader for a selected, privacy-filtered message. Links open only after a click.
use crate::{
    app::{App, Cmd},
    mail,
    mail_format::{self, Kind},
    mail_manage::{Action, Folder},
    theme::{self, W},
};
use eframe::egui::{self, Color32};
use std::borrow::Cow;

fn paragraph(
    ui: &mut egui::Ui,
    text: &str,
    line: &mail_format::Line,
    size: f32,
    ink: Color32,
    bold: bool,
) {
    let value: egui::WidgetText = if line.rich && text.contains("**") {
        let mut job = egui::text::LayoutJob::default();
        let mut emphasis = false;
        for part in text.split("**") {
            if !part.is_empty() {
                job.append(
                    part,
                    0.,
                    egui::TextFormat {
                        font_id: theme::font(
                            size,
                            if bold || emphasis {
                                W::Bold
                            } else {
                                W::Regular
                            },
                        ),
                        color: ink,
                        ..Default::default()
                    },
                );
            }
            emphasis = !emphasis;
        }
        job.into()
    } else {
        let label = egui::RichText::new(text).size(size).color(ink);
        (if bold { label.strong() } else { label }).into()
    };
    ui.add(egui::Label::new(value).wrap().selectable(true));
}
pub(crate) fn body_ui(ui: &mut egui::Ui, lines: &[mail_format::Line], base: f32) {
    let unit = base / 14.;
    ui.spacing_mut().indent = 16. * unit;
    ui.spacing_mut().item_spacing.y = 2. * unit;
    for (i, line) in lines.iter().enumerate() {
        let (points, gray, margin, bold, indented, prefix) = match line.kind {
            Kind::Gap => {
                ui.add_space(7. * unit);
                continue;
            }
            Kind::Divider => {
                ui.add_space(5. * unit);
                ui.separator();
                ui.add_space(5. * unit);
                continue;
            }
            Kind::Title => (18., 255, 6., true, false, ""),
            Kind::Heading => (16., 248, 8., true, false, ""),
            Kind::Body => (14., 232, 0., false, false, ""),
            Kind::Bullet => (14., 232, 0., false, true, "•  "),
            Kind::Numbered => (14., 232, 0., false, true, ""),
            Kind::Quote => (13.5, 176, 3., false, true, "│  "),
        };
        if margin > 0. {
            ui.add_space(margin * unit);
        }
        let text = if prefix.is_empty() {
            Cow::Borrowed(line.text.as_str())
        } else {
            Cow::Owned(format!("{prefix}{}", line.text))
        };
        let show = |ui: &mut egui::Ui| {
            paragraph(
                ui,
                &text,
                line,
                points * unit,
                Color32::from_gray(gray),
                bold,
            )
        };
        if indented {
            ui.indent(("mail-paragraph", i), show);
        } else {
            show(ui);
        }
    }
}
#[derive(Default)]
struct Response {
    close: bool,
    reveal: bool,
    toggle: bool,
    operation: Option<Action>,
    url: Option<String>,
}
fn metadata(ui: &mut egui::Ui, item: &mail::Item) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(&item.subject)
                .color(Color32::WHITE)
                .strong()
                .size(20.),
        )
        .wrap(),
    );
    egui::Grid::new("mail-reader-meta")
        .spacing([12., 5.])
        .show(ui, |ui| {
            for (key, value) in [
                (crate::tr!("发件人", "From"), &item.from),
                (crate::tr!("收件邮箱", "To"), &item.account),
                (crate::tr!("时间", "Time"), &item.time),
            ] {
                ui.colored_label(Color32::from_gray(160), key);
                ui.colored_label(Color32::from_gray(220), value);
                ui.end_row();
            }
        });
}
struct Reader<'a> {
    item: &'a mail::Item,
    body: &'a [mail_format::Line],
    folder: Folder,
    ready: bool,
    seen: bool,
    hidden: bool,
    ignored: bool,
    feedback: &'a str,
}
impl Reader<'_> {
    fn draw(&self, ui: &mut egui::Ui, out: &mut Response) {
        let item = self.item;
        metadata(ui, item);
        ui.horizontal_wrapped(|ui| {
            let trash = self.folder == Folder::Trash;
            if !trash {
                let label = if self.seen {
                    crate::tr!("标为未读", "Mark unread")
                } else {
                    crate::tr!("标为已读", "Mark read")
                };
                if ui
                    .add_enabled(self.ready, egui::Button::new(label))
                    .clicked()
                {
                    out.operation = Some(Action::Read {
                        uid: item.uid,
                        seen: !self.seen,
                    });
                }
            }
            let label = if trash {
                crate::tr!("恢复到收件箱", "Restore to inbox")
            } else {
                crate::tr!("移到回收站", "Move to trash")
            };
            if ui
                .add_enabled(self.ready, egui::Button::new(label))
                .clicked()
            {
                out.operation = Some(Action::Move { uid: item.uid });
            }
            if !self.feedback.is_empty() {
                ui.label(
                    egui::RichText::new(self.feedback)
                        .size(11.)
                        .color(Color32::from_gray(160)),
                );
            }
        });
        if let Some(event) = &item.meeting {
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::tr!("日程 · {} · {}","Event · {} · {}";event.at,event.title));
                let label = if self.ignored {
                    crate::tr!("恢复日程", "Restore event")
                } else {
                    crate::tr!("忽略日程", "Dismiss event")
                };
                out.toggle = ui.button(label).clicked();
            });
        }
        if self.hidden {
            ui.label(crate::tr!(
                "验证码和相关链接已隐藏。",
                "The verification code and related links are hidden."
            ));
            out.reveal = ui
                .button(crate::tr!(
                    "主动查看验证码与正文 15 秒",
                    "Show code and email for 15 seconds"
                ))
                .clicked();
        }
        ui.separator();
        ui.label(
            egui::RichText::new(crate::tr!(
                "鼠标滚轮或拖动右侧滚动条查看全文",
                "Scroll or drag the scrollbar to read the full message"
            ))
            .size(11.5)
            .color(Color32::from_gray(160)),
        );
        ui.style_mut().spacing.scroll.floating = false;
        egui::ScrollArea::vertical()
            .id_salt(("mail-reader-body", &item.account, item.uid))
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                if self.body.is_empty() {
                    ui.colored_label(
                        Color32::from_gray(200),
                        crate::tr!("（这封邮件没有正文）", "(This message has no body)"),
                    );
                } else {
                    body_ui(ui, self.body, 14.);
                }
                if self.hidden || item.links.is_empty() {
                    return;
                }
                ui.add_space(12.);
                ui.separator();
                ui.strong(crate::tr!("邮件中的链接", "Links in this email"));
                for target in &item.links {
                    if ui.link(&target.label).on_hover_text(&target.url).clicked() {
                        out.url = mail::web_url(&target.url);
                    }
                }
            });
    }
}
impl App {
    pub fn mail_reader_ui(&mut self, ctx: &egui::Context) {
        if !self.module_on(crate::app::MAIL_PAGE) {
            return;
        }
        let Some(raw) = self.mail.reading.as_ref() else {
            return;
        };
        let folder = if self.mail.manage.reader_trash {
            Folder::Trash
        } else {
            Folder::Inbox
        };
        let ready = self.mail_reader_ready(raw, folder);
        let seen = self.mail_seen(raw, folder) == Some(true);
        let hidden = self.mail_code_hidden(raw);
        let timed = raw.code.is_some();
        let item = self.display_mail(raw);
        let ignored = item
            .meeting
            .as_ref()
            .is_some_and(|e| self.mail_event_ignored(e));
        let lines = self.mail_body_lines(&item);
        let first = std::mem::take(&mut self.mail.reader_focus);
        let view = Reader {
            item: &item,
            body: &lines,
            folder,
            ready,
            seen,
            hidden,
            ignored,
            feedback: &self.mail.manage.message,
        };
        let frame = egui::ViewportBuilder::default()
            .with_title(crate::tr!("邮件全文 · Jino的小岛", "Email · Jino的小岛"))
            .with_inner_size([700., 620.])
            .with_min_inner_size([500., 380.]);
        let mut out = Response::default();
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("daozai-mail-reader"),
            frame,
            |ctx, _| {
                if first {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                if timed {
                    ctx.request_repaint_after(std::time::Duration::from_secs(1));
                }
                out.close = ctx.input(|i| i.viewport().close_requested());
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::new()
                            .fill(Color32::from_rgb(25, 25, 27))
                            .inner_margin(22),
                    )
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.;
                        view.draw(ui, &mut out);
                    });
            },
        );
        if let Some(op) = out.operation.filter(|_| {
            self.mail
                .reading
                .as_ref()
                .is_some_and(|raw| self.mail_reader_ready(raw, folder))
        }) {
            self.mail_manage_request(Some(&item.account), folder, op);
            ctx.request_repaint();
        }
        if out.reveal {
            if let Some(raw) = self.mail.reading.clone() {
                self.reveal_mail_code(&raw);
                ctx.request_repaint();
            }
        }
        if out.toggle {
            if let Some(event) = &item.meeting {
                self.toggle_mail_event(event);
            }
        }
        if let Some(url) = out.url {
            self.pending.push(Cmd::OpenUrl(url));
            ctx.request_repaint();
        }
        if out.close {
            self.mail.reading = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offscreen_reader_preserves_body_and_omits_hidden_links() {
        let link = "Open the project notes";
        let item = mail::Item {
            account: "test@example.invalid".into(),
            from: "Local fixture".into(),
            subject: "Review".into(),
            time: "12:00".into(),
            code: None,
            received_unix: None,
            summary: "First paragraph".into(),
            html: "".into(),
            links: vec![mail::Link {
                label: link.into(),
                url: "https://example.invalid/doc".into(),
            }],
            meeting: None,
            uid: 77,
        };
        let lines = mail_format::item_lines(&item);
        for hidden in [false, true] {
            let context = egui::Context::default();
            let data = Reader {
                item: &item,
                body: &lines,
                folder: Folder::Inbox,
                ready: false,
                seen: false,
                hidden,
                ignored: false,
                feedback: "",
            };
            let output = context.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800., 700.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| data.draw(ui, &mut Response::default()));
                },
            );
            let visible = |text: &str| {
                output.shapes.iter().any(
                    |shape| matches!(&shape.shape,egui::Shape::Text(t) if t.galley.text()==text),
                )
            };
            assert!(visible("First paragraph"));
            assert!(visible("test@example.invalid"));
            assert_eq!(visible(link), !hidden);
        }
    }
}
