use super::*;
use crate::app::GlassShape;
use eframe::egui::{pos2, Rect as UiRect};
#[test]
fn repeated_shape_updates_reuse_pixel_buffers_and_leave_gdi_balanced() {
    use windows::Win32::System::Threading::{GetCurrentProcess, GetGuiResources, GR_GDIOBJECTS};
    // Process-wide GDI counts are meaningful only in a process running this one test.
    const MARK: &str = "DABAI_REGION_OWNERSHIP_CHILD";
    if std::env::var_os(MARK).is_none() {
        let status=std::process::Command::new(std::env::current_exe().unwrap())
      .args(["--exact","native::ownership_tests::repeated_shape_updates_reuse_pixel_buffers_and_leave_gdi_balanced","--test-threads=1"]).env(MARK,"1").status().unwrap();
        assert!(status.success());
        return;
    }
    let r = UiRect::from_min_max(pos2(-8., 4.), pos2(50., 30.));
    let shape = [GlassShape::Outline(vec![
        r.min,
        r.right_top(),
        r.max,
        r.left_bottom(),
    ])];
    let mut alpha = ShapeAlpha::default();
    alpha.set_shapes(&shape, 1.25);
    let mask_ptr = alpha.coverage([64, 48]).as_ptr();
    // Warm both buffers before measuring repeated stable frames.
    alpha.set_shapes(&shape, 1.25);
    let (front, scratch) = (alpha.key.as_ptr(), alpha.probe.as_ptr());
    for _ in 0..500 {
        alpha.set_shapes(&shape, 1.25);
        assert_eq!(alpha.coverage([64, 48]).as_ptr(), mask_ptr);
    }
    assert_eq!(front, alpha.key.as_ptr());
    assert_eq!(scratch, alpha.probe.as_ptr());
    let live = || unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) };
    let area = outline::Region::rect(RECT::default()).unwrap();
    drop(area);
    let baseline = live();
    for _ in 0..256 {
        let region = unsafe { glass_region(&alpha.key) }.unwrap();
        assert!(unsafe { DeleteObject(region) }.as_bool());
        let mut broken = alpha.key.clone();
        broken.push(-2);
        assert!(unsafe { glass_region(&broken) }.is_none());
    }
    assert_eq!(live(), baseline);
}
