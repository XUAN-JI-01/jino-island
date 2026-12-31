#![cfg_attr(windows, windows_subsystem = "windows")]
//! Windows 外壳：无边框透明窗口 + 托盘 + 系统数据，界面全部交给 `daozai::app::App`。

use eframe::egui::{self, Color32};
use daozai::app::{self, App, Cmd, Env, Options};
use daozai::smtc;
#[cfg(windows)]
use daozai::messenger::{OpenError,TaskbarEvent};
use daozai::poll_clock::PollClock;
use std::time::{Duration, Instant};

#[cfg(windows)]
mod chat_runtime;
mod diagnostics;
mod graphics;
mod shell_host;
use shell_host::{open_path,startup_route,Clock,DeviceFeed};
#[cfg(windows)] use shell_host::{measure_resources,Pace,LayerReadback};
#[cfg(all(windows,test))] use shell_host::open_path_result;

#[cfg(windows)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct DockPlacement {
    offset: i32,
    dock: daozai::model::Dock,
    avoid_top_bar: bool,
    pixel_shift: (i32,i32),
    drag: (i32,i32),
}

struct Shell {
    app: App,
    t0: Instant,
    clock: Clock,
    #[cfg(windows)] pace: Pace,
    #[cfg(windows)] readback: LayerReadback,
    #[cfg(windows)]
    was_interactive_transition: bool,
    #[cfg(windows)]
    strip_order_watch: daozai::native::StripOrderWatch,
    media: smtc::Shared,
    seek_rx: Option<(&'static str,std::sync::mpsc::Receiver<bool>)>,
    media_control:Option<smtc::ControlWorker>,
    music_volume_rx:Option<(String,std::sync::mpsc::Receiver<bool>)>,
    _resource_monitor:Option<daozai::resources::Monitor>,
    resource_at:PollClock,
    guard_notified:bool,
    /// 兼容渲染（DX12）的显卡与内存检查：岛换到别的显卡驱动的屏幕、或内存失控时重启Jino的小岛。
    #[cfg(windows)]
    renderer_watch:RendererWatch,
    media_poller: Option<smtc::Poller>,
    /// 刚点过播放控制或音量时，短时间内按最快频率采样，让按钮状态及时回显。
    media_fast_until: Option<Instant>,
    placed: bool,
    placement_at: PollClock,
    placement_scale: f32,
    #[cfg(windows)]
    placed_bounds: Option<daozai::display_layout::Bounds>,
    #[cfg(windows)]
    horizontal_width: f32,
    /// 上次定位时的目标屏幕、水平位置与 OLED 像素偏移；变化后立即重新定位，不等下一次轮询。
    #[cfg(windows)]
    placement: DockPlacement,
    #[cfg(windows)]
    placed_display: String,
    /// OLED 像素偏移当前实际使用的位移；展开、拖拽、隐藏时保持不变。
    #[cfg(windows)]
    oled_shift: (i32, i32),
    win_x: f32,
    sys: (Option<u8>, bool, PollClock),
    #[cfg(windows)]
    system_state: daozai::system::Snapshot,
    #[cfg(windows)]
    system_ready: bool,
    #[cfg(windows)]
    system_rx: std::sync::mpsc::Receiver<daozai::system::Observation>,
    game:bool,
    fullscreen: Option<daozai::display_layout::Bounds>,
    input_state:daozai::input::Monitor,
    #[cfg(windows)]
    input_keys:Option<daozai::input::Shortcuts>,
    #[cfg(windows)] conversations: chat_runtime::Conversations,
    #[cfg(windows)]
    hidden: bool,
    /// 毛玻璃皮肤的背景亮度采样（仅毛玻璃皮肤运行）。
    #[cfg(windows)]
    backdrop: Option<daozai::backdrop::Sampler>,
    #[cfg(windows)]
    native: Option<daozai::native::Window>,
    #[cfg(all(windows, feature = "sdk-material"))]
    material: Option<daozai::material::Runtime>,
    #[cfg(all(windows, feature = "sdk-material"))]
    material_debug: bool,
    #[cfg(all(windows, feature = "sdk-material"))]
    material_requested_id: Option<String>,
    #[cfg(all(windows, feature = "sdk-material"))]
    material_source: Option<String>,
    #[cfg(all(windows, feature = "sdk-material"))]
    material_retry: daozai::material::Retry,
    #[cfg(windows)]
    tray: Option<daozai::tray::Tray>,
    #[cfg(windows)]
    autostart: bool,
    devices: DeviceFeed,
    volume_quiet: PollClock,
    accounts: shell_host::Accounts,
    clipboard_watch: Option<daozai::clipboard::Watcher>,
}

fn milliseconds(value:Duration)->f64 {value.as_secs_f64()*1000.}

fn module_off() -> &'static str { daozai::tr!("该功能已在「页面管理」中关闭", "This feature is disabled in Pages") }

impl Shell {
    fn sync_mail(&mut self, force: bool) {
        let Some(service) = self.accounts.mail.as_ref() else { return };
        let enabled = self.app.mail_active();
        let interval = self.app.settings.mail_interval;
        let accounts = self.app.mail_accounts();
        if !force && self.accounts.mail_settings.as_ref().is_some_and(|(on, seconds, old)| {
            *on == enabled && *seconds == interval && old.as_slice() == accounts
        }) {
            return;
        }
        service.sync(if enabled { accounts } else { &[] }, interval);
        self.accounts.mail_settings = Some((enabled, interval, accounts.to_vec()));
    }

    #[cfg(windows)]
    fn sync_capture_exclusion(app: &mut App, window: Option<&mut daozai::native::Window>) -> bool {
        let saved=app.settings.exclude_from_capture;
        let change=app.capture_exclusion_request.take();
        let desired=change.unwrap_or(saved);
        let rejected=if let Some(native)=window {
            let pending=native.take_capture_exclusion_error();
            match (pending,change) {
                (None,Some(enabled))=>{native.set_capture_exclusion(enabled);native.take_capture_exclusion_error()}
                (previous,_)=>previous,
            }
        } else if desired {
            Some(daozai::tr!("当前窗口无法应用截图和录屏隐藏。","This window could not be excluded from screenshots and recordings.").to_string())
        } else {None};
        let applied=desired && rejected.is_none();
        if applied!=saved {app.settings.exclude_from_capture=applied;app.settings.save();}
        let redraw=change.is_some()||rejected.is_some();
        if let Some(error)=rejected {
            if saved && !app.settings_open {app.say(daozai::tr!("截图和录屏隐藏未生效","Could not exclude Jino的小岛 from screen capture"));}
            app.capture_exclusion_error=Some(error);
        }
        redraw
    }

