//! OpenGL 初始化失败时使用独立的图形后端。
//!
//! 典型场景：笔记本接扩展坞 / DisplayLink 外接屏、远程桌面、显卡驱动缺失时，窗口所在的显示设备
//! 只有 Windows 自带的 OpenGL 1.1（GDI Generic），egui_glow 报「requires OpenGL 2.0+」。
//! 这时改用 Direct3D 12 重新启动，不需要用户拔扩展坞。

/// 兼容图形后端（低功耗显卡优先）：指定 Direct3D 12 或 Vulkan。
fn compatible(mut options:eframe::NativeOptions,backends:eframe::wgpu::Backends)->eframe::NativeOptions {
    options.renderer=eframe::Renderer::Wgpu;
    // The island needs only the back buffer and the frame currently displayed.
    options.wgpu_options.desired_maximum_frame_latency=Some(1);
    #[cfg(all(windows, feature = "sdk-material"))]
    if backends!=eframe::wgpu::Backends::DX12 {options.wgpu_options.direct_composition=false;}
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup)=&mut options.wgpu_options.wgpu_setup {
        setup.instance_descriptor.backends=backends;
        setup.power_preference=power_preference(std::env::var("DAOZAI_GPU").ok().as_deref());
        // DX12 在一块显卡上渲染、再交给另一块显卡驱动的屏幕显示时，部分驱动（AMD 核显 + 独显直连，#351）
        // 每次呈现都会泄漏几百 KB 进程内存。优先用驱动岛所在屏幕的显卡，避开跨显卡呈现。
        #[cfg(windows)]
        if backends==eframe::wgpu::Backends::DX12 {
            let prefer_high=setup.power_preference==eframe::wgpu::PowerPreference::HighPerformance;
            let selected = island_monitor();
            if let Some(monitor) = selected {
                setup.native_adapter_candidates = Some(std::sync::Arc::new(move |instance, surface| {
                    display_adapter_candidates(instance, monitor, surface)
                }));
            }
            setup.native_adapter_selector=Some(std::sync::Arc::new(move|adapters,surface|select_display_adapter(adapters,surface,prefer_high,selected)));
        }
        // 默认的 Performance 让 DX12 分配器按 256MB 显存块 + 64MB 上传块预留。核显没有独立显存，
        // 这些都算进Jino的小岛进程内存（实测 60MB → 530MB）。Jino的小岛的纹理只有几 MB，按小块分配即可。
        let base=setup.device_descriptor.clone();
        setup.device_descriptor=std::sync::Arc::new(move|adapter|small_memory_blocks(base(adapter)));
    }
    options
}
/// 选择兼容渲染用的显卡时考虑的条件。
#[derive(Clone,Copy,Debug,Default,PartialEq)]
struct AdapterFit {
    /// 岛所在的屏幕接在这块显卡上。
    owns_island_display:bool,
    /// 这块显卡至少驱动一块屏幕（独显直连时核显一块都不驱动）。
    drives_display:bool,
    integrated:bool,
    discrete:bool,
}

/// 先选驱动岛所在屏幕的显卡，其次选驱动任意屏幕的显卡，最后按功耗偏好。条件相同时保持系统枚举顺序。
impl AdapterFit {
    fn priority(&self,prefer_high:bool) -> (bool,bool,bool) {
        (self.owns_island_display,self.drives_display,if prefer_high {self.discrete}else{self.integrated})
    }
}
#[cfg(test)]
fn pick_adapter(fits:&[AdapterFit],prefer_high:bool)->Option<usize> {
    fits.iter().enumerate().rev().max_by_key(|(_,fit)|fit.priority(prefer_high)).map(|(index,_)|index)
}

