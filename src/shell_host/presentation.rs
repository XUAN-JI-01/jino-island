use crate::{app::FrameOut, egui, PollClock};
use daozai::{layered, native::Window, resources};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
const INTERVAL: Duration = Duration::from_nanos(16_666_667);

pub(crate) struct Pace {
    pub(crate) started: Instant,
    after_capture: bool,
}
impl Default for Pace {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            after_capture: false,
        }
    }
}
impl Pace {
    pub(crate) fn advance(&mut self, interactive: Option<Instant>) {
        let previous_capture = std::mem::replace(&mut self.after_capture, interactive.is_some());
        if let Some(started) = interactive {
            self.started = started;
            return;
        }
        // The delivery frame immediately after readback must not sleep through the next vblank.
        if !previous_capture {
            let remaining = INTERVAL.saturating_sub(self.started.elapsed());
            if remaining > Duration::ZERO {
                std::thread::sleep(remaining);
            }
        }
        self.started = Instant::now();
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
        started: Instant,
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
        let deadline = started + INTERVAL;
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
