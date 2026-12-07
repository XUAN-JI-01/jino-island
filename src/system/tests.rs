    use super::*;
    #[test]
    fn notifications_identify_only_public_metadata_and_matching_history() {
        use crate::messenger::Messenger;
        assert_eq!(sender_identity("Tencent.Weixin","",None),("微信".into(),"WeChat".into()));
        assert_eq!(sender_identity("","",Some(Messenger::Qq)),("QQ".into(),"QQ".into()));
        assert_eq!(sender_identity("","Weixin",None),("微信".into(),"WeChat".into()));
        assert_eq!(sender_identity("QQMusic","QQ",Some(Messenger::Qq)),("QQ".into(),"QQMusic".into()));
        assert_eq!(sender_identity("other.app","Other",Some(Messenger::Qq)),("Other".into(),"other.app".into()));
        assert_eq!(sender_identity("","",None),("Windows 通知".into(),"Windows 通知".into()));
    }
    #[test]
    fn notifications_with_closed_qq_no_longer_wake_for_periodic_account_scans() {
        let stop=Arc::new(NotificationEvent::new(true).unwrap());
        let trigger=stop.clone();
        let finish=std::thread::spawn(move||{std::thread::sleep(NOTIFICATION_ACCOUNT_SAMPLE+Duration::from_millis(80));trigger.signal();});
        let change=NotificationEvent::new(false).unwrap();
        assert!(!wait_for_notification_refresh(&stop,&change,true,&mut None,false,false,||panic!("QQ sampling is off")).unwrap());
        finish.join().unwrap();
    }
    #[test]
    fn notifications_skip_history_but_detect_reused_ids_and_updated_content(){
        let mut baseline=NotificationBaseline{primed:true,..Default::default()};
        let first=ToastVersion::new(10,Some(crate::messenger::Messenger::Qq),Some("第一条"));
        assert!(!baseline.changed(1,first));
        baseline.previous=Some(HashMap::from([(1,first),(2,ToastVersion::new(10,None,None))]));
        assert!(!baseline.changed(1,first));
        assert!(baseline.changed(1,ToastVersion::new(10,Some(crate::messenger::Messenger::Qq),Some("第二条"))));
        assert!(baseline.changed(1,ToastVersion::new(11,Some(crate::messenger::Messenger::Qq),Some("第一条"))));
        assert!(baseline.unchanged_other(2,10).is_some());
        assert!(baseline.unchanged_other(1,10).is_none());
        assert!(baseline.unchanged_other(2,11).is_none());
        baseline.previous=Some(HashMap::new());assert!(baseline.changed(1,first));
    }
    #[test]
    fn notifications_arriving_during_connection_are_not_treated_as_old_history(){
        let baseline=NotificationBaseline{previous:None,started:100,primed:false};
        let (_,message)=baseline.observe(1,101,Some(crate::messenger::Messenger::Qq),true,Ok("连接期间的新消息".into()));
        assert!(message.is_some(),"连接期间才到达的新通知不能混入启动历史而漏报");
    }
    #[test]
    fn notifications_read_failures_do_not_replay_an_unchanged_qq_message(){
        let client=Some(crate::messenger::Messenger::Qq);
        let original=ToastVersion::new(10,client,Some("同一条消息"));
        let baseline=NotificationBaseline{previous:Some(HashMap::from([(1,original)])),..Default::default()};
        let (version,message)=baseline.observe(1,10,client,true,Err(windows::core::Error::from_win32()));
        assert!(message.is_none(),"临时读取失败不能变成空正文更新而重复提醒");
        assert!(version==original,"读取失败时保留上一轮指纹");
    }
    #[test]
    fn notifications_unreadable_new_toasts_remind_once_and_historical_toasts_stay_silent(){
        let client=Some(crate::messenger::Messenger::Qq);
        for (created,expected) in [(90,false),(110,true)]{
            let mut baseline=NotificationBaseline{previous:None,started:100,primed:false};
            let (version,message)=baseline.observe(1,created,client,true,Err(windows::core::Error::from_win32()));
            assert_eq!(message.is_some(),expected,"历史与连接期间的新通知必须区分");
            baseline.previous=Some(HashMap::from([(1,version)]));
            let (version,message)=baseline.observe(1,created,client,true,Ok("恢复后的正文".into()));
            assert_eq!(message.is_some(),expected,"只补发本次监听期间的新通知正文，历史继续静默");
            baseline.previous=Some(HashMap::from([(1,version)]));
            assert!(baseline.observe(1,created,client,true,Ok("下一条消息".into())).1.is_some());
        }
    }
    #[test]
    fn notifications_office_channel_switch_does_not_replay_but_later_body_updates_remind(){
        for client in crate::messenger::Messenger::OFFICE{
            let mut baseline=NotificationBaseline{previous:Some(HashMap::from([(1,ToastVersion::new(10,Some(client),None))])),started:0,primed:true};
            assert!(baseline.unchanged_other(1,10).is_none(),"办公软件的捕获通道会切换，不能永久跳过");
            let (version,message)=baseline.observe(1,10,Some(client),true,Ok("切换前的旧消息".into()));
            assert!(message.is_none());baseline.previous=Some(HashMap::from([(1,version)]));
            assert!(baseline.observe(1,10,Some(client),true,Ok("切换后的新消息".into())).1.is_some());
        }
    }
    #[test]
    fn notifications_partial_snapshots_do_not_replay_old_items_or_drop_new_items(){
        let client=Some(crate::messenger::Messenger::Qq);
        let old=ToastVersion::new(90,client,Some("启动前的旧通知"));let fresh=ToastVersion::new(110,client,Some("连接后的新通知"));
        let mut baseline=NotificationBaseline{previous:None,started:100,primed:false};
        assert!(baseline.changed(2,fresh));baseline.finish(HashMap::from([(2,fresh)]),false);
        assert!(!baseline.changed(1,old),"首次只读到部分条目时，补读到的启动历史不能重放");
        assert!(!baseline.changed(2,fresh));baseline.finish(HashMap::from([(1,old),(2,fresh)]),true);
        baseline.finish(HashMap::from([(2,fresh)]),false);
        assert!(!baseline.changed(1,old),"临时漏读条目不能被当成移除后重新新增");
        let next=ToastVersion::new(120,client,Some("下一条"));assert!(baseline.changed(3,next));
        baseline.finish(HashMap::new(),true);
        assert!(baseline.previous.as_ref().unwrap().is_empty(),"成功读完整空列表后应清理历史，不能永久保留");
    }
    #[test]
    fn notifications_disconnect_signals_stop_without_waiting_for_new_messages(){
        let (_tx,incoming)=mpsc::sync_channel(32);
        let stopped=Arc::new(NotificationEvent::new(true).unwrap());
        let notifications=Notifications{incoming,stop:stopped.clone(),change:Arc::new(NotificationEvent::new(false).unwrap()),taskbar_mask:Arc::new(std::sync::atomic::AtomicU16::new(0))};
        let (sender,receiver)=mpsc::channel();let (sampled,samples)=mpsc::channel();
        std::thread::spawn(move || {
            let change=NotificationEvent::new(false).unwrap();
            let result=wait_for_notification_refresh(&stopped,&change,true,&mut None,false,true,||{let _=sampled.send(());});
            sender.send(result.unwrap()).unwrap();
        });
        assert_eq!(samples.recv_timeout(Duration::from_secs(3)),Ok(()));
        assert_eq!(receiver.try_recv(),Err(mpsc::TryRecvError::Empty));
        drop(notifications);
        assert_eq!(receiver.recv_timeout(Duration::from_secs(2)),Ok(false));
    }
    #[test]
    fn notifications_wake_on_changes_and_coalesce_a_burst(){
        let stop=NotificationEvent::new(true).unwrap();
        let change=NotificationEvent::new(false).unwrap();
        change.signal();
        change.signal();
        let started=Instant::now();
        assert!(wait_for_notification_refresh(&stop,&change,true,&mut None,false,false,||{}).unwrap());
        assert!(started.elapsed()>=NOTIFICATION_MIN_GAP);
        assert!(started.elapsed()<NOTIFICATION_POLL_FALLBACK);
        assert!(!change.is_signaled());
    }
    #[test]
    fn browser_minimal_recognizes_browsers_without_matching_electron_apps(){
        for name in ["chrome.exe","MSEDGE.EXE","firefox.exe","brave.exe","zen.exe","QQBrowser.exe","quark.exe","Quark.exe","QUARK.EXE"] {
            assert!(is_browser_process(name),"应识别浏览器 {name}");
        }
        for name in ["Codex.exe","Code.exe","msedgewebview2.exe","explorer.exe","chrome-helper.exe","quark_proxy.exe","quark_pwa_launcher.exe","quark_host_client.exe","quark_swap_util.exe","QuarkUpdaterSetup.exe",""] {
            assert!(!is_browser_process(name),"不能将 {name} 当作浏览器");
        }
    }
    #[test]
    fn browser_minimal_checks_the_actual_top_overlap_on_the_island_monitor(){
        let island=RECT{left:560,top:0,right:1360,bottom:238};
        for browser in [RECT{left:0,top:-8,right:1920,bottom:1200},RECT{left:0,top:0,right:960,bottom:1150},RECT{left:700,top:10,right:1500,bottom:800}] {
            assert!(browser_overlaps_island(browser,island,crate::model::Dock::Top));
        }
        for browser in [RECT{left:100,top:150,right:1700,bottom:1100},RECT{left:1920,top:0,right:3840,bottom:1200},RECT{left:0,top:0,right:600,bottom:1000},RECT{left:0,top:-1200,right:1920,bottom:0}] {
            assert!(!browser_overlaps_island(browser,island,crate::model::Dock::Top));
        }
    }
    #[test]
    fn side_dock_avoidance_checks_the_covered_screen_edge(){
        use crate::model::Dock;
        // 1920×1080 屏幕，100% 缩放：左侧画布 0..500，竖直居中（240..840），岛体中心 y=540。
        let left=RECT{left:0,top:240,right:500,bottom:840};
        let right=RECT{left:1420,top:240,right:1920,bottom:840};
        let maximized=RECT{left:-8,top:-8,right:1928,bottom:1048};
        assert!(browser_overlaps_island(maximized,left,Dock::Left) && browser_overlaps_island(maximized,right,Dock::Right));
        let left_half=RECT{left:0,top:0,right:960,bottom:1040};
        assert!(browser_overlaps_island(left_half,left,Dock::Left) && !browser_overlaps_island(left_half,right,Dock::Right),"贴左半屏只遮住左侧");
        let floating=RECT{left:300,top:100,right:1600,bottom:900};
        assert!(!browser_overlaps_island(floating,left,Dock::Left) && !browser_overlaps_island(floating,right,Dock::Right),"没碰到边缘的窗口不避让");
        let top_strip=RECT{left:0,top:0,right:1920,bottom:300};
        assert!(!browser_overlaps_island(top_strip,left,Dock::Left),"没盖到岛所在的那一段边缘");
    }
    #[test]
    fn keyboard_locks_emit_only_on_state_changes() {
        let off=Snapshot::default();
        let num=Snapshot{num_lock:true,..off.clone()};
        assert_eq!(num.changes(&off),[("小键盘锁定".into(),"已开启".into())]);
        assert!(num.changes(&num).is_empty());
        assert_eq!(off.changes(&num),[("小键盘锁定".into(),"已关闭".into())]);
        let both=Snapshot{caps:true,..num.clone()};
        assert_eq!(both.changes(&num),[("大写锁定".into(),"已开启".into())]);
    }
    #[test]
    fn network_connection_uses_connected_wording() {
        let old=Snapshot{volume:None,audio_endpoint:None,caps:false,num_lock:false,network:false,network_kind:NetworkKind::Other};
        let mut connected=old.clone();connected.network=true;
        assert_eq!(connected.changes(&old),vec![("网络连接".into(),"网络已连接".into())]);
    }
    #[test]
    fn network_switches_transport_and_keeps_the_disconnected_type() {
        let wifi=Snapshot{volume:None,audio_endpoint:None,caps:false,num_lock:false,network:true,network_kind:NetworkKind::Wifi};
        let mut cable=wifi.clone();cable.network_kind=NetworkKind::Ethernet;
        assert_eq!(cable.changes(&wifi),vec![("网络连接".into(),"以太网 · 网络已连接".into())]);
        let mut off=cable.clone();off.network=false;off.network_kind=NetworkKind::Other;
        assert_eq!(off.changes(&cable),vec![("网络连接".into(),"以太网 · 网络已断开".into())]);
        assert_eq!(wifi.changes(&off),vec![("网络连接".into(),"Wi-Fi · 网络已连接".into())]);
    }
    #[test]
    fn switching_audio_endpoints_is_not_a_volume_adjustment() {
        let old=Snapshot{volume:Some((20,false)),audio_endpoint:Some("speakers".into()),caps:false,num_lock:false,network:true,network_kind:NetworkKind::Other};
        let mut new=old.clone();
        new.audio_endpoint=Some("headphones".into());new.volume=Some((80,false));new.caps=true;
        assert_eq!(new.changes(&old),vec![("大写锁定".into(),"已开启".into())]);
        let mut adjusted=new.clone();adjusted.volume=Some((60,false));
        assert_eq!(adjusted.changes(&new),vec![("系统音量".into(),"音量 60%".into())]);
        adjusted.volume=Some((60,true));
        assert_eq!(adjusted.changes(&new),vec![("系统音量".into(),"已静音".into())]);
        assert!(!old.changes(&new).iter().any(|(title,_)|title=="系统音量"));
    }

    #[test]
    fn dragged_file_exposes_native_file_drop_format() {
        unsafe {
            use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
            use windows::Win32::System::Ole::{OleInitialize, OleUninitialize, CF_HDROP};
            let initialized = OleInitialize(None).is_ok();
            let path =
                std::env::temp_dir().join(format!("daozai-drag-test-{}.txt", std::process::id()));
            std::fs::write(&path, "test").unwrap();
            {
                let data = file_data_object(&path).unwrap();
                let format = FORMATETC {
                    cfFormat: CF_HDROP.0,
                    dwAspect: DVASPECT_CONTENT.0,
                    lindex: -1,
                    tymed: TYMED_HGLOBAL.0 as u32,
                    ..Default::default()
                };
                assert!(data.QueryGetData(&format).is_ok());
            }
            std::fs::remove_file(path).unwrap();
            if initialized {
                OleUninitialize();
            }
        }
    }
