//! Battery fields of Apple proximity-pairing advertisements (Continuity type 7).
//! Windows delivers the manufacturer payload with its company identifier removed.
pub(super) const APPLE_COMPANY_ID: u16 = 76;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Advertisement {
    pub batteries: Batteries,
    pub model: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) struct Batteries {
    pub headset: Option<Battery>,
    pub case: Option<Battery>,
    pub left: Option<Battery>,
    pub right: Option<Battery>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Battery {
    pub charging: bool,
    pub percent: u8,
}

enum Shape {
    Pair,
    Headset,
}

fn shape(id: u16) -> Option<Shape> {
    match id {
        0x200a | 0x201f | 0x202d => Some(Shape::Headset),
        0x2002 | 0x200e | 0x200f | 0x2013 | 0x2014 | 0x2019 | 0x201b | 0x2024 | 0x2027 | 0x2030
        | 0x2036 => Some(Shape::Pair),
        _ => None,
    }
}

pub(super) fn supports_model(id: u16) -> bool {
    shape(id).is_some()
}

/// One nibble is a 10% step; values above ten mean that sensor is unavailable.
fn sensor(step: u8, charging_bits: u8, bit: u8) -> Option<Battery> {
    match step {
        0..=10 => Some(Battery {
            percent: step * 10,
            charging: charging_bits & (1 << bit) != 0,
        }),
        _ => None,
    }
}

fn pairing(bytes: &[u8]) -> Option<Advertisement> {
    let frame = <&[u8; 25]>::try_from(bytes).ok()?;
    let [1, id_lo, id_hi, orientation, ears, power, ..] = *frame else {
        return None;
    };
    let model = u16::from_le_bytes([id_lo, id_hi]);
    let primary = sensor(ears & 15, power, 4);
    let secondary = sensor(ears >> 4, power, 5);
    let batteries = match shape(model)? {
        Shape::Headset => Batteries {
            headset: primary.or(secondary),
            ..Default::default()
        },
        Shape::Pair => {
            let [left, right] = if orientation & 32 == 0 {
                [secondary, primary]
            } else {
                [primary, secondary]
            };
            Batteries {
                left,
                right,
                case: sensor(power & 15, power, 6),
                headset: None,
            }
        }
    };
    Some(Advertisement { model, batteries })
}

pub(super) fn parse(payload: &[u8]) -> Option<Advertisement> {
    let mut at = 0;
    loop {
        let header = payload.get(at..)?.first_chunk::<2>()?;
        let start = at + header.len();
        at = start.checked_add(usize::from(header[1]))?;
        let bytes = payload.get(start..at)?;
        if header[0] == 7 {
            return pairing(bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(model: u16, orientation: u8, ears: u8, charge: u8) -> Vec<u8> {
        let mut bytes = vec![9, 1, 0, 7, 25, 1];
        bytes.extend(model.to_le_bytes());
        bytes.extend([orientation, ears, charge]);
        bytes.resize(30, 0);
        bytes
    }

    #[test]
    fn earbud_orientation_preserves_every_level_and_individual_charging_bit() {
        for step in 0..16 {
            for flags in 0..8 {
                let source = packet(0x2019, 32, 0xe0 | step, (flags << 4) | step);
                let mut inverted = source.clone();
                inverted[8] = 0;
                let a = parse(&source).unwrap().batteries;
                let b = parse(&inverted).unwrap().batteries;
                assert_eq!(a.left, b.right);
                assert_eq!(a.right, None);
                assert_eq!(b.left, None);
                assert_eq!(
                    a.left.map(|v| (v.percent, v.charging)),
                    (step <= 10).then_some((step * 10, flags & 1 != 0))
                );
                assert_eq!(
                    a.case.map(|v| v.charging),
                    (step <= 10).then_some(flags & 4 != 0)
                );
            }
        }
    }

    #[test]
    fn headset_uses_its_other_reported_level_when_the_primary_sensor_is_missing() {
        let source = packet(0x202d, 32, 0x7f, 0x20);
        let reading = parse(&source).unwrap().batteries;
        assert_eq!(
            reading.headset,
            Some(Battery {
                charging: true,
                percent: 70
            })
        );
        assert_eq!([reading.case, reading.left, reading.right], [None; 3]);
        assert!((0..source.len()).all(|n| parse(&source[..n]).is_none()));
        assert!(parse(&packet(0xdead, 0, 0, 0)).is_none());
    }
}
