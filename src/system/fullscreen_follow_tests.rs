    use super::*;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW,MonitorFromWindow,MONITORINFO,MONITOR_DEFAULTTONEAREST};

    const MAX: Foreground = Foreground { hwnd: 100, pid: 7, root_owner: 100, app_window: true };

    #[test]
    fn maximized_browser_and_borderless_fullscreen_at_the_same_bounds_are_distinct() {
        unsafe {
            let hwnd = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, windows::core::w!("STATIC"),
                windows::core::w!(""), WS_OVERLAPPEDWINDOW | WS_MAXIMIZE, 0, 0, 320, 240, None, None, None, None).unwrap();
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            assert!(GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool());
            let r = info.rcMonitor;
            let cover = || SetWindowPos(hwnd, HWND_BOTTOM, r.left, r.top, r.right-r.left, r.bottom-r.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED).unwrap();
            cover();
            assert!(IsZoomed(hwnd).as_bool());
            let maximized = covering_monitor(hwnd);
            // Chromium 进入 F11 时移除标题栏和可调整大小的边框，仍可能保留最大化标志。
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            SetWindowLongPtrW(hwnd, GWL_STYLE, style & !((WS_CAPTION | WS_THICKFRAME).0 as isize));
            cover();
            let fullscreen = covering_monitor(hwnd);
            DestroyWindow(hwnd).unwrap();
            assert!(fullscreen.is_some(), "无边框全屏仍应隐藏Jino的小岛");
            assert!(maximized.is_none(), "普通最大化即使盖满屏幕也应显示Jino的小岛");
        }
    }

    #[test]
    fn game_that_keeps_caption_style_but_draws_no_caption_still_hides_the_island() {
        use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
        unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            // 不留非客户区：样式里有标题栏，但客户区就是整个窗口（自绘或无边框全屏的游戏）。
            if m == WM_NCCALCSIZE && w.0 != 0 { return LRESULT(0); }
            DefWindowProcW(h, m, w, l)
        }
        unsafe {
            let class = windows::core::w!("DaozaiCaptionlessGame");
            let wc = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: class, ..Default::default() };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class, windows::core::w!(""),
                WS_OVERLAPPEDWINDOW | WS_MAXIMIZE, 0, 0, 320, 240, None, None, None, None).unwrap();
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            assert!(GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool());
            let r = info.rcMonitor;
            SetWindowPos(hwnd, HWND_BOTTOM, r.left, r.top, r.right-r.left, r.bottom-r.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED).unwrap();
            let zoomed = IsZoomed(hwnd).as_bool();
            let captioned = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
            let result = covering_monitor(hwnd);
            DestroyWindow(hwnd).unwrap();
            assert!(zoomed && captioned, "复现条件：最大化且保留标题栏样式");
            assert!(result.is_some(), "客户区盖满整屏的全屏游戏应隐藏Jino的小岛");
        }
    }

    #[test]
    fn plugin_panels_and_dialogs_of_the_fullscreen_app_keep_the_island_hidden() {
        // 被主窗口拥有的插件面板 / 对话框
        let owned = Foreground { hwnd: 200, pid: 7, root_owner: 100, app_window: false };
        assert!(keeps_fullscreen(MAX, true, Some(owned)));
        // 同一程序里不占任务栏的浮动工具窗口（没有设所有者）
        let tool = Foreground { hwnd: 201, pid: 7, root_owner: 201, app_window: false };
        assert!(keeps_fullscreen(MAX, true, Some(tool)));
        // 插件放在独立进程里、但窗口挂在主窗口下面
        let other_process = Foreground { hwnd: 202, pid: 9, root_owner: 100, app_window: false };
        assert!(keeps_fullscreen(MAX, true, Some(other_process)));
        // 激活切换瞬间前台为空
        assert!(keeps_fullscreen(MAX, true, None));
    }

    #[test]
    fn switching_to_another_app_or_leaving_fullscreen_shows_the_island() {
        let other_app = Foreground { hwnd: 300, pid: 9, root_owner: 300, app_window: true };
        assert!(!keeps_fullscreen(MAX, true, Some(other_app)), "切到别的程序时照常显示");
        // 同一程序新开的普通窗口（如浏览器的第二个窗口）也照常显示
        let second_window = Foreground { hwnd: 301, pid: 7, root_owner: 301, app_window: true };
        assert!(!keeps_fullscreen(MAX, true, Some(second_window)));
        // 原来的全屏窗口已经还原、最小化或关闭
        let owned = Foreground { hwnd: 200, pid: 7, root_owner: 100, app_window: false };
        assert!(!keeps_fullscreen(MAX, false, Some(owned)));
        assert!(!keeps_fullscreen(MAX, false, None));
    }
