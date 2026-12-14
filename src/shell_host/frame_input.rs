use crate::{app, egui, App, Env, PollClock, Shell};
use chrono::{Datelike, NaiveDate};
use std::fmt::Write;
use std::time::Duration;

#[derive(Default)]
pub(crate) struct DeviceFeed {
    pub(crate) paired: Vec<daozai::bt::Device>,
    pub(crate) receivers: Vec<daozai::bt::Device>,
    ready: bool,
    receivers_ready: bool,
    #[cfg(windows)]
    peripherals: Option<super::peripherals::Feed>,
    #[cfg(windows)]
    radio: Option<daozai::bt::Service>,
    #[cfg(windows)]
    usb: Option<daozai::bt::Service>,
}

#[cfg(windows)]
impl DeviceFeed {
    pub(crate) fn poll(&mut self, app: &mut App, ctx: &egui::Context) {
        if app.settings.notifications && app.settings.system_hud {
            if self.peripherals.is_none(){self.peripherals=super::peripherals::Feed::start(ctx);}
            if let Some(feed)=&self.peripherals {
                for event in feed.rx.try_iter(){
                    use super::peripherals::Event;
                    match event {
                        Event::State(title)=>app.alert(title,"",5,false),
                        Event::Print{job,title,progress,transition}=>app.print_feedback(job,title,progress,transition),
                    }
                }
            }
        }else{self.peripherals.take();}
        let page = app.module_on(app::BLUETOOTH_PAGE);
        if page || app.settings.bluetooth_notifications {
            let radio = self
                .radio
                .get_or_insert_with(|| daozai::bt::spawn(app.wireless_compat_store()));
            radio.set_airpods_active(page);
            if let Some(devices) = radio.rx.try_iter().last() {
                self.paired = devices;
                self.ready = true;
            }
        } else {
            self.radio.take();
            self.paired.clear();
            self.ready = false;
        }
        if page || app.settings.bluetooth_notifications {
            let service = self.usb.get_or_insert_with(|| {
                let wake = ctx.clone();
                daozai::bt::spawn_receivers(app.wireless_compat_store(), move || {
                    wake.request_repaint()
                })
            });
            if let Some(devices) = service.rx.try_iter().last() {
                self.receivers = devices;
                self.receivers_ready=true;
            }
        } else {
            self.usb.take();
            self.receivers.clear();
            self.receivers_ready=false;
        }
    }
}

#[derive(Default)]
pub(crate) struct Clock {
    strings: (String, String, String),
    day: Option<(NaiveDate, bool)>,
    time: Option<(u16, u16, u16)>,
}
impl Clock {
    // Own only the reusable text allocations between frames. Media artwork and other
    // transient window data remain eligible for release as soon as presentation ends.
    pub(crate) fn recycle(&mut self, out: &mut Env) {
        std::mem::swap(&mut self.strings.0, &mut out.clock);
        std::mem::swap(&mut self.strings.1, &mut out.today);
        std::mem::swap(&mut self.strings.2, &mut out.date);
    }
    fn fill(&mut self, output: &mut Env, today: NaiveDate, time: (u16, u16, u16), english: bool) {
        if self.time != Some(time) || output.clock.is_empty() {
            self.time = Some(time);
            output.clock.clear();
            let (hours, minutes, seconds) = time;
            let _ = write!(output.clock, "{hours:02}:{minutes:02}:{seconds:02}");
        }
        if self.day == Some((today, english)) && !output.date.is_empty() {
            return;
        }
        self.day = Some((today, english));
        output.today.clear();
        let _ = write!(output.today, "{today}");
        output.date.clear();
        if english {
            let _ = write!(output.date, "{}", today.format("%a, %b %-d"));
        } else {
            let weekday = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"]
                [today.weekday().num_days_from_monday() as usize];
            let _ = write!(
                output.date,
                "{}月{}日 {}",
                today.month(),
                today.day(),
                weekday
            );
        }
    }
    fn now(&mut self, out: &mut Env) {
        #[cfg(windows)]
        {
            let clock = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
            if let Some(day) = NaiveDate::from_ymd_opt(
                i32::from(clock.wYear),
                u32::from(clock.wMonth),
                u32::from(clock.wDay),
            ) {
                self.fill(
                    out,
                    day,
                    (clock.wHour, clock.wMinute, clock.wSecond),
                    daozai::locale::is_english(),
                );
            }
        }
        #[cfg(not(windows))]
        {
            use chrono::Timelike;
            let now = chrono::Local::now();
            self.fill(
                out,
                now.date_naive(),
                (now.hour() as u16, now.minute() as u16, now.second() as u16),
                daozai::locale::is_english(),
            );
        }
    }
}

