//! A bounded fallback for tracks whose media session has not provided cover art.
use super::NowPlaying;
use eframe::egui::ColorImage;
use std::{
    io::Read,
    sync::{mpsc, Arc},
    thread::JoinHandle,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(4);
const RETRY: Duration = Duration::from_secs(30);
type Found = Option<Arc<ColorImage>>;

struct Track {
    player: String,
    title: String,
    artist: String,
    retry: Option<Instant>,
    remaining: u8,
    image: Found,
    result: Option<mpsc::Receiver<Found>>,
}

#[derive(Default)]
pub(crate) struct CoverSearch {
    track: Option<Track>,
    worker: Option<JoinHandle<()>>,
}

impl CoverSearch {
    pub(crate) fn fill(&mut self, media: &NowPlaying, now: Instant) -> Found {
        self.fill_with(media, now, search)
    }

    pub(crate) fn fill_with(
        &mut self,
        media: &NowPlaying,
        now: Instant,
        load: impl FnOnce(String, String, f64) -> Found + Send + 'static,
    ) -> Found {
        if media.artwork.is_some() || !media.is_music() || media.title.trim().is_empty() {
            self.track = None;
            return None;
        }
        if !self.track.as_ref().is_some_and(|t| {
            t.title == media.title && t.artist == media.artist && t.player == media.source
        }) {
            self.track = Some(Track {
                player: media.source.clone(),
                title: media.title.clone(),
                artist: media.artist.clone(),
                retry: Some(now + WAIT),
                remaining: 2,
                image: None,
                result: None,
            });
        }
        let track = self.track.as_mut()?;
        if let Some(inbox) = &track.result {
            match inbox.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return None,
                response => {
                    track.result = None;
                    track.image = response.ok().flatten();
                    track.retry =
                        (track.image.is_none() && track.remaining > 0).then_some(now + RETRY);
                }
            }
        }
        if let Some(image) = &track.image {
            return Some(Arc::clone(image));
        }
        if now < track.retry?
            || self
                .worker
                .as_ref()
                .is_some_and(|thread| !thread.is_finished())
        {
            return None;
        }
        let (send, recv) = mpsc::sync_channel(1);
        let title = track.title.clone();
        let artist = track.artist.clone();
        let duration = media.duration;
        if let Some(thread) = crate::resources::COVER.spawn(move || {
            let _ = send.send(load(title, artist, duration));
        }) {
            self.worker = Some(thread);
            track.result = Some(recv);
            track.remaining -= 1;
            track.retry = None;
        }
        None
    }
}

pub(crate) fn pick(
    songs: &[serde_json::Value],
    title: &str,
    artist: &str,
    duration: f64,
) -> Option<String> {
    for song in songs {
        let Some(name) = song["name"].as_str() else {
            continue;
        };
        let musicians = song["ar"].as_array().or_else(|| song["artists"].as_array());
        let credits: Vec<_> = musicians
            .into_iter()
            .flatten()
            .filter_map(|member| member["name"].as_str())
            .collect();
        let reported = song["dt"]
            .as_f64()
            .or_else(|| song["duration"].as_f64())
            .unwrap_or(0.0)
            / 1000.0;
        let diff = (duration - reported).abs();
        let fits = if artist.trim().is_empty() {
            duration > 0.0
                && reported > 0.0
                && diff <= 3.0
                && crate::lyrics::same_song(title, "", name, "")
        } else {
            crate::lyrics::same_song(title, artist, name, &credits.join("/"))
                && (duration <= 0.0 || reported <= 0.0 || diff <= 10.0_f64.max(duration * 0.03))
        };
        if fits {
            if let Some(image) = song
                .pointer("/al/picUrl")
                .or_else(|| song.pointer("/album/picUrl"))
                .and_then(|p| p.as_str())
                .filter(|url| !url.is_empty())
            {
                return Some(image.into());
            }
        }
    }
    None
}