    #[cfg(all(windows, feature = "sdk-material"))]
    fn reconcile_material(&mut self, ctx: &egui::Context, state: Option<&eframe::egui_wgpu::RenderState>) {
        use daozai::material::Runtime;

        if self.material_debug { return; }
        let spec = self.app.material_spec();
        let id = spec.as_ref().map(|spec| spec.id);
        let changed = id != self.material_requested_id.as_deref();
        if changed {
            self.material_requested_id = id.map(str::to_owned);
            self.material_retry.reset();
            self.app.material_unavailable = false;
        }
        // 通用设置的兼容渲染开关在重启时切换后端，期间沿用当前已加载的材质。
        let Some(spec) = spec else {
            if self.material.take().is_some() {
                self.app.material_active_id = None;
                self.material_source = None;
                ctx.request_repaint();
            }
            return;
        };
        if let Some(wait) = self.material_retry.remaining(Instant::now()) {
            schedule_repaint(ctx, wait);
            return;
        }
        let options = spec.options;
        if self.app.material_active_id.as_deref() == Some(spec.id)
            && self.material_source.as_deref() == Some(spec.source)
        {
            if let Some(material) = &mut self.material {
                material.set_options(options);
                return;
            }
        }
        let Some((_, state)) = self.native.as_ref().filter(|w| w.material_window().is_some()).zip(state) else {
            let first_attempt=self.material_retry.failed(Instant::now());
            if first_attempt { use_native_material(&mut self.app, ctx, "当前图形后端没有支持桌面折射的透明交换链"); }
            return;
        };
        match Runtime::load(state, spec.source, options) {
            Ok(runtime) => {
                self.material_source = Some(spec.source.to_owned());
                self.app.material_unavailable = false;
                self.app.material_active_id = Some(spec.id.to_owned());
                self.material = Some(runtime);
            }
            Err(error) => {
                self.material = None;
                self.app.material_active_id = None;
                self.material_source = None;
                if self.material_retry.failed(Instant::now()) { use_native_material(&mut self.app, ctx, &error); }
            }
        }
    }

    /// 先拉起新进程（它会等本进程退出），再像托盘「退出」一样摘图标后结束。拉起失败时返回 false。
    fn restart_app(&mut self)->bool {
        let isolated=profiling_island();
        let flags=&["--sdk-profile-island"][..usize::from(isolated)];
        if diagnostics::spawn_replacement_with_args(flags){
            self.app.save_window_before_exit();
            #[cfg(windows)]
            if let Some(icon)=self.tray.as_ref(){icon.exit_process();}
            std::process::exit(0);
        }
        false
    }

    fn new(cc:&eframe::CreationContext<'_>)->Self {
        diagnostics::graphics(cc);
        let gpu=cc.wgpu_render_state.as_ref();
        let running_compat=gpu.is_some();
        let dx12=gpu.map(|state|state.adapter.get_info().backend)==Some(eframe::wgpu::Backend::Dx12);
        daozai::renderer::set_compat_dx12(dx12);
        diagnostics::startup("加载本地配置");
        let mut app=App::new(&cc.egui_ctx,Options::default());
        #[cfg(windows)] app.start_agent_listener(&cc.egui_ctx);
        #[cfg(all(windows, feature = "sdk-material"))]
        let material_debug = daozai::material::debug_requested();
        app.render_compat_running=running_compat;
        diagnostics::startup("迁移配置");
        if !shell_host::demo("DAOZAI_QUOTA_DEMO"){app.migrate_merged_switches();}
        diagnostics::startup("启动剪贴板记录");
        startup_route(std::env::args().skip(1)).open(&mut app);
        #[cfg(feature="record")]
        if std::env::var("DAOZAI_MAIL_DEMO").is_ok(){app.mail_demo();}
        #[cfg(feature="record")]
        if std::env::var("DAOZAI_CAL_DEMO").is_ok(){app.calendar_demo();}
        #[cfg(feature="record")]
        if let Ok(mode)=std::env::var("DAOZAI_QUOTA_DEMO"){app.quota_demo(&mode);}
        diagnostics::startup("初始化媒体和托盘");
        let media = smtc::shared();
        let mut media_poller = None;
        smtc::Poller::sync(&mut media_poller, &media, &cc.egui_ctx, app.module_on(app::MUSIC_PAGE));
        #[cfg(windows)]
        let autostart = daozai::tray::autostart_enabled();
        #[cfg(windows)]
        let tray = if profiling_island(){None}else{app.start_tray(daozai::tray::State {
            pet: app.settings.pet,
            minimal: app.settings.minimal,
            active_only: app.active_only(),
            autostart,
        })};
        diagnostics::startup("初始化通知监听");
        #[cfg(windows)]
        let notification_scope=daozai::messenger::NotificationFilter::active(&app.settings);
        #[cfg(windows)] let incoming=if notification_scope.is_some() {match daozai::system::connect_with_settings(cc.egui_ctx.clone(),&app.settings){Ok(rx)=>Some(rx),Err(e)=>{app.listener_status=daozai::tr!("Windows 无法读取通知：{}", "Could not read Windows notifications: {}";e.code());None}}}else{None};
        // 音频、网络与输入法查询由后台完成，避免首帧等待系统服务。
        diagnostics::startup("创建后台采样与窗口");
        let initial_input=None;
        #[cfg(windows)] let system_state=daozai::system::Snapshot::default();
        #[cfg(windows)] let system_rx=daozai::system::observe(cc.egui_ctx.clone(),system_state.clone(),initial_input);
        // 岛体大小只作用于主窗口，在首帧之前生效，避免启动时先按 100% 闪一下。
        #[cfg(windows)] eframe::set_root_viewport_scale(app.settings.island_scale());
        #[cfg(windows)]
        let native = {
            let mut window = daozai::native::Window::new(cc);
            if app.settings.exclude_from_capture {
                app.capture_exclusion_request = Some(true);
            }
            Self::sync_capture_exclusion(&mut app, window.as_mut());
            window
        };
        #[cfg(all(windows, feature = "sdk-material"))]
        if let Some(error) = daozai::material::take_startup_failure() {
            use_native_material(&mut app, &cc.egui_ctx, &error);
        }
        #[cfg(all(windows, feature = "sdk-material"))]
        let material = native.as_ref()
            .filter(|window| material_debug && window.material_window().is_some())
            .zip(cc.wgpu_render_state.as_ref())
            .and_then(|(_, state)| {
                match daozai::material::Runtime::debug(state) {
                    Ok(runtime) => Some(runtime),
                    Err(error) => {
                        use_native_material(&mut app, &cc.egui_ctx, &error);
                        None
                    }
                }
            });
        #[cfg(all(windows, feature = "sdk-material"))]
        let material_requested_id = app.material_spec().map(|spec| spec.id.to_owned());
        Self {
            app,
            t0: Instant::now(),
            clock: Clock::default(),
            #[cfg(windows)] pace: Pace::default(),
            #[cfg(windows)] readback: LayerReadback::default(),
            #[cfg(windows)] was_interactive_transition:false,
            #[cfg(windows)] strip_order_watch:Default::default(),
            media,
            seek_rx: None,
            media_control:None,
            music_volume_rx:None,
            _resource_monitor:daozai::resources::Monitor::start(daozai::model::config_dir().join("diagnostics")),
            resource_at:PollClock::default(),
            #[cfg(windows)]
            renderer_watch:RendererWatch::new(),
            guard_notified:false,
            media_poller,
            media_fast_until: None,
            placed: false,
            placement_at: PollClock::default(),
            placement_scale: 0.0,
            #[cfg(windows)] placed_bounds:None,
            #[cfg(windows)] horizontal_width:app::WIN_W,
            #[cfg(windows)]
            placement: DockPlacement::default(),
            #[cfg(windows)]
            placed_display: String::new(),
            #[cfg(windows)]
            oled_shift: (0, 0),
            win_x: 0.0,
            sys: (None, false, PollClock::default()),
            #[cfg(windows)]
            system_state,
            #[cfg(windows)] system_ready:false,
            #[cfg(windows)] system_rx,
            game:false,
            fullscreen:None,
            input_state:daozai::input::Monitor::new(initial_input),
            #[cfg(windows)] input_keys:None,
            #[cfg(windows)] conversations:chat_runtime::Conversations::new(incoming,notification_scope),
            #[cfg(windows)] hidden:false,
            #[cfg(windows)] backdrop:None,
            #[cfg(windows)]
            native,
            #[cfg(all(windows, feature = "sdk-material"))]
            material,
            #[cfg(all(windows, feature = "sdk-material"))]
            material_debug,
            #[cfg(all(windows, feature = "sdk-material"))]
            material_requested_id,
            #[cfg(all(windows, feature = "sdk-material"))]
            material_source: None,
            #[cfg(all(windows, feature = "sdk-material"))]
            material_retry: Default::default(),
            #[cfg(windows)]
            tray,
            #[cfg(windows)]
            autostart,
            devices: DeviceFeed::default(),
            volume_quiet: PollClock::default(),
            accounts:shell_host::Accounts::default(),
            clipboard_watch:None,
        }
    }

