//! Settings is a separate top-level window. Its origin is saved in desktop pixels
//! and its client size in logical points so a change of monitor scale can be reapplied.
use eframe::egui::{self, Pos2, Rect, Vec2, ViewportCommand};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Placement {
    position: [f32; 2],
    size: [f32; 2],
}
impl Placement {
    fn usable(self) -> bool {
        let pos = Pos2::from(self.position);
        let size = Vec2::from(self.size);
        pos.is_finite() && size.is_finite() && size.x > 0. && size.y > 0.
    }
}
#[derive(Clone, Copy)]
struct Area {
    rect: Rect,
    scale: f32,
}
struct Fit {
    placement: Placement,
    scale: f32,
    minimum: Vec2,
}
fn fit(saved: Placement, areas: &[Area], frame: Vec2) -> Option<Fit> {
    if !saved.usable() || !frame.is_finite() {
        return None;
    }
    let anchor = Pos2::from(saved.position);
    let valid = areas.iter().filter(|area| {
        area.scale.is_finite()
            && area.scale > 0.
            && area.rect.is_finite()
            && area.rect.is_positive()
    });
    let mut best = None;
    let mut best_overlap = -1.;
    for area in valid {
        if area.rect.contains(anchor) {
            best = Some(area);
            break;
        }
        let occupied = Rect::from_min_size(anchor, (Vec2::from(saved.size) + frame) * area.scale);
        let visible = occupied.intersect(area.rect).size().max(Vec2::ZERO);
        let score = visible.x * visible.y;
        if score > best_overlap {
            best = Some(area);
            best_overlap = score;
        }
    }
    let area = best?;
    let chrome = frame.max(Vec2::ZERO);
    let usable = (area.rect.size() / area.scale - chrome).max(Vec2::splat(1.));
    let minimum = usable.min(egui::vec2(600., 450.));
    let size = Vec2::from(saved.size).clamp(minimum, usable);
    let last = (area.rect.max - (size + chrome) * area.scale).max(area.rect.min);
    Some(Fit {
        scale: area.scale,
        minimum,
        placement: Placement {
            size: size.into(),
            position: anchor.clamp(area.rect.min, last).into(),
        },
    })
}
#[derive(Default)]
pub(crate) struct State {
    path: Option<PathBuf>,
    saved: Option<Placement>,
    current: Option<Placement>,
    opened: bool,
}
fn read_record(path: &Path) -> Option<Placement> {
    let f = File::open(path).ok()?;
    let mut bytes = Vec::with_capacity(128);
    f.take(4097).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 4096 {
        return None;
    }
    serde_json::from_slice::<Placement>(&bytes)
        .ok()
        .filter(|p| p.usable())
}
impl State {
    pub(crate) fn load() -> Self {
        #[cfg(test)]
        {
            Self::default()
        }
        #[cfg(not(test))]
        {
            Self::load_at(crate::model::config_dir().join("settings-window.json"))
        }
    }
    fn load_at(path: PathBuf) -> Self {
        let saved = read_record(&path);
        Self {
            current: saved,
            saved,
            path: Some(path),
            opened: false,
        }
    }
    pub(crate) fn open(&mut self) -> bool {
        !std::mem::replace(&mut self.opened, true)
    }
    pub(crate) fn close(&mut self) -> bool {
        if !self.opened {
            return false;
        }
        self.opened = false;
        self.persist();
        true
    }
    pub(crate) fn restore(
        &self,
        ctx: &egui::Context,
        connected: &[crate::display_layout::Display],
    ) -> bool {
        if self.current.is_none() || ctx.viewport_id() == egui::ViewportId::ROOT {
            return false;
        }
        let detected;
        let monitors = if connected.is_empty() {
            detected = crate::display_layout::connected();
            &detected[..]
        } else {
            connected
        };
        let mut areas = Vec::with_capacity(monitors.len());
        for monitor in monitors {
            let r = monitor.work;
            let area = Area {
                rect: Rect::from_min_max(
                    egui::pos2(r.left as f32, r.top as f32),
                    egui::pos2(r.right as f32, r.bottom as f32),
                ),
                scale: monitor.scale(ctx.zoom_factor()),
            };
            if monitor.primary {
                areas.insert(0, area);
            } else {
                areas.push(area);
            }
        }
        self.restore_in(ctx, &areas)
    }
    fn restore_in(&self, ctx: &egui::Context, areas: &[Area]) -> bool {
        let Some(saved) = self.current else {
            return false;
        };
        if ctx.viewport_id() == egui::ViewportId::ROOT {
            return false;
        }
        let frame = ctx
            .input(|input| {
                let v = input.viewport();
                Some(v.outer_rect?.size() - v.inner_rect?.size())
            })
            .unwrap_or(egui::vec2(16., 40.));
        let Some(target) = fit(saved, areas, frame) else {
            return false;
        };
        let source_scale = ctx.pixels_per_point();
        let factor = target.scale / source_scale;
        for command in [
            ViewportCommand::OuterPosition(Pos2::from(target.placement.position) / source_scale),
            ViewportCommand::MinInnerSize(target.minimum * factor),
            ViewportCommand::InnerSize(Vec2::from(target.placement.size) * factor),
        ] {
            ctx.send_viewport_cmd(command);
        }
        ctx.request_repaint();
        true
    }
    pub(crate) fn observe(&mut self, ctx: &egui::Context) {
        if ctx.viewport_id() == egui::ViewportId::ROOT {
            return;
        }
        let scale = ctx.pixels_per_point();
        let normal = ctx.input(|input| {
            let info = input.viewport();
            if info.maximized == Some(true) || info.minimized == Some(true) {
                return None;
            }
            Some(Placement {
                position: (info.outer_rect?.min * scale).into(),
                size: info.inner_rect?.size().into(),
            })
        });
        if let Some(observed) = normal.filter(|p| p.usable()) {
            self.current = Some(observed);
        }
    }
    fn persist(&mut self) {
        let (Some(record), Some(path)) = (self.current, self.path.as_ref()) else {
            return;
        };
        if self.saved == Some(record) {
            return;
        }
        let Some(dir) = path.parent() else {
            return;
        };
        let Ok(bytes) = serde_json::to_vec(&record) else {
            return;
        };
        if std::fs::create_dir_all(dir)
            .and_then(|_| crate::model::atomic_write(path, &bytes))
            .is_ok()
        {
            self.saved = Some(record);
        }
    }
}
impl Drop for State {
    fn drop(&mut self) {
        self.persist();
    }
}

