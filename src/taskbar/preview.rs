//! DWM owns the live pixels. The popup holds registrations only while visible.
use super::*;
use crate::display_layout::Bounds;
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Dwm::*,
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON},
        WindowsAndMessaging::*,
    },
};

struct Thumbnail {
    source: isize,
    pid: u32,
    token: isize,
}

impl Drop for Thumbnail {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.token);
        }
    }
}

fn fit(area: [i32; 4], width: i32, height: i32) -> Option<RECT> {
    let [l, t, r, b] = area;
    if width <= 0 || height <= 0 || r <= l || b <= t {
        return None;
    }
    let ratio = ((r - l) as f64 / width as f64).min((b - t) as f64 / height as f64);
    let w = (width as f64 * ratio).round().max(1.) as i32;
    let h = (height as f64 * ratio).round().max(1.) as i32;
    let left = l + (r - l - w) / 2;
    let top = t + (b - t - h) / 2;
    Some(RECT {
        left,
        top,
        right: left + w,
        bottom: top + h,
    })
}

impl Thumbnail {
    fn register(dest: isize, win: &Window) -> Option<Self> {
        let token = unsafe { DwmRegisterThumbnail(HWND(dest as _), HWND(win.handle as _)).ok()? };
        Some(Self {
            source: win.handle,
            pid: win.pid,
            token,
        })
    }
    fn update(&self, bounds: [i32; 4]) -> Option<()> {
        unsafe {
            let size = DwmQueryThumbnailSourceSize(self.token).ok()?;
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: fit(bounds, size.cx, size.cy)?,
                fVisible: true.into(),
                opacity: 255,
                ..Default::default()
            };
            DwmUpdateThumbnailProperties(self.token, &props).ok()
        }
    }
}

fn describe(win: &Window, fallback: &str) -> Option<(String, bool)> {
    let hwnd = HWND(win.handle as _);
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid != win.pid || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
        if cloaked != 0 {
            return None;
        }
        let mut policy = 0;
        let _ = GetWindowDisplayAffinity(hwnd, &mut policy);
        if policy != WDA_NONE.0 {
            return Some((fallback.to_owned(), false));
        }
        let mut text = [0u16; 256];
        let len = GetWindowTextW(hwnd, &mut text) as usize;
        let title = if len == 0 {
            fallback.to_owned()
        } else {
            String::from_utf16_lossy(&text[..len]).replace(['\n', '\r'], " ")
        };
        Some((title, !IsIconic(hwnd).as_bool()))
    }
}

#[derive(Default)]
struct Intent {
    target: Option<PathBuf>,
    since: Option<Instant>,
    away: Option<Instant>,
    visible: bool,
    dismissed: bool,
}
impl Intent {
    fn tick(&mut self, now: Instant, target: Option<&Path>, inside: bool, cancel: bool) {
        if cancel {
            *self = Self {
                dismissed: true,
                ..Default::default()
            };
            return;
        }
        if target.is_none() {
            self.dismissed = false;
        }
        if self.dismissed {
            return;
        }
        if let Some(path) = target {
            self.away = None;
            if self.target.as_deref() != Some(path) {
                self.target = Some(path.to_owned());
                self.since = Some(now);
                self.visible = false;
            }
            self.visible = self
                .since
                .is_some_and(|t| now.duration_since(t) >= Duration::from_millis(320));
        } else if !self.visible {
            *self = Self::default();
        } else if inside {
            self.away = None;
        } else if now.duration_since(*self.away.get_or_insert(now)) >= Duration::from_millis(210) {
            *self = Self::default();
        }
    }
}

#[derive(Default)]
pub(super) struct Preview {
    intent: Intent,
    links: Vec<Option<Thumbnail>>,
    surface: tray::Surface,
    icons: art::Icons,
    placement: Option<([i32; 4], bool)>,
    handle: isize,
    page: usize,
    anchor: i32,
}

