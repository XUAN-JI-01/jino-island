use super::*;
use std::sync::mpsc::TryRecvError;

/// Each receiver belongs to the draft that started it. Dropping that receiver
/// prevents a late result from a previous host or search from reaching the form.
fn completed<T>(slot: &mut Option<Receiver<Result<T, Error>>>) -> Option<Result<T, Error>> {
    let result = match slot.as_ref()?.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => Err(Error::Network),
    };
    slot.take();
    Some(result)
}

fn gate(open: bool) -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(open))
}

impl State {
    // City management and alerts always belong to the selected QWeather city.
    // Only the forecast switches source. Never use the unrelated automatic location.
    pub(crate) fn hybrid_location(&self) -> Option<&Location> {
        self.config.location.as_ref().filter(|p|
            self.displayed == Provider::Qweather && self.config.hybrid && p.position.valid())
    }
    pub(crate) fn forecast_provider(&self) -> Provider {
        if self.hybrid_location().is_some() {Provider::OpenMeteo} else {self.displayed}
    }
    pub(crate) fn forecast_city<'a>(&'a self, fallback: &'a str) -> &'a str {
        self.hybrid_location().map_or(fallback, |p| p.position.label.as_str())
    }
    pub(crate) fn load_weather(&self, city: &str, position: Option<&crate::weather::Position>) -> crate::weather::State {
        if let Some(loc) = self.hybrid_location() {
            return crate::weather::State::load(&loc.position.label, Some(&loc.position));
        }
        let mut state = crate::weather::State::load(city, position);
        if self.displayed == Provider::Qweather {state.snapshot = self.runtime.snapshot();}
        state
    }
    pub fn load() -> Self {
        let mut source = Self::default();
        if cfg!(test) {
            return source;
        }
        let config = Config::load();
        source.client = Client::load(
            &config.host,
            &config.credential,
            gate(config.provider == Provider::Qweather),
        );
        source.runtime.reset(&config.host, config.location.clone());
        source.selected = config.provider;
        source.displayed = config.provider;
        source.picked = config.location.clone();
        source.host.clone_from(&config.host);
        source.hybrid = config.hybrid;
        source.config = config;
        source
    }

