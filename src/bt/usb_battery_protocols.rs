//! Route an already-identified USB receiver to its read-only telemetry protocol.
//! Each driver selects its own HID collections. The caller supplies the PnP
//! instance, so a second receiver with the same VID/PID remains distinguishable.
mod channel;
mod compx_keyboard;
mod feature_mice;
mod hyperx;
mod inphic;
mod logitech;
mod mchose;
mod steelseries;
mod xm2we;
pub(super) mod xichen;

use super::{
    compat::{AudioReader, BatteryProtocol as Protocol, MouseReader},
    usb_hid,
};
use channel::{byte_sum, deadline, reading, receive, single, Reading};

pub(super) fn read(instance: &str, protocol: Protocol) -> Option<Reading> {
    let poll: fn(&str) -> Option<Reading> = match protocol {
        Protocol::Keyboard => compx_keyboard::read,
        Protocol::Mouse(model) => match model {
            MouseReader::CompX => compx_mouse,
            MouseReader::LogitechHidpp20 => logitech::sample,
            MouseReader::EndgameXm2we => xm2we::read,
            MouseReader::MouseFeature83 => feature_mice::read_report_83,
            MouseReader::Vaxee4k => feature_mice::read_vaxee,
            MouseReader::MchoseM7Ultra => mchose::read_m7_ultra,
            MouseReader::MchoseA5ProMax => mchose::read_a5_pro_max,
            MouseReader::XichenInfo => |id|xichen::sample(id)?.1,
            MouseReader::InphicIn10 => inphic::read_in10,
        },
        Protocol::Headset(model) => match model {
            AudioReader::SteelSeriesNova7 => steelseries::read_nova_7,
            AudioReader::SteelSeriesNovaElite => steelseries::read_nova_elite,
            AudioReader::HyperXCloudIiCore => hyperx::read_cloud_ii_core,
            AudioReader::HyperXCloudIiiS => hyperx::read_cloud_iii_s,
            AudioReader::HyperXCloudAlpha2 => hyperx::read_cloud_alpha_2,
        },
    };
    poll(instance)
}

// CompX 17-byte status format: https://github.com/andrewrabert/python-pulsar-mouse-tool
fn compx_mouse(instance: &str) -> Option<Reading> {
    let nodes = usb_hid::collections(instance);
    let matches = nodes.iter().filter(|c| {
        c.usage == 2 && c.usage_page == 0xff02 && c.input_len >= 17 && c.output_len >= 17
    });
    let exact = matches.clone().any(|c| c.output_len == 17);
    let mut device = single(matches.filter(|c| !exact || c.output_len == 17))?.open()?;
    let mut request = [0u8; 17];
    request[..2].copy_from_slice(&[8, 4]);
    request[16] = 0x55u8.wrapping_sub(byte_sum(&request[..16]));
    let stop = deadline(600);
    device.write(&request, stop).then_some(())?;
    receive(&mut device, stop, |p| compx_result(p, &request))
}

fn compx_result(bytes: &[u8], request: &[u8; 17]) -> Option<Reading> {
    let frame = bytes.get(..17)?;
    if frame[..2] != request[..2] || frame == request || byte_sum(frame) != 0x55 {
        return None;
    }
    reading(frame[6], Some(frame[7] != 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compx_integrity_excludes_echoes_short_reports_and_bad_percentages() {
        let mut request = [0; 17];
        request[..2].copy_from_slice(&[8, 4]);
        request[16] = 0x49;
        assert_eq!(compx_result(&request, &request), None);
        for value in [0, 11, 100, 101, 255] {
            let mut frame = request;
            frame[5] = 2;
            frame[6] = value;
            frame[7] = 1;
            frame[16] = 0x55u8.wrapping_sub(byte_sum(&frame[..16]));
            assert_eq!(compx_result(&frame, &request), reading(value, Some(true)));
            for i in 0..17 {
                let mut corrupt = frame;
                corrupt[i] ^= 2;
                assert_eq!(compx_result(&corrupt, &request), None);
                assert_eq!(compx_result(&frame[..i], &request), None);
            }
        }
    }
}