    #[cfg(windows)]
    fn poll_tray(&mut self) {
        use daozai::tray::{self, Event};
        let events = self.tray.as_ref().map(|t| t.poll()).unwrap_or_default();
        for e in events {
            match e {
                Event::OpenSettings=>self.app.open_settings(),
                Event::OpenAbout=>self.app.open_about(),
                Event::OpenAppearance=>self.app.open_appearance(),
                Event::OpenCalendar=>self.app.open_calendar(None),
                Event::TogglePet => {
                    self.app.set_pet(!self.app.settings.pet);
                    self.app.say(if self.app.settings.pet { daozai::tr!("Jino 已打开", "Jino enabled") } else { daozai::tr!("Jino 已关闭", "Jino disabled") });
                }
                Event::ToggleActiveOnly => self.app.toggle_active_only(),
                Event::ToggleMinimal => {
                    self.app.set_minimal(!self.app.settings.minimal);
                    self.app.say(if self.app.settings.minimal { daozai::tr!("已开启收至灵动条", "Collapse to strip enabled") } else { daozai::tr!("已关闭收至灵动条", "Collapse to strip disabled") });
                }
                Event::ToggleAutostart => self.toggle_autostart(true),
            }
        }
        if let Some(t) = &self.tray {
            t.sync(tray::State { pet: self.app.settings.pet, minimal: self.app.settings.minimal, active_only:self.app.active_only(), autostart: self.autostart });
        }
    }

