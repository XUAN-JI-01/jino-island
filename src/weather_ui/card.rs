use super::*;
use egui::{CursorIcon, Id};

impl App {
    pub(crate) fn leave_forecast(&mut self) {
        self.weather.picker_open = false;
        self.weather_source.forecast_detail = false;
        self.weather.show_week = false;
    }

    fn forecast_refresh_control(&mut self, c: &Card) {
        let ready = self.weather_can_refresh();
        let text = if self.weather.loading {
            crate::tr!("更新中", "Updating")
        } else if ready {
            crate::tr!("刷新", "Refresh")
        } else {
            crate::tr!("稍后刷新", "Try later")
        };
        let click=c.card_action_response(crate::paint::island_frame::AUX-23.,46.,"weather-refresh",text,ready,false)
            .on_hover_text(crate::tr!("重新获取天气；自动模式会重新定位。请求间隔至少 30 秒，失败后至少 2 分钟","Refresh weather and recheck your location in Auto mode. Wait 30 seconds between requests, or two minutes after an error."));
        if click.clicked() && ready {
            self.weather_refresh();
        }
    }
    fn forecast_credit(&self, header:&Card, cmds:&mut Vec<Cmd>){
        use crate::paint::island_frame::{AXIS,MID};
        let source=self.weather_source.forecast_provider();
        let x=MID-60.;
        let link=header.hit(x-10.,AXIS-10.,20.,20.,"weather-source")
            .on_hover_cursor(CursorIcon::PointingHand);
        let ink=if link.hovered(){theme::WHITE}else{theme::GRAY};
        header.ring(x,AXIS,6.,1.,ink);
        header.circle(x,AXIS-2.6,0.8,ink);
        header.fill(x-0.6,AXIS-0.7,1.2,4.,0.6,ink);
        if link.hovered() {
            let mut notes=vec![source.name().to_owned()];
            if let Some(report)=self.weather.snapshot.as_ref(){
                let at=crate::weather_source_ui::updated_at(report.at);
                notes.push(crate::tr!("上次更新 {at}","Last updated {at}";));
                if self.weather.error.is_some(){notes.push(crate::tr!("正在显示缓存","Showing cached data").into());}
                if source==crate::qweather::Provider::Qweather{
                    let stamp=self.weather_source.runtime.stamps().1;
                    if stamp>0 {notes.push(crate::tr!("预报更新 {}","Forecast updated {}";crate::weather_source_ui::updated_at(stamp)));}
                    notes.extend(report.attributions.iter().cloned());
                }else{notes.push("CAMS · Open-Meteo".into());}
            }
            link.clone().on_hover_text(notes.join("\n"));
        }
        if link.clicked(){cmds.push(Cmd::OpenUrl(source.url().into()));}
    }
    fn weather_empty(&self, c: &Card) {
        let (title, body) = if self.weather.loading {
            (
                crate::tr!("正在获取当地天气…", "Fetching local weather…"),
                crate::tr!(
                    "首次定位需要几秒钟",
                    "Finding your location may take a few seconds"
                ),
            )
        } else if let Some(reason) = self.weather.error.as_deref() {
            (
                crate::tr!("天气暂时取不到", "Weather is currently unavailable"),
                reason,
            )
        } else {
            (
                crate::tr!("还没有天气数据", "No weather data yet"),
                crate::tr!("点右上「刷新」重试", "Click Refresh to try again"),
            )
        };
        c.empty_state(96.,"cloud-sun",theme::CYAN,title,body);
    }
    fn forecast_layers(&mut self, c: &Card, env: &Env) {
        let ctx = c.ui.ctx();
        let seen = ctx.data_mut(|d| {
            let entry = d
                .get_temp_mut_or_insert_with(Id::new(("weather-page-seen", c.live)), || {
                    (env.t, env.t)
                });
            if env.t - entry.1 > 0.5 {
                entry.0 = env.t;
            }
            entry.1 = env.t;
            entry.0
        });
        let within = ctx
            .pointer_hover_pos()
            .is_some_and(|point| c.rect(36., 34., 347., WEATHER_H - 48.).contains(point));
        let ticking = self.weather_motion(c,env) && (within || env.t - seen < AMBIENT_SECS);
        let time = ambient_clock(ctx, Id::new(("weather-ambient", c.live)), ticking, env.t);
        let now = chrono::Utc::now().timestamp();
        let has_hours = self.weather.snapshot.as_ref().is_some_and(|r| r.hours.iter().any(|h|h.at>now));
        let five=self.weather.snapshot.as_ref().is_some_and(|s|s.days.len()>1);
        if five {
            let air = self.weather_air(c, env);
            if !self.weather_source.forecast_detail {
                if let Some(report) = self.weather.snapshot.as_ref() {
                    let panel = c.shifted(48., 32.).scaled(0., 0., 1.21);
                    super::outlook::outlook(&panel, report, air, time, false);
                }
                if !self.weather.picker_open {
                    if let Some(n) = air {
                        c.content_hit(207., 62., 159., 21., "air-source")
                            .on_hover_text(format!("US AQI {n} · CAMS / Open-Meteo"));
                    }
                    let days = c.content_hit(50., 102., 317., 63., "weather-details")
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(crate::tr!("查看逐小时与七日预报", "Hourly and seven-day forecast"));
                    if days.clicked() {
                        self.weather_source.forecast_detail = true;
                    }
                }
                return;
            }
        }
        if has_hours && !self.weather.picker_open {
            let toggle=c.content_hit(300.,103.,84.,14.,"weather-forecast-period").on_hover_cursor(CursorIcon::PointingHand);
            if toggle.clicked() {self.weather.show_week=!self.weather.show_week;}
        }
        if let Some(report) = self.weather.snapshot.as_ref() {
            paint_forecast(c,report,time,now,has_hours,self.weather.show_week);
        }
    }
    pub(crate) fn page_weather(&mut self, c: &Card, header: &Card, env: &Env, cmds: &mut Vec<Cmd>) {
        self.weather_scene(c,env);
        self.forecast_refresh_control(header);
        // Keep navigation independent of fetched days, provider credits and refresh state.
        if self.weather_source.forecast_detail && header.card_action(
            crate::paint::island_frame::END - 116., 64., "weather-back",
            crate::tr!("返回概览", "Overview"), !self.weather.picker_open, false,
        ) {
            self.leave_forecast();
        }
        let overview = !self.weather_source.forecast_detail
            && self.weather.snapshot.as_ref().is_some_and(|s| s.days.len() > 1);
        if self.weather.snapshot.is_some() {
            self.forecast_layers(c, env);
        } else {
            self.weather_empty(c);
        }
        if !overview {
            self.forecast_credit(header, cmds);
        }
        self.place_menu(c);
    }
}