impl Shell {
    fn read_battery(&mut self) {
        if !self.sys.2.ready(Duration::from_secs(5)) {
            return;
        }
        #[cfg(windows)]
        let (charge, plug) = {
            use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
            let mut power = SYSTEM_POWER_STATUS::default();
            if unsafe { GetSystemPowerStatus(&mut power) }.is_err() {
                (None, false)
            } else {
                self.app.energy_feedback(power.SystemStatusFlag == 1);
                (
                    (power.BatteryLifePercent != 255).then_some(power.BatteryLifePercent),
                    power.ACLineStatus == 1,
                )
            }
        };
        #[cfg(not(windows))]
        let (charge, plug) = (None, true);
        let (previous, old_plug, _) =
            std::mem::replace(&mut self.sys, (charge, plug, PollClock::now()));
        if !self.app.settings.show_battery {
            return;
        }
        if previous.is_some() && old_plug != plug && self.app.settings.system_hud {
            let detail = match charge {
                Some(v) => daozai::tr!("当前电量 {v}%", "Battery {v}%";),
                None => daozai::tr!("桌面电源状态已更新", "Power status changed").to_owned(),
            };
            self.app.alert(
                if plug {
                    "电源已连接"
                } else {
                    "已切换电池供电"
                },
                detail,
                5,
                false,
            );
        }
        if plug && charge==Some(100) && previous.is_some_and(|v|v<100) && self.app.settings.system_hud {
            self.app.alert("充电完成","100%",5,false);
        }
        if let (false, Some(old), Some(left)) = (plug, previous, charge) {
            if old > 20 && left <= 20 {
                self.app.alert(
                    "电量偏低",
                    daozai::tr!("剩余 {}% · 请连接电源", "{}% left · Connect to power";left),
                    5,
                    true,
                );
            }
        }
    }

    pub(crate) fn env(&mut self, ctx: &egui::Context) -> Env {
        self.read_battery();
        let mut frame = Env::default();
        self.clock.recycle(&mut frame);
        self.clock.now(&mut frame);
        frame.t = self.t0.elapsed().as_secs_f64();
        frame.battery = self.sys.0;
        frame.charging = self.sys.1;
        frame.bt_ready = self.devices.ready;
        frame.receivers_ready = self.devices.receivers_ready;
        frame.media = self
            .media
            .lock()
            .map(|current| current.clone())
            .unwrap_or_default();
        #[cfg(windows)]
        self.window_input(ctx, &mut frame);
        frame
    }

