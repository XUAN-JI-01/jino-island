//! CompX keyboard status, including receivers shared by several keyboard models.
//! Hardware identity for the A75 comes from the LEOBOG ONE driver catalogue.
use super::super::usb_hid::Handle;
use super::channel::{byte_sum, deadline, open, receive, Reading};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

struct Message<'a> {
    wire: &'a [u8],
    payload: &'a [u8],
}

fn unpack(bytes: &[u8], opcode: u8) -> Option<Message<'_>> {
    let record = bytes.get(..20)?;
    let len = usize::from(record[4] & 15);
    if record[0] != 0x13
        || (record[1] & 0x7f) != opcode
        || record[2] >= 0x80
        || !(1..15).contains(&len)
        || byte_sum(&record[..19]) != record[19]
        || bytes[20..].iter().any(|&b| b != 0)
    {
        return None;
    }
    Some(Message {
        wire: record,
        payload: &record[5..5 + len],
    })
}

fn query<T>(
    pipe: &mut Handle,
    opcode: u8,
    budget: u64,
    decode: impl Fn(Message<'_>) -> Option<T>,
) -> Option<T> {
    // Some receiver firmware drops a key-up report during an active query.
    // Check only the aggregate held state. No key or input data is retained.
    if (8..=254).any(|vk| unsafe { GetAsyncKeyState(vk) } < 0) {
        return None;
    }
    let mut request = [0; 20];
    request[..3].copy_from_slice(&[0x13, opcode, 1]);
    request[19] = byte_sum(&request[..19]);
    let until = deadline(budget);
    pipe.write(&request, until).then_some(())?;
    receive(pipe, until, |report| decode(unpack(report, opcode)?))
}

fn keyboard_level(fields: &[u8], has_charging: bool) -> Option<Reading> {
    let level = *fields.first()?;
    if !(1..=100).contains(&level) {
        return None;
    }
    let charge = if has_charging {
        match fields.get(1)? {
            1 => Some(false),
            2 | 0x10 => Some(true),
            _ => None,
        }
    } else {
        None
    };
    Some((level, charge))
}

pub(super) fn read(instance: &str) -> Option<Reading> {
    let id = instance.split('\\').nth(1)?.to_ascii_uppercase();
    let mut pipe = open(instance, |c| {
        (c.usage_page, c.usage, c.input_len, c.output_len) == (0xff02, 2, 20, 20)
            && c.supports_report(0x13, true)
            && c.supports_report(0x13, false)
    })?;
    let has_charging = match id.as_str() {
        "VID_258A&PID_01BB" => false,
        _ => match query(&mut pipe, 7, 400, |r| Some(r.payload[0] != 0)) {
            Some(true) => true,
            None if id == "VID_3554&PID_FA09" => {
                query(&mut pipe, 5, 400, |r| {
                    (r.wire[1..4] == [5, 1, 0] && r.payload.starts_with(&[3, 0, 0, 0, 0, 0x65]))
                        .then_some(())
                })?;
                false
            }
            _ => return None,
        },
    };
    query(&mut pipe, 0x4a, 800, |r| {
        keyboard_level(r.payload, has_charging && r.payload.len() >= 2)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keyboard_reports_require_a_valid_length_status_and_footer() {
        let mut data = [0; 21];
        data[..7].copy_from_slice(&[0x13, 0xca, 1, 0, 2, 49, 0x10]);
        data[19] = byte_sum(&data[..19]);
        let msg = unpack(&data, 0x4a).unwrap();
        assert_eq!(keyboard_level(msg.payload, true), Some((49, Some(true))));
        assert_eq!(keyboard_level(msg.payload, false), Some((49, None)));
        for i in [0, 1, 2, 4, 5, 6, 19, 20] {
            let mut broken = data;
            broken[i] ^= 1;
            assert!(unpack(&broken, 0x4a).is_none());
        }
        assert_eq!(keyboard_level(&[1], false), Some((1, None)));
        assert_eq!(keyboard_level(&[0, 2], true), None);
    }
}
