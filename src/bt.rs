//! Wireless device services. Bluetooth and USB sampling have independent
//! lifetimes; the UI consumes the latest bounded snapshot from each.
#[cfg(any(windows, test))]
mod airpods;
mod bas;
pub mod compat;
mod state;
pub(crate) use state::nearlink;
pub use state::{AirPodsBattery, BatteryReading, BatterySource, Device, DeviceKind, FRESH_FOR};
#[cfg(windows)]
pub(crate) mod halo_component;
#[cfg(windows)]
mod halo_worker;
#[cfg(windows)]
mod receivers;
#[cfg(windows)]
mod usb_battery;
#[cfg(windows)]
mod usb_battery_protocols;
#[cfg(windows)]
mod usb_hid;
#[cfg(windows)]
mod windows;

use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender},
    Arc,
};

fn named_kind(label: &str) -> Option<DeviceKind> {
    use DeviceKind::*;
    let words = || label.split(|c: char| !c.is_alphanumeric());
    let word = |needle: &str| words().any(|w| w == needle);
    if label.contains("airpods") {
        return Some(if word("max") {
            Headphones
        } else if word("pro") {
            EarbudsStemTips
        } else {
            EarbudsStem
        });
    }
    if label.contains("freebuds") && word("pro") {
        return Some(EarbudsStemTips);
    }
    // Markers starting with '=' are complete words and '^' is a word prefix.
    // Receiver and model names often concatenate brand and family names.
    let families: &[(DeviceKind, &[&str])] = &[
        (JoyCon, &["joycon", "joy-con"]),
        (
            OpenEar,
            &["openfit", "opendots", "freeclip", "ultra open", "耳夹"],
        ),
        (
            Bone,
            &["shokz", "openmove", "openrun", "openswim", "骨传导"],
        ),
        (Earbuds, &["=wf", "buds", "earphones", "入耳"]),
        (Headphones, &["=wh"]),
        (HearingAid, &["hearing", "助听"]),
        (Trackpad, &["trackpad", "touchpad", "触控板"]),
        (Keyboard, &["keyboard", "键盘"]),
        (Mouse, &["mouse", "鼠标"]),
        (Pen, &["stylus", "手写笔", "触控笔", "=pen", "=pencil"]),
        (Presenter, &["presenter", "spotlight", "翻页"]),
        (
            Gamepad,
            &["gamepad", "controller", "dualsense", "dualshock", "手柄"],
        ),
        (Speaker, &["speaker", "soundlink", "音箱", "音响"]),
        (Mic, &["microphone", "麦克风", "=mic"]),
        (Remote, &["遥控", "=remote"]),
        (Phone, &["iphone","smartphone","手机","=phone"]),
        (Tablet, &["ipad", "tablet", "matepad", "平板"]),
        (Watch, &["手表", "^watch"]),
        (Band, &["手环", "=band"]),
        (Health, &["心率", "=hrm", "=heart"]),
    ];
    families.iter().find_map(|(kind, patterns)| {
        patterns
            .iter()
            .any(|p| match p.as_bytes()[0] {
                b'=' => word(&p[1..]),
                b'^' => words().any(|w| w.starts_with(&p[1..])),
                _ => label.contains(*p),
            })
            .then_some(*kind)
    })
}

