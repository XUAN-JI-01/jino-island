    use super::*;

    #[test]
    fn explorer_avoidance_ignores_the_desktop_even_with_an_open_folder() {
        use windows::Win32::Foundation::{LPARAM,LRESULT,WPARAM};
        unsafe extern "system" fn proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT {DefWindowProcW(h,m,w,l)}
        unsafe {
            let desktop_class=windows::core::w!("WorkerW");
            let instance=windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap().into();
            let wc=WNDCLASSW{lpfnWndProc:Some(proc),hInstance:instance,lpszClassName:desktop_class,..Default::default()};
            assert_ne!(RegisterClassW(&wc),0);
            let create=|class,ex| CreateWindowExW(WS_EX_NOACTIVATE|ex,class,windows::core::w!(""),
                WS_POPUP|WS_VISIBLE,-10000,-10000,1920,1080,None,None,instance,None).unwrap();
            let desktop=create(desktop_class,WS_EX_TOOLWINDOW);
            let explorer=create(windows::core::w!("STATIC"),WS_EX_APPWINDOW);
            let island=RECT{left:-10000,top:-10000,right:-9040,bottom:-9900};
            let path=r"C:\Windows\explorer.exe";
            let mut settings=crate::model::Settings::default();
            settings.browser_minimal=true;
            settings.avoid_apps.push((path.into(),"文件资源管理器".into()));
            let last=std::cell::Cell::new(None);
            let poll=|hwnd| avoidance_for_window(hwnd,island,GetCurrentProcessId(),&settings,&last,||Some(path.into()));

            let covering=poll(explorer);
            let desktop_result=poll(desktop);
            let after_desktop=last.get();
            let back_to_explorer=poll(explorer);
            SetWindowPos(explorer,HWND_BOTTOM,-8000,-10000,1920,1080,SWP_NOACTIVATE).unwrap();
            let moved=poll(explorer);
            DestroyWindow(explorer).unwrap();
            DestroyWindow(desktop).unwrap();
            UnregisterClassW(desktop_class,instance).unwrap();

            assert_eq!(covering,Some(true),"文件夹窗口遮住Jino的小岛时应避让");
            assert_eq!(desktop_result,Some(false),"切到桌面时不应触发或沿用资源管理器避让");
            assert_eq!(after_desktop,None,"桌面要清除上一次资源管理器窗口");
            assert_eq!(back_to_explorer,Some(true),"切回实际遮挡的文件夹窗口时应恢复避让");
            assert_eq!(moved,Some(true),"前台文件夹移到另一块屏幕后仍按应用避让");
        }
    }

    #[test]
    fn registered_3ds_max_uses_visible_same_process_windows_for_avoidance() {
        unsafe {
            let create=|x,y,width,height| CreateWindowExW(WS_EX_NOACTIVATE|WS_EX_APPWINDOW,windows::core::w!("STATIC"),
                windows::core::w!(""),WS_POPUP|WS_VISIBLE,x-10000,y-10000,width,height,None,None,None,None).unwrap();
            let island=RECT{left:-10000,top:-10000,right:-9040,bottom:-9900};
            let host=create(0,0,1920,1080);
            let panel=create(600,300,300,200);
            let mut settings=crate::model::Settings::default();
            settings.browser_minimal=true;
            let path=r"D:\Apps\Autodesk\3DSMAX.EXE";
            settings.avoid_apps.push((path.into(),"3ds Max".into()));
            let last=std::cell::Cell::new(None);
            let poll=|path:&str| {
                avoidance_for_window(panel,island,GetCurrentProcessId(),&settings,&last,||Some(path.into()))
            };
            let detached=poll(path);
            let unregistered=poll(r"D:\Other\3dsmax.exe");
            let _=ShowWindow(panel,SW_HIDE);
            let hidden_panel=poll(path);
            let _=ShowWindow(panel,SW_SHOWNOACTIVATE);
            SetWindowPos(host,HWND_BOTTOM,-8000,-10000,1920,1080,SWP_NOACTIVATE).unwrap();
            let moved=poll(path);
            SetWindowPos(host,HWND_BOTTOM,-10000,-10000,1920,1080,SWP_NOACTIVATE).unwrap();
            let _=ShowWindow(host,SW_SHOWMINNOACTIVE);
            let minimized=poll(path);
            DestroyWindow(panel).unwrap();
            DestroyWindow(host).unwrap();
            assert_eq!(detached,Some(true),"独立浮窗获得焦点时，仍遮住岛的 Max 窗口应触发避让");
            assert_eq!(hidden_panel,Some(true),"前台浮窗短暂不可用时，仍应检查实际遮住岛的窗口");
            assert_eq!(unregistered,Some(false));
            assert_eq!([moved,minimized],[Some(true);2],"独立的前台工具窗仍属于登记的应用");
        }
    }

    #[test]
    fn registered_app_keeps_avoidance_when_its_plugin_panel_takes_focus() {
        unsafe {
            let create=|x,y,width,height,owner,ex| CreateWindowExW(WS_EX_NOACTIVATE|ex,windows::core::w!("STATIC"),
                windows::core::w!(""),WS_POPUP|WS_VISIBLE,x-10000,y-10000,width,height,owner,None,None,None).unwrap();
            let island=create(0,0,960,100,None,WS_EX_TOOLWINDOW);
            let host=create(0,0,1920,1080,None,WS_EX_APPWINDOW);
            let panel=create(600,300,300,200,Some(&host),WS_EX_TOOLWINDOW);
            let path=std::env::current_exe().unwrap();
            let mut settings=crate::model::Settings::default();
            settings.browser_minimal=true;
            settings.avoid_apps.push((path.to_string_lossy().into_owned(),"测试宿主".into()));
            let last=std::cell::Cell::new(None);
            let mut island_rect=RECT::default();
            GetWindowRect(island,&mut island_rect).unwrap();
            let poll=|window,settings:&crate::model::Settings| {
                let pid=GetCurrentProcessId();
                avoidance_for_window(window,island_rect,pid,settings,&last,||process_image_path(pid))
            };
            let results=[poll(host,&settings),poll(panel,&settings),poll(host,&settings)];
            let detached=create(600,300,300,200,None,WS_EX_TOOLWINDOW);
            let nested=create(700,400,100,100,Some(&panel),WS_EX_TOOLWINDOW);
            assert_eq!(poll(detached,&settings),Some(true),"无 owner 的同进程工具窗沿用刚获得焦点的主窗口");
            assert_eq!(poll(nested,&settings),Some(true),"嵌套插件对话框应找到宿主");
            assert_eq!(avoidance_for_window(panel,island_rect,0,&settings,&last,||None),Some(true),"面板进程不可识别时仍可通过所有者识别宿主");
            let independent=create(600,300,300,200,None,WS_EX_APPWINDOW);
            last.set(None);
            assert_eq!(poll(detached,&settings),Some(true),"前台工具窗的进程已登记");
            let small=poll(independent,&settings);
            assert_eq!(poll(detached,&settings),Some(true),"按前台应用匹配不依赖窗口坐标");
            SetWindowPos(independent,HWND_BOTTOM,-9700,-9995,96,80,SWP_NOACTIVATE).unwrap();
            assert_eq!(poll(independent,&settings),Some(true),"小窗确实遮住岛时也要避让");
            assert_eq!(poll(host,&settings),Some(true));

            SetWindowPos(host,HWND_BOTTOM,-8000,-10000,1920,1080,SWP_NOACTIVATE).unwrap();
            let other_screen=[poll(host,&settings),poll(panel,&settings)];
            SetWindowPos(panel,HWND_TOP,-9700,-9995,96,80,SWP_NOACTIVATE).unwrap();
            assert_eq!(poll(panel,&settings),Some(true),"宿主在副屏时，浮窗自身遮住岛也应避让");
            SetWindowPos(panel,HWND_TOP,-9400,-9700,300,200,SWP_NOACTIVATE).unwrap();
            SetWindowPos(host,HWND_BOTTOM,-10000,-10000,1920,1080,SWP_NOACTIVATE).unwrap();
            let _=ShowWindow(host,SW_SHOWMINNOACTIVE);
            assert!(IsIconic(host).as_bool());
            let minimized=poll(host,&settings);
            let minimized_owner=poll(panel,&settings);
            let _=ShowWindow(host,SW_SHOWNOACTIVATE);
            let _=ShowWindow(panel,SW_HIDE);
            let hidden_panel=poll(panel,&settings);
            let hidden_panel_with_unknown_process=avoidance_for_window(panel,island_rect,0,&settings,&last,||None);
            let _=ShowWindow(detached,SW_HIDE);
            let hidden_tool=poll(detached,&settings);
            let _=ShowWindow(independent,SW_HIDE);
            let hidden_independent=poll(independent,&settings);
            let _=ShowWindow(host,SW_HIDE);
            let hidden_host=poll(panel,&settings);
            let _=ShowWindow(host,SW_SHOWNOACTIVATE);
            let _=ShowWindow(panel,SW_SHOWNOACTIVATE);
            settings.browser_minimal=false;
            let disabled=poll(panel,&settings);
            settings.browser_minimal=true;
            settings.avoid_apps.clear();
            let removed=poll(panel,&settings);
            DestroyWindow(detached).unwrap();
            DestroyWindow(independent).unwrap();
            DestroyWindow(host).unwrap();
            DestroyWindow(island).unwrap();
            assert_eq!(results,[Some(true);3],"焦点从宿主切到中央插件浮窗再切回时应持续避让");
            assert_eq!(small,Some(true),"登记应用的小窗也避让");
            assert_eq!(other_screen,[Some(true);2],"前台应用位于副屏也应避让");
            assert_eq!([hidden_panel,hidden_panel_with_unknown_process,hidden_tool],[Some(true);3],"前台浮窗不可见时仍应检查已识别的宿主");
            assert_eq!([minimized,minimized_owner,hidden_host,hidden_independent],[Some(false);4],"宿主收起或隐藏时结束避让，独立小窗也不能借用后台窗口");
            assert_eq!((disabled,removed),(Some(false),Some(false)));
        }
    }

    #[test]
    fn browser_popup_follows_its_owner_when_browser_avoidance_is_enabled() {
        unsafe {
            let create=|x,y,width,height,owner| CreateWindowExW(WS_EX_NOACTIVATE,windows::core::w!("STATIC"),
                windows::core::w!(""),WS_POPUP|WS_VISIBLE,x-10000,y-10000,width,height,owner,None,None,None).unwrap();
            let island=RECT{left:-10000,top:-10000,right:-9040,bottom:-9900};
            let host=create(0,0,1920,1080,None);
            let panel=create(600,300,300,200,Some(&host));
            let _=ShowWindow(panel,SW_HIDE);
            let mut settings=crate::model::Settings::default();
            settings.browser_minimal=true;
            let last=std::cell::Cell::new(None);
            let poll=|settings:&crate::model::Settings| {
                avoidance_for_window(panel,island,GetCurrentProcessId(),settings,&last,||Some(r"D:\Apps\chrome.exe".into()))
            };
            let enabled=poll(&settings);
            settings.avoid_browsers=false;
            let disabled=poll(&settings);
            DestroyWindow(host).unwrap();
            assert_eq!((enabled,disabled),(Some(true),Some(false)));
        }
    }

    #[test]
    fn avoidance_respects_master_browser_switch_and_custom_app_identity() {
        let mut settings=crate::model::Settings::default();
        settings.avoid_apps=vec![(r"D:\Apps\Editor.exe".into(),"编辑器".into())];
        assert!(!avoidance_matches(r"D:\Apps\Editor.exe",&settings));
        settings.browser_minimal=true;
        assert!(avoidance_matches(r"D:\Quark\quark.exe",&settings));
        assert!(avoidance_matches(r"d:\apps\EDITOR.EXE",&settings));
        assert!(!avoidance_matches(r"C:\Other\Editor.exe",&settings));
        settings.avoid_browsers=false;
        assert!(!avoidance_matches(r"D:\Quark\quark.exe",&settings));
        assert!(avoidance_matches(r"D:\Apps\Editor.exe",&settings));
        settings.avoid_apps.clear();
        assert!(!avoidance_matches(r"D:\Apps\Editor.exe",&settings));
    }
    struct PickerWindow(HWND);
    impl PickerWindow {
        fn create(tool:bool)->Self {unsafe{
            let style=if tool {WS_EX_TOOLWINDOW}else{WS_EX_APPWINDOW};
            Self(CreateWindowExW(style|WS_EX_NOACTIVATE,windows::core::w!("STATIC"),windows::core::w!("Capsule QA window"),
                WS_POPUP|WS_VISIBLE,-30000,-30000,50,30,None,None,None,None).unwrap())
        }}
    }
    impl Drop for PickerWindow {fn drop(&mut self){unsafe{let _=DestroyWindow(self.0);}}}

    #[test]
    fn avoidance_window_list_excludes_this_process_and_deduplicates_apps() {
        use windows::Win32::{Foundation::LPARAM,System::Threading::GetCurrentThreadId};
        let main=PickerWindow::create(false);
        let second=PickerWindow::create(false);
        let tool=PickerWindow::create(true);
        let mut handles=Vec::new();
        unsafe extern "system" fn collect_test_window(h:HWND,p:LPARAM)->windows::Win32::Foundation::BOOL{
            (&mut *(p.0 as *mut Vec<HWND>)).push(h);
            true.into()
        }
        unsafe{assert!(EnumThreadWindows(GetCurrentThreadId(),Some(collect_test_window),LPARAM(&mut handles as *mut _ as isize)).as_bool());}
        handles.retain(|hwnd|[main.0,second.0,tool.0].contains(hwnd));
        assert_eq!(handles.len(),3);
        let current=std::env::current_exe().unwrap();
        assert!(avoidance_candidates(handles.clone(),unsafe{GetCurrentProcessId()}).is_empty());
        assert!(avoidance_candidates(vec![tool.0],0).is_empty());
        let apps=avoidance_candidates(handles,0);
        assert_eq!(apps.len(),1);
        assert_eq!(apps[0].title,"Capsule QA window");
        assert!(crate::avoidance::same_app(&apps[0].path,&current.to_string_lossy()));
        assert!(!apps[0].name.is_empty());
        assert_ne!(unsafe{GetForegroundWindow()},main.0);
        assert_eq!(avoidance_executable(&current),Some((apps[0].path.clone(),apps[0].name.clone())));
        assert!(avoidance_executable(&current.with_extension("missing")).is_none());
    }

    #[test]
    fn avoidance_picker_accepts_a_desktop_with_no_fixture_windows() {
        // The production enumerator may see an empty desktop in a background session.
        assert!(avoidance_window_handles().is_ok());
    }

    #[test]
    #[ignore="requires the interactive Windows desktop"]
    fn avoidance_desktop_picker_finds_its_own_noactivate_window() {
        let test_window=PickerWindow::create(false);
        let handles=avoidance_window_handles().expect("enumerate interactive desktop");
        assert!(handles.contains(&test_window.0));
        assert_ne!(unsafe{GetForegroundWindow()},test_window.0);
    }
