//! Arctis status reports. Hardware field reference: HaloBattery's published
//! Nova 7 and Elite captures, https://github.com/HeyOkay/HaloBattery/tree/v1.17.0
use super::channel::{deadline, open, reading, receive, Reading};

#[derive(Clone, Copy)]
enum Receiver {
    Nova7,
    Elite,
}

impl Receiver {
    fn report(self) -> u8 {
        match self {
            Self::Nova7 => 0,
            Self::Elite => 1,
        }
    }

    fn decode(self, data: &[u8]) -> Option<Reading> {
        match self {
            Self::Nova7 => {
                let data = data.strip_prefix(&[0]).unwrap_or(data);
                let payload = data.strip_prefix(&[0xb0, 3])?;
                let charging = match payload.get(1)? {
                    1 | 2 => true,
                    3 => false,
                    _ => return None,
                };
                reading(payload[0], Some(charging))
            }
            Self::Elite => {
                // An offline base still reports a cached percentage, including zero.
                let payload = data.strip_prefix(&[1, 0xb0])?;
                let (&link, &power) = (payload.get(12)?, payload.get(13)?);
                if ![2, 8].contains(&link) {
                    return None;
                }
                reading(
                    payload[4],
                    match power {
                        2 => Some(true),
                        8 => Some(false),
                        _ => None,
                    },
                )
            }
        }
    }

    fn poll(self, instance: &str) -> Option<Reading> {
        let id = self.report();
        let min_input = match self {
            Self::Nova7 => 4,
            Self::Elite => 16,
        };
        let mut device = open(instance, |c| {
            let input = c.supports_report(id, false) || (id == 0 && c.supports_report(0xb0, false));
            c.interface == Some(3)
                && c.usage_page == 0xffc0
                && c.usage == 1
                && c.input_len >= min_input
                && c.supports_report(id, true)
                && input
        })?;
        let until = deadline(600);
        device.write(&[id, 0xb0], until).then_some(())?;
        receive(&mut device, until, |bytes| self.decode(bytes))
    }
}

pub(super) fn read_nova_7(instance: &str) -> Option<Reading> {
    Receiver::Nova7.poll(instance)
}
pub(super) fn read_nova_elite(instance: &str) -> Option<Reading> {
    Receiver::Elite.poll(instance)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nova7_handles_windows_report_padding_and_requires_an_active_link() {
        for level in [0, 36, 100, 255] {
            for (power, expected) in [
                (1, Some(true)),
                (2, Some(true)),
                (3, Some(false)),
                (0, None),
            ] {
                let native = [0xb0, 3, level, power];
                let padded = [0, 0xb0, 3, level, power];
                let want = expected.and_then(|b| reading(level, Some(b)));
                assert_eq!(Receiver::Nova7.decode(&native), want);
                assert_eq!(Receiver::Nova7.decode(&padded), want);
                assert!(Receiver::Nova7.decode(&native[..3]).is_none());
            }
        }
    }
    #[test]
    fn an_offline_elite_base_and_a_flat_battery_are_distinct() {
        let mut frame = [0; 16];
        frame[..2].copy_from_slice(&[1, 0xb0]);
        for link in 0..=10 {
            frame[14] = link;
            for (raw, charge) in [(2, Some(true)), (8, Some(false)), (3, None)] {
                frame[15] = raw;
                assert_eq!(
                    Receiver::Elite.decode(&frame),
                    [2, 8].contains(&link).then_some((0, charge))
                );
            }
        }
        assert!(Receiver::Elite.decode(&frame[..15]).is_none());
    }
}
