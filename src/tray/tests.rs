    use super::*;

    #[test]
    fn repeated_launch_requests_settings_or_calendar() {
        let tray=Tray::start(State::default()).expect("托盘应能启动");
        for expected in [Event::OpenSettings,Event::OpenCalendar,Event::OpenAbout,Event::OpenAppearance] {
            assert!(request_existing_window(tray.hwnd(),expected));
            assert_eq!(tray.events.recv_timeout(Duration::from_secs(2)).unwrap(),expected);
        }
        assert!(!request_existing_window(HWND::default(),Event::OpenSettings));
    }

    #[test]
    fn menu_order_checks_and_separator() {
        for (state, want) in [
            (State { pet: false, minimal: false, active_only:true, autostart: false }, [false, false, false]),
            (State { pet: true, minimal: false, active_only:false, autostart: true }, [true, true, false]),
            (State { pet: false, minimal: true, active_only:false, autostart: false }, [false, false, true]),
        ] {
            let menu = popup_menu(state).expect("创建菜单");
            let items = menu_items(menu);
            assert_eq!(items.len(), 8, "7 项 + 1 分隔线");
            assert!(items[4].2, "第 5 项是分隔线");
            let texts: Vec<_> = items.iter().filter(|i| !i.2).map(|i| i.0.as_str()).collect();
            assert_eq!(texts, ["开机启动", "Jino", "收至灵动条", "简洁模式", "设置…", "关于Jino的小岛", "退出"]);
            assert_eq!(items[3].1,state.active_only);
            assert_eq!([items[0].1, items[1].1, items[2].1], want, "勾选态应与状态一致");
            unsafe {
                let _ = DestroyMenu(menu);
            }
        }
    }

    #[test]
    fn labels_follow_the_interface_language() {
        assert_eq!(labels(), ["开机启动", "Jino", "收至灵动条", "关于Jino的小岛", "退出", "设置…"]);
        crate::locale::set(crate::locale::Language::English);
        let english = labels();
        crate::locale::set(crate::locale::Language::Chinese);
        assert_eq!(english, ["Launch at startup", "Jino", "Collapse to strip", "About Jino的小岛", "Quit", "Settings…"]);
    }

    #[test]
    fn icon_resource_is_embedded() {
        // 托盘图标必须来自 exe 资源 #1（rc.exe 编入），不是临时画的
        assert!(load_resource_icon().is_some(), "RT_GROUP_ICON #1 取不到");
    }

    #[test]
    fn embedded_icon_still_parsable_as_fallback() {
        let ico: &[u8] = include_bytes!("../../assets/jino.ico");
        assert_eq!(&ico[..4], &[0, 0, 1, 0]);
        assert!(load_embedded_icon().is_some());
    }

    #[test]
    fn menu_ids_match_original() {
        assert_eq!(
            [CMD_EXIT, CMD_START, CMD_MASCOT, CMD_ABOUT, CMD_MINIMAL],
            [1, 2, 3, 4, 5]
        );
    }
