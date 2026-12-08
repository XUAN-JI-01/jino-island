//! Accent marks for the two throughput summaries.
use super::super::{Card, Color32};

pub(super) fn panel(c: &Card, [x, y, _, h]: [f32; 4], hue: Color32) {
    c.fill(x+5.,y+6.,2.,(h-12.).min(12.),1.,hue);
}
