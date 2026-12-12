//! USB receiver catalogue. Only the fixed set of built-in readers can execute.
//! The legacy package ID is retained for stored version 1 and 2 inventories.
use serde::{Deserialize, Deserializer};
use std::sync::{Arc, OnceLock, RwLock};

const PACKAGE_ID: &str = "daozai.wireless-receivers";
#[cfg(windows)]
const BUILTIN: &[u8] = include_bytes!("../../assets/builtin-usb-receivers.json");

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum BatteryProtocol {
    Mouse(MouseReader),
    Keyboard,
    Headset(AudioReader),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub(super) enum MouseReader {
    #[serde(rename = "compx")]
    CompX,
    #[serde(rename = "inphic-in10")]
    InphicIn10,
    #[serde(rename = "xichen-info")]
    XichenInfo,
    #[serde(rename = "logitech-hidpp-2")]
    LogitechHidpp20,
    #[serde(rename = "endgame-xm2we")]
    EndgameXm2we,
    #[serde(rename = "mouse-feature-83")]
    MouseFeature83,
    #[serde(rename = "vaxee-4k")]
    Vaxee4k,
    #[serde(rename = "mchose-m7-ultra")]
    MchoseM7Ultra,
    #[serde(rename = "mchose-a5-pro-max")]
    MchoseA5ProMax,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub(super) enum AudioReader {
    #[serde(rename = "hyperx-cloud-ii-core")]
    HyperXCloudIiCore,
    #[serde(rename = "hyperx-cloud-iii-s")]
    HyperXCloudIiiS,
    #[serde(rename = "hyperx-cloud-alpha-2")]
    HyperXCloudAlpha2,
    #[serde(rename = "steelseries-nova-7")]
    SteelSeriesNova7,
    #[serde(rename = "steelseries-nova-elite")]
    SteelSeriesNovaElite,
}

impl BatteryProtocol {
    fn named(id: &str) -> Option<Self> {
        use serde::de::value::{Error, StrDeserializer};
        let token = || StrDeserializer::<Error>::new(id);
        if id == "compx-keyboard" {
            return Some(Self::Keyboard);
        }
        if id.starts_with("steelseries-") || id.starts_with("hyperx-") {
            return AudioReader::deserialize(token()).ok().map(Self::Headset);
        }
        MouseReader::deserialize(token()).ok().map(Self::Mouse)
    }
}

#[derive(Default)]
enum Driver {
    #[default]
    Absent,
    Named(String),
}
impl<'de> Deserialize<'de> for Driver {
    fn deserialize<D: Deserializer<'de>>(raw: D) -> Result<Self, D::Error> {
        String::deserialize(raw).map(Self::Named)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    pid: String,
    name: Box<str>,
    vid: String,
    #[serde(default)]
    battery_protocol: Driver,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalogue {
    receivers: Vec<Row>,
    version: Box<str>,
    api_version: u32,
    id: String,
}

pub(crate) struct Package {
    version: Box<str>,
    devices: ReceiverTable,
}

impl Package {
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        let input: Catalogue = serde_json::from_slice(bytes).map_err(|_| "兼容包格式无效")?;
        if input.id != PACKAGE_ID {
            return Err("此文件不是Jino的小岛无线设备兼容包");
        }
        if ![1, 2].contains(&input.api_version) {
            return Err("当前Jino的小岛版本不支持此兼容包接口");
        }
        if !valid_label(&input.version, 32) {
            return Err("兼容包版本无效");
        }
        let devices = ReceiverTable::from_rows(input.receivers, input.api_version)?;
        Ok(Self {
            version: input.version,
            devices,
        })
    }
    #[cfg(any(test, windows))]
    pub(crate) fn version(&self) -> &str {
        &self.version
    }
    #[cfg(windows)]
    pub(crate) fn receivers(&self) -> impl ExactSizeIterator<Item = ((u16, u16), &str)> {
        self.devices.0.iter().map(|row| (row.id, row.name.as_ref()))
    }
    pub(super) fn receiver_name(&self, id: &str) -> Option<&str> {
        self.devices.receiver_name(id)
    }
    pub(super) fn battery_protocol(&self, id: &str) -> Option<BatteryProtocol> {
        self.devices.battery_protocol(id)
    }
}

#[derive(Clone)]
struct Record {
    id: (u16, u16),
    name: Box<str>,
    reader: Option<BatteryProtocol>,
}
pub(super) struct ReceiverTable(Box<[Record]>);

fn usb_number(raw: &str) -> Option<u16> {
    if raw.len() != 4 || !raw.as_bytes().iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    u16::from_str_radix(raw, 16).ok()
}
fn valid_label(raw: &str, limit: usize) -> bool {
    !raw.trim().is_empty()
        && raw.trim().len() == raw.len()
        && raw.chars().take(limit + 1).count() <= limit
        && !raw.chars().any(char::is_control)
}

impl ReceiverTable {
    fn from_rows(rows: Vec<Row>, api: u32) -> Result<Self, &'static str> {
        let mut entries = Vec::with_capacity(rows.len());
        for row in rows {
            let vid = usb_number(&row.vid)
                .filter(|&v| v != 0)
                .ok_or("接收器 VID 无效")?;
            let pid = usb_number(&row.pid).ok_or("接收器 PID 无效")?;
            if !valid_label(&row.name, 64) {
                return Err("接收器名称无效");
            }
            let reader = match row.battery_protocol {
                Driver::Absent => None,
                Driver::Named(_) if api < 2 => return Err("兼容包接口版本 1 不支持电量协议"),
                Driver::Named(s) => {
                    if !(1..=32).contains(&s.len())
                        || !s.bytes().all(|c| matches!(c,b'a'..=b'z'|b'0'..=b'9'|b'-'))
                    {
                        return Err("接收器电量协议名称无效");
                    }
                    BatteryProtocol::named(&s)
                }
            };
            entries.push(Record {
                id: (vid, pid),
                name: row.name,
                reader,
            });
        }
        entries.sort_unstable_by_key(|row| row.id);
        if entries.windows(2).any(|pair| pair[0].id == pair[1].id) {
            return Err("兼容包有重复的接收器 VID/PID");
        }
        Ok(Self(entries.into_boxed_slice()))
    }

    fn find(&self, id: &str) -> Option<&Record> {
        let (vendor, product) = id.strip_prefix("VID_")?.split_once("&PID_")?;
        let key = (usb_number(vendor)?, usb_number(product)?);
        self.0
            .binary_search_by_key(&key, |row| row.id)
            .ok()
            .map(|i| &self.0[i])
    }
    pub(super) fn receiver_name(&self, id: &str) -> Option<&str> {
        Some(self.find(id)?.name.as_ref())
    }
    pub(super) fn battery_protocol(&self, id: &str) -> Option<BatteryProtocol> {
        self.find(id)?.reader
    }
}

#[cfg(windows)]
pub(super) fn builtin_receivers() -> &'static ReceiverTable {
    static BUILT: OnceLock<ReceiverTable> = OnceLock::new();
    BUILT.get_or_init(|| {
        let data = serde_json::from_slice(BUILTIN).expect("bundled USB device data");
        ReceiverTable::from_rows(data, 2).expect("valid bundled USB device identities")
    })
}

