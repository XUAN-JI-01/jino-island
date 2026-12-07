//! Samples just outside the frosted window so its existing tint follows the desktop.
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};

type Point = (i32, i32);
type Color = [f32; 3];
const INTERVAL: Duration = Duration::from_millis(1500);

#[derive(Default)]
struct Selection {
    points: Vec<Point>,
    liquid: bool,
    last_color: Option<Color>,
}

pub struct Sampler {
    selection: Arc<Mutex<Selection>>,
    wake: mpsc::SyncSender<()>,
}

impl Sampler {
    pub fn start() -> Self {
        let (wake, changes) = mpsc::sync_channel(1);
        let selection = Arc::new(Mutex::new(Selection::default()));
        let reader = Arc::clone(&selection);
        let _ = std::thread::Builder::new()
            .name("dabai-desktop-tint".into())
            .spawn(move || observe(reader, changes, INTERVAL, desktop_color));
        Self { selection, wake }
    }

    pub fn set_points(&self, points: impl AsRef<[Point]>) {
        self.set_material_points(points, false);
    }

    pub fn set_material_points(&self, points: impl AsRef<[Point]>, liquid: bool) {
        let points = points.as_ref();
        let mut selection = self.selection.lock().unwrap_or_else(|e| e.into_inner());
        let mode_changed = selection.liquid != liquid;
        let wake = mode_changed || selection.points.is_empty() != points.is_empty();
        if mode_changed || selection.points.as_slice() != points {
            if mode_changed {
                selection.last_color = None;
            }
            selection.liquid = liquid;
            selection.points.clear();
            selection.points.extend_from_slice(points);
            if wake {
                let _ = self.wake.try_send(());
            }
        }
    }

    pub fn color(&self) -> Option<[f32; 3]> {
        self.selection
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_color
    }
}

fn observe(
    selection: Arc<Mutex<Selection>>,
    changes: mpsc::Receiver<()>,
    period: Duration,
    mut read: impl FnMut(&[Point], bool) -> Option<Color>,
) {
    // Closing the only sender releases either wait immediately when the theme changes.
    let mut points = Vec::new();
    while changes.recv().is_ok() {
        loop {
            let liquid = {
                let current = selection.lock().unwrap_or_else(|e| e.into_inner());
                points.clone_from(&current.points);
                current.liquid
            };
            if points.is_empty() {
                break;
            }
            if let Some(color) = read(&points, liquid) {
                let mut current = selection.lock().unwrap_or_else(|e| e.into_inner());
                if current.points == points && current.liquid == liquid {
                    current.last_color = Some(color);
                }
            }
            if matches!(
                changes.recv_timeout(period),
                Err(mpsc::RecvTimeoutError::Disconnected)
            ) {
                return;
            }
        }
    }
}

fn colorref(pixel: u32) -> Option<Color> {
    if pixel == u32::MAX {
        return None;
    }
    let [r, g, b, _] = pixel.to_le_bytes();
    Some([r, g, b].map(|channel| f32::from(channel) / 255.0))
}

fn middle_sample(colors: impl Iterator<Item = Color>) -> Option<Color> {
    let mut known = [[0.; 3]; 7];
    let mut count = 0;
    for color in colors.take(known.len()) {
        known[count] = color;
        count += 1;
    }
    if count == 0 { return None; }
    known[..count].sort_unstable_by(|a, b| crate::glass::rel_luminance(*a).total_cmp(&crate::glass::rel_luminance(*b)));
    let near = known[(count - 1) / 2];
    let far = known[count / 2];
    Some(std::array::from_fn(|i| (near[i] + far[i]) * 0.5))
}

fn desktop_color(points: &[Point], liquid: bool) -> Option<Color> {
    // One desktop DC for a whole sample. Always release it on the acquiring thread.
    let dc = unsafe { GetDC(None) };
    if dc.0.is_null() {
        return None;
    }
    let colors = points.iter().filter_map(|&(x, y)| {
        colorref(unsafe { GetPixel(dc, x, y) }.0)
    });
    let sampled = if liquid { middle_sample(colors) } else { crate::glass::estimate_pixels(colors) };
    unsafe {
        let _ = ReleaseDC(None, dc);
    }
    sampled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_desktop_channels_and_ignores_inaccessible_pixels() {
        assert_eq!(colorref(u32::MAX), None);
        assert_eq!(colorref(0x00ff8000), Some([0., 128. / 255., 1.]));
    }

    #[test]
    fn changing_theme_releases_an_idle_worker_and_drops_outdated_samples() {
        let (wake, changes) = mpsc::sync_channel(1);
        let sampler = Sampler {
            selection: Arc::default(),
            wake,
        };
        let (started, sample_start) = mpsc::channel();
        let (complete, next_color) = mpsc::channel();
        let reader = Arc::clone(&sampler.selection);
        let worker = std::thread::spawn(move || {
            observe(reader, changes, Duration::from_secs(60), |points, _| {
                started.send(points.to_vec()).unwrap();
                next_color.recv().unwrap()
            })
        });
        sampler.set_points(vec![(10, 20)]);
        assert_eq!(
            sample_start.recv_timeout(Duration::from_secs(3)).unwrap(),
            [(10, 20)]
        );
        sampler.set_points(Vec::new());
        sampler.set_points(vec![(30, 40)]);
        complete.send(Some([1., 0., 0.])).unwrap();
        assert_eq!(
            sample_start.recv_timeout(Duration::from_secs(3)).unwrap(),
            [(30, 40)]
        );
        assert!(sampler.color().is_none());
        // An unchanged set of points must not wake the worker for another GDI read.
        sampler.set_points(vec![(30, 40)]);
        let selection = Arc::clone(&sampler.selection);
        drop(sampler);
        complete.send(Some([0., 1., 0.])).unwrap();
        worker.join().unwrap();
        assert_eq!(selection.lock().unwrap().last_color, Some([0., 1., 0.]));
    }

    #[test]
    fn native_liquid_fallback_ignores_a_white_titlebar_on_a_dark_app() {
        let dark = [0.08, 0.12, 0.17];
        let light = [0.97; 3];
        assert_eq!(middle_sample([light, light, dark, dark, dark, dark, dark].into_iter()), Some(dark));
        assert_eq!(middle_sample([light; 7].into_iter()), Some(light));
        assert_eq!(middle_sample(std::iter::empty()), None);
    }
}