fn geometry(
    work: Bounds,
    dock: [i32; 4],
    anchor: i32,
    bottom: bool,
    scale: f32,
    count: usize,
) -> Option<([i32; 4], usize)> {
    let gap = (8. * scale).round() as i32;
    let avail = work.right - work.left - 2 * gap;
    let slots = ((avail as f32 / scale / 202.).floor() as usize)
        .clamp(1, 3)
        .min(count);
    let w = ((slots as f32 * 220. + 12.) * scale).round() as i32;
    let w = w.min(avail);
    let edge = if bottom {
        dock[1] - gap
    } else {
        dock[1] + dock[3] + gap
    };
    let h = ((if slots < count { 192. } else { 163. }) * scale).round() as i32;
    let h = h.min(if bottom {
        edge - work.top - gap
    } else {
        work.bottom - gap - edge
    });
    if slots == 0 || (w as f32) < 135. * scale || (h as f32) < 108. * scale {
        return None;
    }
    let x = (anchor - w / 2).clamp(work.left + gap, work.right - gap - w);
    Some(([x, if bottom { edge - h } else { edge }, w, h], slots))
}

impl Preview {
    pub(super) fn open(&self) -> bool {
        self.intent.visible
    }
    pub(super) fn close(&mut self) {
        *self = Self::default();
    }