#[cfg(windows)]
fn select_display_adapter(adapters:&[eframe::wgpu::Adapter],surface:Option<&eframe::wgpu::Surface<'_>>,prefer_high:bool,island:Option<isize>)->Result<eframe::wgpu::Adapter,String> {
    use eframe::wgpu::DeviceType;
    adapters.iter().rev()
        .filter(|a|surface.is_none_or(|s|a.is_surface_supported(s)))
        .max_by_key(|adapter|{
            let outputs=adapter_monitors(adapter);
            let kind=adapter.get_info().device_type;
            AdapterFit {
                owns_island_display:island.is_some_and(|monitor|outputs.contains(&monitor)),
                drives_display:!outputs.is_empty(),
                integrated:kind==DeviceType::IntegratedGpu,
                discrete:kind==DeviceType::DiscreteGpu,
            }.priority(prefer_high)
        })
        .cloned().ok_or_else(||"没有可用于当前窗口的 Direct3D 12 显卡".to_owned())
}

#[cfg(windows)]
fn display_adapter_candidates(
    instance: &eframe::wgpu::Instance,
    monitor: isize,
    surface: Option<&eframe::wgpu::Surface<'_>>,
) -> Vec<eframe::wgpu::Adapter> {
    use eframe::wgpu::hal::api::Dx12;
    let Some(dx12) = (unsafe { instance.as_hal::<Dx12>() }) else { return Vec::new() };
    dx12.enumerate_adapters_for_monitor(monitor).into_iter()
        // Each candidate was exposed by this very instance's DX12 backend.
        .map(|raw| unsafe { instance.create_adapter_from_hal::<Dx12>(raw) })
        .filter(|adapter| surface.is_none_or(|surface| adapter.is_surface_supported(surface)))
        .collect()
}

/// 设置里选定的岛体屏幕（未选时为主屏）的 HMONITOR。
#[cfg(windows)]
pub(crate) fn island_monitor()->Option<isize> {
    let displays=daozai::display_layout::connected();
    let display=daozai::display_layout::selected(&displays,&daozai::model::Settings::load().display_id)?;
    monitor_containing(display.bounds)
}
#[cfg(windows)]
pub(crate) fn monitor_containing(b:daozai::display_layout::Bounds)->Option<isize> {
    use windows::Win32::{Foundation::POINT,Graphics::Gdi::{MonitorFromPoint,MONITOR_DEFAULTTOPRIMARY}};
    let center=POINT{x:b.left.midpoint(b.right),y:b.top.midpoint(b.bottom)};
    let monitor=unsafe{MonitorFromPoint(center,MONITOR_DEFAULTTOPRIMARY)};
    (!monitor.is_invalid()).then_some(monitor.0 as isize)
}

/// 这块 DX12 显卡当前驱动的屏幕。
#[cfg(windows)]
pub(crate) fn adapter_monitors(adapter:&eframe::wgpu::Adapter)->Vec<isize> {
    // Borrow the COM adapter for the enumeration. No cloned interface needs to
    // outlive the wgpu adapter or be retained for a disconnected display.
    unsafe {
        adapter.as_hal::<eframe::wgpu::hal::api::Dx12, _, _>(|hal| {
            let mut displays = Vec::new();
            if let Some(dx) = hal {
                let raw = dx.raw_dxgi_adapter();
                for index in 0.. {
                    let Ok(output) = raw.EnumOutputs(index) else { break };
                    if let Ok(desc) = output.GetDesc() {
                        if desc.AttachedToDesktop.as_bool() { displays.push(desc.Monitor.0 as isize); }
                    }
                }
            }
            displays
        })
    }
}

