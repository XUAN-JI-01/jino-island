use super::{
    scene::{opacity, Backdrop, Placement, DURATION},
    Request,
};
use crate::app::ShiftOccasion;
use std::{ffi::c_void, time::Instant};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::*,
        System::{
            LibraryLoader::GetModuleHandleW,
            RemoteDesktop::{
                WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
                NOTIFY_FOR_THIS_SESSION,
            },
        },
        UI::{
            HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT, VK_ESCAPE,
            },
            WindowsAndMessaging::*,
        },
    },
};

const CLASS: PCWSTR = w!("Dabai.ShiftScene.1");
const TIMER: usize = 1;
const ESCAPE_ID: i32 = 2;
const MOUSE_LEAVE: u32 = 0x02A3;

fn desktop_rect(owner: HWND) -> Option<RECT> {
    if owner.is_invalid() || !unsafe { IsWindow(owner) }.as_bool() {
        return None;
    }
    let display = unsafe { MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if display.is_invalid() || !unsafe { GetMonitorInfoW(display, &mut info) }.as_bool() {
        return None;
    }
    (info.rcMonitor.right > info.rcMonitor.left && info.rcMonitor.bottom > info.rcMonitor.top)
        .then_some(info.rcMonitor)
}

fn bitmap_info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

struct Sprite {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
    context: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut c_void,
}
impl Sprite {
    fn new(place: Placement) -> Option<Self> {
        let h = place.h.clamp(5, 800) as usize;
        let w = (h * 4 / 5).max(4);
        let mut rgba = Vec::new();
        rgba.try_reserve_exact(4 * w * h).ok()?;
        rgba.resize(4 * w * h, 0);
        let context = unsafe { CreateCompatibleDC(None) };
        if context.is_invalid() {
            return None;
        }
        let mut tile = Self {
            w,
            h,
            rgba,
            context,
            bitmap: HBITMAP::default(),
            previous: HGDIOBJ::default(),
            bits: std::ptr::null_mut(),
        };
        tile.bitmap = unsafe {
            CreateDIBSection(
                context,
                &bitmap_info(w as i32, h as i32),
                DIB_RGB_COLORS,
                &mut tile.bits,
                None,
                0,
            )
        }
        .ok()?;
        if tile.bits.is_null() {
            return None;
        }
        tile.previous = unsafe { SelectObject(context, tile.bitmap) };
        if tile.previous.is_invalid() {
            return None;
        }
        Some(tile)
    }
    fn update(
        &mut self,
        scene: ShiftOccasion,
        time: f32,
        gaze: [f32; 2],
        reaction: f32,
        reduced: bool,
    ) {
        self.rgba.fill(0);
        crate::shift_mascot::draw(
            &mut self.rgba,
            self.w,
            self.h,
            scene,
            time,
            gaze,
            reaction,
            reduced,
        );
        let destination =
            unsafe { std::slice::from_raw_parts_mut(self.bits.cast::<u8>(), self.rgba.len()) };
        for (rgba, bgra) in self
            .rgba
            .chunks_exact(4)
            .zip(destination.chunks_exact_mut(4))
        {
            let a = u16::from(rgba[3]);
            let premultiply = |v| ((u16::from(v) * a + 127) / 255) as u8;
            bgra.copy_from_slice(&[
                premultiply(rgba[2]),
                premultiply(rgba[1]),
                premultiply(rgba[0]),
                rgba[3],
            ]);
        }
    }
    fn hit(&self, p: Placement, x: i32, y: i32) -> bool {
        if x < p.x || x >= p.x + p.w || y < p.y || y >= p.y + p.h {
            return false;
        }
        let row = (y - p.y) as usize * self.h / p.h as usize;
        let col = (x - p.x) as usize * self.w / p.w as usize;
        self.rgba[(row * self.w + col) * 4 + 3] >= 48
    }
    fn paint(&self, dest: HDC, p: Placement) {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let _ = AlphaBlend(
                dest,
                p.x,
                p.y,
                p.w,
                p.h,
                self.context,
                0,
                0,
                self.w as i32,
                self.h as i32,
                blend,
            );
        }
    }
}
impl Drop for Sprite {
    fn drop(&mut self) {
        unsafe {
            if !self.previous.is_invalid() {
                SelectObject(self.context, self.previous);
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap);
            }
            let _ = DeleteDC(self.context);
        }
    }
}

