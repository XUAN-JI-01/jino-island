use super::*;
use crate::app::Env;
use crate::extras::{Alert, AlertSource};
/// A disconnect only needs the last advertised name and icon. Battery payloads remain in the
/// display snapshot; caching them again here would duplicate all three AirPods part readings.
pub(crate) struct ConnectedDevice {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
}
impl ConnectedDevice {
    fn refers_to(&self, d: &Device) -> bool {
        self.id == d.id && self.name == d.name && self.kind == d.kind
    }
}
impl App {
    pub(crate) fn sync_wireless(&mut self, env: &Env) {
        let enabled = self.module_on(BLUETOOTH_PAGE);
        if !self.open || self.page != BLUETOOTH_PAGE {
            self.wireless_enter_at = None;
        }
        let receivers = if enabled {
            env.receivers.as_slice()
        } else {
            &[]
        };
        let devices = &env.bt;
        let changed = !self
            .wireless_devices
            .iter()
            .eq(devices.iter().chain(receivers));
        if changed {
            self.track_wireless_changes(devices);
            self.wireless_devices.clone_from(devices);
            self.wireless_devices.extend_from_slice(receivers);
            if self
                .wireless_focus
                .as_ref()
                .is_some_and(|id| !self.wireless_devices.iter().any(|d| &d.id == id))
            {
                self.wireless_focus = None;
            }
        }
        let battery_alerts = enabled && self.settings.bluetooth_battery_notifications;
        let links = self.settings.bluetooth_notifications;
        if !links || !battery_alerts {
            let keep = |a: &Alert| {
                a.source != AlertSource::Internal
                    || a.title != "蓝牙设备"
                    || if a.page == BLUETOOTH_PAGE {
                        battery_alerts
                    } else {
                        links
                    }
            };
            self.alerts.retain(&keep);
            self.notice.take_if(|a| !keep(a));
        }
        if !links {
            self.bt_shown.clear();
            self.bt_initialized = false;
            return;
        }
        if !env.bt_ready {
            return;
        }
        let paired = || devices.iter().filter(|d| d.connected);
        if self.bt_initialized
            && self.bt_shown.len() == paired().count()
            && self
                .bt_shown
                .iter()
                .zip(paired())
                .all(|(s, d)| s.refers_to(d))
        {
            return;
        }
        let mut previous = std::mem::take(&mut self.bt_shown);
        if self.bt_initialized {
            for d in paired().filter(|d| !previous.iter().any(|s| s.id == d.id)) {
                self.bluetooth_alert(d, true);
            }
            for s in previous.iter().filter(|s| !paired().any(|d| d.id == s.id)) {
                let name = self.settings.dabai.wireless_name(&s.id, &s.name).to_owned();
                self.bluetooth_disconnection(&name, s.kind);
            }
        }
        previous.clear();
        previous.extend(paired().map(|d| ConnectedDevice {
            id: d.id.clone(),
            name: d.name.clone(),
            kind: d.kind,
        }));
        self.bt_shown = previous;
        self.bt_initialized = true;
    }
}