/// 排障用：`DAOZAI_GPU=high` 在双显卡电脑上改用独立显卡，其余情况沿用低功耗显卡。
fn power_preference(value:Option<&str>)->eframe::wgpu::PowerPreference {
    if value.is_some_and(|value|value.trim().eq_ignore_ascii_case("high")) {eframe::wgpu::PowerPreference::HighPerformance}
    else {eframe::wgpu::PowerPreference::LowPower}
}
/// DX12 eagerly allocates this many shader-visible descriptors. Even with
/// Settings, plugin artwork and liquid glass open, the UI uses well under 4096.
const MAX_BINDINGS:u32=4096;
fn small_memory_blocks(mut descriptor:eframe::wgpu::DeviceDescriptor<'static>)->eframe::wgpu::DeviceDescriptor<'static>{
    descriptor.required_limits.max_non_sampler_bindings=MAX_BINDINGS;
    descriptor.memory_hints=eframe::wgpu::MemoryHints::MemoryUsage;
    descriptor
}

/// 兼容渲染优先用 Direct3D 12（Windows 原生、睡眠唤醒与换屏处理最稳）；
/// 设备不支持时再退到 Vulkan。两者都不经过显卡的 OpenGL 驱动。
fn launch_compatible(options:eframe::NativeOptions,launch:&mut impl FnMut(eframe::NativeOptions)->eframe::Result<()>)->eframe::Result<()> {
    launch_compatible_with(daozai::renderer::compat_prefers_vulkan(),options,launch)
}

/// `prefer_vulkan`：Direct3D 12 在这台电脑上内存失控过（见 `renderer::request_backend_fallback`），先用 Vulkan。
fn launch_compatible_with(prefer_vulkan:bool,options:eframe::NativeOptions,launch:&mut impl FnMut(eframe::NativeOptions)->eframe::Result<()>)->eframe::Result<()> {
    use eframe::wgpu::Backends;
    let (first,second)=if prefer_vulkan { (Backends::VULKAN,Backends::DX12) }else{ (Backends::DX12,Backends::VULKAN) };
    let mut attempt=|backend|{
        let result=launch(compatible(options.clone(),backend));
        #[cfg(all(windows,feature="sdk-material"))]
        if backend==Backends::DX12 && options.wgpu_options.direct_composition
            && matches!(result,Err(eframe::Error::Wgpu(eframe::egui_wgpu::WgpuError::DirectComposition(_)))) {
            let mut ordinary=options.clone();
            ordinary.wgpu_options.direct_composition=false;
            return launch(compatible(ordinary,backend));
        }
        result
    };
    match attempt(first) {
        Err(eframe::Error::Wgpu(_))=>attempt(second),
        other=>other,
    }
}

pub fn run(options: eframe::NativeOptions, launch: impl FnMut(eframe::NativeOptions) -> eframe::Result<()>) -> eframe::Result<()> {
    daozai::renderer::apply_pending_fallback();
    let requested = std::env::var("DAOZAI_RENDERER");
    run_with_renderer(requested.as_deref().unwrap_or(""), options, launch)
}

fn run_with_renderer(renderer:&str,options:eframe::NativeOptions,mut launch:impl FnMut(eframe::NativeOptions)->eframe::Result<()>)->eframe::Result<()> {
    use daozai::renderer;
    use eframe::egui_wgpu::WgpuSetup;
    let requested = renderer.trim();
    if requested.eq_ignore_ascii_case("vulkan") {
        if let WgpuSetup::Existing(existing) = &options.wgpu_options.wgpu_setup {
            if existing.adapter.get_info().backend != eframe::wgpu::Backend::Vulkan {
                renderer::set_compat_active(false);
                return Err(eframe::Error::AppCreation("强制 Vulkan 渲染要求使用 Vulkan 设备".into()));
            }
        }
        renderer::set_compat_active(true);
        return match launch(compatible(options, eframe::wgpu::Backends::VULKAN)) {
            Ok(()) => Ok(()),
            Err(error) => {
                renderer::set_compat_active(false);
                Err(eframe::Error::AppCreation(format!("强制 Vulkan 渲染启动失败：{error}").into()))
            }
        };
    }
    let compat_first = requested.eq_ignore_ascii_case("wgpu") || renderer::compat_requested();
    #[cfg(all(windows, feature = "sdk-material"))]
    let options={
        let mut options=options;
        // The swapchain belongs to the window. Prepare it once so a theme selected
        // later can sample the desktop without replacing the window or the process.
        let can_compose = !daozai::material::falling_back();
        daozai::material::configure_startup(&mut options, true, can_compose);
        if can_compose && !compat_first && !daozai::renderer::compat_prefers_vulkan() {
            daozai::renderer::set_compat_active(true);
            match launch(compatible(options.clone(), eframe::wgpu::Backends::DX12)) {
                Err(eframe::Error::Wgpu(_)) => daozai::renderer::set_compat_active(false),
                result => return result,
            }
        }
        daozai::material::configure_startup(&mut options, compat_first, can_compose);
        options
    };
    run_with(compat_first,options,launch)
}

fn opengl(mut options:eframe::NativeOptions)->eframe::NativeOptions {
    options.renderer=eframe::Renderer::Glow;
    #[cfg(all(windows, feature = "sdk-material"))]
    {options.wgpu_options.direct_composition=false;}
    options
}

fn run_with<F>(compat_first:bool, options:eframe::NativeOptions, mut launch:F) -> eframe::Result<()>
where F: FnMut(eframe::NativeOptions) -> eframe::Result<()> {
    let try_backend = |compat, settings, launch: &mut F| {
        daozai::renderer::set_compat_active(compat);
        if compat { launch_compatible(settings, launch) } else { launch(opengl(settings)) }
    };
    // An OpenGL fallback always uses a normal window, even if the initial configuration
    // requested DirectComposition. A device creation error permits one backend change.
    let options = if compat_first { options } else { opengl(options) };
    let first = match try_backend(compat_first, options.clone(), &mut launch) {
        Err(error) => error,
        Ok(()) => return Ok(()),
    };
    let can_retry = match &first {
        eframe::Error::Wgpu(_) => compat_first,
        eframe::Error::OpenGL(_) | eframe::Error::Glutin(_) | eframe::Error::NoGlutinConfigs(..) => !compat_first,
        _ => false,
    };
    if !can_retry { return Err(first); }
    try_backend(!compat_first, options, &mut launch).map_err(|last| {
        let (compat_error,gl_error)=if compat_first { (first,last) } else { (last,first) };
        eframe::Error::AppCreation(format!("兼容图形后端启动失败　{compat_error}\nOpenGL 启动失败　{gl_error}\n请安装电脑厂商提供的显卡驱动后重试。").into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opengl_20_failure_retries_without_opengl(){
        let mut attempts=0;
        let result=run_with(false,eframe::NativeOptions::default(),|options|{
            attempts+=1;
            if attempts==1 {
                assert_eq!(options.renderer,eframe::Renderer::Glow);
                return Err(eframe::Error::OpenGL("egui_glow requires OpenGL 2.0+.".to_owned().into()));
            }
            assert_eq!(options.renderer,eframe::Renderer::Wgpu);
            let eframe::egui_wgpu::WgpuSetup::CreateNew(setup)=options.wgpu_options.wgpu_setup else{panic!("应创建兼容图形设备")};
            assert!(!setup.instance_descriptor.backends.contains(eframe::wgpu::Backends::GL));
            Ok(())
        });
        assert!(result.is_ok());assert_eq!(attempts,2);
    }

    #[test]
    fn compatible_rendering_prefers_direct3d_12_then_vulkan(){
        let mut backends=Vec::new();
        let result=launch_compatible(eframe::NativeOptions::default(),&mut |options|{
            let eframe::egui_wgpu::WgpuSetup::CreateNew(setup)=options.wgpu_options.wgpu_setup else{panic!("应创建兼容图形设备")};
            backends.push(setup.instance_descriptor.backends);
            if backends.len()==1 {Err(eframe::Error::Wgpu(eframe::egui_wgpu::WgpuError::NoSuitableAdapterFound("测试".into())))} else {Ok(())}
        });
        assert!(result.is_ok());
        assert_eq!(backends,[eframe::wgpu::Backends::DX12,eframe::wgpu::Backends::VULKAN],"先 Direct3D 12，失败再 Vulkan");
    }

    #[test]
    fn forced_vulkan_tries_only_vulkan(){
        let mut attempts=0;
        run_with_renderer(" Vulkan ",eframe::NativeOptions::default(),|options|{
            attempts+=1;
            assert_eq!(options.renderer,eframe::Renderer::Wgpu);
            let eframe::egui_wgpu::WgpuSetup::CreateNew(setup)=options.wgpu_options.wgpu_setup else{panic!("应创建 Vulkan 设备")};
            assert_eq!(setup.instance_descriptor.backends,eframe::wgpu::Backends::VULKAN);
            Ok(())
        }).unwrap();
        assert_eq!(attempts,1);
    }

    #[test]
    fn forced_vulkan_error_does_not_try_another_backend(){
        let mut attempts=0;
        let error=run_with_renderer("vulkan",eframe::NativeOptions::default(),|_|{
            attempts+=1;
            Err(no_adapter())
        }).unwrap_err().to_string();
        assert_eq!(attempts,1);
        assert!(error.contains("Vulkan") && error.contains("测试"),"{error}");
    }

    #[cfg(all(windows, feature = "sdk-material"))]
    #[test]
    fn compatible_fallbacks_drop_the_transparent_swapchain() {
        let mut options=eframe::NativeOptions::default();
        daozai::material::configure_startup(&mut options,true,true);
        let mut attempts=Vec::new();
        run_with(true,options,|options|{
            attempts.push((options.renderer,options.wgpu_options.direct_composition));
            if options.renderer==eframe::Renderer::Wgpu {Err(no_adapter())} else {Ok(())}
        }).unwrap();
        assert_eq!(attempts,[
            (eframe::Renderer::Wgpu,true),
            (eframe::Renderer::Wgpu,false),
            (eframe::Renderer::Glow,false),
        ]);
    }

    #[cfg(all(windows, feature = "sdk-material"))]
    #[test]
    fn direct_composition_failure_retries_ordinary_dx12() {
        let mut options=eframe::NativeOptions::default();
        daozai::material::configure_startup(&mut options,true,true);
        let mut attempts=Vec::new();
        launch_compatible(options,&mut |options|{
            let eframe::egui_wgpu::WgpuSetup::CreateNew(setup)=options.wgpu_options.wgpu_setup else{panic!("应创建兼容图形设备")};
            let direct_composition=options.wgpu_options.direct_composition;
            attempts.push((setup.instance_descriptor.backends,direct_composition));
            if direct_composition {
                Err(eframe::Error::Wgpu(eframe::egui_wgpu::WgpuError::DirectComposition("测试".into())))
            } else {Ok(())}
        }).unwrap();
        assert_eq!(attempts,[(eframe::wgpu::Backends::DX12,true),(eframe::wgpu::Backends::DX12,false)]);
    }

    #[test]
    fn compatible_rendering_uses_small_gpu_memory_blocks(){
        let base=eframe::wgpu::DeviceDescriptor{label:Some("egui wgpu device"),required_limits:eframe::wgpu::Limits{max_texture_dimension_2d:8192,..Default::default()},..Default::default()};
        let descriptor=small_memory_blocks(base);
        assert!(matches!(descriptor.memory_hints,eframe::wgpu::MemoryHints::MemoryUsage),"核显上默认分块会让进程多占约 300MB");
        assert_eq!(descriptor.required_limits.max_texture_dimension_2d,8192,"保留 egui 的其他设备要求");
        assert_eq!(descriptor.required_limits.max_non_sampler_bindings,4096,"应按桌面 UI 设置描述符堆容量");
    }

    #[cfg(windows)]
    #[test]
    fn dx12_display_candidates_match_attached_output_luids() {
        use eframe::wgpu::{self, hal::api::Dx12};
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12, ..Default::default()
        });
        assert!(display_adapter_candidates(&instance, 0, None).is_empty());
        let all = instance.enumerate_adapters(wgpu::Backends::DX12);
        let luid = |adapter: &wgpu::Adapter| unsafe {
            adapter.as_hal::<Dx12, _, _>(|raw| {
                let id = raw.unwrap().raw_dxgi_adapter().GetDesc().unwrap().AdapterLuid;
                (id.HighPart, id.LowPart)
            })
        };
        let full_ids: Vec<_> = all.iter().map(luid).collect();
        let mut config = eframe::egui_wgpu::WgpuConfiguration::default();
        let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut config.wgpu_setup else { unreachable!() };
        setup.instance_descriptor.backends = wgpu::Backends::DX12;
        setup.native_adapter_candidates = Some(std::sync::Arc::new(|instance, surface| {
            display_adapter_candidates(instance, 0, surface)
        }));
        setup.native_adapter_selector = Some(std::sync::Arc::new(move |offered, _| {
            assert_eq!(offered.iter().map(luid).collect::<Vec<_>>(), full_ids);
            Err("fallback enumerated".into())
        }));
        assert!(matches!(pollster::block_on(eframe::egui_wgpu::RenderState::create(
            &config, &instance, None, None, 1, false
        )), Err(eframe::egui_wgpu::WgpuError::NoSuitableAdapterFound(reason)) if reason == "fallback enumerated"));
        let displays: std::collections::BTreeSet<_> = all.iter().flat_map(adapter_monitors).collect();
        for monitor in displays {
            let expected: Vec<_> = all.iter().filter(|a| adapter_monitors(a).contains(&monitor)).map(luid).collect();
            let candidates = display_adapter_candidates(&instance, monitor, None);
            assert_eq!(candidates.iter().map(luid).collect::<Vec<_>>(), expected);
            for adapter in &all {
                let other = unsafe { adapter.as_hal::<Dx12, _, _>(|raw| raw.unwrap().another_adapter_drives_monitor(monitor)) };
                assert_eq!(other, expected.iter().any(|id| *id != luid(adapter)));
            }
        }
    }

    #[test]
    fn application_errors_do_not_restart_the_application(){
        let mut attempts=0;
        assert!(run_with(false,eframe::NativeOptions::default(),|_|{
            attempts+=1;Err(eframe::Error::AppCreation("应用初始化失败".into()))
        }).is_err());
        assert_eq!(attempts,1);
    }

    #[test]
    fn successful_opengl_run_is_not_restarted(){
        let mut attempts=0;
        run_with(false,eframe::NativeOptions::default(),|options|{
            attempts+=1;assert_eq!(options.renderer,eframe::Renderer::Glow);Ok(())
        }).unwrap();
        assert_eq!(attempts,1);
    }

    fn no_adapter()->eframe::Error { eframe::Error::Wgpu(eframe::egui_wgpu::WgpuError::NoSuitableAdapterFound("测试".into())) }

    #[test]
    fn requested_compat_without_any_adapter_falls_back_to_opengl(){
        let mut renderers=Vec::new();
        let result=run_with(true,eframe::NativeOptions::default(),|options|{
            renderers.push(options.renderer);
            if options.renderer==eframe::Renderer::Wgpu {Err(no_adapter())} else {Ok(())}
        });
        assert!(result.is_ok());
        assert_eq!(renderers,[eframe::Renderer::Wgpu,eframe::Renderer::Wgpu,eframe::Renderer::Glow],"DX12、Vulkan 都没有设备时退回 OpenGL");
    }

    #[test]
    fn requested_compat_that_works_does_not_try_opengl(){
        let mut renderers=Vec::new();
        run_with(true,eframe::NativeOptions::default(),|options|{renderers.push(options.renderer);Ok(())}).unwrap();
        assert_eq!(renderers,[eframe::Renderer::Wgpu]);
    }

    #[test]
    fn requested_compat_app_errors_do_not_try_opengl(){
        let mut attempts=0;
        assert!(run_with(true,eframe::NativeOptions::default(),|_|{attempts+=1;Err(eframe::Error::AppCreation("应用初始化失败".into()))}).is_err());
        assert_eq!(attempts,1);
    }

    #[test]
    fn requested_compat_and_opengl_failures_are_both_reported(){
        let error=run_with(true,eframe::NativeOptions::default(),|options|{
            if options.renderer==eframe::Renderer::Wgpu {Err(no_adapter())} else {Err(eframe::Error::OpenGL("OpenGL 2.0".to_owned().into()))}
        }).unwrap_err().to_string();
        assert!(error.contains("测试") && error.contains("OpenGL 2.0"),"{error}");
    }

    #[test]
    fn both_failures_are_preserved_in_the_report(){
        let mut attempts=0;
        let error=run_with(false,eframe::NativeOptions::default(),|_|{
            attempts+=1;
            if attempts==1{Err(eframe::Error::OpenGL("OpenGL 2.0".to_owned().into()))}
            else{Err(eframe::Error::AppCreation("没有可用的图形设备".into()))}
        }).unwrap_err().to_string();
        assert!(error.contains("OpenGL 2.0") && error.contains("没有可用的图形设备"));
        assert_eq!(attempts,2);
    }
}

/// #351：兼容渲染选显卡与后端回退。
#[cfg(test)]
mod adapter_tests {
    use super::*;

    fn no_adapter()->eframe::Error { eframe::Error::Wgpu(eframe::egui_wgpu::WgpuError::NoSuitableAdapterFound("测试".into())) }

    #[test]
    fn display_adapter_wins_over_power_preference(){
        let integrated=AdapterFit{integrated:true,..Default::default()};
        let discrete=AdapterFit{discrete:true,..Default::default()};
        let driving=|fit:AdapterFit|AdapterFit{drives_display:true,..fit};
        let island=|fit:AdapterFit|AdapterFit{owns_island_display:true,drives_display:true,..fit};
        // 独显直连：核显不驱动任何屏幕，改用独显（#351）。
        assert_eq!(pick_adapter(&[integrated,driving(discrete)],false),Some(1));
        // 混合模式、岛在独显接的外接屏上：用独显，避免跨显卡呈现。
        assert_eq!(pick_adapter(&[driving(integrated),island(discrete)],false),Some(1));
        // 混合模式、岛在核显接的内屏上：保持核显，省电。
        assert_eq!(pick_adapter(&[island(integrated),driving(discrete)],false),Some(0));
        assert_eq!(pick_adapter(&[island(integrated),driving(discrete)],true),Some(0),"排障开关不改屏幕所属显卡");
        // 都不驱动屏幕（远程桌面、虚拟显示器）：按功耗偏好。
        assert_eq!(pick_adapter(&[discrete,integrated],false),Some(1));
        assert_eq!(pick_adapter(&[discrete,integrated],true),Some(0));
        // 条件相同时保持系统枚举顺序。
        assert_eq!(pick_adapter(&[integrated,integrated],false),Some(0));
        assert_eq!(pick_adapter(&[],false),None);
    }

    #[test]
    fn dx12_memory_fallback_starts_with_vulkan_then_dx12(){
        let backends=|prefer_vulkan:bool,fail:&[eframe::wgpu::Backends]|{
            let mut tried=Vec::new();
            let result=launch_compatible_with(prefer_vulkan,eframe::NativeOptions::default(),&mut |options|{
                let eframe::egui_wgpu::WgpuSetup::CreateNew(setup)=options.wgpu_options.wgpu_setup else{panic!("应创建兼容图形设备")};
                tried.push(setup.instance_descriptor.backends);
                if fail.contains(&setup.instance_descriptor.backends) {Err(no_adapter())} else {Ok(())}
            });
            (result.is_ok(),tried)
        };
        use eframe::wgpu::Backends;
        assert_eq!(backends(true,&[]),(true,vec![Backends::VULKAN]),"先用 Vulkan");
        assert_eq!(backends(true,&[Backends::VULKAN]),(true,vec![Backends::VULKAN,Backends::DX12]),"Vulkan 不可用时回到 DX12");
        assert_eq!(backends(true,&[Backends::VULKAN,Backends::DX12]),(false,vec![Backends::VULKAN,Backends::DX12]),"不重复尝试 Vulkan");
        assert_eq!(backends(false,&[]),(true,vec![Backends::DX12]));
    }

    #[test]
    fn gpu_override_only_switches_to_high_performance(){
        use eframe::wgpu::PowerPreference::{HighPerformance,LowPower};
        assert_eq!(power_preference(None),LowPower);
        assert_eq!(power_preference(Some(" High ")),HighPerformance);
        assert_eq!(power_preference(Some("low")),LowPower);
        assert_eq!(power_preference(Some("nvidia")),LowPower,"无法识别的值沿用默认");
    }
}
