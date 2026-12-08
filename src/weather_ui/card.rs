use super::*;
use egui::{CursorIcon, Id};

impl App {
    fn forecast_refresh_control(&mut self, c: &Card) {
        let ready = self.weather_can_refresh();
        let text = if self.weather.loading {
            crate::tr!("更新中", "Updating")
        } else if ready {
            crate::tr!("刷新", "Refresh")
        } else {
            crate::tr!("稍后刷新", "Try later")
        };
        c.text(
            326.,
            23.,
            text,
            10.5,
            W::Regular,
            if ready { theme::GRAY } else { theme::DIM },
            H::Center,
        );
        let click=c.hit(304.,8.,44.,21.,"weather-refresh")
            .on_hover_text(crate::tr!("重新获取天气；自动模式会重新定位。请求间隔至少 30 秒，失败后至少 2 分钟","Refresh weather and recheck your location in Auto mode. Wait 30 seconds between requests, or two minutes after an error."));
        if click.clicked() && ready {
            self.weather_refresh();
        }
    }
    fn forecast_credit(&self, c: &Card, cmds: &mut Vec<Cmd>) {
        let footer = WEATHER_H - 7.;
        let source = self.weather_source.displayed;
        let name = if self.uses_qweather() {
            "QWeather"
        } else {
            source.name()
        };
        let width = c.text(404., footer, name, 8.5, W::Regular, theme::GRAY, H::Right);
        let link=c.hit(404.-width,footer-11.,width,15.,"weather-source").on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(crate::tr!("天气数据来自{}，点击打开官网","Weather data by {}. Click to open the website.";name));
        if link.clicked() {
            cmds.push(Cmd::OpenUrl(source.url().into()));
        }
        let snapshot = self.weather.snapshot.as_ref();
        let now = chrono::Utc::now().timestamp();
        if self.uses_qweather() {
            let at = self.weather_source.runtime.stamps().1;
            let label = if at == 0 {
                crate::tr!("预报未取得", "Forecast unavailable").into()
            } else {
                crate::tr!("预报 {}","Forecast {}";weather::clock(at))
            };
            let ink = if at == 0 || now.saturating_sub(at) > crate::qweather::DAILY_INTERVAL {
                WARN
            } else {
                theme::DIM
            };
            c.text(120., footer, &label, 8.5, W::Regular, ink, H::Left);
            c.hit(116.,footer-11.,100.,15.,"qweather-forecast-stamp").on_hover_text(crate::tr!("预报上次获取：{}","Last forecast update: {}";crate::weather_source_ui::updated_at(at)));
            c.text(
                24.,
                footer,
                crate::tr!("数据归因 ⓘ", "Credits ⓘ"),
                9.5,
                W::Regular,
                theme::GRAY,
                H::Left,
            );
            let notes = snapshot.map_or(&[][..], |s| s.attributions.as_slice());
            let credits = c
                .hit(20., footer - 12., 86., 16., "qweather-attributions")
                .on_hover_cursor(CursorIcon::PointingHand);
            if credits.hovered() {
                let sources = notes.join("\n");
                credits.clone().on_hover_text(crate::tr!("天气服务由和风天气驱动\n{sources}\n降水概率：日夜较高值","Weather powered by QWeather\n{sources}\nChance of precipitation: higher of day and night";));
            }
            if credits.clicked() {
                let site = notes
                    .iter()
                    .map(String::as_str)
                    .find(|v| url::Url::parse(v).is_ok_and(|u| u.scheme() == "https"))
                    .unwrap_or("https://dev.qweather.com/docs/terms/attribution/");
                cmds.push(Cmd::OpenUrl(site.to_owned()));
            }
        }
        if let Some(report) = snapshot {
            let at = weather::clock(report.at);
            let label = if self.uses_qweather() {
                crate::tr!("实况 {at}","Current {at}";)
            } else {
                at.clone()
            };
            let cached = self.weather.error.is_some();
            let ink = if cached || now.saturating_sub(report.at) > 3600 {
                WARN
            } else {
                theme::DIM
            };
            let right = 394. - width;
            c.text(right, footer, &label, 8.5, W::Regular, ink, H::Right);
            let button = c.hit(right - 32., footer - 9., 32., 13., "weather-stamp");
            if button.hovered() {
                let stamp = if self.uses_qweather() {
                    crate::weather_source_ui::updated_at(report.at)
                } else {
                    at
                };
                let suffix = if cached {
                    crate::tr!("，当前显示的是缓存", " · showing cached data")
                } else {
                    ""
                };
                button.on_hover_text(crate::tr!("上次更新 {}{}","Last updated {}{}";stamp,suffix));
            }
        }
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
        c.text(
            209.5,
            104.,
            title,
            13.,
            W::Semibold,
            theme::WHITE,
            H::Center,
        );
        c.text(
            209.5,
            124.,
            &c.fit(body, 10.5, W::Regular, 320.),
            10.5,
            W::Regular,
            theme::GRAY,
            H::Center,
        );
    }
    fn solar_button(&mut self, c: &Card, now: f64) -> egui::Response {
        let (x, y, w, h, id) = if self.weather.solar_open {
            (79., 26., 59., 18., "weather-back")
        } else {
            (283., 79., 101., 24., "weather-sun-tile")
        };
        let button = c
            .hit(x, y, w, h, id)
            .on_hover_cursor(CursorIcon::PointingHand);
        if button.clicked() {
            self.weather.solar_open = !self.weather.solar_open;
            self.weather.solar_at = now;
            let at = button
                .interact_pointer_pos()
                .map(|p| c.to_local(p))
                .unwrap_or(egui::pos2(x + w * 0.5, y + h * 0.5));
            self.weather.tap = Some((at.x, at.y, now));
        }
        button
    }
    fn forecast_layers(&mut self, c: &Card, env: &Env) {
        let interaction = self.solar_button(c, env.t);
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
        let ticking = c.live && (within || env.t - seen < AMBIENT_SECS);
        let time = ambient_clock(ctx, Id::new(("weather-ambient", c.live)), ticking, env.t);
        let in_solar = self.weather.solar_open;
        let over = interaction.hovered() && !in_solar;
        let animate = |key: &str, on: bool, duration: f32| {
            ctx.animate_bool_with_time(Id::new((key, c.live)), on, duration)
        };
        let hover = animate("weather-entry-lift", over, 0.25);
        let press = animate(
            "weather-entry-press",
            over && interaction.is_pointer_button_down_on(),
            0.08,
        );
        let mix = animate("weather-view-blend", in_solar, 0.24);
        let slide = if in_solar {
            ((env.t - self.weather.solar_at) as f32 / SUN_SLIDE).clamp(0., 1.)
        } else {
            1.
        };
        let now = chrono::Utc::now().timestamp();
        let has_hours = self.weather.snapshot.as_ref().is_some_and(|r| r.hours.iter().any(|h|h.at>now));
        if has_hours && !in_solar && !self.weather.picker_open {
            let toggle=c.hit(300.,103.,84.,14.,"weather-forecast-period").on_hover_cursor(CursorIcon::PointingHand);
            if toggle.clicked() {self.weather.show_week=!self.weather.show_week;}
        }
        if let Some(report) = self.weather.snapshot.as_ref() {
            if mix < 1. {
                let panel = c
                    .ghost()
                    .scaled(209.5, 128., 1. - 0.04 * mix)
                    .faded((1. - mix).powi(2));
                paint_forecast(&panel, report, time, hover, press, now, has_hours, self.weather.show_week);
            }
            if mix > 0. {
                let panel = c
                    .ghost()
                    .scaled(209.5, 128., 0.96 + 0.04 * mix)
                    .faded(mix * mix);
                paint_sun_times(&panel.scaled(209.5,0.,0.74), report, weather_now(env), time, slide);
            }
        }
        if let Some((x, y, since)) = self.weather.tap {
            let progress = (env.t - since) as f32 / TAP_FX;
            if progress >= 1. {
                self.weather.tap = None;
            } else {
                paint_tap(
                    c,
                    x,
                    y,
                    progress.clamp(0., 1.),
                    if in_solar { SUN } else { theme::CYAN },
                );
            }
        }
        let animating = [mix, hover, press].into_iter().any(|v| v > 0. && v < 1.);
        if c.live && (animating || slide < 1. || self.weather.tap.is_some()) {
            ctx.request_repaint();
        }
    }
    pub(crate) fn page_weather(&mut self, c: &Card, header: &Card, env: &Env, cmds: &mut Vec<Cmd>) {
        self.forecast_refresh_control(header);
        if self.weather.snapshot.is_some() {
            self.forecast_layers(c, env);
        } else {
            c.section([30.,34.,359.,119.],theme::CYAN,true);
            self.weather_empty(c);
        }
        self.forecast_credit(c, cmds);
        self.place_menu(c);
    }
}
