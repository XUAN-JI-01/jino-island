// All transcripts and indexes in these tests are generated fixtures.
#[test]
fn capsule_desk_main_answers_exclude_hidden_indexes_rollouts_and_hook_replays() {
    use serde_json::json;
    let clock = chrono::Utc::now();
    let now = clock.timestamp_millis();
    let root = std::env::temp_dir().join(format!("dabai-main-scope-{}-{now}", std::process::id()));
    let day = root
        .join("sessions")
        .join(clock.format("%Y/%m/%d").to_string());
    fs::create_dir_all(&day).unwrap();
    let db = root.join("state_5.sqlite");
    fixture_sql(&db,"CREATE TABLE threads(id,cwd,rollout_path,updated_at,archived,source,thread_source,name,title,originator);
        CREATE TABLE thread_spawn_edges(parent_thread_id,child_thread_id);");
    let ids = [
        "12345678-0000-4444-aaaa-000000000001",
        "12345678-0000-4444-aaaa-000000000002",
        "12345678-0000-4444-aaaa-000000000003",
        "12345678-0000-4444-aaaa-000000000004",
        "12345678-0000-4444-aaaa-000000000005",
        "12345678-0000-4444-aaaa-000000000006",
    ];
    let row = |kind: &str, p: serde_json::Value| json!({"timestamp":clock.to_rfc3339(),"type":kind,"payload":p});
    let commentary = row(
        "event_msg",
        json!({"type":"agent_message","phase":"commentary","message":"fixture progress"}),
    );
    let legacy = row(
        "event_msg",
        json!({"type":"agent_message","message":"unconfirmed draft"}),
    );
    let final_reply = row(
        "event_msg",
        json!({"type":"agent_message","phase":"final_answer","message":"fixture main answer"}),
    );
    for (i, id) in ids.iter().enumerate() {
        let path = day.join(format!("rollout-example-{id}.jsonl"));
        let source = if i == 4 {
            json!({"subagent":{"thread_spawn":{"parent_thread_id":ids[0]}}})
        } else {
            json!("vscode")
        };
        let header = row(
            "session_meta",
            json!({"id":id,"source":source,"forked_from_id":ids[5],
            "cwd":"C:/fixture","originator":"codex_desktop"}),
        );
        let mut out = fs::File::create(&path).unwrap();
        for record in [
            &header,
            &row(
                "event_msg",
                json!({"type":"task_started","turn_id":"turn_A"}),
            ),
            &commentary,
            &legacy,
        ] {
            writeln!(out, "{record}").unwrap();
        }
        writeln!(
            out,
            "{}",
            row(
                "event_msg",
                json!({"type":"task_complete","last_agent_message":"fixture progress"})
            )
        )
        .unwrap();
        writeln!(out, "{final_reply}").unwrap();
        writeln!(
            out,
            "{}",
            row(
                "event_msg",
                json!({"type":"task_complete","last_agent_message":"fixture main answer"})
            )
        )
        .unwrap();
        if i == 5 {
            continue;
        }
        let file = path.to_str().unwrap().replace('\'', "''");
        let sql_source = if i == 1 {
            r#"{"subagent":{"other":"guardian"}}"#
        } else {
            "vscode"
        };
        let thread_source = if i == 2 { "guardian_review" } else { "user" };
        // The ordinary root has a review-like title, and all index fields are populated.
        fixture_sql(&db,&format!("INSERT INTO threads VALUES('{id}','C:/fixture','{file}',{},0,
            '{sql_source}','{thread_source}','Guardian review · my manual notes','','codex_desktop')",now/1000));
        if i == 3 {
            fixture_sql(
                &db,
                &format!("INSERT INTO thread_spawn_edges VALUES('{}','{id}')", ids[0]),
            );
        }
    }
    let mut scan = Scan::default();
    let restored = scan.read(Some(&root), None, now, false);
    let mut desk = crate::capsule_desk::Desk::default();
    for mut sample in restored {
        assert!(sample.event.session == ids[0] || sample.event.session == ids[5]);
        assert!(!sample.notify);
        desk.remember_reply(&mut sample.event, sample.at, sample.notify);
    }
    assert_eq!(desk.replies.len(), 2);
    assert!(desk.replies.iter().all(|r| r.text == "fixture main answer"));
    assert!(desk.reply_queue.is_empty());
    for (i, id) in ids.iter().enumerate() {
        let path = day.join(format!("rollout-example-{id}.jsonl"));
        let stop = json!({"hook_event_name":"Stop","thread_id":id,"transcript_path":path,"last_assistant_message":"fixture main answer"});
        let mut produced_at = None;
        assert_eq!(
            hook_visible(Agent::Codex, id, &stop, &root, &mut produced_at),
            matches!(i, 0 | 5)
        );
        if matches!(i, 0 | 5) {
            assert_eq!(produced_at, Some(now));
        }
    }
    let path = day.join(format!("rollout-example-{}.jsonl", ids[0]));
    let mut log = fs::OpenOptions::new().append(true).open(&path).unwrap();
    writeln!(log, "{commentary}").unwrap();
    assert!(!hook_visible(
        Agent::Codex,
        ids[0],
        &json!({"hook_event_name":"Stop","last_assistant_message":"fixture progress","transcript_path":path}),
        &root,
        &mut None
    ));
    assert!(!hook_visible(
        Agent::Codex,
        "fresh",
        &json!({"hook_event_name":"Stop","last_assistant_message":"unknown scope"}),
        &root,
        &mut None
    ));
    assert!(hook_visible(
        Agent::Codex,
        "fresh",
        &json!({"hook_event_name":"PermissionRequest"}),
        &root,
        &mut None
    ));
    drop(log);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn capsule_desk_workbuddy_and_claude_only_publish_completed_main_text() {
    use serde_json::json;
    let now = chrono::Utc::now().timestamp_millis();
    let root = std::env::temp_dir().join(format!(
        "dabai-provider-finals-{}-{now}",
        std::process::id()
    ));
    let project = root.join("projects").join("fixture");
    fs::create_dir_all(&project).unwrap();
    let path = project.join("provider-local-id.jsonl");
    let mut file = fs::File::create(&path).unwrap();
    let message = |body: &str, status: &str| {
        json!({"type":"message","timestamp":now,"role":"assistant","sessionId":"local-id",
        "status":status,"id":"message-version-4","content":[{"type":"output_text","text":body}]})
    };
    writeln!(
        file,
        "{}",
        json!({"type":"session_meta","conversationId":"main-window"})
    )
    .unwrap();
    let mut progress = message("progress", "completed");
    progress["phase"] = "commentary".into();
    let mut child = message("worker", "completed");
    child["parentSessionId"] = "main-window".into();
    for r in [
        progress,
        child,
        message("partial", "running"),
        message("tool preface", "completed"),
        json!({"timestamp":now,"type":"function_call","name":"test_tool"}),
        message("final words", "completed"),
    ] {
        writeln!(file, "{r}").unwrap();
    }
    drop(file);
    let mut buddy = reply_files::Transcripts::default();
    let mut output = vec![];
    buddy.read(
        &root,
        Agent::WorkBuddy,
        now,
        false,
        &Default::default(),
        &mut output,
    );
    assert!(output.is_empty());
    buddy.completed("main-window", now - 100, false, &mut output);
    assert!(output.is_empty());
    buddy.completed("main-window", now, true, &mut output);
    assert_eq!(output.len(), 1);
    let mut sample = output.pop().unwrap();
    assert!(sample.notify);
    assert_eq!(sample.event.session, "main-window");
    let mut desk = crate::capsule_desk::Desk::default();
    desk.remember_reply(&mut sample.event, now, true);
    let mut hook=crate::agent_bridge::parse(Agent::WorkBuddy,&json!({"hook_event_name":"Stop","session_id":"local-id",
        "conversation_id":"main-window","last_assistant_message":"final words","turn_id":"turn-reported-by-hook"})).unwrap();
    desk.remember_reply(&mut hook, now + 500, true);
    assert_eq!((desk.replies.len(), desk.reply_queue.len()), (1, 1));
    // The same genuine answer to a different turn is still a separate answer.
    hook.reply = crate::agent_reply::ReplyText::new("final words", Some("the-next-turn"));
    desk.remember_reply(&mut hook, now + 1000, true);
    assert_eq!(desk.replies.len(), 2);
    let claude = |body: &str, stop: serde_json::Value| {
        json!({"timestamp":now,"type":"assistant","sessionId":"user-main",
        "message":{"stop_reason":stop,"id":"msg","content":[{"type":"text","text":body}]}})
    };
    let mut ghost = claude("child", json!("end_turn"));
    ghost["isSidechain"] = true.into();
    let mut file = fs::File::create(&path).unwrap();
    for r in [
        claude("preface", json!(null)),
        claude("tool", json!("tool_use")),
        ghost,
        claude("real final", json!(null)),
        json!({"timestamp":now,"type":"system","subtype":"turn_duration","sessionId":"user-main"}),
    ] {
        writeln!(file, "{r}").unwrap();
    }
    drop(file);
    let mut claude = reply_files::Transcripts::default();
    claude.read(
        &root,
        Agent::Claude,
        now,
        true,
        &Default::default(),
        &mut output,
    );
    assert_eq!(output.len(), 1);
    assert_eq!(output[0].event.reply.as_ref().unwrap().text, "real final");
    assert!(output[0].notify);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn capsule_desk_hook_keeps_user_approval_but_ignores_tools_and_internal_threads() {
    use crate::agent_bridge::parse;
    use serde_json::json;
    let mut event = json!({"thread_id":"abc123","session_title":"Guardian review for my project","hook_event_name":"PermissionRequest",
        "tool_name":"Bash","tool_input":{"command":"echo fixture"},"thread_source":"user"});
    assert_eq!(parse(Agent::Codex, &event).unwrap().stage, Stage::Approval);
    for s in [
        json!({"internal":"guardian"}),
        json!({"subagent":"review"}),
        json!("subagent_thread_spawn"),
    ] {
        event["source"] = s;
        assert!(parse(Agent::Codex, &event).is_none());
    }
    event["source"] = "cli".into();
    event["hook_event_name"] = "PostToolUse".into();
    assert!(parse(Agent::Codex, &event).is_none());
    event["hook_event_name"] = "PreToolUse".into();
    event["tool_name"] = "request_user_input".into();
    let waiting = parse(Agent::Codex, &event).unwrap();
    assert_eq!(waiting.stage, Stage::Waiting);
    assert!(!waiting.activity.is_empty());
    let mut desk = crate::capsule_desk::Desk::default();
    let delivery = |event, reply| crate::agent_bridge::Delivery {
        event,
        reply,
        expires: std::time::Instant::now() + crate::agent_bridge::WAIT,
        alive: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
    };
    desk.receive(delivery(waiting, None), false);
    assert!(
        desk.activity_alert.is_none() && desk.reply_queue.is_empty() && desk.approvals.is_empty()
    );
    let now = chrono::Utc::now().timestamp_millis();
    desk.dismissed.read_all(now - 100, true);
    let late = json!({"hook_event_name":"Stop","thread_id":"abc123","timestamp":now-200,"last_assistant_message":"already cleared"});
    desk.receive(delivery(parse(Agent::Codex, &late).unwrap(), None), false);
    assert!(desk.replies.is_empty() && desk.reply_queue.is_empty());
    event["hook_event_name"] = "PermissionRequest".into();
    event["timestamp"] = (now - 200).into();
    let (tx, _rx) = std::sync::mpsc::sync_channel(1);
    desk.receive(
        delivery(parse(Agent::Codex, &event).unwrap(), Some(tx)),
        false,
    );
    assert_eq!(desk.activity_alert, Some(Stage::Approval));
    assert_eq!(desk.approvals.len(), 1);
}