struct TextLine {
    font: HFONT,
    text: Vec<u16>,
    color: COLORREF,
    y: i32,
    height: i32,
}
impl TextLine {
    fn new(text: &str, height: i32, center_y: i32, weight: u32, color: COLORREF) -> Self {
        // Chinese fallback remains available when the locale is English.
        let font = unsafe {
            CreateFontW(
                -height,
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                0,
                0,
                ANTIALIASED_QUALITY.0 as u32,
                0,
                w!("Microsoft YaHei UI"),
            )
        };
        Self {
            font,
            text: text.encode_utf16().collect(),
            color,
            y: center_y - height,
            height: height * 2,
        }
    }
    fn paint(&mut self, dc: HDC, width: i32) {
        unsafe {
            let old = if self.font.is_invalid() {
                None
            } else {
                Some(SelectObject(dc, self.font))
            };
            let previous = SetTextColor(dc, self.color);
            let mut area = RECT {
                left: 0,
                top: self.y,
                right: width,
                bottom: self.y + self.height,
            };
            DrawTextW(
                dc,
                &mut self.text,
                &mut area,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SetTextColor(dc, previous);
            if let Some(old) = old {
                SelectObject(dc, old);
            }
        }
    }
}
impl Drop for TextLine {
    fn drop(&mut self) {
        if !self.font.is_invalid() {
            unsafe {
                let _ = DeleteObject(self.font);
            }
        }
    }
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | ((g as u32) << 8) | ((b as u32) << 16))
}

