#[test]
fn idle_without_push_returns_for_a_fallback_check() {
    use std::io::{BufRead,Write};
    for push in [true,false] {
    let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address=listener.local_addr().unwrap();
    let server=std::thread::spawn(move||{
        let (mut socket,_)=listener.accept().unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(14))).unwrap();
        let mut reader=std::io::BufReader::new(socket.try_clone().unwrap());
        write!(socket,"* OK ready\r\n").unwrap();
        let mut line=String::new();reader.read_line(&mut line).unwrap();
        write!(socket,"{} OK logged in\r\n",line.split_whitespace().next().unwrap()).unwrap();
        line.clear();reader.read_line(&mut line).unwrap();
        let tag=line.split_whitespace().next().unwrap().to_string();
        assert!(line.contains("IDLE"));write!(socket,"+ idling\r\n").unwrap();
        if push {write!(socket,"* 1 EXISTS\r\n").unwrap();}
        line.clear();
        if reader.read_line(&mut line).is_err(){return false;}
        assert_eq!(line,"DONE\r\n");
        write!(socket,"{tag} OK idle ended\r\n").unwrap();true
    });
    let mut client=imap::Client::new(std::net::TcpStream::connect(address).unwrap());
    client.read_greeting().unwrap();
    let mut session=client.login("test","test").unwrap();
    let start=std::time::Instant::now();
    let result=wait_for_change(&mut session);
    assert!(server.join().unwrap(),"服务端未推送时，必须在 14 秒内主动结束等待并补查");
    result.unwrap();
    if push {assert!(start.elapsed()<Duration::from_secs(2),"有推送时必须立即处理，不能等待检查间隔");}
    }
}
#[test]
#[ignore = "需要真实 QQ 邮箱及新测试邮件，验证后台监听"]
fn qq_live_notification_worker() {
    let accounts=load_accounts().into_iter().filter(|a|a.provider==Provider::Qq&&a.enabled).collect::<Vec<_>>();
    assert!(!accounts.is_empty());
    let service=Service::start();service.sync(&accounts,120);
    let start=std::time::Instant::now();
    while start.elapsed()<Duration::from_secs(160) {
        if let Some(event)=service.try_recv() {
            match event {
                Event::Status{status,..}=>println!("worker_status={status:?}"),
                Event::Mail{new,item}=>{
                    println!("worker_mail new={new} test_message={}",item.subject.starts_with("Jino的小岛"));
                    if new && item.subject=="Jino的小岛后台监听实测" {
                        service.sync(&[],120);return;
                    }
                },
                _=>{}
            }
        } else { std::thread::sleep(Duration::from_millis(100)); }
    }
    service.sync(&[],120);panic!("160 秒内未收到新邮件事件");
}

#[test]
#[ignore="需要本轮已发送的日历邀请和普通日期邮件"]
fn qq_live_calendar_mail_probe() {
    let account=load_accounts().into_iter().find(|a|a.provider==Provider::Qq&&a.enabled).unwrap();
    let password=secrets::load(&account.credential_key()).unwrap();
    let mut session=net::connect(&account,&password).unwrap();session.examine("INBOX").unwrap();
    let (tx,rx)=std::sync::mpsc::channel();recent(&mut session,&account,&tx).unwrap();
    let items=rx.try_iter().filter_map(|ev|if let Event::Mail{item,..}=ev{Some(item)}else{None}).collect::<Vec<_>>();
    let invite=items.iter().find(|m|m.subject=="【Jino的小岛测试】邮件日程邀请：收件箱合并验证").expect("测试邀请未到达");
    assert_eq!(invite.meeting.as_ref().unwrap().uid,"daozai-mail-test-20261103-1500");
    let plain=items.iter().find(|m|m.subject=="DAOZAI-DATE-TEST-20261103").expect("普通日期邮件未到达");
    assert!(plain.meeting.is_none());session.logout().unwrap();
    println!("invitation_recognized=true plain_date_rejected=true");
}