    #[cfg(windows)]
    fn next_horizontal_width(&self, scale: f32) -> f32 {
        let available = self.placed_bounds.map_or(app::WIN_W, |bounds| {
            (bounds.right - bounds.left) as f32 / scale
        });
        daozai::display_layout::horizontal_canvas_width(
            self.app.requested_horizontal_width(), self.horizontal_width, available,
        )
    }

}

impl eframe::App for Shell {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    #[cfg(windows)]
    fn raw_input_hook(&mut self, ctx:&egui::Context, input:&mut egui::RawInput) {
        self.fit_canvas(ctx,input);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let update_start=Instant::now();
        #[cfg(all(windows, feature = "sdk-material"))]
        self.reconcile_material(ctx, _frame.wgpu_render_state());
        daozai::resources::FRAMES.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
        let frame_start=Instant::now();
        static FRAME_TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let trace = *FRAME_TRACE.get_or_init(||std::env::var_os("DAOZAI_FRAME_TRACE").is_some());
        let mut marks = smallvec::SmallVec::<[(&'static str, Duration); 8]>::new();
        macro_rules! mark { ($name:expr) => { if trace { marks.push(($name, frame_start.elapsed())); } } }
        #[cfg(windows)]
        measure_resources(&mut self.resource_at,ctx,_frame.wgpu_render_state());
        let music_on=self.app.module_on(app::MUSIC_PAGE);
        let guarded=daozai::resources::GUARD.tripped();
        #[cfg(windows)]
        if let Some(state)=_frame.wgpu_render_state() {
            if let Some(reason)=self.renderer_watch.check(state,guarded,&self.app.displays,&self.app.settings.display_id) {
                diagnostics::note_renderer_restart(&reason);
                self.restart_app();
            }
        }
        if music_on && guarded && !self.guard_notified {
            // 资源保护熔断：停止音乐会话轮询（含封面、网易云日志）与歌词查询，保住用户电脑，重启后恢复。
            self.guard_notified=true;self.app.opts.fetch_lyrics=false;
            self.app.alert("Jino的小岛已暂停音乐功能",daozai::tr!("检测到资源占用异常，已暂停读取音乐信息和歌词。重启Jino的小岛即可恢复；诊断记录在数据目录的 diagnostics 文件夹。", "High resource usage detected. Restart Jino的小岛 to resume music and lyrics. Details are in the diagnostics folder."),0,false);
        }
        smtc::Poller::sync(&mut self.media_poller, &self.media, ctx, music_on && !guarded);
        if !music_on {
            self.seek_rx=None;
            self.music_volume_rx=None;
            self.media_fast_until=None;
        }
        if self.media_fast_until.is_some_and(|until|Instant::now()>=until){self.media_fast_until=None;}
        if let Some(poller) = &self.media_poller {
            poller.set_interval(if self.media_fast_until.is_some() { smtc::POLL_FAST } else { self.app.media_poll_interval() });
        }
        // 设置里改了岛体大小：下一帧起主窗口按新倍率栅格化，定位逻辑随像素比变化同步调整画布。
        #[cfg(windows)] eframe::set_root_viewport_scale(self.app.settings.island_scale());
        #[cfg(windows)]
        {
            self.pace.advance(_frame.interactive_frame_start,self.native.as_ref(),self.app.displays.len()>1);
            self.app.animation_interval=self.pace.interval;
        }
        mark!("帧间隔等待");
        #[cfg(windows)]
        self.poll_tray();
        #[cfg(windows)]
        let foreground_changed=self.native.as_mut().is_some_and(|window|window.take_foreground_change());
        #[cfg(windows)]
        if foreground_changed {
            self.app.refresh_front_app();
            // 切到别的程序：收起，并在光标离开前不再自动展开
            self.app.foreground_changed(ctx);
        }
        self.place_window(ctx);
        mark!("定位");
        #[cfg(windows)]
        {
            self.poll_system();
            mark!("系统状态");
            self.devices.poll(&mut self.app,ctx);
            mark!("蓝牙与无线");
            self.poll_messages(ctx, foreground_changed);
        }
        self.poll_media_replies();
        mark!("消息客户端");
        let mut env = self.env(ctx);
        #[cfg(windows)]
        {
            let skin=self.app.effective_skin();
            #[cfg(feature="sdk-material")]
            let sample_liquid=!env.material_active || !env.material_appearance.ready;
            #[cfg(not(feature="sdk-material"))]
            let sample_liquid=true;
            let needs_brightness=self.app.ambient_enabled() || skin.is_glass() || (skin==daozai::model::Skin::Liquid && sample_liquid);
            if needs_brightness && !self.hidden && !env.screen_locked {
                let sampler=self.backdrop.get_or_insert_with(daozai::backdrop::Sampler::start);
                let ppp=ctx.pixels_per_point();
                if let Some(origin)=self.native.as_ref().and_then(|w|w.logical_origin(ppp)) {
                    let points=self.app.backdrop_points(self.horizontal_width);
                    sampler.set_material_points(points.map(|(x,y)|(((origin.x+x)*ppp).round() as i32,((origin.y+y)*ppp).round() as i32)), skin==daozai::model::Skin::Liquid);
                }
            } else {
                self.backdrop=None;
            }
        }
        mark!("环境");
        #[cfg(windows)]
        if self.native.as_ref().is_some_and(|w|w.page_scroll_cancelled()) {self.app.cancel_page_scroll();}
        self.service_settings(ctx);
        mark!("模块对齐");
        self.poll_accounts();
        mark!("邮件日程额度");
        let pre_cost=frame_start.elapsed();
        #[cfg(all(windows, feature = "sdk-material"))]
        if !env.material_active {
            if let Some(material) = &mut self.material { material.suspend(); }
        }
        // The sampler owns each device list between frames. Lend its allocation to
        // the public frame input while painting, including any nested material draw.
        std::mem::swap(&mut self.devices.paired, &mut env.bt);
        std::mem::swap(&mut self.devices.receivers, &mut env.receivers);
        let out = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::TRANSPARENT))
            .show(ctx, |ui| {
                // 左右停靠时画布是竖向的 SIDE_W × SIDE_H。
                #[cfg(windows)]
                let width = self.horizontal_width;
                #[cfg(not(windows))]
                let width = app::WIN_W;
                let size=if self.app.settings.dock.is_side() {egui::vec2(daozai::side_dock::SIDE_W,daozai::side_dock::SIDE_H)} else {egui::vec2(width,app::WIN_H)};
                let win = egui::Rect::from_min_size(ui.max_rect().min,size);
                let mut draw = || self.app.frame(ui, win, &env);
                #[cfg(all(windows, feature = "sdk-material"))]
                if let Some(material) = self.material.as_mut().filter(|_| env.material_active) {
                    return material.draw(draw);
                }
                draw()
            }).inner;
        std::mem::swap(&mut self.devices.paired, &mut env.bt);
        std::mem::swap(&mut self.devices.receivers, &mut env.receivers);
        #[cfg(windows)]
        if !self.app.settings.dock.is_side() && self.next_horizontal_width(ctx.pixels_per_point()) != self.horizontal_width {
            ctx.request_repaint();
        }
        let draw_cost=frame_start.elapsed()-pre_cost;
        #[allow(unused_mut)]
        let mut native_cost=Duration::ZERO;
        #[allow(unused_mut)]
        let mut readback_trace = ([0_usize; 2], Duration::ZERO, false);
        #[cfg(windows)]
        let mut window_timings=None;
        #[cfg(all(windows, feature = "sdk-material"))]
        let mut out = out;
        #[cfg(windows)]
        // 页面自己驱动的动画（天气日出日落、性能详情、翻页后的页面缓动）靠 egui 立即重绘推进，
        // 兼容渲染下也按交互帧交付。
        let page_animating = self.app.render_compat_running && out.expanded
            && ctx.requested_repaint_last_pass();
        #[cfg(windows)]
        // Visible eyelid frames, including the final open pose, need timely delivery
        // through the layered-window readback even with no mouse activity.
        let interactive_transition = !self.hidden && (out.interactive_transition || page_animating || out.face_blinking);
        #[cfg(windows)]
        let last_transition_frame = std::mem::replace(&mut self.was_interactive_transition,interactive_transition);

        #[cfg(windows)]
        {
            // 先处理本帧输入和动画，再决定是否移动，避免悬停或按下的首帧仍使用旧状态。
            let hovering=env.cursor.is_some_and(|p|out.hit.contains(p)||out.notice_hit.is_some_and(|r|r.contains(p))||out.source_hits.iter().any(|r|p.distance_sq(r.center())<=r.width().powi(2)*0.25));
            let shift=if !self.app.settings.oled_shift {(0,0)}
                else if !self.hidden && !hovering && self.app.oled_shift_idle(ctx) {
                    ctx.request_repaint_after(daozai::oled_shift::until_next_step(self.t0.elapsed()));
                    let target=daozai::oled_shift::shift(true,self.app.settings.dock,self.t0.elapsed());
                    daozai::oled_shift::toward(self.oled_shift,target)
                } else {self.oled_shift};
            if shift!=self.oled_shift {
                self.oled_shift=shift;
                let display=daozai::display_layout::selected(&self.app.displays,&self.app.settings.display_id);
                if display.is_some_and(|d|self.native.as_mut().is_some_and(|w|w.place_on_display(ctx.pixels_per_point(),d.dock_bounds(self.app.settings.dock,self.app.settings.avoids_top_bar()),self.app.placement_offset(),self.app.settings.dock,shift,self.app.drag_window_offset(),self.horizontal_width))) {
                    self.placement.pixel_shift=shift;
                }
                ctx.request_repaint();
            }
        }

        #[cfg(windows)]
        if let Some(native) = &mut self.native {
            native.begin_crop_frame(_frame.root_gl_front_ready);
            let finish_transition=interactive_transition||last_transition_frame&&!self.hidden;
            readback_trace=self.readback.deliver(ctx,native,&out,finish_transition,self.app.render_compat_running,
                out.visible_region(env.screen_locked,self.hidden).is_some(),self.pace.started+self.pace.interval);
            let r = |r: egui::Rect| (r.left(), r.top(), r.width(), r.height());
            // 保留主窗口的事件循环，避免全屏隐藏后设置窗口无法关闭或重新打开。
            let quiet = self.hidden || env.screen_locked;
            let passive=quiet || env.pass_input;
            let region = out.visible_region(env.screen_locked, self.hidden).map_or((0.,0.,0.,0.), r);
            let hit=if passive || out.click_through && out.notice_hit.is_none() {(0.0,0.0,0.0,0.0)} else {r(out.hit)};
            let ppp=ctx.pixels_per_point();
            let glass=if quiet {None}else{out.glass.as_deref()};
            #[cfg(all(windows, feature = "sdk-material"))]
            let glass=glass.filter(|_| self.material.is_none());
            // 系统模糊要铺满整块轮廓，开着时不收紧窗口外框。
            let tight=(!quiet && native.supports_compact_bounds() && !out.blur
                && !self.app.settings.minimal && !out.click_through).then(||{
                let painted=ctx.paint_bounds();
                if painted.is_positive() {
                    out.source_hits.iter().copied().fold(painted.expand(2.0/ppp).union(out.hit).union(out.notice_hit.unwrap_or(egui::Rect::NOTHING)),egui::Rect::union).intersect(out.region)
                } else {out.region}
            });
            native.request_crop(tight,out.geometry_transitioning);
            let native_start=Instant::now();
            let (wait,timings)=native.update(region, hit, if passive{None}else{out.notice_hit.map(r)},if passive{None}else{out.file_drop_zone.map(r)},glass,out.blur && !quiet,ppp, out.editing && !quiet, !quiet && out.expanded,if quiet {None}else{out.resident_clip.as_deref()},if passive{&[]}else{&out.source_hits});
            native.clip_fullscreen_layers(out.collapsed_strip.filter(|_| self.hidden), ppp);
            let repaint_start=Instant::now();
            if let Some(wait)=wait {
                ctx.request_repaint_after(wait);
            }
            let pill_hover=(!self.hidden && out.resident_clip.is_some()
                && self.app.settings.island_shape==daozai::model::IslandShape::Pill).then_some(out.hit);
            let outside_hover_cursor=env.desktop_cursor.filter(|_| !self.hidden && out.watch_outside_hover);
            let face_cursor=out.face_gaze.zip(env.desktop_cursor).filter(|_| !self.hidden);
            let hover_start=Instant::now();
            native.watch_outside_hover(pill_hover,outside_hover_cursor,face_cursor,ppp,self.app.settings.dock);
            let now=Instant::now();
            native_cost=now-native_start;
            window_timings=Some((timings,hover_start-repaint_start,now-hover_start));
            _frame.root_window_offset=native.paint_offset();
            native.set_page_scroll_area(out.page_scroll_area.filter(|_|!passive && out.expanded),ppp);
            let check_strip = self.strip_order_watch.check_due(out.collapsed_strip.is_some(), foreground_changed);
            if let Some(strip) = out.collapsed_strip.filter(|_| check_strip) {
                native.keep_strip_visible(strip, ppp);
            }
            if out.collapsed_strip.is_none() && !quiet && self.app.settings.dock==daozai::model::Dock::Top {
                let on_top=self.app.settings.avoid_top_bar && self.app.settings.top_bar_on_top;
                if let Some(display)=daozai::display_layout::selected(&self.app.displays,&self.app.settings.display_id)
                    .filter(|_|on_top || out.top_bar_notice.is_some()) {
                    let notice=out.top_bar_notice.filter(|_|!on_top).map(|rect|(rect,ppp));
                    native.keep_above_top_bar(display.bounds,notice);
                }
            }
        }
        #[cfg(all(windows, feature = "sdk-material"))]
        if let Some((material, window)) = self.material.as_mut().zip(self.native.as_mut()) {
            // Position the HWND before mapping the material to physical desktop coordinates.
            match material.finish(ctx, window, &mut out, env.t, env.desktop_cursor) {
                Ok(delay) => {
                    if material.appearance().ready { self.material_retry.reset(); }
                    if let Some(delay) = delay { schedule_repaint(ctx, delay); }
                }
                Err(error) => {
                    self.material = None;
                    let installed = self.app.material_active_id.take().is_some();
                    if installed { self.material_source = None; }
                    if self.material_retry.failed(Instant::now()) {
                        use_native_material(&mut self.app, ctx, &error);
                    }
                }
            }
        }
        for command in out.cmds {self.run_command(ctx,command,env.screen_locked);}
        #[cfg(windows)]
        if let Some(cmd) = self.app.taskbar_viewport(ctx, &env, self.fullscreen,
            #[cfg(feature="sdk-material")] _frame.wgpu_render_state().filter(|_| self.material.is_some()),
            #[cfg(not(feature="sdk-material"))] None,
        ) {
            self.run_command(ctx,cmd,env.screen_locked);
        }
        #[cfg(windows)]
        if let Some(cmd)=self.app.search_viewport(ctx,env.screen_locked) {
            self.run_command(ctx,cmd,env.screen_locked);
        }
        self.clock.recycle(&mut env);

        #[cfg(windows)] let autostart = self.autostart;
        #[cfg(not(windows))] let autostart = false;
        let settings_start=Instant::now();
        self.app.settings_ui(ctx, autostart);
        let settings_cost=settings_start.elapsed();
        #[cfg(windows)]
        if Self::sync_capture_exclusion(&mut self.app, self.native.as_mut()) {
            ctx.request_repaint();
        }
        self.app.mail_reader_ui(ctx);
        // 交互切换以帧起点为准，扣掉本帧已经花费的时间。
        let mut repaint=out.repaint_after;
        #[cfg(windows)] {
            if self.hidden {repaint=Duration::from_secs(1);}
            else if interactive_transition || repaint<=self.pace.interval {repaint=repaint.min(self.pace.interval).saturating_sub(self.pace.started.elapsed());}
        }
        schedule_repaint(ctx,repaint);
        let elapsed=frame_start.elapsed();
        if elapsed>=Duration::from_millis(60) {
            #[cfg(windows)]
            let detail=window_timings.map(|(update,queue,hover)| format!(
                "｜窗口分段（ms） {update}、重绘调度 {:.1}、悬停 {:.1}",milliseconds(queue),milliseconds(hover))).unwrap_or_default();
            #[cfg(not(windows))] let detail=String::new();
            let (page,open)=self.app.debug_state();
            let wall_time=chrono::Utc::now().timestamp_millis();
            let pid=std::process::id();
            let line=format!("帧 {:.0} ms｜页面 {page}｜展开 {open}｜前置 {:.0}｜岛体 {:.0}｜窗口 {:.0}｜设置 {:.0}｜time_ms={wall_time} pid={pid} compat={}{detail}",
                milliseconds(elapsed),milliseconds(pre_cost),milliseconds(draw_cost),milliseconds(native_cost),milliseconds(settings_cost),self.app.render_compat_running);
            daozai::resources::append_log(&daozai::model::config_dir().join("diagnostics"),"frames",&line);
        }
        if !trace { return; }
        thread_local!{
            static PREVIOUS_FRAME:std::cell::Cell<Option<(Instant,Duration,[Duration;4])>>=const{std::cell::Cell::new(None)};
        }
        let timing = [pre_cost,settings_cost,elapsed.saturating_sub(pre_cost+draw_cost+native_cost+settings_cost),update_start.elapsed().saturating_sub(elapsed)];
        let previous = PREVIOUS_FRAME.replace(Some((frame_start,elapsed,timing)));
        if out.repaint_after<=Duration::from_millis(34) || ctx.requested_repaint_last_pass() {
            if let Some((start,logic,parts))=previous {
                use std::fmt::Write;
                let interval=frame_start.saturating_duration_since(start);
                let mut pre_parts=String::new();
                let mut last=Duration::ZERO;
                for (name,at) in marks {
                    let part=at.saturating_sub(last);
                    last=at;
                    if part<Duration::from_micros(500) {continue;}
                    if !pre_parts.is_empty() {pre_parts.push('、');}
                    let _=write!(pre_parts,"{name} {:.1}",part.as_secs_f64()*1000.0);
                }
                let (page,open)=self.app.debug_state();
                daozai::resources::append_log(&daozai::model::config_dir().join("diagnostics"),"frames",
                    &format!("间隔 {:.0} ms｜页面 {}｜展开 {}｜上帧逻辑 {:.1}（前置 {:.1}、设置窗口 {:.1}、其余 {:.1}、材质与提醒 {:.1}）｜逻辑之外 {:.1}｜本帧岛体 {:.1}｜窗口 {:.1}｜本帧前置：{}｜过渡 {} 交互起点 {} 兼容 {}｜读回 {}×{}｜分层呈现 {} {:.2} ms",
                        interval.as_secs_f64()*1000.0,page,open,logic.as_secs_f64()*1000.0,
                        parts[0].as_secs_f64()*1000.0,parts[1].as_secs_f64()*1000.0,parts[2].as_secs_f64()*1000.0,parts[3].as_secs_f64()*1000.0,
                        interval.saturating_sub(logic).as_secs_f64()*1000.0,draw_cost.as_secs_f64()*1000.0,
                        native_cost.as_secs_f64()*1000.0,pre_parts,out.interactive_transition,
                        _frame.interactive_frame_start.is_some(),self.app.render_compat_running,
                        readback_trace.0[0], readback_trace.0[1], readback_trace.2, readback_trace.1.as_secs_f64() * 1000.0));
            }
        }
    }
}