// Bluetooth SIG Class of Device and GATT Appearance assigned numbers.
fn classified(code: u32, classic: bool) -> Option<DeviceKind> {
    use DeviceKind::*;
    if !classic {
        let kind = match (code >> 6, code & 63) {
            (1, _) => Phone,
            (2, 7) => Tablet,
            (3, _) => Watch,
            (6, _) => Remote,
            (15, 1) => Keyboard,
            (15, 2) => Mouse,
            (15, 3 | 4) => Gamepad,
            (15, 5 | 7) => Pen,
            (15, 9) => Trackpad,
            (15, 10) => Presenter,
            (33, _) => Speaker,
            (37, 1) => Earbuds,
            (37, _) => Headphones,
            (41, _) => HearingAid,
            (12..=14 | 16..=18 | 49 | 50, _) => Health,
            _ => return None,
        };
        return Some(kind);
    }
    let minor = (code >> 2) & 63;
    Some(match ((code >> 8) & 31, minor) {
        (1, 7) => Tablet,
        (2, _) => Phone,
        (4, 4) => Mic,
        (4, 5 | 7 | 10) => Speaker,
        (4, _) => Headphones,
        (5, n) => match (n >> 4, n & 15) {
            (1 | 3, _) => Keyboard,
            (2, _) => Mouse,
            (_, 1 | 2) => Gamepad,
            (_, 3) => Remote,
            (_, 5 | 7) => Pen,
            _ => Other,
        },
        (7, 1) => Watch,
        (9, _) => Health,
        _ => return None,
    })
}
fn device_kind(name: &str, classic: bool, class: Option<u32>) -> DeviceKind {
    let label = name.to_lowercase();
    named_kind(&label)
        .or_else(|| class.and_then(|v| classified(v, classic)))
        .unwrap_or_else(|| {
            if ["headset", "headphone", "耳机"]
                .iter()
                .any(|s| label.contains(*s))
            {
                DeviceKind::Headphones
            } else {
                DeviceKind::Other
            }
        })
}

pub struct Service {
    pub rx: Receiver<Vec<Device>>,
    stop: Arc<AtomicBool>,
    #[cfg(windows)]
    airpods_active: Option<Arc<AtomicBool>>,
}
impl Drop for Service {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[cfg(windows)]
impl Service {
    fn watch(
        name: &str,
        airpods: Option<Arc<AtomicBool>>,
        run: impl FnOnce(SyncSender<Vec<Device>>, Arc<AtomicBool>) + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::sync_channel(1);
        let stop = Arc::<AtomicBool>::default();
        let cancel = stop.clone();
        let _ = std::thread::Builder::new()
            .name(name.to_owned())
            .stack_size(512 * 1024)
            .spawn(move || run(tx, cancel));
        Self {
            rx,
            stop,
            airpods_active: airpods,
        }
    }
    pub fn set_airpods_active(&self, active: bool) {
        if let Some(flag) = self.airpods_active.as_ref() {
            flag.store(active, Ordering::Relaxed);
        }
    }
}

pub fn spawn(store: compat::Store) -> Service {
    #[cfg(windows)]
    {
        let active = Arc::<AtomicBool>::default();
        Service::watch(
            "capsule-bluetooth",
            Some(active.clone()),
            move |tx, stop| windows::run(tx, stop, store, active),
        )
    }
    #[cfg(not(windows))]
    {
        let _ = store;
        Service {
            rx: mpsc::sync_channel(1).1,
            stop: Arc::default(),
        }
    }
}
#[cfg(windows)]
pub fn spawn_receivers(store: compat::Store, wake: impl Fn() + Send + 'static) -> Service {
    Service::watch("capsule-wireless-receivers", None, move |tx, stop| {
        receivers::run(tx, stop, store, wake)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn advertisement_names_override_generic_classes_and_match_complete_model_words() {
        use DeviceKind::*;
        for (name, expected) in [
            ("我的 iPhone", Phone),
            ("工作手机", Phone),
            ("桌面音响", Speaker),
            ("X AirPods Max", Headphones),
            ("FreeBuds Pro 3", EarbudsStemTips),
            ("耳夹 OpenFit", OpenEar),
            ("OpenRun Pro", Bone),
            ("Hearing Aid", HearingAid),
            ("Artist Pencil", Pen),
            ("WH-1000", Headphones),
            ("WF-1000", Earbuds),
            ("腕带 Watch7", Watch),
            ("Joy-Con (L)", JoyCon),
            ("PS5 DualSense", Gamepad),
            ("演示 Spotlight", Presenter),
        ] {
            assert_eq!(device_kind(name, true, Some(0x0200)), expected, "{name}");
        }
        assert_eq!(device_kind("penumbra", false, Some(962)), Mouse);
        assert_eq!(device_kind("未知", true, Some(0x051c)), Pen);
        assert_eq!(device_kind("耳机", false, None), Headphones);
        assert_eq!(device_kind("X", false, Some(37 << 6 | 1)), Earbuds);
        assert_eq!(device_kind("X", false, Some(41 << 6)), HearingAid);
    }
}