#[derive(Clone, Default)]
pub struct Store {
    devices: Arc<RwLock<Option<Arc<Package>>>>,
    #[cfg(windows)]
    component: Option<super::halo_component::Component>,
}

impl Store {
    #[cfg(windows)]
    pub(crate) fn shipped() -> Self {
        static SHIPPED: OnceLock<Store> = OnceLock::new();
        SHIPPED
            .get_or_init(|| {
                let mut package =
                    Package::parse(include_bytes!("../../assets/usb-receiver-compat.json"))
                        .expect("bundled USB catalogue");
                // Show exactly the same identities and precedence as the scanner.
                // A local override can refine a name without replacing a reader.
                let mut all = package.devices.0.into_vec();
                for row in builtin_receivers().0.iter() {
                    match all.binary_search_by_key(&row.id, |device| device.id) {
                        Ok(i) => {
                            all[i].name = row.name.clone();
                            all[i].reader = row.reader.or(all[i].reader);
                        }
                        Err(i) => all.insert(i, row.clone()),
                    }
                }
                package.devices = ReceiverTable(all.into_boxed_slice());
                Self {
                    devices: Arc::new(RwLock::new(Some(Arc::new(package)))),
                    component: None,
                }
            })
            .clone()
    }
    #[cfg(windows)]
    pub(crate) fn with_component(self, component: super::halo_component::Component) -> Self {
        Self {
            component: Some(component),
            ..self
        }
    }
    #[cfg(windows)]
    pub(super) fn component(&self) -> Option<&super::halo_component::Component> {
        self.component.as_ref()
    }
    #[cfg(windows)]
    pub(super) fn airpods_enabled(&self) -> bool {
        self.component.as_ref().is_some_and(|c| c.status().enabled) && self.package().is_some()
    }
    pub(crate) fn package(&self) -> Option<Arc<Package>> {
        self.devices
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(Arc::clone)
    }
    #[cfg(test)]
    pub(crate) fn set(&self, package: Option<Package>) {
        *self.devices.write().unwrap_or_else(|e| e.into_inner()) = package.map(Arc::new);
    }
}

