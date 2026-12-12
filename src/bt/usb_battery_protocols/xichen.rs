//! Xichen 0x10 device information, with fields checked against the Inphic web
//! driver's Xichen identity parser and M909 wired and wireless reports.
use super::{byte_sum, channel, deadline, receive, Reading};

pub(in crate::bt) fn wired_model(model: &str) -> bool {
    matches!(
        model,
        "VID_248A&PID_5C2E" | "VID_248A&PID_5D2E" | "VID_248A&PID_5E2E"
    )
}
pub(in crate::bt) fn interface_model(model: &str) -> bool {
    wired_model(model) || matches!(model, "VID_248A&PID_5C2F" | "VID_249A&PID_5C2F")
}
type Status = (&'static str, Option<Reading>);
fn decode(data: &[u8], wired: bool) -> Option<Status> {
    let f = data.strip_prefix(&[0]).unwrap_or(data);
    if f.len() != 32 || f[..4] != [16, 0, 1, 11] || byte_sum(&f[4..31]) != f[31] {
        return None;
    }
    let name = match (&f[4..8], wired) {
        (b"M909" | b"M910" | b"IN90", true) => "英菲克 IN9（有线）",
        (b"M909" | b"M910" | b"IN90", false) => "英菲克 IN9 接收器",
        (b"M900", true) => "英菲克 A9（有线）",
        (b"M900", false) => "英菲克 A9 接收器",
        (b"N625", false) => "2.4G 鼠标接收器",
        _ => return None,
    };
    let power = if (!wired && f[14] != 1) || f[13] > 100 {
        None
    } else if &f[4..8] == b"N625" {
        (f[13] > 0).then_some((f[13], None))
    } else {
        let charging = match f[12] {
            0 => Some(false),
            1..=3 => Some(true),
            _ => None,
        };
        Some((f[13], charging))
    };
    Some((name, power))
}
pub(in crate::bt) fn sample(id: &str) -> Option<Status> {
    let model = id.split('\\').nth(1)?;
    if !interface_model(model) {
        return None;
    }
    let mut dev = channel::open(id, |c| {
        c.interface == Some(2)
            && (c.usage_page >= 0xff00 || (c.usage_page, c.usage) == (1, 0))
            && c.input_len == 33
            && c.output_len == 33
    })?;
    let stop = deadline(650);
    dev.write(&[0, 16], stop).then_some(())?;
    receive(&mut dev, stop, |f| decode(f, wired_model(model)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checked_m909_reports_distinguish_absent_wireless_and_wired_charging() {
        for (wired, prefix, power) in [
            (false, [0, 0, 17, 1, 0, 0, 0], None),
            (false, [0, 0, 17, 1, 0, 96, 1], Some((96, Some(false)))),
            (true, [65, 1, 17, 1, 1, 100, 1], Some((100, Some(true)))),
            (false, [0, 0, 17, 1, 0, 0, 1], Some((0, Some(false)))),
            (false, [0, 0, 17, 1, 9, 45, 1], Some((45, None))),
        ] {
            let mut f = [0; 32];
            f[..8].copy_from_slice(b"\x10\0\x01\x0bM909");
            f[8..15].copy_from_slice(&prefix);
            f[31] = byte_sum(&f[4..31]);
            assert_eq!(decode(&f, wired).unwrap().1, power);
            for i in [0, 4, 13, 31] {
                let mut bad = f;
                bad[i] ^= 1;
                assert!(decode(&bad, wired).is_none());
            }
        }
    }
}
