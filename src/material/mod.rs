//! 主岛材质的装载、底片与绘制节拍。

mod backdrop;
mod controls;
mod pipeline;
pub use backdrop::{Backdrop, CleanPlate, Geometry, ScreenRect};
pub(crate) use controls::{control, control_scale, ControlRole};

mod options;
mod plan;
mod scene;
pub(crate) use options::LIQUID_SHADER;
pub use options::{Appearance, Builtin, Options};
use plan::{Cadence, Motion};
pub(crate) use scene::Layer;
use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2};

use crate::app::FrameOut;
use controls::{Controls, Registration};
use pipeline::Pipeline;

pub const FALLBACK_ARG: &str = "--material-fallback";

pub fn falling_back() -> bool {
    std::env::args_os().any(|arg| arg == FALLBACK_ARG)
}

pub fn debug_requested() -> bool {
    std::env::var_os("DAOZAI_MATERIAL_DEBUG").is_some_and(|value| value == "1") && !falling_back()
}

pub fn configure_startup(
    options: &mut eframe::NativeOptions,
    compatible_rendering: bool,
    prepare_material_surface: bool,
) {
    options.wgpu_options.direct_composition =
        compatible_rendering && prepare_material_surface && !falling_back();
}

pub fn take_startup_failure() -> Option<String> {
    eframe::egui_wgpu::winit::take_direct_composition_error()
        .inspect(|reason| log(&format!("透明交换链初始化失败，退回普通绘制：{reason}")))
}

pub fn report_run_failure(result: &eframe::Result<()>) -> bool {
    take_startup_failure();
    match result {
        Err(eframe::Error::Wgpu(eframe::egui_wgpu::WgpuError::DirectComposition(reason))) => {
            log(&format!("透明交换链运行失败，退回普通绘制：{reason}"));
            true
        }
        _ => false,
    }
}

fn log(message: &str) {
    crate::resources::append_log(
        &crate::model::config_dir().join("diagnostics"),
        "material",
        message,
    );
}

/// Retry native surface creation without tying renderer recovery to a theme click.
#[derive(Default)]
pub struct Retry {
    attempts: u8,
    at: Option<Instant>,
}
impl Retry {
    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        self.at
            .and_then(|at| at.checked_duration_since(now))
            .filter(|wait| !wait.is_zero())
    }
    pub fn failed(&mut self, now: Instant) -> bool {
        let delay = (1u64 << self.attempts.min(5)).min(30);
        let first = self.attempts == 0;
        self.attempts = self.attempts.saturating_add(1);
        self.at = Some(now + Duration::from_secs(delay));
        first
    }
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

// A busy GPU lowers the sampling frequency while the independent foreground animation continues.
#[derive(Default)]
struct Budget {
    pressure: u8,
}
impl Budget {
    fn observe(&mut self, elapsed: Duration) {
        if elapsed > Duration::from_millis(4) {
            self.pressure = self.pressure.saturating_add(2).min(48);
        } else {
            self.pressure = self.pressure.saturating_sub(1);
        }
    }
    fn interval(&self, requested: Duration) -> Duration {
        let floor = match self.pressure {
            0..=7 => 0,
            8..=19 => 33,
            20..=35 => 84,
            _ => 250,
        };
        requested.max(Duration::from_millis(floor))
    }
}

#[derive(Default)]
struct Epoch {
    last_change: Option<Instant>,
    revision: Option<u64>,
    backdrop: Option<Backdrop>,
    screen: Option<ScreenRect>,
    controls: Controls,
    registrations: Vec<Registration>,
    motion: Motion,
    pointer: Option<Pos2>,
    last_frame: Option<Instant>,
    cadence: Cadence,
    budget: Budget,
    ready: bool,
}
pub struct Runtime {
    pipeline: Pipeline,
    options: Options,
    epoch: Epoch,
    tint: Option<(egui::TextureId, [f32; 3])>,
    has_drawn: bool,
}
impl Runtime {
    pub fn load(
        gpu: &eframe::egui_wgpu::RenderState,
        source: &str,
        options: Options,
    ) -> Result<Self, String> {
        match gpu.adapter.get_info().backend {
            eframe::wgpu::Backend::Dx12 => {
                let pipeline = Pipeline::new(gpu, source)?;
                Ok(Self {
                    pipeline,
                    epoch: Epoch::default(),
                    options,
                    tint: None,
                    has_drawn: false,
                })
            }
            _ => Err("材质需要 Direct3D 12 兼容渲染".into()),
        }
    }

    pub fn debug(render_state: &eframe::egui_wgpu::RenderState) -> Result<Self, String> {
        let material = Self::load(render_state, pipeline::DEBUG_SHADER, Options::default())?;
        log("调试材质已加载");
        Ok(material)
    }

    pub fn set_options(&mut self, options: Options) {
        self.options = options;
    }

