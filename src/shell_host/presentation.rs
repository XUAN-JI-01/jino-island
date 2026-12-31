use crate::{app::FrameOut, egui, PollClock};
use daozai::{layered, native::Window, resources};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
// Use the same period for animation, presentation and layered-window readback.
// Windows can report 0 or 1 for an unknown/default refresh mode.
fn period(hz: u32) -> Duration {
    let hz = if (24..=540).contains(&hz) { hz } else { 60 };
    Duration::from_secs_f64(1. / hz as f64)
}

use windows::Win32::Graphics::Gdi::{
    EnumDisplaySettingsW, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, DEVMODEW,
    ENUM_CURRENT_SETTINGS, HMONITOR, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};

fn monitor_period(monitor: HMONITOR) -> Option<Duration> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    let mut mode = DEVMODEW::default();
    mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
    unsafe {
        if monitor.is_invalid()
            || !GetMonitorInfoW(monitor, &mut info.monitorInfo).as_bool()
            || !EnumDisplaySettingsW(
                windows::core::PCWSTR(info.szDevice.as_ptr()),
                ENUM_CURRENT_SETTINGS,
                &mut mode,
            )
            .as_bool()
        {
            return None;
        }
    }
    Some(period(mode.dmDisplayFrequency))
}

pub(crate) struct Pace {
    pub(crate) started: Instant,
    pub(crate) interval: Duration,
    after_capture: bool,
    next_probe: Instant,
    next_mode: Instant,
    screens: Option<(isize, isize)>,
}
impl Default for Pace {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            after_capture: false,
            next_probe: now,
            next_mode: now,
            screens: None,
            interval: period(60),
        }
    }
}
impl Pace {
    fn refresh(&mut self, window: &Window, multiple: bool) {
        let now = Instant::now();
        if now < self.next_probe {
            return;
        }
        self.next_probe = now + Duration::from_millis(if multiple { 125 } else { 700 });
        let main = unsafe { MonitorFromWindow(window.hwnd(), MONITOR_DEFAULTTONEAREST) };
        // A dock on another screen shares the root event loop. Do not cap a
        // fast secondary dock at the slower island monitor's refresh rate.
        let mut cursor = windows::Win32::Foundation::POINT::default();
        let other = if multiple
            && unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut cursor) }.is_ok()
        {
            unsafe { MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST) }
        } else {
            main
        };
        let screens = (main.0 as isize, other.0 as isize);
        if self.screens == Some(screens) && now < self.next_mode {
            return;
        }
        self.screens = Some(screens);
        self.next_mode = now + Duration::from_secs(4);
        let mut interval = monitor_period(main).unwrap_or_else(|| period(60));
        if other != main {
            if let Some(other) = monitor_period(other) {
                interval = interval.min(other);
            }
        }
        self.interval = interval;
    }
    pub(crate) fn advance(
        &mut self,
        interactive: Option<Instant>,
        window: Option<&Window>,
        multiple: bool,
    ) {
        if let Some(window) = window {
            self.refresh(window, multiple);
        }
        let previous_capture = std::mem::replace(&mut self.after_capture, interactive.is_some());
        if let Some(started) = interactive {
            self.started = started;
            return;
        }
        // Do not add another wait after delivery. Absorb small timer overshoots
        // into the next deadline, while skipping missed beats after a slow frame.
        if !previous_capture {
            let due = self.started + self.interval;
            if let Some(remaining) = due.checked_duration_since(Instant::now()) {
                std::thread::sleep(remaining);
            }
            let now = Instant::now();
            self.started = next_origin(due, now, self.interval);
        } else {
            self.started = Instant::now();
        }
    }
}
fn next_origin(due: Instant, now: Instant, interval: Duration) -> Instant {
    if now.saturating_duration_since(due) < interval / 4 {
        due
    } else {
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn high_refresh_deadlines_avoid_drift_and_catchup_bursts() {
        for hz in [60, 90, 120, 144, 165, 180, 240, 360, 480] {
            let interval = period(hz);
            let start = Instant::now();
            let mut time = start;
            for _ in 0..hz {
                let due = time + interval;
                time = next_origin(due, due + Duration::from_micros(150), interval);
            }
            assert!((time - start).abs_diff(Duration::from_secs(1)) < Duration::from_micros(1));
            let late = time + Duration::from_millis(100);
            assert_eq!(next_origin(time, late, interval), late);
        }
        for hz in [0, 1, 9999] {
            assert_eq!(period(hz), period(60));
        }
    }
}
pub(crate) struct LayerReadback {
    requested: Option<Instant>,
    bounds: egui::Rect,
}
impl Default for LayerReadback {
    fn default() -> Self {
        Self {
            requested: None,
            bounds: egui::Rect::NOTHING,
        }
    }
}
type Trace = ([usize; 2], Duration, bool);
impl LayerReadback {
    pub(crate) fn deliver(
        &mut self,
        ctx: &egui::Context,
        window: &mut Window,
        out: &FrameOut,
        active: bool,
        compat: bool,
        visible: bool,
        deadline: Instant,
    ) -> Trace {
        let mut trace = ([0, 0], Duration::ZERO, false);
        if !window.wants_frames() {
            return trace;
        }
        let (frame, input) = ctx.input(|i| {
            let mut newest = None;
            let mut input = false;
            for event in &i.events {
                if let egui::Event::Screenshot {
                    image, user_data, ..
                } = event
                {
                    let region = user_data
                        .data
                        .as_deref()
                        .and_then(|value| {
                            value.downcast_ref::<eframe::egui_wgpu::capture::ReadbackRegion>()
                        })
                        .copied();
                    newest = Some((image.clone(), region));
                } else {
                    input = true;
                }
            }
            (newest, input)
        });
        let mut another = frame.is_none();
        if let Some((image, region)) = frame {
            let at = Instant::now();
            let changed = window.present_readback(image.size, image.as_raw(), region);
            trace = (image.size, at.elapsed(), changed);
            another = changed;
        }
        let first = visible && window.waiting_for_first_layered_frame();

        if first {
            crate::schedule_repaint(ctx, deadline.saturating_duration_since(Instant::now()));
        }
        if !active {
            self.bounds = egui::Rect::NOTHING;
        }
        let immediate = first || active || input;
        if !(another || immediate) {
            return trace;
        }
        let now = Instant::now();
        if let Some(interval) =
            layered::readback_delay(self.requested, now, immediate, out.repaint_after)
        {
            ctx.request_repaint_after(interval);
        } else {
            self.requested = Some(now);
            let monitored = first || active && compat;
            let data = if monitored {
                let region = if first {
                    None
                } else {
                    window.layered_readback_surface().and_then(|surface| {
                        self.bounds = self.bounds.union(out.region).union(ctx.paint_bounds());
                        layered::readback_region(surface, self.bounds, ctx.pixels_per_point())
                    })
                };
                egui::UserData::new(eframe::InteractiveCapture { deadline, region })
            } else {
                egui::UserData::default()
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(data));
        }
        trace
    }
}
fn store<const N: usize>(slots: &[AtomicUsize; N], values: [usize; N]) {
    for (metric, value) in slots.iter().zip(values) {
        metric.store(value, Ordering::Relaxed);
    }
}
pub(crate) fn measure_resources(
    cadence: &mut PollClock,
    ctx: &egui::Context,
    render: Option<&eframe::egui_wgpu::RenderState>,
) {
    if !cadence.ready(Duration::from_secs(30)) {
        return;
    }
    *cadence = PollClock::now();
    let manager = ctx.tex_manager();
    let textures = manager.read();
    resources::TEXTURES.store(textures.num_allocated(), Ordering::Relaxed);
    resources::TEXTURE_BYTES.store(
        textures.allocated().map(|(_, tex)| tex.bytes_used()).sum(),
        Ordering::Relaxed,
    );
    drop(textures);
    resources::GALLEYS.store(
        ctx.fonts(|fonts| fonts.num_galleys_in_cache()),
        Ordering::Relaxed,
    );
    let Some(render) = render else {
        return;
    };
    if let Some(report) = render.device.generate_allocator_report() {
        store(
            &resources::GPU_ALLOCATOR,
            [
                report.total_allocated_bytes as usize,
                report.total_reserved_bytes as usize,
                report.allocations.len(),
                report.blocks.len(),
            ],
        );
    }
    use windows::{
        core::Interface,
        Win32::Graphics::Dxgi::{
            IDXGIAdapter3, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL,
            DXGI_QUERY_VIDEO_MEMORY_INFO,
        },
    };
    let raw = unsafe {
        render
            .adapter
            .as_hal::<eframe::wgpu::hal::api::Dx12, _, _>(|adapter| {
                adapter.and_then(|dx| dx.raw_dxgi_adapter().cast::<IDXGIAdapter3>().ok())
            })
    };
    if let Some(adapter) = raw {
        let mut used = [0usize; 2];
        for (index, segment) in [
            DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
            DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL,
        ]
        .into_iter()
        .enumerate()
        {
            let mut stats = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            if unsafe { adapter.QueryVideoMemoryInfo(0, segment, &mut stats) }.is_err() {
                return;
            }
            used[index] = stats.CurrentUsage as usize;
        }
        store(&resources::GPU_SEGMENTS, used);
    }
}
