use super::*;
use crate::quota::{Account, Event, Provider, Snapshot};

#[test]
fn official_accounts_ignore_late_data_and_keep_the_users_settings() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    for provider in [Provider::Doubao, Provider::GrokBot, Provider::Gemini] {
        let mut h = H::new();
        let account = Account {
            id: "previous-account".into(), provider, alias: "工作账号".into(),
            source: "fixture-only".into(), slot: Some("a".repeat(64)), enabled: true, pinned: true,
        };
        h.app.quota.config.accounts = vec![account.clone()];
        h.app.quota.config.selected = account.id.clone();
        h.app.quota.rows.clear();
        h.app.quota.receive(Event { id: account.id.clone(), result: Ok(Snapshot::default()) });
        assert!(!h.app.quota.rows.contains_key(&account.id));
        assert_eq!(h.app.quota.config.accounts, [account.clone()]);
        assert_eq!(h.app.quota.config.selected, account.id);
        assert!(provider.official_usage_page().is_some());
    }
}

fn wb_account(id: &str, slot: Option<String>) -> Account {
    Account {
        id: id.into(), provider: Provider::WorkBuddy, alias: "我的工作账号".into(),
        source: Default::default(), slot, enabled: true, pinned: true,
    }
}

fn fixture_balance() -> Snapshot {
    Snapshot {
        at: chrono::Utc::now().timestamp(),
        credits: Some(crate::quota::workbuddy::Credits {
            remaining: 3531.61,
            packages: vec![("套餐".into(), 500.), ("赠送".into(), 3031.61)],
        }),
        ..Default::default()
    }
}

#[derive(Clone, Copy)]
enum Surface { Card, Settings }

fn draw(h: &mut H, surface: Surface, events: Vec<egui::Event>) {
    h.t += 0.02;
    let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(720., 800.));
    let out = h.ctx.run(egui::RawInput {
        screen_rect: Some(screen), time: Some(h.t), events, focused: true, ..Default::default()
    }, |ctx| {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| match surface {
            Surface::Card => {
                let c = crate::paint::Card::new(ui, Pos2::ZERO, screen);
                h.app.page_quota(&c, &c);
            }
            Surface::Settings => h.app.quota_settings(ui),
        });
    });
    h.shapes = out.shapes;
}

fn label(h: &H, text: &str) -> Option<Pos2> {
    h.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect().center()),
        _ => None,
    })
}

fn tap(h: &mut H, surface: Surface, text: &str) {
    let pos = label(h, text).expect(text);
    for pressed in [true, false] {
        draw(h, surface, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
        }]);
    }
}

#[test]
fn workbuddy_wallet_card_switches_sources_keeps_the_saved_account_and_last_reading() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    let mut watched = wb_account("kept", Some("a".repeat(64)));
    watched.pinned = false;
    let before = wb_account("other", Some("b".repeat(64)));
    h.app.quota.config.accounts = vec![before.clone(), watched.clone()];
    h.app.quota.config.jimeng_position = Some(1);
    h.app.quota.config.selected = watched.id.clone();
    h.app.dabai.jimeng.selected = false;
    h.app.quota_event(Event { id: watched.id.clone(), result: Ok(fixture_balance()) });
    for _ in 0..3 { draw(&mut h, Surface::Card, Vec::new()); }
    tap(&mut h, Surface::Card, "从客户端读取积分");
    let mut client = watched.clone();
    client.source = crate::quota::workbuddy::DISPLAY_SOURCE.into();
    assert_eq!(h.app.quota.config.accounts, [before.clone(), client.clone()]);
    assert_eq!(crate::quota::Config::load().accounts, [before.clone(), client]);
    assert!(h.app.quota.rows.get(&watched.id).is_none());
    assert!(!h.app.quota.connect_open && h.app.quota.workbuddy_connecting.is_none());
    assert!(h.app.pending.iter().any(|cmd| matches!(cmd, crate::app::Cmd::WorkBuddyBindingChanged(id) if id == &watched.id)));
    assert!(!h.app.pending.iter().any(|cmd| matches!(cmd, crate::app::Cmd::OpenUrl(_))));
    for _ in 0..3 { draw(&mut h, Surface::Card, Vec::new()); }
    assert!(label(&h,"当前客户端账号").is_some() && label(&h,"连接账号").is_none());
    let at = 1_780_000_205;
    let mut sample = fixture_balance();
    sample.credits.as_mut().unwrap().remaining = 948.5;
    sample.plan = "WorkBuddy 客户端".into();
    sample.at = at;
    h.app.quota_event(Event { id: watched.id.clone(), result: Ok(sample) });
    h.app.quota_event(Event { id: watched.id.clone(), result: Err("钱包已关闭".into()) });
    draw(&mut h, Surface::Card, Vec::new());
    assert!(label(&h,"948.5").is_some());
    assert!(h.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().starts_with("上次读取 · "))));
    tap(&mut h, Surface::Card, "刷新积分");
    assert!(h.app.pending.iter().any(|cmd| matches!(cmd,crate::app::Cmd::QuotaRefresh)));
    tap(&mut h, Surface::Card, "使用授权查询");
    assert_eq!(h.app.quota.config.accounts, [before.clone(), watched.clone()]);
    assert_eq!(h.app.quota.balance_text(&watched.id).as_deref(),Some("3.5k"));
    for _ in 0..2 { draw(&mut h,Surface::Card,Vec::new()); }
    tap(&mut h, Surface::Card,"从客户端读取积分");
    assert_eq!(h.app.quota.rows[&watched.id].as_ref().unwrap().at, at);
    assert_eq!(h.app.quota.balance_text(&watched.id).as_deref(),Some("948.5"));
    assert_eq!(h.app.quota.config.jimeng_position,Some(1));
}