fn search(title: String, artist: String, duration: f64) -> Found {
    let search_term = format!("{title} {artist}");
    let request = url::Url::parse_with_params(
        "https://music.163.com/api/cloudsearch/pc",
        [
            ("s", search_term.trim()),
            ("type", "1"),
            ("limit", "10"),
            ("offset", "0"),
        ],
    )
    .ok()?;
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(5))
        .redirects(0)
        .build();
    let result = agent
        .get(request.as_str())
        .set("Accept", "application/json")
        .set("Referer", "https://music.163.com")
        .set(
            "User-Agent",
            concat!("JinoIsland/", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .ok()?;
    const MAX: u64 = 512 * 1024;
    let mut json = Vec::new();
    result
        .into_reader()
        .take(MAX + 1)
        .read_to_end(&mut json)
        .ok()?;
    if json.len() as u64 > MAX {
        crate::resources::REJECTED_DATA.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        return None;
    }
    let response: serde_json::Value = serde_json::from_slice(&json).ok()?;
    if response["code"].as_u64() != Some(200) {
        return None;
    }
    let artwork = pick(
        response.pointer("/result/songs")?.as_array()?,
        &title,
        &artist,
        duration,
    )?;
    let mut url = url::Url::parse(&artwork).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !url
            .host_str()
            .is_some_and(|host| host == "music.126.net" || host.ends_with(".music.126.net"))
    {
        return None;
    }
    url.set_scheme("https").ok()?;
    url.set_query(Some("param=256y256"));
    url.set_fragment(None);
    let response = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(5))
        .redirects(0)
        .build()
        .get(url.as_str())
        .call()
        .ok()?;
    use std::io::Read;
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= 2 * 1024 * 1024)
        .then(|| super::decode_artwork(&bytes))
        .flatten()
        .map(std::sync::Arc::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smtc::MediaKind;
    fn songs() -> Vec<serde_json::Value> {
        serde_json::from_value(serde_json::json!([
        {"name":"遥远的她 (Live)","ar":[{"name":"张学友"}],"dt":300000,"al":{"picUrl":"https://p2.music.126.net/live.jpg"}},
        {"name":"遥远的她","ar":[{"name":"张学友"}],"dt":253000,"al":{"picUrl":"https://p2.music.126.net/studio.jpg"}},
        {"name":"遥远的她","ar":[{"name":"翻唱歌手"}],"dt":240000,"al":{"picUrl":"https://p2.music.126.net/cover.jpg"}}
    ])).unwrap()
    }
    #[test]
    fn only_the_same_song_supplies_a_cover() {
        assert_eq!(
            pick(&songs(), "遥远的她", "张学友", 253.0).as_deref(),
            Some("https://p2.music.126.net/studio.jpg"),
            "Live 版、翻唱都不能当原曲封面"
        );
        assert_eq!(
            pick(&songs(), "遥远的她", "翻唱歌手", 0.0).as_deref(),
            Some("https://p2.music.126.net/cover.jpg")
        );
        assert!(pick(&songs(), "遥远的她", "别的歌手", 253.0).is_none());
        assert_eq!(
            pick(&songs(), "遥远的她", "", 240.5).as_deref(),
            Some("https://p2.music.126.net/cover.jpg"),
            "没有歌手时靠时长确认"
        );
        assert!(
            pick(&songs(), "遥远的她", "", 0.0).is_none(),
            "没有歌手也没有时长时不猜"
        );
    }
    #[test]
    fn cover_waits_for_a_free_worker_without_spending_an_attempt() {
        let media = NowPlaying {
            title: "晚风".into(),
            artist: "示例歌手".into(),
            playback_type: MediaKind::Music,
            ..Default::default()
        };
        let now = Instant::now();
        let mut cache = CoverSearch::default();
        cache.fill_with(&media, now, |_, _, _| None);
        let busy = [
            crate::resources::COVER.acquire().unwrap(),
            crate::resources::COVER.acquire().unwrap(),
        ];
        cache.fill_with(&media, now + WAIT, |_, _, _| panic!("工作线程已占满"));
        drop(busy);
        let image = Arc::new(ColorImage::new([1, 1], eframe::egui::Color32::RED));
        let expected = image.clone();
        cache.fill_with(&media, now + WAIT + RETRY, move |_, _, _| Some(image));
        cache
            .worker
            .take()
            .expect("并发空位释放后仍应补封面")
            .join()
            .unwrap();
        assert!(Arc::ptr_eq(
            &cache
                .fill_with(&media, now + WAIT + RETRY, |_, _, _| None)
                .unwrap(),
            &expected
        ));
    }
    #[test]
    fn search_waits_then_runs_once_in_background_and_follows_the_song() {
        let start = Instant::now();
        let mut cache = CoverSearch::default();
        let media = NowPlaying {
            title: "晴天".into(),
            artist: "周杰伦".into(),
            playback_type: MediaKind::Music,
            ..Default::default()
        };
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let load = |calls: &Arc<std::sync::atomic::AtomicUsize>, image: Found| {
            let calls = calls.clone();
            move |_: String, _: String, _: f64| {
                calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                image
            }
        };
        assert!(cache.fill_with(&media, start, load(&calls, None)).is_none());
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "先等系统缩略图"
        );
        cache.fill_with(&media, start + WAIT, load(&calls, None));
        cache.worker.take().unwrap().join().unwrap();
        cache.fill_with(&media, start + WAIT, load(&calls, None));
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "失败后不立即重试"
        );
        let image = Arc::new(ColorImage::new([1, 1], eframe::egui::Color32::RED));
        cache.fill_with(
            &media,
            start + WAIT + RETRY,
            load(&calls, Some(image.clone())),
        );
        cache.worker.take().unwrap().join().unwrap();
        assert!(Arc::ptr_eq(
            &cache
                .fill_with(&media, start + WAIT + RETRY, load(&calls, None))
                .unwrap(),
            &image
        ));
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
        let mut with_cover = media.clone();
        with_cover.artwork = Some(image);
        assert!(
            cache
                .fill_with(&with_cover, start, load(&calls, None))
                .is_none(),
            "播放器自己有封面时不搜"
        );
        let next = NowPlaying {
            title: "七里香".into(),
            ..media
        };
        assert!(
            cache
                .fill_with(&next, start + WAIT * 20, load(&calls, None))
                .is_none(),
            "换歌后重新等待，旧封面不沿用"
        );
    }
}
