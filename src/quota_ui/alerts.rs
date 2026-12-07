use eframe::egui::{self, Color32};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Unit { Points, Percent }

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Level { unit: Unit, below: u32, rgb: [u8; 3] }

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Rules {
    levels: Vec<Level>,
    jimeng: [u8; 3],
}

impl Default for Rules {
    fn default() -> Self {
        let red = [244, 72, 84];
        Self { levels: vec![
            Level { unit: Unit::Points, below: 100, rgb: red },
            Level { unit: Unit::Percent, below: 10, rgb: red },
        ], jimeng: { let c = crate::jimeng::BRAND; [c.r(), c.g(), c.b()] } }
    }
}

impl Rules {
    fn path() -> std::path::PathBuf { crate::model::config_dir().join("quota-alerts.json") }
    pub(super) fn load() -> Self {
        std::fs::read(Self::path()).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default()
    }
    fn active(&self, unit: Unit, value: f64) -> Option<&Level> {
        self.levels.iter().filter(|l| l.unit == unit && value < f64::from(l.below)).min_by_key(|l| l.below)
    }
    pub(super) fn color(&self, unit: Unit, value: f64, default: Color32) -> Color32 {
        self.active(unit, value).map_or(default, |level| Color32::from_rgb(level.rgb[0],level.rgb[1],level.rgb[2]))
    }
    pub(super) fn jimeng_color(&self) -> Color32 { Color32::from_rgb(self.jimeng[0],self.jimeng[1],self.jimeng[2]) }

    pub(super) fn observe(&self, active: &mut HashMap<String,u32>, id: &str, label: &str, unit: Unit, value: f64) -> Option<String> {
        let Some(level) = self.active(unit,value) else { active.remove(id); return None };
        let prior = active.insert(id.to_owned(),level.below);
        if prior.is_some_and(|old| old <= level.below) {return None;}
        let suffix = if unit == Unit::Percent {"%"} else {" 积分"};
        Some(format!("{label} 低于 {}{suffix}，当前 {}{suffix}",level.below,crate::jimeng::amount(value)))
    }

    pub(super) fn settings(&mut self, ui: &mut egui::Ui) -> std::io::Result<()> {
        let before = self.clone();
        let mut remove = None;
        ui.collapsing("额度提醒与颜色", |ui| {
            for (i,l) in self.levels.iter_mut().enumerate() {
                ui.push_id(i, |ui| ui.horizontal(|ui| {
                    ui.label(if l.unit == Unit::Points {"积分低于"} else {"百分比低于"});
                    let max = if l.unit == Unit::Percent {100} else {1_000_000};
                    ui.add(egui::DragValue::new(&mut l.below).range(1..=max));
                    ui.color_edit_button_srgb(&mut l.rgb);
                    if ui.small_button("移除").clicked() { remove=Some(i); }
                }));
            }
            if let Some(i)=remove { self.levels.remove(i); }
            ui.horizontal_wrapped(|ui| {
                for (unit,label,below) in [(Unit::Points,"添加积分提醒",200),(Unit::Percent,"添加百分比提醒",30)] {
                    if ui.button(label).clicked() { self.levels.push(Level {unit,below,rgb:[238,166,72]}); }
                }
            });
            ui.horizontal(|ui| {ui.label("即梦标识圈");ui.color_edit_button_srgb(&mut self.jimeng);});
        });
        if self != &before {
            let data=serde_json::to_vec(self)?;
            crate::model::atomic_write(&Self::path(), &data)?;
        }
        Ok(())
    }
}

pub(super) fn reading(s: &crate::quota::Snapshot) -> Option<(Unit,f64)> {
    if let Some(c)=&s.credits {return Some((Unit::Points,c.remaining));}
    let windows=s.rings();
    if let Some(v)=windows.iter().filter_map(|w|w.amount.as_ref().map(|a|a.remaining)).min_by(f64::total_cmp) {
        return Some((Unit::Points,v));
    }
    windows.iter().map(|w|f64::from(w.remaining)).min_by(f64::total_cmp).map(|v|(Unit::Percent,v))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thresholds_are_strict_and_rearm_after_recovery() {
        let mut rules=Rules::default();
        rules.levels.push(Level{unit:Unit::Percent,below:30,rgb:[243,168,74]});
        let mut active=HashMap::new();
        for (n,warn) in [(30.,false),(29.,true),(15.,false),(10.,false),(9.,true),(12.,false),(32.,false),(8.,true)] {
            assert_eq!(rules.observe(&mut active,"a","Codex",Unit::Percent,n).is_some(),warn);
        }
        assert!(rules.observe(&mut active,"b","WorkBuddy",Unit::Points,100.).is_none());
        assert!(rules.observe(&mut active,"b","WorkBuddy",Unit::Points,99.95).is_some());
        assert_eq!(rules.color(Unit::Points,0.,Color32::WHITE),Color32::from_rgb(244,72,84));
    }
}
