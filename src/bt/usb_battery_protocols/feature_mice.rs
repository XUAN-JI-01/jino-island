//! Read-only Feature report protocols used by Maya X, Beast X Max and VAXEE 4K.
//! Field descriptions and receiver fixtures: https://github.com/HeyOkay/HaloBattery/blob/v1.17.0/docs/protocols.md
use super::super::usb_hid::Handle;
use super::channel::{deadline, open, reading, settle, Reading};
use std::time::Instant;

pub(super) const BATTERY_83: [u8; 7] = [0, 0, 0, 2, 2, 0, 0x83];

pub(super) fn read_report_83(instance: &str) -> Option<Reading> {
    let mut device = open(instance, |c| {
        (c.interface, c.usage, c.usage_page, c.feature_len) == (Some(2), 0, 0xffff, 65)
            && c.supports_feature(0)
    })?;
    let stop = deadline(600);
    device.set_feature(&BATTERY_83, stop).then_some(())?;
    (0..10).find_map(|_| {
        settle(50, stop)?;
        unpack_83(&device.get_feature(0, stop)?)
    })
}

fn unpack_83(data: &[u8]) -> Option<Reading> {
    let message = data.strip_prefix(&[0]).unwrap_or(data);
    let (family, fields) = message.split_first()?;
    if ![0xa1, 0xa2].contains(family) {
        return None;
    }
    let values = fields.strip_prefix(&[0, 2, 2, 0, 0x83])?;
    reading(*values.get(1)?, Some(values[0] != 0))
}

const VAXEE: u8 = 0x0e;
fn field(device: &mut Handle, stop: Instant, code: u8) -> Option<u8> {
    let header = [VAXEE, 0xa5, code];
    device
        .set_feature(&[header[0], header[1], code, 1, 1], stop)
        .then_some(())?;
    settle(100, stop)?;
    let data = device.get_feature(VAXEE, stop)?;
    data.strip_prefix(&header)?.get(2).copied()
}

pub(super) fn read_vaxee(instance: &str) -> Option<Reading> {
    let mut device = open(instance, |c| {
        c.usage_page == 0xff05 && c.feature_len == 64 && c.supports_feature(VAXEE)
    })?;
    let stop = deadline(900);
    let mut level = || field(&mut device, stop, 0x0b).filter(|&step| step <= 20);
    let steps = level().or_else(|| {
        settle(250, stop)?;
        level()
    })?;
    reading(
        steps * 5,
        field(&mut device, stop, 0x10).map(|flag| flag != 0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn feature_83_separates_echo_families_and_windows_report_id() {
        let mut packet = [0, 0xa1, 0, 2, 2, 0, 0x83, 0, 0];
        for family in [0xa1, 0xa2, 0xa3] {
            packet[1] = family;
            for percent in 0..=255 {
                packet[8] = percent;
                let expected = (family != 0xa3 && percent <= 100).then_some((percent, Some(false)));
                assert_eq!(unpack_83(&packet), expected);
                assert_eq!(unpack_83(&packet[1..]), expected);
            }
        }
        assert!(unpack_83(&BATTERY_83).is_none());
    }
}
