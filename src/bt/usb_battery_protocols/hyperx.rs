//! Read-only headset/status reports for three distinct HyperX receiver families.
//! Field references: https://github.com/HeyOkay/HaloBattery/tree/v1.17.0 and
//! https://github.com/LennardKittner/HyperHeadset/issues/36
use super::super::usb_hid::{self, Handle};
use super::channel::{deadline, open, reading, receive, settle, Reading};
use std::time::Instant;

fn charge(code: u8) -> Option<bool> {
    match code {
        0 | 2 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

fn request<T>(
    pipe: &mut Handle,
    query: &[u8],
    ms: u64,
    decode: impl Fn(&[u8]) -> Option<T>,
) -> Option<T> {
    let stop = deadline(ms);
    // HID transport pads the request to this descriptor's report length.
    pipe.write(query, stop).then_some(())?;
    receive(pipe, stop, decode)
}

fn cloud2_value(report: &[u8], level: bool) -> Option<u8> {
    let fields = report.strip_prefix(&[0x66])?;
    if level {
        let &[cmd, linked_a, linked_b, percent, ..] = fields else {
            return None;
        };
        (matches!(cmd, 0x89 | 0x0d) && linked_a | linked_b != 0 && percent <= 100)
            .then_some(percent)
    } else {
        let &[cmd, state, ..] = fields else {
            return None;
        };
        matches!(cmd, 0x8a | 0x0c).then_some(state)
    }
}

pub(super) fn read_cloud_ii_core(instance: &str) -> Option<Reading> {
    let mut device = open(instance, |c| {
        (c.interface, c.usage_page, c.usage) == (Some(3), 0xff13, 1)
            && c.input_len >= 5
            && c.output_len >= 62
            && c.supports_report(0x66, false)
            && c.supports_report(0x66, true)
    })?;
    let level = request(&mut device, &[0x66, 0x89], 1000, |p| cloud2_value(p, true))?;
    let state =
        request(&mut device, &[0x66, 0x8a], 1000, |p| cloud2_value(p, false)).and_then(charge);
    reading(level, state)
}

fn alpha_sample(bytes: &[u8]) -> Option<Reading> {
    let raw = bytes.get(..64)?.strip_prefix(&[0x51, 2])?;
    reading(raw[0], Some(raw[4] & 128 != 0))
}

pub(super) fn read_cloud_alpha_2(instance: &str) -> Option<Reading> {
    let mut device = open(instance, |c| {
        (c.interface, c.usage_page, c.usage) == (Some(2), 0xff13, 0xff00)
            && c.input_len >= 64
            && c.output_len >= 64
            && c.supports_report(0x51, false)
            && c.supports_report(0x50, true)
    })?;
    request(&mut device, &[0x50, 2], 1500, alpha_sample)
}

struct Port {
    pipe: Handle,
    receive: bool,
    send: bool,
}
struct Cloud3 {
    ports: Vec<Port>,
    writer: usize,
    readers: usize,
}

impl Cloud3 {
    fn connect(instance: &str) -> Option<Self> {
        let mut ports = Vec::new();
        let mut writer = None;
        let mut readers = 0;
        for c in usb_hid::collections(instance) {
            if c.interface != Some(3) {
                continue;
            }
            let can_send = match (c.usage_page, c.usage) {
                (0xff13, 1) | (0xffc0, 0x202) => true,
                (0x1c0, 1) => false,
                _ => continue,
            };
            let receive = c.input_len >= 7 && c.supports_report(12, false);
            let send = can_send && c.output_len >= 64 && c.supports_report(12, true);
            if !receive && !send {
                continue;
            }
            if send && writer.is_some() {
                return None;
            }
            let pipe = match c.open() {
                Some(port) => port,
                None if send => return None,
                None => continue,
            };
            if send {
                writer = Some(ports.len());
            }
            readers += usize::from(receive);
            ports.push(Port {
                pipe,
                receive,
                send,
            });
        }
        (readers > 0).then_some(())?;
        Some(Self {
            ports,
            writer: writer?,
            readers,
        })
    }

    fn field(&mut self, code: u8) -> Option<u8> {
        let command = [12, 2, 3, 1, 0, code];
        let stop = deadline(1000);
        let writer = &mut self.ports[self.writer];
        debug_assert!(writer.send);
        writer.pipe.write(&command, stop).then_some(())?;
        while Instant::now() < stop {
            for reader in self.ports.iter_mut().filter(|r| r.receive) {
                let limit = if self.readers == 1 {
                    stop
                } else {
                    stop.min(deadline(30))
                };
                match reader.pipe.read(limit) {
                    Some(data) => {
                        if let Some(v) = data.strip_prefix(&command).and_then(|p| p.first()) {
                            return Some(*v);
                        }
                    }
                    None if self.readers == 1 => return None,
                    _ => {}
                }
            }
            // Avoid spinning on two unplugged handles that both fail immediately.
            if self.readers > 1 {
                settle(5, stop)?;
            }
        }
        None
    }
}

pub(super) fn read_cloud_iii_s(instance: &str) -> Option<Reading> {
    let mut headset = Cloud3::connect(instance)?;
    let level = headset.field(6).filter(|&p| p <= 100)?;
    reading(level, headset.field(0x48).and_then(charge))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cloud2_requires_headset_link_and_does_not_mix_level_and_charging_reports() {
        for command in [0x89, 0x0d] {
            for link in [[0, 1], [1, 0], [0, 0]] {
                let mut p = [0x66, command, link[0], link[1], 100];
                assert_eq!(cloud2_value(&p, true), (link != [0, 0]).then_some(100));
                assert!(cloud2_value(&p, false).is_none());
                p[4] = 255;
                assert!(cloud2_value(&p, true).is_none());
            }
        }
        for command in [0x8a, 0x0c] {
            assert_eq!(
                cloud2_value(&[0x66, command, 1], false).and_then(charge),
                Some(true)
            );
        }
    }
    #[test]
    fn alpha2_response_is_fixed_length_and_uses_only_the_charging_bit() {
        let mut p = [0; 64];
        p[..2].copy_from_slice(&[0x51, 2]);
        for flags in [0, 0x7f, 0x80, 0xff] {
            p[6] = flags;
            assert_eq!(alpha_sample(&p), Some((0, Some(flags >= 128))));
            assert!(alpha_sample(&p[..63]).is_none());
        }
        p[2] = 101;
        assert!(alpha_sample(&p).is_none());
    }
}
