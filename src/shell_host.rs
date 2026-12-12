mod commands;
mod frame_input;
#[cfg(windows)]
mod peripherals;
mod placement;
mod platform;
#[cfg(windows)]
mod presentation;
mod services;
pub(crate) use frame_input::{Clock, DeviceFeed};
#[cfg(all(windows, test))]
pub(crate) use platform::open_path_result;
pub(crate) use platform::{open_path, startup_route};
#[cfg(windows)]
pub(crate) use presentation::{measure_resources, LayerReadback, Pace};
pub(crate) use services::{demo, Accounts};
