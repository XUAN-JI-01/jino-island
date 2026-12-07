//! Decoder for the Bluetooth SIG Battery Level Status characteristic (0x2BED).
#[derive(Debug, PartialEq)]
pub(super) struct LevelStatus {
    present: bool,
    level: Option<u8>,
    charging: Option<bool>,
}

pub(super) fn parse_status(frame: &[u8]) -> Option<LevelStatus> {
    let mut octets = frame.iter().copied();
    let layout = octets.next()?;
    let power = u16::from_le_bytes([octets.next()?, octets.next()?]);
    if layout & 0x01 != 0 {
        octets.nth(1)?; // optional 16-bit identifier
    }
    let percent = if layout & 0x02 != 0 {
        Some(octets.next()?).filter(|value| *value <= 100)
    } else { None };
    if layout & 0x04 != 0 {
        octets.next()?; // optional Additional Status
    }
    Some(LevelStatus {
        present: power & 1 == 1,
        level: percent,
        charging: match power & 0x60 { 0 => None, n => Some(n == 0x20) },
    })
}

pub(super) fn service_level(level: Option<u8>, detail: Option<LevelStatus>) -> Option<(u8, Option<bool>)> {
    if detail.as_ref().is_some_and(|battery| !battery.present) { return None; }
    let percent = detail.as_ref().and_then(|battery| battery.level).or(level)?;
    Some((percent, detail.and_then(|battery| battery.charging)))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/compat_v305/bt/bas.rs"));