#[test]
fn workbuddy_wallet_can_be_added_without_signing_in_and_removed_from_the_same_detail_row() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.app.settings_open = true;
    h.app.quota.provider = Provider::WorkBuddy;
    for _ in 0..3 { draw(&mut h, Surface::Settings, Vec::new()); }
    tap(&mut h, Surface::Settings, "＋ 添加账号");
    for _ in 0..2 { draw(&mut h, Surface::Settings, Vec::new()); }
    tap(&mut h, Surface::Settings, "从客户端读取积分");
    let config = crate::quota::Config::load();
    let [row] = config.accounts.as_slice() else { panic!("one wallet expected"); };
    assert!(crate::quota::workbuddy::uses_display(row) && row.enabled && row.pinned && row.slot.is_none());
    assert_eq!(config.selected,row.id);
    assert!(!h.app.quota.connect_open && h.app.quota.workbuddy_connecting.is_none());
    assert!(!h.app.pending.iter().any(|cmd| matches!(cmd,crate::app::Cmd::OpenUrl(_))));
    for _ in 0..3 { draw(&mut h, Surface::Settings, Vec::new()); }
    for text in ["积分来源 · 当前客户端账号", "使用授权查询"] {
        assert!(label(&h,text).is_some(), "{text}");
    }
    assert!(label(&h,"登录并授权").is_none() && label(&h,"重新授权").is_none());
    tap(&mut h,Surface::Settings,"使用授权查询");
    assert_eq!(h.app.quota.config.accounts.len(),1);
    assert!(!crate::quota::workbuddy::uses_display(&h.app.quota.config.accounts[0]));
    assert_eq!(h.app.quota.config.accounts[0].id,row.id);
}

#[test]
fn workbuddy_existing_shortcut_opens_the_authorization_form_from_the_island() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    let account = wb_account("official:WorkBuddy:saved", None);
    h.app.quota.config.accounts = vec![account.clone()];
    h.app.quota.config.selected = account.id.clone();
    h.app.dabai.jimeng.selected = false;
    for _ in 0..3 { draw(&mut h, Surface::Card, vec![]); }
    assert!(label(&h, "可用积分").is_some() && label(&h, "—").is_some());
    tap(&mut h, Surface::Card, "连接账号");
    assert!(h.app.settings_open && h.app.quota.connect_open);
    assert_eq!(h.app.quota.connect_target.as_deref(), Some(account.id.as_str()));
    assert_eq!(h.app.quota.provider, Provider::WorkBuddy);
    for _ in 0..3 { draw(&mut h, Surface::Settings, vec![]); }
    assert!(label(&h, "登录并授权").is_some() && label(&h, "官方用量页").is_some());
    assert!(!h.app.pending.iter().any(|cmd| matches!(cmd, crate::app::Cmd::OpenUrl(_))));
}