    pub fn appearance(&self) -> Appearance {
        Appearance {
            shadow: self.options.shadow,
            glass_foreground: self.options.glass_foreground,
            light: self.epoch.motion.light > 0.5,
            controls: self.options.controls,
            ready: self.epoch.ready,
        }
    }

    pub fn draw(&mut self, draw_island: impl FnOnce() -> FrameOut) -> FrameOut {
        if self.options.controls {
            let (out, registrations) = controls::collect(draw_island);
            self.epoch.registrations = registrations;
            out
        } else {
            draw_island()
        }
    }

    /// 隐藏或锁屏期间释放桌面捕获，并在恢复后重新定位底片。
    pub fn suspend(&mut self) {
        if self.epoch.backdrop.is_some() {
            let light = self.epoch.motion.light;
            self.epoch = Epoch::default();
            self.epoch.motion.light = light;
            self.pipeline.clear_backdrop();
            log("已释放窗口取样及缓存");
        }
    }

    pub fn finish(
        &mut self,
        ctx: &egui::Context,
        window: &mut crate::native::Window,
        out: &mut FrameOut,
        time: f64,
        screen_pointer: Option<(i32, i32)>,
    ) -> Result<Option<Duration>, String> {
        let layer = match out.material_layer.take() {
            Some(l) if !ctx.will_discard() => l,
            _ => return Ok(None),
        };
        let hwnd = window.material_window().ok_or("透明交换链不可用")?;
        self.finish_surface(ctx,hwnd,&window.material_omissions(),layer,out.animating,time,screen_pointer,false)
    }