    #[cfg(windows)]
    fn window_input(&mut self, ctx: &egui::Context, frame: &mut Env) {
        use windows::Win32::{
            Foundation::POINT,
            UI::{
                Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON, VK_MENU},
                WindowsAndMessaging::{GetCursorPos, GetSystemMetrics, SM_SWAPBUTTON},
            },
        };
        let scale = ctx.pixels_per_point();
        let origin = self
            .native
            .as_ref()
            .and_then(|w| w.logical_origin(scale))
            .or_else(|| ctx.input(|i| i.viewport().outer_rect.map(|bounds| bounds.min)))
            .unwrap_or(egui::pos2(self.win_x, 0.));
        let point =
            |x: i32, y: i32| egui::pos2(x as f32 / scale - origin.x, y as f32 / scale - origin.y);
        let mut pixel = POINT::default();
        let desktop = unsafe { GetCursorPos(&mut pixel) }
            .ok()
            .map(|_| (pixel.x, pixel.y));
        let tracking = self.app.tracking_position_pointer();
        let through = self
            .native
            .as_ref()
            .is_some_and(|w| w.holding_through_strip());
        frame.desktop_cursor = desktop;
        frame.cursor = desktop
            .filter(|_| tracking || !through)
            .map(|(x, y)| point(x, y));
        frame.screen = self
            .placed_bounds
            .map(|b| egui::Rect::from_min_max(point(b.left, b.top), point(b.right, b.bottom)));
        frame.primary_down = tracking.then(|| unsafe {
            let key = if GetSystemMetrics(SM_SWAPBUTTON) == 0 {
                VK_LBUTTON
            } else {
                VK_RBUTTON
            };
            GetAsyncKeyState(i32::from(key.0)) < 0
        });
        // The floating window does not take keyboard focus from the foreground app.
        frame.resident_alt_down = (tracking || frame.cursor.is_some_and(|p| ctx.screen_rect().contains(p)))
            && unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) } < 0;
        frame.cancel_position_drag = tracking && unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) } < 0;
        frame.idle_seconds = Some(daozai::system::idle_seconds());
        frame.screen_locked = daozai::system::screen_locked();
        frame.fullscreen_hidden = self.hidden;
        if let Some(w)=self.native.as_ref(){
            self.app.sync_quick_access(w,frame);
            if frame.pass_input {ctx.request_repaint_after(std::time::Duration::from_millis(30));}
        }
        frame.browser_at_top = match self.native.as_mut() {
            Some(window) if self.app.settings.browser_minimal => {
                window.browser_at_top(&self.app.settings)
            }
            _ => None,
        };
        frame.network = Some(self.system_state.network);
        frame.volume = self.system_state.volume;
        frame.backdrop = self.backdrop.as_ref().and_then(|sampler| sampler.color());
        frame.glass_blur = self
            .native
            .as_ref()
            .is_some_and(|window| window.blur_active());
        frame.opaque_surface = self
            .native
            .as_ref()
            .is_some_and(|window| window.opaque_surface());
        #[cfg(feature = "sdk-material")]
        {
            frame.material_active =
                self.placed && !self.hidden && !frame.screen_locked && self.material.is_some();
            frame.material_appearance = self
                .material
                .as_ref()
                .map(|runtime| runtime.appearance())
                .unwrap_or_default();
        }
    }

    #[cfg(windows)]
    pub(crate) fn poll_system(&mut self) {
        let hud = self.app.settings.system_hud;
        let awake = hud && !daozai::system::screen_locked();
        let observe_language = awake && self.app.settings.input_language_hud;
        let actions = awake && self.app.settings.action_faces && self.app.settings.notifications
            && self.app.settings.pet && !self.hidden;
        daozai::input::Shortcuts::sync_feedback(&mut self.input_keys, observe_language, actions);
        for event in self.system_rx.try_iter() {
            let manual = event
                .input
                .zip(self.input_keys.as_ref())
                .is_some_and(|(reading, keys)| keys.allows(reading.context));
            if let Some(label) = self.input_state.observe(event.input, manual) {
                if let Some(keys) = self.input_keys.as_ref() {
                    keys.clear();
                }
                if observe_language {
                    self.app.alert("键盘输入语言", label, 5, false);
                }
            }
            let sample = event.system;
            if sample.audio_endpoint != self.system_state.audio_endpoint {
                self.volume_quiet = PollClock::now();
            }
            if hud && self.system_ready {
                for (title, message) in sample.changes(&self.system_state) {
                    if title != "系统音量" || self.volume_quiet.ready(Duration::from_millis(900))
                    {
                        self.app.alert(title, message, 5, false);
                    }
                }
            }
            self.app.fullscreen_feedback(event.fullscreen.is_some());
            self.game=event.game;
            self.fullscreen = event.fullscreen;
            self.system_state = sample;
            self.system_ready = true;
        }
        let display =
            daozai::display_layout::selected(&self.app.displays, &self.app.settings.display_id);
        self.hidden = !self.app.dragging_position()
            && daozai::display_layout::hide_for_fullscreen(
                self.app.settings.hide_fullscreen || (self.game && self.app.guard_games()),
                self.fullscreen,
                display.map(|d| d.bounds),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock_reuses_text_and_tracks_language_and_the_calendar_day() {
        let mut clock = Clock::default();
        let mut env = Env::default();
        let friday = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        clock.fill(&mut env, friday, (23, 59, 59), false);
        let storage = (env.clock.as_ptr(), env.today.as_ptr(), env.date.as_ptr());
        for _ in 0..100 {
            clock.fill(&mut env, friday, (23, 59, 59), false);
        }
        assert_eq!(
            (env.clock.as_ptr(), env.today.as_ptr(), env.date.as_ptr()),
            storage
        );
        assert_eq!(
            (&*env.clock, &*env.today, &*env.date),
            ("23:59:59", "2026-12-04", "12月4日 周五")
        );
        clock.fill(&mut env, friday, (23, 59, 59), true);
        assert_eq!(env.date, "Fri, Dec 4");
        clock.fill(&mut env, friday.succ_opt().unwrap(), (0, 0, 0), true);
        assert_eq!(
            (env.clock.as_str(), env.today.as_str(), env.date.as_str()),
            ("00:00:00", "2026-12-05", "Sat, Dec 5")
        );
    }
}