// ---------------- 额度线程对齐 ----------------

/// 额度线程只关心总开关和账号身份；别名、置顶只影响显示，改了不重新查询。
/// `enabled` 是生效的开关：AI 额度模块开启且额度设置里打开。
fn quota_sig(enabled:bool,config:&daozai::quota::Config)->(bool,Vec<daozai::quota::Account>){
    (enabled,config.accounts.iter().cloned().map(|mut a|{a.alias.clear();a.pinned=false;a}).collect())
}

/// 与 `quota_sig(enabled,config)==*known` 等价，但每帧调用时不复制账号。
fn quota_sig_matches(known:&(bool,Vec<daozai::quota::Account>),enabled:bool,config:&daozai::quota::Config)->bool{
    known.0==enabled && known.1.len()==config.accounts.len() && known.1.iter().zip(&config.accounts).all(|(known,current)|{
        // 不用 `..`：账号新增字段时这里会编译失败，提醒决定新字段是否需要重新查询。
        let daozai::quota::Account{id,provider,alias:_,source,slot,enabled,pinned:_}=current;
        known.id==*id && known.provider==*provider && known.source==*source && known.slot==*slot && known.enabled==*enabled
    })
}

#[cfg(test)]
mod quota_sig_tests {
    use super::*;
    use daozai::quota::{Account,Config};

