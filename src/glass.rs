//! Surface colour and contrast for the native island when no GPU plate is available.
//! Contrast is evaluated in linear sRGB per the WCAG relative luminance definition.

type Rgb = [f32; 3];

pub const SMOKED_OPACITY: f32 = 0.82;
pub const TINT_MIN: f32 = 0.34;
pub const TINT_MAX: f32 = 0.85;
pub const TEXT_CONTRAST: f32 = 4.8;
pub const GROUND_DARK: (u8, u8, u8) = (48, 52, 56);
pub const LIGHT_GROUND: Rgb = [248.0 / 255.0, 248.0 / 255.0, 250.0 / 255.0];
// Public material presets are also used by external preview tools.
pub const RIM_STRENGTH: f32 = 0.80;
pub const RIM_FACING_MIN: f32 = 0.30;
pub const GLOW_STRENGTH: f32 = 0.09;
pub const FROST_LO: f32 = 3.0;
pub const FROST_HI: f32 = 9.0;
pub const SATURATION: f32 = 1.45;
pub const DISPERSION: f32 = 0.03;
pub const BORDER_ALPHA: f32 = 0.10;

pub fn rel_luminance(rgb: Rgb) -> f32 {
    let linear = rgb.map(|component| {
        let v = component.clamp(0.0, 1.0);
        match v {
            v if v <= 0.04045 => v / 12.92,
            v => ((v + 0.055) / 1.055).powf(2.4),
        }
    });
    linear
        .into_iter()
        .zip([0.2126, 0.7152, 0.0722])
        .map(|(v, weight)| v * weight)
        .sum()
}

pub fn contrast(left: Rgb, right: Rgb) -> f32 {
    let l = 0.05 + rel_luminance(left);
    let r = 0.05 + rel_luminance(right);
    l.max(r) / l.min(r)
}

fn mix3(base: Rgb, overlay: Rgb, alpha: f32) -> Rgb {
    std::array::from_fn(|i| (overlay[i] - base[i]).mul_add(alpha, base[i]))
}

/// Prefer the last foreground around middle grey so small desktop changes cannot flash the text.
pub(crate) fn light_surface(background: Rgb, previous: bool) -> bool {
    if !background.iter().all(|n| n.is_finite()) {
        return previous;
    }
    let luminance = rel_luminance(background);
    if previous {
        luminance >= 0.17
    } else {
        luminance > 0.22
    }
}

/// While capture restarts there may be no valid desktop sample. Size both plates against
/// the opposite extreme, so even a white editor moving under yesterday's dark sample is legible.
pub(crate) fn recovery_plate(light: bool) -> [u8; 4] {
    if light {
        [242, 246, 250, 191]
    } else {
        [20, 25, 31, 191]
    }
}

/// Search the opacity levels the compositor can actually represent. The predicate is monotone
/// in the region above the required contrast for the single ink/overlay pair.
pub fn tint_for_contrast(
    base: Rgb,
    ink: Rgb,
    overlay: Rgb,
    min: f32,
    max: f32,
    target: f32,
) -> f32 {
    let low = min.clamp(0.0, 1.0);
    let high = max.clamp(low, 1.0);
    let passes = |alpha| contrast(ink, mix3(base, overlay, alpha)) >= target;
    if low == high || passes(low) {
        return low;
    }
    if !passes(high) {
        return high;
    }
    let mut fail = (low * 255.0).floor() as u16;
    let mut pass = (high * 255.0).ceil() as u16;
    while pass - fail > 1 {
        let mid = (pass + fail) / 2;
        if passes(f32::from(mid) / 255.0) {
            pass = mid;
        } else {
            fail = mid;
        }
    }
    (f32::from(pass) / 255.0).min(high)
}

pub fn glass_tint(backdrop: Option<Rgb>, blurred: bool) -> f32 {
    let ground = [GROUND_DARK.0, GROUND_DARK.1, GROUND_DARK.2].map(|v| f32::from(v) / 255.0);
    let tint = tint_for_contrast(
        backdrop.unwrap_or([0.60; 3]),
        [1.0; 3],
        ground,
        0.0,
        0.95,
        TEXT_CONTRAST,
    );
    if blurred {
        (0.03 + tint).clamp(0.20, 0.95)
    } else {
        (0.20 + tint).clamp(0.62, 0.90)
    }
}

pub fn light_tint(backdrop: Option<Rgb>, blurred: bool) -> f32 {
    let ink = [22_u8, 22, 26].map(|v| f32::from(v) / 255.0);
    let tint = tint_for_contrast(
        backdrop.unwrap_or([0.35; 3]),
        ink,
        LIGHT_GROUND,
        0.0,
        0.95,
        TEXT_CONTRAST,
    );
    if blurred {
        (0.03 + tint).clamp(0.12, 0.95)
    } else {
        (0.20 + tint).clamp(0.72, 0.96)
    }
}

pub fn dark_tint(backdrop: Option<Rgb>) -> f32 {
    backdrop.map_or(TINT_MIN, |b| {
        tint_for_contrast(b, [1.0; 3], [0.0; 3], TINT_MIN, TINT_MAX, TEXT_CONTRAST)
    })
}

pub fn backdrop_estimate(samples: &[Rgb]) -> Option<Rgb> {
    estimate_pixels(samples.iter().copied())
}

pub(crate) fn estimate_pixels(samples: impl Iterator<Item=Rgb>) -> Option<Rgb> {
    let mut brightest: Option<(f32, Rgb)> = None;
    let mut average = [0.0; 3];
    let mut count = 0_u32;
    for pixel in samples.filter(|p| p.iter().all(|c| c.is_finite())) {
        let brightness = rel_luminance(pixel);
        if brightest.is_none_or(|(max, _)| brightness > max) {
            brightest = Some((brightness, pixel));
        }
        count += 1;
        average = mix3(average, pixel, 1.0 / count as f32);
    }
    brightest.map(|(_, highlight)| mix3(average, highlight, 0.5))
}

pub fn thickness(height: f32) -> f32 {
    ((height - 37.0) / 183.0).clamp(0.0, 1.0)
}
pub fn rim_alpha() -> f32 {
    RIM_STRENGTH * RIM_FACING_MIN
}
pub fn shadow_alpha(busy: f32, thick: f32) -> f32 {
    0.12 + (0.06 * thick + 1.1 * busy).clamp(0.0, 0.22)
}

#[cfg(test)]
mod interruption {
    use super::*;
    #[test]
    fn missing_capture_keeps_ink_legible_on_every_grey_level_including_a_desktop_change() {
        for light in [true, false] {
            let [r, g, b, alpha] = recovery_plate(light);
            let overlay = [r, g, b].map(|v| f32::from(v) / 255.0);
            let ink = if light {
                [22.0 / 255.0, 22.0 / 255.0, 26.0 / 255.0]
            } else {
                [1.0; 3]
            };
            for level in 0..=255 {
                let desktop = [level as f32 / 255.0; 3];
                assert!(contrast(ink, mix3(desktop, overlay, f32::from(alpha) / 255.0)) >= 4.5);
            }
        }
        assert!(light_surface([1.0; 3], false));
        assert!(!light_surface([0.0; 3], true));
        for last in [true, false] {
            assert_eq!(light_surface([0.47; 3], last), last);
            assert_eq!(light_surface([f32::NAN; 3], last), last);
        }
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/glass.rs"
));
