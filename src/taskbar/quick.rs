//! A separate tool window per Dock. The monitor receiving the click owns it.
use super::*;
use crate::{
    control_page::{
        dock_sheet::{Art, Pick, Power, Sheet, HEIGHT, WIDTH},
        State,
    },
    display_layout::{Bounds, Display},
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON,
};

#[derive(Default)]
pub(super) struct Quick {
    pub(super) open: bool,
    sheet: Sheet,
    since: Option<Instant>,
    surface: tray::Surface,
    placement: Option<(i32, i32, i32, i32, bool)>,
    hwnd: isize,
    down: bool,
}

fn position(
    anchor: i32,
    dock: [i32; 4],
    bottom: bool,
    scale: f32,
    work: Bounds,
) -> Option<[i32; 4]> {
    let gap = (10. * scale).round() as i32;
    let available = if bottom {
        dock[1] - work.top
    } else {
        work.bottom - dock[1] - dock[3]
    };
    let k = scale
        .min((available - 2 * gap) as f32 / HEIGHT)
        .min((work.right - work.left - 2 * gap) as f32 / WIDTH);
    if k < 0.42 {
        return None;
    }
    let w = (WIDTH * k).round() as i32;
    let h = (HEIGHT * k).round() as i32;
    let x = (anchor - w / 2).clamp(work.left + gap, work.right - w - gap);
    let y = if bottom {
        dock[1] - h - gap
    } else {
        dock[1] + dock[3] + gap
    };
    Some([x, y, w, h])
}
impl Quick {
    pub(super) fn close(&mut self) {
        if self.open {
            *self = Self::default();
        }
    }
    pub(super) fn toggle(&mut self, order: [u8; 4]) {
        if self.open {
            self.close();
        } else {
            self.open = true;
            self.since = Some(Instant::now());
            self.sheet = Sheet::new(order);
        }
    }
    pub(super) fn show(
        &mut self,
        suffix: &str,
        ctx: &egui::Context,
        anchor: i32,
        dock: [i32; 4],
        bottom: bool,
        scale: f32,
        work: Bounds,
        exclude: bool,
        mut look: Look,
        gpu: Gpu<'_>,
        particles: bool,
        controls: &mut State,
        displays: &[Display],
        target: Option<&str>,
        env: &Env,
        art: Art,
    ) -> Option<Pick> {
        let Some([x, y, w, h]) = position(anchor, dock, bottom, scale, work) else {
            self.close();
            return None;
        };
        let inside = |[l, t, a, b]: [i32; 4]| {
            native::cursor()
                .is_some_and(|(i, j)| (l..l + a).contains(&i) && (t..t + b).contains(&j))
        };
        let down = unsafe {
            GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0
        };
        let outside = down && !self.down && !inside([x, y, w, h]) && !inside(dock);
        self.down = down;
        if outside || unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0 } {
            self.close();
            ctx.request_repaint();
            return None;
        }
        let age = self.since.map_or(1., |at| at.elapsed().as_secs_f32());
        let motion = crate::bar_layout::animations_enabled()
            && ctx.style().animation_time > 0.
            && crate::settings_theme::windows_colors(ctx)
                .contrast
                .is_none();
        if age < 0.34 && motion {
            ctx.request_repaint()
        } else {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        let title = format!("Jino · Control Center{suffix}");
        let id = egui::ViewportId::from_hash_of(&title);
        let builder = egui::ViewportBuilder::default()
            .with_title(&title)
            .with_taskbar(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_active(false)
            .with_visible(false)
            .with_inner_size([w as f32 / scale, h as f32 / scale])
            .with_position([x as f32 / scale, y as f32 / scale]);
        let mut pick = None;
        let mut close = false;
        look.contour = Default::default();
        ctx.show_viewport_immediate(id, builder, |child, _| {
            if child.viewport_id() != id {
                return;
            }
            let key = (x, y, w, h, exclude);
            if self.placement != Some(key) {
                let Some(hwnd) = native::place(
                    &title,
                    x,
                    y,
                    w,
                    h,
                    exclude,
                    true,
                    Some((native::Popup::Tray, (52. * w as f32 / WIDTH) as i32)),
                ) else {
                    ctx.request_repaint();
                    return;
                };
                self.placement = Some(key);
                self.hwnd = hwnd;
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
                        self.hwnd,
                        [0, 0, w, h],
                        26. * w as f32 / WIDTH,
                        look,
                        exclude,
                    );
                    let colors = view::paint_surface(ui, b, look, 26. * b.width() / WIDTH);
                    crate::visual::emission::configure(child, particles && motion);
                    pick = self.sheet.draw(
                        ui,
                        b,
                        colors,
                        controls,
                        displays,
                        target,
                        env,
                        art,
                        if motion { age } else { 1. },
                        bottom,
                    );
                });
        });
        if close
            || matches!(
                pick,
                Some(Pick::Music | Pick::Settings | Pick::Command(Cmd::Open(_)) | Pick::Power(_))
            )
        {
            self.close();
            ctx.request_repaint();
        }
        pick
    }
}

// The sheet returns this action only from the explicit, separate confirmation button.
// Never force-close applications. Let Windows handle unsaved work and policy.
#[cfg(not(test))]
pub(super) fn perform(mode: Power) -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn LockWorkStation() -> i32;
    }
    #[link(name = "PowrProf")]
    extern "system" {
        fn SetSuspendState(hibernate: u8, force: u8, disable_wake: u8) -> u8;
    }
    match mode {
        Power::Lock => unsafe { LockWorkStation() != 0 },
        Power::Sleep => unsafe { SetSuspendState(0, 0, 0) != 0 },
        Power::Restart | Power::Off => {
            let Some(win) = std::env::var_os("SystemRoot") else {
                return false;
            };
            let mut cmd = std::process::Command::new(
                PathBuf::from(win).join("System32").join("shutdown.exe"),
            );
            cmd.args([if mode == Power::Restart { "/r" } else { "/s" }, "/t", "0"]);
            crate::child_process::spawn(&mut cmd).is_ok()
        }
    }
}
#[cfg(test)]
pub(super) fn perform(_: Power) -> bool {
    panic!("test must never call real power actions")
}

#[test]
fn dock_sheet_anchors_on_clicked_display() {
    for scale in [1., 1.25, 1.5, 2.] {
        for work in [
            Bounds {
                left: -1920,
                top: -240,
                right: 0,
                bottom: 800,
            },
            Bounds {
                left: 0,
                top: 0,
                right: 800,
                bottom: 600,
            },
        ] {
            for bottom in [false, true] {
                let dock = [
                    work.left + 90,
                    if bottom {
                        work.bottom - 72
                    } else {
                        work.top + 12
                    },
                    540,
                    60,
                ];
                for anchor in [work.left, work.left + 430, work.right] {
                    let [x, y, w, h] = position(anchor, dock, bottom, scale, work).unwrap();
                    assert!(
                        x >= work.left
                            && x + w <= work.right
                            && y >= work.top
                            && y + h <= work.bottom
                    );
                    assert!(if bottom {
                        y + h < dock[1]
                    } else {
                        y > dock[1] + dock[3]
                    });
                    assert!((w as f32 - h as f32 * WIDTH / HEIGHT).abs() < 1.);
                }
            }
        }
    }
}