    fn account(id:&str)->Account{
        Account{id:id.into(),provider:daozai::quota::Provider::Claude,alias:"工作".into(),source:"a.json".into(),slot:None,enabled:true,pinned:false}
    }

    #[test]
    fn matching_without_copy_agrees_with_the_copied_signature(){
        let mut config=Config::default();
        config.accounts=vec![account("a"),account("b")];
        let known=quota_sig(true,&config);
        assert!(quota_sig_matches(&known,true,&config));
        let mut display_only=config.clone();display_only.accounts[0].alias="改名".into();display_only.accounts[1].pinned=true;
        assert!(quota_sig_matches(&known,true,&display_only),"改别名、置顶不应重新查询");
        assert_eq!(quota_sig(true,&display_only),known);
        let changes:[fn(&mut Config);6]=[
            |c|c.enabled=false,
            |c|c.accounts[1].enabled=false,
            |c|c.accounts[0].source="b.json".into(),
            |c|c.accounts[0].slot=Some("org".into()),
            |c|{c.accounts.pop();},
            |c|c.accounts.swap(0,1),
        ];
        for change in changes {
            let mut changed=config.clone();change(&mut changed);
            assert!(!quota_sig_matches(&known,changed.enabled,&changed));
            assert_ne!(quota_sig(changed.enabled,&changed),known,"两种判断必须一致");
        }
        assert!(!quota_sig_matches(&known,false,&config),"关闭 AI 额度模块后应停止查询");
    }
}

