//! Only send back a bit. No screenshots leave the worker or persist after a probe.
use super::{rect, window_pid};
use std::{
    cell::RefCell,
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS},
    UI::WindowsAndMessaging::{GetWindowDisplayAffinity, PW_RENDERFULLCONTENT},
};
const TILE: usize = 24;
fn edges(px: &[u32], w: usize, h: usize) -> Option<bool> {
    let sentinel = 0x5c5c5c5c;
    let mut valid = false;
    let diff = |a: u32, b: u32| -> bool {
        if a == sentinel || b == sentinel {
            return false;
        }
        [0, 8, 16]
            .into_iter()
            .any(|s: u32| ((a >> s) & 255).abs_diff((b >> s) & 255) >= 31)
    };
    for y in (0..h).step_by(TILE) {
        for x in (0..w).step_by(TILE) {
            let mut across = 0;
            let mut down = 0;
            for j in y..(y + TILE).min(h) {
                for i in x..(x + TILE).min(w) {
                    let n = j * w + i;
                    let p = px[n];
                    valid |= p != sentinel && p & 0xffffff != 0;
                    if i > 0 && diff(p, px[n - 1]) {
                        across += 1;
                    }
                    if j > 0 && diff(p, px[n - w]) {
                        down += 1;
                    }
                    if across >= 7 || down >= 7 || across + down >= 10 {
                        return Some(true);
                    }
                }
            }
        }
    }
    valid.then_some(false)
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Probe {
    handle: isize,
    pid: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
unsafe fn inspect(q: Probe) -> Option<bool> {
    let hwnd = HWND(q.handle as _);
    if window_pid(hwnd) != q.pid {
        return None;
    }
    let mut affinity = 0;
    if GetWindowDisplayAffinity(hwnd, &mut affinity).is_ok() && affinity != 0 {
        return None;
    }
    let dc = CreateCompatibleDC(None);
    if dc.is_invalid() {
        return None;
    }
    let mut bits = std::ptr::null_mut();
    let fmt = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: q.w,
            biHeight: -q.h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut result = None;
    if let Ok(bmp) = CreateDIBSection(dc, &fmt, DIB_RGB_COLORS, &mut bits, None, 0) {
        let old = SelectObject(dc, bmp);
        if !bits.is_null() && !old.is_invalid() {
            let count = (q.w * q.h) as usize;
            std::ptr::write_bytes(bits.cast::<u8>(), 0x5c, count * 4);
            let _ = SetViewportOrgEx(dc, -q.x, -q.y, None);
            if PrintWindow(hwnd, dc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool() {
                let _ = GdiFlush();
                result = edges(
                    std::slice::from_raw_parts(bits.cast::<u32>(), count),
                    q.w as usize,
                    q.h as usize,
                );
            }
        }
        let _ = SelectObject(dc, old);
        let _ = DeleteObject(bmp);
    }
    let _ = DeleteDC(dc);
    result
}
#[derive(Default)]
struct Latch {
    on: bool,
    hits: u8,
    misses: u8,
}
impl Latch {
    fn take(&mut self, sample: Option<bool>) {
        match sample {
            None => {
                self.on = true;
                self.misses = 0;
                self.hits = 0;
            }
            Some(true) => {
                self.hits = self.hits.saturating_add(1);
                self.misses = 0;
                if self.hits >= 2 {
                    self.on = true;
                }
            }
            Some(false) => {
                self.misses = self.misses.saturating_add(1);
                self.hits = 0;
                if self.misses >= 5 {
                    self.on = false;
                }
            }
        }
    }
}
struct Scanner {
    tx: SyncSender<Probe>,
    rx: Receiver<(Probe, Option<bool>)>,
    pending: Option<Instant>,
    last: Option<Probe>,
    latch: Latch,
}
impl Scanner {
    fn new() -> Option<Self> {
        let (tx, work) = mpsc::sync_channel(1);
        let (answer, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("island-overlap".into())
            .spawn(move || {
                while let Ok(q) = work.recv() {
                    let sample = unsafe { inspect(q) };
                    if answer.send((q, sample)).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            tx,
            rx,
            pending: None,
            last: None,
            latch: Latch::default(),
        })
    }
    fn check(&mut self, key: Probe) -> bool {
        if self.last != Some(key) {
            self.latch.hits = 0;
            self.latch.misses = 0;
            self.last = Some(key);
        }
        if let Ok((q, answer)) = self.rx.try_recv() {
            self.pending = None;
            if q == key {
                self.latch.take(answer);
            }
        }
        if self.pending.is_none() {
            if self.tx.try_send(key).is_err() {
                return true;
            }
            self.pending = Some(Instant::now());
        }
        self.latch.on
            || self
                .pending
                .is_some_and(|s| s.elapsed() > Duration::from_millis(620))
    }
}
thread_local! {static SCAN:RefCell<Option<Scanner>>=const{RefCell::new(None)};}
pub(super) fn reset() {
    SCAN.with(|s| {
        if let Some(v) = s.borrow_mut().as_mut() {
            v.last = None;
            v.latch = Latch::default()
        }
    });
}
pub(super) unsafe fn overlap(h: HWND, (l, t, r, b): (f32, f32, f32, f32)) -> bool {
    let Some(RECT {
        left,
        top,
        right,
        bottom,
    }) = rect(h)
    else {
        return true;
    };
    let x = (l.floor() as i32).max(left);
    let y = (t.floor() as i32).max(top);
    let w = right.min(r.ceil() as i32) - x;
    let height = bottom.min(b.ceil() as i32) - y;
    if w <= 0 || height <= 0 {
        reset();
        return false;
    }
    if w as i64 * height as i64 > 2_000_000 {
        return true;
    }
    let key = Probe {
        handle: h.0 as isize,
        pid: window_pid(h),
        x: x - left,
        y: y - top,
        w,
        h: height,
    };
    SCAN.with(|s| {
        let mut slot = s.borrow_mut();
        if slot.is_none() {
            *slot = Scanner::new();
        }
        slot.as_mut().is_none_or(|s| s.check(key))
    })
}
#[test]
fn tile_seams_and_transient_caret() {
    let mut pixels = vec![0x131313; 49 * 49];
    assert_eq!(edges(&pixels, 49, 49), Some(false));
    for y in 0..49 {
        for x in 0..49 {
            pixels[y * 49 + x] = if x < 24 { 0x111111 } else { 0x777777 };
        }
    }
    assert_eq!(edges(&pixels, 49, 49), Some(true));
    pixels[0..24 * 49].fill(0xeeeeee);
    pixels[24 * 49..].fill(0x222222);
    assert_eq!(edges(&pixels, 49, 49), Some(true));
    assert_eq!(edges(&[0; 49], 7, 7), None);
    let mut state = Latch::default();
    state.take(Some(true));
    assert!(!state.on);
    state.take(Some(true));
    assert!(state.on);
    for _ in 0..4 {
        state.take(Some(false));
    }
    assert!(state.on);
    state.take(Some(false));
    assert!(!state.on);
}
