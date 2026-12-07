use super::*;
use std::{io::{BufRead,Write},net::{TcpListener,TcpStream}};

#[derive(Clone,Copy)]
enum Scenario {
    RejectedIdle, SupportedIdle, EmptyIdle, CooldownMail,
    InitialMailbox, DisconnectedIdle, BrokenHistory, Burst, PollKeepalive, BrokenNoop, RefusedNoop,
}

fn inbox(scenario:Scenario)->(imap::Session<TcpStream>,Arc<AtomicBool>,std::thread::JoinHandle<Vec<String>>) {
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();
    let address=listener.local_addr().unwrap();
    let stop=Arc::new(AtomicBool::new(false));let server_stop=stop.clone();
    let server=std::thread::spawn(move || {
        let (mut socket,_)=listener.accept().unwrap();
        let timeout=if matches!(scenario,Scenario::EmptyIdle|Scenario::CooldownMail){8}else{2};
        socket.set_read_timeout(Some(Duration::from_secs(timeout))).unwrap();
        let mut reader=std::io::BufReader::new(socket.try_clone().unwrap());
        let mut commands=Vec::new();let mut idle_tag=String::new();let mut idle_started=false;let mut fetches=0;let mut searches=0;
        write!(socket,"* OK ready\r\n").unwrap();
        loop {
            let mut line=String::new();
            match reader.read_line(&mut line) {
                Ok(0)=>break,
                Ok(_)=>{},
                Err(error) if error.kind()==std::io::ErrorKind::ConnectionReset=>break,
                Err(error)=>panic!("模拟收信连接读取失败：{error}"),
            }
            let line=line.trim_end();commands.push(line.to_string());
            if line=="DONE" {
                if matches!(scenario,Scenario::SupportedIdle|Scenario::EmptyIdle|Scenario::CooldownMail){write!(socket,"{idle_tag} OK idle ended\r\n").unwrap();}
                else{write!(socket,"{idle_tag} BAD not idling\r\n").unwrap();}
                continue;
            }
            let (tag,command)=line.split_once(' ').unwrap();
            if command.starts_with("LOGIN ") {
                write!(socket,"{tag} OK login\r\n").unwrap();
            }else if command.starts_with("UID SEARCH ") {
                searches+=1;
                let uids=match scenario {
                    Scenario::EmptyIdle=>"",
                    Scenario::CooldownMail if searches<3=>"",
                    Scenario::RejectedIdle|Scenario::SupportedIdle if !idle_started=>"",
                    Scenario::BrokenHistory|Scenario::InitialMailbox=>"42",
                    Scenario::Burst=>"1 2 3 4 5 6 7",
                    _=>"41",
                };
                if uids.is_empty(){write!(socket,"* SEARCH\r\n{tag} OK search\r\n").unwrap();}
                else{write!(socket,"* SEARCH {uids}\r\n{tag} OK search\r\n").unwrap();}
            }else if command.starts_with("UID FETCH ") {
                if matches!(scenario,Scenario::BrokenHistory){write!(socket,"* BYE connection lost\r\n").unwrap();break;}
                let uid=command.split_whitespace().nth(2).unwrap();
                let header=format!("From: sender@example.com\r\nSubject: mail-{uid}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n");
                let body="ordinary message";
                write!(socket,"* 1 FETCH (UID {uid} BODY[HEADER] {{{}}}\r\n{header} BODY[TEXT] {{{}}}\r\n{body})\r\n{tag} OK fetch\r\n",header.len(),body.len()).unwrap();
                fetches+=1;
                if matches!(scenario,Scenario::SupportedIdle|Scenario::CooldownMail) && fetches==2 {server_stop.store(true,Ordering::Relaxed);}
            }else if command=="CAPABILITY" {
                let capabilities=if matches!(scenario,Scenario::InitialMailbox){"IMAP4rev1"}else{"IMAP4rev1 IDLE"};
                write!(socket,"* CAPABILITY {capabilities}\r\n{tag} OK capabilities\r\n").unwrap();
            }else if command=="IDLE" {
                if matches!(scenario,Scenario::EmptyIdle) && idle_started {server_stop.store(true,Ordering::Relaxed);}
                idle_started=true;idle_tag=tag.to_string();
                if matches!(scenario,Scenario::RejectedIdle){
                    write!(socket,"{tag} NO IDLE unavailable\r\n").unwrap();
                }else if matches!(scenario,Scenario::SupportedIdle|Scenario::EmptyIdle|Scenario::CooldownMail){
                    write!(socket,"+ idling\r\n* 1 EXISTS\r\n").unwrap();
                }else{write!(socket,"* BYE connection lost\r\n").unwrap();break;}
            }else if command=="NOOP" {
                if matches!(scenario,Scenario::RefusedNoop){write!(socket,"{tag} BAD unavailable\r\n").unwrap();continue;}
                if matches!(scenario,Scenario::BrokenNoop){write!(socket,"* BYE closing\r\n").unwrap();break;}
                if matches!(scenario,Scenario::PollKeepalive){
                    write!(socket,"* 1 EXISTS\r\n* 1 FETCH (FLAGS (\\Seen))\r\n").unwrap();
                }else{server_stop.store(true,Ordering::Relaxed);}
                write!(socket,"{tag} OK noop\r\n").unwrap();
            }else if command=="LOGOUT" {
                write!(socket,"* BYE logout\r\n{tag} OK logout\r\n").unwrap();break;
            }else{panic!("意外的收信命令：{command}");}
        }
        commands
    });
    let socket=TcpStream::connect(address).unwrap();socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut client=imap::Client::new(socket);client.read_greeting().unwrap();
    (client.login("synthetic","synthetic").unwrap(),stop,server)
}

