//! System frosted material and pointer transparency are properties of the owner HWND.
use super::*;
use crate::app::GlassShape;
use crate::composition::Backdrop;
use windows::Win32::Foundation::COLORREF;

pub(super) const LABEL: &str = "Jino的小岛毛玻璃底板";

#[derive(Default)]
pub(super) struct Frost {
    layer: Option<Backdrop>,
    visible: bool,
    disabled: bool,
    retry_after: Option<std::time::Instant>,
}
impl Frost {
    pub(super) fn hwnd(&self) -> Option<HWND> {
        self.layer.as_ref().map(Backdrop::hwnd)
    }
    fn hide(&mut self) {
        if let Some(layer) = self.layer.as_mut() {
            layer.hide();
        }
        self.visible = false;
    }
    #[cfg(test)]
    pub(super) fn for_test(disabled: bool) -> Self {
        Self {
            disabled,
            ..Default::default()
        }
    }
}
fn changes_to_passthrough(current: isize, through: bool, overlay: bool) -> Option<(isize, bool)> {
    let clear_or_set = (WS_EX_TRANSPARENT | WS_EX_LAYERED).0 as isize;
    let through_bit = WS_EX_TRANSPARENT.0 as isize;
    let desired = if through {
        current | clear_or_set
    } else if current & through_bit != 0 {
        current & !(if overlay { through_bit } else { clear_or_set })
    } else {
        current
    };
    (current != desired).then_some((desired, through && !overlay))
}
impl Window {
    pub fn blur_active(&self) -> bool {
        self.frost.visible
    }
    pub(super) fn update_frost(
        &mut self,
        shapes: Option<&[GlassShape]>,
        scale: f32,
        clip: Option<&[i32]>,
        requested: bool,
    ) {
        let translucent = !self.opaque_surface
            || (matches!(self.layering, Layering::Active(_)) && !self.outline.active);
        let drawable = shapes.filter(|s| {
            requested
                && !s.is_empty()
                && translucent
                && !self.frost.disabled
                && self.frost.retry_after.is_none_or(|t| std::time::Instant::now() >= t)
                && self.crop.applied.is_none()
                && compositor_blur_allowed()
        });
        let Some(drawable) = drawable else {
            self.frost.hide();
            return;
        };
        if self.frost.layer.is_none() {
            let layer = match Backdrop::new() {
                Ok(layer) => layer,
                Err(e) => {
                    self.frost.layer = None;
                    self.frost.retry_after = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
                    glass_diagnostic(&format!("系统模糊窗口创建失败：{e:?}"));
                    return;
                }
            };
            self.apply_capture_to_new_window(layer.hwnd(), LABEL);
            self.frost.layer = Some(layer);
            glass_diagnostic("系统模糊窗口就绪");
        }
        let group = self.capture_targets();
        let owner = self.hwnd;
        let pieces = crate::app::blur_pieces(drawable, scale);
        let back = self
            .frost
            .layer
            .as_mut()
            .expect("initialized system backdrop");
        match self
            .capture_exclusion
            .render(group, None, || back.show(owner, &pieces, clip))
        {
            Err(e) => {
                self.frost.hide();
                self.frost.layer = None;
                    self.frost.retry_after = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
                glass_diagnostic(&format!("系统模糊窗口未能更新：{e:?}"));
            }
            Ok(()) => { self.frost.retry_after = None; self.frost.visible = true; },
        }
    }
    pub(super) fn sync_input_style(&mut self, editing: bool, expanded: bool, through: bool) {
        let previous = std::mem::replace(&mut self.expanded, expanded);
        let raise = expanded && !previous;
        unsafe {
            apply_style(self.hwnd, editing, raise);
        }
        let layered = match &mut self.layering {
            Layering::Active(overlay) => {
                overlay.sync(self.hwnd, raise);
                true
            }
            _ => false,
        };
        let bits = unsafe { GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) };
        if let Some((next, alpha)) =
            changes_to_passthrough(bits, through, layered || self.crop.bridge_visible)
        {
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, next);
                if alpha {
                    let _ =
                        SetLayeredWindowAttributes(self.hwnd, COLORREF::default(), 255, LWA_ALPHA);
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn passive_transition_preserves_hosted_layer_and_unrelated_styles() {
        let other = WS_EX_TOPMOST.0 as isize;
        let pass = WS_EX_TRANSPARENT.0 as isize;
        let layer = WS_EX_LAYERED.0 as isize;
        for hosted in [false, true] {
            assert_eq!(
                changes_to_passthrough(other, true, hosted),
                Some((other | pass | layer, !hosted))
            );
            assert_eq!(
                changes_to_passthrough(other | pass | layer, true, hosted),
                None
            );
            assert_eq!(
                changes_to_passthrough(other | pass | layer, false, hosted),
                Some((other | if hosted { layer } else { 0 }, false))
            );
            assert_eq!(changes_to_passthrough(other | layer, false, hosted), None);
        }
    }
}
