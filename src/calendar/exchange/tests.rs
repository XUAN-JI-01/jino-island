use super::*;
use std::io::Read;
    #[test]
    #[ignore="只读检查已连接企业微信返回的文件夹类型及日程数量，不输出凭据或正文"]
    fn live_wecom_folder_diagnosis(){
        let cfg=super::super::load_configs().into_iter().find(|c|c.provider==Provider::WeCom).expect("需要已连接的企业微信");
        let password=super::super::secrets::load(&cfg).unwrap();let agent=super::super::agent().unwrap();
        let folders=command(&agent,&cfg,&password,"FolderSync",&node(FOLDER,0x16,"",vec![node(FOLDER,0x12,"0",vec![])]),None).unwrap();
        check_status(&folders,FOLDER,0x0c,"企业微信").unwrap();
        for (i,folder) in folders.child(FOLDER,0x0e).unwrap().children.iter().enumerate(){
            println!("folder={i} tag={} type={} selected={}",folder.tag,folder.text(FOLDER,0x0a),matches!(folder.text(FOLDER,0x0a),"8"|"13"));
            if !matches!(folder.text(FOLDER,0x0a),"8"|"13"){continue;}
            let id=folder.required(FOLDER,8).unwrap();let mut key="0".to_owned();
            for page in 0..100{
                let result=command(&agent,&cfg,&password,"Sync",&sync_request(id,&key),None).unwrap();
                let collection=result.child(AIR,0x1c).and_then(|n|n.child(AIR,0x0f)).unwrap();
                check_status(collection,AIR,0x0e,"企业微信").unwrap();
                let count=collection.child(AIR,0x16).map_or(0,|n|n.children.len());
                println!("folder={i} page={page} records={count} more={}",collection.child(AIR,0x14).is_some());
                let initial=key=="0";key=collection.required(AIR,0x0b).unwrap().to_owned();
                if !initial && collection.child(AIR,0x14).is_none(){break;}
            }
        }
    }
    fn sample() -> Node {
        node(AIR, 0x1d, "", vec![node(CAL, 0x28, "test-uid", vec![]), node(CAL, 0x26, "会议<&>\n第二行", vec![]),
            node(CAL, 0x27, "20261103T020000Z", vec![]), node(CAL, 0x12, "20261103T030000Z", vec![])])
    }
    fn parsed(item: &Node) -> Vec<crate::mail::Meeting> {
        let ics = event_ics(item, "fallback").unwrap();
        let xml = format!("<calendar-data>{}</calendar-data>", ics.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"));
        super::super::events_in_range(&xml, date("20261101T000000Z").unwrap(), date("20261201T000000Z").unwrap()).unwrap()
    }
    #[test]
    fn wbxml_roundtrip_rejects_truncation_and_keeps_namespaces() {
        let root = node(AIR, 5, "", vec![sample(), node(AIR, 0x14, "", vec![])]);
        let bytes = encode(&root);
        let decoded = decode(&bytes).unwrap();
        assert_eq!(decoded.children[0].text(CAL, 0x26), "会议<&>\n第二行");
        assert!(decoded.child(AIR, 0x14).is_some());
        for end in 0..bytes.len() { assert!(decode(&bytes[..end]).is_err()); }
        assert!(decode(&[3,1,106,0,0x45,0xc3,0xff,0xff,0xff,0xff,0xff]).is_err());
    }
    #[test]
    fn calendar_recurring_exceptions_and_all_day_keep_correct_dates() {
        let mut item = sample();
        item.children.push(node(CAL, 0x1b, "", vec![node(CAL, 0x1c, "0", vec![]), node(CAL, 0x1e, "3", vec![])]));
        item.children.push(node(CAL, 0x14, "", vec![
            node(CAL, 0x13, "", vec![node(CAL, 0x16, "20261104T020000Z", vec![]), node(CAL, 0x15, "1", vec![])]),
            node(CAL, 0x13, "", vec![node(CAL, 0x16, "20261105T020000Z", vec![]), node(CAL, 0x27, "20261105T050000Z", vec![]), node(CAL, 0x12, "20261105T060000Z", vec![])])
        ]));
        let events = parsed(&item);
        assert_eq!(events.len(), 2);
        assert_eq!(events[1].start, date("20261105T050000Z").unwrap().timestamp());
        assert_eq!(events[1].end, Some(date("20261105T060000Z").unwrap().timestamp()));
        use base64::Engine;
        let mut timezone = [0u8; 172]; timezone[..4].copy_from_slice(&(-480i32).to_le_bytes());
        let mut all_day = sample();
        all_day.children.retain(|n| !matches!(n.tag, 0x27 | 0x12));
        all_day.children.extend([node(CAL, 6, "1", vec![]), node(CAL, 5, &base64::engine::general_purpose::STANDARD.encode(timezone), vec![]),
            node(CAL, 0x27, "20261102T160000Z", vec![]), node(CAL, 0x12, "20261103T160000Z", vec![])]);
        let ics = event_ics(&all_day, "fallback").unwrap();
        assert!(ics.contains("DTSTART;VALUE=DATE:20261103\n"));
        assert!(ics.contains("DTEND;VALUE=DATE:20261104\n"));
        assert!(parsed(&all_day)[0].all_day);
    }
    #[test]
    fn exchange_fetch_reads_only_calendar_and_follows_every_page() {
        use std::{io::Write, net::TcpListener};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for index in 0..4 {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
                let mut bytes = Vec::new();
                let mut byte = [0];
                while !bytes.ends_with(b"\r\n\r\n") { stream.read_exact(&mut byte).unwrap(); bytes.push(byte[0]); }
                let header = String::from_utf8(bytes).unwrap();
                let len = header.lines().find_map(|line| line.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap();
                let mut body = vec![0; len]; stream.read_exact(&mut body).unwrap();
                let request = decode(&body).unwrap();
                assert!(header.starts_with("POST /Microsoft-Server-ActiveSync?"));
                let response = if index == 0 {
                    assert_eq!((request.page, request.tag), (FOLDER, 0x16));
                    node(FOLDER, 0x16, "", vec![node(FOLDER, 0x0c, "1", vec![]), node(FOLDER, 0x0e, "", vec![
                        node(FOLDER, 0x0f, "", vec![node(FOLDER, 8, "inbox", vec![]), node(FOLDER, 0x0a, "2", vec![])]),
                        node(FOLDER, 0x0f, "", vec![node(FOLDER, 8, "calendar", vec![]), node(FOLDER, 0x0a, "8", vec![])])])])
                } else {
                    let collection = request.child(AIR, 0x1c).unwrap().child(AIR, 0x0f).unwrap();
                    assert_eq!(collection.text(AIR, 0x12), "calendar");
                    assert_eq!(collection.text(AIR, 0x0b), (index-1).to_string());
                    assert!(collection.child(AIR, 0x16).is_none(), "只读请求不发送修改命令");
                    let mut children = vec![node(AIR, 0x0e, "1", vec![]), node(AIR, 0x0b, &index.to_string(), vec![])];
                    if index == 2 { children.extend([node(AIR, 0x14, "", vec![]), node(AIR, 0x16, "", vec![node(AIR, 7, "", vec![node(AIR, 0x0d, "event", vec![]), sample()])])]); }
                    node(AIR, 5, "", vec![node(AIR, 0x1c, "", vec![node(AIR, 0x0f, "", children)])])
                };
                let body = encode(&response);
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap(); stream.write_all(&body).unwrap();
            }
        });
        let cfg = Config { provider: Provider::WeCom, username: "demo".into(), href: Some("https://caldav.wecom.work/obsolete".into()), server: Some(base) };
        let result = super::super::fetch_month(&cfg, "test", chrono::NaiveDate::from_ymd_opt(2026,11,1).unwrap()).unwrap();
        assert_eq!(result.events.len(), 1);
        server.join().unwrap();
    }
    /// 本地模拟 Exchange：按顺序处理请求，返回 (状态码, 响应)；记录每个请求的命令、策略标识和正文。
    fn mock(replies: Vec<Box<dyn Fn(&Node) -> (u16, Option<Node>) + Send>>) -> (String, std::thread::JoinHandle<Vec<(String, Option<String>, Node)>>) {
        use std::{io::Write, net::TcpListener};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for reply in replies {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
                let (mut bytes, mut byte) = (Vec::new(), [0]);
                while !bytes.ends_with(b"\r\n\r\n") { stream.read_exact(&mut byte).unwrap(); bytes.push(byte[0]); }
                let header = String::from_utf8(bytes).unwrap();
                let len = header.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap();
                let mut body = vec![0; len]; stream.read_exact(&mut body).unwrap();
                let request = decode(&body).unwrap();
                let cmd = header.split("Cmd=").nth(1).unwrap().split('&').next().unwrap().to_string();
                let key = header.lines().find_map(|l| l.to_lowercase().starts_with("x-ms-policykey:").then(|| l.split_once(':').unwrap().1.trim().to_string()));
                let (status, response) = reply(&request);
                let body = response.map(|n| encode(&n)).unwrap_or_default();
                write!(stream, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap(); stream.write_all(&body).unwrap();
                seen.push((cmd, key, request));
            }
            seen
        });
        (base, worker)
    }
    fn policy_reply(status: &str, key: &str, wipe: bool) -> Node {
        let mut children = vec![node(PROVISION, 0x0b, "1", vec![]), node(PROVISION, 6, "", vec![node(PROVISION, 7, "", vec![
            node(PROVISION, 8, "MS-EAS-Provisioning-WBXML", vec![]), node(PROVISION, 0x0b, status, vec![]), node(PROVISION, 9, key, vec![])])])];
        if wipe { children.push(node(PROVISION, 0x0c, "", vec![])); }
        node(PROVISION, 5, "", children)
    }
    fn folders() -> Node {
        node(FOLDER, 0x16, "", vec![node(FOLDER, 0x0c, "1", vec![]), node(FOLDER, 0x0e, "", vec![
            node(FOLDER, 0x0f, "", vec![node(FOLDER, 8, "calendar", vec![]), node(FOLDER, 0x0a, "8", vec![])])])])
    }
    fn sync_page(next: &str, item: bool) -> Node {
        let mut children = vec![node(AIR, 0x0e, "1", vec![]), node(AIR, 0x0b, next, vec![])];
        if item { children.push(node(AIR, 0x16, "", vec![node(AIR, 7, "", vec![node(AIR, 0x0d, "event", vec![]), sample()])])); }
        node(AIR, 5, "", vec![node(AIR, 0x1c, "", vec![node(AIR, 0x0f, "", children)])])
    }
    fn custom(base: &str) -> Config { Config { provider: Provider::Exchange, username: "me@example.com".into(), href: None, server: Some(base.into()) } }

    #[test]
    fn weekly_meetings_without_timezone_keep_their_utc_times() {
        let mut changes = Vec::new();
        // UTC 周六晚在东八区是周日，UTC 周日凌晨在西五区是周六。
        for (id, start, end, day) in [
            ("east", "20261031T173000Z", "20261031T183000Z", "1"),
            ("west", "20261101T040000Z", "20261101T050000Z", "64"),
        ] {
            let item = node(AIR, 0x1d, "", vec![node(CAL, 0x27, start, vec![]), node(CAL, 0x12, end, vec![]),
                node(CAL, 0x1b, "", vec![node(CAL, 0x1c, "1", vec![]), node(CAL, 0x20, day, vec![]), node(CAL, 0x1e, "2", vec![])])]);
            changes.push(node(AIR, 7, "", vec![node(AIR, 0x0d, id, vec![]), item]));
        }
        let mut response = sync_page("2", false);
        response.children[0].children[0].children.push(node(AIR, 0x16, "", changes));
        for provider in [Provider::WeCom, Provider::Exchange] {
            let response = response.clone();
            let (base, worker) = mock(vec![
                Box::new(|_| (200, Some(folders()))),
                Box::new(|_| (200, Some(sync_page("1", false)))),
                Box::new(move |_| (200, Some(response.clone()))),
            ]);
            let cfg = Config { provider, ..custom(&base) };
            let fetched = super::super::fetch_range(&cfg, "test", date("20261107T150000Z").unwrap(), date("20261108T150000Z").unwrap()).unwrap();
            worker.join().unwrap();
            assert_eq!(fetched.events.iter().map(|event| event.start).collect::<Vec<_>>(),
                ["20261107T173000Z", "20261108T040000Z"].map(|at| date(at).unwrap().timestamp()), "{provider:?}");
            assert!(fetched.events.iter().all(|event| event.end == Some(event.start + 3600)));
            assert_eq!((fetched.report.received, fetched.report.outside, fetched.report.invalid), (2, 0, 0));
        }
    }

    #[test]
    fn exchange_connection_test_accepts_unparseable_items() {
        for provider in [Provider::WeCom, Provider::Exchange] {
            let (base, worker) = mock(vec![
                Box::new(|_| (200, Some(folders()))),
                Box::new(|_| (200, Some(sync_page("1", false)))),
                Box::new(|_| {
                    let bad_item = node(AIR, 0x1d, "", vec![node(CAL, 0x27, "invalid", vec![])]);
                    let add = node(AIR, 7, "", vec![node(AIR, 0x0d, "bad", vec![]), bad_item]);
                    let collection = node(AIR, 0x0f, "", vec![node(AIR, 0x0e, "1", vec![]),
                        node(AIR, 0x0b, "2", vec![]), node(AIR, 0x16, "", vec![add])]);
                    (200, Some(node(AIR, 5, "", vec![node(AIR, 0x1c, "", vec![collection])])))
                }),
            ]);
            let cfg = Config { provider, ..custom(&base) };
            let service = super::super::Service::start();
            service.test(cfg, "pw".into());
            let result = service.ev.recv_timeout(std::time::Duration::from_secs(3)).unwrap();
            worker.join().unwrap();
            let super::super::Event::Test { ok, message, count, config } = result else { panic!("应返回连接测试结果"); };
            assert!(ok, "{provider:?} {message}");
            assert_eq!(count, 0);
            assert!(message.contains("1 条日程无法解析"));
            assert_eq!(config.and_then(|cfg| cfg.href), Some(format!("{base}/Microsoft-Server-ActiveSync")));
        }
    }

    #[test]
    fn custom_exchange_completes_policy_handshake_and_reports_partial_compliance() {
        let (base, worker) = mock(vec![
            Box::new(|_| (449, None)),
            Box::new(|r| { assert_eq!((r.page, r.tag), (PROVISION, 5)); (200, Some(policy_reply("1", "temp-1", false))) }),
            Box::new(|r| {
                let policy = r.child(PROVISION, 6).unwrap().child(PROVISION, 7).unwrap();
                assert_eq!(policy.text(PROVISION, 9), "temp-1");
                assert_eq!(policy.text(PROVISION, 0x0b), "2", "只读客户端不执行设备管控，必须如实回报部分执行");
                (200, Some(policy_reply("1", "final-9", false)))
            }),
            Box::new(|_| (200, Some(folders()))),
            Box::new(|_| (200, Some(sync_page("1", false)))),
            Box::new(|_| (200, Some(sync_page("2", true)))),
        ]);
        let result = super::super::fetch_month(&custom(&base), "pw", chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()).unwrap();
        assert_eq!(result.events.len(), 1);
        let seen = worker.join().unwrap();
        assert_eq!(seen.iter().map(|(c, _, _)| c.as_str()).collect::<Vec<_>>(), ["FolderSync", "Provision", "Provision", "FolderSync", "Sync", "Sync"]);
        assert_eq!(seen[2].1.as_deref(), Some("temp-1"));
        assert!(seen[3..].iter().all(|(_, key, _)| key.as_deref() == Some("final-9")), "握手后的请求都要带最终策略标识");
    }

    #[test]
    fn exchange_refuses_remote_wipe_and_handshakes_on_unprovisioned_status() {
        let (base, worker) = mock(vec![Box::new(|_| (449, None)), Box::new(|_| (200, Some(policy_reply("1", "temp", true))))]);
        let error = super::super::fetch_month(&custom(&base), "pw", chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()).err().unwrap();
        assert!(error.message.contains("不执行"), "{}", error.message);
        assert_eq!(worker.join().unwrap().len(), 2, "收到远程擦除后不再继续请求");
        // 服务器用状态 142 表示设备未登记策略：同样先握手再同步。
        let (base, worker) = mock(vec![
            Box::new(|_| (200, Some(node(FOLDER, 0x16, "", vec![node(FOLDER, 0x0c, "142", vec![])])))),
            Box::new(|_| (200, Some(policy_reply("1", "temp", false)))),
            Box::new(|_| (200, Some(policy_reply("1", "final", false)))),
            Box::new(|_| (200, Some(folders()))),
            Box::new(|_| (200, Some(sync_page("1", false)))),
            Box::new(|_| (200, Some(sync_page("2", false)))),
        ]);
        assert!(super::super::fetch_month(&custom(&base), "pw", chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()).is_ok());
        assert_eq!(worker.join().unwrap()[3].1.as_deref(), Some("final"));
        // 管理员不允许不受管控的设备：如实提示，不伪装成已执行策略。
        let (base, worker) = mock(vec![Box::new(|_| (449, None)), Box::new(|_| (200, Some(policy_reply("1", "temp", false)))), Box::new(|_| (200, Some(policy_reply("2", "", false))))]);
        let error = super::super::fetch_month(&custom(&base), "pw", chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()).err().unwrap();
        assert!(error.message.contains("管理员"), "{}", error.message);
        worker.join().unwrap();
    }

    #[test]
    fn shared_and_nested_calendars_sync_while_mail_folders_are_never_touched() {
        let folder = |id: &str, parent: &str, kind: &str, name: &str| node(FOLDER, 0x0f, "", vec![node(FOLDER, 8, id, vec![]), node(FOLDER, 9, parent, vec![]), node(FOLDER, 7, name, vec![]), node(FOLDER, 0x0a, kind, vec![])]);
        let hierarchy = node(FOLDER, 0x16, "", vec![node(FOLDER, 0x0c, "1", vec![]), node(FOLDER, 0x0e, "", vec![
            folder("inbox", "0", "2", "收件箱"), folder("personal", "0", "8", "个人日历"), folder("shared", "personal", "18", "同事共享的日历"),
            folder("deny", "0", "13", "无权限日历"), folder("loose", "0", "18", "其他"), folder("mine", "0", "13", "我新建的日历")])]);
        fn id(r: &Node) -> String { r.child(AIR, 0x1c).unwrap().child(AIR, 0x0f).unwrap().text(AIR, 0x12).to_string() }
        fn key(r: &Node) -> String { r.child(AIR, 0x1c).unwrap().child(AIR, 0x0f).unwrap().text(AIR, 0x0b).to_string() }
        fn page(r: &Node, extra: Vec<Node>) -> Node {
            let next = if key(r) == "0" { "1" } else { "2" };
            let mut children = vec![node(AIR, 0x0e, "1", vec![]), node(AIR, 0x0b, next, vec![])];
            if key(r) != "0" && !extra.is_empty() { children.push(node(AIR, 0x16, "", extra)); }
            node(AIR, 5, "", vec![node(AIR, 0x1c, "", vec![node(AIR, 0x0f, "", children)])])
        }
        fn event(server: &str, uid: &str, unsupported: bool) -> Node {
            let mut item = sample();
            item.children.retain(|n| n.tag != 0x28);item.children.push(node(CAL, 0x28, uid, vec![]));
            // 非公历（农历）重复规则目前不支持，用来验证单条解析失败只跳过这一条。
            if unsupported { item.children.push(node(CAL, 0x1b, "", vec![node(CAL, 0x1c, "1", vec![]), node(CAL, 0x37, "15", vec![])])); }
            node(AIR, 7, "", vec![node(AIR, 0x0d, server, vec![]), item])
        }
        let mut replies: Vec<Box<dyn Fn(&Node) -> (u16, Option<Node>) + Send>> = vec![Box::new(move |_| (200, Some(hierarchy.clone())))];
        // 每个被选中的日历两页（初始 + 读取）；无权限日历直接返回失败状态。
        for _ in 0..2 { replies.push(Box::new(move |r| { assert_eq!(id(r), "personal"); (200, Some(page(r, vec![event("a", "uid-personal", false), event("b", "uid-lunar", true)]))) })); }
        for _ in 0..2 { replies.push(Box::new(move |r| { assert_eq!(id(r), "shared"); (200, Some(page(r, vec![event("c", "uid-shared", false)]))) })); }
        replies.push(Box::new(move |r| { assert_eq!(id(r), "deny"); (200, Some(node(AIR, 5, "", vec![node(AIR, 0x1c, "", vec![node(AIR, 0x0f, "", vec![node(AIR, 0x0e, "8", vec![]), node(AIR, 0x0b, "0", vec![])])])]))) }));
        for _ in 0..2 { replies.push(Box::new(move |r| { assert_eq!(id(r), "mine"); (200, Some(page(r, vec![event("d", "uid-mine", false)]))) })); }
        let (base, worker) = mock(replies);
        let cfg = Config { provider: Provider::WeCom, username: "demo".into(), href: None, server: Some(base) };
        let result = super::super::fetch_month(&cfg, "pw", chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()).unwrap();
        let synced: Vec<String> = worker.join().unwrap().iter().filter(|(c, _, _)| c == "Sync").map(|(_, _, r)| id(r)).collect();
        assert!(!synced.iter().any(|f| f == "inbox" || f == "loose"), "邮件和不在日历下的文件夹不能同步：{synced:?}");
        assert_eq!(result.events.len(), 3, "个人、共享、新建日历各一条；不支持的重复日程跳过，无权限日历不影响其他");
    }

    #[test]
    fn exchange_endpoint_accepts_host_or_full_activesync_address() {
        for (input, expected) in [("mail.example.com", "https://mail.example.com/Microsoft-Server-ActiveSync"),
            ("https://mail.example.com/", "https://mail.example.com/Microsoft-Server-ActiveSync"),
            ("https://mail.example.com/Microsoft-Server-ActiveSync", "https://mail.example.com/Microsoft-Server-ActiveSync"),
            ("https://mail.example.com/microsoft-server-activesync/?x=1", "https://mail.example.com/microsoft-server-activesync/")] {
            let cfg = custom(&super::super::normalize_server(input).unwrap());
            assert_eq!(endpoint(&cfg).unwrap().as_str(), expected, "{input}");
        }
    }

    #[test]
    fn exchange_status_errors_and_unsafe_endpoints_are_rejected() {
        assert!(check_status(&node(FOLDER, 0x16, "", vec![node(FOLDER, 0x0c, "9", vec![])]), FOLDER, 0x0c, "Exchange").is_err());
        assert!(check_status(&Node::default(), AIR, 0x0e, "Exchange").is_err());
        let cfg = Config { provider: Provider::WeCom, username: "demo".into(), href: None, server: Some("http://wecom.work".into()) };
        assert!(endpoint(&cfg).is_err());
    }
    #[test]
    fn calendar_weekly_rule_uses_local_weekday_across_utc_midnight() {
        use base64::Engine;
        let mut timezone = [0u8; 172]; timezone[..4].copy_from_slice(&(-480i32).to_le_bytes());
        let mut item = sample();
        item.children.retain(|n| !matches!(n.tag, 0x27 | 0x12));
        item.children.extend([node(CAL, 5, &base64::engine::general_purpose::STANDARD.encode(timezone), vec![]),
            node(CAL, 0x27, "20261102T170000Z", vec![]), node(CAL, 0x12, "20261102T180000Z", vec![]),
            node(CAL, 0x1b, "", vec![node(CAL, 0x1c, "1", vec![]), node(CAL, 0x20, "4", vec![]), node(CAL, 0x1e, "2", vec![])])]);
        let events = parsed(&item);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].start, date("20261102T170000Z").unwrap().timestamp());
        assert_eq!(events[1].start, date("20261109T170000Z").unwrap().timestamp());
    }
    #[test]
    #[ignore = "显式验证企业微信账号；仅输出数量，成功后可按环境变量保存连接"]
    fn live_wecom_connection() {
        let mut cfg = Config { provider: Provider::WeCom, username: std::env::var("DAOZAI_WECOM_USER").unwrap(), href: None, server: None };
        let password = std::env::var("DAOZAI_WECOM_PASSWORD").unwrap();
        let month = super::super::fetch_month(&cfg, &password, chrono::Local::now().date_naive()).unwrap();
        let upcoming = super::super::fetch(&cfg, &password).unwrap();
        eprintln!("wecom month_events={} upcoming_events={}", month.events.len(), upcoming.events.len());
        if std::env::var("DAOZAI_WECOM_SAVE").as_deref() == Ok("1") {
            cfg.href = Some(month.href);
            super::super::save_connection(&cfg, &password, None).unwrap();
        }
    }
