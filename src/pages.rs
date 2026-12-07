//! Built-in desktop card pages share local coordinates with the island's hit testing.

use crate::anim::{self, lerp, smoothstep, Spring};
use crate::app::{App, Cmd, Env, Phase};
use crate::mail;
#[cfg(all(windows, feature = "sdk-material"))]
use crate::material::ControlRole;
use crate::paint::{self, capsule, mix, Card, H};
use crate::smtc::Transport;
use crate::theme::{self, size, W};
use eframe::egui::{self, Color32, Pos2, Rect};
use std::f32::consts::TAU;

/// 剪贴板分栏一屏显示的条数。
pub(crate) const CLIP_ROWS: usize = 4;
const MUSIC_VOLUME_RECT: Rect = Rect::from_min_max(Pos2::new(345.0, 6.0), Pos2::new(389.0, 104.0));

fn mmss(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

mod focus;
mod health;
mod music;
mod tasks;
mod transfer;

mod inbox;
#[cfg(test)]
mod interaction_tests;
