use super::{note, Card, H, W};
use eframe::egui::Color32;
use std::path::Path;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileKind {
    Folder,
    Image,
    Pdf,
    Doc,
    Sheet,
    Archive,
    Audio,
    Other,
}
pub fn file_kind(path: &Path) -> FileKind {
    use FileKind::*;
    if path.is_dir() {
        return Folder;
    }
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return Other;
    };
    let kinds: &[(FileKind, &[&str])] = &[
        (
            Image,
            &["png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "svg"],
        ),
        (Pdf, &["pdf"]),
        (Doc, &["doc", "docx", "txt", "md", "rtf"]),
        (Sheet, &["xls", "xlsx", "csv"]),
        (Archive, &["zip", "7z", "rar", "tar", "gz"]),
        (Audio, &["mp3", "flac", "wav", "m4a", "ogg"]),
    ];
    kinds
        .iter()
        .find_map(|(kind, exts)| {
            exts.iter()
                .any(|x| ext.eq_ignore_ascii_case(x))
                .then_some(*kind)
        })
        .unwrap_or(Other)
}
fn folder(c: &Card) {
    let rear = Color32::from_rgb(230, 167, 38);
    let face = Color32::from_rgb(255, 202, 74);
    for (y, w, h, r, color) in [
        (-12., 13., 6., 2., rear),
        (-9.5, 34., 22., 3., rear),
        (-5.5, 34., 19.5, 3., face),
        (
            -5.5,
            34.,
            1.2,
            0.6,
            Color32::from_rgba_unmultiplied(255, 240, 200, 120),
        ),
    ] {
        c.fill(-17., y, w, h, r, color);
    }
}
fn sheet(c: &Card) {
    let plain = Color32::from_rgb(246, 246, 248);
    let fold = Color32::from_rgb(205, 205, 212);
    c.poly(
        &[(0., 2.), (18.5, 0.), (26., 7.5), (26., 33.), (0., 33.)],
        plain,
    );
    for (x, y, w, h) in [(0., 0., 18.5, 33.), (0., 7.5, 26., 25.5)] {
        c.fill(x, y, w, h, 2.4, plain);
    }
    c.poly(&[(18.5, 0.), (26., 7.5), (18.5, 7.5)], fold);
}
pub fn file_glyph(c: &Card, kind: FileKind, x: f32, y: f32, size: f32) {
    use FileKind::*;
    let centered = c.shifted(x, y).scaled(0., 0., size / 36.);
    if kind == Folder {
        folder(&centered);
        return;
    }
    let shape = centered.shifted(-13., -16.5);
    sheet(&shape);
    let rules = Color32::from_rgb(200, 200, 208);
    let rule = |x, y, w| shape.fill(x, y, w, 1.4, 0.7, rules);
    let color = |r, g, b| Color32::from_rgb(r, g, b);
    match kind {
        Pdf | Doc | Sheet => {
            let (label, tint) = match kind {
                Pdf => ("PDF", color(235, 64, 52)),
                Doc => ("DOC", color(44, 110, 230)),
                _ => ("XLS", color(33, 160, 90)),
            };
            shape.fill(3., 20.5, 15., 8., 1.6, tint);
            shape.text(10.5, 26.7, label, 5.4, W::Bold, Color32::WHITE, H::Center);
            for (i, width) in [16., 16., 10.].into_iter().enumerate() {
                rule(4., 9. + 3.6 * i as f32, width);
            }
        }
        Image => {
            shape.fill(4., 11., 18., 15., 2., color(214, 234, 255));
            for (left, high, right, fill) in [
                (5., (11., 16.5), 16., color(64, 156, 255)),
                (11., (16.5, 19.), 21., color(40, 120, 220)),
            ] {
                shape.poly(&[(left, 25.), high, (right, 25.)], fill);
            }
            shape.circle(18., 14.5, 1.8, color(255, 214, 92));
        }
        Archive => {
            let purple = color(140, 110, 230);
            for j in 0..5 {
                shape.fill(
                    10.8 + 2.2 * (j % 2) as f32,
                    3. + j as f32 * 3.2,
                    2.2,
                    2.,
                    0.4,
                    purple,
                );
            }
            shape.fill(10., 19., 6., 7., 1.6, purple);
        }
        Audio => note(
            c,
            x,
            y + 2. * size / 36.,
            16. * size / 36.,
            color(255, 69, 120),
        ),
        Other => {
            for i in 0..4 {
                rule(4., 10. + 4. * i as f32, 18.);
            }
        }
        Folder => {}
    }
}