#[test]
fn workbuddy_reauthorization_preserves_old_order_pin_and_pause_through_restart() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    let slot = "b".repeat(64);
    let mut account = wb_account("official:WorkBuddy:old", None);
    account.enabled = false;
    let before = wb_account("other-account", Some("a".repeat(64)));
    h.app.quota.config.accounts = vec![before.clone(), account.clone()];
    h.app.quota.config.jimeng_position = Some(1);
    h.app.quota.config.selected = account.id.clone();
    h.app.quota.config.save_checked().unwrap();
    h.app.quota.connect_open = true;
    h.app.quota.connect_target = Some(account.id.clone());
    h.app.finish_workbuddy_authorization(Err("已取消测试授权".into()));
    assert_eq!(h.app.quota.config.accounts, [before.clone(), account.clone()]);
    assert!(h.app.quota.connect_open && h.app.quota.rows.is_empty());
    h.app.finish_workbuddy_authorization(Ok(crate::quota::workbuddy::Connected {
        slot: slot.clone(), label: account.alias.clone(), snapshot: Ok(fixture_balance()),
    }));
    assert!(!h.app.quota.connect_open);
    assert!(h.app.quota.rows[&account.id].as_ref().unwrap().credits.is_some());
    assert!(h.app.pending.iter().any(|cmd| matches!(cmd, crate::app::Cmd::WorkBuddyBindingChanged(id) if id == &account.id)));
    let restored = crate::quota::Config::load();
    account.slot = Some(slot);
    assert_eq!(restored.accounts, [before, account.clone()]);
    assert_eq!((restored.jimeng_position, restored.selected.as_str()), (Some(1), account.id.as_str()));
}

#[test]
fn workbuddy_keeps_and_dates_the_last_balance_when_consent_expires() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    let account = wb_account("account-1", Some("c".repeat(64)));
    h.app.quota.config.accounts = vec![account.clone()];
    h.app.quota.config.selected = account.id.clone();
    h.app.quota_event(Event { id: account.id.clone(), result: Ok(fixture_balance()) });
    h.app.dabai.jimeng.selected = false;
    for _ in 0..3 { draw(&mut h, Surface::Card, vec![]); }
    for text in ["3,531.61", "套餐", "500", "赠送", "3,031.61", "刷新积分"] {
        assert!(label(&h, text).is_some(), "{text}");
    }
    tap(&mut h, Surface::Card, "刷新积分");
    assert!(h.app.pending.iter().any(|cmd| matches!(cmd, crate::app::Cmd::QuotaRefresh)));
    h.app.quota_event(Event { id: account.id.clone(), result: Err("网络暂时不可用".into()) });
    draw(&mut h, Surface::Card, vec![]);
    assert!(label(&h, "刷新积分").is_some() && label(&h, "重新授权").is_none());
    h.app.quota_event(Event { id: account.id.clone(), result: Err(crate::quota::workbuddy::LOGIN_REQUIRED.into()) });
    draw(&mut h, Surface::Card, vec![]);
    assert!(label(&h, "3,531.61").is_some());
    assert!(h.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("上次记录"))));
    tap(&mut h, Surface::Card, "重新授权");
    assert!(h.app.quota.connect_open && h.app.settings_open);
    assert_eq!(h.app.quota.connect_target.as_deref(), Some(account.id.as_str()));
}

#[test]
fn workbuddy_new_account_can_be_authorized_from_add_account() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.app.settings_open = true;
    h.app.quota.provider = Provider::WorkBuddy;
    for _ in 0..3 { draw(&mut h, Surface::Settings, vec![]); }
    tap(&mut h, Surface::Settings, "＋ 添加账号");
    for _ in 0..3 { draw(&mut h, Surface::Settings, vec![]); }
    assert!(h.app.quota.connect_open && h.app.quota.connect_target.is_none());
    assert!(label(&h, "登录并授权").is_some() && label(&h, "添加官方入口").is_none());
    let slot = "d".repeat(64);
    h.app.finish_workbuddy_authorization(Ok(crate::quota::workbuddy::Connected {
        slot: slot.clone(), label: "个人 WorkBuddy".into(), snapshot: Ok(fixture_balance()),
    }));
    let config = crate::quota::Config::load();
    let [account] = config.accounts.as_slice() else { panic!("one approved account expected"); };
    assert_eq!(account.slot.as_deref(), Some(slot.as_str()));
    assert_eq!(account.alias, "个人 WorkBuddy");
    assert_eq!(config.selected, account.id);
    assert!(account.enabled && account.pinned);
    assert_eq!(h.app.quota.balance_text(&account.id).as_deref(), Some("3.5k"));
}

#[test]
fn workbuddy_removing_one_alias_preserves_shared_authorization_until_the_last_reference() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    let slot = "e".repeat(64);
    let first = wb_account("old-name", Some(slot.clone()));
    let mut other = wb_account("older-name", Some(slot.clone()));
    other.enabled = false;
    h.app.quota.config.accounts = vec![first.clone(), other.clone()];
    h.app.quota.config.selected = first.id.clone();
    let root = crate::model::config_dir().join("credentials");
    std::fs::create_dir_all(&root).unwrap();
    let fake_file = root.join(format!("workbuddy-{slot}.bin"));
    std::fs::write(&fake_file, b"synthetic marker").unwrap();
    for (account, remains) in [(first, true), (other, false)] {
        h.app.quota.detail_account = Some(account.id.clone());
        for _ in 0..3 { draw(&mut h, Surface::Settings, vec![]); }
        tap(&mut h, Surface::Settings, "移除");
        assert!(!h.app.quota.config.accounts.iter().any(|a| a.id == account.id));
        assert_eq!(fake_file.exists(), remains);
        assert_eq!(crate::quota::Config::load().accounts.len(), usize::from(remains));
    }
}