// ---------------- 系统信息 ----------------

fn schedule_repaint(ctx:&egui::Context,interval:Duration){
    // egui 会预减一帧；本程序自行调度刷新，补回后才能保持实际的等待间隔。
    let predicted=ctx.input(|i|Duration::from_secs_f32(i.predicted_dt));
    ctx.request_repaint_after(interval.saturating_add(predicted));
}

#[cfg(test)]
mod repaint_tests {
    use super::*;

    fn scheduled_delay(interval:Duration,immediate:bool)->Duration{
        let ctx=egui::Context::default();
        let mut delay=Duration::ZERO;
        for frame in 0..4 {
            let output=ctx.run(egui::RawInput{time:Some(frame as f64),predicted_dt:1.0/60.0,..Default::default()},|ctx|{
                if immediate{ctx.request_repaint();}
                schedule_repaint(ctx,interval);
            });
            delay=output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        delay
    }

    #[test]
    fn background_repaint_keeps_the_requested_frame_interval(){
        for fps in [60.0,30.0,20.0,10.0,1.0] {
            let interval=Duration::from_secs_f64(1.0/fps);
            let actual=scheduled_delay(interval,false);
            assert!(actual.abs_diff(interval)<Duration::from_micros(1),"目标 {fps} 帧不应被提前唤醒：{actual:?}");
        }
    }

    #[test]
    fn interaction_and_service_events_still_repaint_immediately(){
        assert_eq!(scheduled_delay(Duration::from_secs(1),true),Duration::ZERO);
    }
}

#[cfg(all(test,windows))]
mod open_path_tests {
    use super::*;
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED,ERROR_CANCELLED,ERROR_FILE_NOT_FOUND,ERROR_NO_ASSOCIATION};
    fn error(code:windows::Win32::Foundation::WIN32_ERROR)->windows::core::Error{windows::core::Error::from_hresult(windows::core::HRESULT::from_win32(code.0))}

    #[test]
    fn unassociated_files_offer_open_with_and_cancellation_is_normal(){
        let path=std::env::temp_dir().join(format!("Jino的小岛 无关联-{}.daozai-open-test",std::process::id()));
        std::fs::write(&path,b"fixture").unwrap();
        for cancel in [false,true]{
            let mut chosen=false;
            let result=open_path_result(&path,Err(error(ERROR_NO_ASSOCIATION)),||{chosen=true;if cancel{Err(error(ERROR_CANCELLED))}else{Ok(())}});
            std::fs::remove_file(&path).unwrap();
            assert!(chosen,"文件没有默认关联时应提供系统打开方式");
            assert_eq!(result,Ok(()),"用户取消选择不应显示打开失败");
            if !cancel{std::fs::write(&path,b"fixture").unwrap();}
        }
    }

    #[test]
    fn default_apps_urls_and_other_errors_never_open_the_file_picker(){
        let file=std::env::temp_dir().join(format!("daozai-open-errors-{}",std::process::id()));
        std::fs::write(&file,b"fixture").unwrap();
        for result in [Ok(()),Err(error(ERROR_ACCESS_DENIED)),Err(error(ERROR_FILE_NOT_FOUND))]{
            let success=result.is_ok();
            let actual=open_path_result(&file,result,||panic!("已有默认程序或其他打开错误不应弹出选择器"));
            assert_eq!(actual.is_ok(),success);
        }
        assert!(open_path_result(&file,Err(error(ERROR_NO_ASSOCIATION)),||Err(error(ERROR_ACCESS_DENIED))).is_err(),"选择器失败应保留错误提示");
        std::fs::remove_file(file).unwrap();
        for (path,result,success) in [
            ("https://example.com",Ok(()),true),
            ("https://example.com",Err(error(ERROR_NO_ASSOCIATION)),false),
            ("missing.daozai-open-test",Err(error(ERROR_NO_ASSOCIATION)),false),
            ("missing.daozai-open-test",Err(error(ERROR_FILE_NOT_FOUND)),false),
            ("blocked.daozai-open-test",Err(error(ERROR_ACCESS_DENIED)),false),
        ]{
            let actual=open_path_result(std::path::Path::new(path),result,||panic!("非文件关联问题不能弹出打开方式"));
            assert_eq!(actual.is_ok(),success);
        }
    }
}

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    if std::env::args_os().nth(1).is_some_and(|arg|arg=="--mcp"){
        return match daozai::mcp::stdio(){Ok(())=>std::process::ExitCode::SUCCESS,Err(_)=>std::process::ExitCode::FAILURE};
    }
    #[cfg(windows)]
    if std::env::args_os().nth(1).is_some_and(|a|a=="--agent-hook") {
        daozai::agent_bridge::run_hook(&std::env::args().nth(2).unwrap_or_default());
        return std::process::ExitCode::SUCCESS;
    }
    daozai::locale::set(daozai::model::Settings::load().language);
    diagnostics::install();
    // 收集诊断：在单实例检查、创建窗口和初始化显卡之前处理，Jino的小岛启动即崩溃、卡死时也能用。
    #[cfg(windows)]
    if daozai::diagnostics_tool::requested(std::env::args()) {
        return match daozai::diagnostics_tool::run(&daozai::model::config_dir()) {
            Ok(_) => std::process::ExitCode::SUCCESS,
            Err(error) => {diagnostics::report(daozai::tr!("诊断收集未完成。", "Could not finish collecting diagnostics."), &error); std::process::ExitCode::FAILURE}
        };
    }
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            diagnostics::report(daozai::tr!("Jino的小岛启动或运行失败。", "Jino的小岛 could not start or encountered an error."), &error.to_string());
            std::process::ExitCode::FAILURE
        }
    }
}

