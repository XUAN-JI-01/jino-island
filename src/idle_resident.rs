//! A folded capsule is a view of the live resident list. It never changes its saved order.
use crate::app::App;
use crate::bar_layout::{self as bar, Layout, ResidentKey};
use eframe::egui;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub enabled: bool,
    pub delay: u32,
    pub keep: Vec<String>,
    pub rotate: bool,
    pub interval: u32,
}

#[cfg(test)]
mod idle_fold_cases {
    use super::*;

    #[test]
    fn empty_or_one_live_item_never_creates_a_blank_rotating_cell() {
        for turn in [0, 1, 1001] {
            let (empty, count) = folded_cells::<usize>([], |_| false, true, turn);
            assert!(empty.is_empty() && count == 0);
            let (one, count) = folded_cells([(bar::CLOCK, 44.)], |_| false, true, turn);
            assert_eq!(one.as_slice(), &[(bar::CLOCK, 44.)]);
            assert_eq!(count, 1);
            let (all_kept, count) = folded_cells([(bar::PET, 34.), (bar::CLOCK, 44.)], |_| true, true, turn);
            assert_eq!(all_kept.as_slice(), &[(bar::PET,34.), (bar::CLOCK,44.)]);
            assert_eq!(count, 0);
        }
    }

    #[test]
    fn connected_accounts_and_devices_with_the_same_name_are_independent() {
        let mut prefs = Preferences {keep:vec!["account:shared".into(), "jimeng".into()], ..Default::default()};
        assert!(prefs.keeps(ResidentKey::Account("shared")) && prefs.keeps(ResidentKey::Jimeng));
        assert!(!prefs.keeps(ResidentKey::Account("other")) && !prefs.keeps(ResidentKey::Wireless("shared")));
        prefs.keep.push("wireless:headphones".into());
        assert!(prefs.keeps(ResidentKey::Wireless("headphones")));
        prefs.keep.push(bar::BLUETOOTH.to_string());
        assert!(prefs.keeps(ResidentKey::Wireless("new device")));
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: false, delay: 20, keep: vec![bar::PET.to_string(), bar::CLOCK.to_string()],
            rotate: false, interval: 6,
        }
    }
}

impl Preferences {
    pub(crate) fn keeps(&self, key: ResidentKey<'_>) -> bool {
        if matches!(key, ResidentKey::Builtin(bar::PET)) {return true;}
        self.keep.iter().any(|saved| match key {
            ResidentKey::Builtin(slot) => saved.parse::<usize>() == Ok(slot),
            ResidentKey::Jimeng => saved == "jimeng",
            ResidentKey::Account(id) => saved.strip_prefix("account:") == Some(id),
            ResidentKey::Plugin(id) => saved.strip_prefix("plugin:") == Some(id),
            ResidentKey::Wireless(id) => saved.strip_prefix("wireless:") == Some(id)
                || saved.parse::<usize>() == Ok(bar::BLUETOOTH),
        })
    }
}

#[derive(Default)]
pub(crate) struct State {
    last_use: Option<f64>,
    pub(crate) began: Option<f64>,
}

impl State {
    /// Returns the next meaningful deadline, without polling for elapsed time.
    pub(crate) fn observe(&mut self, prefs: &Preferences, now: f64, busy: bool) -> Option<f64> {
        if !prefs.enabled {
            self.last_use = None;
            self.began = None;
            return None;
        }
        if busy || self.last_use.is_some_and(|last| now < last) {
            self.last_use = Some(now);
            self.began = None;
        }
        let deadline = *self.last_use.get_or_insert(now) + f64::from(prefs.delay.clamp(5, 300));
        self.began = (now >= deadline).then_some(deadline);
        (!busy && self.began.is_none()).then_some(deadline - now)
    }

    fn turn(&self, prefs: &Preferences, now: f64) -> (usize, f64) {
        let elapsed = (now - self.began.unwrap_or(now)).max(0.);
        let interval = f64::from(prefs.interval.clamp(3, 30));
        ((elapsed / interval) as usize, interval - elapsed % interval)
    }
}

type Cells<T> = SmallVec<[(T, f32); 16]>;

/// A rotating cell sits after the fixed items. Its extent belongs to the lane, not
/// the current occupant, so changing from an icon to a long lyric cannot move the frame.
fn folded_cells<T: Copy>(
    live: impl IntoIterator<Item = (T, f32)>, mut keep: impl FnMut(T) -> bool,
    rotate: bool, turn: usize,
) -> (Cells<T>, usize) {
    let mut fixed = Cells::new();
    let mut rest = Cells::new();
    for (item, size) in live {
        if keep(item) { fixed.push((item, size)); } else { rest.push((item, size)); }
    }
    if !rest.is_empty() {
        if rotate {
            let extent = rest.iter().map(|(_, size)| *size).fold(0., f32::max);
            fixed.push((rest[turn % rest.len()].0, extent));
        } else if fixed.is_empty() {
            fixed.push(rest[0]);
        }
    }
    (fixed, rest.len())
}

impl App {
    pub(crate) fn folding_residents(&self) -> bool {
        !self.active_only() && self.settings.dabai.idle_fold.enabled && self.dabai.idle_fold.began.is_some()
            && !self.open && !self.effective_minimal() && self.dabai.peek.is_none()
            && self.notice.is_none() && self.hud_notice.is_none()
    }

    pub(crate) fn fold_horizontal(&self, ctx: &egui::Context, row: &mut Layout) {
        if self.side() || !self.folding_residents() { return; }
        let prefs = &self.settings.dabai.idle_fold;
        let (turn, wait) = self.dabai.idle_fold.turn(prefs, self.t);
        let sources = self.quota_bar_sources();
        let devices = self.wireless_slots();
        let mut order: SmallVec<[(usize, f32); 16]> = row.x.iter().enumerate()
            .filter_map(|(slot, x)| x.map(|position| (slot, position))).collect();
        order.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
        let (cells, extras) = folded_cells(order.iter().map(|&(slot, _)| (slot, row.widths[slot])),
            |slot| self.visible_slot_key(slot, &sources, devices).is_some_and(|key| prefs.keeps(key)),
            prefs.rotate, turn);
        if prefs.rotate && extras > 1 { ctx.request_repaint_after(Duration::from_secs_f64(wait)); }
        if cells.len() == order.len() && extras <= 1 && !prefs.rotate { return; }
        let content = cells.iter().map(|(_, extent)| extent).sum::<f32>()
            + cells.len().saturating_sub(1) as f32 * bar::GROUP_GAP;
        row.width = (32. + content).max(96.);
        row.x.fill(None);
        let mut left = -content * 0.5;
        for (slot, extent) in cells {
            row.x[slot] = Some(left + extent * 0.5);
            left += extent + bar::GROUP_GAP;
        }
    }

    pub(crate) fn side_resident_rows(&self, ctx: Option<&egui::Context>) -> Cells<crate::side_dock::SideItem> {
        let items = self.side_items().into_iter().map(|item| (item, item.height(self.settings.clock_seconds)));
        if !self.folding_residents() { return items.collect(); }
        let prefs = &self.settings.dabai.idle_fold;
        let (turn, wait) = self.dabai.idle_fold.turn(prefs, self.t);
        let (cells, extras) = folded_cells(items, |item| prefs.keeps(self.side_resident_key(item)), prefs.rotate, turn);
        if prefs.rotate && extras > 1 {
            if let Some(ctx) = ctx { ctx.request_repaint_after(Duration::from_secs_f64(wait)); }
        }
        cells
    }
}