    pub(super) fn invalidate(&mut self) {
        if let Some(previous) = self.draft_gate.take() {
            previous.store(false, Ordering::Release);
        }
        self.testing.take();
        self.tested.take();
        self.test_error.take();
        self.message.take();
        self.reset_search();
    }
    pub(crate) fn close(&mut self) {
        self.invalidate();
        self.key.clear();
        self.query.clear();
        self.tutorial_open = false;
        self.guide_images=Default::default();
        self.hybrid = self.config.hybrid;
    }
    fn candidate(&self) -> Result<Client, Error> {
        let host = normalize_host(&self.host).map_err(|_| Error::Invalid)?;
        match (self.key.is_empty(), host == self.config.host) {
            (false, _) => Client::new(&host, &self.key, gate(true)),
            (true, true) => {
                Client::load(&host, &self.config.credential, gate(true)).ok_or(Error::Invalid)
            }
            (true, false) => Err(Error::Invalid),
        }
    }
    pub(super) fn test_connection(&mut self) {
        self.invalidate();
        let client = match self.candidate() {
            Ok(client) => client,
            Err(error) => {
                self.connection_failed(error);
                return;
            }
        };
        self.host.clone_from(&client.host);
        self.draft_gate = Some(Arc::clone(&client.gate));
        #[cfg(not(test))]
        {
            let hybrid = self.hybrid;
            self.testing = Some(qweather::spawn(move || {
                if hybrid {client.test_hybrid()?;} else {client.test()?;}
                Ok(client)
            }));
        }
        #[cfg(test)]
        {
            self.message = Some(("测试使用模拟响应，不发送真实请求。", false));
        }
    }
    fn connection_failed(&mut self, error: Error) {
        self.test_error = Some(error);
        self.message = Some((error.text(), true));
    }
    pub fn poll(&mut self, enabled: bool) {
        if let Some(client) = self.client.as_mut() {
            let active = enabled && self.displayed == Provider::Qweather;
            let previous = client.gate.swap(active, Ordering::AcqRel);
            if previous && !active {
                client.gate = gate(false);
            }
        }
        if !enabled {
            self.invalidate();
            return;
        }
        if let Some(result) = completed(&mut self.testing) {
            match result {
                Err(error) => self.connection_failed(error),
                Ok(verified) => {
                    self.tested = Some(verified);
                    self.focus_city = true;
                    self.message = None;
                }
            }
        }
        if let Some(result) = completed(&mut self.search) {
            match result {
                Err(error) => self.search_error = Some(error),
                Ok(matches) => {
                    self.results = matches.locations;
                    self.geo_credits = matches.credits;
                    self.highlighted = 0;
                }
            }
        }
    }
    pub(super) fn configured(&self) -> bool {
        self.tested.is_some()
            || (self.displayed == Provider::Qweather
                && self.client.is_some()
                && self.host == self.config.host
                && self.key.is_empty()
                && self.test_error.is_none())
    }
    pub(super) fn reset_search(&mut self) {
        self.search.take();
        self.city_choice.take();
        self.search_error.take();
        self.results.clear();
        self.geo_credits.clear();
        self.highlighted = 0;
        self.search_sent = false;
    }
    pub(super) fn ready_term(&self) -> bool {
        let term = self.query.trim();
        !term.is_empty() && (!term.is_ascii() || term.len() >= 2)
    }
    pub(super) fn search_due(&mut self, now: f64) -> bool {
        let term = self.query.trim();
        let province = self.province.trim();
        if self.search_input.0 != term || self.search_input.1 != province {
            self.search_input.0.clear();
            self.search_input.0.push_str(term);
            self.search_input.1.clear();
            self.search_input.1.push_str(province);
            self.reset_search();
            self.search_changed_at = now;
        }
        self.configured()
            && self.ready_term()
            && !self.search_sent
            && self.search.is_none()
            && now >= self.search_changed_at + 0.45
    }
    pub(super) fn search(&mut self) {
        if !self.configured() || !self.ready_term() || self.search.is_some()
            || (self.search_sent && self.search_error.is_none()) {
            return;
        }
        let Some(client) = self.tested.as_ref().or(self.client.as_ref()) else {
            return;
        };
        self.search_sent = true;
        self.search_error = None;
        self.results.clear();
        self.geo_credits.clear();
        #[cfg(not(test))]
        {
            let client = client.clone();
            let term = self.query.trim().to_owned();
            let province = self.province.trim().to_owned();
            self.search = Some(qweather::spawn(move || client.search(&term, &province)));
        }
        #[cfg(test)]
        let _ = client;
    }
    pub(super) fn choose_city(&mut self, location: Location) {
        self.highlighted = self
            .results
            .iter()
            .position(|x| x == &location)
            .unwrap_or_default();
        self.query.clone_from(&location.position.label);
        self.search_input = (self.query.clone(), self.province.trim().to_owned());
        self.city_choice = Some(location);
        self.search_sent = true;
    }
    pub(super) fn remember_city(&mut self, location: Location) -> Result<bool, &'static str> {
        if self.config.saved.contains(&location) {
            return Ok(false);
        }
        if self.config.saved.len() >= crate::weather::MAX_CITIES {
            return Err(crate::tr!(
                "已保存 5 个城市，请先移除一个再添加。",
                "Five cities saved. Remove one before adding another."
            ));
        }
        let mut next = self.config.clone();
        next.saved.push(location);
        self.commit(next).map(|()| true).map_err(Error::text)
    }
    fn commit(&mut self, config: Config) -> Result<(), Error> {
        config.save()?;
        self.config = config;
        Ok(())
    }
    pub(super) fn set_provider_draft(&mut self, provider: Provider) {
        if self.selected == provider {
            return;
        }
        self.selected = provider;
        self.message = None;
        self.query.clear();
        self.reset_search();
        self.picked = (provider == Provider::Qweather)
            .then(|| self.config.location.clone())
            .flatten();
        if provider == Provider::Qweather && self.client.is_none() {
            self.config_open = true;
        }
    }
    pub(super) fn remove_key(&mut self) -> Result<(), Error> {
        if !self.config.credential.is_empty() {
            Client::delete(&self.config.credential)?;
        }
        if let Some(client) = self.client.take() {
            client.gate.store(false, Ordering::Release);
        }
        self.key.clear();
        self.invalidate();
        Ok(())
    }
    fn apply_qweather(&mut self, mut next: Config) -> Result<bool, Error> {
        let Some(mut client) = self.tested.clone() else {
            return Ok(false);
        };
        let Some(location) = self.city_choice.as_ref().or(self.picked.as_ref()).cloned() else {
            return Ok(false);
        };
        if !next.saved.contains(&location) {
            if next.saved.len() >= crate::weather::MAX_CITIES {
                self.message = Some((
                    crate::tr!(
                        "已保存五个和风城市，请先删除一个。",
                        "Five QWeather cities saved. Remove one first."
                    ),
                    true,
                ));
                return Ok(false);
            }
            next.saved.push(location.clone());
        }
        next.location = Some(location);
        next.hybrid = self.hybrid;
        next.host.clone_from(&client.host);
        let previous_slot = std::mem::replace(
            &mut next.credential,
            format!(
                "{}-{}",
                client.host,
                chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
            ),
        );
        client.store(&next.credential)?;
        let staged_slot = next.credential.clone();
        if let Err(error) = self.commit(next) {
            let _ = Client::delete(&staged_slot);
            return Err(error);
        }
        if !previous_slot.is_empty() {
            let _ = Client::delete(&previous_slot);
        }
        client.gate = gate(true);
        if let Some(old) = self.client.replace(client) {
            old.gate.store(false, Ordering::Release);
        }
        self.runtime
            .reset(&self.config.host, self.config.location.clone());
        Ok(true)
    }
}
impl App {
    pub(super) fn change_forecast_mode(&mut self, hybrid: bool) {
        let s = &mut self.weather_source;
        let active = s.displayed == Provider::Qweather && s.client.is_some()
            && s.key.is_empty() && s.host == s.config.host;
        if active {
            let mut next = s.config.clone();
            next.hybrid = hybrid;
            if let Err(e) = s.commit(next) {
                s.message = Some((e.text(), true));
                return;
            }
        }
        s.invalidate();
        s.hybrid = hybrid;
        if active {self.qweather_sync_location();}
    }
    pub(super) fn apply_weather_source(&mut self) {
        if !self.module_on(WEATHER_PAGE) {
            return;
        }
        let draft = &mut self.weather_source;
        let mut next = draft.config.clone();
        next.provider = draft.selected;
        let saved = match draft.selected {
            Provider::Qweather => draft.apply_qweather(next),
            Provider::OpenMeteo => draft.commit(next).map(|()| true),
        };
        match saved {
            Ok(false) => return,
            Err(error) => {
                draft.message = Some((error.text(), true));
                return;
            }
            Ok(true) => {}
        }
        if draft.selected == Provider::OpenMeteo {
            if let Some(client) = &draft.client {
                client.gate.store(false, Ordering::Release);
            }
        }
        draft.forecast_detail = false;
        draft.displayed = draft.selected;
        self.weather = draft.load_weather(&self.settings.weather_city, self.settings.weather_position.as_ref());
        draft.key.clear();
        draft.invalidate();
        draft.config_open = false;
        draft.message = Some((
            crate::tr!(
                "已应用，天气与城市列表已切换到所选来源。",
                "Weather and cities now use the selected source."
            ),
            false,
        ));
    }
    pub(crate) fn qweather_select_location(&mut self, location: Location) {
        if !self.module_on(WEATHER_PAGE) {
            return;
        }
        let source = &mut self.weather_source;
        let mut next = source.config.clone();
        next.location = Some(location);
        match source.commit(next) {
            Ok(()) => self.qweather_sync_location(),
            Err(error) => source.message = Some((error.text(), true)),
        }
    }
    fn qweather_sync_location(&mut self) {
        let source = &mut self.weather_source;
        source.picked.clone_from(&source.config.location);
        if let Some(client) = source.client.as_mut() {
            client.gate.store(false, Ordering::Release);
            client.gate = gate(true);
        }
        source
            .runtime
            .reset(&source.config.host, source.picked.clone());
        if let Some(loc) = source.hybrid_location() {
            self.weather.switch(&loc.position.label, Some(loc.position.clone()), chrono::Utc::now().timestamp());
        } else {
            self.weather.switch("", None, chrono::Utc::now().timestamp());
            self.weather.snapshot = source.runtime.snapshot();
        }
        self.weather.loading = false;
        self.weather.error = None;
    }
    pub(crate) fn qweather_add_city(&mut self) {
        if !self.module_on(WEATHER_PAGE) {
            return;
        }
        let source = &mut self.weather_source;
        if !source.configured() {
            return;
        }
        let Some(location) = source.city_choice.clone() else {
            return;
        };
        match source.remember_city(location.clone()) {
            Err(message) => source.message = Some((message, true)),
            Ok(_) => {
                source.message = None;
                if source.displayed != Provider::Qweather {
                    source.picked.get_or_insert(location);
                }
                source.query.clear();
                source.reset_search();
            }
        }
    }
    pub(crate) fn qweather_remove_city(&mut self, location: &Location) {
        if !self.module_on(WEATHER_PAGE) {
            return;
        }
        let source = &mut self.weather_source;
        let mut next = source.config.clone();
        let was_active = next.location.as_ref() == Some(location);
        next.saved.retain(|saved| saved != location);
        if was_active {
            next.location = next.saved.first().cloned();
        }
        if let Err(error) = source.commit(next) {
            source.message = Some((error.text(), true));
            return;
        }
        if source.picked.as_ref() == Some(location) {
            source.picked = source
                .config
                .location
                .as_ref()
                .or(source.config.saved.first())
                .cloned();
        }
        source.query.clear();
        source.reset_search();
        source.message = None;
        if was_active && source.displayed == Provider::Qweather {
            self.qweather_sync_location()
        }
    }
}
