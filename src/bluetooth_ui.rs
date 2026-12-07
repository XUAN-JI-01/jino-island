//! Wireless device readings shared by the card, settings window and both resident layouts.
use crate::{
    anim,
    app::{App, BLUETOOTH_PAGE},
    bt::{BatteryReading, BatterySource, Device, DeviceKind},
    paint::{self, Card, H},
    theme::{self, W},
};
use eframe::egui::{self, Color32};
use std::time::Instant;
mod meter;
mod pages;
mod resident;
mod settings;
mod snapshots;
pub(crate) use snapshots::ConnectedDevice;
mod state;
pub(crate) use state::{color, duration_text, level_color, WirelessFx};
