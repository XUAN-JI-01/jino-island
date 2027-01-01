//! Keep the five metric headings on the same axis.
use super::super::{Card, Color32};

pub(super) fn heading_mark(c: &Card, left: f32, axis: f32, hue: Color32) {
    c.fill(left, axis - 4.5, 3., 9., 1.5, hue);
}