struct Player {
    width: i32,
    height: i32,
    scene: ShiftOccasion,
    reduced: bool,
    background: Backdrop,
    actor: Sprite,
    place: Placement,
    title: TextLine,
    wages: Option<(std::sync::Arc<crate::payroll::SceneWages>, TextLine)>,
    wage_second: i64,
    hint: TextLine,
    acknowledgement: TextLine,
    start: Instant,
    click: Option<f32>,
    gaze: [f32; 2],
    last_alpha: Option<u8>,
    escape_down: bool,
    last_lock_check: f32,
    locked: bool,
    tracking_pointer: bool,
    shown: bool,
    escape_registered: bool,
}
impl Player {
    #[cfg(test)]
    fn new(w: i32, h: i32, scene: ShiftOccasion, reduced: bool) -> Option<Self> {
        Self::with_options(w,h,scene,reduced,Default::default())
    }
    fn with_options(w: i32, h: i32, scene: ShiftOccasion, reduced: bool, options: crate::app::SceneOptions) -> Option<Self> {
        let place = Placement::actor(w, h);
        let (title, invitation, reply, foreground, secondary) = match scene {
            ShiftOccasion::OffWork => (
                crate::tr!("下班了", "Time to clock out"),
                crate::tr!(
                    "点Jino击掌 · 点击空白处或按 Esc 退出",
                    "High-five Jino · Click outside or press Esc to close"
                ),
                crate::tr!("击掌！明天见", "High five! See you tomorrow"),
                rgb(247, 230, 206),
                rgb(212, 214, 223),
            ),
            ShiftOccasion::FocusComplete => (crate::tr!("专注完成，休息一下","Focus complete. Take a break."), crate::tr!("轻点 Jino 庆祝 · Esc 退出","Tap Jino to celebrate · Esc to close"), crate::tr!("这一段完成了","One session complete"), rgb(255,244,218),rgb(241,218,185)),
            ShiftOccasion::BreakComplete => (crate::tr!("休息结束，准备专注","Break complete. Ready to focus?"), crate::tr!("轻点 Jino 打招呼 · Esc 退出","Tap Jino to say hello · Esc to close"), crate::tr!("准备好了","Ready"),rgb(221,250,239),rgb(186,228,212)),
            ShiftOccasion::Water => (crate::tr!("喝口水吧","Time for water"), crate::tr!("轻点 Jino 碰杯 · Esc 退出","Tap Jino to toast · Esc to close"), crate::tr!("干杯！","Cheers!"), rgb(229,250,251),rgb(182,226,231)),
            ShiftOccasion::Stand => (crate::tr!("起身活动一下","Time to stretch"), crate::tr!("轻点 Jino 打个招呼 · Esc 退出","Tap Jino to say hello · Esc to close"), crate::tr!("慢慢伸个懒腰","Take a good stretch"),rgb(255,245,215),rgb(244,223,190)),
            ShiftOccasion::Lunch => (
                crate::tr!("午餐时间", "Time for lunch"),
                crate::tr!(
                    "点Jino一起开饭 · 点击空白处或按 Esc 退出",
                    "Join Jino for lunch · Click outside or press Esc to close"
                ),
                crate::tr!("趁热吃吧", "Enjoy it while it’s warm"),
                rgb(66, 45, 33),
                rgb(78, 53, 39),
            ),
        };
        let em = (h as f32 * 0.058)
            .min(w as f32 * 0.091)
            .clamp(19., 110.)
            .round() as i32;
        let small = (h as f32 * 0.022)
            .min(w as f32 * 0.038)
            .clamp(11., 34.)
            .round() as i32;
        let mut actor = Sprite::new(place)?;
        actor.update(scene, 0., [0.; 2], 0., reduced);
        Some(Self {
            width: w,
            height: h,
            scene,
            reduced,
            background: Backdrop::styled(w, h, scene, options.style)?,
            wages: options.wages.map(|wages| (wages,TextLine::new("",small+2,(h as f32*0.238) as i32,600,foreground))),
            wage_second: i64::MIN,
            actor,
            place,
            title: TextLine::new(title, em, (h as f32 * 0.152) as i32, 600, foreground),
            hint: TextLine::new(invitation, small, (h as f32 * 0.876) as i32, 400, secondary),
            acknowledgement: TextLine::new(
                reply,
                small + 1,
                (h as f32 * 0.876) as i32,
                600,
                foreground,
            ),
            start: Instant::now(),
            click: None,
            gaze: [0.; 2],
            last_alpha: None,
            escape_down: false,
            last_lock_check: 0.,
            locked: false,
            tracking_pointer: false,
            shown: false,
            escape_registered: false,
        })
    }
    fn time(&self) -> f32 {
        self.start.elapsed().as_secs_f32()
    }
    fn reaction(&self, t: f32) -> f32 {
        self.click.map_or(0., |when| {
            let a = (1. - (t - when) / 1.1).clamp(0., 1.);
            a * a
        })
    }
    fn paint(&mut self, dc: HDC) {
        if dc.is_invalid() {
            return;
        }
        let time = self.time();
        let reaction = self.reaction(time);
        let (w, h) = (self.background.width as i32, self.background.height as i32);
        if let Some((wages,line)) = &mut self.wages {
            let now = chrono::Local::now();
            if now.timestamp() != self.wage_second {
                self.wage_second = now.timestamp();
                line.text.clear();
                if let Some((amount, progress)) = wages.current(now) {
                    line.text.extend(crate::tr!("本班已挣 ¥{amount}", "Earned this shift · ¥{amount}";amount=amount).encode_utf16());
                    self.background.pay_progress = Some(progress);
                }
            }
        }
        let image = self.background.render(time, self.reduced, reaction);
        unsafe {
            SetStretchBltMode(dc, HALFTONE);
            let _ = SetBrushOrgEx(dc, 0, 0, None);
            StretchDIBits(
                dc,
                0,
                0,
                self.width,
                self.height,
                0,
                0,
                w,
                h,
                Some(image.as_ptr().cast()),
                &bitmap_info(w, h),
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
        self.actor
            .update(self.scene, time, self.gaze, reaction, self.reduced);
        self.actor.paint(dc, self.place);
        unsafe {
            SetBkMode(dc, TRANSPARENT);
        }
        self.title.paint(dc, self.width);
        if let Some((_, line)) = &mut self.wages { line.paint(dc,self.width); }
        if self.click.is_some() {
            self.acknowledgement.paint(dc, self.width);
        } else {
            self.hint.paint(dc, self.width);
        }
    }
    fn move_gaze(&mut self, x: i32, y: i32) -> bool {
        let next = self.place.gaze(x, y);
        let changed = (self.gaze[0] - next[0]).abs() + (self.gaze[1] - next[1]).abs() > 0.015;
        if changed {
            for (v, target) in self.gaze.iter_mut().zip(next) {
                *v += (target - *v) * if self.reduced {1.} else {0.36};
            }
        }
        changed
    }
    fn clicked(&mut self, x: i32, y: i32) -> bool {
        if !self.actor.hit(self.place, x, y) {
            return false;
        }
        self.move_gaze(x, y);
        self.click = Some(self.time());
        true
    }
}

fn coords(p: LPARAM) -> (i32, i32) {
    (p.0 as i16 as i32, (p.0 >> 16) as i16 as i32)
}
fn redraw(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}
fn close_soon(hwnd: HWND) {
    unsafe {
        let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

// A boxed Player is owned by the worker and remains alive until WM_NCDESTROY.
// Posting close instead of destroying in input dispatch avoids reentrant mutable borrows.
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let create = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Player;
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER);
            if !state.is_null() && (*state).escape_registered {
                let _ = UnregisterHotKey(hwnd, ESCAPE_ID);
            }
            let _ = WTSUnRegisterSessionNotification(hwnd);
            if !state.is_null() && (*state).shown {
                PostQuitMessage(0);
            }
            return LRESULT(0);
        }
        _ => (),
    }
    if state.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            (*state).paint(dc);
            let _ = EndPaint(hwnd, &ps);
        }
        WM_PRINTCLIENT => {
            (*state).paint(HDC(wparam.0 as *mut c_void));
        }
        WM_MOUSEMOVE => {
            let (x, y) = coords(lparam);
            let changed = (*state).move_gaze(x, y);
            if !(*state).tracking_pointer {
                use windows::Win32::UI::Input::KeyboardAndMouse::{
                    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
                };
                let mut tracking = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                (*state).tracking_pointer = TrackMouseEvent(&mut tracking).is_ok();
            }
            if changed && (*state).reduced {
                redraw(hwnd);
            }
        }
        MOUSE_LEAVE => {
            (*state).gaze = [0.; 2];
            (*state).tracking_pointer = false;
            redraw(hwnd);
        }
        WM_LBUTTONDOWN => {
            let (x, y) = coords(lparam);
            if (*state).clicked(x, y) {
                redraw(hwnd);
            } else {
                close_soon(hwnd);
            }
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => close_soon(hwnd),
        WM_HOTKEY if wparam.0 == ESCAPE_ID as usize => close_soon(hwnd),
        WM_DISPLAYCHANGE => close_soon(hwnd),
        WM_WTSSESSION_CHANGE if wparam.0 as u32 == WTS_SESSION_LOCK => {
            (*state).locked = true;
            close_soon(hwnd);
        }
        WM_SETCURSOR if lparam.0 as u16 == HTCLIENT as u16 => {
            let mut point = POINT::default();
            let hand = GetCursorPos(&mut point).is_ok()
                && ScreenToClient(hwnd, &mut point).as_bool()
                && (*state).actor.hit((*state).place, point.x, point.y);
            if let Ok(cursor) = LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }) {
                SetCursor(cursor);
            }
            return LRESULT(1);
        }
        WM_TIMER if wparam.0 == TIMER => {
            let player = &mut *state;
            let elapsed = player.time();
            if elapsed >= DURATION {
                close_soon(hwnd);
                return LRESULT(0);
            }
            if elapsed - player.last_lock_check >= 0.55 {
                player.last_lock_check = elapsed;
                if crate::system::screen_locked() {
                    player.locked = true;
                    close_soon(hwnd);
                    return LRESULT(0);
                }
            }
            if !player.escape_registered {
                let escape = GetAsyncKeyState(VK_ESCAPE.0 as i32);
                let pressed = escape < 0;
                if !player.escape_down && (pressed || escape & 1 != 0) {
                    close_soon(hwnd);
                    return LRESULT(0);
                }
                player.escape_down = pressed;
            }
            let alpha = opacity(elapsed, player.reduced);
            if player.last_alpha != Some(alpha) {
                player.last_alpha = Some(alpha);
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
            }
            let reacting = player.click.is_some();
            if player.click.is_some_and(|t| elapsed - t >= 1.1) {
                player.click = None;
            }
            let mut pt=POINT::default();
            let gaze_moved = GetCursorPos(&mut pt).is_ok() && ScreenToClient(hwnd,&mut pt).as_bool() && player.move_gaze(pt.x,pt.y);
            if !player.reduced || reacting || gaze_moved || player.wages.is_some() && chrono::Local::now().timestamp()!=player.wage_second {
                redraw(hwnd);
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    LRESULT(0)
}

fn create(player: &mut Player, rect: RECT) -> Option<HWND> {
    let module = HINSTANCE(unsafe { GetModuleHandleW(None) }.ok()?.0);
    let class = WNDCLASSW {
        hInstance: module,
        lpfnWndProc: Some(window_proc),
        lpszClassName: CLASS,
        ..Default::default()
    };
    // RegisterClass returns zero when the same class is already installed in this process.
    unsafe {
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            CLASS,
            w!("Jino的小岛"),
            WS_POPUP,
            rect.left,
            rect.top,
            player.width,
            player.height,
            None,
            None,
            module,
            Some((player as *mut Player).cast()),
        )
        .ok()
    }
}

