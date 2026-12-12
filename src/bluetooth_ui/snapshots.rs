use super::*;
use crate::app::Env;
use crate::extras::{Alert, AlertSource};
/// Keep the last reported percentage for the disconnect ring without cloning battery histories.
pub(crate) struct ConnectedDevice {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    battery: Option<u8>,
    receiver: bool,
}
impl ConnectedDevice {
    fn refers_to(&self, d: &Device) -> bool {
        self.id == d.id && self.name == d.name && self.kind == d.kind
    }
}
/// Keep physical USB links intact for hotplug, but don't count an idle
/// transceiver as a second mouse. Never collapse two live peers, two ports
/// of the same type, or a pair identified only by a product/display name.
fn cable_for<'a>(radio: &Device, devices: &'a [Device]) -> Option<&'a Device> {
    let model = radio.usb_model?;
    if radio.kind != DeviceKind::Receiver24G || radio.icon_kind() != DeviceKind::Mouse
        || radio.peer_online == Some(true) || radio.id.contains('#') {
        return None;
    }
    let mut cable = None;
    for d in devices.iter().filter(|d| d.connected && d.usb_model == Some(model) && d.id != radio.id) {
        if d.kind != DeviceKind::Mouse || cable.is_some() { return None; }
        cable = Some(d);
    }
    cable
}

impl App {
    fn sync_receiver_links(&mut self, devices: &[Device]) {
        use crate::extras::WirelessEvent::{Connected, Disconnected, ReceiverInserted, ReceiverRemoved};
        let usb_link=|d:&Device|d.kind==DeviceKind::Receiver24G || (d.id.starts_with("usb:") && matches!(d.kind,DeviceKind::Keyboard|DeviceKind::Mouse));
        let parent = |d: &Device| d.id.split('#').next().unwrap_or("").to_owned();
        let same = |id: &str, d: &Device| {
            usb_link(d) && d.id.split('#').next() == Some(id)
        };
        let initial = self.receiver_links.is_none();
        let mut previous = self.receiver_links.take().unwrap_or_default();
        previous.retain(|p| {
            if devices.iter().any(|d| same(&p.id, d)) {
                return true;
            }
            let name = self.settings.dabai.wireless_name(&p.id, &p.name);
            let event=if p.receiver {ReceiverRemoved}else{Disconnected};
            self.bluetooth_link_notice(
                p.kind,
                event,
                format!("{name} · {}", event.status()),
                p.battery,Some(&p.id),
            );
            false
        });
        for d in devices.iter().filter(|d| usb_link(d)) {
            let member = d.id.contains('#');
            if let Some(p) = previous.iter_mut().find(|p| same(&p.id, d)) {
                if !member && p.name != d.name {
                    p.name.clone_from(&d.name);
                    p.kind = d.icon_kind();
                }
                p.battery = if member || d.stale_at(std::time::Instant::now()) {
                    None
                } else {
                    d.battery
                };
                continue;
            }
            let id = parent(d);
            let kind = if member {
                DeviceKind::Receiver24G
            } else {
                d.icon_kind()
            };
            let name = if member {
                "2.4G 无线接收器"
            } else {
                &d.name
            };
            let battery = if member || d.stale_at(std::time::Instant::now()) {
                None
            } else {
                d.battery
            };
            let receiver=d.kind==DeviceKind::Receiver24G;
            if !initial {
                let alias = self.settings.dabai.wireless_name(&id, name);
                let event=if receiver {ReceiverInserted}else{Connected};
                self.bluetooth_link_notice(
                    kind,
                    event,
                    format!("{alias} · {}", event.status()),
                    battery,Some(&id),
                );
            }
            previous.push(ConnectedDevice {
                id,
                name: name.into(),
                receiver,
                kind,
                battery,
            });
        }
        self.radio_peers.retain(|id,_| devices.iter().any(|d| &d.id==id));
        for d in devices {
            let Some(online)=d.peer_online else{continue;};
            if let Some(previous)=self.radio_peers.get_mut(&d.id) {
                if *previous==online {continue;}
                *previous=online;
                // Switching to a cable is not a wireless power-off.
                if !online && cable_for(d, devices).is_some() { continue; }
                let event=if online {Connected}else{Disconnected};
                let system=d.name.trim_end_matches("接收器").trim_end();
                let label=self.settings.dabai.wireless_name(&d.id,system);
                self.bluetooth_link_notice(d.icon_kind(),event,format!("{label} · {}",event.status()),d.battery,Some(&d.id));
            }else{self.radio_peers.insert(d.id.clone(),online);}
        }
        self.receiver_links = Some(previous);
    }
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
        let visible = receivers.iter().filter(|d| cable_for(d, receivers).is_none());
        let changed = !self.wireless_devices.iter().eq(devices.iter().chain(visible.clone()));
        if changed {
            self.wireless_devices.clone_from(devices);
            self.wireless_devices.extend(visible.cloned());
            let all = std::mem::take(&mut self.wireless_devices);
            self.track_wireless_changes(&all);
            self.wireless_devices = all;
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
            self.radio_peers.clear();
            self.receiver_links = None;
            self.bt_shown.clear();
            self.bt_initialized = false;
            return;
        }
        if env.receivers_ready {
            self.sync_receiver_links(&env.receivers);
        }
        if !env.bt_ready {
            return;
        }
        let paired = || devices.iter().filter(|d| d.connected);
        if self.bt_initialized
            && self.bt_shown.len() == paired().count()
            && self.bt_shown.iter_mut().zip(paired()).all(|(s, d)| {
                if !s.refers_to(d) {
                    return false;
                }
                if d.battery.is_some() {
                    s.battery = d.battery;
                }
                true
            })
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
                self.bluetooth_disconnection(&s.id, &name, s.kind, s.battery);
            }
        }
        previous.clear();
        previous.extend(paired().map(|d| ConnectedDevice {
            id: d.id.clone(),
            name: d.name.clone(),
            kind: d.kind,
            battery: d.battery,
            receiver:false,
        }));
        self.bt_shown = previous;
        self.bt_initialized = true;
    }
}
