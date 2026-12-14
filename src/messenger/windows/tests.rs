use super::*;
    #[test]
    fn client_publishers_are_checked_against_the_actual_executable_name(){
        assert!(publisher_allowed("WXWork.exe","Tencent"));
        assert!(publisher_allowed("Feishu.exe","Beijing Feishu Technology Co., Ltd."));
        assert!(publisher_allowed("DingTalk.exe","Alibaba Group."));
        assert!(!publisher_allowed("Feishu.exe","Tencent"));
        assert!(!publisher_allowed("DingTalk.exe","Unknown Publisher"));
        assert!(!publisher_allowed("WXWorkHelper.exe","Tencent"));
    }
    use windows::{core::w,Win32::Foundation::{LRESULT,WPARAM}};
    #[test]
    fn taskbar_sources_follow_settings_and_cannot_supply_another_client_identity(){
        use std::{cell::Cell,rc::Rc};
        struct Source{dropped:Rc<Cell<bool>>,taken:Rc<Cell<usize>>}
        impl Drop for Source{fn drop(&mut self){self.dropped.set(true);}}
        impl TaskbarSource for Source{
            fn registered(&self)->bool{true}
            fn take(&self)->Vec<TaskbarNotice>{self.taken.set(self.taken.get()+1);vec![TaskbarNotice{pid:100,window:11,started:None},TaskbarNotice{pid:0,window:12,started:None}]}
            fn forget(&self,_:u32){}
        }
        let dropped=Rc::new(Cell::new(false));let taken=Rc::new(Cell::new(0));
        let mut runtime=Runtime{processes:HashMap::new(),targets:HashMap::new(),taskbar:vec![TaskbarEntry{
            client:Messenger::Wechat,source:Some(Box::new(Source{dropped:dropped.clone(),taken:taken.clone()})),retry:None,status:String::new(),
        }]};
        let mut settings=Settings::default();settings.notifications=true;settings.wechat_notifications=true;
        let ctx=eframe::egui::Context::default();let events=runtime.poll_taskbar(&ctx,&settings);
        let messages=events.into_iter().filter_map(|event|if let TaskbarEvent::Message(unread,_)=event{Some(unread)}else{None}).collect::<Vec<_>>();
        assert_eq!(messages,[Unread{source:Messenger::Wechat,pid:100,window:11}]);
        settings.notifications=false;let events=runtime.poll_taskbar(&ctx,&settings);
        assert!(dropped.get());assert_eq!(taken.get(),1,"关闭总开关后不能继续取消息");
        assert!(events.iter().any(|event|matches!(event,TaskbarEvent::Status(Messenger::Wechat,status) if status.contains("总开关已关闭"))));
        settings.wechat_notifications=false;
        assert!(runtime.poll_taskbar(&ctx,&settings).iter().any(|event|matches!(event,TaskbarEvent::Status(Messenger::Wechat,status) if status.is_empty())));
    }
    #[test]
    fn qq_foreground_children_resolve_to_the_bound_account_without_using_the_remaining_account(){
        let mut runtime=Runtime::default();
        for pid in [100,200,300]{let unread=Unread{source:Messenger::Qq,pid,window:pid as isize};runtime.targets.insert(unread,Target{unread,started:1});}
        let accounts=runtime.targets.values().copied().collect::<Vec<_>>();
        let parents=HashMap::from([(101,100),(201,200),(301,300),(100,10),(200,10),(300,10)]);
        for (child,account) in [(101,100),(201,200),(301,300)]{assert_eq!(runtime.qq_account_pid(child,&accounts,&parents),Some(account));}
        assert_eq!(runtime.qq_account_pid(10,&accounts,&parents),None,"共同的管理进程不能猜成某个账号");
        let saved=runtime.targets.clone();runtime.targets.retain(|unread,_|unread.pid==100);
        assert_eq!(runtime.qq_account_pid(10,&accounts,&parents),None,"只有一个账号有岛上提醒时，也必须考虑其他正在运行的账号");runtime.targets=saved;
        runtime.targets.retain(|unread,_|unread.pid!=100);
        assert_eq!(runtime.qq_account_pid(101,&accounts,&parents),None,"原账号退出后不能转绑剩余账号");
    }
    #[test]
    fn confirming_a_view_only_rearms_that_clients_account(){
        use std::{cell::RefCell,rc::Rc};
        struct Source{client:Messenger,seen:Rc<RefCell<Vec<(Messenger,u32)>>>}
        impl TaskbarSource for Source{
            fn registered(&self)->bool{true}
            fn take(&self)->Vec<TaskbarNotice>{vec![]}
            fn forget(&self,pid:u32){self.seen.borrow_mut().push((self.client,pid));}
        }
        let seen=Rc::new(RefCell::new(vec![]));let mut runtime=Runtime::default();
        for entry in &mut runtime.taskbar{entry.source=Some(Box::new(Source{client:entry.client,seen:seen.clone()}));}
        runtime.viewed_client(Messenger::Wechat,100);runtime.viewed_client(Messenger::DingTalk,0);runtime.viewed_client(Messenger::DingTalk,200);
        assert_eq!(*seen.borrow(),[(Messenger::Wechat,100),(Messenger::DingTalk,200)]);
    }
    #[test]
    fn wechat_wake_method_only_sends_a_configured_wechat_shortcut() {
        let runtime = Runtime::default();
        let mut settings = Settings::default();
        let wechat = Unread::of(Messenger::Wechat);
        assert!(runtime.request(wechat,&settings).allow_tray);
        assert!(runtime.request(wechat,&settings).shortcut.is_none());
        settings.wechat_tray_open=false;
        assert!(!runtime.request(wechat,&settings).allow_tray);
        settings.wechat_tray_open = true;
        settings.wechat_wake_shortcut = "Ctrl+Alt+W".into();
        assert!(runtime.request(wechat,&settings).allow_tray);
        assert!(runtime.request(wechat,&settings).shortcut.is_none());
        settings.wechat_wake_method = WechatWakeMethod::Shortcut;
        assert!(runtime.request(wechat,&settings).shortcut.is_some());
        assert!(runtime.request(Unread::of(Messenger::Qq),&settings).shortcut.is_none());
        settings.wechat_tray_open = false;
        assert!(runtime.request(wechat,&settings).shortcut.is_none());
        settings.wechat_tray_open = true;
        settings.wechat_wake_shortcut = "unknown".into();
        let request = runtime.request(wechat,&settings);
        assert!(request.shortcut.is_none());
        assert!(request.allow_tray);
    }

    #[test]
    fn opening_clients_share_one_worker_slot_until_the_worker_finishes(){
        let (release,wait)=mpsc::channel();let (started,ready)=mpsc::channel();
        let lease=OPEN.acquire().unwrap();let worker=lease.spawn(move||{started.send(()).unwrap();let _=wait.recv();}).unwrap();
        ready.recv_timeout(Duration::from_secs(2)).unwrap();
        for source in Messenger::ALL{
            let result=OpenRequest{unread:Unread::of(source),target:None,allow_tray:true,shortcut:None}.start(eframe::egui::Context::default());
            assert!(matches!(result,Err(OpenError::Busy)),"各客户端必须共用上限");
        }
        release.send(()).unwrap();worker.join().unwrap();assert_eq!(OPEN.active(),0);
    }
    #[test]
    fn cached_targets_keep_client_namespaces_and_reject_mismatched_open_requests(){unsafe{
        use windows::Win32::System::Threading::GetCurrentProcess;
        let window=CreateWindowExW(WS_EX_TOOLWINDOW,w!("STATIC"),w!(""),WS_POPUP,-10000,-10000,10,10,None,None,None,None).unwrap();
        let target=|source|Target{unread:Unread{source,pid:std::process::id(),window:window.0 as isize},started:process_started(GetCurrentProcess()).unwrap()};
        let (wx,qq)=(target(Messenger::Wechat),target(Messenger::Qq));let mut runtime=Runtime::default();
        runtime.track(wx).unwrap();runtime.track(qq).unwrap();
        assert_eq!(runtime.request(wx.unread,&Settings::default()).target,Some(wx));
        assert_eq!(runtime.request(qq.unread,&Settings::default()).target,Some(qq));
        let wrong=OpenRequest{unread:wx.unread,target:Some(qq),allow_tray:true,shortcut:None}.run_with_paths(&[]);
        runtime.exited_with(&[wx.unread],|_|None);DestroyWindow(window).unwrap();
        assert_eq!(wrong,Err(OpenError::Unavailable));assert_eq!(runtime.targets.len(),1);assert!(runtime.targets.contains_key(&wx.unread));
    }}
    #[test]
    fn office_registration_keeps_the_verified_process_when_the_original_window_is_destroyed(){unsafe{
        use windows::Win32::System::{LibraryLoader::GetModuleHandleW,Threading::GetCurrentProcess};
        unsafe extern "system" fn proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{DefWindowProcW(h,m,w,l)}
        let class=w!("QtDaozaiRebuildQWindowIcon");
        let instance=GetModuleHandleW(None).unwrap().into();
        RegisterClassW(&WNDCLASSW{lpfnWndProc:Some(proc),hInstance:instance,lpszClassName:class,..Default::default()});
        let create=||CreateWindowExW(WINDOW_EX_STYLE(0x100),class,w!(""),WINDOW_STYLE(0x860f0000),-10000,-10000,800,600,None,None,instance,None).unwrap();
        let window=create();
        let target=Target{unread:Unread{source:Messenger::DingTalk,pid:std::process::id(),window:window.0 as isize},started:process_started(GetCurrentProcess()).unwrap()};
        DestroyWindow(window).unwrap();
        let window=create();
        let replacement=Target{unread:Unread{window:window.0 as isize,..target.unread},..target};
        let paths=[normalized(&std::env::current_exe().unwrap().to_string_lossy())];
        let mut runtime=Runtime::default();
        assert_eq!(runtime.register_taskbar(target.unread,None),Some(Unread::of(Messenger::DingTalk)),"缺少原闪动的代际证据时，不能把提醒显示为已确认账号");
        assert_eq!(runtime.register_taskbar(target.unread,Some(Target{started:target.started+1,..target})),None,"不能把旧进程的提醒交给复用 PID 的进程");
        assert_eq!(runtime.register_taskbar(target.unread,Some(target)),Some(target.unread),"窗口重建后仍可登记原进程代际");
        assert_eq!(runtime.request(target.unread,&Settings::default()).target,Some(target));
        assert_eq!(resolve_open_target(target,&paths),Ok(replacement));
        let ambiguous=create();
        assert_eq!(resolve_open_target(target,&paths),Err(OpenError::Unavailable),"同进程多个候选不能猜替换窗口");
        DestroyWindow(ambiguous).unwrap();
        assert_eq!(runtime.replace_opened(target.unread,Target{started:target.started+1,..replacement}),Err(OpenError::Unavailable));
        runtime.replace_opened(target.unread,replacement).unwrap();
        assert_eq!(runtime.targets.get(&target.unread),None);
        assert_eq!(runtime.targets.get(&replacement.unread),Some(&replacement));
        DestroyWindow(window).unwrap();
    }}
    #[test]
    fn manual_foreground_accepts_only_the_original_office_accounts_rebuilt_main_window(){unsafe{
        use windows::Win32::System::{LibraryLoader::GetModuleHandleW,Threading::GetCurrentProcess};
        unsafe extern "system" fn proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{DefWindowProcW(h,m,w,l)}
        let instance=GetModuleHandleW(None).unwrap().into();
        let pid=std::process::id();
        let started=process_started(GetCurrentProcess()).unwrap();
        let paths=[normalized(&std::env::current_exe().unwrap().to_string_lossy())];
        for (client,class,title) in [
            (Messenger::Feishu,w!("Chrome_WidgetWin_1"),w!("飞书")),
            (Messenger::DingTalk,w!("StandardFrame_DingTalk"),w!("钉钉")),
            (Messenger::WeCom,w!("WeWorkWindow"),w!("企业微信")),
        ]{
            RegisterClassW(&WNDCLASSW{lpfnWndProc:Some(proc),hInstance:instance,lpszClassName:class,..Default::default()});
            let create=||{
                let window=CreateWindowExW(WINDOW_EX_STYLE(0),class,title,WS_OVERLAPPEDWINDOW,-10000,-10000,800,600,None,None,instance,None).unwrap();
                let _=ShowWindow(window,SW_SHOWNOACTIVATE);
                window
            };
            let old=create();
            let original=Target{unread:Unread{source:client,pid,window:old.0 as isize},started};
            let mut runtime=Runtime::default();
            assert_eq!(runtime.foreground_at(old,client,&paths),None,"没有原账号登记时不得认领前台窗口");
            assert_eq!(runtime.register_taskbar(original.unread,Some(original)),Some(original.unread));
            assert_eq!(runtime.foreground_at(old,client,&paths),Some(pid));
            let rebuilt=create();
            assert_eq!(runtime.foreground_at(rebuilt,client,&paths),None,"原窗口仍在时不得把另一个主窗当成重建");
            DestroyWindow(old).unwrap();
            let extra=create();
            assert_eq!(runtime.foreground_at(rebuilt,client,&paths),None,"同进程多个合格候选时保留提醒");
            DestroyWindow(extra).unwrap();
            let popup=CreateWindowExW(WS_EX_TOOLWINDOW,class,title,WS_VISIBLE|WS_POPUP,-10000,-10000,800,600,None,None,instance,None).unwrap();
            assert_eq!(runtime.foreground_at(popup,client,&paths),None,"同进程的辅助窗不能触发清理");
            DestroyWindow(popup).unwrap();
            let _=ShowWindow(rebuilt,SW_SHOWMINNOACTIVE);
            assert_eq!(runtime.foreground_at(rebuilt,client,&paths),None,"新窗口仍最小化时保留提醒");
            let _=ShowWindow(rebuilt,SW_SHOWNOACTIVATE);
            assert_eq!(runtime.foreground_at(rebuilt,client,&paths),Some(pid),"原账号唯一的新主窗可确认查看");
            assert_eq!(runtime.request(original.unread,&Settings::default()).target,Some(original),"确认查看不应改写已登记的原提醒");
            let other=Target{unread:Unread{pid:pid+1,..original.unread},..original};
            runtime.targets.remove(&original.unread);
            runtime.targets.insert(other.unread,other);
            assert_eq!(runtime.foreground_at(rebuilt,client,&paths),None,"前台的新窗口不能清另一个账号");
            runtime.targets.insert(original.unread,Target{started:started+1,..original});
            assert_eq!(runtime.foreground_at(rebuilt,client,&paths),None,"相同 PID 的新进程不能清旧提醒");
            DestroyWindow(rebuilt).unwrap();
        }
    }}
    fn open_qq_target(target:Target)->Result<(),String>{
        OpenRequest{unread:target.unread,target:Some(target),allow_tray:true,shortcut:None}.run().map(|_|()).map_err(|error|error.message(target.unread.source))
    }
    struct ClientProcess(std::process::Child);
    impl ClientProcess {
        fn new()->Self{
            use std::os::windows::process::CommandExt;
            let child=std::process::Command::new("powershell.exe")
                .args(["-NoProfile","-NonInteractive","-WindowStyle","Hidden","-Command","[System.Threading.Thread]::Sleep(60000)"])
                .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
                .creation_flags(0x08000000).spawn().unwrap();
            Self(child)
        }
        fn exit(&mut self){self.0.kill().unwrap();self.0.wait().unwrap();}
    }
    impl Drop for ClientProcess {
        fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}
    }
    fn qq_target(pid:u32)->Target{Target{unread:crate::app::Unread{source:crate::app::Messenger::Qq,pid,window:pid as isize},started:u64::from(pid)}}
    #[test]
    fn qq_open_regression_unknown_click_after_an_account_exits(){
        let (a,b)=(qq_target(100),qq_target(200));
        let mut history=AccountHistory::new(Messenger::Qq);
        history.observe(10,Some(vec![a,b]));
        history.observe(20,Some(vec![a,b]));
        assert_eq!(history.target(1,15,|_|true),None);
        let unknown=Unread::of(Messenger::Qq);
        let mut runtime=Runtime::default();
        history.observe(30,Some(vec![b]));
        assert!(runtime.exited_with(&[unknown],|_|Some(vec![b.unread.pid])).is_empty());
        let click=runtime.request(unknown,&Settings::default()).start(Default::default());
        assert!(matches!(click,Err(OpenError::Unidentified)),"旧提醒不能启动唤起剩余账号的后台任务");
    }
    #[test]
    fn qq_notifications_bind_only_to_the_stable_account_at_creation(){
        let a=qq_target(100);let mut accounts=AccountHistory::new(Messenger::Qq);
        accounts.observe(10_000_000,Some(vec![a]));accounts.observe(20_000_000,Some(vec![a]));
        assert_eq!(accounts.target(1,15_000_000,|_|true),Some(a));
        assert_eq!(accounts.target(2,9_000_000,|_|true),None,"启动前历史通知不能绑定当前账号");
        assert_eq!(accounts.target(3,21_000_000,|_|true),None,"超出观察时间的通知不能猜账号");
        accounts.observe(60_000_000,Some(vec![a]));
        assert_eq!(accounts.target(4,30_000_000,|_|true),None,"长时间暂停后不能绑定遗漏期间的通知");
    }
    #[test]
    fn qq_notifications_never_rebind_after_other_accounts_exit(){
        let (a,b,c)=(qq_target(100),qq_target(200),qq_target(300));let mut accounts=AccountHistory::new(Messenger::Qq);
        accounts.observe(10_000_000,Some(vec![a,b,c]));accounts.observe(20_000_000,Some(vec![b,c]));
        assert_eq!(accounts.target(1,15_000_000,|_|true),None);
        accounts.observe(30_000_000,Some(vec![c]));accounts.observe(40_000_000,Some(vec![c]));
        assert_eq!(accounts.target(1,15_000_000,|_|panic!("旧通知不能重新识别")),None);
        assert_eq!(accounts.target(2,15_000_000,|_|true),None,"延迟送达的旧通知不能绑定剩余账号");
        assert_eq!(accounts.target(3,35_000_000,|_|true),Some(c),"剩余账号的新通知可以正常绑定");
    }
    #[test]
    fn qq_notification_updates_never_rebind_after_account_changes(){
        let (a,b)=(qq_target(100),qq_target(200));let mut accounts=AccountHistory::new(Messenger::Qq);
        accounts.observe(10_000_000,Some(vec![a]));accounts.observe(20_000_000,Some(vec![a]));
        assert_eq!(accounts.target(1,15_000_000,|_|true),Some(a));
        accounts.observe(30_000_000,Some(vec![b]));accounts.observe(40_000_000,Some(vec![b]));
        assert_eq!(accounts.target(1,15_000_000,|_|panic!("正文更新不能改绑")),None,"账号变化后保留未识别消息，不能错开或丢弃新账号的更新");
        assert_eq!(accounts.target(1,35_000_000,|_|true),Some(b),"通知编号复用时必须重新匹配创建时间");
        accounts.retain(|_,_|false);assert!(accounts.targets.is_empty());
        accounts.observe(50_000_000,Some(vec![Target{started:b.started+1,..b}]));
        assert_eq!(accounts.target(2,45_000_000,|_|true),None,"进程号和窗口号相同也不能忽略进程重启");
    }
    #[test]
    fn qq_failed_observations_and_ambiguous_tray_hosts_remain_unidentified(){
        let a=qq_target(100);let mut accounts=AccountHistory::new(Messenger::Qq);
        accounts.observe(10_000_000,Some(vec![a]));accounts.observe(20_000_000,None);
        assert_eq!(accounts.target(1,15_000_000,|_|true),None);
        accounts.observe(30_000_000,Some(vec![a]));accounts.observe(40_000_000,Some(vec![a]));
        assert_eq!(accounts.target(2,35_000_000,|_|false),None,"同宿主有多个图标时不能绑定");
        assert_eq!(accounts.target(2,35_000_000,|_|panic!("图标减少后也不能改绑旧通知")),None);
    }
    #[test]
    fn qq_account_observation_tracks_the_original_native_window(){unsafe{
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        unsafe extern "system" fn proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{DefWindowProcW(h,m,w,l)}
        let instance=GetModuleHandleW(None).unwrap().into();
        RegisterClassW(&WNDCLASSW{lpfnWndProc:Some(proc),hInstance:instance,lpszClassName:w!("Chrome_WidgetWin_1"),..Default::default()});
        let window=CreateWindowExW(WINDOW_EX_STYLE(0),w!("Chrome_WidgetWin_1"),w!(""),WS_OVERLAPPEDWINDOW,0,0,400,500,None,None,instance,None).unwrap();
        let paths=[normalized(&std::env::current_exe().unwrap().to_string_lossy())];
        let found=crate::messenger::qq::accounts(&paths).unwrap();let mut monitor=Runtime::default();
        let target=found[0];let tracked=monitor.track(target).is_ok();
        let reused=monitor.track(Target{started:target.started+1,..target}).is_ok();
        let restarted=open_qq_target(Target{started:target.started+1,..target});
        let scan_at=Instant::now();let icons=host_icons(&[(target.unread.pid,window)],target.unread.pid);
        println!("未注册图标的完整托盘扫描耗时：{:?}",scan_at.elapsed());
        DestroyWindow(window).unwrap();
        assert_eq!(found.len(),1);assert_eq!(target.unread.window,window.0 as isize);assert!(tracked);
        assert!(!reused,"不同代进程不能沿用旧通知");assert!(!monitor.track(target).is_ok(),"原窗口销毁后不能改选其他窗口");
        assert_eq!(restarted,Err("QQ 账号已退出".into()));assert!(icons.is_empty());
        monitor.exited(&[]);assert!(monitor.targets.is_empty());
    }}
    #[test]
    fn unidentified_qq_reminders_never_choose_remaining_accounts(){
        let unread=crate::app::Unread::of(crate::app::Messenger::Qq);
        for pids in [Some(vec![100,200,300]),Some(vec![200,300]),Some(vec![300]),None]{
            assert_eq!(validate_unread_with(unread,|_|pids.clone()).map_err(|error|error.message(unread.source)),Err("暂时无法确认此 QQ 消息的账号".into()));
        }
        assert_eq!(validate_unread_with(unread,|_|Some(Vec::new())).map_err(|error|error.message(unread.source)),Err("QQ 账号已退出".into()));
    }
    #[test]
    fn exited_accounts_report_their_status_even_when_other_accounts_remain(){
        use crate::app::{Messenger,Unread};
        for source in Messenger::ALL{
            let mut clients=[ClientProcess::new(),ClientProcess::new(),ClientProcess::new()];
            let unread=Unread{source,pid:clients[0].0.id(),window:0};
            assert!(validate_unread_with(unread,|_|panic!("不能改选其他账号")).is_ok());
            clients[0].exit();
            assert_eq!(validate_unread_with(unread,|_|panic!("不能改选其他账号")),Err(OpenError::Exited));
            for client in &mut clients[1..]{assert!(client.0.try_wait().unwrap().is_none());}
        }
    }
    #[test]
    fn qq_unreads_never_show_hidden_helpers(){unsafe{
        use crate::app::{Messenger,Unread};
        let window=CreateWindowExW(WS_EX_TOOLWINDOW,w!("STATIC"),w!(""),WS_POPUP,0,0,10,10,None,None,None,None).unwrap();
        let paths=[normalized(&std::env::current_exe().unwrap().to_string_lossy())];
        let results=[0,std::process::id()].map(|pid|open_unread_with_paths(Unread{source:Messenger::Qq,pid,window:window.0 as isize},&paths));
        let visible=IsWindowVisible(window).as_bool();DestroyWindow(window).unwrap();
        assert!(!visible && results.iter().all(Result::is_err),"不能显示辅助窗口或改为唤起其他 QQ");
    }}
    #[test]
    fn wake_attempts_record_the_target_route_and_result_without_titles(){unsafe{
        use crate::app::{Messenger,Unread};
        let window=CreateWindowExW(WS_EX_TOOLWINDOW,w!("STATIC"),w!("聊天对象的名字"),WS_POPUP,0,0,10,10,None,None,None,None).unwrap();
        let paths=[normalized(&std::env::current_exe().unwrap().to_string_lossy())];
        let pid=std::process::id();
        assert!(open_unread_with_paths(Unread{source:Messenger::Qq,pid,window:window.0 as isize},&paths).is_err());
        let line=LAST_WAKE.with(|last|last.borrow().clone());
        DestroyWindow(window).unwrap();
        assert!(line.starts_with(&format!("唤起 QQ 账号 {pid} · 提醒窗口 {:#x} Static 隐藏",window.0 as usize)),"记录目标账号与提醒窗口当时的状态：{line}");
        assert!(line.contains("→ 客户端尚未就绪 →"),"记录停在哪一步：{line}");
        assert!(line.contains("结果:失败 Unavailable") && line.contains("用时"),"记录结果与耗时：{line}");
        assert!(!line.contains("聊天对象的名字"),"不能记录窗口标题");
        assert_eq!(WAKE_STEPS.with(|steps|steps.borrow().len()),0,"每次唤起结束后清空步骤，不串到下一次");
    }}
    #[test]
    fn wake_line_reports_success_and_steps_in_order(){
        let ok=wake_line("唤起 钉钉 账号 7",&["切前台 0x1 StandardFrame_DingTalk 进程 7".into(),"系统已接受".into()],None,Duration::from_millis(12));
        assert_eq!(ok,"唤起 钉钉 账号 7 → 切前台 0x1 StandardFrame_DingTalk 进程 7 → 系统已接受 → 结果:已发出打开请求 用时12ms");
        let failed=wake_line("唤起 微信 账号 9",&[],Some(&OpenError::Failed("未能唤起微信（T3）".into())),Duration::ZERO);
        assert!(failed.contains("→ - →") && failed.contains("失败 Failed(\"未能唤起微信（T3）\")"));
    }
    #[test]
    fn exited_messenger_accounts_are_removed_individually(){
        use crate::app::{Messenger,Unread};
        for source in Messenger::ALL{
            let mut clients=[ClientProcess::new(),ClientProcess::new(),ClientProcess::new()];
            let mut unreads=clients.iter().map(|client|Unread{source,pid:client.0.id(),window:0}).collect::<Vec<_>>();
            let mut monitor=Runtime::default();
            assert!(monitor.exited_with(&unreads,|_|panic!("已知账号只检查对应进程")).is_empty());
            for index in [1,0,2]{
                let closed=Unread{source,pid:clients[index].0.id(),window:0};clients[index].exit();
                assert_eq!(monitor.exited_with(&unreads,|_|panic!("不能依靠其他账号是否存在来清理")),[closed]);
                unreads.retain(|unread|*unread!=closed);
                assert!(monitor.exited_with(&unreads,|_|None).is_empty());
            }
            assert!(monitor.processes.is_empty(),"未读清空后应释放进程句柄");
        }
    }
    #[test]
    fn reminders_clear_when_the_client_exits_before_the_first_check(){
        use crate::app::{Messenger,Unread};
        for source in Messenger::ALL{
            let mut client=ClientProcess::new();
            let unread=Unread{source,pid:client.0.id(),window:0};
            client.exit();drop(client);
            let mut monitor=Runtime::default();
            assert_eq!(monitor.exited(&[unread]),[unread]);
        }
    }
    #[test]
    fn unknown_messenger_accounts_clear_only_after_the_whole_client_exits(){
        use crate::app::{Messenger,Unread};
        for source in Messenger::ALL{
            let unread=Unread::of(source);let mut monitor=Runtime::default();
            assert!(monitor.exited_with(&[unread],|_|Some(vec![100,200])).is_empty());
            assert!(monitor.exited_with(&[unread],|_|Some(vec![200])).is_empty());
            assert!(monitor.exited_with(&[unread],|_|None).is_empty(),"无法确认客户端状态时保留提醒");
            assert_eq!(monitor.exited_with(&[unread],|_|Some(Vec::new())),[unread]);
        }
    }
    #[test]
    fn messenger_reminders_survive_hidden_or_destroyed_windows(){unsafe{
        use crate::app::{Messenger,Unread};
        let mut monitor=Runtime::default();
        for source in Messenger::ALL{
            let window=CreateWindowExW(WS_EX_TOOLWINDOW,w!("STATIC"),w!(""),WS_POPUP,-10000,-10000,10,10,None,None,None,None).unwrap();
            let unread=Unread{source,pid:std::process::id(),window:window.0 as isize};
            let hidden=monitor.exited(&[unread]);DestroyWindow(window).unwrap();
            assert!(hidden.is_empty(),"缩到托盘时应保留未读");
            assert!(monitor.exited(&[unread]).is_empty(),"窗口关闭、进程仍在时应保留未读");
        }
    }}

#[test]
fn closed_account_sources_allocate_no_sampler_or_native_lookup() {
    let mut list=ToastAccounts::default();
    for mask in [0,1 << Messenger::Wechat as u8,1 << Messenger::DingTalk as u8] {
        list.sample_with(mask,|_|panic!("closed QQ must not access paths"),|_,_|panic!("closed QQ adapter must not enumerate any accounts"));
        assert!(list.entries.is_empty());
    }
    let mut calls=0;
    let mask=crate::message_source::Source::Client(Messenger::Qq).bit();
    list.sample_with(mask, |_|vec!["fixture".into()], |id,paths|{calls+=1;assert_eq!(id,Messenger::Qq);assert_eq!(paths,["fixture"]);Some(Vec::new())});
    list.sample_with(mask, |_|panic!("active adapter keeps its existing catalog"), |_,_|{calls+=1;Some(Vec::new())});
    assert_eq!(calls,2);
    list.sample_with(0,|_|panic!("closed adapter drops cached paths"),|_,_|panic!("closing QQ drops the previous sampler"));
    assert!(list.entries.is_empty());
}