fn account()->Account {Account{provider:Provider::Mail163,email:"test@163.com".into(),enabled:true,custom:None,use_windows_proxy:false}}

#[test]
fn polling_keepalives_do_not_fetch_until_the_configured_deadline(){
    for (secs,steps) in [(60,vec![45,60]),(120,vec![45,90,120]),(300,vec![45,90,135,180,225,270,300])] {
        let (mut session,_,server)=inbox(Scenario::PollKeepalive);
        let start=Instant::now();
        let mut wakes=Vec::new();
        wait_for_poll(&mut session,start,secs,&mut true,|at|{wakes.push((at-start).as_secs());false}).unwrap();
        let (tx,_)=channel();let mut last=40;fetch_new(&mut session,&account(),&mut last,&tx).unwrap();
        session.logout().unwrap();drop(session);
        let commands=server.join().unwrap();assert_eq!(wakes,steps);
        let before_search=commands.iter().skip(1).take_while(|s|!s.contains("UID SEARCH")).collect::<Vec<_>>();
        assert_eq!(before_search.len(),steps.len());assert!(before_search.iter().all(|s|s.ends_with(" NOOP")));
        assert_eq!(commands.iter().filter(|s|s.contains("UID SEARCH")).count(),1);
        assert_eq!(last,41);
    }
}
#[test]
fn rejected_keepalive_keeps_polling_without_repeated_noops(){
    let (mut session,_,server)=inbox(Scenario::RefusedNoop);
    let mut allow_noop=true;
    let (tx,_)=channel();let mut last=40;
    for steps in [vec![45,120],vec![120]]{
        let start=Instant::now();let mut wakes=Vec::new();
        wait_for_poll(&mut session,start,120,&mut allow_noop,|at|{wakes.push((at-start).as_secs());false}).unwrap();
        assert_eq!(wakes,steps);assert!(!allow_noop);
        fetch_new(&mut session,&account(),&mut last,&tx).unwrap();
    }
    session.logout().unwrap();drop(session);let commands=server.join().unwrap();
    assert_eq!(commands.iter().filter(|s|s.ends_with(" NOOP")).count(),1);
    assert_eq!(commands.iter().filter(|s|s.contains("UID SEARCH")).count(),2);assert_eq!(last,41);
}

