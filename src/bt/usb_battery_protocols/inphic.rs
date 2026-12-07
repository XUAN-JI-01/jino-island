//! IN10 receiver telemetry. Device identity and message codes are documented by
//! https://github.com/Tan-TanZi/InphicBatteryTray
use super::channel::{deadline, open, reading, receive, Reading};

pub(super) fn read_in10(instance: &str) -> Option<Reading> {
    let mut receiver = open(instance, |c| {
        c.interface == Some(2)
            && c.usage_page == 10
            && c.usage == 0
            && c.input_len == 5
            && c.supports_report(3, false)
    })?;
    receive(&mut receiver, deadline(3000), decode)
}

fn decode(packet: &[u8]) -> Option<Reading> {
    let [kind, model, page, power, level] = *<&[u8; 5]>::try_from(packet).ok()?;
    if kind != 3
        || !(0x40..=0x41).contains(&page)
        || ![0x73, 0x90, 0x93, 0x95, 0x98, 0x99].contains(&model)
    {
        return None;
    }
    reading(
        level,
        match power {
            1 => Some(false),
            2 | 3 => Some(true),
            _ => None,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in10_listens_only_for_documented_battery_pages() {
        for family in [0x73, 0x90, 0x93, 0x95, 0x98, 0x99] {
            for (byte, expected) in [
                (0, None),
                (1, Some(false)),
                (2, Some(true)),
                (3, Some(true)),
                (255, None),
            ] {
                for page in [0x40, 0x41] {
                    assert_eq!(decode(&[3, family, page, byte, 0]), Some((0, expected)));
                }
            }
        }
        for bad in [
            &[3, 0x93, 0x40, 1, 101][..],
            &[3, 0x94, 0x41, 1, 24],
            &[3, 0x93, 0x3f, 1, 60],
            &[2, 0x93, 0x40, 1, 15],
            &[3, 0x93, 0x40, 1],
            &[3, 0x93, 0x40, 1, 30, 1],
        ] {
            assert_eq!(decode(bad), None);
        }
    }
}
