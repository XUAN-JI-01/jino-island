use super::*;
use std::{sync::{Arc, mpsc::{self, TryRecvError}}, time::Instant};

fn current_position(sample: &NowPlaying, original: f64) -> f64 {
    if !sample.playing { return sample.position; }
    let playhead = match sample.sampled_at {
        Some(at) => sample.position + Instant::now().saturating_duration_since(at).as_secs_f64() * sample.playback_rate(),
        None => original,
    };
    if sample.duration > 0. { playhead.min(sample.duration) } else { playhead }
}

fn copy_text(to: &mut String, from: &String) {
    if to != from { to.clone_from(from); }
}

impl App {
    /// Keep transport commands on the player shown when the user clicked.
    pub fn displayed_music_source(&self) -> &str {
        &self.media.source
    }

    pub(super) fn update_media(&mut self, env: &Env, ctx: &egui::Context) {
        let sample = &env.media;
        if !self.module_on(MUSIC_PAGE) || !sample.is_music() {
            self.music_seek_ui = None;
            self.music_restart_at = None;
            self.music_volume_open = false;
            self.music_volume_quiet_until = 0.;
            self.music_volume_ui = None;
            self.ly = LyricsState::default();
            self.media = NowPlaying::default();
            self.media_anchor = Default::default();
            self.music_artwork = None;
            return;
        }
        let different_player = self.media.source != sample.source;
        let different_id = self.media.song_id.zip(sample.song_id).is_some_and(|(old, new)| old != new);
        if !different_player && !self.media.title.is_empty() && !sample.title.is_empty() {
            use super::feedback::Action;
            if self.media.playing && !sample.playing && sample.status_known() &&
                !sample.published.is_some_and(|p| p.stopped) {
                self.feedback(Action::Pause);
            }
            if let (Some(old), Some(new)) = (self.media.published, sample.published) {
                if old.shuffle == Some(false) && new.shuffle == Some(true) { self.feedback(Action::Shuffle); }
                if old.repeat == Some(false) && new.repeat == Some(true) { self.feedback(Action::Repeat); }
            }
        }
        if different_player || different_id { self.ly = LyricsState::default(); }
        if sample.published.is_none_or(|p| p.lyric_fallback.is_none())
            || !lyric_key_matches(&self.ly.key, sample)
        {
            self.ly.line_anchor = None;
            self.ly.browsing_line = None;
        } else if let Some((seconds, at)) = &mut self.ly.line_anchor {
            if sample.playing && self.media.playing {
                let rate = sample.playback_rate();
                *seconds += (self.t - *at).max(0.) * if rate.is_finite() && rate > 0. { rate } else { 1. };
            }
            *at = self.t;
        }
        if different_player || sample.volume.is_none() { self.music_volume_open = false; }
        if different_player || sample.volume.is_none() || self.t >= self.music_volume_quiet_until {
            self.music_volume_ui = sample.volume;
        }
        if sample.playing && !sample.title.trim().is_empty()
            && (!self.media.playing || different_player || different_id || self.media.title != sample.title || self.media.artist != sample.artist)
            && !self.open && !self.settings.island_lyrics && self.settings.notifications && self.settings.system_hud {
            self.alert("音乐播放",sample.title.clone(),MUSIC_PAGE,false);
        }
        let anchor = &mut self.media_anchor;
        if anchor.0 != sample.title || (anchor.1 - sample.position).abs() > 0.01 || anchor.3 != sample.playing {
            copy_text(&mut anchor.0, &sample.title);
            (anchor.1, anchor.2, anchor.3) = (sample.position, env.t, sample.playing);
        }
        let pos = current_position(sample, anchor.1);
        let NowPlaying { title, artist, album, source, song_id, playback_type, sampled_at, published, playing,
            position: _, duration, volume, artwork } = sample;
        let current = &mut self.media;
        copy_text(&mut current.source, source);
        copy_text(&mut current.title, title);
        copy_text(&mut current.artist, artist);
        copy_text(&mut current.album, album);
        (current.song_id, current.playing, current.playback_type) = (*song_id, *playing, *playback_type);
        (current.sampled_at, current.published, current.position) = (*sampled_at, *published, pos);
        (current.duration, current.volume) = (*duration, *volume);
        match artwork {
            Some(image) => {
                if self.music_artwork.as_ref().is_none_or(|(old, _)| !Arc::ptr_eq(image, old)) {
                    self.music_artwork = Some((image.clone(), ctx.load_texture("music-artwork", image.clone(), egui::TextureOptions::LINEAR)));
                }
                if current.artwork.as_ref().is_none_or(|old| !Arc::ptr_eq(image, old)) { current.artwork = Some(image.clone()); }
            }
            None => { self.music_artwork = None; current.artwork = None; }
        }
    }