    pub(super) fn show(
        &mut self,
        suffix:&str,
        ctx: &egui::Context,
        items: &[Item],
        over: Option<(usize, i32)>,
        dock: [i32; 4],
        bottom: bool,
        scale: f32,
        work: Bounds,
        exclude: bool,
        look: Look,
        gpu: Gpu<'_>,
    ) -> Option<Window> {
        let cursor = native::cursor();
        let inside = self.placement.is_some_and(|([x, y, w, h], _)| {
            cursor.is_some_and(|(px, py)| {
                let gap = (10. * scale) as i32;
                (x..x + w).contains(&px) && (y - gap..y + h + gap).contains(&py)
            })
        });
        let esc = unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0 };
        let down = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 };
        let target = over.and_then(|(i, anchor)| {
            let row = items.get(i).filter(|r| !r.windows.is_empty())?;
            self.anchor = anchor;
            Some(row.app.target.as_path())
        });
        self.intent
            .tick(Instant::now(), target, inside, esc || down && !inside);
        if !self.intent.visible {
            self.links.clear();
            self.placement = None;
            self.page = 0;
            self.surface = Default::default();
            if self.intent.target.is_some() {
                ctx.request_repaint_after(Duration::from_millis(32));
            }
            return None;
        }
        let Some(row) = items
            .iter()
            .find(|r| Some(&r.app.target) == self.intent.target.as_ref())
        else {
            self.close();
            return None;
        };
        let count = row.windows.len();
        let Some((rect, slots)) = geometry(work, dock, self.anchor, bottom, scale, count) else {
            self.close();
            return None;
        };
        let [x, y, w, h] = rect;
        let pages = count.div_ceil(slots);
        self.page = self.page.min(pages - 1);
        let first = self.page * slots;
        ctx.request_repaint_after(Duration::from_millis(40));
        let size = vec2(w as f32 / scale, h as f32 / scale);
        let title=format!("Jino · Preview{suffix}");
        let builder = egui::ViewportBuilder::default()
            .with_title(&title)
            .with_taskbar(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_active(false)
            .with_visible(false)
            .with_inner_size(size)
            .with_position([x as f32 / scale, y as f32 / scale]);
        let id = egui::ViewportId::from_hash_of(&title);
        let mut chosen = None;
        let mut close = false;
        ctx.show_viewport_immediate(id, builder, |child, _| {
            if child.viewport_id() != id {
                return;
            }
            if self.placement != Some((rect, exclude)) {
                let Some(handle) = native::place(
                    &title,
                    x,
                    y,
                    w,
                    h,
                    exclude,
                    true,
                    Some((native::Popup::Preview, (36. * scale).round() as i32)),
                ) else {
                    self.links.clear();
                    return;
                };
                if self.handle != handle {
                    self.links.clear();
                }
                self.handle = handle;
                self.placement = Some((rect, exclude));
                child.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
            close = child.input(|i| i.viewport().close_requested());
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(child, |ui| {
                    let b = ui.max_rect();
                    let look = self.surface.sync(
                        ui,
                        b,
                        gpu,
                        self.handle,
                        [0, 0, w, h],
                        18. * scale,
                        look,
                        exclude,
                    );
                    let (ink, accent) = view::paint_surface(ui, b, look, 18.);
                    let bottom_pad = if pages > 1 { 32. } else { 6. };
                    let visible = &row.windows[first..(first + slots).min(count)];
                    self.links.resize_with(visible.len(), || None);
                    let pitch = (b.width() - 12.) / slots as f32;
                    for (i, win) in visible.iter().enumerate() {
                        let link = &mut self.links[i];
                        let Some((title, allowed)) = describe(win, &row.app.label) else {
                            *link = None;
                            close = true;
                            continue;
                        };
                        let left = b.left() + 6. + pitch * i as f32;
                        let tile = Rect::from_min_max(
                            pos2(left + 2., b.top() + 6.),
                            pos2(left + pitch - 2., b.bottom() - bottom_pad),
                        );
                        let hit = ui
                            .interact(
                                Rect::from_min_max(tile.min+vec2(0.,28.),tile.max),
                                ui.id().with(("window", win.pid, win.handle)),
                                egui::Sense::click(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if hit.hovered() {
                            ui.painter()
                                .rect_filled(tile, 12., crate::paint::alpha(accent, 0.2));
                        }
                        let caption=ui.interact(Rect::from_min_max(tile.min,pos2(tile.right()-28.,tile.top()+28.)),ui.id().with(("caption",win.pid,win.handle)),egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                        if hit.clicked() || caption.clicked() {
                            chosen = Some(win.clone());
                        }
                        let close_at=pos2(tile.right()-14.,tile.top()+14.);
                        let xhit=ui.interact(Rect::from_center_size(close_at,Vec2::splat(26.)),ui.id().with(("close-preview",win.pid,win.handle)),egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                        if xhit.hovered(){ui.painter().circle_filled(close_at,11.,Color32::from_rgb(207,54,76));}
                        for sign in [-1.,1.] {
                            let d=vec2(4.,4.*sign);
                            ui.painter().line_segment([close_at-d,close_at+d],(1.5,if xhit.hovered(){Color32::WHITE}else{ink}));
                        }
                        if xhit.clicked(){native::request_close(win);close=true;}
                        let mut job = crate::paint::island_text(&title, 11., ink, W::Semibold);
                        job.wrap = egui::text::TextWrapping::truncate_at_width(
                            (tile.width() - 60.).max(1.),
                        );
                        let galley = ui.painter().layout_job(job);
                        let center = pos2(tile.center().x, tile.top() + 14.);
                        ui.painter().galley(
                            center - galley.mesh_bounds.center().to_vec2(),
                            galley,
                            ink,
                        );
                        let area =
                            Rect::from_min_max(tile.min + vec2(7., 29.), tile.max - vec2(7., 7.));
                        if !allowed
                            || link
                                .as_ref()
                                .is_some_and(|t| t.source != win.handle || t.pid != win.pid)
                        {
                            *link = None;
                        }
                        if allowed && link.is_none() {
                            *link = Thumbnail::register(self.handle, win);
                        }
                        let dest = motion::pixels(area, b, w, h);
                        if link.as_ref().and_then(|t| t.update(dest)).is_none() {
                            *link = None;
                            let icon = Rect::from_center_size(area.center(), Vec2::splat(32.));
                            if !self.icons.paint(ui, &row.app.target, icon, 32., true) {
                                visual::glyph(ui, "panels-top-left", icon, ink);
                            }
                        }
                    }
                    if pages > 1 {
                        let axis = b.center_bottom() - vec2(0., 18.);
                        view::ink_text(
                            ui,
                            axis,
                            &format!("{} / {}", self.page + 1, pages),
                            11.,
                            ink,
                            W::Semibold,
                        );
                        for dir in [-1., 1.] {
                            let p = axis + vec2(54. * dir, 0.);
                            let hit = ui
                                .interact(
                                    Rect::from_center_size(p, vec2(30., 24.)),
                                    ui.id().with(dir > 0.),
                                    egui::Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if hit.hovered() {
                                ui.painter()
                                    .circle_filled(p, 11., crate::paint::alpha(ink, 0.14));
                            }
                            ui.painter().add(egui::Shape::line(
                                vec![
                                    p + vec2(-2. * dir, -4.),
                                    p + vec2(2. * dir, 0.),
                                    p + vec2(-2. * dir, 4.),
                                ],
                                (1.5, ink),
                            ));
                            if hit.clicked() {
                                self.page =
                                    (self.page + if dir > 0. { 1 } else { pages - 1 }) % pages;
                                self.links.clear();
                                ctx.request_repaint();
                            }
                        }
                    }
                });
        });
        if close || chosen.is_some() {
            self.close();
            ctx.request_repaint();
        }
        chosen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dwell_bridge_escape_and_switch() {
        let mut m = Intent::default();
        let start = Instant::now();
        let first = Some(Path::new("one"));
        let second = Some(Path::new("two"));
        let time = |n| start + Duration::from_millis(n);
        m.tick(start, first, false, false);
        m.tick(time(319), first, false, false);
        assert!(!m.visible);
        m.tick(time(320), first, false, false);
        assert!(m.visible);
        m.tick(time(330), None, false, false);
        m.tick(time(500), None, true, false);
        m.tick(time(900), None, true, false);
        assert!(m.visible);
        m.tick(time(920), second, false, false);
        assert!(!m.visible);
        m.tick(time(1300), second, false, false);
        assert!(m.visible);
        m.tick(time(1350), second, false, true);
        m.tick(time(1750), second, false, false);
        assert!(!m.visible);
        m.tick(time(1800), None, false, false);
        m.tick(time(1830), first, false, false);
        m.tick(time(2200), first, false, false);
        assert!(m.visible);
        m.tick(time(2300), None, false, false);
        m.tick(time(2520), None, false, false);
        assert!(!m.visible);
    }

    #[test]
    fn preview_geometry_stays_inside_work_area_and_preserves_aspect() {
        for scale in [1., 1.25, 1.5, 2.] {
            let work = Bounds {
                left: -1280,
                top: -50,
                right: 0,
                bottom: 720,
            };
            for bottom in [false, true] {
                let dock = [-1200, if bottom { 600 } else { -30 }, 1100, 96];
                for anchor in [-1279, -600, -10] {
                    assert!(geometry(work, dock, anchor, bottom, scale, 0).is_none());
                    for count in [1, 2, 5, 20] {
                        let ([x, y, w, h], slots) =
                            geometry(work, dock, anchor, bottom, scale, count).unwrap();
                        assert!(
                            x >= work.left
                                && y >= work.top
                                && x + w <= work.right
                                && y + h <= work.bottom
                        );
                        assert!(slots <= 3 && slots <= count);
                        assert!(if bottom {
                            y + h < dock[1]
                        } else {
                            y > dock[1] + dock[3]
                        });
                    }
                }
            }
        }
        let r = fit([10, 10, 210, 110], 900, 1800).unwrap();
        assert_eq!([r.left, r.top, r.right, r.bottom], [85, 10, 135, 110]);
        assert!(fit([10, 10, 210, 110], 0, 0).is_none());
    }
}

#[test]
#[ignore = "Windows desktop with DWM, creates only two private sample windows"]
fn dwm_sample_windows_register_update_and_unregister() {
    use windows::core::w;
    struct Sample(HWND);
    impl Drop for Sample {
        fn drop(&mut self) { unsafe { let _ = DestroyWindow(self.0); } }
    }
    let sample = || Sample(unsafe {
        CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), w!("Jino sample"),
            WS_POPUP | WS_VISIBLE, -32000, -32000, 300, 180, None, None, None, None).unwrap()
    });
    let dest = sample();
    let source = sample();
    let mut win = Window { handle: source.0.0 as isize, pid: std::process::id(), path: PathBuf::new() };
    let title = describe(&win, "sample").unwrap();
    assert_eq!(title, (String::from("Jino sample"), true));
    let thumb = Thumbnail::register(dest.0.0 as isize, &win).unwrap();
    thumb.update([10,10,250,160]).unwrap();
    thumb.update([15,35,160,110]).unwrap();
    let token = thumb.token;
    drop(thumb);
    assert!(unsafe { DwmQueryThumbnailSourceSize(token) }.is_err());
    win.pid += 1;
    assert!(describe(&win, "sample").is_none());
    drop(source);
    win.pid -= 1;
    assert!(describe(&win, "sample").is_none());
}
