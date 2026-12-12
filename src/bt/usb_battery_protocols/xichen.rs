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
type Status = (&'static str, Option<Reading>, Option<bool>, [u8; 4]);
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
    Some((name, power, if wired {None} else {match f[14] {0=>Some(false),1=>Some(true),_=>None}}, f[4..8].try_into().ok()?))
}
pub(in crate::bt) fn sample(id: &str) -> Option<Status> {
    let model = id.split('\\').nth(1)?;
    if !interface_model(model) {
        return None;
    }
    let mut dev=open(id)?;
    let stop = deadline(650);
    dev.write(&[0, 16], stop).then_some(())?;
    receive(&mut dev, stop, |f| decode(f, wired_model(model)))
}
fn open(id:&str)->Option<super::usb_hid::Handle>{
    channel::open(id, |c| {
        c.interface == Some(2)
            && (c.usage_page >= 0xff00 || (c.usage_page, c.usage) == (1, 0))
            && c.input_len == 33
            && c.output_len == 33
    })
}

fn announcement(frame:&[u8])->Option<(bool,Option<Reading>)>{
    let f=frame.strip_prefix(&[0]).unwrap_or(frame);
    if f.len()!=32 || f[0]!=0xc0 || f[1]>1{return None;}
    let on=f[1]==1;
    let reading=(on && f[2]<=100).then(||(f[2],match f[3]{0=>Some(false),1..=3=>Some(true),_=>None}));
    Some((on,reading))
}

/// Listen on the same validated vendor collection as the identity query. The
/// unsolicited 0xC0 report carries peer power changes while USB stays present.
pub(in crate::bt) fn listen(id:&str,live:&std::sync::atomic::AtomicBool,mut emit:impl FnMut(Status)->bool) {
    use std::{sync::atomic::Ordering,time::{Duration,Instant}};
    let Some(mut dev)=open(id) else{return;};
    let mut label=None;
    let mut next=Instant::now();
    let mut missed=0;
    let mut warmup = 2;
    while live.load(Ordering::Acquire){
        if Instant::now()>=next{
            let stop=deadline(650);
            if !dev.write(&[0,16],stop){return;}
            // A newly enumerated receiver may still report its pre-switch state.
            let interval = match warmup { 2 => 650, 1 => 1400, _ => 8000 };
            warmup = (warmup - 1).max(0);
            next = Instant::now() + Duration::from_millis(interval);
            missed+=1;
            if missed>3{return;}
        }
        let stop=deadline(600).min(next);
        let Some(raw)=dev.read(stop)else{
            // A removed HID handle can fail immediately. Allow the owner to cancel.
            if Instant::now()+Duration::from_millis(100)<stop{return;}
            continue;
        };
        if let Some(status)=decode(&raw,false){
            label=Some((status.0,status.3));missed=0;
            if !emit(status){return;}
        }else if let (Some((name,model)),Some((on,reading)))=(label,announcement(&raw)){
            if !emit((name,reading,Some(on),model)){return;}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn receiver_announcements_separate_live_power_from_cached_offline_bytes(){
        let mut frame=[0;33];frame[1..5].copy_from_slice(&[0xc0,0,100,0]);
        assert_eq!(announcement(&frame),Some((false,None)));
        frame[2]=1;assert_eq!(announcement(&frame),Some((true,Some((100,Some(false))))));
        frame[2]=2;assert_eq!(announcement(&frame),None);
        assert_eq!(announcement(&frame[..4]),None);
    }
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
