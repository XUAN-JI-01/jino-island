#[test]
fn capsule_desk_bulk_ai_read_clear_and_late_replay() {
    let mut desk = Desk::default();
    let session = "44112233-4455-4677-8899-aabbccddeeff";
    let mut delivery = event(Agent::Codex, session, Stage::Complete, "").0;
    delivery.event.reply = crate::agent_reply::ReplyText::new("这是第一轮的最终回答", Some("turn-1"));
    desk.receive(delivery, false);
    let at = desk.replies.front().unwrap().at;
    assert!(desk.dismissed.unread(Agent::Codex, session, at));
    desk.read_all_agents(false);
    assert!(desk.reply_queue.is_empty() && !desk.dismissed.unread(Agent::Codex, session, at));
    assert_eq!(desk.replies.len(), 1, "marking read preserves the answer");
    let (approval, receipt) = event(Agent::Claude, "pending-user-decision", Stage::Approval, "Edit");
    desk.receive(approval, false);
    desk.read_all_agents(true);
    assert_eq!(desk.approvals.len(), 1, "clearing notifications cannot decide a permission request");
    assert!(desk.replies.is_empty() && desk.sessions.iter().all(|s| s.event.agent == Agent::Claude));
    let restored: crate::island_reply::Dismissed = serde_json::from_slice(&serde_json::to_vec(&desk.dismissed).unwrap()).unwrap();
    assert!(restored.thread(Agent::Codex, session, at));
    desk.dismissed = restored;
    let next = at + 60_000;
    let mut e = event(Agent::Codex, session, Stage::Complete, "").0.event;
    e.reply = crate::agent_reply::ReplyText::new("这是第一轮的最终回答", Some("turn-1"));
    desk.remember_reply(&mut e, at, true);
    assert!(desk.replies.is_empty());
    e.reply = crate::agent_reply::ReplyText::new("新一轮最终回答", Some("turn-2"));
    desk.remember_reply(&mut e, next, true);
    assert_eq!(desk.reply_queue.len(), 1);
    assert!(desk.dismissed.unread(Agent::Codex, session, next));
    assert!(receipt.try_recv().is_err());
}

