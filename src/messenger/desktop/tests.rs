use super::*;
    use windows::{core::w,Win32::{Foundation::{LRESULT,WPARAM},System::{LibraryLoader::GetModuleHandleW,Threading::GetCurrentProcess}}};
    fn target(client:Messenger,pid:u32,window:isize)->Target{Target{unread:Unread{source:client,pid,window},started:1}}
    #[test]
    fn three_or_more_instances_never_rebind_to_another_or_the_last_instance(){
        for client in Messenger::OFFICE{
            let (a,b,c)=(target(client,100,11),target(client,200,22),target(client,300,33));
            assert_eq!(select_target(client,11,&[a,b,c]),Some(a));
            assert_eq!(select_target(client,22,&[a,b,c]),Some(b));
            assert_eq!(select_target(client,11,&[b,c]),None);
            assert_eq!(select_target(client,11,&[c]),None);
            assert_eq!(select_target(client,11,&[a,Target{unread:Unread{window:44,..a.unread},..a}]),None,"同进程多窗口不能当作唯一账号");
        }
    }
    #[test]
    fn another_instance_exit_does_not_invalidate_the_original_candidate(){
        for client in [Messenger::DingTalk,Messenger::Feishu]{
            let original=target(client,100,11);
            let exited=target(client,200,22);
            let mut queried=Vec::new();
            let snapshot=snapshot_account(100,[exited.unread,original.unread],|pid|{
                queried.push(pid);
                (pid==100).then_some(original.started)
            });
            assert_eq!(snapshot,Some(vec![original]));
            assert_eq!(queried,[100],"另一实例退出时不应查询它的进程元数据");
        }
    }
    #[test]
    fn feishu_in_tray_is_shown_by_feishu_itself(){
        assert_eq!(wake_route(Messenger::Feishu,false,false),WakeRoute::Relaunch,"关到托盘的飞书不能由Jino的小岛直接显示（#181 卡死）");
        assert_eq!(wake_route(Messenger::Feishu,false,true),WakeRoute::Relaunch,"隐藏优先于残留的最小化标志");
        assert_eq!(wake_route(Messenger::Feishu,true,true),WakeRoute::Restore,"最小化的飞书照常还原");
        assert_eq!(wake_route(Messenger::Feishu,true,false),WakeRoute::Focus);
        for client in [Messenger::DingTalk,Messenger::WeCom] {assert_eq!(wake_route(client,false,false),WakeRoute::Show,"其他客户端未验证，保持原做法");}
    }
    #[test]
    fn a_queued_window_restore_waits_for_foreground_confirmation(){
        assert_eq!(finish_open(Some(true),||false),Ok(()),"恢复请求已进入窗口队列，应继续等原窗口切到前台");
        assert_eq!(finish_open(Some(false),||panic!("恢复请求被拒后无需再尝试置前")),Err(OpenError::Unavailable));
        assert_eq!(finish_open(None,||false),Err(OpenError::Unavailable),"仅置前的请求被拒后没有待确认的恢复操作");
    }
    #[test]
    fn feishu_rebuilt_during_relaunch_waits_for_the_same_accounts_visible_main_window(){unsafe{
        unsafe extern "system" fn proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{DefWindowProcW(h,m,w,l)}
        let instance=GetModuleHandleW(None).unwrap().into();
        let class=w!("Chrome_WidgetWin_1");
        RegisterClassW(&WNDCLASSW{lpfnWndProc:Some(proc),hInstance:instance,lpszClassName:class,..Default::default()});
        let create=|title|CreateWindowExW(WINDOW_EX_STYLE(0),class,title,WS_OVERLAPPEDWINDOW,-10000,-10000,500,500,None,None,instance,None).unwrap();
        let hidden=create(w!("飞书"));
        let original=Target{unread:Unread{source:Messenger::Feishu,pid:std::process::id(),window:hidden.0 as isize},
            started:process_started(GetCurrentProcess()).unwrap()};
        let paths=[normalized(&std::env::current_exe().unwrap().to_string_lossy())];
        assert_eq!(visible_relaunched_target(original,&paths),None);
        DestroyWindow(hidden).unwrap();
        assert_eq!(visible_relaunched_target(original,&paths),None,"新主窗口尚未创建时应继续等待");
        let helper=create(w!("独立会话"));
        let _=ShowWindow(helper,SW_SHOWNOACTIVATE);
        let unrelated=visible_relaunched_target(original,&paths);
        DestroyWindow(helper).unwrap();
        assert_eq!(unrelated,None,"同进程的独立窗口不能接管这次唤起");
        let replacement=create(w!("飞书"));
        assert_eq!(visible_relaunched_target(original,&paths),None,"新窗口隐藏时应继续等待");
        let _=ShowWindow(replacement,SW_SHOWNOACTIVATE);
        let shown=visible_relaunched_target(original,&paths);
        DestroyWindow(replacement).unwrap();
        assert_eq!(shown,Some(Target{unread:Unread{window:replacement.0 as isize,..original.unread},..original}));
    }}
    /// 本机实测：先把飞书关到托盘，再运行 `cargo test live_feishu -- --ignored`，走Jino的小岛点提醒时的同一条唤起路径。
    #[test]
    #[ignore="需要本机飞书已登录并关到托盘"]
    fn live_feishu_tray_window_is_shown_by_feishu(){unsafe{
        let paths=client_paths(Messenger::Feishu);
        let accounts:Vec<_>=client_processes(Messenger::Feishu).expect("应找到飞书进程").into_iter()
            .filter_map(|pid|candidates(Messenger::Feishu,pid)).flatten().collect();
        let [target]=accounts.as_slice() else{panic!("应只有一个飞书主窗口：{}",accounts.len())};
        let window=HWND(target.unread.window as *mut _);
        assert!(!IsWindowVisible(window).as_bool(),"请先把飞书关到托盘");
        crate::messenger::windows::take_wake_steps();
        let result=open(*target,&paths,true);
        let steps=crate::messenger::windows::take_wake_steps();
        eprintln!("{steps:?}");
        assert_eq!(result,Ok(*target));
        let until=std::time::Instant::now()+std::time::Duration::from_secs(4);
        while GetForegroundWindow()!=window && std::time::Instant::now()<until{
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(GetForegroundWindow(),window,"应将原飞书主窗口切到前台");
        assert!(IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool());
        assert!(steps.iter().any(|s|s.contains("由客户端自己显示")));
    }}
    #[test]
    fn main_window_rules_exclude_login_popups_and_cross_client_windows(){
        let frame=WS_OVERLAPPEDWINDOW.0;
        assert!(main_frame(Messenger::WeCom,"WeWorkWindow",WS_POPUP.0,0));
        assert!(main_frame(Messenger::Feishu,"Chrome_WidgetWin_1",frame,0));
        assert!(main_frame(Messenger::DingTalk,"Qt51511QWindowIcon",frame,0));
        assert!(main_frame(Messenger::DingTalk,"StandardFrame_DingTalk",0x360f0000,0x100),"支持实际日志中的已登录钉钉主窗口和最小化状态");
        for client in Messenger::OFFICE{
            assert!(!main_frame(client,"WeChatLogin",frame,0));
            assert!(!main_frame(client,"Chrome_WidgetWin_0",frame,0));
            assert!(!main_frame(client,"PerryShadowWnd",frame,0));
        }
        assert!(!main_frame(Messenger::Feishu,"Chrome_WidgetWin_1",WS_POPUP.0,0));
        assert!(!main_frame(Messenger::DingTalk,"Qt51511QWindowIcon",0x96020000,0));
        assert!(!main_frame(Messenger::DingTalk,"StandardFrame_DingTalk",WS_POPUP.0,0));
        assert!(!main_frame(Messenger::DingTalk,"StandardFrame_DingTalk",frame,WS_EX_TOOLWINDOW.0));
        assert!(!main_frame(Messenger::DingTalk,"StandardFrame_DingTalk",frame|WS_CHILD.0,0));
        assert!(!main_frame(Messenger::Feishu,"StandardFrame_DingTalk",frame,0));
        assert!(!main_frame(Messenger::WeCom,"WeWorkWindow",WS_POPUP.0,WS_EX_TOOLWINDOW.0));
    }
    #[test]
    fn synthetic_native_windows_keep_original_handles_and_reject_ambiguity(){unsafe{
        unsafe extern "system" fn proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{DefWindowProcW(h,m,w,l)}
        let instance=GetModuleHandleW(None).unwrap().into();let pid=std::process::id();
        let paths=[normalized(&std::env::current_exe().unwrap().to_string_lossy())];
        let started=process_started(GetCurrentProcess()).unwrap();
        for (client,class) in [(Messenger::WeCom,w!("WeWorkWindow")),(Messenger::Feishu,w!("Chrome_WidgetWin_1")),(Messenger::DingTalk,w!("Qt51511QWindowIcon")),(Messenger::DingTalk,w!("StandardFrame_DingTalk"))]{
            RegisterClassW(&WNDCLASSW{lpfnWndProc:Some(proc),hInstance:instance,lpszClassName:class,..Default::default()});
            let create=||CreateWindowExW(WINDOW_EX_STYLE(0),class,w!("Daozai synthetic client"),WS_OVERLAPPEDWINDOW,-10000,-10000,400,500,None,None,instance,None).unwrap();
            let first=create();let original=Target{unread:Unread{source:client,pid,window:first.0 as isize},started};
            assert!(ready_with_paths(original,&paths),"唯一原窗口必须可识别");
            assert_eq!(flash_target(client,first,&paths),Some(original.unread));
            let helper=CreateWindowExW(WS_EX_TOOLWINDOW,w!("STATIC"),w!(""),WS_POPUP,-10000,-10000,400,500,None,None,instance,None).unwrap();
            let ambiguous=flash_target(client,helper,&paths);DestroyWindow(helper).unwrap();
            assert_eq!(ambiguous,Some(Unread::of(client)),"同进程但没有窗口归属关系的辅助窗口不能借用仅剩的主窗口");
            let owned=CreateWindowExW(WS_EX_TOOLWINDOW,w!("STATIC"),w!(""),WS_POPUP,-10000,-10000,400,500,first,None,instance,None).unwrap();
            let bound=flash_target(client,owned,&paths);DestroyWindow(owned).unwrap();
            assert_eq!(bound,Some(original.unread),"窗口明确属于原主窗口时可以识别");
            let second=create();
            assert!(!ready_with_paths(original,&paths),"同进程新增主窗口后不得继续按进程猜账号");
            assert_eq!(flash_target(client,first,&paths),Some(Unread::of(client)));
            DestroyWindow(first).unwrap();
            assert!(!ready_with_paths(original,&paths),"不能换成仍存活的其他窗口");
            if client==Messenger::Feishu || client==Messenger::DingTalk && class_name(second)!=DINGTALK_FRAME {
                assert_eq!(rebuild_target(original,&paths),None,"没有主窗口特征的独立窗口不能作为重建窗口");
            }
            assert_eq!(open(original,&paths,true),Err(OpenError::Unavailable));
            assert!(!IsWindowVisible(second).as_bool(),"不能打开其他窗口");
            DestroyWindow(second).unwrap();
        }
        // 不足主窗口尺寸的 StandardFrame 不应挡住同进程真正的 Qt 主窗口。
        let small=CreateWindowExW(WINDOW_EX_STYLE(0x100),w!("StandardFrame_DingTalk"),w!(""),WINDOW_STYLE(0x060f0000),-10000,-10000,220,220,None,None,instance,None).unwrap();
        let qt=CreateWindowExW(WINDOW_EX_STYLE(0x100),w!("Qt51511QWindowIcon"),w!(""),WINDOW_STYLE(0x860f0000),-10000,-10000,1200,800,None,None,instance,None).unwrap();
        let original=Target{unread:Unread{source:Messenger::DingTalk,pid,window:qt.0 as isize},started};
        let _=ShowWindow(small,SW_SHOWMINNOACTIVE);
        assert!(IsIconic(small).as_bool());
        assert!(!main_window(small,Messenger::DingTalk));
        assert_eq!(flash_target(Messenger::DingTalk,qt,&paths),Some(original.unread));
        assert!(ready_with_paths(original,&paths));
        let new_main=CreateWindowExW(WINDOW_EX_STYLE(0x100),w!("Qt51511QWindowIcon"),w!(""),WINDOW_STYLE(0x860f0000),-10000,-10000,1200,800,None,None,instance,None).unwrap();
        assert_eq!(rebuild_target(original,&paths),None,"原窗口存活时不能重绑");
        DestroyWindow(qt).unwrap();
        let rebuilt=Target{unread:Unread{window:new_main.0 as isize,..original.unread},..original};
        assert_eq!(rebuild_target(original,&paths),Some(rebuilt),"原窗口销毁后允许同一进程中唯一可信的新主窗口");
        assert_eq!(rebuild_target(Target{started:started.wrapping_add(1),..original},&paths),None,"禁止重绑到复用 PID 的新进程");
        DestroyWindow(small).unwrap();DestroyWindow(new_main).unwrap();
        // 用户诊断包里钉钉 9.0.5 的窗口组合：一个 StandardFrame_DingTalk 主窗口和三个隐藏的 Qt 对话框。
        // 主窗口最小化到任务栏和隐藏到托盘时，都必须对应到原进程。
        for (state,frame_style) in [("最小化",0x260f0000u32),("隐藏到托盘",0x060f0000)]{
            let frame=CreateWindowExW(WINDOW_EX_STYLE(0x100),w!("StandardFrame_DingTalk"),w!("Daozai synthetic client"),WINDOW_STYLE(frame_style),-10000,-10000,1200,800,None,None,instance,None).unwrap();
            let dialogs=[0;3].map(|_|CreateWindowExW(WINDOW_EX_STYLE(0x100),w!("Qt51511QWindowIcon"),w!(""),WINDOW_STYLE(0x86cf0000),-10000,-10000,655,517,None,None,instance,None).unwrap());
            let original=Target{unread:Unread{source:Messenger::DingTalk,pid,window:frame.0 as isize},started};
            assert!(dialogs.iter().all(|dialog|!main_window(*dialog,Messenger::DingTalk)),"{state}：隐藏的 Qt 对话框不能算主窗口");
            assert!(ready_with_paths(original,&paths),"{state}：主窗口必须可识别");
            assert_eq!(flash_target(Messenger::DingTalk,frame,&paths),Some(original.unread),"{state}：闪动必须对应到原进程");
            DestroyWindow(frame).unwrap();
            assert!(dialogs.iter().all(|dialog|main_window(*dialog,Messenger::DingTalk)),"没有新版主窗口时仍按旧版 Qt 主窗口识别");
            assert_eq!(flash_target(Messenger::DingTalk,dialogs[0],&paths),Some(Unread::of(Messenger::DingTalk)),"旧版多个 Qt 主窗口仍不能猜账号");
            for dialog in dialogs{DestroyWindow(dialog).unwrap();}
        }
        // 钉钉 9.x 的无标题栏 Qt 主窗口与同进程普通 Qt 窗口可同时最小化。
        let auxiliary=CreateWindowExW(WINDOW_EX_STYLE(0x100),w!("Qt51511QWindowIcon"),w!(""),WINDOW_STYLE(0x06c70000),-10000,-10000,655,517,None,None,instance,None).unwrap();
        let _=ShowWindow(auxiliary,SW_SHOWMINNOACTIVE);
        assert!(IsWindowVisible(auxiliary).as_bool() && IsIconic(auxiliary).as_bool());
        assert!(window_sized(auxiliary),"辅助窗口的恢复尺寸达到主窗口下限");
        for (state,main_style) in [("显示",0x960f0000u32),("最小化",0xb60f0000),("关到托盘",0x860f0000)]{
            let main=CreateWindowExW(WINDOW_EX_STYLE(0x100),w!("Qt51511QWindowIcon"),w!("Daozai synthetic client"),WINDOW_STYLE(main_style),-10000,-10000,1200,800,None,None,instance,None).unwrap();
            let dialogs=[0;3].map(|_|CreateWindowExW(WINDOW_EX_STYLE(0x100),w!("Qt51511QWindowIcon"),w!(""),WINDOW_STYLE(0x86cf0000),-10000,-10000,655,517,None,None,instance,None).unwrap());
            let original=Target{unread:Unread{source:Messenger::DingTalk,pid,window:main.0 as isize},started};
            assert_eq!(flash_target(Messenger::DingTalk,main,&paths),Some(original.unread),"{state}：闪动必须对应到原主窗口");
            assert!(ready_with_paths(original,&paths),"{state}：点击时仍能确认原主窗口");
            assert_eq!(flash_target(Messenger::DingTalk,dialogs[0],&paths),Some(Unread::of(Messenger::DingTalk)),"{state}：无归属关系的对话框不能代替主窗口");
            assert_eq!(flash_target(Messenger::DingTalk,auxiliary,&paths),Some(Unread::of(Messenger::DingTalk)),"{state}：最小化的辅助窗口不能代替主窗口");
            let log=describe_process_windows(Messenger::DingTalk,pid);
            assert!(log.contains("Qt51511QWindowIcon") && log.contains("655×517") && !log.contains("Daozai"),"{state}：诊断只记类名和尺寸，不记标题：{log}");
            DestroyWindow(main).unwrap();for dialog in dialogs{DestroyWindow(dialog).unwrap();}
        }
        let old=Target{unread:Unread{source:Messenger::DingTalk,pid,window:auxiliary.0 as isize},started};
        assert_eq!(flash_target(Messenger::DingTalk,auxiliary,&paths),Some(old.unread),"只有普通 Qt 主窗口的旧版仍可识别");
        assert!(ready_with_paths(old,&paths));
        DestroyWindow(auxiliary).unwrap();
        // 两个同类的 Qt 主窗口不能凭闪动猜账号，包括一个无标题栏主窗口隐藏的情况。
        for styles in [[0x16cf0000;2],[0x860f0000;2],[0x960f0000,0x860f0000]]{
            let pair=styles.map(|style|CreateWindowExW(WINDOW_EX_STYLE(0x100),w!("Qt51511QWindowIcon"),w!(""),WINDOW_STYLE(style),-10000,-10000,1200,800,None,None,instance,None).unwrap());
            assert_eq!(flash_target(Messenger::DingTalk,pair[0],&paths),Some(Unread::of(Messenger::DingTalk)));
            for window in pair{DestroyWindow(window).unwrap();}
        }
        // 本机飞书 8.6 实测：主窗口标题「飞书」，「在独立窗口打开」的会话窗口与它同进程、同类名、同样式，标题是会话名。
        // 主窗口正常显示和关到托盘（隐藏）两种状态都要能对应到原进程，独立窗口闪动归到主窗口。
        for (state,main_style) in [("显示",0x16cf0000u32),("关到托盘",0x06cf0000)]{
            let frame=|title,style|CreateWindowExW(WINDOW_EX_STYLE(0x00200100),w!("Chrome_WidgetWin_1"),title,WINDOW_STYLE(style),-10000,-10000,1200,800,None,None,instance,None).unwrap();
            let main=frame(w!("飞书"),main_style);let chat=frame(w!("少爷"),0x16cf0000);
            let original=Target{unread:Unread{source:Messenger::Feishu,pid,window:main.0 as isize},started};
            assert!(!main_window(chat,Messenger::Feishu),"{state}：独立会话窗口不能算第二个主窗口");
            assert!(ready_with_paths(original,&paths),"{state}：有独立会话窗口时主窗口仍可识别");
            assert_eq!(flash_target(Messenger::Feishu,main,&paths),Some(original.unread),"{state}：主窗口闪动对应原进程");
            assert_eq!(flash_target(Messenger::Feishu,chat,&paths),Some(original.unread),"{state}：独立会话窗口闪动归到同进程主窗口");
            let lookalike=frame(w!("Feishu"),0x16cf0000);
            assert_eq!(flash_target(Messenger::Feishu,chat,&paths),Some(Unread::of(Messenger::Feishu)),"{state}：两个窗口都像主窗口时不猜");
            DestroyWindow(lookalike).unwrap();DestroyWindow(main).unwrap();
            assert!(main_window(chat,Messenger::Feishu),"{state}：找不到主窗口时沿用原规则");
            DestroyWindow(chat).unwrap();
        }
        // 同名小窗与主窗口最小化后的系统矩形相似，应以恢复尺寸区分。
        let create=|title,width,height|CreateWindowExW(WINDOW_EX_STYLE(0),w!("Chrome_WidgetWin_1"),title,WS_OVERLAPPEDWINDOW,-10000,-10000,width,height,None,None,instance,None).unwrap();
        let main=create(w!("飞书"),998,726);
        let small=create(w!("Feishu"),220,220);
        let chat=create(w!("独立会话"),400,500);
        for window in [main,small]{
            let _=ShowWindow(window,SW_SHOWMINNOACTIVE);
            assert!(IsIconic(window).as_bool(),"测试窗口必须进入最小化状态");
        }
        let original=Target{unread:Unread{source:Messenger::Feishu,pid,window:main.0 as isize},started};
        assert!(!main_window(small,Messenger::Feishu),"真正的小窗最小化后仍应被排除");
        assert!(ready_with_paths(original,&paths),"正常的主窗口最小化后仍可识别");
        assert_eq!(flash_target(Messenger::Feishu,main,&paths),Some(original.unread));
        assert_eq!(flash_target(Messenger::Feishu,chat,&paths),Some(original.unread),"同名小窗不影响独立会话的归属");
        assert_eq!(flash_target(Messenger::Feishu,small,&paths),Some(Unread::of(Messenger::Feishu)),"同名小窗闪动不应借用主窗口");
        for window in [chat,small,main]{DestroyWindow(window).unwrap();}
    }}
    #[test]
    fn hidden_helpers_are_never_shown(){unsafe{
        let paths=[normalized(&std::env::current_exe().unwrap().to_string_lossy())];
        let window=CreateWindowExW(WS_EX_TOOLWINDOW,w!("STATIC"),w!(""),WS_POPUP,-10000,-10000,400,500,None,None,None,None).unwrap();
        for source in Messenger::OFFICE{
            assert_eq!(open(target(source,std::process::id(),window.0 as isize),&paths,true),Err(OpenError::Unavailable));
            assert!(!IsWindowVisible(window).as_bool());
        }
        DestroyWindow(window).unwrap();
    }}

#[test]
fn selects_primary_app_frames_without_opening_desktop_windows() {
    let style=(WS_POPUP|WS_SYSMENU|WS_THICKFRAME|WS_MINIMIZEBOX|WS_MAXIMIZEBOX).0;
    assert!(rank(Messenger::DingTalk,DINGTALK_FRAME,style,false,false)>rank(Messenger::DingTalk,"QtQWindowIcon",style,true,false));
    assert!(rank(Messenger::DingTalk,"QtQWindowIcon",style,false,false)>rank(Messenger::DingTalk,"QtQWindowIcon",WS_CAPTION.0,true,false));
    assert!(rank(Messenger::Feishu,"Chrome_WidgetWin_1",0,false,true)>rank(Messenger::Feishu,"Chrome_WidgetWin_1",0,true,false));
}