    fn receive_lyrics(&mut self) {
        if let Some(rx) = &self.ly.duration_rx {
            match rx.try_recv() {
                Ok(seconds) => {
                    self.ly.recording_seconds = Some(seconds);
                    self.ly.duration_rx = None;
                }
                Err(TryRecvError::Disconnected) => self.ly.duration_rx = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        let Some(answer) = self.ly.rx.as_ref().map(|rx| rx.try_recv()) else { return; };
        let result = match answer {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(lyrics::FetchError::Unavailable(
                crate::tr!("歌词读取已中断", "The lyrics request was interrupted").into())),
            Ok(result) => result,
        };
        self.ly.rx = None;
        self.ly.loading = false;
        match result {
            Ok((value, _)) => {
                self.ly.lyrics = Some(value);
                self.ly.error = None;
                self.ly.retry_at = None;
            }
            Err(error) => {
                let transient = matches!(&error, lyrics::FetchError::InvalidResponse(_) | lyrics::FetchError::Unavailable(_));
                self.ly.retry_at = (transient && self.ly.attempts < NETWORK_RETRIES).then_some(self.t + 30.);
                self.ly.error = Some(error);
            }
        }
    }

    pub(super) fn poll_lyrics(&mut self) {
        let enabled = self.show_lyrics || self.settings.island_lyrics;
        if !enabled || self.media.title.is_empty() || !self.media.is_music() || self.music_lyrics_limited() {
            self.ly = Default::default();
            return;
        }
        let current = &self.media;
        let synced = self.ly.lyrics.as_ref().is_some_and(|v| v.synced);
        if lyric_key_matches(&self.ly.key, current) {
            let identified = !self.ly.loading && !synced && self.ly.song_id.is_none() && current.song_id.is_some();
            if identified || self.ly.retry_at.is_some_and(|deadline| deadline <= self.t) {
                let key = std::mem::take(&mut self.ly.key);
                self.start_lyrics(key, None, true);
            }
        } else {
            let change = self.ly.song.as_ref().map_or(SongChange::Different, |old| song_change(old, current));
            let key = format!("{}|{}|{:.0}", current.title, current.artist, current.duration);
            if synced && change == SongChange::Same {
                self.ly.key = key;
                self.ly.song = Some(LyricSong::of(current));
            } else {
                let keep = if change == SongChange::Different { None } else { self.ly.lyrics.take() };
                self.start_lyrics(key, keep, false);
            }
        }
        self.spawn_lyrics_job();
        self.receive_lyrics();
        self.repair_late_track_id();
    }

    // Windows can publish the recording ID after the cached lyrics.
    // Keep their scroll position, playback anchor and text intact. The
    // result is delivered only to this track's receiver, never to a seek.
    fn repair_late_track_id(&mut self){
        let Some(id)=self.media.song_id.filter(|v|*v>0) else{return;};
        if self.ly.song_id.is_some() || self.ly.loading || self.ly.pending.is_some()
            || self.ly.duration_rx.is_some() || self.music_duration_hint().is_some()
            || self.lyric_fallback().is_none() || !lyric_key_matches(&self.ly.key,&self.media)
            || !crate::smtc::is_cloud_music(&self.media.source)
            || self.ly_worker.as_ref().is_some_and(|w|!w.is_finished()){return;}
        let Some(text)=self.ly.lyrics.as_ref().filter(|l|l.synced) else{return;};
        let tail=text.lines.last().map_or(0.,|l|f64::from(l.t));
        let (title,artist)=lyric_query_fields(&self.media);
        let source=self.media.source.clone();
        let Some(job)=lyrics::DurationRepair::prepare(&source,&title,&artist,0.,Some(id)) else{return;};
        let Some(slot)=crate::resources::LYRICS.acquire() else{return;};
        let (tx,rx)=mpsc::channel();
        self.ly_worker=slot.spawn(move ||{
            if let Some(seconds)=job.resolve(&source,&title,&artist,tail){let _=tx.send(seconds);}
        });
        if self.ly_worker.is_some(){
            self.ly.duration_rx=Some(rx);
            self.ly.song_id=Some(id);
        }
    }

    pub(super) fn spawn_lyrics_job(&mut self) {
        if self.ly_worker.as_ref().is_some_and(|w| !w.is_finished()) || self.ly.pending.is_none() { return; }
        let Some(slot) = crate::resources::LYRICS.acquire() else { return; };
        let Some(query) = self.ly.pending.take() else { return; };
        let (sender, receiver) = mpsc::channel();
        let (duration_tx, duration_rx) = mpsc::channel();
        self.ly_worker = slot.spawn(move || {
            let repair = lyrics::DurationRepair::prepare(
                &query.source, &query.title, &query.artist, query.duration, query.song_id,
            );
            let answer = lyrics::fetch_for_display_with(&query.source, &query.title, &query.artist, query.duration, query.song_id, None, query.manual);
            let last = match &answer {
                Ok((text, _)) if text.recording_seconds.is_none() =>
                    Some(text.lines.last().map_or(0., |l| f64::from(l.t))),
                Err(lyrics::FetchError::NotFound) => Some(0.),
                _ => None,
            };
            // Publish the cached lines immediately. Both receivers belong to
            // this track and are dropped together on a switch.
            if sender.send(answer).is_err() { return; }
            if let Some((repair, last)) = repair.zip(last) {
                if let Some(seconds) = repair.resolve(&query.source, &query.title, &query.artist, last) {
                    let _ = duration_tx.send(seconds);
                }
            }
        });
        match &self.ly_worker {
            Some(_) => {
                self.ly.rx = Some(receiver);
                self.ly.duration_rx = Some(duration_rx);
            }
            None => { self.ly.key.clear(); self.ly.loading = false; self.ly.rx = None; }
        }
    }

    pub fn set_lyrics(&mut self, title: &str, artist: &str, duration: f64, text: lyrics::Lyrics) {
        let key = format!("{title}|{artist}|{duration:.0}");
        self.ly = LyricsState { lyrics: Some(text), key, ..Default::default() };
    }
}
