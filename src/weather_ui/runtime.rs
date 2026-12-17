use super::*;
use crate::qweather::Provider;

impl App {
    pub(super) fn uses_qweather(&self) -> bool {
        self.weather_source.displayed == Provider::Qweather
    }
    pub(super) fn weather_is_stale(&self, report: &weather::Snapshot) -> bool {
        let (retry, interval) = match self.weather_source.forecast_provider() {
            Provider::OpenMeteo => (self.weather.failures >= 2, weather::INTERVAL),
            Provider::Qweather => (
                self.weather_source.runtime.current_refresh_failed(),
                crate::qweather::CURRENT_INTERVAL,
            ),
        };
        retry && chrono::Utc::now().timestamp().saturating_sub(report.at) > interval * 2
    }
    pub(crate) fn weather_can_refresh(&self) -> bool {
        if !self.module_on(WEATHER_PAGE) {
            return false;
        }
        match self.weather_source.forecast_provider() {
            Provider::OpenMeteo => self
                .weather
                .can_refresh(self.weather_source.forecast_city(&self.settings.weather_city), self.t),
            Provider::Qweather => {
                self.weather_source.client.is_some()
                    && self
                        .weather_source
                        .runtime
                        .can_refresh(chrono::Utc::now().timestamp())
            }
        }
    }
    pub(crate) fn weather_refresh(&mut self) {
        if !self.module_on(WEATHER_PAGE) {
            return;
        }
        match self.weather_source.forecast_provider() {
            Provider::OpenMeteo => {
                self.weather
                    .refresh_manual(self.weather_source.forecast_city(&self.settings.weather_city), self.t);
            }
            Provider::Qweather =>
            {
                #[cfg(not(test))]
                if let Some(client) = &self.weather_source.client {
                    self.weather_source.runtime.refresh(
                        client,
                        chrono::Utc::now().timestamp(),
                        true,
                    );
                }
            }
        }
    }
    pub(crate) fn weather_tick(&mut self) {
        if self.page != WEATHER_PAGE || !self.open || self.desk.view != crate::capsule_desk::View::Original {
            self.leave_forecast();
        }
        let enabled = self.module_on(WEATHER_PAGE);
        let source = &mut self.weather_source;
        source.poll(enabled);
        let now = chrono::Utc::now().timestamp();
        match source.forecast_provider() {
            Provider::OpenMeteo => {
                let city = source.forecast_city(&self.settings.weather_city);
                self.weather.poll(city, enabled);
                #[cfg(not(test))]
                if self
                    .weather
                    .should_refresh(city, self.t, now, enabled)
                {
                    self.weather.refresh(city, self.t);
                }
            }
            Provider::Qweather => {
                if source.runtime.poll(enabled, now) {
                    self.weather.snapshot = source.runtime.snapshot();
                }
                #[cfg(not(test))]
                if enabled {
                    if let Some(client) = &source.client {
                        source.runtime.refresh(client, now, false);
                    }
                }
                if let Some(report) = self.weather.snapshot.as_mut() {
                    if let Some(hours) = &report.sun_times {
                        report.day = (hours.sunrise..hours.sunset).contains(&now);
                    }
                }
                self.weather.loading = source.runtime.loading();
                let missing = if source.client.is_none() {
                    Some(crate::tr!(
                        "尚未配置和风凭据，请到天气设置填写并测试。",
                        "Enter and test your QWeather credentials in Weather settings."
                    ))
                } else if source.config.location.is_none() {
                    Some(crate::tr!(
                        "请先选择和风城市，和风暂不支持自动定位。",
                        "Choose a QWeather city manually. Auto-detect is unavailable."
                    ))
                } else {
                    None
                };
                let state = source.runtime.error.map(|e| e.text()).or(missing);
                if self.weather.error.as_deref() != state {
                    self.weather.error = state.map(str::to_owned);
                }
            }
        }
    }
    pub(crate) fn switch_weather_city(&mut self, position: Option<weather::Position>) {
        if !self.module_on(WEATHER_PAGE) {
            return;
        }
        self.leave_forecast();
        if self.uses_qweather() {
            let choice = position
                .as_ref()
                .and_then(|p| {
                    self.weather_source
                        .config
                        .saved
                        .iter()
                        .find(|l| &l.position == p)
                })
                .cloned();
            if let Some(place) = choice {
                self.qweather_select_location(place);
            }
            return;
        }
        let name = position.as_ref().map_or("", |p| p.label.as_str());
        if self.settings.weather_position.as_ref() == position.as_ref()
            && self.settings.weather_city == name
        {
            self.weather.picker_open = false;
            return;
        }
        name.clone_into(&mut self.settings.weather_city);
        self.settings.weather_position.clone_from(&position);
        self.settings.save();
        self.weather.switch(
            &self.settings.weather_city,
            position,
            chrono::Utc::now().timestamp(),
        );
    }
    pub(crate) fn add_weather_city(&mut self) -> bool {
        if !self.module_on(WEATHER_PAGE) || self.settings.weather_saved.len() >= weather::MAX_CITIES
        {
            return false;
        }
        let Some(candidate) = self.weather.picked_city() else {
            return false;
        };
        if self.settings.weather_saved.contains(candidate) {
            return false;
        }
        self.settings.weather_saved.push(candidate.clone());
        self.settings.save();
        self.weather.city_input.clear();
        self.weather.selected_city.take();
        true
    }
    pub(crate) fn remove_weather_city(&mut self, position: &weather::Position) {
        self.settings
            .weather_saved
            .retain(|other| other != position);
        self.weather.forget_city(position);
        if self.settings.weather_position.as_ref() == Some(position) {
            self.switch_weather_city(None);
        }
        self.settings.save();
    }
}
