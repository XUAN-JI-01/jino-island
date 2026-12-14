use super::*;
#[derive(Default)]
pub(super) struct Winter {
    pub(super) until: f64,
    #[cfg(windows)]
    retry_after: f64,
    cap: Vec<f32>,
    elapsed: f32,
    step: f32,
    #[cfg(windows)]
    sender: Option<std::sync::mpsc::SyncSender<(u8, bool, bool)>>,
}
impl Winter {
    pub(super) fn update(
        &mut self,
        ctx: &egui::Context,
        prefs: &Preferences,
        env: &Env,
        motion: bool,
        dt: f32,
    ) {
        let party = self.until > env.t;
        if !motion || !(prefs.winter || party) {
            self.cap = Vec::new();
            self.elapsed = 0.;
            #[cfg(windows)]
            {
                self.sender = None;
            }
            return;
        }
        let drag = env.primary_down == Some(true);
        self.step = dt.clamp(0., 0.12);
        self.elapsed += self.step;
        if !prefs.snow {
            self.cap = Vec::new();
        }
        ctx.request_repaint_after(Duration::from_millis(if drag { 155 } else { 85 }));
        #[cfg(windows)]
        {
            if self.sender.is_none() && env.t >= self.retry_after {
                let (tx, rx) = std::sync::mpsc::sync_channel(1);
                if std::thread::Builder::new()
                    .name("new-year-snow".into())
                    .spawn(move || unsafe { desktop::run(rx) })
                    .is_ok()
                {
                    self.sender = Some(tx);
                }
            }
            if let Some(tx) = self.sender.as_ref() {
                if matches!(
                    tx.try_send((prefs.depth.clamp(1, 3), party, drag)),
                    Err(std::sync::mpsc::TrySendError::Disconnected(_))
                ) {
                    self.sender = None;
                    self.retry_after = env.t + 4.;
                }
            }
        }
    }
    pub(super) fn paint(&mut self, p: &egui::Painter, b: Rect, env: &Env, snow: bool) {
        if self.elapsed == 0. || !snow || b.width() < 30. {
            return;
        }
        let side = (b.height() * 0.44).min(b.width() * 0.21);
        let w = b.width() - 2. * side;
        let n = (w / 2.).ceil().clamp(8., 360.) as usize;
        self.cap.resize(n, 0.);
        let size = w / n as f32;
        for (i, h) in self.cap.iter_mut().enumerate() {
            let x = b.left() + side + size * (i as f32 + 0.5);
            let drift = (i as f32 * 0.32).sin() * 0.37 + (i as f32 * 0.17).cos() * 0.31;
            let max = (b.height() * 0.24).min(3.1 + drift);
            let brush = env
                .cursor
                .is_some_and(|pt| (pt.x - x).abs() < 20. && (pt.y - b.top()).abs() < 21.);
            *h = if brush {
                (*h - self.step * 19.).max(0.)
            } else {
                (*h + self.step * (0.25 + drift * 0.21)).min(max)
            };
            if *h > 0.2 {
                p.rect_filled(
                    Rect::from_min_size(pos2(x - size / 2., b.top() + 0.3), vec2(size + 0.12, *h)),
                    0.,
                    Color32::from_rgba_unmultiplied(218, 243, 255, 219),
                );
            }
        }
    }
}
// One nonactivating, click-through surface. Only invalidate old and new fleck bounds;
// the compositor owns the surface. No desktop readback, global input hooks or bitmap copies.
#[cfg(windows)]
mod desktop {
    use std::{
        sync::mpsc::{Receiver, RecvTimeoutError},
        time::{Duration, Instant},
    };
    use windows::{
        core::w,
        Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*},
    };
    unsafe fn draw(hwnd: HWND, points: &[(i32, i32, i32, bool)], party: bool) {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        FillRect(dc, &ps.rcPaint, HBRUSH(GetStockObject(BLACK_BRUSH).0));
        let brush = HBRUSH(GetStockObject(DC_BRUSH).0);
        let stripe = |x: i32, y: i32, w: i32, h: i32, c: u32| {
            SetDCBrushColor(dc, COLORREF(c));
            FillRect(
                dc,
                &RECT {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                brush,
            );
        };
        for &(x, y, r, lantern) in points {
            if lantern && party {
                stripe(x - 1, y - 6, 3, 12, 0x58d4ff);
                stripe(x - 4, y - 3, 9, 7, 0x4855fa);
                stripe(x - 3, y - 4, 7, 9, 0x253cea);
                stripe(x - 2, y - 2, 1, 5, 0x90dfff);
            } else {
                let ink = if party && r == 3 {
                    0x7bddff
                } else if r == 1 {
                    0xefdbcd
                } else {
                    0xfffaf7
                };
                stripe(x - r, y, 2 * r + 1, 1, ink);
                stripe(x, y - r, 1, 2 * r + 1, ink);
                if r >= 2 {
                    stripe(x - 1, y - 1, 3, 3, ink);
                }
            }
        }
        let _ = EndPaint(hwnd, &ps);
    }
    // Stay inside Explorer's desktop group. Never fall back to a popup over applications.
    unsafe fn desktop_host() -> Option<HWND> {
        let shell = GetShellWindow();
        if shell.0.is_null() {
            return None;
        }
        let mut shell_pid = 0;
        GetWindowThreadProcessId(shell, Some(&mut shell_pid));
        if shell_pid == 0 {
            return None;
        }
        let contains_view = |h| FindWindowExW(h, None, w!("SHELLDLL_DefView"), None).is_ok();
        if contains_view(shell) {
            return Some(shell);
        }
        let mut after = HWND::default();
        while let Ok(h) = FindWindowExW(HWND::default(), after, w!("WorkerW"), None) {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == shell_pid && contains_view(h) {
                return Some(h);
            }
            after = h;
        }
        None
    }
    unsafe fn create_layer(host: HWND, w: i32, h: i32) -> Option<HWND> {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!(""),
            WS_CHILD,
            0,
            0,
            w,
            h,
            host,
            None,
            None,
            None,
        )
        .ok()
    }
    #[test]
    #[ignore = "requires an interactive Explorer desktop"]
    fn snow_host_125() {
        unsafe {
            let host = desktop_host().expect("Explorer desktop");
            let layer = create_layer(host, 64, 64).expect("child surface");
            let parent = GetParent(layer).unwrap();
            let ext = GetWindowLongW(layer, GWL_EXSTYLE) as u32;
            let style = GetWindowLongW(layer, GWL_STYLE) as u32;
            let visible = IsWindowVisible(layer).as_bool();
            let layered = SetLayeredWindowAttributes(layer, COLORREF(0), 255, LWA_COLORKEY);
            let _ = DestroyWindow(layer);
            assert_eq!(parent, host);
            assert_eq!(ext & WS_EX_TOPMOST.0, 0);
            assert_ne!(style & WS_CHILD.0, 0);
            assert!(!visible && layered.is_ok());
        }
    }
    pub(super) unsafe fn run(rx: Receiver<(u8, bool, bool)>) {
        let Some(host) = desktop_host() else {
            // Wait for an Explorer restart, without repeatedly spawning new workers.
            while rx.recv_timeout(Duration::from_secs(4)).is_ok() {
                std::thread::sleep(Duration::from_secs(1));
                if desktop_host().is_some() {
                    return;
                }
            }
            return;
        };
        let mut client = RECT::default();
        if GetClientRect(host, &mut client).is_err() {
            return;
        }
        let (w, h) = (client.right, client.bottom);
        if w <= 0 || h <= 0 {
            return;
        }
        let Some(hwnd) = create_layer(host, w, h) else {
            return;
        };
        if SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_COLORKEY).is_err() {
            let _ = DestroyWindow(hwnd);
            return;
        }
        if GetParent(hwnd).ok() != Some(host)
            || SetWindowPos(hwnd, HWND_TOP, 0, 0, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW).is_err()
        {
            let _ = DestroyWindow(hwnd);
            return;
        }
        let start = Instant::now();
        let mut last = start;
        let mut points: Vec<(i32, i32, i32, bool)> = Vec::with_capacity(100);
        let mut msg = MSG::default();
        let mut cfg = (1, false, false);
        let mut delay = Duration::ZERO;
        let mut heartbeat = Instant::now();
        loop {
            match rx.recv_timeout(delay) {
                Ok(settings) => {
                    cfg = settings;
                    heartbeat = Instant::now();
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) if heartbeat.elapsed() > Duration::from_secs(4) => {
                    break
                }
                _ => {}
            }
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_PAINT && msg.hwnd == hwnd {
                    draw(hwnd, &points, cfg.1);
                } else {
                    let _ = DispatchMessageW(&msg);
                }
            }
            let frame = Duration::from_millis(if cfg.2 { 165 } else { 42 });
            delay = frame.saturating_sub(last.elapsed());
            if !delay.is_zero() {
                continue;
            }
            last = Instant::now();
            delay = frame;
            let t = start.elapsed().as_secs_f32();
            let mut pointer = POINT::default();
            if GetParent(hwnd).ok() != Some(host) {
                break;
            }
            if GetCursorPos(&mut pointer).is_err() || !ScreenToClient(hwnd, &mut pointer).as_bool()
            {
                continue;
            }
            let dirty = |x, y| {
                let _ = InvalidateRect(
                    hwnd,
                    Some(&RECT {
                        left: x - 6,
                        top: y - 8,
                        right: x + 7,
                        bottom: y + 9,
                    }),
                    false,
                );
            };
            for &(x, y, _, _) in &points {
                dirty(x, y);
            }
            points.clear();
            for j in 0..(cfg.0 as usize * 25 + 10) {
                let u = j as f32;
                let r = j % 3 + 1;
                let s = t + u * 14.185;
                let mut x = (u * 139.37 + 19. * (s * 0.9).sin() + t * 11.).rem_euclid(w as f32);
                let mut y =
                    (u * 421.28 + t * (28. + 12. * r as f32)).rem_euclid(h as f32 + 20.) - 10.;
                let dx = x - pointer.x as f32;
                let dy = y - pointer.y as f32;
                let d = dx.hypot(dy);
                if d < 120. {
                    let f = (120. - d) * 0.62 / (d + 1.);
                    x += dx * f;
                    y += dy * f;
                }
                let (x, y) = (x as i32, y as i32);
                dirty(x, y);
                points.push((x, y, r as i32, j % 8 == 0));
            }
            draw(hwnd, &points, cfg.1);
        }
        let _ = DestroyWindow(hwnd);
    }
}
