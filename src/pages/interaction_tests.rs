use super::*;
use egui::{Event, Modifiers, PointerButton};
use std::path::PathBuf;

struct Storage(Option<std::ffi::OsString>, PathBuf);
impl Storage {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!(
            "dabai-page-input-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let old = std::env::var_os("DAOZAI_DATA_DIR");
        std::env::set_var("DAOZAI_DATA_DIR", &directory);
        Self(old, directory)
    }
}
impl Drop for Storage {
    fn drop(&mut self) {
        if let Some(old) = self.0.take() {
            std::env::set_var("DAOZAI_DATA_DIR", old);
        } else {
            std::env::remove_var("DAOZAI_DATA_DIR");
        }
        let _ = std::fs::remove_dir_all(&self.1);
    }
}
struct Panel {
    ctx: egui::Context,
    app: App,
    page: u8,
    env: Env,
    commands: Vec<Cmd>,
    scale: f32,
}
impl Panel {
    fn new(scale: f32) -> Self {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(scale);
        let app = App::new(
            &ctx,
            crate::app::Options {
                fetch_lyrics: false,
                pet_idle: 1e8,
            },
        );
        Self {
            ctx,
            app,
            page: 1,
            env: Env {
                today: "2026-12-03".into(),
                clock: "10:20:00".into(),
                ..Default::default()
            },
            commands: vec![],
            scale,
        }
    }
    fn frame(&mut self, events: Vec<Event>) {
        self.env.t += 1. / 60.;
        self.app.t = self.env.t;
        let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(850., 510.));
        let input = egui::RawInput {
            time: Some(self.env.t),
            screen_rect: Some(bounds),
            events,
            focused: true,
            ..Default::default()
        };
        let _ = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let c = Card::new(ui, egui::pos2(57., 38.), ui.max_rect())
                        .scaled(0., 0., self.scale);
                    let app = &mut self.app;
                    match self.page {
                        0 => {
                            app.page_music(&c, &self.env, &mut self.commands);
                            if app.music_volume_open {
                                app.draw_music_volume(&c, &mut self.commands);
                            }
                        }
                        1 => app.page_focus(&c, &c, &self.env),
                        2 => app.page_water(&c, &c, &self.env),
                        3 if app.desk.view == crate::capsule_desk::View::Clipboard => {
                            app.page_clipboard(&c, &mut self.commands)
                        }
                        3 => app.page_shelf(&c, &c, &self.env, &mut self.commands),
                        4 => app.page_todo(&c,&c, &self.env, &mut self.commands),
                        5 => app.page_mail(&c, &self.env, &mut self.commands),
                        _ => unreachable!(),
                    }
                });
        });
    }
    fn settle(&mut self) {
        for _ in 0..8 {
            self.frame(vec![]);
        }
    }
    fn aligned(&mut self,keys:[&str;2]){
        self.settle();
        let [a,b]=keys.map(|key|self.ctx.read_response(egui::Id::new(("card",true,key))).expect("live button").interact_rect);
        assert!((a.center().y-b.center().y).abs()*self.scale<=1.,"{keys:?} {a:?} {b:?}");
        assert!((a.height()-b.height()).abs()*self.scale<=1.);
        assert!(!a.intersects(b));
    }
    fn click(&mut self, key: impl std::hash::Hash) {
        self.interact(egui::Id::new(("card", true, key)), 0.5);
    }
    fn interact(&mut self, id: egui::Id, ratio: f32) {
        self.settle();
        let r = self
            .ctx
            .read_response(id)
            .expect("a live painted control")
            .interact_rect;
        assert!(r.is_positive(), "{id:?} must be inside the visible card");
        let pos = egui::pos2(r.left() + r.width() * ratio, r.center().y);
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }
}
#[test]
fn focus_drink_and_task_controls_follow_the_rendered_targets() {
    let _guard = crate::ui_tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    for scale in [1., 1.25, 1.5, 2.] {
        let _data = Storage::new();
        let mut p = Panel::new(scale);
        p.app.settings.rest_minutes = 7;
        p.click("f-rest");
        assert!(p.app.pomo.phase == Phase::Rest && !p.app.pomo.running);
        assert_eq!(p.app.pomo.remaining, 420.);
        p.click("f-start");
        assert!(p.app.pomo.running);
        p.click("f-reset");
        assert!(!p.app.pomo.running);
        p.page = 2;
        p.app.settings.serving_ml = 250;
        p.aligned(["w-set","w-drink"]);
        p.click("w-drink");
        assert_eq!(p.app.water.drunk_ml, 250);
        p.click("water-undo");
        assert_eq!(p.app.water.drunk_ml, 0);
        p.app.todos.items = vec![crate::model::TodoItem::new("Write a report")];
        p.page = 4;
        p.click(("todo", 0usize, "Write a report"));
        assert!(p.app.todos.items[0].done_for(&p.env.today));
        p.aligned(["t-add","t-edit"]);
        p.click("t-edit");
        assert_eq!(p.app.editing, Some(0));
        assert_eq!(p.app.buf, "Write a report");
    }
}
#[test]
fn shelf_and_clipboard_actions_preserve_files_and_pinned_entries() {
    let _guard = crate::ui_tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    for scale in [1., 1.25, 1.5] {
        let data = Storage::new();
        let mut p = Panel::new(scale);
        p.page = 3;
        let path = data.1.join("keep.txt");
        std::fs::write(&path, "original").unwrap();
        p.app.shelf.add(&path).unwrap();
        assert_eq!(p.app.shelf.items.len(), 1);
        p.click(("shelf-remove", &path));
        assert!(
            p.app.shelf.items.is_empty(),
            "shelf={:?} events={:?}",
            p.app.shelf.items,
            p.commands
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
        p.app.clipboard.lock().push("visible pinned", "08:00");
        p.app.clipboard.lock().push("remove this", "09:00");
        p.app.show_clipboard();
        p.settle();
        p.click(("clip-pin", 1usize));
        assert!(p.app.clipboard.lock().items[1].pinned);
        p.click("clip-clear");
        assert_eq!(p.app.clipboard.lock().items.len(), 2);
        p.click("clip-clear");
        let history = p.app.clipboard.lock();
        assert_eq!(history.items.len(), 1);
        assert_eq!(history.items[0].text, "visible pinned");
    }
}
#[test]
fn active_music_controls_emit_requested_media_commands() {
    let _guard = crate::ui_tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _data = Storage::new();
    let mut p = Panel::new(1.5);
    p.page = 0;
    p.app.media = crate::smtc::NowPlaying {
        source: "QQMusic.exe".into(),
        title: "Offline sample".into(),
        artist: "Sample".into(),
        duration: 100.,
        position: 8.,
        playing: true,
        ..Default::default()
    };
    p.app.music_volume_ui = Some((38, false));
    p.app.show_lyrics = false;
    p.interact(egui::Id::new(("card-drag", true, "m-seek")), 0.7);
    assert!(p.commands.iter().any(
        |cmd| matches!(cmd,Cmd::Media(Transport::Seek(value)) if (65. ..75.).contains(value))
    ));
    p.click("m-next");
    assert!(p.commands.contains(&Cmd::Media(Transport::Next)));
    p.click("m-lyr");
    assert!(p.app.show_lyrics);
    p.click("m-volume");
    assert!(p.app.music_volume_open);
    p.click("m-volume-mute");
    assert!(p.commands.contains(&Cmd::MusicVolume(
        Transport::SetMute(true),
        "QQMusic.exe".into()
    )));
}
fn message(account: &str, uid: u32, code: Option<&str>) -> mail::Item {
    mail::Item {
        uid,
        account: account.into(),
        from: "Offline fixture".into(),
        subject: "Inbox fixture".into(),
        received_unix: None,
        time: "09:00".into(),
        summary: "Body of synthetic inbox item.".into(),
        html: "".into(),
        links: vec![],
        code: code.map(str::to_owned),
        meeting: None,
    }
}
#[test]
fn list_navigation_uses_both_account_and_uid_and_respects_code_privacy() {
    let _guard = crate::ui_tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _data = Storage::new();
    let mut p = Panel::new(1.25);
    p.page = 5;
    for email in ["first@example.invalid", "second@example.invalid"] {
        p.app.mail.accounts.push(mail::Account {
            use_windows_proxy: false,
            custom: None,
            email: email.into(),
            provider: mail::Provider::Qq,
            enabled: true,
        });
    }
    let first = message("first@example.invalid", 12, Some("207351"));
    let second = message("second@example.invalid", 12, None);
    p.app.settings.mail_code = true;
    p.app.mail.recent = vec![first.clone(), second.clone()];
    p.app.mail.privacy.reveal(&first, 0.);
    p.click(("mail-code", 12u32));
    assert!(p.commands.contains(&Cmd::Copy("207351".into())));
    p.click(("mail-row", 12u32, "second@example.invalid"));
    assert_eq!(p.app.mail.open_uid, Some((second.account.clone(), 12)));
    p.click(("mail-back", 12u32));
    assert!(p.app.mail.open_uid.is_none());
    p.env.t = 410.;
    p.settle();
    assert!(p.app.mail_code_hidden(&first));
    assert!(p.app.mail_list_bounds().left() < 100.);
}