#[test]
fn polling_stops_before_sending_or_after_a_broken_keepalive(){
    for cancel in [true,false]{
        let (mut session,_,server)=inbox(Scenario::BrokenNoop);
        let result=wait_for_poll(&mut session,Instant::now(),120,&mut true,|_|cancel);
        assert_eq!(result.is_ok(),cancel);
        drop(session);let commands=server.join().unwrap();
        assert_eq!(commands.iter().filter(|s|s.ends_with(" NOOP")).count(),usize::from(!cancel));
        assert!(!commands.iter().any(|s|s.contains("UID SEARCH")));
    }
}

#[test]
fn reconnect_backoff_is_bounded_and_can_reset() {
    let mut failures=0;
    let delays:Vec<_>=(0..7).map(|_|next_retry_delay(10,&mut failures)).collect();
    assert_eq!(delays,vec![10,20,40,60,60,60,60]);
    failures=0;
    assert_eq!(next_retry_delay(30,&mut failures),30);
    assert_eq!(next_retry_delay(30,&mut failures),60);
    assert_eq!(next_retry_delay(60,&mut failures),60);
}

#[test]
fn cooldown_wait_can_be_cancelled() {
    let stop=Arc::new(AtomicBool::new(false));let worker_stop=stop.clone();
    let started=std::time::Instant::now();
    let worker=std::thread::spawn(move || sleep_stop(&worker_stop,30));
    std::thread::sleep(Duration::from_millis(50));stop.store(true,Ordering::Relaxed);
    assert!(worker.join().unwrap());
    assert!(started.elapsed()<Duration::from_secs(2),"停止监听应打断后台等待");
}

#[test]
fn repeated_empty_pushes_are_throttled() {
    let (mut session,stop,server)=inbox(Scenario::EmptyIdle);
    let (ev,rx)=channel();let mut last=Some(40);
    let started=std::time::Instant::now();
    let result=monitor(&mut session,&account(),&mut last,&stop,&AtomicU64::new(120),&ev);
    let elapsed=started.elapsed();drop(session);let commands=server.join().unwrap();
    assert!(result.is_ok(),"{result:?}");assert_eq!(last,Some(40));
    assert!(elapsed>=Duration::from_secs(5),"两次空推送之间应降频，实际耗时 {elapsed:?}");
    assert_eq!(commands.iter().filter(|command|command.ends_with(" IDLE")).count(),2);
    assert!(!rx.try_iter().any(|event|matches!(event,Event::Mail{..})));
}

#[test]
fn new_mail_arriving_during_cooldown_is_read_before_idling_again() {
    let (mut session,stop,server)=inbox(Scenario::CooldownMail);
    let (ev,rx)=channel();let mut last=Some(40);
    let result=monitor(&mut session,&account(),&mut last,&stop,&AtomicU64::new(120),&ev);
    drop(session);let commands=server.join().unwrap();
    assert!(result.is_ok(),"{result:?}");assert_eq!(last,Some(41));
    assert!(rx.try_iter().any(|event|matches!(event,Event::Mail{item,new:true} if item.uid==41)));
    assert_eq!(commands.iter().filter(|command|command.ends_with(" IDLE")).count(),1,"冷却结束后应先检查期间到达的新邮件");
}

#[test]
fn supported_idle_still_delivers_mail_without_polling() {
    let (mut session,stop,server)=inbox(Scenario::SupportedIdle);
    let (ev,rx)=channel();let mut last=Some(40);
    let result=monitor(&mut session,&account(),&mut last,&stop,&AtomicU64::new(0),&ev);
    drop(session);let commands=server.join().unwrap();
    assert!(result.is_ok(),"{result:?}");assert_eq!(last,Some(41));
    assert!(rx.try_iter().any(|event|matches!(event,Event::Mail{item,new:true} if item.uid==41)));
    assert_eq!(commands.iter().filter(|command|command.as_str()=="DONE").count(),1);
    assert!(!commands.iter().any(|command|command.ends_with(" NOOP")));
}

