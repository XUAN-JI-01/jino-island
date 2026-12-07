use super::*;
    #[test]
    fn all_taskbar_clients_first_flash_after_minimizing_a_viewed_account_is_not_swallowed(){unsafe{
        use crate::messenger::Messenger;
        use windows::Win32::System::{LibraryLoader::GetModuleHandleW,Threading::GetCurrentProcess};
        unsafe extern "system" fn proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{DefWindowProcW(h,m,w,l)}
        let instance=GetModuleHandleW(None).unwrap().into();let pid=std::process::id();
        let started=process_started(GetCurrentProcess()).unwrap();
        for (source,class) in [(Messenger::Wechat,w!("WeChatMainWndForPC")),(Messenger::WeCom,w!("WeWorkWindow")),(Messenger::Feishu,w!("Chrome_WidgetWin_1")),(Messenger::DingTalk,w!("Qt51511QWindowIcon")),(Messenger::DingTalk,w!("StandardFrame_DingTalk"))]{
            RegisterClassW(&WNDCLASSW{lpfnWndProc:Some(proc),hInstance:instance,lpszClassName:class,..Default::default()});
            let window=CreateWindowExW(WINDOW_EX_STYLE(0),class,w!("Daozai synthetic client"),WS_OVERLAPPEDWINDOW,-10000,-10000,400,500,None,None,instance,None).unwrap();
            let hwnd=CreateWindowExW(WS_EX_TOOLWINDOW,w!("STATIC"),w!(""),WS_POPUP,0,0,0,0,None,None,None,None).unwrap();
            let message=RegisterWindowMessageW(w!("SHELLHOOK"));
            let state=Box::new(RefCell::new(State{message,taskbar_created:RegisterWindowMessageW(w!("TaskbarCreated")),source,registered:true,paths:vec![normalized(&std::env::current_exe().unwrap().to_string_lossy())],burst:Vec::new(),pending:Vec::new(),ctx:Default::default()}));
            SetWindowSubclass(hwnd,Some(subclass),SUBCLASS_ID,(&*state as *const RefCell<State>)as usize).ok().unwrap();
            let listener=Listener{hwnd,state};
            listener.forget(pid);
            // 只向本测试的监听窗口模拟事件；隐藏的合成主窗口代表已从前台收起。
            SendMessageW(hwnd,message,WPARAM(FLASH),LPARAM(window.0 as isize));let first=listener.take();
            SendMessageW(hwnd,message,WPARAM(FLASH),LPARAM(window.0 as isize));let repeated=listener.take();
            DestroyWindow(window).unwrap();drop(listener);
            let expected=TaskbarNotice{pid,window:window.0 as isize,started:(source!=Messenger::Wechat).then_some(started)};
            assert_eq!(first,[expected],"{} 收起后的第一轮消息不能被查看后的宽限期吞掉",source.name());
            assert!(repeated.is_empty(),"同一轮持续闪动仍只提醒一次");
        }
    }}
    #[test]
    fn office_shell_events_preserve_unknown_instances_until_a_new_unambiguous_event(){unsafe{
        use crate::messenger::Messenger;
        use windows::Win32::System::{LibraryLoader::GetModuleHandleW,Threading::GetCurrentProcess};
        unsafe extern "system" fn proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{DefWindowProcW(h,m,w,l)}
        let instance=GetModuleHandleW(None).unwrap().into();let pid=std::process::id();
        let started=process_started(GetCurrentProcess()).unwrap();
        for (source,class) in [(Messenger::WeCom,w!("WeWorkWindow")),(Messenger::Feishu,w!("Chrome_WidgetWin_1")),(Messenger::DingTalk,w!("Qt51511QWindowIcon"))]{
            RegisterClassW(&WNDCLASSW{lpfnWndProc:Some(proc),hInstance:instance,lpszClassName:class,..Default::default()});
            let create=||CreateWindowExW(WINDOW_EX_STYLE(0),class,w!("Daozai synthetic client"),WS_OVERLAPPEDWINDOW,-10000,-10000,400,500,None,None,instance,None).unwrap();
            let hwnd=CreateWindowExW(WS_EX_TOOLWINDOW,w!("STATIC"),w!(""),WS_POPUP,0,0,0,0,None,None,None,None).unwrap();
            let message=RegisterWindowMessageW(w!("SHELLHOOK"));
            let state=Box::new(RefCell::new(State{message,taskbar_created:RegisterWindowMessageW(w!("TaskbarCreated")),source,registered:true,paths:vec![normalized(&std::env::current_exe().unwrap().to_string_lossy())],burst:Vec::new(),pending:Vec::new(),ctx:Default::default()}));
            SetWindowSubclass(hwnd,Some(subclass),SUBCLASS_ID,(&*state as *const RefCell<State>)as usize).ok().unwrap();
            let listener=Listener{hwnd,state};
            // 模拟消息只发给本测试自己的监听窗口，不发送给任何真实客户端。
            if source==Messenger::DingTalk{
                for (width,height) in [(600,798),(451,599)]{
                    let login=CreateWindowExW(WINDOW_EX_STYLE(0),class,w!(""),WINDOW_STYLE(0x86020000),-10000,-10000,width,height,None,None,instance,None).unwrap();
                    let _=ShowWindow(login,SW_SHOWNOACTIVATE);
                    SendMessageW(hwnd,message,WPARAM(FLASH),LPARAM(login.0 as isize));
                    DestroyWindow(login).unwrap();
                    assert!(listener.take().is_empty(),"扫码登录窗口的闪动不应产生未读提醒");
                }
            }
            let (first,second)=(create(),create());
            SendMessageW(hwnd,message,WPARAM(FLASH),LPARAM(first.0 as isize));
            assert_eq!(listener.take(),[TaskbarNotice{pid:0,window:0,started:None}]);
            SendMessageW(hwnd,message,WPARAM(FLASH),LPARAM(first.0 as isize));assert!(listener.take().is_empty());
            listener.forget(0);DestroyWindow(second).unwrap();
            SendMessageW(hwnd,message,WPARAM(FLASH),LPARAM(first.0 as isize));
            assert_eq!(listener.take(),[TaskbarNotice{pid,window:first.0 as isize,started:Some(started)}],"只能让新的确定事件产生带原进程代际的提醒");
            DestroyWindow(first).unwrap();drop(listener);
        }
    }}
    use crate::messenger::windows::open_unread_with_paths;
    #[test]
    fn wechat_shortcut_requires_one_tray_window_owned_by_the_notified_account(){
        use crate::app::Messenger;
        let unread=Unread{source:Messenger::Wechat,pid:10,window:0};
        let host=(10,HWND::default());
        let other=(20,HWND::default());
        assert!(single_shortcut_account(unread,&[host]));
        assert!(!single_shortcut_account(unread,&[]));
        assert!(!single_shortcut_account(unread,&[other]));
        assert!(!single_shortcut_account(unread,&[host,other]));
        assert!(!single_shortcut_account(unread,&[host,host]));
        assert!(!single_shortcut_account(Unread::of(Messenger::Wechat),&[host]));
        assert!(!single_shortcut_account(Unread{source:Messenger::Qq,..unread},&[host]));
    }
    #[test]
    fn wechat_shortcut_presses_the_combination_and_releases_it_in_reverse(){
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        let key=VIRTUAL_KEY(u16::from(b'W'));
        let events=shortcut_inputs(WechatWakeShortcut{modifiers:WechatWakeShortcut::CTRL|WechatWakeShortcut::ALT,key:key.0});
        let events:Vec<_>=events.iter().map(|event|unsafe{(event.Anonymous.ki.wVk,event.Anonymous.ki.dwFlags)}).collect();
        let down=KEYBD_EVENT_FLAGS(0);
        let up=KEYEVENTF_KEYUP;
        assert_eq!(events,[(VK_CONTROL,down),(VK_MENU,down),(key,down),(key,up),(VK_MENU,up),(VK_CONTROL,up)]);
    }
    #[test]
    fn clicking_wechat_flash_never_shows_hidden_helper(){unsafe{
        let window=CreateWindowExW(WS_EX_TOOLWINDOW,w!("STATIC"),w!(""),WS_POPUP,0,0,0,0,None,None,None,None).unwrap();
        let paths=[normalized(&std::env::current_exe().unwrap().to_string_lossy())];
        let unread=crate::app::Unread{source:crate::app::Messenger::Wechat,pid:std::process::id(),window:window.0 as isize};
        let result=open_unread_with_paths(unread,&paths);
        let visible=IsWindowVisible(window).as_bool();
        DestroyWindow(window).unwrap();
        assert!(!visible && result.is_err(),"点击提醒不应显示隐藏的辅助窗口");
    }}
    #[test]
    fn clicking_wechat_flash_never_shows_hidden_qt_frame(){unsafe{
        // 复现 v0.6.60 白屏：微信 4 隐藏的 Qt 窗口带系统菜单 / 最小化按钮，过去会被 SW_SHOW 显示出来。
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        unsafe extern "system" fn proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{DefWindowProcW(h,m,w,l)}
        let instance=GetModuleHandleW(None).unwrap().into();
        let class=WNDCLASSW{lpfnWndProc:Some(proc),hInstance:instance,lpszClassName:w!("Qt51514QWindowIcon"),..Default::default()};
        RegisterClassW(&class);
        let style=WINDOW_STYLE(0xC60B0000 & !WS_CHILD.0);
        let window=CreateWindowExW(WINDOW_EX_STYLE(0),w!("Qt51514QWindowIcon"),w!("Weixin"),style,0,0,300,200,None,None,instance,None).unwrap();
        let paths=[normalized(&std::env::current_exe().unwrap().to_string_lossy())];
        let pid=std::process::id();
        let flashed=open_unread_with_paths(crate::app::Unread{source:crate::app::Messenger::Wechat,pid,window:window.0 as isize},&paths);
        let unknown=open_unread_with_paths(crate::app::Unread{source:crate::app::Messenger::Wechat,pid:0,window:window.0 as isize},&paths);
        let visible=IsWindowVisible(window).as_bool();
        DestroyWindow(window).unwrap();
        assert!(!visible,"隐藏的微信窗口不得被显示");
        assert!(flashed.is_err() && unknown.is_err());
    }}
    #[test]
    #[ignore="需要本机已启动的微信；会把微信主窗口切到前台"]
    fn local_wechat_hidden_windows_stay_hidden_when_opened(){unsafe{
        use windows::Win32::Foundation::BOOL;
        unsafe extern "system" fn collect(hwnd:HWND,data:LPARAM)->BOOL{
            let (paths,out)=&mut *(data.0 as *mut (Vec<String>,Vec<(HWND,bool)>));
            if matches(hwnd,paths){out.push((hwnd,IsWindowVisible(hwnd).as_bool()));}
            true.into()
        }
        let mut found=(installed_paths(),Vec::new());
        let _=EnumWindows(Some(collect),LPARAM((&mut found as *mut (Vec<String>,Vec<(HWND,bool)>)) as isize));
        assert!(!found.1.is_empty(),"本机没有微信窗口");
        for &(hwnd,_) in &found.1 {
            let unread=crate::app::Unread{source:crate::app::Messenger::Wechat,pid:window_pid(hwnd),window:hwnd.0 as isize};
            let result=open_unread_with_paths(unread,&found.0);
            std::thread::sleep(Duration::from_millis(300));
            for &(other,was_visible) in &found.1 {
                assert!(was_visible || !IsWindowVisible(other).as_bool(),"隐藏窗口 {other:?} 被显示（目标 {hwnd:?}，结果 {result:?}）");
            }
            println!("目标 {hwnd:?} 可见={} → {result:?}",found.1.iter().any(|(h,v)|*h==hwnd && *v));
        }
    }}
    #[test]
    fn tray_button_names_identify_wechat_only(){
        for name in ["微信","微信 - 2 条新消息","WeChat","Weixin\n有新消息"] {assert!(wechat_tray_name(name),"{name}");}
        for name in ["微信输入法","任务栏输入指示 单击右键查看微信输入法设置","企业微信","QQ: 12345",""] {assert!(!wechat_tray_name(name),"{name}");}
    }
    #[test]
    fn dual_open_flashes_map_to_their_own_tray(){
        use std::collections::HashMap;
        // 两个账号：主号 100（子进程 101、102），备用号 200（子进程 201），都由启动器 50 拉起。
        let parents:HashMap<u32,u32>=[(100,50),(101,100),(102,101),(200,50),(201,200),(50,4)].into_iter().collect();
        let hosts=[100,200];
        assert_eq!(account_tray_pid(100,&hosts,&parents),Some(100));
        assert_eq!(account_tray_pid(102,&hosts,&parents),Some(100),"主号子进程的闪动对应主号托盘");
        assert_eq!(account_tray_pid(201,&hosts,&parents),Some(200),"备用号子进程的闪动对应备用号托盘");
        assert_eq!(account_tray_pid(50,&hosts,&parents),None,"启动器下有两个账号时分不清，不得猜");
        assert_eq!(account_tray_pid(0,&hosts,&parents),None);
        // 备用号由主号拉起：备用号子进程取最近的祖先，不串到主号。
        let nested:HashMap<u32,u32>=[(100,50),(200,100),(201,200)].into_iter().collect();
        assert_eq!(account_tray_pid(201,&hosts,&nested),Some(200));
        // 托盘在闪动进程的子进程里（只有一个时才用）。
        assert_eq!(account_tray_pid(100,&[300],&[(300,100)].into_iter().collect()),Some(300));
        // 父进程表里有环也不会卡住。
        let cycle:HashMap<u32,u32>=[(1,2),(2,1)].into_iter().collect();
        assert_eq!(account_tray_pid(1,&[9],&cycle),None);
    }
    #[test]
    fn multi_account_tray_requires_one_to_one_evidence(){
        use windows::Win32::Foundation::RECT;
        let rect=|x|RECT{left:x,top:0,right:x+20,bottom:20};
        for n in 1..=5{
            let buttons=(0..n).map(|i|rect(i*24)).collect::<Vec<_>>();
            for target in 0..buttons.len(){
                let others=buttons.iter().enumerate().filter(|(i,_)|*i!=target).map(|(_,r)|Some(*r)).collect::<Vec<_>>();
                assert_eq!(remaining_tray_button(&buttons,&others),Some(target));
                if !others.is_empty(){let mut missing=others.clone();missing[0]=None;assert_eq!(remaining_tray_button(&buttons,&missing),None);}
            }
        }
        assert_eq!(remaining_tray_button(&[rect(0),rect(24),rect(48)],&[Some(rect(0)),Some(rect(0))]),None);
        let parents=[(101,100),(201,200),(301,300),(401,400),(100,50),(200,100),(300,50),(400,50)].into_iter().collect();
        for owner in [100,200,300,400]{assert_eq!(account_tray_pid(owner+1,&[100,200,300,400],&parents),Some(owner));}
        assert_eq!(account_tray_pid(50,&[100,200,300,400],&parents),None);
    }
    #[test]
    fn offscreen_wechat_frame_is_not_treated_as_open(){unsafe{
        // 复现双开主号：有一个「可见」但不在任何显示器上的微信窗口，过去会被当成主窗口「切换」过去，用户什么也看不到。
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        unsafe extern "system" fn proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{DefWindowProcW(h,m,w,l)}
        let instance=GetModuleHandleW(None).unwrap().into();
        let class=WNDCLASSW{lpfnWndProc:Some(proc),hInstance:instance,lpszClassName:w!("Qt51514QWindowIcon"),..Default::default()};
        RegisterClassW(&class);
        let style=WS_POPUP|WS_SYSMENU|WS_MINIMIZEBOX|WS_CAPTION;
        let window=CreateWindowExW(WINDOW_EX_STYLE(0),w!("Qt51514QWindowIcon"),w!("Weixin"),style,-30000,-30000,900,700,None,None,instance,None).unwrap();
        let _=ShowWindow(window,SW_SHOWNOACTIVATE);
        let paths=[normalized(&std::env::current_exe().unwrap().to_string_lossy())];
        let pid=std::process::id();
        let qualifies=visible_main_frame(window,crate::app::Messenger::Wechat);
        let usable=usable_main_frame(window,crate::app::Messenger::Wechat);
        let found=visible_main_window_of(pid,crate::app::Messenger::Wechat,&paths);
        let result=open_unread_with_paths(crate::app::Unread{source:crate::app::Messenger::Wechat,pid,window:window.0 as isize},&paths);
        DestroyWindow(window).unwrap();
        assert!(qualifies,"测试窗口应当像微信主窗口");
        assert!(!usable && found.is_none(),"屏幕外的窗口不算用户看得到的主窗口");
        assert!(result.is_err(),"不得假装切换成功");
    }}
    #[test]
    fn process_tree_is_read_from_the_system(){
        let parents=parent_processes();
        assert!(parents.contains_key(&std::process::id()));
        assert!(!ancestors(std::process::id(),&parents).is_empty(),"测试进程应有父进程");
    }
    struct TrayFixture {window:HWND,thread:Option<std::thread::JoinHandle<()>>,clicks:std::sync::Arc<std::sync::atomic::AtomicUsize>}
    impl TrayFixture {
        fn new(legacy:bool,buttons:&[(&str,bool,bool)])->Self{
            use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
            let buttons=buttons.iter().map(|(name,enabled,visible)|(name.to_string(),*enabled,*visible)).collect::<Vec<_>>();
            let clicks=Arc::new(AtomicUsize::new(0));let received=clicks.clone();
            let (tx,rx)=std::sync::mpsc::channel();
            let thread=std::thread::spawn(move||unsafe{
                use windows::Win32::{Foundation::COLORREF,System::LibraryLoader::GetModuleHandleW,UI::Input::KeyboardAndMouse::EnableWindow};
                unsafe extern "system" fn proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{
                    if m==WM_COMMAND {
                        let clicks=GetWindowLongPtrW(h,GWLP_USERDATA) as *const AtomicUsize;
                        if !clicks.is_null(){(*clicks).fetch_add(1,Ordering::SeqCst);}
                    }
                    if m==WM_DESTROY{PostQuitMessage(0);}
                    DefWindowProcW(h,m,w,l)
                }
                unsafe extern "system" fn child_proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{DefWindowProcW(h,m,w,l)}
                let instance=GetModuleHandleW(None).unwrap().into();
                RegisterClassW(&WNDCLASSW{lpfnWndProc:Some(proc),hInstance:instance,lpszClassName:w!("DaozaiTrayFixture"),..Default::default()});
                RegisterClassW(&WNDCLASSW{lpfnWndProc:Some(child_proc),hInstance:instance,lpszClassName:w!("TrayNotifyWnd"),..Default::default()});
                // 透明窗口只提供系统无障碍控件，不显示界面，也不抢占前台。
                let window=CreateWindowExW(WS_EX_LAYERED|WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW,w!("DaozaiTrayFixture"),w!(""),WS_POPUP,10,10,240,220,None,None,instance,None).unwrap();
                SetLayeredWindowAttributes(window,COLORREF(0),0,LWA_ALPHA).unwrap();
                SetWindowLongPtrW(window,GWLP_USERDATA,Arc::as_ptr(&received) as isize);
                let parent=if legacy{CreateWindowExW(WINDOW_EX_STYLE(0),w!("TrayNotifyWnd"),w!(""),WS_CHILD|WS_VISIBLE,0,0,240,220,window,None,instance,None).unwrap()}else{window};
                for (i,(name,enabled,visible)) in buttons.iter().enumerate(){
                    let style=WS_CHILD|if *visible{WS_VISIBLE}else{WINDOW_STYLE(0)};
                    let button=CreateWindowExW(WINDOW_EX_STYLE(0),w!("Button"),&windows::core::HSTRING::from(name),style,4,4+i as i32*40,200,32,parent,None,instance,None).unwrap();
                    let _=EnableWindow(button,*enabled);
                }
                let _=ShowWindow(window,SW_SHOWNOACTIVATE);tx.send(window.0 as isize).unwrap();
                let mut message=MSG::default();while GetMessageW(&mut message,None,0,0).0>0{let _=TranslateMessage(&message);DispatchMessageW(&message);}
            });
            Self{window:HWND(rx.recv_timeout(Duration::from_secs(5)).unwrap() as *mut _),thread:Some(thread),clicks}
        }
    }
    impl Drop for TrayFixture{fn drop(&mut self){unsafe{let _=PostMessageW(self.window,WM_CLOSE,WPARAM(0),LPARAM(0));}if let Some(thread)=self.thread.take(){thread.join().unwrap();}}}

    #[test]
    fn tray_overflow_button_supports_legacy_and_modern_layouts(){unsafe{
        use windows::Win32::{System::Com::*,UI::Accessibility::*};
        let _=CoInitializeEx(None,COINIT_MULTITHREADED);
        let ui:IUIAutomation=CoCreateInstance(&CUIAutomation8,None,CLSCTX_INPROC_SERVER).unwrap();
        for legacy in [true,false]{
            let fixture=TrayFixture::new(legacy,&[("显示隐藏的图标",true,true)]);
            let button=tray_overflow_button(&ui,fixture.window).unwrap_or_else(||panic!("未找到折叠按钮，旧式布局={legacy}"));
            assert_eq!(button.CurrentName().unwrap().to_string(),"显示隐藏的图标");
            button.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).unwrap().Invoke().unwrap();
            if !legacy{
                let until=Instant::now()+Duration::from_secs(2);
                while fixture.clicks.load(std::sync::atomic::Ordering::SeqCst)==0 && Instant::now()<until{std::thread::sleep(Duration::from_millis(10));}
                assert_eq!(fixture.clicks.load(std::sync::atomic::Ordering::SeqCst),1);
            }
        }
    }}

    #[test]
    fn tray_overflow_button_rejects_unusable_or_ambiguous_controls(){unsafe{
        use windows::Win32::{System::Com::*,UI::Accessibility::*};
        let _=CoInitializeEx(None,COINIT_MULTITHREADED);
        let ui:IUIAutomation=CoCreateInstance(&CUIAutomation8,None,CLSCTX_INPROC_SERVER).unwrap();
        for legacy in [true,false]{
            for buttons in [vec![("显示隐藏的图标",false,true)],vec![("显示隐藏的图标",true,false)]]{
                let fixture=TrayFixture::new(legacy,&buttons);
                assert!(tray_overflow_button(&ui,fixture.window).is_none(),"不得点击不可用的按钮：{buttons:?}");
            }
        }
        for buttons in [vec![("微信",true,true)],vec![("显示隐藏的图标",true,true),("Show hidden icons",true,true)]]{
            let fixture=TrayFixture::new(false,&buttons);
            assert!(tray_overflow_button(&ui,fixture.window).is_none(),"不得点击不确定的按钮：{buttons:?}");
        }
        for name in ["Show hidden icons","顯示隱藏的圖示"]{
            let fixture=TrayFixture::new(false,&[(name,true,true)]);
            assert!(tray_overflow_button(&ui,fixture.window).is_some(),"未识别系统语言：{name}");
        }
    }}

    #[test]
    fn tray_overflow_lookup_recovers_after_taskbar_reveal_without_cached_coordinates(){unsafe{
        use windows::Win32::{Foundation::RECT,Graphics::Gdi::*,System::Com::*,UI::Accessibility::*};
        let _=CoInitializeEx(None,COINIT_MULTITHREADED);
        let ui:IUIAutomation=CoCreateInstance(&CUIAutomation8,None,CLSCTX_INPROC_SERVER).unwrap();
        let fixture=TrayFixture::new(false,&[("显示隐藏的图标",true,true)]);
        assert!(taskbar_fully_shown(fixture.window));
        let rect=window_rect(fixture.window);
        let mut monitor=MONITORINFO{cbSize:std::mem::size_of::<MONITORINFO>() as u32,..Default::default()};
        GetMonitorInfoW(MonitorFromWindow(fixture.window,MONITOR_DEFAULTTONEAREST),&mut monitor).ok().unwrap();
        SetWindowPos(fixture.window,None,rect.left,monitor.rcMonitor.bottom-1,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
        assert!(!taskbar_fully_shown(fixture.window),"仅露出一个像素时应等待任务栏展开");
        SetWindowPos(fixture.window,None,rect.left,rect.top,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
        assert!(taskbar_fully_shown(fixture.window));
        let button=tray_overflow_button(&ui,fixture.window).expect("任务栏展开后应重新查找新版折叠按钮");
        let bounds=button.CurrentBoundingRectangle().unwrap();
        let reported=RECT{left:17,top:1631,right:57,bottom:1671};
        assert!(!button_sized(reported,bounds),"用户日志中的旧坐标不应命中新按钮");
        assert!(button_sized(bounds,bounds));
    }}

    #[test]
    #[ignore="只读检查本机任务栏，需要通知区域含有隐藏图标"]
    fn local_tray_overflow_button_is_discoverable(){unsafe{
        use windows::Win32::{System::Com::*,UI::Accessibility::*};
        let _=CoInitializeEx(None,COINIT_MULTITHREADED);
        let ui:IUIAutomation=CoCreateInstance(&CUIAutomation8,None,CLSCTX_INPROC_SERVER).unwrap();
        let taskbar=FindWindowW(w!("Shell_TrayWnd"),PCWSTR::null()).unwrap();
        let button=tray_overflow_button(&ui,taskbar).expect("未找到本机隐藏图标按钮");
        println!("本机折叠按钮：{} · {:?}",button.CurrentClassName().unwrap(),button.CurrentBoundingRectangle().unwrap());
    }}

    #[test]
    fn tray_buttons_match_by_icon_center(){
        use windows::Win32::Foundation::RECT;
        let icon=RECT{left:1531,top:1017,right:1581,bottom:1067};
        assert!(rect_center_inside(icon,RECT{left:1532,top:1018,right:1582,bottom:1068}));
        assert!(!rect_center_inside(icon,RECT{left:1582,top:1018,right:1632,bottom:1068}),"相邻图标不得命中");
        assert!(!rect_center_inside(icon,RECT::default()),"空矩形不得命中");
        // 旧式托盘按钮比图标略大；整条任务栏这类容器不算按钮。
        assert!(button_sized(RECT{left:1600,top:1050,right:1616,bottom:1066},RECT{left:1596,top:1044,right:1620,bottom:1074}));
        assert!(!button_sized(icon,RECT{left:0,top:1140,right:1920,bottom:1200}));
    }
    #[test]
    fn tray_open_rejects_unknown_accounts(){
        // 非微信进程的闪动不得退到本机微信托盘（本机装了微信时也一样）。
        assert!(open_wechat_from_tray(crate::app::Unread{source:crate::app::Messenger::Wechat,pid:std::process::id(),window:0}).is_err());
        assert!(wechat_in_tray(crate::app::Unread{source:crate::app::Messenger::Wechat,pid:std::process::id(),window:0}).is_err());
        assert!(open_wechat_from_tray(crate::app::Unread{source:crate::app::Messenger::Qq,pid:1,window:0}).is_err());
        assert!(wechat_in_tray(crate::app::Unread{source:crate::app::Messenger::Qq,pid:std::process::id(),window:0}).is_err(),"QQ 不走微信托盘");
    }
    #[test]
    #[ignore="需要本机已登录的微信；会把微信关到托盘再唤起"]
    fn local_wechat_opens_from_tray(){unsafe{
        let paths=installed_paths();
        let pid=std::process::id();let _=pid;
        let main=[0u32].into_iter().find_map(|_|{
            use windows::Win32::Foundation::BOOL;
            unsafe extern "system" fn visit(hwnd:HWND,data:LPARAM)->BOOL{
                let (paths,out)=&mut *(data.0 as *mut (Vec<String>,Option<HWND>));
                if visible_main_frame(hwnd,crate::app::Messenger::Wechat) && matches(hwnd,paths){*out=Some(hwnd);return false.into();}
                true.into()
            }
            let mut found=(paths.clone(),None);
            let _=EnumWindows(Some(visit),LPARAM((&mut found as *mut (Vec<String>,Option<HWND>)) as isize));
            found.1
        });
        // 微信已在托盘时直接从托盘开始测；否则先把主窗口关到托盘。
        let main=match main {
            Some(main)=>{PostMessageW(main,WM_SYSCOMMAND,WPARAM(SC_CLOSE as usize),LPARAM(0)).unwrap();std::thread::sleep(Duration::from_secs(2));main}
            None=>{
                let [(pid,_)]=tray_hosts(&paths)[..] else {panic!("先打开微信")};
                let mut hidden=None;
                unsafe extern "system" fn first(hwnd:HWND,data:LPARAM)->windows::Win32::Foundation::BOOL{
                    let (pid,out)=&mut *(data.0 as *mut (u32,Option<HWND>));
                    if window_pid(hwnd)==*pid && class_name(hwnd).ends_with("QWindowIcon") && GetWindowLongW(hwnd,GWL_STYLE) as u32 & WS_MINIMIZEBOX.0!=0 && GetWindowTextLengthW(hwnd)>0 {*out=Some(hwnd);return false.into();}
                    true.into()
                }
                let mut data=(pid,None);let _=EnumWindows(Some(first),LPARAM((&mut data as *mut (u32,Option<HWND>)) as isize));
                hidden=hidden.or(data.1);hidden.expect("找不到微信主窗口")
            }
        };
        let unread=crate::app::Unread{source:crate::app::Messenger::Wechat,pid:window_pid(main),window:main.0 as isize};
        println!("任务栏自动隐藏={}",taskbar_autohide());
        assert!(!IsWindowVisible(main).as_bool(),"微信应已缩到托盘");
        assert!(wechat_in_tray(unread).is_ok());
        assert!(open_unread_with_paths(unread,&paths).is_err(),"缩在托盘时普通跳转不碰任何窗口");
        let result=open_wechat_from_tray(unread);
        std::thread::sleep(Duration::from_secs(2));
        let overflow=FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"),PCWSTR::null()).ok().is_some_and(|h|IsWindowVisible(h).as_bool());
        println!("托盘唤起 → {result:?}；主窗口可见={}；前台={}；折叠区仍展开={overflow}",IsWindowVisible(main).as_bool(),GetForegroundWindow()==main);
        assert!(result.is_ok() && IsWindowVisible(main).as_bool() && !IsHungAppWindow(main).as_bool() && !overflow);
    }}
    #[test]
    fn capture_overlays_do_not_count_as_viewing_a_messenger(){
        use crate::app::Messenger;
        let main=(WS_SYSMENU|WS_MINIMIZEBOX).0;
        assert!(client_main_frame(Messenger::Qq,"Chrome_WidgetWin_1",main,0));
        assert!(client_main_frame(Messenger::Wechat,"Qt51514QWindowIcon",main,0));
        assert!(!client_main_frame(Messenger::Qq,"Chrome_WidgetWin_1",WS_POPUP.0,WS_EX_TOPMOST.0));
        assert!(!client_main_frame(Messenger::Wechat,"Qt51514QWindowIcon",WS_POPUP.0,0));
        assert!(!client_main_frame(Messenger::Wechat,"Screenshot",main,0));
    }
    #[test]
    fn weixin_qt_main_window_without_system_menu_counts_as_viewed(){
        use crate::app::Messenger;
        assert!(client_main_frame(Messenger::Wechat,"Qt51514QWindowIcon",0x96c70000,0x100));
        assert!(!client_main_frame(Messenger::Wechat,"Qt51514QWindowIcon",WS_POPUP.0,0x100));
    }
    #[test]
    fn qq_nt_main_window_without_system_menu_counts_as_viewed(){
        use crate::app::Messenger::Qq;
        assert!(client_main_frame(Qq,"Chrome_WidgetWin_1",0x14c70000,0x100));
        assert!(!client_main_frame(Qq,"Chrome_WidgetWin_1",0x04c20000,0x80108));
        assert!(!client_main_frame(Qq,"Chrome_WidgetWin_1",0x04030000,0x80000));
    }
    #[test]
    #[ignore="需要本机 QQ 主窗口实际位于前台"]
    fn local_qq_main_window_is_viewed(){
        assert!(client_in_foreground(crate::app::Messenger::Qq));
    }
    #[test]
    fn protocol_registration_requires_an_absolute_wechat_executable(){
        assert_eq!(protocol_executable(r#"D:\Weixin\Weixin.exe "%1""#),Some(PathBuf::from(r"D:\Weixin\Weixin.exe")));
        assert_eq!(protocol_executable(r#""D:\Program Files\WeChat.exe" "%1""#),Some(PathBuf::from(r"D:\Program Files\WeChat.exe")));
        assert!(protocol_executable("Weixin.exe %1").is_none());
        assert!(protocol_executable(r#""C:\Windows\cmd.exe" /c Weixin.exe"#).is_none());
    }
    #[test]
    #[ignore="需要已启动并位于后台的微信窗口；仅向测试窗口发送模拟事件"]
    fn local_wechat_background_window(){unsafe{
        let target:isize=std::env::var("DAOZAI_TEST_WECHAT_HWND").unwrap().parse().unwrap();
        let listener=Listener::new(Default::default()).unwrap();
        let hwnd=listener.hwnd;
        let message=RegisterWindowMessageW(w!("SHELLHOOK"));
        SendMessageW(hwnd,message,WPARAM(FLASH),LPARAM(target));assert!(!listener.take().is_empty());
        SendMessageW(hwnd,message,WPARAM(FLASH),LPARAM(target));assert!(listener.take().is_empty());
        drop(listener);assert!(!IsWindow(hwnd).as_bool());
    }}
    #[test]
    fn shell_notifications_filter_targets_merge_flashes_and_detach(){unsafe{
        let hwnd=CreateWindowExW(WS_EX_TOOLWINDOW,w!("STATIC"),w!(""),WS_POPUP,0,0,0,0,None,None,None,None).unwrap();
        let message=RegisterWindowMessageW(w!("SHELLHOOK"));
        let state=Box::new(RefCell::new(State{message,taskbar_created:RegisterWindowMessageW(w!("TaskbarCreated")),source:crate::messenger::Messenger::Wechat,registered:true,paths:vec![],burst:Vec::new(),pending:Vec::new(),ctx:Default::default()}));
        SetWindowSubclass(hwnd,Some(subclass),SUBCLASS_ID,(&*state as *const RefCell<State>) as usize).ok().unwrap();
        RegisterShellHookWindow(hwnd).ok().unwrap();
        let listener=Listener{hwnd,state};
        SendMessageW(hwnd,message,WPARAM(FLASH),LPARAM(hwnd.0 as isize));
        assert!(listener.take().is_empty(),"其他程序的闪动不得触发微信提醒");
        listener.state.borrow_mut().paths=vec![normalized(&std::env::current_exe().unwrap().to_string_lossy())];
        SendMessageW(hwnd,message,WPARAM(FLASH),LPARAM(0));assert!(listener.take().is_empty());
        SendMessageW(hwnd,message,WPARAM(FLASH),LPARAM(hwnd.0 as isize));
        assert_eq!(listener.take(),[TaskbarNotice{pid:std::process::id(),window:hwnd.0 as isize,started:None}],"提醒带上账号进程和闪动的窗口");
        SendMessageW(hwnd,message,WPARAM(FLASH),LPARAM(hwnd.0 as isize));assert!(listener.take().is_empty());
        SendMessageW(hwnd,message,WPARAM(4),LPARAM(hwnd.0 as isize));
        SendMessageW(hwnd,message,WPARAM(FLASH),LPARAM(hwnd.0 as isize));assert!(listener.take().is_empty());
        listener.forget(std::process::id());
        SendMessageW(hwnd,message,WPARAM(FLASH),LPARAM(hwnd.0 as isize));
        SendMessageW(hwnd,message,WPARAM(0x8004),LPARAM(hwnd.0 as isize));
        assert!(!listener.take().is_empty(),"后台窗口的激活事件应保留尚未消费的提醒");
        DeregisterShellHookWindow(hwnd).ok().unwrap();
        SendMessageW(hwnd,RegisterWindowMessageW(w!("TaskbarCreated")),WPARAM(0),LPARAM(0));
        assert!(listener.registered());
        drop(listener);assert!(!IsWindow(hwnd).as_bool());
    }}
    #[test]
    fn viewed_accounts_rearm_immediately_without_resetting_other_accounts(){
        let mut state=State{message:0,taskbar_created:0,source:crate::messenger::Messenger::Wechat,registered:false,paths:vec![],burst:vec![],pending:vec![],ctx:Default::default()};
        let start=Instant::now();
        assert!(state.attention(100,11,None,start));assert!(state.attention(200,22,None,start));assert!(state.attention(0,0,None,start));
        state.pending.clear();
        state.clear(0);
        assert!(!state.attention(100,11,None,start+Duration::from_millis(100)),"关闭未知账号不能重置其他账号的闪动合并");
        assert!(!state.attention(200,22,None,start+Duration::from_millis(100)));
        assert!(state.attention(0,0,None,start+Duration::from_millis(100)));
        state.clear(100);assert!(state.attention(100,11,None,start+Duration::from_millis(200)),"确认查看后，下一轮立即可提醒");
        assert!(!state.attention(200,22,None,start+Duration::from_millis(200)));
        assert!(state.attention(200,23,None,start+Duration::from_millis(300)),"窗口变化必须及时传给界面更新唤起目标");
        assert!(state.attention(200,23,Some(1),start+Duration::from_millis(400)),"进程代际变化必须传给界面");
        assert_eq!(state.burst.iter().filter(|(pid,_)|*pid==200).count(),1);
    }
    #[test]
    fn wechat_is_recognized_by_tencent_file_name_when_registry_path_is_stale(){
        // 注册表里的旧路径对不上时，仍按「文件名 + 腾讯发布」识别；其它公司的同名程序不算。
        let stale=vec![normalized(r"C:\Old\Weixin\Weixin.exe"),"*weixin.exe".to_string()];
        let me=normalized(&std::env::current_exe().unwrap().to_string_lossy());
        assert!(!path_allowed(&me,&stale),"测试程序不是腾讯发布的微信");
        assert!(path_allowed(&normalized(r"C:\Old\Weixin\Weixin.exe"),&stale),"注册表路径仍直接认");
        assert!(!path_allowed(&me,&[]));
        // 本机装了微信时，用它的真实程序验证：路径列表里只有过期路径也能认出来。
        if let Some(real)=installed_paths().into_iter().find(|p|!p.starts_with('*')){
            assert!(company_name(&real).to_lowercase().contains("tencent"),"本机微信的公司名：{}",company_name(&real));
            assert!(path_allowed(&real,&stale));
            assert!(!path_allowed(&real,&[normalized(r"C:\Old\Weixin\Weixin.exe"),"*qq.exe".into()]),"文件名不对不得认作其它客户端");
        }
    }
    #[test]
    fn paths_match_full_install_location(){
        assert_eq!(normalized(r"\\?\D:\Apps\Weixin.exe"),normalized("d:/apps/weixin.exe"));
        assert_ne!(normalized(r"D:\Apps\Weixin.exe"),normalized(r"D:\Other\Weixin.exe"));
    }
