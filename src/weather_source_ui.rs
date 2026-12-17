//! A provider draft is independent of the data source already in use.
use crate::app::{App, WEATHER_PAGE};
use crate::extras::{settings_card, settings_hint, settings_label};
use crate::qweather::{self, Client, Config, Error, Location};
use crate::settings_theme::color;
use eframe::egui::{self, Color32, RichText};
pub(crate) use qweather::{normalize_host, Provider};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::Receiver,
    Arc,
};
mod cities;
mod connection;
mod editor;
mod guide;
mod widgets;
pub(crate) use widgets::{provider_option, updated_at};

#[derive(Default)]
pub(crate) struct State {
    pub selected: Provider,
    pub displayed: Provider,
    pub host: String,
    pub key: String,
    pub message: Option<(&'static str, bool)>,
    pub tutorial_open: bool,
    pub tutorial_zoom: f32,
    pub tutorial_page: usize,
    pub(crate) guide_jump: Option<usize>,
    guide_images: [Option<egui::TextureHandle>;10],
    pub hybrid: bool,
    pub(crate) air: crate::weather_ui::outlook::Air,
    pub(crate) forecast_detail:bool,
    usage_sample: Option<(std::time::Instant, Result<(u32,u32), Error>)>,
    pub config: Config,
    pub runtime: qweather::Runtime,
    pub client: Option<Client>,
    tested: Option<Client>,
    testing: Option<Receiver<Result<Client, Error>>>,
    test_error: Option<Error>,
    focus_city: bool,
    draft_gate: Option<Arc<AtomicBool>>,
    search: Option<Receiver<Result<qweather::Search, Error>>>,
    geo_credits: Vec<String>,
    pub query: String,
    pub province: String,
    results: Vec<Location>,
    city_choice: Option<Location>,
    search_input: (String, String),
    search_changed_at: f64,
    search_sent: bool,
    search_error: Option<Error>,
    highlighted: usize,
    pub picked: Option<Location>,
    pub config_open: bool,
}

#[cfg(test)]
include!("../tests/compat_v305/weather_source_form.rs");
