//! MCHOSE report formats: https://github.com/alexfrih/mchose-linux/blob/main/PROTOCOL.md
//! and https://github.com/z750sasr/mchose-a5-pro-max-web-driver/blob/main/docs/PROTOCOL.md
use super::super::usb_hid::{self, Handle};
use super::channel::{deadline, reading, settle, single, Reading};
use super::feature_mice::BATTERY_83;

const FORMAT: [(u8, usize); 2] = [(0x11, 21), (0x12, 65)];

fn vendor(instance: &str) -> Option<u16> {
    let product = instance.split('\\').nth(1)?;
    product.split('&').find_map(|atom| {
        let prefix = atom.get(..4)?;
        (prefix.eq_ignore_ascii_case("VID_") && atom.len() == 8)
            .then(|| u16::from_str_radix(&atom[4..], 16).ok())
            .flatten()
    })
}

fn m7_packet(data: &[u8], format: u8, expected: u16) -> Option<Reading> {
    let payload = data.strip_prefix(&[format, !6u8])?;
    let reported = !u16::from_le_bytes([*payload.first()?, *payload.get(1)?]);
    if reported != expected {
        return None;
    }
    let charge = match !*payload.get(10)? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    reading(!payload[9], charge)
}

pub(super) fn read_m7_ultra(instance: &str) -> Option<Reading> {
    let vendor = vendor(instance)?;
    let collections = usb_hid::collections(instance);
    let accepts =
        |c: &usb_hid::Collection, id, length| c.feature_len >= length && c.supports_feature(id);
    let control = single(collections.iter().filter(|c| {
        (c.interface, c.usage_page, c.usage) == (Some(2), 0xff01, 1)
            && FORMAT.iter().any(|&(id, n)| accepts(c, id, n))
    }))?;
    let mut pipe = control.open()?;
    let stop = deadline(1500);
    for (id, size) in FORMAT
        .into_iter()
        .filter(|&(id, n)| accepts(control, id, n))
    {
        let mut packet = [255; 65];
        packet[..2].copy_from_slice(&[id, !6u8]);
        for _ in 0..4 {
            if !pipe.set_feature(&packet[..size], stop.min(deadline(120))) {
                break;
            }
            // The receiver latches a fresh result after each request.
            settle(120, stop)?;
            if let Some(sample) = pipe
                .get_feature(id, stop.min(deadline(120)))
                .and_then(|bytes| m7_packet(&bytes, id, vendor))
            {
                return Some(sample);
            }
        }
    }
    None
}

pub(super) fn read_a5_pro_max(instance: &str) -> Option<Reading> {
    let collections = usb_hid::collections(instance);
    for (port, usage) in [(1, 1), (2, 0)] {
        let mut matches = collections
            .iter()
            .filter(|c| {
                (c.interface, c.usage_page, c.usage, c.feature_len)
                    == (Some(port), 0xffff, usage, 65)
                    && c.supports_feature(0)
            })
            .peekable();
        if matches.peek().is_none() {
            continue;
        }
        let control = single(matches)?;
        if let Some(result) = control.open().and_then(|mut device| a5_sample(&mut device)) {
            return Some(result);
        }
    }
    None
}

fn a5_sample(device: &mut Handle) -> Option<Reading> {
    let stop = deadline(500);
    for round in 0..8 {
        if [0, 3].contains(&round) {
            device
                .set_feature(&BATTERY_83, stop.min(deadline(120)))
                .then_some(())?;
            settle(34, stop)?;
        }
        if let Some(value) = device
            .get_feature(0, stop.min(deadline(120)))
            .and_then(|p| a5_packet(&p))
        {
            return Some(value);
        }
        settle(30, stop)?;
    }
    None
}

fn a5_packet(data: &[u8]) -> Option<Reading> {
    let payload = data.strip_prefix(&[0, 0xa1])?;
    if payload.get(3..5)? != [0, 0x83] {
        return None;
    }
    reading(*payload.get(6)?, Some(payload[5] != 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m7_requires_the_connected_receiver_vendor_and_uses_inverted_wire_bytes() {
        let id = vendor(r"usb:USB\vid_1234&Pid_0123\receiver").unwrap();
        let mut status = [0xff; 13];
        status[..4].copy_from_slice(&[0x12, !6, !0x34, !0x12]);
        for level in [0, 1, 100, 101, 255] {
            status[11] = !level;
            for (byte, want) in [(0, Some(false)), (1, Some(true)), (2, None)] {
                status[12] = !byte;
                assert_eq!(m7_packet(&status, 0x12, id), reading(level, want));
            }
        }
        assert!(m7_packet(&status, 0x11, id).is_none());
        assert!(m7_packet(&status, 0x12, 3).is_none());
        assert!(m7_packet(&status[..12], 0x12, id).is_none());
    }

    #[test]
    fn a5_accepts_receiver_metadata_but_rejects_echoes_and_out_of_range_values() {
        let mut p = [0, 0xa1, 21, 22, 23, 0, 0x83, 1, 75];
        assert_eq!(a5_packet(&p), Some((75, Some(true))));
        for field in [0, 1, 5, 6, 8] {
            let saved = p[field];
            p[field] = 255;
            assert_eq!(a5_packet(&p), None);
            p[field] = saved;
        }
        assert!(a5_packet(&BATTERY_83).is_none());
    }
}
