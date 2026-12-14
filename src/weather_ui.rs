//! Weather views share a single set of vector symbols and temperature measurements.
use crate::app::{App, Cmd, Env, WEATHER_H, WEATHER_PAGE};
use crate::paint::{self, Card, H};
use crate::theme::{self, W};
use crate::weather::{self, Kind};
use eframe::egui::{self, Color32};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
mod card;
mod scenes;
pub(crate) mod hazards;
mod cities;
mod glyphs;
mod graphics;
#[cfg(test)]
mod interaction_tests;
mod menu;
mod settings;
pub(crate) use cities::{city_option, city_row};
mod forecast;
pub(crate) mod outlook;
mod resident;
mod runtime;
use forecast::paint_forecast;
use glyphs::{
    hero_colors, location_glyph, moon_at, sparkle, sun_at, tint, toned, MOON, NIGHT, RAIN, SUN,
    SUN_LIGHT, WARN,
};
pub(crate) use glyphs::{icon, icon_at, light_tone};
use graphics::*;
