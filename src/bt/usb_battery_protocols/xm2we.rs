//! XM2we command framing and battery/link fields are documented by the device
//! community at https://github.com/okms/xm2we-linux/blob/main/PROTOCOL.md
use super::super::usb_hid;
use super::channel::{byte_sum, deadline, reading, receive, single, Reading};

const LINK: u8 = 3;
const POWER: u8 = 4;

fn encode(op: u8) -> [u8; 17] {
    let mut data = [0; 17];
    data[..2].copy_from_slice(&[8, op]);
    data[16] = 0x55u8.wrapping_sub(byte_sum(&data[..16]));
    data
}

fn fields(op: u8, report: &[u8]) -> Option<&[u8]> {
    let frame = report.get(..17)?;
    if !frame.starts_with(&[9, op, 0, 0, 0])
        || byte_sum(frame) != 0x55
        || report[17..].iter().any(|&extra| extra != 0)
    {
        return None;
    }
    match frame[5] {
        size @ 1..=10 => Some(&frame[6..6 + usize::from(size)]),
        _ => None,
    }
}

pub(super) fn read(instance: &str) -> Option<Reading> {
    let nodes = usb_hid::collections(instance);
    let tx = single(nodes.iter().filter(|c| {
        c.interface.is_some()
            && (c.usage_page, c.usage, c.feature_len) == (0xff02, 2, 17)
            && c.supports_feature(8)
    }))?;
    let rx = single(nodes.iter().filter(|c| {
        c.interface == tx.interface
            && (c.usage_page, c.usage) == (0xff01, 0)
            && c.input_len >= 17
            && c.supports_report(9, false)
    }))?;
    let mut reader = rx.open()?;
    let mut writer = tx.open()?;
    sample(|op| {
        let until = deadline(400);
        writer.set_feature(&encode(op), until).then_some(())?;
        receive(&mut reader, until, |report| {
            let payload = fields(op, report)?;
            Some((payload[0], payload.get(1).copied()))
        })
    })
}

fn sample(mut field: impl FnMut(u8) -> Option<(u8, Option<u8>)>) -> Option<Reading> {
    let (level, raw) = field(POWER)?;
    let charge = match raw {
        Some(0) => Some(false),
        Some(1) => Some(true),
        _ => None,
    };
    let value = reading(level, charge)?;
    // While charging the radio may disconnect briefly. Otherwise verify it is
    // actually linked, since receivers repeat the last measurement during sleep.
    (charge == Some(true) || field(LINK)?.0 == 1).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn xm2we_frame_integrity_and_stale_wireless_samples() {
        let mut packet = [0; 20];
        packet[..8].copy_from_slice(&[9, 4, 0, 0, 0, 2, 61, 0]);
        packet[16] = 0x55u8.wrapping_sub(byte_sum(&packet[..16]));
        assert_eq!(fields(POWER, &packet), Some(&[61, 0][..]));
        for i in 0..20 {
            let mut broken = packet;
            broken[i] ^= 1;
            assert!(fields(POWER, &broken).is_none());
        }
        assert!(fields(POWER, &encode(POWER)).is_none());
        for (flag, online, expected) in [
            (Some(1), false, Some((0, Some(true)))),
            (Some(0), false, None),
            (None, true, Some((0, None))),
            (Some(0), true, Some((0, Some(false)))),
        ] {
            let mut called = false;
            let got = sample(|op| {
                if op == POWER {
                    Some((0, flag))
                } else {
                    called = true;
                    Some((u8::from(online), None))
                }
            });
            assert_eq!(got, expected);
            assert_eq!(called, flag != Some(1));
        }
    }
}