#[test]
fn capsule_desk_bulk_toolbar_in_both_views_and_source_alignment() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.preview_textures = Some(Default::default());
    h.app.settings.dabai.atmosphere.edge_particles = true;
    h.app.settings.notifications = true;
    h.app.settings.read_notifications = true;
    h.app.settings.dabai.agent = true;
    h.app.settings.notification_preview = true;
    h.app.settings.skin = crate::model::Skin::GlassDark;
    h.app.settings.island_shape = crate::model::IslandShape::Pill;
    h.app.settings.wechat_notifications = true;
    h.app.settings.dabai.inbox_qq = Some(true);
    for (client, name) in [(crate::messenger::Messenger::Wechat, "微信"), (crate::messenger::Messenger::Qq, "QQ")] {
        let target = Target::Windows { app_id: String::new(), client: Some(client), unread: None, chat: String::new() };
        h.app.desk.add(name, "测试联系人", "通知示例", target, false);
    }
    h.app.desk.pending = None;
    h.app.show_page(1);
    h.app.choose_tab(&crate::dabai::Tab::Messages);
    h.app.forced_open_until = h.t + 20.0;
    let mut raster = crate::preview_raster::Raster::new(WIN_W as usize, WIN_H as usize);
    let buttons = |h: &H, region: &str, group: &str| {
        ["check-check", "trash-2"].map(|key| h.ctx.read_response(egui::Id::new(region).with((group, key))).unwrap().rect)
    };
    capture_at(&mut h, &mut raster, "v301-message-actions.png", None);
    let [read, clear] = buttons(&h, "desk-inbox", "message-actions");
    let all = h.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == "全部" => Some(t.visual_bounding_rect()), _ => None
    }).unwrap();
    assert!((all.center().y-read.center().y).abs()*h.ctx.pixels_per_point()<=1., "source label {all:?}, bulk action {read:?}");
    assert_eq!(read.center().y, clear.center().y);
    assert!(all.right()<read.left() && read.right()<clear.left());
    assert!(!h.shapes.iter().any(|s|matches!(&s.shape, egui::Shape::Text(t) if matches!(t.galley.text(), "全部已读"|"全部清除"|"清空全部提醒"))));
    h.app.desk.source = Some("微信".into());
    let before=crate::visual::emission::count(&h.ctx);
    h.click(read.center());
    assert!(h.app.desk.inbox.iter().all(|m| !m.unread));
    assert_eq!(h.app.desk.inbox.len(), 2);
    assert_eq!(crate::visual::emission::count(&h.ctx),before);
    h.app.desk.source=None;
    for _ in 0..4 {h.frame(vec![]);}
    let initial_height=h.app.expanded_height();
    h.click(clear.center());
    assert!(h.app.desk.inbox.is_empty());
    assert_eq!(h.app.expanded_height(),initial_height);
    if std::env::var_os("JINO_MOTION_SHOTS").is_some(){
        for i in 0..38 {capture_frames(&mut h,&mut raster,&format!("dissolve-{i:02}.png"),None,1);}
    }else{capture_frames(&mut h,&mut raster,"clear-message.png",None,11);}
    assert!(crate::visual::emission::count(&h.ctx)>before,"message clear");
    for _ in 0..38 {h.frame(vec![]);}
    let idle=crate::visual::emission::count(&h.ctx);
    h.frame(vec![]);
    assert_eq!(crate::visual::emission::count(&h.ctx),idle);

    let mut d = event(Agent::Codex, "00112233-4455-4677-8899-aabbccddeeff", Stage::Complete, "").0;
    d.event.origin.set_title("整理本周日程",2);
    d.event.reply = crate::agent_reply::ReplyText::new("本周日程已整理，周五的评审已经加入日历。", Some("layout"));
    h.app.desk.receive(d, true);
    let mut running=event(Agent::Codex,"170a68",Stage::Running,"正在复制工具结果").0;
    running.event.origin.set_title("仅有运行状态",2);
    h.app.desk.receive(running,true);
    h.app.settings.dabai.quota=true;
    h.app.settings.dabai.jimeng_enabled=false;
    let credits=h.app.quota.config.connect_workbuddy("sample".into(),"WorkBuddy".into());
    let balance=crate::quota::workbuddy::parse(&serde_json::json!({"code":0,"data":{"Packages":[{"CycleRemainCapacity":331.5}]}})).unwrap();
    h.app.quota.rows.insert(credits,Ok(balance));
    h.app.choose_tab(&crate::dabai::Tab::Agent);
    h.app.desk.connections = Some(vec![]);
    capture_at(&mut h, &mut raster, "v301-ai-actions.png", None);
    let visible=|needle:&str| h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains(needle)));
    assert!(visible("整理本周日程") && visible("周五") && visible("WorkBuddy"));
    assert!(!visible("仅有运行状态") && !visible("170a68") && !visible("正在复制工具结果"));
    let [read, clear] = buttons(&h, "desk-agent", "agent-actions");
    assert_eq!(read.center().y, clear.center().y);
    let before=crate::visual::emission::count(&h.ctx);
    h.click(read.center());
    assert_eq!(h.app.desk.replies.len(), 1);
    assert_eq!(crate::visual::emission::count(&h.ctx),before);
    h.click(clear.center());
    assert!(h.app.desk.replies.is_empty() && h.app.desk.sessions.is_empty());
    capture_frames(&mut h,&mut raster,"clear-agent.png",None,6);
    assert!(crate::visual::emission::count(&h.ctx)>before,"agent clear");
    for _ in 0..38 {h.frame(vec![]);}
    let idle=crate::visual::emission::count(&h.ctx);
    h.frame(vec![]);
    assert_eq!(crate::visual::emission::count(&h.ctx),idle);
}
