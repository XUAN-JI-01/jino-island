//! Time-based animation primitives shared by the native island and its recorder.

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub pos: f32,
    pub vel: f32,
    pub target: f32,
    frequency: f32,
    damping_ratio: f32,
}

impl Spring {
    pub fn new(value: f32, stiffness: f32, zeta: f32) -> Self {
        Self {
            pos: value,
            target: value,
            vel: 0.0,
            frequency: stiffness.max(0.0).sqrt(),
            damping_ratio: zeta.max(0.0),
        }
    }

    pub fn tune(&mut self, stiffness: f32, zeta: f32) {
        self.frequency = stiffness.max(0.0).sqrt();
        self.damping_ratio = zeta.max(0.0);
    }

    pub fn snap(&mut self, value: f32) {
        (self.target, self.pos, self.vel) = (value, value, 0.0);
    }

    pub fn step(&mut self, dt: f32) {
        if dt <= 0.0 || !dt.is_finite() || (self.vel == 0.0 && self.pos == self.target) {
            return;
        }
        let t = f64::from(dt.min(0.1));
        let w = f64::from(self.frequency);
        let decay = w * f64::from(self.damping_ratio);
        let x = f64::from(self.pos) - f64::from(self.target);
        let v = f64::from(self.vel);
        // Two coefficients of exp(A t) for a damped oscillator with a constant target.
        let discriminant = (decay - w) * (decay + w);
        let (cosine, sine) = if discriminant.abs() * t * t < 1e-8 {
            let exp = (-decay * t).exp();
            (exp, exp * t)
        } else if discriminant < 0.0 {
            let b = (-discriminant).sqrt();
            let (sin, cos) = (b * t).sin_cos();
            let exp = (-decay * t).exp();
            (exp * cos, exp * sin / b)
        } else {
            let b = discriminant.sqrt();
            let slow = (-w * w / (decay + b) * t).exp();
            let fast = (-(decay + b) * t).exp();
            ((slow + fast) / 2.0, (slow - fast) / (2.0 * b))
        };
        self.pos = (f64::from(self.target) + cosine * x + sine * (v + decay * x)) as f32;
        self.vel = (cosine * v - sine * (decay * v + w * w * x)) as f32;
    }

    pub fn settled(&self, scale: f32) -> bool {
        (self.target - self.pos).abs() < scale / 500.0 && self.vel.abs() < scale / 50.0
    }
}

pub fn clamp01(value: f32) -> f32 {
    value.clamp(0.0, 1.0)
}

pub fn lerp(start: f32, end: f32, progress: f32) -> f32 {
    (end - start).mul_add(progress, start)
}

pub fn remap(value: f32, start: f32, end: f32) -> f32 {
    if (end - start).abs() < 0.000_001 {
        return if value >= end { 1.0 } else { 0.0 };
    }
    clamp01((value - start) / (end - start))
}

pub fn smoothstep(start: f32, end: f32, value: f32) -> f32 {
    let u = remap(value, start, end);
    u.powi(2) * 3.0 - u.powi(3) * 2.0
}

pub fn ease_out_cubic(progress: f32) -> f32 {
    1.0 - (1.0 - clamp01(progress)).powi(3)
}

pub fn ease_in_out(progress: f32) -> f32 {
    let p = clamp01(progress);
    let side = 2.0 * p.min(1.0 - p);
    let end_distance = 0.5 * side.powi(3);
    if p <= 0.5 { end_distance } else { 1.0 - end_distance }
}

pub fn approach(from: f32, to: f32, rate: f32, dt: f32) -> f32 {
    lerp(from, to, -(-rate * dt).exp_m1())
}

pub fn hash01(n: u64) -> f32 {
    // A fixed integer permutation keeps recordings deterministic.
    let mut seed = n ^ (n >> 32);
    seed = seed.wrapping_mul(0xd6e8_feb8_6659_fd93);
    seed ^= seed >> 32;
    seed = seed.wrapping_mul(0xd6e8_feb8_6659_fd93);
    ((seed ^ (seed >> 32)) >> 40) as f32 / 16_777_216.0
}

#[cfg(test)]
mod analytic_motion {
    use super::*;

    #[test]
    fn retargeting_preserves_velocity_at_several_render_rates() {
        for damping in [0.35, 0.99999, 1.0, 1.00001, 1.8] {
            let mut one = Spring::new(20.0, 200.0, damping);
            one.target = 50.0;
            one.step(0.08);
            one.target = -10.0;
            let mut many = one;
            one.step(0.1);
            for _ in 0..20 { many.step(0.005); }
            assert!((one.pos - many.pos).abs() < 0.001);
            assert!((one.vel - many.vel).abs() < 0.005);
        }
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/compat_v305/anim.rs"));