    // Each viewport has its own timing, plate and GPU tile. All share the
    // island's refraction shader, capture safeguards and local luminance model.
    pub(crate) fn finish_surface(
        &mut self,
        ctx:&egui::Context,
        hwnd:windows::Win32::Foundation::HWND,
        omissions:&[Option<windows::Win32::Foundation::HWND>;4],
        layer:Layer,
        animating:bool,
        time:f64,
        screen_pointer:Option<(i32,i32)>,
        auxiliary:bool,
    )->Result<Option<Duration>,String>{
        let visible =
            unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd) }.as_bool();
        if !visible {
            self.suspend();
            self.epoch.ready = false;
            return Ok(Some(Duration::from_millis(20)));
        }
        let (started, ppp) = (Instant::now(), ctx.pixels_per_point());
        let (geometry, viewport) = match Geometry::for_window(hwnd, layer.body, layer.capture, ppp)?
        {
            Some(pair) => pair,
            None => {
                self.epoch.ready = false;
                let next = self.epoch.cadence.interval(started, animating);
                return Ok(Some(next));
            }
        };
        let contact = plan::Interaction::locate(geometry, screen_pointer, self.epoch.pointer, ctx);
        self.epoch.pointer = contact.hover;
        let pointer = contact.position;
        let dt = self
            .epoch
            .last_frame
            .replace(started)
            .and_then(|past| started.checked_duration_since(past))
            .map(|elapsed| elapsed.as_secs_f32())
            .unwrap_or(1. / 60.);
        let (speed, morph) = self.epoch.motion.sample_expansion(layer.expansion, dt);
        let moving = animating || morph > 0.01 || contact.active;
        let capture_origin = (viewport.min.to_vec2() * ppp).round().to_pos2();
        let mut registrations = std::mem::take(&mut self.epoch.registrations);
        if self.options.glass_foreground && layer.expansion < 0.985 {
            registrations.clear();
        }
        let controls = self.epoch.controls.frame(
            ctx,
            registrations,
            ppp,
            capture_origin,
            dt,
            self.options.stiffness,
            self.options.damping,
        );
        let mut cadence=self.epoch.cadence.interval(started,moving || controls.animating);
        if auxiliary {
            let moving_background=self.epoch.last_change.is_some_and(|at| started.saturating_duration_since(at)<Duration::from_millis(450));
            cadence=cadence.min(Duration::from_millis(if moving_background{33}else{100}));
        }
        let interval=self.epoch.budget.interval(cadence);
        let backdrop = self.epoch.backdrop.get_or_insert_with(Backdrop::default);
        let sample_due = self.epoch.screen != Some(geometry.screen)
            || self.epoch.cadence.remaining(started, interval).is_zero();
        let plate = if sample_due {
            self.epoch.cadence.last_sample = Some(started);
            self.epoch.screen = Some(geometry.screen);
            backdrop
                .capture(hwnd, omissions, geometry)
                .map_err(str::to_owned)?
        } else {
            backdrop.current(geometry)
        };

        let mut light_changing = false;
        let shape = if let Some(plate) = plate {
            if auxiliary && self.epoch.revision.replace(plate.revision)!=Some(plate.revision){self.epoch.last_change=Some(started);}
            let motion = [speed, self.epoch.motion.light, morph, 0.0];
            let tint = layer.color(&mut self.tint);
            let frame = layer.uniform(
                geometry,
                ppp,
                pointer,
                [time as f32, plate.brightness, ppp, 1.0],
                motion,
                tint,
                controls,
                &self.options,
            );
            light_changing = self.epoch.motion.update_light(plate.brightness, dt);
            Some(self.pipeline.callback(viewport, frame, plate, layer.dock)?)
        } else {
            // Retain the allocation for reupload. The previously sampled surface
            // must not be drawn while the current window has no eligible pixels.
            None
        };

        if sample_due {
            self.epoch.budget.observe(started.elapsed());
        }
        self.epoch.ready = shape.is_some();
        if let Some(shape) = shape {
            layer.replace(shape);
            if !self.has_drawn {
                self.has_drawn = true;
                log(&format!(
                    "材质首帧就绪（{} × {}）",
                    geometry.screen.width, geometry.screen.height
                ));
            }
        }
        let delay = self.epoch.cadence.remaining(Instant::now(), interval);
        Ok(Some(if light_changing {
            delay.min(Duration::from_secs_f64(1.0 / 60.0))
        } else {
            delay
        }))
    }

    pub fn report_failure(error: &str) {
        log(&format!("暂时使用备用材质：{error}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_swapchain_requires_compatible_rendering_and_an_active_material() {
        let mut options = eframe::NativeOptions::default();
        assert!(!options.wgpu_options.direct_composition);
        configure_startup(&mut options, true, true);
        assert!(options.wgpu_options.direct_composition);
        configure_startup(&mut options, true, false);
        assert!(!options.wgpu_options.direct_composition);
        configure_startup(&mut options, false, true);
        assert!(!options.wgpu_options.direct_composition);
    }

    #[test]
    fn material_refresh_slows_after_eight_seconds_and_wakes_on_activity() {
        let start = Instant::now();
        let mut cadence = Cadence::default();
        let idle = Duration::from_secs_f64(1.0 / 12.0);
        assert_eq!(cadence.interval(start, false), idle);
        assert_eq!(
            cadence.interval(start + Duration::from_secs(7), false),
            idle
        );
        let wake = start + Duration::from_secs(8);
        assert_eq!(cadence.interval(wake, false), Duration::from_secs(1));
        assert_eq!(
            cadence.interval(wake, true),
            Duration::from_secs_f64(1.0 / 60.0)
        );
        assert_eq!(cadence.interval(wake + Duration::from_secs(1), false), idle);
    }

    #[test]
    fn slow_capture_reduces_sampling_and_normal_latency_restores_it() {
        let mut budget = Budget::default();
        let normal = Duration::from_millis(16);
        for _ in 0..300 {
            budget.observe(Duration::from_millis(12));
        }
        assert_eq!(budget.interval(normal), Duration::from_millis(250));
        for _ in 0..60 {
            budget.observe(Duration::from_millis(1));
        }
        assert_eq!(budget.interval(normal), normal);
    }
    #[test]
    fn retries_back_off_and_rearm_after_a_successful_frame() {
        let now = Instant::now();
        let mut retry = Retry::default();
        for n in 0..9 {
            assert_eq!(retry.failed(now), n == 0);
            assert_eq!(
                retry.remaining(now),
                Some(Duration::from_secs((1u64 << n).min(30)))
            );
        }
        retry.reset();
        assert!(retry.remaining(now).is_none());
        assert!(retry.failed(now));
    }

    #[test]
    fn material_light_holds_within_the_hysteresis_band() {
        let mut motion = Motion::default();
        let dt = 1.0 / 60.0;
        assert!(motion.update_light(0.51, dt));
        assert!((motion.light - 0.9).abs() < 1e-5);
        let light = motion.light;
        for brightness in [0.52, 0.53, 0.65, 0.66, 0.53] {
            assert!(!motion.update_light(brightness, dt));
            assert_eq!(motion.light, light);
        }
        assert!(motion.update_light(0.67, dt));
        assert!(motion.light > light);
    }

    #[test]
    fn material_light_still_transitions_after_an_idle_frame() {
        let mut motion = Motion::default();
        assert!(motion.update_light(0.40, 1.0));
        assert!((motion.light - 0.4).abs() < 1e-5);
    }

    #[test]
    fn material_expansion_keeps_signed_speed_and_decays_morph_like_the_preview() {
        let mut motion = Motion::default();
        assert_eq!(motion.sample_expansion(0.0, 0.125), (0.0, 0.0));
        assert_eq!(motion.sample_expansion(0.25, 0.125), (2.0, 0.6));
        assert_eq!(motion.sample_expansion(0.75, 0.125), (4.0, 1.0));
        assert_eq!(motion.sample_expansion(0.5, 0.125), (-2.0, 0.74));
        assert_eq!(motion.sample_expansion(0.5, 0.125), (0.0, 0.74 * 0.74));
        for _ in 0..14 {
            assert_eq!(motion.sample_expansion(0.5, 0.125).0, 0.0);
        }
        assert!(motion.morph < 0.01);
    }
}