pub(super) fn present(request: Request) -> bool {
    let owner = HWND(request.owner as *mut c_void);
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let Some(rect) = desktop_rect(owner) else {
        return false;
    };
    let Some(mut player) = Player::with_options(
        rect.right - rect.left,
        rect.bottom - rect.top,
        request.scene,
        request.reduced_motion,
        request.options,
    ) else {
        return false;
    };
    if crate::system::screen_locked() {
        return true;
    }
    let Some(hwnd) = create(&mut player, rect) else {
        return false;
    };
    unsafe {
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        // Never briefly show the unpainted backing surface.
        if SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA).is_err()
            || SetTimer(hwnd, TIMER, if player.reduced { 42 } else { 33 }, None) == 0
        {
            let _ = DestroyWindow(hwnd);
            return false;
        }
        let mut point = POINT::default();
        if GetCursorPos(&mut point).is_ok() {
            player.move_gaze(point.x - rect.left, point.y - rect.top);
        }
        player.escape_down = GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0;
        player.start = Instant::now();
        if crate::system::screen_locked() {
            let _ = DestroyWindow(hwnd);
            return true;
        }
        if SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            rect.left,
            rect.top,
            player.width,
            player.height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
        .is_err()
        {
            let _ = DestroyWindow(hwnd);
            return false;
        }
        player.shown = true;
        // A short Escape press is delivered without transferring activation from the working app.
        player.escape_registered =
            RegisterHotKey(hwnd, ESCAPE_ID, MOD_NOREPEAT, VK_ESCAPE.0 as u32).is_ok();
        redraw(hwnd);
        let _ = UpdateWindow(hwnd);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if IsWindow(hwnd).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
    player.locked
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetGuiResources, GR_GDIOBJECTS};

    #[test]
    #[ignore = "Export the two complete native focus reminder frames for visual review"]
    fn focus_reminder_visual_review() {
        let dir = std::path::PathBuf::from(std::env::var_os("DABAI_SCENE_REVIEW_DIR").unwrap());
        let (width, height) = (960, 540);
        for (scene, name) in [(ShiftOccasion::FocusComplete, "focus-complete"), (ShiftOccasion::BreakComplete, "break-complete")] {
            let mut player = Player::new(width, height, scene, true).unwrap();
            unsafe {
                let dc = CreateCompatibleDC(None);
                assert!(!dc.is_invalid());
                let mut bits = std::ptr::null_mut();
                let bitmap = CreateDIBSection(dc, &bitmap_info(width,height), DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
                let old = SelectObject(dc, bitmap);
                player.paint(dc);
                let _ = windows::Win32::Graphics::Gdi::GdiFlush();
                let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize);
                let rgb: Vec<_> = pixels.chunks_exact(4).flat_map(|px| [px[2], px[1], px[0]]).collect();
                SelectObject(dc, old);
                let _ = DeleteObject(bitmap);
                let _ = DeleteDC(dc);
                image::save_buffer(dir.join(format!("{name}.png")), &rgb, width as u32, height as u32, image::ColorType::Rgb8).unwrap();
            }
        }
    }

    fn finish_posted_close(hwnd: HWND) {
        unsafe {
            let mut msg = MSG::default();
            assert!(PeekMessageW(&mut msg, hwnd, WM_CLOSE, WM_CLOSE, PM_REMOVE).as_bool());
            DispatchMessageW(&msg);
        }
    }
    #[test]
    fn transparent_actor_pixels_dismiss_and_the_body_accepts_repeated_clicks() {
        for scene in [ShiftOccasion::Lunch, ShiftOccasion::OffWork, ShiftOccasion::FocusComplete, ShiftOccasion::BreakComplete] {
            let mut p = Player::new(640, 360, scene, false).unwrap();
            let center = p.place;
            let x = center.x + center.w / 2;
            let y = center.y + center.h / 2;
            assert!(p.clicked(x, y));
            assert!(p.clicked(x + 2, y + 2));
            assert!(p.reaction(p.time()) > 0.9);
            assert!(!p.clicked(center.x, center.y));
        }
    }
    #[test]
    fn hidden_windows_handle_escape_and_clicks_and_release_gdi_objects() {
        // These windows are deliberately never shown, even on an unlocked desktop.
        let output = std::thread::spawn(|| {
            let rect = RECT {
                left: 0,
                top: 0,
                right: 320,
                bottom: 240,
            };
            let count = || unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) };
            let resources = count();
            for index in 0..8 {
                let mut player = Player::new(
                    320,
                    240,
                    [ShiftOccasion::Lunch, ShiftOccasion::OffWork, ShiftOccasion::FocusComplete, ShiftOccasion::BreakComplete][index % 4],
                    true,
                )
                .unwrap();
                let hwnd = create(&mut player, rect).unwrap();
                assert!(!unsafe { IsWindowVisible(hwnd) }.as_bool());
                let center = player.place;
                let x = center.x + center.w / 2;
                let y = center.y + center.h / 2;
                unsafe {
                    SendMessageW(
                        hwnd,
                        WM_LBUTTONDOWN,
                        WPARAM(0),
                        LPARAM((x | (y << 16)) as isize),
                    );
                    assert!(IsWindow(hwnd).as_bool());
                    assert!(player.click.is_some());
                    if index % 2 == 0 {
                        SendMessageW(hwnd, WM_KEYDOWN, WPARAM(VK_ESCAPE.0 as usize), LPARAM(0));
                    } else {
                        SendMessageW(hwnd, WM_LBUTTONDOWN, WPARAM(0), LPARAM(0));
                    }
                }
                finish_posted_close(hwnd);
                assert!(!unsafe { IsWindow(hwnd) }.as_bool());
            }
            (resources, count())
        })
        .join()
        .unwrap();
        assert!(
            output.1 <= output.0 + 2,
            "GDI objects before/after: {output:?}"
        );
    }
}
