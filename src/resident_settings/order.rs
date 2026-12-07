use super::*;
use crate::quota::{Provider, QuotaSource, SourceList};
use smallvec::SmallVec;

impl App {
    fn quota_resident_key(&self, source: QuotaSource) -> ResidentKey<'_> {
        match source {
            QuotaSource::Account(i) => ResidentKey::Account(&self.quota.config.accounts[i].id),
            QuotaSource::Jimeng => ResidentKey::Jimeng,
        }
    }

    pub(crate) fn visible_slot_key(
        &self,
        slot: usize,
        quotas: &[QuotaSource],
        devices: [Option<usize>; 2],
    ) -> Option<ResidentKey<'_>> {
        if matches!(slot, BLUETOOTH | SECOND_WIRELESS) {
            let i = devices[usize::from(slot == SECOND_WIRELESS)]?;
            return Some(ResidentKey::Wireless(&self.wireless_devices.get(i)?.id));
        }
        if let Some(i) = quota_position(slot) {
            return quotas.get(i).map(|&s| self.quota_resident_key(s));
        }
        matches!(
            slot,
            CLOCK
                | BATTERY
                | WEATHER
                | MUSIC
                | FOCUS
                | BELL
                | PET
                | PERFORMANCE
                | AGENT_TITLE
                | PAYROLL
        )
        .then_some(ResidentKey::Builtin(slot))
    }

    pub(crate) fn resident_item_for_slot(&self, slot: usize) -> Option<ResidentItem> {
        if !self.side() && self.resident.target.x.get(slot)?.is_none() {
            return None;
        }
        let key = self.visible_slot_key(slot, &self.quota_bar_sources(), self.wireless_slots())?;
        if self.side()
            && !self
                .side_items()
                .iter()
                .any(|row| self.side_resident_key(*row) == key)
        {
            return None;
        }
        Some(key.owned())
    }

    pub(crate) fn slot_for_resident_item(&self, key: ResidentKey<'_>) -> Option<usize> {
        match key {
            ResidentKey::Builtin(slot) => Some(slot),
            ResidentKey::Account(_) | ResidentKey::Jimeng => self
                .quota_bar_sources()
                .into_iter()
                .position(|source| self.quota_resident_key(source) == key)
                .map(quota_slot),
            ResidentKey::Wireless(id) => self
                .wireless_slots()
                .into_iter()
                .position(|idx| idx.is_some_and(|i| self.wireless_devices[i].id == id))
                .map(|pos| if pos == 0 { BLUETOOTH } else { SECOND_WIRELESS }),
            ResidentKey::Plugin(_) => None,
        }
    }

    pub(crate) fn order_resident_layout(&self, row: &mut Layout) {
        if self.settings.resident_order.is_empty() {
            return;
        }
        let sources = self.quota_bar_sources();
        let devices = self.wireless_slots();
        let mut slots: SmallVec<[(usize, usize, f32); 16]> = row
            .x
            .iter()
            .enumerate()
            .filter_map(|(slot, x)| {
                let center = (*x)?;
                let key = self.visible_slot_key(slot, &sources, devices)?;
                Some((slot, key.rank(&self.settings.resident_order), center))
            })
            .collect();
        // Old account groups share a rank. Keep their previous physical order within it.
        slots.sort_unstable_by(|a, b| a.1.cmp(&b.1).then_with(|| a.2.total_cmp(&b.2)));
        let positions: SmallVec<[usize; 16]> = slots.into_iter().map(|s| s.0).collect();
        row.place_individually(&positions);
    }

    /// Materialize inactive items only for editing. Layout on normal frames borrows IDs
    /// directly from their owners and never copies a user's resident configuration.
    pub(crate) fn editable_resident_order(&self) -> Vec<ResidentItem> {
        let mut quotas = self.quota.config.sources(SourceList::All, true);
        if self.quota.config.jimeng_position.is_none() {
            quotas.sort_by_key(|s| match *s {
                QuotaSource::Jimeng => 3,
                QuotaSource::Account(i) => match self.quota.config.accounts[i].provider {
                    Provider::WorkBuddy => 1,
                    Provider::DeepSeek => 2,
                    _ => 0,
                },
            });
        }
        let mut devices = Vec::new();
        let mut add = |id: &str| {
            if !id.is_empty() && !devices.iter().any(|item| item == id) {
                devices.push(id.to_owned());
            }
        };
        for i in self.wireless_slots().into_iter().flatten() {
            add(&self.wireless_devices[i].id);
        }
        for d in &self.wireless_devices {
            add(&d.id);
        }
        for id in &self.settings.bluetooth_pinned {
            add(id);
        }
        for key in &self.settings.resident_order {
            if let ResidentItem::Wireless(id) = key {
                add(id);
            }
        }
        let side = self.side();
        let battery = self.settings.show_battery && self.resident_power.0.is_some();
        let natural = if side {
            [
                PET,
                CLOCK,
                WEATHER,
                BLUETOOTH,
                BATTERY,
                PERFORMANCE,
                MUSIC,
                FOCUS,
                AGENT_TITLE,
                QUOTA,
                PAYROLL,
                BELL,
            ]
        } else if battery {
            [
                BATTERY,
                PET,
                CLOCK,
                WEATHER,
                QUOTA,
                MUSIC,
                FOCUS,
                BELL,
                PAYROLL,
                PERFORMANCE,
                BLUETOOTH,
                AGENT_TITLE,
            ]
        } else {
            [
                BATTERY,
                QUOTA,
                PET,
                CLOCK,
                WEATHER,
                MUSIC,
                FOCUS,
                BELL,
                PAYROLL,
                PERFORMANCE,
                BLUETOOTH,
                AGENT_TITLE,
            ]
        };
        let mut order = Vec::new();
        for slot in natural {
            match slot {
                QUOTA => order.extend(quotas.iter().map(|s| self.quota_resident_key(*s).owned())),
                BLUETOOTH if !devices.is_empty() => {
                    order.extend(devices.drain(..).map(ResidentItem::Wireless))
                }
                _ => order.push(ResidentItem::Builtin(slot)),
            }
        }
        for key in &self.settings.resident_order {
            if matches!(key, ResidentItem::Plugin(_)) && !order.contains(key) {
                order.push(key.clone());
            }
        }
        if !self.settings.resident_order.is_empty() {
            order.sort_by_key(|item| item.as_key().rank(&self.settings.resident_order));
        }
        order
    }

    pub(crate) fn move_visible_resident_slot(&mut self, from: usize, to: usize) -> bool {
        let Some((source, target)) = self
            .resident_item_for_slot(from)
            .zip(self.resident_item_for_slot(to))
        else {
            return false;
        };
        self.move_resident_item(&source, &target)
    }

    pub(super) fn move_resident_item(
        &mut self,
        source: &ResidentItem,
        target: &ResidentItem,
    ) -> bool {
        if source == target {
            return false;
        }
        let mut order = self.editable_resident_order();
        let Some((from, to)) = order
            .iter()
            .position(|v| v == source)
            .zip(order.iter().position(|v| v == target))
        else {
            return false;
        };
        let moved = order.remove(from);
        order.insert(to, moved);
        self.settings.resident_order = order;
        self.settings.save();
        true
    }
}
