    fn serve_calendar_discovery(listener:&std::net::TcpListener){
        use std::io::Write;
        let (mut socket,_)=listener.accept().unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        assert!(read_discovery_request(&mut socket).starts_with("PROPFIND "));
        let xml="<d:multistatus><d:response><d:href>/calendar/</d:href><d:propstat><d:prop><d:resourcetype><c:calendar/></d:resourcetype></d:prop></d:propstat></d:response></d:multistatus>";
        write!(socket,"HTTP/1.1 207 Multi-Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{xml}",xml.len()).unwrap();
    }

    #[test]
    fn saved_empty_calendar_does_not_hide_other_calendars(){
        use std::{io::Write,net::TcpListener};
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();listener.set_nonblocking(true).unwrap();
        let base=format!("http://{}/",listener.local_addr().unwrap());
        let (stop,done)=std::sync::mpsc::channel();
        let worker=std::thread::spawn(move||{
            while done.try_recv().is_err(){
                let Ok((mut socket,_))=listener.accept() else{std::thread::sleep(Duration::from_millis(5));continue;};
                socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let request=read_discovery_request(&mut socket);
                let body=if request.starts_with("PROPFIND ") {
                    "<d:multistatus><d:response><d:href>/empty/</d:href><d:propstat><d:prop><d:resourcetype><c:calendar/></d:resourcetype></d:prop></d:propstat></d:response><d:response><d:href>/work/</d:href><d:propstat><d:prop><d:resourcetype><c:calendar/></d:resourcetype></d:prop></d:propstat></d:response></d:multistatus>"
                }else if request.starts_with("REPORT /work/ ") {
                    "<d:multistatus xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\"><d:response><d:href>/work/a.ics</d:href><c:calendar-data>BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:work-event\nDTSTART:20261104T020000Z\nSUMMARY:工作日程\nEND:VEVENT\nEND:VCALENDAR</c:calendar-data></d:response></d:multistatus>"
                }else{r#"<d:multistatus xmlns:d="DAV:"/>"#};
                write!(socket,"HTTP/1.1 207 Multi-Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
        });
        let cfg=Config{provider:Provider::DingTalk,username:"test".into(),href:Some(format!("{base}empty/")),server:Some(base)};
        let result=fetch_month(&cfg,"test",NaiveDate::from_ymd_opt(2026,11,1).unwrap());
        stop.send(()).unwrap();worker.join().unwrap();
        assert_eq!(result.unwrap().events.len(),1,"已保存的空日历不能遮蔽其他日历");
    }

    #[test]
    fn malformed_events_are_not_reported_as_an_empty_calendar(){
        let lo="2026-11-01T00:00:00Z".parse().unwrap();let hi="2026-12-01T00:00:00Z".parse().unwrap();
        let xml="<calendar-data>BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:test\nDTSTART;TZID=Unsupported/Zone:20261104T100000\nEND:VEVENT\nEND:VCALENDAR</calendar-data>";
        assert!(events_in_range(xml,lo,hi).is_err());
        let cancelled=xml.replace("UID:test","UID:test\nSTATUS:CANCELLED");
        assert!(events_in_range(&cancelled,lo,hi).unwrap().is_empty());
    }

    #[test]
    fn wecom_uses_exchange_endpoint() {
        assert_eq!(Provider::WeCom.server(), "https://wecom.work");
    }
    #[test]
    fn calendar_resource_refs_accept_object_slashes_and_skip_collection_metadata() {
        let xml=r#"<d:multistatus><d:response><d:href>/calendar/</d:href><d:resourcetype><d:collection/><c:calendar/></d:resourcetype></d:response><d:response><d:href>/calendar/event/?id=1&amp;version=2</d:href></d:response></d:multistatus>"#;
        assert_eq!(report_resource_refs(xml,"https://caldav.wecom.work/calendar/").unwrap(),"<d:href>/calendar/event/?id=1&amp;version=2</d:href>");
        assert!(report_resource_refs("<response><href>https://other.example/item.ics</href></response>","https://caldav.wecom.work/calendar/").is_err());
    }
    fn read_discovery_request(stream:&mut std::net::TcpStream)->String {
        use std::io::Read;
        // Windows 上从非阻塞监听接受的连接会继承非阻塞模式，请求未到时读取会直接报 WouldBlock。
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut bytes=Vec::new();
        loop {
            let mut buffer=[0;4096];let n=stream.read(&mut buffer).unwrap();
            if n==0 {break;} bytes.extend_from_slice(&buffer[..n]);
            let text=String::from_utf8_lossy(&bytes);
            if let Some(end)=text.find("\r\n\r\n") {
                let length=text[..end].lines().find_map(|line|line.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v|v.trim().parse::<usize>().ok())).unwrap_or(0);
                if bytes.len()>=end+4+length {break;}
            }
        }
        String::from_utf8(bytes).unwrap()
    }
    #[test]
    fn discovery_root_errors_follow_well_known_principal_and_home() {
        use std::io::Write;
        use std::net::TcpListener;
        for (provider, code) in [(Provider::DingTalk,405),(Provider::WeCom,403),(Provider::ICloud,400),(Provider::DingTalk,400),(Provider::Custom,400)] {
            let listener=TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let base=format!("http://{}/",listener.local_addr().unwrap());
            let (stop_tx,stop_rx)=std::sync::mpsc::channel();
            let worker=std::thread::spawn(move || {
                let mut paths=Vec::new();
                while stop_rx.try_recv().is_err() {
                    let Ok((mut stream,_))=listener.accept() else {std::thread::sleep(Duration::from_millis(5));continue;};
                    let request=read_discovery_request(&mut stream);
                    let path=request.split_whitespace().nth(1).unwrap().to_owned();paths.push(path.clone());
                    let (status,extra,body)=match path.as_str() {
                        "/"=>(code,"",""),
                        "/.well-known/caldav"=>(302,"Location: /dav/principals/\r\n",""),
                        "/dav/principals/"=>(207,"",r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/dav/principals/</d:href><d:propstat><d:prop><d:current-user-principal><d:href>account/</d:href></d:current-user-principal></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#),
                        "/dav/principals/account/"=>(207,"",r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/dav/principals/account/</d:href><d:propstat><d:prop><c:calendar-home-set><d:href>../../calendars/account/</d:href></c:calendar-home-set></d:prop></d:propstat></d:response></d:multistatus>"#),
                        "/dav/calendars/account/"=>(207,"",r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/dav/calendars/account/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response><d:response><d:href>primary/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/><c:calendar/></d:resourcetype></d:prop></d:propstat></d:response></d:multistatus>"#),
                        _=>(404,"","")
                    };
                    write!(stream,"HTTP/1.1 {status} Test\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                }
                paths
            });
            let cfg=Config{provider,username:"synthetic".into(),href:None,server:Some(base.clone())};
            let result=discover(&agent().unwrap(),&cfg,"synthetic-password");
            stop_tx.send(()).unwrap();let paths=worker.join().unwrap();
            assert_eq!(result.unwrap(),format!("{base}dav/calendars/account/primary/"));
            assert_eq!(paths,vec!["/","/.well-known/caldav","/dav/principals/","/dav/principals/account/","/dav/calendars/account/"]);
        }
    }

    #[test]
    fn discovery_errors_at_resolved_service_preserve_status_and_stop() {
        use std::{io::Write,net::TcpListener};
        for code in [400,403,404,405] {
            for well_known in [false,true] {
                for redirect in [false,true] {
                    let listener=TcpListener::bind("127.0.0.1:0").unwrap();
                    listener.set_nonblocking(true).unwrap();
                    let base=format!("http://{}/",listener.local_addr().unwrap());
                    let (stop,done)=std::sync::mpsc::channel();
                    let worker=std::thread::spawn(move || {
                        let mut paths=Vec::new();
                        while done.try_recv().is_err() {
                            let Ok((mut stream,_))=listener.accept() else {std::thread::sleep(Duration::from_millis(5));continue;};
                            let request=read_discovery_request(&mut stream);
                            let path=request.split_whitespace().nth(1).unwrap().to_owned();
                            paths.push(path.clone());
                            let principal=r#"<d:multistatus><d:response><d:href>/</d:href><d:propstat><d:prop><d:current-user-principal><d:href>/account/</d:href></d:current-user-principal></d:prop></d:propstat></d:response></d:multistatus>"#;
                            let (status,extra,body)=match path.as_str() {
                                "/" if well_known=>(405,"",""),
                                "/"|"/.well-known/caldav" if redirect=>(302,"Location: /account/\r\n",""),
                                "/"|"/.well-known/caldav"=>(207,"",principal),
                                "/account/"=>(code,"",""),
                                _=>(404,"",""),
                            };
                            write!(stream,"HTTP/1.1 {status} Test\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                        }
                        paths
                    });
                    let cfg=Config{provider:Provider::ICloud,username:"synthetic".into(),href:None,server:Some(base)};
                    let result=fetch_month(&cfg,"synthetic-password",NaiveDate::from_ymd_opt(2026,11,1).unwrap());
                    stop.send(()).unwrap();
                    let paths=worker.join().unwrap();
                    let error=result.err().unwrap();
                    assert_eq!(error.status,Some(code),"well_known={well_known} redirect={redirect} paths={paths:?}");
                    let expected=if well_known {vec!["/","/.well-known/caldav","/account/"]} else {vec!["/","/account/"]};
                    assert_eq!(paths,expected,"实际日历服务失败后应保留错误");
                    assert!(error.message.contains("查找日历"),"{}",error.message);
                }
            }
        }
    }

    #[test]
    fn explicit_calendar_path_errors_do_not_probe_other_entries() {
        use std::{io::Write,net::TcpListener};
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let base=format!("http://{}/dav/",listener.local_addr().unwrap());
        let worker=std::thread::spawn(move || {
            let (mut stream,_)=listener.accept().unwrap();
            assert!(read_discovery_request(&mut stream).starts_with("PROPFIND /dav/ "));
            write!(stream,"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            drop(stream);listener
        });
        let cfg=Config{provider:Provider::Custom,username:"synthetic".into(),href:None,server:Some(base)};
        assert_eq!(discover(&agent().unwrap(),&cfg,"synthetic-password").unwrap_err().status,Some(400));
        let listener=worker.join().unwrap();listener.set_nonblocking(true).unwrap();
        assert!(listener.accept().is_err());
    }

    #[test]
    fn report_errors_identify_the_failed_stage() {
        use std::{io::Write,net::TcpListener};
        for code in [400,401,403,404,405,429,500] {
            let listener=TcpListener::bind("127.0.0.1:0").unwrap();
            let base=format!("http://{}/",listener.local_addr().unwrap());
            let worker=std::thread::spawn(move || {
                serve_calendar_discovery(&listener);
                let (mut stream,_)=listener.accept().unwrap();
                assert!(read_discovery_request(&mut stream).starts_with("REPORT /calendar/ "));
                write!(stream,"HTTP/1.1 {code} Test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            });
            let cfg=Config{provider:Provider::Custom,username:"synthetic".into(),href:None,server:Some(base)};
            let error=fetch_month(&cfg,"synthetic-password",NaiveDate::from_ymd_opt(2026,11,1).unwrap()).err().unwrap();
            worker.join().unwrap();
            assert_eq!(error.status,Some(code));
            assert!(error.message.contains(if code==401 {"验证账号失败"} else {"读取日程失败"}),"{}",error.message);
            assert!(error.message.contains(&code.to_string()),"{}",error.message);
        }
    }

    #[test]
    fn discovery_only_selects_calendar_collections_including_self() {
        let xml=r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/dav/account/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype><c:calendar-home-set><d:href>/dav/home/</d:href></c:calendar-home-set></d:prop></d:propstat></d:response></d:multistatus>"#;
        assert_eq!(pick_calendar(xml,"https://example.com/"),None,"日历主目录属性不能被当成日历集合类型");
        let calendar=xml.replace("<d:collection/>","<d:collection/><c:calendar/>");
        assert_eq!(pick_calendar(&calendar,"https://example.com/dav/account/"),Some("https://example.com/dav/account/".into()));
    }

    #[test]
    fn discovery_authentication_failure_does_not_probe_other_paths() {
        use std::io::Write;use std::net::TcpListener;
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let base=format!("http://{}/",listener.local_addr().unwrap());
        let worker=std::thread::spawn(move || {
            let (mut stream,_)=listener.accept().unwrap();let _=read_discovery_request(&mut stream);
            write!(stream,"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            drop(stream);listener
        });
        let cfg=Config{provider:Provider::DingTalk,username:"synthetic".into(),href:None,server:Some(base)};
        let client=ureq::AgentBuilder::new().timeout(Duration::from_millis(200)).build();
        assert_eq!(discover(&client,&cfg,"wrong").unwrap_err().status,Some(401));
        let listener=worker.join().unwrap();listener.set_nonblocking(true).unwrap();
        assert!(listener.accept().is_err());
    }

    #[test]
    fn discovery_principal_cannot_send_credentials_to_another_origin() {
        use std::io::Write;use std::net::TcpListener;
        let foreign=TcpListener::bind("127.0.0.1:0").unwrap();
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let base=format!("http://{}/",listener.local_addr().unwrap());
        let foreign_url=format!("http://{}/account/",foreign.local_addr().unwrap());
        let worker=std::thread::spawn(move || {
            let (mut stream,_)=listener.accept().unwrap();let _=read_discovery_request(&mut stream);
            let body=format!("<d:current-user-principal xmlns:d=\"DAV:\"><d:href>{foreign_url}</d:href></d:current-user-principal>");
            write!(stream,"HTTP/1.1 207 Multi-Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        });
        let cfg=Config{provider:Provider::WeCom,username:"synthetic".into(),href:None,server:Some(base)};
        assert!(discover(&agent().unwrap(),&cfg,"synthetic-password").unwrap_err().message.contains("不可信"));
        worker.join().unwrap();foreign.set_nonblocking(true).unwrap();assert!(foreign.accept().is_err());
    }

    #[test]
    fn quality_dav_never_sends_credentials_to_an_unrelated_origin() {
        use std::net::TcpListener;
        let server=TcpListener::bind("127.0.0.1:0").unwrap();
        let url=format!("http://{}/calendar/",server.local_addr().unwrap());
        let cfg=Config{provider:Provider::Feishu,username:"synthetic".into(),href:Some(url.clone()),server:None};
        let client=ureq::AgentBuilder::new().timeout(Duration::from_millis(100)).build();
        assert!(DavClient::new(&client,&cfg,"synthetic-secret").unwrap().read("REPORT",&url,"1","").is_err());
        server.set_nonblocking(true).unwrap();
        assert!(server.accept().is_err(),"不可信地址不能收到携带凭据的请求");
    }

    #[test]
    fn quality_dav_redirects_keep_the_method_and_reject_foreign_hosts() {
        use std::io::{Read,Write};use std::net::TcpListener;
        let foreign=TcpListener::bind("127.0.0.1:0").unwrap();
        let server=TcpListener::bind("127.0.0.1:0").unwrap();
        let base=format!("http://{}/",server.local_addr().unwrap());
        let foreign_url=format!("http://{}/",foreign.local_addr().unwrap());
        let worker=std::thread::spawn(move||{
            for (i,(status,location)) in [("307 Temporary Redirect","/next"),("207 Multi-Status",""),("302 Found",foreign_url.as_str())].into_iter().enumerate(){
                let (mut stream,_)=server.accept().unwrap();stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut request=String::new();
                while !request.contains("\r\n\r\n"){let mut buf=[0;1024];let n=stream.read(&mut buf).unwrap();assert!(n>0);request.push_str(&String::from_utf8_lossy(&buf[..n]));}
                assert!(request.starts_with(if i==1{"REPORT /next "}else{"REPORT / "}));
                assert!(request.to_ascii_lowercase().contains("authorization: basic "));
                let body = if i == 1 { r#"<multistatus xmlns="DAV:"/>"# } else { "" };
                write!(stream,"HTTP/1.1 {status}\r\nLocation: {location}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
        });
        let cfg=Config{provider:Provider::Feishu,username:"synthetic".into(),href:None,server:Some(base.clone())};
        let agent = agent().unwrap();
        let mut client = DavClient::new(&agent,&cfg,"secret").unwrap();
        assert!(client.read("REPORT",&base,"1","").is_ok());
        assert!(client.read("REPORT",&base,"1","").is_err());
        worker.join().unwrap();foreign.set_nonblocking(true).unwrap();assert!(foreign.accept().is_err());
    }

    #[test]
    fn quality_cdata_and_calendar_urls_preserve_literal_content() {
        assert_eq!(calendar_data("<c:calendar-data><![CDATA[SUMMARY:A &amp; B]]></c:calendar-data>"),vec!["SUMMARY:A &amp; B"]);
        assert_eq!(calendar_home("<c:calendar-home-set><d:href>/calendar/?a=1&amp;b=2</d:href></c:calendar-home-set>","https://a.com/"),Some("https://a.com/calendar/?a=1&b=2".into()));
        assert_eq!(join_url("https://a.com/dav/user/","../team/"),"https://a.com/dav/team/");
    }

    #[test]
    fn calendar_limit_counts_only_unique_events_in_range(){
        let old="BEGIN:VEVENT\nUID:old\nDTSTART:20200101T120000Z\nSUMMARY:历史\nEND:VEVENT\n";
        let current="BEGIN:VEVENT\nUID:today\nDTSTART:20261112T120000Z\nSUMMARY:今天\nEND:VEVENT\n";
        let daily="BEGIN:VEVENT\nUID:daily\nDTSTART:20261113T120000Z\nRRULE:FREQ=DAILY;COUNT=2\nSUMMARY:重复\nEND:VEVENT\n";
        let ics=format!("BEGIN:VCALENDAR\n{}{}{daily}END:VCALENDAR",old.repeat(5000),current.repeat(2));
        let result=inspect_ics(&ics,"2026-11-01T00:00:00Z".parse().unwrap(),"2026-12-01T00:00:00Z".parse().unwrap()).unwrap();
        assert_eq!(result.events.len(),3);
        assert_eq!(result.report.outside,5000);
        assert!(!result.report.limited);
    }

    #[test]
    fn quality_different_meetings_without_uid_are_not_merged() {
        let a=crate::mail::Meeting{ all_day:false,title:"设计评审".into(),start:100,end:None,at:String::new(),uid:String::new()};
        let b=crate::mail::Meeting{ all_day:false,title:"客户会议".into(),..a.clone()};
        assert_ne!(dedupe_key(&a),dedupe_key(&b));
    }
    #[test]
    fn recurring_events_respect_edits_cancellations_and_exdates(){
        let data="BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:daily\nSUMMARY:原标题\nDTSTART;TZID=Asia/Shanghai:20261103T112000\nDTEND;TZID=Asia/Shanghai:20261103T115000\nRRULE:FREQ=DAILY;COUNT=4\nEXDATE;TZID=Asia/Shanghai:20261106T112000\nEND:VEVENT\nBEGIN:VEVENT\nUID:daily\nSUMMARY:修改标题\nRECURRENCE-ID;TZID=Asia/Shanghai:20261103T112000\nDTSTART;TZID=Asia/Shanghai:20261103T112000\nDTEND;TZID=Asia/Shanghai:20261103T115000\nEND:VEVENT\nBEGIN:VEVENT\nUID:daily\nRECURRENCE-ID;TZID=Asia/Shanghai:20261104T112000\nDTSTART;TZID=Asia/Shanghai:20261104T112000\nSTATUS:CANCELLED\nEND:VEVENT\nEND:VCALENDAR";
        let xml=format!("<c:calendar-data>{}</c:calendar-data>",data.replace('\n',"&#xD;&#xA;"));
        let lo="2026-11-01T00:00:00Z".parse().unwrap();let hi="2026-12-01T00:00:00Z".parse().unwrap();
        let events=events_in_range(&xml,lo,hi).unwrap();
        assert_eq!(events.len(),2);assert_eq!(events[0].title,"修改标题");assert_eq!(events[1].title,"原标题");
        assert_eq!(events[1].start-events[0].start,2*86400);assert_eq!(events[0].end.unwrap()-events[0].start,1800);
        let cancelled=format!("<c:calendar-data>BEGIN:VCALENDAR\nMETHOD:CANCEL\n{data}</c:calendar-data>");
        assert!(events_in_range(&cancelled,lo,hi).unwrap().is_empty());
    }

    #[test]
    fn recurring_all_day_and_overnight_overlap_query_start() {
        let lo=NaiveDate::from_ymd_opt(2026,11,4).unwrap().and_hms_opt(0,0,0).unwrap().and_local_timezone(chrono::Local).earliest().unwrap().with_timezone(&chrono::Utc);
        let xml="<c:calendar-data>BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:all-day\nDTSTART;VALUE=DATE:20261103\nDTEND;VALUE=DATE:20261104\nRRULE:FREQ=DAILY;COUNT=3\nEND:VEVENT\nBEGIN:VEVENT\nUID:overnight\nDTSTART:20261103T233000\nDTEND:20261104T003000\nRRULE:FREQ=DAILY;COUNT=2\nEND:VEVENT\nEND:VCALENDAR</c:calendar-data>";
        let events=events_in_range(xml,lo,lo+chrono::Duration::days(1)).unwrap();
        assert_eq!(events.iter().filter(|m|m.all_day).count(),1);
        assert_eq!(events.iter().filter(|m|m.uid=="overnight").count(),2);
    }

    #[test]
    fn recurring_weekly_time_preserves_dst(){
        let xml="<c:calendar-data>BEGIN:VEVENT\nUID:weekly\nDTSTART;TZID=America/New_York:20261025T090000\nRRULE:FREQ=WEEKLY;COUNT=2\nEND:VEVENT</c:calendar-data>";
        let events=events_in_range(xml,"2026-10-01T00:00:00Z".parse().unwrap(),"2026-12-01T00:00:00Z".parse().unwrap()).unwrap();
        assert_eq!(events.len(),2);assert_eq!(events[1].start-events[0].start,7*86400+3600);
    }

    #[test]
    fn feishu_hex_entities_preserve_event_lines(){
        let xml="<C:calendar-data>BEGIN:VCALENDAR&#xD;&#xA;BEGIN:VEVENT&#xD;&#xA;UID:test&#xD;&#xA;SUMMARY:测试&#xD;&#xA;DTSTART:20261103T032000Z&#xD;&#xA;END:VEVENT&#xD;&#xA;END:VCALENDAR</C:calendar-data>";
        assert_eq!(events_from_report(xml).len(),1);
        assert_eq!(unescape_xml("&amp;#xA;"),"&#xA;");
    }

    #[test]
    #[ignore="显式执行已连接日历的只读实测"]
    fn live_calendar_read_only_probe(){
        let configs=load_configs();assert!(!configs.is_empty(),"尚未保存日历连接");
        for cfg in configs {
        let password=secrets::load(&cfg).expect("日历凭据不可用");
        let day=fetch(&cfg,&password).expect("提醒窗口同步失败");
        let month=fetch_month(&cfg,&password,chrono::Local::now().date_naive()).expect("月份同步失败");
        let today=chrono::Local::now().date_naive();
        println!("provider={} day_events={} month_events={} today_events={}",cfg.provider.key(),day.events.len(),month.events.len(),month.events.iter().filter(|m|chrono::DateTime::from_timestamp(m.start,0).unwrap().with_timezone(&chrono::Local).date_naive()==today).count());
        }
    }

    #[test]
    #[ignore="显式验证已连接账号重新发现日历，不输出账号或日程内容"]
    fn live_calendar_discovery_read_only_probe(){
        let mut cfg=load_config().expect("尚未保存日历连接");
        let password=secrets::load(&cfg).expect("日历凭据不可用");
        cfg.href=None;
        let fetched=fetch(&cfg,&password).expect("重新发现及查询日历失败");
        assert!(!fetched.href.is_empty());
    }

    #[test]
    #[ignore="需要本轮创建的飞书个人测试日程"]
    fn live_calendar_test_samples() {
        let cfg=load_config().unwrap();let password=secrets::load(&cfg).unwrap();
        let month=fetch_month(&cfg,&password,NaiveDate::from_ymd_opt(2026,11,3).unwrap()).unwrap();
        let samples=month.events.iter().filter(|m|m.title.starts_with("【Jino的小岛测试】")).collect::<Vec<_>>();
        let repeated=samples.iter().filter(|m|m.title.contains("重复与取消验证")).collect::<Vec<_>>();
        assert_eq!(repeated.len(),2);
        assert_eq!(repeated.iter().map(|m|chrono::DateTime::from_timestamp(m.start,0).unwrap().with_timezone(&chrono::Local).day()).collect::<Vec<_>>(),vec![3,5]);
        assert!(samples.iter().any(|m|m.all_day));
        let overnight=samples.iter().find(|m|m.title.contains("跨午夜")).unwrap();
        assert!(overnight.end.unwrap()>overnight.start);
        println!("personal_test_events={} repeated_dates=3,5 all_day=true overnight=true",samples.len());
    }

    use super::*;
    use std::io::Read;

    #[test]
    fn query_missing_data_retries_multiget_and_rejects_nested_errors() {
        use std::{io::Write,net::TcpListener};
        for succeeds in [true,false] {
            let listener=TcpListener::bind("127.0.0.1:0").unwrap();
            let base=format!("http://{}/",listener.local_addr().unwrap());
            let server=std::thread::spawn(move||{
            serve_calendar_discovery(&listener);
                for index in 0..2 {
                    let (mut socket,_)=listener.accept().unwrap();
                    socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                    let mut buf=Vec::new();let mut chunk=[0u8;4096];
                    loop {
                        let n=socket.read(&mut chunk).unwrap();assert!(n>0);buf.extend_from_slice(&chunk[..n]);
                        if let Some(pos)=buf.windows(4).position(|s|s==b"\r\n\r\n") {
                            let head=String::from_utf8_lossy(&buf[..pos]);
                            let len=head.lines().find_map(|l|l.to_ascii_lowercase().strip_prefix("content-length:").map(|v|v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                            if buf.len()>=pos+4+len {break;}
                        }
                    }
                    let request=String::from_utf8(buf).unwrap();
                    assert!(request.contains(if index==0 {"calendar-query"} else {"calendar-multiget"}));
                    assert!(request.contains("<d:getetag/>"),"钉钉要求查询与批量读取同时请求 ETag，否则返回 400");
                    if index==1 {assert!(request.contains("<d:href>/calendar/item.ics</d:href>"));}
                    let data=if index==1 && succeeds {"BEGIN:VCALENDAR&#xD;&#xA;BEGIN:VEVENT&#xD;&#xA;UID:test&#xD;&#xA;SUMMARY:测试&#xD;&#xA;DTSTART:20261103T032000Z&#xD;&#xA;RRULE:FREQ=DAILY;COUNT=2&#xD;&#xA;END:VEVENT&#xD;&#xA;END:VCALENDAR"} else {""};
                    let status=if data.is_empty(){404}else{200};
                    let xml=format!(r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/calendar/item.ics</d:href><d:propstat><d:prop><c:calendar-data>{data}</c:calendar-data></d:prop><d:status>HTTP/1.1 {status} Result</d:status></d:propstat></d:response></d:multistatus>"#);
                    write!(socket,"HTTP/1.1 207 Multi-Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",xml.len(),xml).unwrap();
                }
            });
            let cfg=Config{provider:Provider::Feishu,username:"demo".into(),href:Some(format!("{base}calendar/")),server:Some(base)};
            let result=fetch_month(&cfg,"test",NaiveDate::from_ymd_opt(2026,11,3).unwrap());
            if succeeds {assert_eq!(result.unwrap().events.len(),2);} else {assert!(result.is_err());}
            server.join().unwrap();
        }
    }

    #[test]
    fn caldav_collection_listing_reads_slash_objects_and_recurring_events() {
        use std::{io::Write,net::TcpListener};
        for (succeeds, login_at) in [(true, None), (false, None), (false, Some(1)), (false, Some(2))] {
            let listener=TcpListener::bind("127.0.0.1:0").unwrap();
            let base=format!("http://{}/",listener.local_addr().unwrap());
            let server=std::thread::spawn(move||{
            serve_calendar_discovery(&listener);
                for index in 0..=login_at.unwrap_or(2) {
                    let (mut socket,_)=listener.accept().unwrap();
                    socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                    let mut buf=Vec::new();let mut chunk=[0u8;4096];
                    loop {
                        let n=socket.read(&mut chunk).unwrap();assert!(n>0);buf.extend_from_slice(&chunk[..n]);
                        if let Some(pos)=buf.windows(4).position(|s|s==b"\r\n\r\n") {
                            let head=String::from_utf8_lossy(&buf[..pos]);
                            let len=head.lines().find_map(|l|l.to_ascii_lowercase().strip_prefix("content-length:").map(|v|v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                            if buf.len()>=pos+4+len {break;}
                        }
                    }
                    let request=String::from_utf8(buf).unwrap();
                    assert!(request.contains(if index==0 {"calendar-query"} else if index==1 {"PROPFIND"} else {"calendar-multiget"}));
                    if index != 1 { assert!(request.contains("<c:expand")); }
                    if index==2 {assert!(request.contains("<d:href>/calendar/item/</d:href>"));}
                    if login_at == Some(index) {
                        let html = "<html><body><form>登录</form></body></html>";
                        write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",html.len()).unwrap();
                        break;
                    }
                    let data=if index==2 && succeeds {"BEGIN:VCALENDAR&#xD;&#xA;BEGIN:VEVENT&#xD;&#xA;UID:test&#xD;&#xA;SUMMARY:测试&#xD;&#xA;DTSTART:20261103T032000Z&#xD;&#xA;RRULE:FREQ=DAILY;COUNT=2&#xD;&#xA;END:VEVENT&#xD;&#xA;END:VCALENDAR"} else {""};
                    let status=if data.is_empty(){404}else{200};
                    let collection="<d:response><d:href>/calendar/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/><c:calendar/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>";
                    let body = match index {
                        0 => collection.to_owned(),
                        1 => format!("{collection}<d:response><d:href>/calendar/item/</d:href></d:response>"),
                        _ => format!("<d:response><d:href>/calendar/item/</d:href><d:propstat><d:prop><c:calendar-data>{data}</c:calendar-data></d:prop><d:status>HTTP/1.1 {status} Result</d:status></d:propstat></d:response>"),
                    };
                    let xml = format!(r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">{body}</d:multistatus>"#);
                    write!(socket,"HTTP/1.1 207 Multi-Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",xml.len(),xml).unwrap();
                }
            });
            let cfg=Config{provider:Provider::DingTalk,username:"demo".into(),href:Some(format!("{base}calendar/")),server:Some(base)};
            let result=fetch_month(&cfg,"test",NaiveDate::from_ymd_opt(2026,11,3).unwrap());
            if succeeds {assert_eq!(result.unwrap().events.len(),2);}
            else if login_at.is_some() {assert!(result.err().unwrap().message.contains("服务器未返回有效的 CalDAV"));}
            else {assert!(result.is_err());}
            server.join().unwrap();
        }
    }

    #[test]
    fn month_grid_covers_leap_days_and_year_changes() {
        let feb=month_grid(NaiveDate::from_ymd_opt(2024,2,17).unwrap());
        assert_eq!(feb[0].weekday(),chrono::Weekday::Mon);
        assert!(feb.contains(&NaiveDate::from_ymd_opt(2024,2,29).unwrap()));
        assert_eq!(feb.iter().filter(|d|d.month()==2).count(),29);
        let dec=month_grid(NaiveDate::from_ymd_opt(2026,12,1).unwrap());
        assert_eq!(dec[41].year(),2027);
    }

    #[test]
    fn month_query_fetches_past_dates_and_excludes_the_next_month() {
        use std::{io::Write,net::TcpListener};
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();let port=listener.local_addr().unwrap().port();
        let utc=|month,day|NaiveDate::from_ymd_opt(2024,month,day).unwrap().and_hms_opt(0,0,0).unwrap().and_local_timezone(chrono::Local).earliest().unwrap().with_timezone(&chrono::Utc);
        let start=utc(2,1);let end=utc(3,1);
        let ics=[("month-first",start),("leap-day",utc(2,29)),("next-month",end)].into_iter().map(|(uid,at)|format!("BEGIN:VEVENT\r\nUID:{uid}\r\nSUMMARY:月度安排\r\nDTSTART:{}\r\nEND:VEVENT\r\n",at.format("%Y%m%dT%H%M%SZ"))).collect::<String>();
        let server=std::thread::spawn(move||{
            serve_calendar_discovery(&listener);
            let (mut socket,_)=listener.accept().unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut buf=Vec::new();let mut chunk=[0u8;4096];
            loop {
                let n=socket.read(&mut chunk).unwrap();if n==0{break;}buf.extend_from_slice(&chunk[..n]);
                if let Some(pos)=buf.windows(4).position(|s|s==b"\r\n\r\n"){
                    let header=String::from_utf8_lossy(&buf[..pos]);
                    let len=header.lines().find_map(|line|line.to_ascii_lowercase().strip_prefix("content-length:").map(|v|v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                    if buf.len()>=pos+4+len{break;}
                }
            }
            let xml=format!(r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:propstat><d:prop><c:calendar-data>BEGIN:VCALENDAR
{ics}END:VCALENDAR</c:calendar-data></d:prop></d:propstat></d:response></d:multistatus>"#);
            write!(socket,"HTTP/1.1 207 Multi-Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",xml.len(),xml).unwrap();
            String::from_utf8(buf).unwrap()
        });
        let cfg=Config{provider:Provider::Feishu,username:"demo".into(),href:Some(format!("http://127.0.0.1:{port}/calendar/")),server:Some(format!("http://127.0.0.1:{port}/"))};
        let events=fetch_month(&cfg,"demo-password",NaiveDate::from_ymd_opt(2024,2,12).unwrap()).unwrap().events;
        assert_eq!(events.iter().map(|m|m.uid.as_str()).collect::<Vec<_>>(),["month-first","leap-day"]);
        let request=server.join().unwrap();
        assert!(request.contains(&format!("<c:time-range start=\"{}\" end=\"{}\"/>",start.format("%Y%m%dT%H%M%SZ"),end.format("%Y%m%dT%H%M%SZ"))));
    }

    #[test]
    fn automatic_sync_can_stop_resume_and_leave_manual_sync_available() {
        let (cmd,rx)=channel();let (tx,events)=channel();
        let worker=std::thread::spawn(move||run_with(rx,tx,Duration::from_millis(40),|cfg,_,ev|{
            ev.send(Event::Synced{config:cfg.clone(),events:vec![],at:String::new()}).unwrap();
        }));
        let config=Config{provider:Provider::Feishu,username:"demo".into(),href:None,server:None};
        cmd.send(Cmd::Configure(vec![config.clone()],false)).unwrap();
        events.recv_timeout(Duration::from_secs(1)).expect("新连接应同步一次");
        assert!(matches!(events.recv_timeout(Duration::from_millis(120)),Err(RecvTimeoutError::Timeout)));
        cmd.send(Cmd::SyncNow).unwrap();
        events.recv_timeout(Duration::from_secs(1)).expect("关闭自动同步后仍能手动同步");
        assert!(matches!(events.recv_timeout(Duration::from_millis(120)),Err(RecvTimeoutError::Timeout)));
        cmd.send(Cmd::Configure(vec![config.clone()],true)).unwrap();
        events.recv_timeout(Duration::from_secs(1)).expect("开启后应立即更新");
        events.recv_timeout(Duration::from_secs(1)).expect("开启后应继续定期更新");
        cmd.send(Cmd::Configure(vec![config],false)).unwrap();
        // 等工作线程处理关闭指令，并排空恰好已经完成的一次同步。
        let _=events.recv_timeout(Duration::from_millis(120));
        assert!(matches!(events.recv_timeout(Duration::from_millis(120)),Err(RecvTimeoutError::Timeout)));
        cmd.send(Cmd::SyncNow).unwrap();
        events.recv_timeout(Duration::from_secs(1)).expect("切换开关后手动同步仍可用");
        drop(cmd);worker.join().unwrap();
    }

    #[test]
    fn multiple_calendars_sync_even_when_one_fails() {
        let (cmd,rx)=channel();let (tx,events)=channel();
        let worker=std::thread::spawn(move||run_with(rx,tx,Duration::from_secs(60),|cfg,_,ev|{
            let event=if cfg.provider==Provider::Feishu {Event::Failed{config:cfg.clone(),message:"暂时不可用".into()}}
                else {Event::Synced{config:cfg.clone(),events:vec![],at:String::new()}};
            ev.send(event).unwrap();
        }));
        let feishu=Config{provider:Provider::Feishu,username:"demo".into(),href:None,server:None};
        let ding=Config{provider:Provider::DingTalk,..feishu.clone()};
        cmd.send(Cmd::Configure(vec![feishu,ding.clone()],false)).unwrap();
        assert!(matches!(events.recv_timeout(Duration::from_secs(1)).unwrap(),Event::Failed{..}));
        assert!(matches!(events.recv_timeout(Duration::from_secs(1)).unwrap(),Event::Synced{config,..} if config==ding));
        drop(cmd);worker.join().unwrap();
    }

    #[test]
    fn join_url_handles_absolute_path_and_relative() {
        assert_eq!(join_url("https://a.com/calendars/", "/calendars/u1/"), "https://a.com/calendars/u1/");
        assert_eq!(join_url("https://a.com/calendars/", "u2/"), "https://a.com/calendars/u2/");
        assert_eq!(join_url("https://a.com/dav", "u3/"), "https://a.com/dav/u3/");
        assert_eq!(join_url("https://a.com/", "https://b.com/x/"), "https://b.com/x/");
        assert_eq!(path_of("https://a.com/calendars/u1/"), "/calendars/u1/");
        assert_eq!(path_of("https://a.com"), "/");
    }

    #[test]
    fn propfind_207_picks_calendar_href() {
        let xml = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
 <d:response><d:href>/calendars/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
 <d:response><d:href>/calendars/8f3c2d7a-1111-2222-3333-444455556666/</d:href>
  <d:propstat><d:prop><d:resourcetype><d:collection/><c:calendar/></d:resourcetype></d:prop></d:propstat></d:response>
</d:multistatus>"#;
        let cal = pick_calendar(xml, "https://caldav.feishu.cn/calendars/").unwrap();
        assert_eq!(cal, "https://caldav.feishu.cn/calendars/8f3c2d7a-1111-2222-3333-444455556666/");
        assert_eq!(responses(xml).len(), 2);
    }

    #[test]
    fn calendar_home_set_is_followed() {
        let xml = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/</d:href><d:propstat><d:prop><c:calendar-home-set><d:href>/dav/u1/</d:href></c:calendar-home-set></d:prop></d:propstat></d:response></d:multistatus>"#;
        assert_eq!(calendar_home(xml, "https://calendar.dingtalk.com/").as_deref(), Some("https://calendar.dingtalk.com/dav/u1/"));
    }

    #[test]
    fn basic_auth_is_rfc7617() {
        assert_eq!(basic_auth("Aladdin", "open sesame"), "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==");
        assert_eq!(basic_auth("用户", "密码"), "Basic 55So5oi3OuWvhueggQ==");
    }

    #[test]
    fn paste_splits_three_provider_formats() {
        let feishu = "服务器地址：https://caldav.feishu.cn/calendars/\n用户名：u_abc@feishu\n密码：p@ss:word1";
        assert_eq!(parse_paste(feishu), Some(("u_abc@feishu".into(), "p@ss:word1".into())));
        let ding = "账号 ding_001 密码 8f3k2j";
        assert_eq!(parse_paste(ding), Some(("ding_001".into(), "8f3k2j".into())));
        let wecom = "用户名=wecom_user 密码=Wx!2026";
        assert_eq!(parse_paste(wecom), Some(("wecom_user".into(), "Wx!2026".into())));
        assert_eq!(parse_paste("就是一个用户名"), None, "拆不出密码就不猜");
    }

    #[test]
    fn error_messages_are_human() {
        assert_eq!(Failure::status(Provider::Feishu, 401).message, "验证账号失败（401），请核对用户名和飞书提供的专用密码");
        assert_eq!(Failure::status(Provider::WeCom, 401).message, "验证账号失败（401），请核对用户名和企业微信提供的专用密码");
        assert_eq!(Failure::status(Provider::Exchange, 401).message, "验证账号失败（401），请核对用户名和密码");
        assert_eq!(Failure::status(Provider::Custom, 401).message, "验证账号失败（401），请核对用户名和密码");
        for provider in Provider::ALL {assert_eq!(Provider::parse(provider.key()),provider);}
        assert!(Provider::Exchange.exchange() && Provider::WeCom.exchange() && !Provider::Custom.exchange());
        assert!(Provider::Exchange.custom_server() && Provider::Exchange.server().is_empty());
        let saved=Config{provider:Provider::Exchange,username:"me@example.com".into(),href:None,server:Some("https://mail.example.com/".into())};
        assert_eq!(decode_config(&encode_config(&saved)).unwrap(),saved,"Exchange 账号的服务器地址要能保存和读回");
        assert!(Failure::transport(&std::io::Error::from(std::io::ErrorKind::TimedOut)).message.contains("连接超时"));
        assert_eq!(Failure::status(Provider::DingTalk, 404).message, "服务器地址不对（404）");
    }

    #[test]
    fn report_requests_expanded_recurring_events() {
        let body = report_body(Provider::Feishu,"20261030T000000Z", "20261031T000000Z");
        assert!(body.contains("<c:expand start=\"20261030T000000Z\" end=\"20261031T000000Z\"/>"));
    }

    #[test]
    fn dedupe_key_uses_uid_and_start() {
        let a = crate::mail::Meeting { all_day:false, end:None, title: "周会".into(), start: 100, at: "01-01 09:00".into(), uid: "evt-1".into() };
        let b = crate::mail::Meeting { all_day:false, end:None, title: "周会（日历）".into(), start: 100, at: "01-01 09:00".into(), uid: "evt-1".into() };
        assert_eq!(dedupe_key(&a), dedupe_key(&b));
        let c = crate::mail::Meeting { all_day:false, end:None, title: "无 UID".into(), start: 100, at: "".into(), uid: String::new() };
        assert_eq!(dedupe_key(&c), "t100|无 UID");
    }

    #[test]
    fn expanded_recurring_instances_are_kept_separately() {
        let xml = r#"<c:calendar-data>BEGIN:VCALENDAR
BEGIN:VEVENT
UID:weekly
DTSTART:20261030T060000Z
END:VEVENT
BEGIN:VEVENT
UID:weekly
RECURRENCE-ID:20261106T060000Z
DTSTART:20261106T060000Z
END:VEVENT
END:VCALENDAR</c:calendar-data>"#;
        let events = events_from_report(xml);
        assert_eq!(events.len(), 2);
        assert_ne!(dedupe_key(&events[0]), dedupe_key(&events[1]));
    }

    #[test]
    fn report_extracts_and_dedupes_events() {
        let xml = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
<d:response><d:href>/cal/x/1.ics</d:href><d:propstat><d:prop><c:calendar-data>BEGIN:VCALENDAR
BEGIN:VEVENT
UID:evt-9
SUMMARY:周会
DTSTART:20261030T060000Z
END:VEVENT
END:VCALENDAR</c:calendar-data></d:prop></d:propstat></d:response>
<d:response><d:href>/cal/y/2.ics</d:href><d:propstat><d:prop><c:calendar-data>BEGIN:VCALENDAR
BEGIN:VEVENT
UID:evt-9
SUMMARY:周会副本
DTSTART:20261030T060000Z
END:VEVENT
END:VCALENDAR</c:calendar-data></d:prop></d:propstat></d:response>
</d:multistatus>"#;
        let ev = events_from_report(xml);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].uid, "evt-9");
        assert_eq!(ev[0].title, "周会");
        assert_eq!(ev[0].start, 1793340000); // 2026-10-30T06:00:00Z
    }

    /// 假 CalDAV：PROPFIND 回一个 uuid 日历，REPORT 回一条事件，Basic Auth 必须对。
    #[test]
    fn full_chain_against_local_server() {
        use std::io::Write;
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut hits = Vec::new();
            for _ in 0..4 {
                let Ok((mut sock, _)) = listener.accept() else { return Vec::new() };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    let Ok(n) = sock.read(&mut tmp) else { break };
                    if n == 0 { break; }
                    buf.extend_from_slice(&tmp[..n]);
                    let text = String::from_utf8_lossy(&buf).to_string();
                    if let Some(pos) = text.find("\r\n\r\n") {
                        let head = &text[..pos];
                        let len = head
                            .lines()
                            .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                            .unwrap_or(0);
                        if buf.len() >= pos + 4 + len {
                            break;
                        }
                    }
                }
                let text = String::from_utf8_lossy(&buf).to_string();
                let first = text.lines().next().unwrap_or("").to_string();
                hits.push(first.clone());
                let auth_ok = text.to_ascii_lowercase().contains("authorization: basic ");
                let body = if !auth_ok {
                    "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                } else if first.starts_with("PROPFIND") {
                    let xml = r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/calendars/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response><d:response><d:href>/calendars/8f3c2d7a-1111-2222-3333-444455556666/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/><c:calendar/></d:resourcetype><cs:getctag xmlns:cs="http://calendarserver.org/ns/">ctag-7</cs:getctag></d:prop></d:propstat></d:response></d:multistatus>"#;
                    format!("HTTP/1.1 207 Multi-Status\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", xml.len(), xml)
                } else if first.starts_with("REPORT") {
                    let xml = r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/calendars/u/1.ics</d:href><d:propstat><d:prop><c:calendar-data>BEGIN:VCALENDAR
BEGIN:VEVENT
UID:local-1
SUMMARY:本地评审
DTSTART:20261031T020000Z
END:VEVENT
END:VCALENDAR</c:calendar-data></d:prop></d:propstat></d:response></d:multistatus>"#;
                    let next = (chrono::Utc::now() + chrono::Duration::hours(1)).format("%Y%m%dT%H%M%SZ").to_string();
                    let xml = xml.replace("20261031T020000Z", &next);
                    format!("HTTP/1.1 207 Multi-Status\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", xml.len(), xml)
                } else {
                    "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                };
                let _ = sock.write_all(body.as_bytes());
                let _ = sock.flush();
            }
            hits
        });

        let cfg = Config {
            provider: Provider::Feishu,
            username: "u1".into(),
            href: None,
            server: Some(format!("http://127.0.0.1:{port}/calendars/")),
        };
        let got = fetch(&cfg, "p1").expect("完整链路应成功");
        assert!(got.href.ends_with("/8f3c2d7a-1111-2222-3333-444455556666/"));
        assert_eq!(got.events.len(), 1);
        assert_eq!(got.events[0].uid, "local-1");

        // 即使日历内容未变，也要刷新不断向前移动的时间窗口。
        let again = fetch(&Config { href: Some(got.href.clone()), ..cfg.clone() }, "p1").unwrap();
        assert_eq!(again.events.len(), 1);
        let hits = server.join().unwrap();
        assert_eq!(hits.iter().filter(|h| h.starts_with("REPORT")).count(), 2);
    }
