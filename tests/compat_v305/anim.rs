// Existing V3.0.5 compatibility cases. See LICENSE for attribution.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remap_supports_reversed_ranges() {
        assert_eq!(remap(200.0, 392.0, 358.0), 1.0);
        assert_eq!(remap(392.0, 392.0, 358.0), 0.0);
        assert!((smoothstep(392.0, 358.0, 375.0) - 0.5).abs() < 1e-4);
    }

    #[test]
    fn underdamped_spring_overshoots_then_settles() {
        let mut s = Spring::new(0.0, 320.0, 0.7);
        s.target = 1.0;
        let mut peak: f32 = 0.0;
        for _ in 0..120 {
            s.step(1.0 / 60.0);
            peak = peak.max(s.pos);
        }
        assert!(peak > 1.02 && peak < 1.08, "peak {peak}");
        assert!(s.settled(1.0));
    }

    #[test]
    fn critically_damped_never_overshoots() {
        let mut s = Spring::new(1.0, 560.0, 1.0);
        s.target = 0.0;
        for _ in 0..60 {
            s.step(1.0 / 60.0);
            assert!(s.pos > -1e-4);
        }
    }

    #[test]
    fn frame_rate_independent() {
        let mut a = Spring::new(0.0, 300.0, 0.75);
        let mut b = a;
        a.target = 1.0;
        b.target = 1.0;
        for _ in 0..30 {
            a.step(1.0 / 30.0);
        }
        for _ in 0..144 {
            b.step(1.0 / 144.0);
        }
        assert!((a.pos - b.pos).abs() < 0.01);
    }
}