// 性能复测使用独立数据目录，避开日常Jino的小岛的托盘和安装信息。
/// 兼容渲染（DX12）运行中的检查，见 `graphics::select_display_adapter`。
#[cfg(windows)]
#[derive(Default)]
struct RendererWatch {
    checked:PollClock,
    startup_monitor:Option<isize>,
    candidate_monitor:Option<isize>,
    done:bool,
}

#[cfg(windows)]
impl RendererWatch {
    fn new()->Self {
        Self { startup_monitor: graphics::island_monitor(), ..Self::default() }
    }

    fn monitor_mismatch(&mut self,island:isize,owns_display:bool,other_adapter:bool)->bool {
        if owns_display {self.startup_monitor.take();}
        let stable_target=(other_adapter && !owns_display && self.startup_monitor!=Some(island)).then_some(island);
        let previous=std::mem::replace(&mut self.candidate_monitor,stable_target);
        stable_target.is_some() && previous==stable_target
    }

    /// 返回需要重启的原因。每个进程最多触发一次。
    fn check(&mut self,state:&eframe::egui_wgpu::RenderState,guarded:bool,displays:&[daozai::display_layout::Display],display_id:&str)->Option<String> {
        if self.done || !daozai::renderer::compat_dx12() {return None;}
        if !self.checked.ready(Duration::from_secs(5)) {return None;}
        self.checked=PollClock::now();
        // 资源保护已熔断且内存严重超标：DX12 在这台电脑上内存失控（#351），下次启动改用 Vulkan。
        if guarded {
            let private=daozai::resources::snapshot().map_or(0,|value|value.private_bytes);
            if private>=1536*1024*1024 && daozai::renderer::request_backend_fallback(&format!("{:.1}GB",private as f64/(1u64<<30) as f64)) {
                self.done=true;
                return Some(format!("Direct3D 12 内存失控（{} MB），改用 Vulkan",private>>20));
            }
        }
        let Some(island)=daozai::display_layout::selected(displays,display_id)
            .and_then(|display|graphics::monitor_containing(display.bounds)) else {
            self.candidate_monitor=None;
            return None;
        };
        let owns_display=graphics::adapter_monitors(&state.adapter).contains(&island);
        let other_adapter=!owns_display && self.startup_monitor!=Some(island)
            && unsafe { state.adapter.as_hal::<eframe::wgpu::hal::api::Dx12, _, _>(
                |adapter| adapter.is_some_and(|adapter| adapter.another_adapter_drives_monitor(island))
            ) };
        // 连续两次（约 10 秒）都不一致才重启，避免拖动或插拔屏幕的过程中反复切换。
        if !self.monitor_mismatch(island,owns_display,other_adapter)
            || !diagnostics::display_adapter_restart_allowed() {return None;}
        self.done=true;
        Some(format!("岛所在的屏幕改由另一块显卡驱动（当前 {}），重启以换用该显卡",state.adapter.get_info().name))
    }
}

#[cfg(all(windows,test))]
#[test]
fn renderer_watch_retries_only_for_a_stable_display_change() {
    let mut watch=RendererWatch { startup_monitor:Some(1), ..Default::default() };
    for _ in 0..2 {
        assert!(!watch.monitor_mismatch(1,false,true));
    }
    assert!(!watch.monitor_mismatch(2,false,true));
    assert!(!watch.monitor_mismatch(3,false,true));
    assert!(watch.monitor_mismatch(3,false,true));
    assert!(!watch.monitor_mismatch(1,true,false));
    assert!(!watch.monitor_mismatch(1,false,true));
    assert!(watch.monitor_mismatch(1,false,true));
}

fn profiling_island()->bool {
    std::env::var_os("DAOZAI_DATA_DIR").is_some() && std::env::args().any(|a|a=="--sdk-profile-island")
}

#[cfg(all(windows, feature = "sdk-material"))]
fn replace_material_window(fallback: bool, reopen_appearance: bool) -> bool {
    let mut args = Vec::new();
    if fallback { args.push(daozai::material::FALLBACK_ARG); }
    if profiling_island() { args.push("--sdk-profile-island"); }
    if reopen_appearance { args.push("--appearance"); }
    diagnostics::spawn_replacement_with_args(&args)
}

#[cfg(all(windows, feature = "sdk-material"))]
fn use_native_material(app: &mut App, ctx: &egui::Context, reason: &str) {
    daozai::material::Runtime::report_failure(reason);
    app.material_active_id = None;
    app.material_unavailable = true;
    ctx.request_repaint();
}

fn run() -> eframe::Result<()> {
    // 自动重启或「立即重启」拉起的新进程：先等旧进程退出，再做单实例检查。
    diagnostics::wait_for_previous_instance();
    // 单实例（与原版同名互斥体）
    #[cfg(windows)]
    if !profiling_island() && !daozai::tray::single_instance() {
        let target=startup_route(std::env::args().skip(1)).existing();
        if !daozai::tray::activate_existing(target) {
            diagnostics::report("Jino的小岛已在运行，但暂时无法打开窗口。\n请稍后重试；若仍无法打开，请在任务管理器的“详细信息”中结束 Jino的小岛.exe 后重试。", "已有实例可能正在启动或已无响应。请稍后重试；若仍无法打开，请在任务管理器的“详细信息”中结束 Jino的小岛.exe，再重新启动。");
        }
        return Ok(());
    }
    daozai::model::prepare_capsule_profile().map_err(|error| eframe::Error::AppCreation(Box::new(error)))?;
    diagnostics::startup("初始化图形窗口");
    let viewport=egui::ViewportBuilder::default()
        .with_title("Jino的小岛")
        .with_icon(daozai::theme::app_icon())
        .with_inner_size(egui::vec2(app::CANVAS_W,app::WIN_H))
        .with_always_on_top().with_taskbar(false)
        .with_decorations(false).with_resizable(false)
        .with_active(false).with_visible(false).with_transparent(true);
    let opts=eframe::NativeOptions{viewport,vsync:!cfg!(windows),..eframe::NativeOptions::default()};
    graphics::run(opts,|opts|{
        let result=eframe::run_native("Jino的小岛",opts,Box::new(|cc|Ok(Box::new(Shell::new(cc)))));
        #[cfg(all(windows, feature = "sdk-material"))]
        if daozai::material::report_run_failure(&result) {
            // The native fallback paints the selected liquid theme on the new surface.
            if replace_material_window(true, std::env::args().any(|arg|arg=="--appearance")) { return Ok(()); }
        }
        result
    })
}