#[cfg(windows)]
pub(crate) fn caption_backdrop(ctx: &egui::Context, opening: bool, high_contrast: bool) {
    use windows::{
        core::w,
        Win32::{
            Foundation::HWND,
            Graphics::Dwm::{
                DwmSetWindowAttribute, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMWA_SYSTEMBACKDROP_TYPE,
            },
            System::Threading::GetCurrentThreadId,
            UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId},
        },
    };
    if ctx.viewport_id() != egui::ViewportId::from_hash_of("daozai-settings") {
        return;
    }
    let key = egui::Id::new("settings-caption-backdrop");
    if !opening && ctx.data(|data| data.get_temp::<bool>(key)) == Some(high_contrast) {
        return;
    }
    let thread = unsafe { GetCurrentThreadId() };
    for title in [
        w!("Jino的小岛设置"),
        w!("Jino的小岛 Settings"),
    ] {
        let mut after = HWND::default();
        while let Ok(hwnd) = unsafe { FindWindowExW(HWND::default(), after, None, title) } {
            if unsafe { GetWindowThreadProcessId(hwnd, None) } == thread {
                let material = if high_contrast {
                    DWMSBT_NONE
                } else {
                    DWMSBT_MAINWINDOW
                };
                unsafe {
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_SYSTEMBACKDROP_TYPE,
                        std::ptr::from_ref(&material).cast(),
                        std::mem::size_of_val(&material) as u32,
                    );
                }
                ctx.data_mut(|data| data.insert_temp(key, high_contrast));
                return;
            }
            after = hwnd;
        }
    }
}
#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/settings_window.rs"
));
