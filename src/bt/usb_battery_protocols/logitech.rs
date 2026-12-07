//! Logitech HID++ 2.0 long frames and feature 0x1004 (Unified Battery).
//! https://github.com/Logitech/cpg-docs/tree/master/hidpp20
use super::super::usb_hid::Handle;
use super::channel::{deadline, open, reading, receive, single, Reading};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Instant;

static SEQUENCE: AtomicU8 = AtomicU8::new(0);

struct Request([u8; 20]);

impl Request {
    fn new(slot: u8, index: u8, op: u8, token: u8, params: &[u8]) -> Option<Self> {
        let mut data = [0; 20];
        data[..4].copy_from_slice(&[0x11, slot, index, op << 4 | token]);
        data.get_mut(4..4 + params.len())?.copy_from_slice(params);
        Some(Self(data))
    }

    // A correlated error terminates this request; unrelated messages leave it pending.
    fn reply(&self, msg: &[u8]) -> Option<Option<[u8; 16]>> {
        let frame = &self.0;
        if msg.starts_with(&[0x11, frame[1], 0xff, frame[2], frame[3]]) && msg.len() >= 6 {
            return Some(None);
        }
        let payload = msg.strip_prefix(&frame[..4])?.first_chunk::<16>()?;
        Some(Some(*payload))
    }
}

struct Slot<'a> {
    pipe: &'a mut Handle,
    id: u8,
    until: Instant,
}

impl Slot<'_> {
    fn ask(&mut self, index: u8, op: u8, fields: &[u8]) -> Option<[u8; 16]> {
        let until = self.until.min(deadline(140));
        let token = 3 + SEQUENCE.fetch_add(1, Ordering::Relaxed) % 4;
        let request = Request::new(self.id, index, op, token, fields)?;
        self.pipe.write(&request.0, until).then_some(())?;
        receive(self.pipe, until, |p| request.reply(p))?
    }

    fn battery(&mut self) -> Option<Reading> {
        let index = self.ask(0, 0, &[0x10, 4])?[0];
        if !(1..=254).contains(&index) || self.ask(index, 0, &[])?[1] & 2 == 0 {
            return None;
        }
        let status = self.ask(index, 1, &[])?;
        let charge = match status[2] {
            0 | 3 => Some(false),
            1 | 2 | 4 => Some(true),
            _ => None,
        };
        reading(status[0], charge)
    }
}

pub(super) fn sample(instance: &str) -> Option<Reading> {
    let mut pipe = open(instance, |c| {
        c.usage_page == 0xff00 && c.usage == 2 && c.input_len >= 20 && c.output_len >= 20
    })?;
    let until = deadline(1200);
    // If two paired devices reply, a receiver-wide row cannot identify which
    // physical device its single percentage represents.
    single(
        (1..=6)
            .take_while(|_| Instant::now() < until)
            .filter_map(|id| {
                Slot {
                    pipe: &mut pipe,
                    id,
                    until,
                }
                .battery()
            }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidpp_replies_are_correlated_by_device_feature_function_and_software_id() {
        let query = Request::new(4, 12, 1, 5, &[]).unwrap();
        let mut reply = query.0;
        reply[4] = 85;
        reply[6] = 2;
        assert_eq!(query.reply(&reply).unwrap().unwrap()[0], 85);
        for index in 0..4 {
            let mut other = reply;
            other[index] ^= 1;
            assert!(query.reply(&other).is_none());
        }
        for len in 0..20 {
            assert!(query.reply(&reply[..len]).is_none());
        }
        assert_eq!(query.reply(&[0x11, 4, 0xff, 12, 0x15, 9]), Some(None));
        assert_eq!(query.reply(&[0x11, 5, 0xff, 12, 0x15, 9]), None);
        assert!(Request::new(1, 1, 1, 3, &[0; 17]).is_none());
    }
}