/// 显式运行的真实邮箱只读检查；不输出地址、凭据或邮件内容。
#[test]
fn exmail_capability_trailing_spaces_preserve_following_response() {
    let response=b"* CAPABILITY IMAP4 IMAP4rev1 XLIST MOVE IDLE XAPPLEPUSHSERVICE NAMESPACE CHILDREN ID UIDPLUS \r\na2 OK capabilities\r\n";
    let (rest,parsed)=imap_proto::parse_response(response).unwrap();
    assert!(matches!(parsed,imap_proto::Response::Capabilities(caps) if caps.iter().any(|c|matches!(c,imap_proto::Capability::Atom("IDLE")))));
    assert_eq!(rest,b"a2 OK capabilities\r\n");
    assert!(imap_proto::parse_response(b"* CAPABILITY IDLE \r\n").is_err(),"仍需校验 IMAP4rev1");
}

#[test]
#[ignore="本机腾讯企业邮箱只读连接诊断；不输出凭据或邮件内容"]
fn exmail_live_capability_probe() {
    let account=load_accounts().into_iter().find(|a|a.enabled && a.custom.as_ref().is_some_and(|c|c.host=="imap.exmail.qq.com")).expect("未配置腾讯企业邮箱");
    let password=secrets::load(&account.credential_key()).expect("无法读取本机凭据");
    let mut session=net::connect(&account,&password).expect("登录失败");
    session.examine("INBOX").expect("只读打开失败");
    let (tx,rx)=std::sync::mpsc::channel();
    recent(&mut session,&account,&tx).expect("最近邮件读取失败");
    drop(rx);
    match session.capabilities(){
        Ok(caps)=>println!("capabilities=ok idle={}",caps.has_str("IDLE")),
        Err(error)=>panic!("capabilities_error={error:?}"),
    }
    let _=session.logout();
}

#[test]
#[ignore = "需要本机已连接的 QQ 邮箱，显式执行只读实测"]
fn qq_live_read_only_probe() {
    let accounts=load_accounts();
    let account=accounts.iter().find(|a|a.provider==Provider::Qq&&a.enabled).expect("未找到已启用 QQ 邮箱");
    let password=secrets::load(&account.credential_key()).expect("读取邮箱凭据失败");
    let mut session=net::connect(account,&password).expect("真实登录失败");
    session.examine("INBOX").expect("只读打开收件箱失败");
    println!("idle_supported={}",session.capabilities().expect("读取能力失败").has_str("IDLE"));
    let before=session.uid_search("UNSEEN").expect("读取未读状态失败");
    let (tx,rx)=std::sync::mpsc::channel();
    let mut last=recent(&mut session,account,&tx).expect("最近邮件读取失败");
    let initial=rx.try_iter().collect::<Vec<_>>();
    assert!(initial.iter().all(|e|matches!(e,Event::Mail{new:false,..})));
    println!("login=ok readonly_inbox=ok recent_parsed={}",initial.len());
    for event in &initial {if let Event::Mail{item,..}=event{
        println!("subject_chars={} sender_chars={} body_bytes={} links={} max_link_chars={}",item.subject.chars().count(),item.from.chars().count(),item.summary.len(),item.links.len(),item.links.iter().map(|l|l.label.chars().count()).max().unwrap_or(0));
    }}
    let received=initial.iter().any(|e|matches!(e,Event::Mail{item,..} if item.subject=="Jino的小岛收信测试"&&item.code.as_deref()==Some("482731")&&!item.links.is_empty()));
    println!("test_message_with_code_and_link={received}");
    fetch_new(&mut session,account,&mut last,&tx).expect("增量收取失败");
    let added=rx.try_iter().count();
    let after=session.uid_search("UNSEEN").expect("检查未读状态失败");
    println!("incremental_fetch=ok new_messages={} unseen_unchanged={}",added,before==after);
    session.logout().expect("退出失败");
}