#[test]
fn workbuddy_focus_loss_keeps_polling_and_explicit_cancel_discards_a_late_result() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.app.settings_open = true;
    h.app.quota.provider = Provider::WorkBuddy;
    h.app.quota.connect_open = true;
    let (connection, finish_later, cancellation) = crate::quota::workbuddy::Connect::pending_for_ui_test();
    h.app.quota.workbuddy_connecting = Some(connection);
    let _ = h.ctx.run(egui::RawInput {
        focused: false, events: vec![egui::Event::WindowFocused(false)], ..Default::default()
    }, |ctx| { h.app.foreground_changed(ctx); h.app.quota_tick(); });
    assert!(h.app.quota.connect_open && h.app.quota.workbuddy_connecting.is_some());
    assert!(matches!(cancellation.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
    for _ in 0..3 { draw(&mut h, Surface::Settings, vec![]); }
    tap(&mut h, Surface::Settings, "取消");
    assert!(matches!(cancellation.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected)));
    finish_later();
    h.app.quota_tick();
    assert!(h.app.quota.workbuddy_connecting.is_none());
    assert!(h.app.quota.config.accounts.is_empty() && h.app.quota.rows.is_empty());
    assert_eq!(h.app.quota.note, "已取消此次授权");
}

#[test]
fn workbuddy_verified_account_survives_first_credit_failure_and_offers_refresh() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    let slot = "f".repeat(64);
    h.app.quota.connect_open = true;
    h.app.finish_workbuddy_authorization(Ok(crate::quota::workbuddy::Connected {
        slot: slot.clone(), label: "个人账号".into(), snapshot: Err("积分服务暂时不可用".into()),
    }));
    let config = crate::quota::Config::load();
    let account = &config.accounts[0];
    assert_eq!(account.slot.as_deref(), Some(slot.as_str()));
    assert_eq!(h.app.quota.rows[&account.id].as_ref().unwrap_err(), "积分服务暂时不可用");
    assert!(h.app.quota.note.contains("已授权") && h.app.quota.note.contains("积分服务暂时不可用"));
    assert!(!h.app.quota.connect_open);
    h.app.dabai.jimeng.selected = false;
    for _ in 0..3 { draw(&mut h, Surface::Card, vec![]); }
    for text in ["—", "已授权", "积分服务暂时不可用", "刷新积分"] {
        assert!(label(&h, text).is_some(), "{text}");
    }
    assert!(label(&h, "重新授权").is_none() && label(&h, "0").is_none());
    tap(&mut h, Surface::Card, "刷新积分");
    assert!(h.app.pending.iter().any(|cmd| matches!(cmd, crate::app::Cmd::QuotaRefresh)));
    h.app.quota_event(Event { id: account.id.clone(), result: Ok(fixture_balance()) });
    draw(&mut h, Surface::Card, vec![]);
    assert!(label(&h, "3,531.61").is_some());
}

#[test]
fn workbuddy_reauthorization_with_a_credit_failure_keeps_the_last_timestamp_and_balance() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    let slot = "a".repeat(64);
    let account = wb_account("original-work-account", Some(slot.clone()));
    h.app.quota.config.accounts = vec![account.clone()];
    h.app.quota.config.selected = account.id.clone();
    let previous = Snapshot { at: 1_700_000_000, ..fixture_balance() };
    h.app.quota_event(Event { id: account.id.clone(), result: Ok(previous) });
    h.app.quota.connect_target = Some(account.id.clone());
    h.app.finish_workbuddy_authorization(Ok(crate::quota::workbuddy::Connected {
        slot, label: account.alias.clone(), snapshot: Err("积分服务暂时限流".into()),
    }));
    let last = h.app.quota.rows[&account.id].as_ref().unwrap();
    assert_eq!(last.at, 1_700_000_000);
    assert_eq!(last.credits.as_ref().unwrap().remaining, 3531.61);
    assert_eq!(h.app.quota.stale[&account.id], "积分服务暂时限流");
    h.app.dabai.jimeng.selected = false;
    for _ in 0..3 { draw(&mut h, Surface::Card, vec![]); }
    assert!(label(&h, "刷新积分").is_some() && label(&h, "重新授权").is_none());
    assert!(h.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("上次记录"))));
}
