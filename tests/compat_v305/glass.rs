// Existing V3.0.5 compatibility cases. See LICENSE for attribution.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_tint_keeps_white_text_readable_on_any_backdrop() {
        for b in [[1.0; 3], [0.95, 0.9, 0.7], [0.5; 3], [0.05; 3]] {
            for blurred in [true, false] {
                let t = glass_tint(Some(b), blurred);
                let ground = [GROUND_DARK.0 as f32 / 255.0, GROUND_DARK.1 as f32 / 255.0, GROUND_DARK.2 as f32 / 255.0];
                assert!(contrast(mix3(b, ground, t), [1.0; 3]) >= 4.5, "{b:?} {blurred} {t}");
            }
        }
        // 深色背景更通透，浅色背景更深；无模糊始终比有模糊更深
        assert!(glass_tint(Some([0.05; 3]), true) < glass_tint(Some([1.0; 3]), true));
        assert!(glass_tint(Some([0.05; 3]), false) > glass_tint(Some([0.05; 3]), true));
        assert!(glass_tint(None, true) >= 0.20);
    }

    #[test]
    fn light_glass_keeps_dark_text_readable() {
        let ink = [22.0 / 255.0, 22.0 / 255.0, 26.0 / 255.0];
        for b in [[0.0; 3], [0.1, 0.2, 0.5], [0.5; 3], [1.0; 3]] {
            for blurred in [true, false] {
                let t = light_tint(Some(b), blurred);
                assert!(contrast(mix3(b, LIGHT_GROUND, t), ink) >= 4.5, "{b:?} {blurred} {t}");
            }
        }
        assert!(light_tint(Some([1.0; 3]), true) < light_tint(Some([0.0; 3]), true), "亮背景更通透");
    }

    #[test]
    fn backdrop_estimate_leans_toward_bright_samples() {
        assert_eq!(backdrop_estimate(&[]), None);
        let e = backdrop_estimate(&[[0.0; 3], [0.0; 3], [0.0; 3], [1.0; 3]]).unwrap();
        assert!((e[0] - 0.625).abs() < 1e-5, "{e:?}");
        assert_eq!(backdrop_estimate(&[[0.2, 0.4, 0.6]]), Some([0.2, 0.4, 0.6]));
    }

    #[test]
    fn contrast_matches_wcag() {
        assert!((contrast([1.0; 3], [0.0; 3]) - 21.0).abs() < 0.01);
        assert!((contrast([0.5; 3], [0.5; 3]) - 1.0).abs() < 1e-5);
        let g = 0x76 as f32 / 255.0;
        assert!((contrast([g; 3], [1.0; 3]) - 4.54).abs() < 0.02);
    }

    #[test]
    fn tint_stops_where_text_becomes_readable() {
        let orange = [0.98, 0.70, 0.45];
        let t = tint_for_contrast(orange, [1.0; 3], [0.0; 3], TINT_MIN, TINT_MAX, 4.5);
        assert!(t > TINT_MIN && t < TINT_MAX, "{t}");
        assert!(contrast(mix3(orange, [0.0; 3], t), [1.0; 3]) >= 4.5);
        assert!(contrast(mix3(orange, [0.0; 3], t - 0.02), [1.0; 3]) < 4.5);
        // 深色背景：最小着色就够
        assert_eq!(tint_for_contrast([0.10, 0.10, 0.12], [1.0; 3], [0.0; 3], TINT_MIN, TINT_MAX, 4.5), TINT_MIN);
        // 白底：着色抬到刚够 4.8:1，而不是无脑拉满
        let white = dark_tint(Some([1.0; 3]));
        assert!(white > TINT_MIN && white < TINT_MAX, "{white}");
        assert!(contrast(mix3([1.0; 3], [0.0; 3], white), [1.0; 3]) >= TEXT_CONTRAST);
    }

    #[test]
    fn dark_tint_falls_back_to_oyenza_minimum() {
        assert_eq!(dark_tint(None), TINT_MIN);
        // 深色页面按最小着色，浅色页面抬到能读
        assert!(dark_tint(Some([0.12, 0.12, 0.14])) < dark_tint(Some([0.9, 0.9, 0.9])));
    }

    #[test]
    fn busy_backdrops_get_deeper_shadows() {
        assert!(shadow_alpha(0.0, 0.0) < shadow_alpha(0.1, 0.0));
        assert!(shadow_alpha(0.0, 0.0) < shadow_alpha(0.0, 1.0));
        assert_eq!(shadow_alpha(5.0, 1.0), 0.34);
        assert!((shadow_alpha(0.0, 0.0) - 0.12).abs() < 1e-6);
    }

    #[test]
    fn thickness_and_rim_follow_oyenza() {
        assert_eq!(thickness(37.0), 0.0);
        assert_eq!(thickness(220.0), 1.0);
        assert!(thickness(140.0) > 0.5 && thickness(140.0) < 0.6);
        assert!((rim_alpha() - 0.24).abs() < 1e-6);
    }
}
