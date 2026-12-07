use super::{
    fixtures::Profile,
    output::{Dumps, Movie},
    stage::{Canvas, Picture, Pointer, Stage, HZ},
    Target,
};
use daozai::app::{FOCUS_PAGE, MUSIC_PAGE, PW, SHELF_PAGE, TODO_PAGE, WATER_PAGE};
use eframe::egui::{pos2, Pos2};
use std::io;

const LENGTH: u32 = 30 * HZ;
// Pointer positions use page coordinates so the tour stays centred when canvas width changes.
const PATH: &[(u32, (f32, f32))] = &[
    (0, (330., 220.)),
    (50, (330., 220.)),
    (92, (PW * 0.55, 17.)),
    (230, (PW * 0.55, 17.)),
    (270, (208., 142.)),
    (360, (246., 116.)),
    (480, (270., 130.)),
    (600, (270., 130.)),
    (630, (75., 136.)),
    (720, (75., 136.)),
    (770, (295., 110.)),
    (835, (121., 102.)),
    (900, (110., 90.)),
    (1030, (109., 95.)),
    (1080, (88., 125.)),
    (1170, (88., 125.)),
    (1220, (260., 121.)),
    (1340, (270., 175.)),
    (1390, (340., 219.)),
    (1440, (340., 219.)),
    (1490, (208., 21.)),
    (1555, (180., 97.)),
    (1630, (180., 97.)),
    (1690, (341., 215.)),
];
const CLICKS: &[u32] = &[273, 360, 486, 642, 780, 1092, 1230];

fn position(frame: u32, canvas: Canvas) -> Pos2 {
    let index = PATH
        .partition_point(|sample| sample.0 <= frame)
        .saturating_sub(1);
    let (at, (x0, y0)) = PATH[index];
    let (until, (x1, y1)) = PATH.get(index + 1).copied().unwrap_or(PATH[index]);
    let progress = (frame - at) as f32 / (until - at).max(1) as f32;
    let k = progress.clamp(0., 1.);
    let k = k * k * (3. - 2. * k);
    let arc = (y1 - y0).abs().min(30.) * 0.27 * (std::f32::consts::PI * k).sin();
    pos2(
        canvas.center() - PW * 0.5 + x0 + (x1 - x0) * k,
        y0 + (y1 - y0) * k - arc,
    )
}
fn pointer<'a>(number: u32, profile: &'a Profile) -> Pointer<'a> {
    let latest = CLICKS.iter().copied().rev().find(|click| *click <= number);
    let delta = latest.map(|n| number - n);
    Pointer {
        at: Some(position(number, Canvas::MOVIE)),
        button: match delta {
            Some(0) => Some(true),
            Some(5) => Some(false),
            _ => None,
        },
        click_age: delta.map(|n| n as f32 / HZ as f32),
        text: (number == 1110).then_some("确认演示稿"),
        enter: number == 1124,
        file: (1440..=1580)
            .contains(&number)
            .then_some(profile.drop_file.as_path()),
        drop_file: number == 1580,
    }
}
pub(crate) fn render(target: Target, profile: &Profile) -> io::Result<()> {
    let canvas = Canvas::MOVIE;
    let mut encoder = Movie::start(target, canvas)?;
    let mut image = (!matches!(encoder, Movie::Dry)).then(|| Picture::new(canvas));
    let dumps = Dumps::from_env()?;
    let mut ui = Stage::new(canvas, true);
    let debug = std::env::var_os("DAOZAI_DEBUG").is_some();
    for frame in 0..LENGTH {
        match frame {
            158 => {
                ui.app.show_page(MUSIC_PAGE);
                ui.play();
            }
            420 => ui.app.show_page(FOCUS_PAGE),
            605 => ui.app.show_page(WATER_PAGE),
            820 | 1480 => ui.app.show_page(SHELF_PAGE),
            1040 => ui.app.show_page(TODO_PAGE),
            1300 => ui.app.show_page(MUSIC_PAGE),
            _ => {}
        }
        let pointer = pointer(frame, profile);
        let result = ui.frame(
            frame,
            if frame > 1690 {
                f64::from(frame - 1690) / f64::from(HZ)
            } else {
                0.
            },
            &pointer,
            false,
        );
        if let Some(picture) = image.as_mut() {
            picture.capture(&ui.ctx, result, true);
            encoder.write(&picture.bytes)?;
            if let Some(dumps) = &dumps {
                dumps.write(frame, &picture.bytes)?;
            }
        }
        if debug && (frame % HZ == 0 || pointer.button.is_some()) {
            eprintln!(
                "frame={frame} page={} progress={:.2}",
                ui.app.page(),
                ui.app.progress()
            );
        }
    }
    encoder.finish()?;
    eprintln!("{LENGTH} 帧，{HZ} fps");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursor_moves_continuously_and_each_press_is_released() {
        assert!(PATH.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(CLICKS.windows(2).all(|w| w[0] + 5 < w[1]));
        assert!(CLICKS.last().unwrap() + 5 < LENGTH);
        let canvas = Canvas::MOVIE;
        let mut prior = position(0, canvas);
        for tick in 1..LENGTH {
            let at = position(tick, canvas);
            assert!(at.distance(prior) < 12., "frame {tick}");
            prior = at;
        }
    }
}
