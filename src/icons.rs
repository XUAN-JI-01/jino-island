//! File previews use a bounded shell worker. A result belongs to one request, even when a shelf item is removed and re-added with the same path.
use eframe::egui::{self, ColorImage};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, SyncSender},
};
#[cfg(windows)]
mod shell;
#[cfg(windows)]
pub(crate) use shell::shell_icon;
#[cfg(all(windows, test))]
use shell::thumbnail;

#[derive(Clone)]
pub(crate) struct Preview {
    pub image: Option<egui::TextureHandle>,
    pub metadata: String,
}
struct Loaded {
    image: Option<ColorImage>,
    metadata: String,
}
struct Request {
    path: PathBuf,
    ticket: u64,
}
struct Worker {
    jobs: SyncSender<Request>,
    finished: Receiver<(Request, Loaded)>,
}
struct Cached {
    preview: Preview,
    used: u64,
}
#[derive(Default)]
pub(crate) struct Cache {
    entries: HashMap<PathBuf, Cached>,
    pending: HashMap<PathBuf, u64>,
    worker: Option<Worker>,
    epoch: u64,
}
impl Cache {
    fn start(&mut self, ctx: egui::Context, fetch: impl Fn(&Path) -> Loaded + Send + 'static) {
        let (send, receive) = mpsc::sync_channel::<Request>(8);
        let (upload, finished) = mpsc::sync_channel(8);
        let thread = std::thread::Builder::new()
            .name("dabai-file-preview".into())
            .spawn(move || {
                #[cfg(windows)]
                let apartment = unsafe {
                    windows::Win32::System::Com::CoInitializeEx(
                        None,
                        windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                    )
                }
                .is_ok();
                for request in receive {
                    let result = fetch(&request.path);
                    if upload.send((request, result)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
                #[cfg(windows)]
                if apartment {
                    unsafe {
                        windows::Win32::System::Com::CoUninitialize();
                    }
                }
            });
        if thread.is_ok() {
            self.worker = Some(Worker {
                jobs: send,
                finished,
            });
        }
    }
    fn receive(&mut self, ctx: &egui::Context) {
        let Some(worker) = &self.worker else {
            return;
        };
        while let Ok((request, result)) = worker.finished.try_recv() {
            if self.pending.get(&request.path) != Some(&request.ticket) {
                continue;
            }
            self.pending.remove(&request.path);
            if self.entries.len() >= 32 {
                if let Some(path) = self
                    .entries
                    .iter()
                    .min_by_key(|(_, entry)| entry.used)
                    .map(|(p, _)| p.clone())
                {
                    self.entries.remove(&path);
                }
            }
            let texture = result.image.map(|data| {
                ctx.load_texture(
                    format!("shelf:{}", request.path.display()),
                    data,
                    egui::TextureOptions::LINEAR,
                )
            });
            self.entries.insert(
                request.path,
                Cached {
                    preview: Preview {
                        image: texture,
                        metadata: result.metadata,
                    },
                    used: self.epoch,
                },
            );
        }
    }
    // Filter once on the shell worker. Each dock cache owns one physical size.
    pub(crate) fn prepared(&mut self, ctx: &egui::Context, path: &Path,
        prepare:impl Fn(ColorImage)->ColorImage + Send + 'static) -> Option<egui::TextureHandle> {
        if self.worker.is_none() {
            self.start(ctx.clone(), move |path| {
                let mut preview = load_preview(path);
                preview.image = preview.image.map(&prepare);
                preview
            });
        }
        self.get(ctx, path)?.image
    }
    pub fn get(&mut self, ctx: &egui::Context, path: &Path) -> Option<Preview> {
        if self.worker.is_none() {
            self.start(ctx.clone(), load_preview);
        }
        self.receive(ctx);
        self.epoch = self.epoch.wrapping_add(1);
        if let Some(entry) = self.entries.get_mut(path) {
            entry.used = self.epoch;
            return Some(entry.preview.clone());
        }
        if !self.pending.contains_key(path) {
            let request = Request {
                path: path.to_owned(),
                ticket: self.epoch,
            };
            match self.worker.as_ref()?.jobs.try_send(request) {
                Ok(()) => {
                    self.pending.insert(path.to_owned(), self.epoch);
                }
                Err(mpsc::TrySendError::Disconnected(_)) => {
                    self.worker = None;
                    self.pending.clear();
                }
                Err(mpsc::TrySendError::Full(_)) => {}
            }
        }
        None
    }
    pub fn retain(&mut self, paths: &[PathBuf]) {
        if paths.is_empty() {
            self.clear();
            return;
        }
        self.entries.retain(|p, _| paths.contains(p));
        self.pending.retain(|p, _| paths.contains(p));
    }
    pub fn remove(&mut self, path: &Path) {
        self.entries.remove(path);
        self.pending.remove(path);
    }
    pub fn clear(&mut self) {
        self.entries = HashMap::new();
        self.pending = HashMap::new();
        self.worker = None;
    }
}
fn load_preview(path: &Path) -> Loaded {
    let Ok(meta) = path.metadata() else {
        return Loaded {
            image: None,
            metadata: "已移动".into(),
        };
    };
    let metadata = if meta.is_dir() {
        "文件夹".into()
    } else {
        crate::model::human_size(meta.len())
    };
    #[cfg(windows)]
    let image = shell::file_icon(path, meta.is_dir());
    #[cfg(not(windows))]
    let image = None;
    Loaded { metadata, image }
}
fn preview_image(width: usize, height: usize, pixels: Vec<u8>) -> Option<ColorImage> {
    let dims = [u32::try_from(width).ok()?, u32::try_from(height).ok()?];
    if dims.contains(&0) {
        return None;
    }
    let src = image::RgbaImage::from_raw(dims[0], dims[1], pixels)?;
    if width.max(height) == 96 {
        return Some(ColorImage::from_rgba_premultiplied(
            [width, height],
            src.as_raw(),
        ));
    }
    let result = image::DynamicImage::ImageRgba8(src)
        .thumbnail(96, 96)
        .into_rgba8();
    Some(ColorImage::from_rgba_premultiplied(
        [result.width() as usize, result.height() as usize],
        result.as_raw(),
    ))
}
#[cfg(test)]
mod generation_tests {
    use super::*;
    #[test]
    fn stale_worker_reply_cannot_replace_a_readded_file() {
        let ctx = egui::Context::default();
        let mut cache = Cache::default();
        let (begin, wait) = mpsc::channel();
        let (go, blocked) = mpsc::channel();
        let count = std::cell::Cell::new(0);
        cache.start(ctx.clone(), move |_| {
            count.set(count.get() + 1);
            let _ = begin.send(());
            let _ = blocked.recv();
            Loaded {
                image: None,
                metadata: count.get().to_string(),
            }
        });
        let p = Path::new("readded");
        cache.get(&ctx, p);
        wait.recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        cache.remove(p);
        cache.get(&ctx, p);
        go.send(()).unwrap();
        wait.recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        assert!(cache.get(&ctx, p).is_none());
        go.send(()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            if let Some(v) = cache.get(&ctx, p) {
                assert_eq!(v.metadata, "2");
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    #[cfg(windows)]
    #[test]
    fn folders_use_system_icons_and_images_keep_content_thumbnails() {
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        use windows::Win32::UI::Shell::{SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT};
        let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        let dir = std::env::temp_dir().join(format!(
            "daozai-folder-icons-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let picture = dir.join("preview.png");
        image::RgbaImage::from_pixel(80, 40, image::Rgba([230, 70, 40, 255]))
            .save(&picture)
            .unwrap();
        let cases = [
            (&dir, SIIGBF_ICONONLY),
            (&picture, SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK),
        ];
        let previews: Vec<_> = cases
            .into_iter()
            .map(|(path, flags)| {
                let (w, h, pixels) = thumbnail(path, 96, flags).unwrap();
                (
                    load_preview(path).image.unwrap(),
                    preview_image(w, h, pixels).unwrap(),
                )
            })
            .collect();
        std::fs::remove_file(&picture).unwrap();
        std::fs::remove_dir(&dir).unwrap();
        if initialized {
            unsafe {
                CoUninitialize();
            }
        }
        for ((actual, expected), kind) in previews
            .into_iter()
            .zip(["文件夹系统图标", "图片内容缩略图"])
        {
            assert!(
                actual.size[0] <= 96 && actual.size[1] <= 96,
                "{kind}不能上传大图"
            );
            assert_eq!(actual.size, expected.size, "{kind}尺寸不符");
            assert!(
                actual.pixels == expected.pixels,
                "{kind}应使用对应的系统图像"
            );
        }
    }

    #[test]
    fn oversized_shell_thumbnails_are_reduced_before_upload() {
        let preview = preview_image(1024, 512, vec![255; 1024 * 512 * 4]).unwrap();
        assert_eq!(preview.size, [96, 48]);
        assert!(
            preview.pixels.len() <= 96 * 96,
            "缩略图插件返回大图时也必须限制单项内存"
        );
    }
    #[test]
    fn slow_preview_keeps_ui_nonblocking_and_requests_bounded() {
        let ctx = egui::Context::default();
        let mut cache = Cache::default();
        let (started, ready) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        cache.start(ctx.clone(), move |_| {
            let _ = started.send(());
            let _ = blocked.recv();
            Loaded {
                image: None,
                metadata: "文件夹".into(),
            }
        });
        let path = Path::new("blocked-preview");
        assert!(cache.get(&ctx, path).is_none());
        ready.recv_timeout(Duration::from_secs(2)).unwrap();
        let at = Instant::now();
        for _ in 0..100 {
            assert!(cache.get(&ctx, path).is_none());
        }
        assert!(
            at.elapsed() < Duration::from_millis(200),
            "慢磁盘或缩略图插件不能阻塞界面"
        );
        assert_eq!(cache.pending.len(), 1, "同一文件不能反复排队");
        for i in 0..100 {
            cache.get(&ctx, Path::new(&format!("queued-{i}")));
        }
        assert!(cache.pending.len() <= 9, "在途请求和排队请求必须有上限");
        release.send(()).unwrap();
    }

    #[test]
    fn preview_cache_bounds_textures_and_releases_them_when_cleared() {
        let ctx = egui::Context::default();
        let mut cache = Cache::default();
        cache.start(ctx.clone(), |_| Loaded {
            image: Some(ColorImage::new([8, 8], egui::Color32::WHITE)),
            metadata: "1 KB".into(),
        });
        for i in 0..40 {
            let path = PathBuf::from(format!("preview-{i}"));
            let deadline = Instant::now() + Duration::from_secs(2);
            while cache.get(&ctx, &path).is_none() {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        assert_eq!(cache.entries.len(), 32);
        assert!(
            ctx.tex_manager().read().num_allocated() <= 33,
            "滚动大量文件不能无限保留 GPU 缩略图"
        );
        cache.clear();
        assert!(
            ctx.tex_manager().read().num_allocated() <= 1,
            "清空中转站后应释放缩略图纹理"
        );
    }
}
