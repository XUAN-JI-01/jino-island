use eframe::egui::Color32;
type Rgb = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub paper: [u8; 3],
    pub ink: [u8; 3],
    pub accent: Option<[u8; 3]>,
    pub dark_alpha: f32,
    pub lift: f32,
    pub darken: f32,
    pub chip: f32,
    pub glass_chrome: bool,
}
const BLACK_WHITE: Palette = Palette {
    ink: [255; 3],
    paper: [0; 3],
    accent: None,
    chip: 1.0,
    lift: 1.0,
    darken: 1.0,
    dark_alpha: 1.0,
    glass_chrome: false,
};
pub const CREAM: Palette = Palette {
    paper: [255, 243, 228],
    ink: [46, 32, 22],
    accent: Some([240, 138, 36]),
    darken: 0.78,
    ..BLACK_WHITE
};
pub const GLASS_DARK: Palette = Palette {
    dark_alpha: 0.5,
    lift: 0.6,
    ..BLACK_WHITE
};
pub const GLASS_LIGHT: Palette = Palette {
    paper: [255; 3],
    ink: [22, 22, 26],
    accent: Some([10, 112, 230]),
    chip: 0.6,
    dark_alpha: 0.8,
    ..CREAM
};
pub const GLASS_LIGHT_READABLE: Palette = Palette {
    glass_chrome: true,
    lift: 0.45,
    ..GLASS_LIGHT
};

fn unit(bytes: [u8; 3]) -> Rgb {
    bytes.map(|b| f32::from(b) / 255.)
}
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
pub(super) fn raw(c: Color32) -> Rgb {
    let inv = f32::from(c.a()) / 255.;
    [c.r(), c.g(), c.b()].map(|v| f32::from(v) / 255. / inv)
}
pub(super) fn luma([r, g, b]: Rgb) -> f32 {
    0.299 * r + 0.587 * g + 0.114 * b
}
pub(super) fn range([r, g, b]: Rgb) -> (f32, f32) {
    (r.min(g).min(b), r.max(g).max(b))
}
pub(super) fn light(p: &Palette) -> bool {
    luma(unit(p.paper)) > 0.5
}
fn accent_luminance(c: Rgb) -> Option<f32> {
    use crate::theme;
    const BRIGHT: [Color32; 8] = [
        theme::BLUE,
        theme::CYAN,
        Color32::from_rgb(82, 162, 255),
        Color32::from_rgb(10, 132, 255),
        Color32::from_rgb(70, 150, 255),
        Color32::from_rgb(64, 156, 255),
        Color32::from_rgb(86, 204, 242),
        Color32::from_rgb(77, 192, 242),
    ];
    const DEEP: [Color32; 4] = [
        theme::BLUE_DEEP,
        theme::WATER_TRACK,
        Color32::from_rgb(45, 105, 165),
        Color32::from_rgb(28, 65, 100),
    ];
    let matches = |ref_color: &Color32| {
        c.iter()
            .zip(ref_color.to_array())
            .all(|(v, b)| (v * 255. - f32::from(b)).abs() <= 10.)
    };
    [(BRIGHT.as_slice(), 1.), (DEEP.as_slice(), 0.28)]
        .into_iter()
        .find_map(|(group, level)| group.iter().any(matches).then_some(level))
}
fn vivid(c: Rgb, max: f32, alpha: u8, p: &Palette) -> (Rgb, f32) {
    let paper = unit(p.paper);
    let opacity = f32::from(alpha);
    if let Some((primary, level)) = p.accent.and_then(|a| Some((unit(a), accent_luminance(c)?))) {
        return (
            if level == 1. {
                primary
            } else {
                mix(paper, primary, level)
            },
            opacity,
        );
    }
    if !light(p) {
        return (
            if max > 0.6 {
                c.map(|k| k * p.darken)
            } else {
                c
            },
            opacity,
        );
    }
    if max < 0.5 {
        return (mix(paper, c.map(|k| k / max), 0.24), opacity);
    }
    let sufficient = |rgb, op| crate::glass::contrast(mix(paper, rgb, op / 255.), paper) >= 3.;
    let mut shade = 1.;
    let mut rgb = c;
    while shade > 0.45 && !sufficient(rgb, opacity) {
        shade -= 0.05;
        rgb = c.map(|k| k * shade);
    }
    let mut op = opacity;
    if alpha >= 110 {
        while op < 255. && !sufficient(rgb, op) {
            op = (op * 1.15).min(255.);
        }
    }
    (rgb, op)
}
pub fn map_color(color: Color32, p: &Palette) -> Color32 {
    let alpha = color.a();
    if alpha == 0 {
        return color;
    }
    let c = raw(color).map(|k| k.min(1.));
    let (lo, hi) = range(c);
    let (mapped, op) = if hi - lo < 0.16 || hi < 0.14 {
        let energy = luma(c).clamp(0., 1.);
        let blend = if energy > 0.3 {
            energy.powf(p.lift)
        } else {
            energy * p.chip
        };
        (
            mix(unit(p.paper), unit(p.ink), blend),
            f32::from(alpha) * if blend < 0.3 { p.dark_alpha } else { 1. },
        )
    } else {
        vivid(c, hi, alpha, p)
    };
    let cover = op.round().clamp(0., 255.);
    let [r, g, b] = mapped.map(|v| (v.clamp(0., 1.) * cover).round() as u8);
    Color32::from_rgba_premultiplied(r, g, b, cover as u8)
}
pub(crate) fn keep_glass_chrome(color: Color32, p: &Palette) -> Color32 {
    match p.glass_chrome {
        true => color,
        false => map_color(color, p),
    }
}
