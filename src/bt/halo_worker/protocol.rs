use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(in crate::bt) struct Receiver {
    pub vid: u16,
    pub pid: u16,
    pub usb_instance: String,
}
impl Receiver {
    pub(super) fn valid(&self) -> bool {
        let expected = format!(r"USB\VID_{:04X}&PID_{:04X}\", self.vid, self.pid);
        self.usb_instance
            .strip_prefix(&expected)
            .is_some_and(|serial| {
                !serial.is_empty()
                    && !serial.contains('\\')
                    && !serial.chars().any(char::is_control)
            })
            && self.usb_instance.encode_utf16().count() < 200
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::bt) struct Reading {
    pub name: String,
    pub kind: String,
    pub key: String,
    pub vid: u16,
    pub pid: u16,
    pub level: Option<u8>,
    pub online: Option<bool>,
    pub charging: Option<bool>,
    #[serde(default)]
    pub approximate: bool,
    pub usb_instance: Option<String>,
    fresh: bool,
    age_ms: Option<u64>,
    #[serde(skip)]
    pub sampled_at: Option<Instant>,
}
pub(in crate::bt) struct Snapshot {
    pub observed: Instant,
    pub devices: Vec<Reading>,
    pub generation: u64,
}
pub(super) struct Targets {
    pub generation: u64,
    pub receivers: Vec<Receiver>,
}
#[derive(Deserialize)]
pub(super) struct Hello {
    version: u16,
    event: String,
    upstream: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reply {
    devices: Vec<Reading>,
    id: u64,
    version: u16,
}
pub(super) fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "无效的设备组件响应")
}
pub(super) fn ready(h: &Hello) -> bool {
    h.event == "ready"
        && h.version == 1
        && (1..=64).contains(&h.upstream.len())
        && h.upstream
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'))
}
pub(super) fn reply(
    r: Reply,
    t: &Targets,
    id: u64,
    start: Instant,
    at: Instant,
) -> io::Result<Snapshot> {
    if r.version != 1 || id != r.id || r.devices.len() > 512 {
        return Err(invalid());
    }
    let mut set = HashSet::new();
    let mut kept = Vec::new();
    for mut sample in r.devices {
        let Some(instance) = sample.usb_instance.as_deref() else {
            continue;
        };
        if !t
            .receivers
            .iter()
            .any(|d| d.usb_instance == instance && d.vid == sample.vid && d.pid == sample.pid)
        {
            continue;
        }
        let good_text = |s: &str, cap: usize| s.len() <= cap && !s.chars().any(char::is_control);
        if sample.key.is_empty()
            || !good_text(&sample.key, 128)
            || sample.name.trim().is_empty()
            || !good_text(&sample.name, 512)
            || !good_text(&sample.kind, 64)
            || sample.level.is_some_and(|p| p > 100)
            || !set.insert((instance.to_owned(), sample.key.clone()))
        {
            return Err(invalid());
        }
        sample.sampled_at = match (sample.fresh, sample.age_ms) {
            (true, Some(ms)) if Duration::from_millis(ms) <= super::super::FRESH_FOR => {
                at.checked_sub(Duration::from_millis(ms))
            }
            (true, None) => Some(start),
            _ => None,
        };
        kept.push(sample);
    }
    Ok(Snapshot {
        generation: t.generation,
        observed: at,
        devices: kept,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn unknown_device_samples_are_ignored_and_duplicate_live_samples_rejected() {
        let now = Instant::now();
        let address = r"USB\VID_1234&PID_0022\A";
        let t = Targets {
            generation: 9,
            receivers: vec![Receiver {
                vid: 0x1234,
                pid: 34,
                usb_instance: address.into(),
            }],
        };
        assert!(t.receivers[0].valid());
        let row = json!({"key":"power","name":"test","kind":"mouse","vid":0x1234,"pid":34,"usb_instance":address,"level":0,"fresh":true,"age_ms":1});
        let frame = |rows: serde_json::Value| {
            serde_json::from_value(json!({"version":1,"id":8,"devices":rows})).unwrap()
        };
        let success = reply(frame(json!([row])), &t, 8, now, now).unwrap();
        assert_eq!(success.devices[0].level, Some(0));
        assert!(success.devices[0].sampled_at.is_some());
        assert!(reply(frame(json!([row, row])), &t, 8, now, now).is_err());
        let mut other = row;
        other["usb_instance"] = json!("unrelated");
        assert!(reply(frame(json!([other])), &t, 8, now, now)
            .unwrap()
            .devices
            .is_empty());
    }
}