#[test]
fn initial_mail_is_silent_and_ready_follows_successful_reading() {
    for provider in Provider::ALL {
        let (mut session,stop,server)=inbox(Scenario::InitialMailbox);
        let (ev,rx)=channel();let mut last=None;let account=Account{provider,..account()};
        let result=monitor(&mut session,&account,&mut last,&stop,&AtomicU64::new(0),&ev);
        drop(session);server.join().unwrap();
        assert!(result.is_ok(),"{result:?}");assert_eq!(last,Some(42));
        let events:Vec<_>=rx.try_iter().collect();
        let mail=events.iter().position(|event|matches!(event,Event::Mail{item,new:false} if item.uid==42)).unwrap();
        let ready=events.iter().position(|event|matches!(event,Event::Status{status:Status::Ready,..})).unwrap();
        assert!(mail<ready,"成功读取后再显示已连接");
        assert!(!events.iter().any(|event|matches!(event,Event::Mail{new:true,..})),"首次加载应保持静默");
    }
}

#[test]
fn rejected_idle_still_receives_new_163_mail() {
    let (mut session,stop,server)=inbox(Scenario::RejectedIdle);
    let (ev,rx)=channel();let mut last=Some(40);
    let result=monitor(&mut session,&account(),&mut last,&stop,&AtomicU64::new(0),&ev);
    drop(session);let commands=server.join().unwrap();
    assert!(result.is_ok(),"推送被拒绝后应继续轮询收信：{result:?} commands={commands:?}");
    assert_eq!(last,Some(41));
    assert!(rx.try_iter().any(|event|matches!(event,Event::Mail{item,new:true} if item.uid==41)));
    assert!(!commands.iter().any(|command|command=="DONE"),"尚未进入推送状态时不能发送 DONE");
    assert!(commands.iter().any(|command|command.ends_with(" NOOP")));
}

#[test]
fn reconnect_checks_new_mail_before_waiting_for_push() {
    let (mut session,stop,server)=inbox(Scenario::DisconnectedIdle);
    let (ev,rx)=channel();let mut last=Some(40);
    assert!(monitor(&mut session,&account(),&mut last,&stop,&AtomicU64::new(0),&ev).is_err());
    drop(session);server.join().unwrap();
    assert_eq!(last,Some(41),"重连后应先补读断线期间到达的邮件");
    assert!(rx.try_iter().any(|event|matches!(event,Event::Mail{item,new:true} if item.uid==41)));
}

#[test]
fn interrupted_initial_fetch_keeps_history_retryable() {
    let (mut session,stop,server)=inbox(Scenario::BrokenHistory);
    let (ev,rx)=channel();let mut last=None;
    assert!(monitor(&mut session,&account(),&mut last,&stop,&AtomicU64::new(0),&ev).is_err());
    drop(session);server.join().unwrap();
    assert_eq!(last,None,"最近邮件读取失败后不能提交最大 UID");
    assert!(!rx.try_iter().any(|event|matches!(event,Event::Status{status:Status::Ready,..})));
}

#[test]
fn bursts_do_not_skip_messages_between_batches() {
    let (mut session,_,server)=inbox(Scenario::Burst);
    let (ev,rx)=channel();let mut last=0;
    fetch_new(&mut session,&account(),&mut last,&ev).unwrap();
    fetch_new(&mut session,&account(),&mut last,&ev).unwrap();
    drop(session);server.join().unwrap();
    let uids:Vec<_>=rx.try_iter().filter_map(|event|match event {Event::Mail{item,new:true}=>Some(item.uid),_=>None}).collect();
    assert_eq!(uids,vec![1,2,3,4,5,6,7],"批量读取不能跳过前面的新邮件");
    assert_eq!(last,7);
}
