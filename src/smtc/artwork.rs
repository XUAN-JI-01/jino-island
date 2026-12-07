use super::{init_winrt, NowPlaying};
#[cfg(windows)]
use super::{public_players::Captions, MediaEvents};
use eframe::egui::ColorImage;
use std::{
    io::Cursor,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
type Sum = [u8; 32];
enum Pixels {
    Missing,
    Content(Sum, Option<ColorImage>),
}
struct Job {
    key: String,
    known: Option<Sum>,
    work: Box<dyn FnOnce() -> Option<Vec<u8>> + Send>,
}
struct Reader {
    submit: mpsc::SyncSender<Job>,
    done: mpsc::Receiver<(String, Pixels)>,
}
impl Reader {
    fn start() -> Option<Self> {
        let (submit, input) = mpsc::sync_channel::<Job>(1);
        let (out, done) = mpsc::sync_channel(1);
        crate::resources::ARTWORK.spawn(move || {
            let _apt = init_winrt();
            // A burst of track changes shares a worker. When no stream needs reading its stack can go away.
            while let Ok(job) = input.recv_timeout(Duration::from_secs(6)) {
                let answer = inspect((job.work)(), job.known);
                if out.send((job.key, answer)).is_err() {
                    break;
                }
            }
        })?;
        Some(Self { submit, done })
    }
}
fn inspect(bytes: Option<Vec<u8>>, known: Option<Sum>) -> Pixels {
    let Some(bytes) = bytes.filter(|v| !v.is_empty()) else {
        return Pixels::Missing;
    };
    let hash = ring::digest::digest(&ring::digest::SHA256, &bytes);
    let mut id = [0; 32];
    id.copy_from_slice(hash.as_ref());
    Pixels::Content(
        id,
        (Some(id) != known)
            .then(|| decode_artwork(&bytes))
            .flatten(),
    )
}
pub(super) fn decode_artwork(bytes: &[u8]) -> Option<ColorImage> {
    fn bounded(bytes: &[u8]) -> Option<ColorImage> {
        if bytes.len() > 8 * 1024 * 1024 {
            return None;
        }
        let mut stream = image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        let mut budget = image::Limits::default();
        budget.max_image_width = Some(4096);
        budget.max_image_height = Some(4096);
        budget.max_alloc = Some(64 << 20);
        stream.limits(budget);
        let frame = stream.decode().ok()?.thumbnail(256, 256).into_rgba8();
        Some(ColorImage::from_rgba_unmultiplied(
            [frame.width() as usize, frame.height() as usize],
            frame.as_raw(),
        ))
    }
    bounded(bytes).or_else(|| {
        crate::resources::REJECTED_DATA.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        None
    })
}
#[derive(Default)]
pub(super) struct ArtworkCache {
    #[cfg(windows)]
    pub(super) captions: Captions,
    #[cfg(windows)]
    pub(super) system: Option<(NowPlaying, Instant)>,
    #[cfg(windows)]
    pub(super) manager:
        Option<windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager>,
    #[cfg(windows)]
    pub(super) events: Option<MediaEvents>,
    pub(super) key: String,
    pub(super) cover_digest: Option<Sum>,
    pub(super) image: Option<Arc<ColorImage>>,
    pub(super) pending: bool,
    pub(super) next_poll: Option<Instant>,
    pub(super) unchanged: u8,
    pub(super) reader: Option<Reader>,
}
impl ArtworkCache {
    fn select(&mut self, track: &str) {
        if self.key == track {
            return;
        }
        self.key.clear();
        self.key.push_str(track);
        self.cover_digest = None;
        self.image = None;
        self.next_poll = None;
        self.unchanged = 0;
    }
    fn publish(&mut self, coming: Pixels) {
        match coming {
            Pixels::Missing => {}
            Pixels::Content(id, _) if self.cover_digest == Some(id) => {
                self.unchanged = self.unchanged.saturating_add(1)
            }
            Pixels::Content(id, pixels) => {
                self.cover_digest = Some(id);
                self.unchanged = 0;
                if let Some(frame) = pixels {
                    if self.image.as_deref() != Some(&frame) {
                        self.image = Some(Arc::new(frame));
                    }
                }
            }
        }
    }
    #[cfg(test)]
    pub(super) fn get(
        &mut self,
        key: String,
        load: impl FnOnce() -> Option<Vec<u8>>,
    ) -> Option<Arc<ColorImage>> {
        self.select(&key);
        self.publish(inspect(load(), self.cover_digest));
        self.image.clone()
    }
    pub(super) fn clear(&mut self, keep_manager: bool) {
        self.select("");
        self.reader.take();
        self.pending = false;
        #[cfg(windows)]
        {
            self.system.take();
            if !keep_manager {
                self.events.take();
                self.manager.take();
                self.captions = Captions::default();
            }
        }
    }
    #[cfg(windows)]
    pub(super) fn system_result(
        &mut self,
        reading: Result<Option<NowPlaying>, ()>,
        now: Instant,
    ) -> Option<NowPlaying> {
        match reading {
            Err(()) => self
                .system
                .as_ref()
                .filter(|(_, stamp)| {
                    now.saturating_duration_since(*stamp) <= Duration::from_secs(2)
                })
                .map(|x| x.0.clone()),
            Ok(current) => {
                self.system = current.as_ref().map(|m| (m.clone(), now));
                current
            }
        }
    }
    pub(super) fn poll(
        &mut self,
        key: String,
        load: impl FnOnce() -> Option<Vec<u8>> + Send + 'static,
    ) -> Option<Arc<ColorImage>> {
        self.poll_at(key, load, Instant::now())
    }
    pub(super) fn poll_at(
        &mut self,
        key: String,
        load: impl FnOnce() -> Option<Vec<u8>> + Send + 'static,
        now: Instant,
    ) -> Option<Arc<ColorImage>> {
        self.select(&key);
        let status = self.reader.as_ref().map(|worker| worker.done.try_recv());
        match status {
            Some(Ok((song, pixels))) => {
                self.pending = false;
                if song == key {
                    self.publish(pixels);
                }
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.reader = None;
                self.pending = false;
            }
            _ => {}
        }
        if self.pending || self.next_poll.is_some_and(|when| when > now) {
            return self.image.clone();
        }
        let delay = match (self.image.is_some(), self.unchanged) {
            (false, _) => 500,
            (true, 0..=2) => 2000,
            _ => 30_000,
        };
        self.next_poll = Some(now + Duration::from_millis(delay));
        let job = Job {
            key,
            known: self.cover_digest,
            work: Box::new(load),
        };
        let unsent = match &self.reader {
            Some(r) => r.submit.try_send(job).err().map(|e| match e {
                mpsc::TrySendError::Full(j) | mpsc::TrySendError::Disconnected(j) => j,
            }),
            None => Some(job),
        };
        if let Some(job) = unsent {
            self.reader = Reader::start();
            self.pending = self
                .reader
                .as_ref()
                .is_some_and(|r| r.submit.try_send(job).is_ok());
        } else {
            self.pending = true;
        }
        self.image.clone()
    }
}