#[cfg(all(windows, test))]
pub(super) fn builtin_data() -> Vec<serde_json::Value> {
    serde_json::from_slice(BUILTIN).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn package(rows: Value, version: u32) -> Option<Package> {
        let data = json!({"id":PACKAGE_ID,"api_version":version,"version":"2.0","receivers":rows});
        Package::parse(&serde_json::to_vec(&data).unwrap()).ok()
    }
    #[test]
    fn receiver_catalogue_is_strict_about_ids_duplicates_and_untyped_readers() {
        let row = json!({"vid":"cdef","pid":"00ab","name":"测试接收器"});
        let mut extended = row.clone();
        extended["battery_protocol"] = json!("compx");
        let v = package(json!([extended]), 2).unwrap();
        assert_eq!(
            v.battery_protocol("VID_CDEF&PID_00AB"),
            Some(BatteryProtocol::Mouse(MouseReader::CompX))
        );
        assert_eq!(v.receiver_name("VID_CDEF&PID_00AB"), Some("测试接收器"));
        assert_eq!(v.receiver_name("VID_CDEF&PID_00AB&MI_00"), None);
        assert!(package(json!([extended]), 1).is_none());
        assert!(package(json!([row, extended]), 2).is_none());
        for (k, value) in [
            ("vid", json!("0000")),
            ("pid", json!("+123")),
            ("pid", json!("12345")),
            ("name", json!(" bad")),
            ("name", json!("")),
            ("battery_protocol", json!(null)),
            ("battery_protocol", json!("Private CMD")),
            ("battery_protocol", json!("")),
            ("unknown", json!(true)),
        ] {
            let mut invalid = row.clone();
            invalid[k] = value;
            assert!(package(json!([invalid]), 2).is_none(), "{k}");
        }
        extended["battery_protocol"] = json!("future-device");
        assert_eq!(
            package(json!([extended]), 2)
                .unwrap()
                .battery_protocol("VID_CDEF&PID_00AB"),
            None
        );
    }
    #[cfg(windows)]
    #[test]
    fn bundled_inventory_is_the_union_of_both_tables_and_uses_local_overrides() {
        let first = Store::shipped().package().unwrap();
        assert!(Arc::ptr_eq(&first, &Store::shipped().package().unwrap()));
        assert_eq!(first.version(), "1.5.5");
        let base = Package::parse(include_bytes!("../../assets/usb-receiver-compat.json")).unwrap();
        let ids: std::collections::BTreeSet<_> = base.receivers().map(|(id, _)| id)
            .chain(builtin_receivers().0.iter().map(|r| r.id)).collect();
        assert_eq!(first.receivers().len(), ids.len());
        assert_eq!(first.battery_protocol("VID_249A&PID_5C2F"),
            Some(BatteryProtocol::Mouse(MouseReader::XichenInfo)));
        assert!(first.receiver_name("VID_1532&PID_00C5").unwrap().contains("鼠标"));
        assert!(first.receiver_name("VID_1532&PID_0271").unwrap().contains("键盘"));
        assert!(first.battery_protocol("VID_1532&PID_0271").is_none());
        for ((v, p), name) in first.receivers() {
            assert_eq!(
                first.receiver_name(&format!("VID_{v:04X}&PID_{p:04X}")),
                Some(name)
            );
        }
        assert_eq!(
            first.battery_protocol("VID_373E&PID_001E"),
            Some(BatteryProtocol::Mouse(MouseReader::MouseFeature83))
        );
    }
}
