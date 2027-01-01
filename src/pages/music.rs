//! Playback controls reflect the capabilities advertised for the current track.
use super::*;
use crate::model::Skin;

const TIMELINE:(f32,f32,f32)=(40.,339.,101.);
const CONTROLS:f32=141.;
fn cover_colors(title: &str) -> (Color32, Color32) {
    const COVERS: [[u32; 2]; 5] = [
        [0xff5e62, 0xff9966],
        [0x56ccf2, 0x2f80ed],
        [0xa855f7, 0xec4899],
        [0x34d399, 0x1078c8],
        [0xfbbf24, 0xef4444],
    ];
    let key = title.bytes().fold(1469598103934665603u64, |state, b| {
        (state ^ u64::from(b)).wrapping_mul(1099511628211)
    });
    let [a, b] = COVERS[(key % COVERS.len() as u64) as usize]
        .map(|rgb| Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8));
    (a, b)
}
impl App {
    pub(crate) fn page_music(&mut self, c: &Card, _env: &Env, commands: &mut Vec<Cmd>) {
        let track = !self.media.title.is_empty();
        let lyrics = track && self.show_lyrics && !self.music_lyrics_limited();
        self.track_header(c, track, lyrics);
        if lyrics {
            self.lyric_column(c);
        }
        if !track || self.media.has_timeline() {
            self.timeline(c, track, None, commands);
        } else if let Some(estimate) = self.estimated_time() {
            self.timeline(c, true, Some(estimate), commands);
        } else {
            self.transport_readout(&c.shifted(0.,12.), commands);
        }
        self.playback_controls(c, track, commands);
        if track && !self.side() {
            self.resident_lyric_button(c);
        }
    }
    // Keep the lyric column and the seek target out of the volume flyout.
    fn music_content_right(&self, c: &Card) -> f32 {
        let open = c.ui.ctx().animate_bool_with_time(
            egui::Id::new("music-volume-open"), self.music_volume_open, 0.12,
        );
        let right = TIMELINE.0 + TIMELINE.1;
        right + (self.music_volume_bounds().left() - 8. - right) * open.clamp(0.,1.)
    }
    fn music_split(&self, c: &Card) -> f32 {
        let limit = (self.music_content_right(c) - 120.).clamp(222., 252.);
        (106. + c.text_w(&self.media.title, 13., W::Bold)).clamp(222., limit)
    }

    fn track_header(&self, c: &Card, has: bool, lyrics: bool) {
        let (y, side) = (36., 46.);
        if let Some((art, texture)) = &self.music_artwork {
            let [w, h] = art.size;
            let square = w.min(h) as f32;
            let uv = Rect::from_center_size(
                Pos2::new(0.5, 0.5),
                egui::vec2(square / w.max(1) as f32, square / h.max(1) as f32),
            );
            let rect = egui::epaint::RectShape::filled(
                c.rect(40., y, side, side),
                10. * c.s,
                Color32::WHITE,
            );
            c.painter.add(rect.with_texture(texture.id(), uv));
        } else if has {
            let (a, b) = cover_colors(&self.media.title);
            let cover = c.clipped(40., y, side, side);
            cover.vgrad(40., y, side, side, 10., a, b);
            paint::note(
                &cover,
                40. + side / 2.,
                y + side / 2.,
                side * 0.39,
                Color32::from_white_alpha(235),
            );
        } else {
            paint::note(c, 65., 56., 23., Color32::from_rgb(227, 128, 166));
        }
        if !has {
            c.centered_text(97.,47.,crate::tr!("暂无音乐", "No music playing"),14.,W::Semibold,theme::WHITE,H::Left);
            c.centered_text(97.,67.,crate::tr!("在音乐播放器中播放一首歌", "Play a song in your music app"),size::SMALL,W::Regular,theme::GRAY,H::Left);
            return;
        }
        if self.glassy() {
            c.stroke(40., y, side, side, 10., 1.2, Color32::from_white_alpha(70));
        }
        let split = if lyrics { self.music_split(c) } else { self.music_content_right(c) + 2. };
        let (x, room) = (97., split - 106.);
        let title = if self.media.artist.is_empty() {59.} else {49.};
        let artist = 70.;
        let font = (room*15./c.text_w(&self.media.title,15.,W::Bold).max(1.)).clamp(12.5,15.);
        for (s, center_y, sz, weight, ink) in [
            (&self.media.title, title, font, W::Bold, theme::WHITE),
            (
                &self.media.artist,
                artist,
                size::BODY,
                W::Regular,
                theme::GRAY,
            ),
        ] {
            c.centered_text(
                x,
                center_y,
                &c.fit(s, sz, weight, room),
                sz,
                weight,
                ink,
                H::Left,
            );
        }
    }
    fn estimated_time(&self) -> Option<(f64, f64)> {
        self.lyric_fallback()?;
        if self.waiting_for_lyric_line() {return None;}
        let elapsed = self.ly.line_anchor.map_or(self.media.position, |(t, _)| t);
        let total = self.music_duration_hint()?;
        (total.is_finite() && (0.0..total).contains(&elapsed)).then_some((elapsed, total))
    }

    fn timeline(&mut self, c: &Card, has: bool, estimate: Option<(f64,f64)>, commands: &mut Vec<Cmd>) {
        let (start, _, y) = TIMELINE;
        let width = self.music_content_right(c) - start;
        let seek = has && estimate.is_none() && self.media.can_seek();
        let length = estimate.map_or(self.media.duration, |(_, duration)| duration);
        let hit = if seek {
            crate::visual::press_light::content(c.hit_drag(start - 4., y - 7., width + 8., 14., "m-seek"))
        } else {
            c.ui.interact(
                c.rect(start - 4., y - 7., width + 8., 14.)
                    .intersect(c.painter.clip_rect()),
                egui::Id::new(("m-time", c.live)),
                egui::Sense::hover(),
            )
        };
        let user_value =
            if seek && (hit.is_pointer_button_down_on() || hit.clicked() || hit.drag_stopped()) {
                hit.interact_pointer_pos()
                    .or_else(|| c.ui.ctx().input(|i| i.pointer.interact_pos()))
                    .map(|p| f64::from(((c.to_local(p).x - start) / width).clamp(0., 1.)) * length)
            } else {
                None
            };
        let playhead = estimate.map(|(elapsed, _)| elapsed).or(user_value)
            .or_else(|| {
                self.music_seek_ui
                    .as_ref()
                    .filter(|(_, name)| name == &self.media.title)
                    .map(|(seconds, _)| *seconds)
            })
            .unwrap_or_else(|| {
                self.music_restart_at
                    .map(|at| (self.t - at).max(0.))
                    .filter(|&elapsed| elapsed < 1.5 && self.media.position > elapsed + 1.)
                    .unwrap_or(self.media.position)
            });
        let fraction = if length > 0. {
            (playhead / length).clamp(0., 1.) as f32
        } else {
            0.
        };
        let x = start + width * fraction;
        let (base,font,right)=(y+14.,11.,start+width);
        let color = if has {
            theme::WHITE
        } else {
            Color32::from_rgb(78, 78, 82)
        };
        c.centered_text(start, base, &mmss(playhead), font, W::Regular, color, H::Left);
        let rest = if estimate.is_some() {
            mmss(length)
        } else if has && length <= 0. {
            "--:--".into()
        } else {
            format!("-{}", mmss(length - playhead))
        };
        c.centered_text(right, base, &rest, font, W::Regular, color, H::Right);
        if estimate.is_some() {
            let label = if self.ly.line_anchor.is_some() {
                crate::tr!("手动对齐 · 估算", "Aligned · Estimated")
            } else {
                crate::tr!("估算", "Estimated")
            };
            c.centered_text(start + width * 0.5, base, label, 10., W::Regular, theme::GRAY, H::Center);
            hit.clone().on_hover_text(crate::tr!(
                "右侧为总时长。当前进度为估算，可点击当前歌词校准。",
                "Total duration is on the right. Click the current lyric to align the estimated position."
            ));
        }
        let glass = self.glassy();
        let gpu = c.live && self.glass_controls_ready();
        #[cfg(all(windows, feature = "sdk-material"))]
        if has && length > 0. && estimate.is_none() {
            if gpu {
                c.material_control(
                    &hit,
                    c.rect(x - 9., y - 7., 18., 14.),
                    7.,
                    ControlRole::Seek,
                );
            } else if !glass {
                c.material_circle_with_role(&hit, x, y, 4.5, ControlRole::Seek);
            }
        }
        let hover = if seek { c.hover_t(&hit).0 } else { 0. };
        let height = 4.0 + 1.5 * hover;
        let top = y - height / 2.;
        if glass && has {
            paint::glass_groove(c, start, top, width, height);
        } else {
            c.fill(
                start,
                top,
                width,
                height,
                height / 2.,
                if has {
                    Color32::from_gray(90)
                } else {
                    theme::TRACK
                },
            );
        }
        if !glass && self.effective_skin() == Skin::Fluid {
            let heat = if hit.is_pointer_button_down_on() {
                1.
            } else if self.media.playing {
                0.62
            } else {
                0.45
            };
            if has && fraction > 0. {
                c.fill(
                    start,
                    top,
                    width * fraction,
                    height,
                    height / 2.,
                    self.fluid.tint_color(0.78),
                );
                paint::chase(c, start, x, y, height, self.fluid.tint_color(0.30), heat);
            }
            if c.live {
                let local = c.pos(x, y) - self.fluid_origin;
                self.fluid
                    .set_seek((has && fraction > 0.).then_some((local.x, local.y)), heat);
            }
        } else {
            if fraction > 0. {
                c.fill(
                    start,
                    top,
                    (width * fraction).max(height),
                    height,
                    height / 2.,
                    if estimate.is_some(){theme::GRAY}else{crate::settings_theme::action(c.ui.ctx())},
                );
                if estimate.is_none() && length>0. && has {
                    c.circle(x,y,5.,Color32::from_black_alpha(95));
                    c.circle(x,y,3.8+hover*0.7,theme::WHITE);
                }
            }
            if !gpu && hover > 0.01 {
                c.faded(hover).circle(x, y, 4.5, theme::WHITE);
            }
        }
        if glass && has && length>0. && estimate.is_none(){
            c.ring_centered(x,y,4.8,1.2,Color32::from_black_alpha(164));
            c.circle(x,y,3.7+hover*0.5,Color32::WHITE);
        }
        if let Some(seconds) = user_value.filter(|_| hit.clicked() || hit.drag_stopped()) {
            self.music_seek_ui = Some((seconds, self.media.title.clone()));
            self.music_seek_quiet_until = self.t + 2.5;
            commands.push(Cmd::Media(Transport::Seek(seconds)));
        }
    }
    fn transport_readout(&self, c: &Card, commands: &mut Vec<Cmd>) {
        let np = &self.media;
        let compatibility = self.lyric_fallback().is_some() || np.published.is_some_and(|p| p.window_controls);
        if compatibility {
            let synced = self.show_lyrics && self.ly.lyrics.as_ref().is_some_and(|l| l.synced);
            let start = TIMELINE.0;
            let width = self.music_content_right(c) - start;
            let base = TIMELINE.2 + 14. - 12.;
            c.fill(start, TIMELINE.2 - 12. - 1.75, width, 3.5, 1.75, theme::TRACK);
            let total = self.music_duration_hint();
            let waiting = self.waiting_for_lyric_line();
            let hint = if waiting && synced {
                crate::tr!("点当前歌词对齐", "Click a lyric to align")
            } else if waiting {
                crate::tr!("未收到播放位置", "Waiting for position")
            } else if synced && total.is_none() {
                crate::tr!("估算 · 点歌词校准", "Estimated · Align lyrics")
            } else {
                crate::tr!("等待播放时间", "Waiting for timing")
            };
            let elapsed = self.ly.line_anchor.map_or(np.position, |(t, _)| t);
            let position = if !waiting && self.lyric_fallback().is_some()
                && total.is_none() && elapsed.is_finite() && elapsed >= 0. {
                format!("≈{}", mmss(elapsed))
            } else { "--:--".to_owned() };
            let length = total.map_or_else(|| "--:--".to_owned(), mmss);
            let gutter = c.text_w(&position, 11., W::Regular).max(c.text_w(&length, 11., W::Regular)) + 8.;
            let middle = c.fit(hint, 10., W::Regular, (width - 2. * gutter).max(0.));
            c.centered_text(start, base, &position, 11., W::Regular, theme::GRAY, H::Left);
            c.centered_text(start + width * 0.5, base, &middle, 10., W::Regular, theme::GRAY, H::Center);
            c.centered_text(start + width, base, &length, 11., W::Regular, theme::WHITE, H::Right);
            if c.content_hit(start, 78., width, 33., "current-music-player")
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(crate::tr!("打开网易云音乐，查看播放器进度", "Open CloudMusic to check playback"))
                .clicked()
            {
                commands.push(Cmd::OpenMusicPlayer(np.source.clone()));
            }
            return;
        }
        let status = match (
            np.status_known(),
            np.playing,
            np.published.is_some_and(|p| p.stopped),
        ) {
            (false, _, _) => crate::tr!("播放状态未提供", "Playback status unavailable"),
            (_, true, _) => crate::tr!("正在播放", "Playing"),
            (_, _, true) => crate::tr!("已停止", "Stopped"),
            _ => crate::tr!("已暂停", "Paused"),
        };
        c.text(44., 95., status, 10.5, W::Semibold, theme::WHITE, H::Left);
        c.text(
            375.,
            95.,
            crate::tr!("播放器未提供进度", "Timeline unavailable"),
            10.5,
            W::Regular,
            theme::GRAY,
            H::Right,
        );
        if let Some(player) = crate::smtc::player_label(&np.source) {
            c.centered_text(
                210.,
                91.,
                &format!("{player} ›"),
                11.,
                W::Semibold,
                theme::WHITE,
                H::Center,
            );
            if c.content_hit(162., 78., 96., 26., "current-music-player")
                .on_hover_text(crate::tr!("打开播放器", "Open player"))
                .clicked()
            {
                commands.push(Cmd::OpenMusicPlayer(np.source.clone()));
            }
        }
    }
    fn playback_controls(&mut self, c: &Card, has: bool, commands: &mut Vec<Cmd>) {
        // Keep the card and the collapsed lyric switch independent.
        let cover=c.hit(40.,36.,46.,46.,"m-lyr").on_hover_cursor(egui::CursorIcon::PointingHand);
        let mut toggle=cover.on_hover_text(if self.show_lyrics{crate::tr!("隐藏卡片歌词","Hide card lyrics")}else{crate::tr!("显示卡片歌词","Show card lyrics")}).clicked();
        if has && !self.show_lyrics && !self.music_lyrics_limited(){
           toggle|=c.card_action(crate::paint::island_frame::END-55.,55.,"m-lyric-on",crate::tr!("显示歌词","Show lyrics"),true,false);
        }
        if has && toggle {
           self.show_lyrics=!self.show_lyrics;
           self.settings.lyrics_enabled=self.show_lyrics;
           self.settings.save();
        }
        let glass = self.glassy();
        let gpu = c.live && self.glass_controls_ready();
        let capabilities = self.media.published;
        let playing = c.ui.ctx().animate_bool_with_time(
            egui::Id::new("np-playing"),
            self.media.playing,
            0.22,
        );
        let quiet = Color32::from_rgb(118, 118, 122);
        let mid = crate::paint::island_frame::MID;
        let step = 48.;
        for (control, x, width, id, enabled) in [
            (
                1,
                mid - step,
                30.,
                "m-prev",
                has && capabilities.is_none_or(|p| p.previous || p.window_controls),
            ),
            (
                2,
                mid,
                30.,
                "m-play",
                has && capabilities.is_none_or(|p| p.toggle || p.window_controls),
            ),
            (
                3,
                mid + step,
                30.,
                "m-next",
                has && capabilities.is_none_or(|p| p.next || p.window_controls),
            ),
            (
                4,
                367.,
                26.,
                "m-volume",
                has && self.music_volume_ui.is_some(),
            ),
        ] {
            let hit = c.hit(x - width / 2., CONTROLS-14., width, 28., id);
            let (hover, press) = c.hover_t(&hit);
            let radius = if glass { 11.5 } else { 12.5 };
            let lens = enabled || (glass && has);
            #[cfg(all(windows, feature = "sdk-material"))]
            if lens && (!glass || gpu) {
                let role = [
                    ControlRole::Lyric,
                    ControlRole::Prev,
                    ControlRole::Play,
                    ControlRole::Next,
                    ControlRole::Volume,
                ][control];
                c.material_circle_with_role(&hit, x, CONTROLS, radius, role);
            }
            let button = c.scaled(
                x,
                CONTROLS,
                if glass {
                    self.glass_control_scale(&hit, press)
                } else {
                    1. - 0.1 * press
                },
            );
            if lens && glass && !gpu {
                paint::glass_disc(&button, x, CONTROLS, radius, 0.16 + 0.74 * hover);
            } else if has && hover > 0.01 {
                let marker = gpu.then(|| paint::chrome_mark(c));
                c.faded(hover).circle(
                    x,
                    CONTROLS,
                    radius,
                    Color32::from_white_alpha(if gpu { 14 } else { 20 }),
                );
                if let Some(start) = marker {
                    paint::chrome_since(c, start);
                }
            }
            let ink = if enabled && control==2 && !glass {
                button.circle(x,CONTROLS,14.,crate::settings_theme::action(c.ui.ctx()));
                crate::settings_theme::on_accent(c.ui.ctx())
            } else if !enabled {
                quiet
            } else if control == 2 || hit.hovered() || hit.has_focus() {
                theme::WHITE
            } else {
                paint::alpha(theme::WHITE, 0.8)
            };
            let button=button.scaled(x,CONTROLS, (radius-4.)/9.);
            match control {
                1 | 3 => {
                    paint::skip(&button, x, CONTROLS, if control == 1 { -1. } else { 1. }, ink);
                    if enabled && hit.clicked() {
                        self.music_restart_at = Some(self.t);
                        self.music_seek_ui = None;
                        commands.push(Cmd::Media(if control == 1 {
                            Transport::Prev
                        } else {
                            Transport::Next
                        }));
                    }
                }
                2 => {
                    paint::play_pause(
                        &button,
                        x,
                        CONTROLS,
                        if glass { 12.5 } else { 15. },
                        playing,
                        ink,
                    );
                    if enabled && hit.clicked() {
                        commands.push(Cmd::Media(Transport::Toggle));
                    }
                }
                _ => {
                    let supplied = self.music_volume_ui;
                    let (vol, muted) = supplied.unwrap_or((0, false));
                    paint::speaker(
                        &button,
                        x,
                        CONTROLS,
                        muted,
                        if supplied.is_none() {
                            theme::GRAY
                        } else if has {
                            theme::WHITE
                        } else {
                            quiet
                        },
                    );
                    if hit.hovered() {
                        let tip = if supplied.is_some() {
                            crate::tr!("音乐应用音量 {vol}%{mute} · 点击展开 · 滚轮调节","Music volume {vol}%{mute} · Click for controls · Scroll to adjust";mute=if muted{crate::tr!("（已静音）"," (muted)")}else{""})
                        } else {
                            crate::tr!("暂无可调节的音乐音频会话", "No music session to adjust")
                                .into()
                        };
                        hit.clone().on_hover_text(tip);
                    }
                    if enabled && c.live {
                        if hit.clicked() {
                            self.music_volume_open = !self.music_volume_open;
                        }
                        if hit.hovered() {
                            if let Some(next) = wheel_volume(c, vol) {
                                self.commit_volume(Transport::SetVolume(next), commands);
                            }
                        }
                    }
                }
            }
        }
    }
    fn resident_lyric_button(&mut self, c: &Card) {
        let on = self.settings.island_lyrics;
        let gpu = c.live && self.glass_controls_ready();
        let surface = if on { 39 } else { 22 };
        let (button, chip) = paint::material_capsule(
            c,
            40.,
            130.,
            75.,
            22.,
            "m-island-lyrics",
            Color32::from_gray(surface),
            Color32::from_gray(47),
            self.glassy().then_some((
                gpu,
                if on { 0.62 } else { 0.10 },
                if on { 0.3 } else { 0.5 },
            )),
            #[cfg(all(windows, feature = "sdk-material"))]
            ControlRole::IslandLyrics,
        );
        if gpu && on {
            let first = paint::chrome_mark(c);
            chip.fill(40., 130., 75., 22., 10., Color32::from_white_alpha(24));
            paint::chrome_since(c, first);
        }
        chip.centered_text(
            77.5,
            141.,
            crate::tr!("灵动岛歌词", "Island lyrics"),
            10.,
            W::Semibold,
            if on { theme::WHITE } else { theme::GRAY },
            H::Center,
        );
        if button
            .on_hover_text(if on {
                crate::tr!("隐藏灵动胶囊歌词", "Hide capsule lyrics")
            } else {
                crate::tr!("显示灵动胶囊歌词", "Show capsule lyrics")
            })
            .clicked()
        {
            self.settings.island_lyrics = !on;
            self.settings.save();
        }
    }
    fn lyric_column(&mut self, c: &Card) {
        let right = self.music_content_right(c);
        let left = self.music_split(c);
        let width = right - left;
        let face = c.clipped(left, 30., width, 62.);
        let Some(lyrics) = self.ly.lyrics.as_ref() else {
            let status = if self.ly.loading {
                crate::tr!("正在查找歌词…", "Finding lyrics…")
            } else {
                self.ly
                    .error
                    .as_ref()
                    .map_or(crate::tr!("暂无歌词", "No lyrics"), |x| x.label())
            };
            let x=left+width*0.5;
            let failed=self.ly.error.is_some();
            face.centered_text(x,if failed {51.} else {61.},&face.fit(status,10.5,W::Regular,width-8.),10.5,W::Regular,theme::GRAY,H::Center);
            if failed {
                face.centered_text(x,72.,crate::tr!("点击重试","Click to retry"),10.,W::Semibold,theme::CYAN,H::Center);
                if c.content_hit(left, 30., width, 62., "lyrics-retry")
                    .on_hover_text(crate::tr!("重新查询当前歌曲的歌词", "Look up lyrics again"))
                    .clicked()
                {
                    self.ly.key.clear();
                    self.ly.manual_retry = true;
                }
            }
            return;
        };
        let active = if lyrics.synced {
            lyrics.index_at(self.lyric_position())
        } else {
            Some(0)
        };
        let align = lyrics.synced && self.lyric_fallback().is_some();
        let preview = self.ly.browsing_line.filter(|(_, until)| *until > self.t && align);
        let target = preview.map(|(i, _)| i).or(active).unwrap_or(0) as f32;
        let animator = egui::Id::new("music-lyrics-scroll");
        let ctx = c.ui.ctx();
        if !std::mem::replace(&mut self.ly.scroll_animation_started, true) {
            ctx.animate_value_with_time(animator, target, 0.);
        }
        let position = ctx.animate_value_with_time(animator, target, 0.3);
        let first = (position.floor() as usize).saturating_sub(2);

        for (i, line) in lyrics.lines.iter().enumerate().skip(first).take(6) {
            let distance = i as f32 - position;
            if distance.abs() >= 1.5 {
                continue;
            }
            let selected = Some(i) == active && !(align && self.waiting_for_lyric_line());
            let (size, weight, ink) = if selected {
                (12., W::Semibold, theme::WHITE)
            } else {
                (10.5, W::Regular, theme::GRAY)
            };
            let row = face.faded((1. - 0.34 * distance.abs()).clamp(0., 1.));
            let y=61.+20.*distance;
            if selected {
                let elapsed=self.lyric_position()-line.t;
                let duration=lyrics.lines.get(i+1).map(|next|next.t-line.t).filter(|d|*d>0.);
                let current=crate::resident_lyric::Line::layout(c.ui.ctx(),&line.text,ink,elapsed,duration);
                current.paint(&row.shifted(0.,y-9.),left,right,18.,crate::bar_layout::animations_enabled());
            } else {
                let fitted=row.fit(&line.text,size,weight,width-3.);
                row.centered_text(left+width/2.,y,&fitted,size,weight,ink,H::Center);
            }
            if align && !line.text.trim().is_empty() {
                let top = (y-10.).max(30.);
                let bottom = (y+10.).min(92.);
                if bottom > top && c.content_hit(left, top, width, bottom-top, ("lyrics-align", i))
                    .on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                {
                    self.ly.line_anchor = Some((line.t as f64 + self.settings.lyric_delay_ms as f64 / 1000., self.t));
                    self.ly.browsing_line = None;
                }
            }
        }
        if !lyrics.synced {
            face.text(
                left + 3.,
                25.,
                crate::tr!("文本歌词", "Unsynced lyrics"),
                8.,
                W::Regular,
                theme::GRAY,
                H::Left,
            );
        }
    }
    fn commit_volume(&mut self, command: Transport, commands: &mut Vec<Cmd>) {
        let Some(current) = self.music_volume_ui else {
            return;
        };
        let desired = match command {
            Transport::SetVolume(value) => (value, false),
            Transport::SetMute(mute) => (current.0, mute),
            _ => return,
        };
        if desired != current {
            self.music_volume_ui = Some(desired);
            self.music_volume_quiet_until = self.t + 0.9;
            commands.push(Cmd::MusicVolume(command, self.media.source.clone()));
        }
    }
    pub(crate) fn music_volume_bounds(&self) -> Rect {
        MUSIC_VOLUME_RECT.translate(egui::vec2(-16. * self.hold_slot, 18.))
    }
    pub(crate) fn draw_music_volume(&mut self, c: &Card, commands: &mut Vec<Cmd>) {
        let bounds = self.music_volume_bounds();
        let panel = c.rect(bounds.left(), bounds.top(), bounds.width(), bounds.height());
        let trigger = c.rect(354., CONTROLS-14., 26., 28.);
        let ctx = c.ui.ctx();
        if self.music_volume_open
            && ctx.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !panel.contains(p) && !trigger.contains(p))
            })
        {
            self.music_volume_open = false;
        }
        let visibility = ctx.animate_bool_with_time(
            egui::Id::new("music-volume-open"),
            self.music_volume_open,
            0.12,
        );
        let Some((vol, muted)) = self.music_volume_ui else {
            return;
        };
        if visibility < 0.01 {
            return;
        }
        let face = c
            .shifted(bounds.left() - 345., bounds.top() - 6.)
            .faded(visibility);
        let face = if self.music_volume_open {
            face
        } else {
            face.ghost()
        };
        let glass = self.glassy();
        face.hit(345., 6., 44., 98., "m-volume-surface");
        if glass {
            for _ in 0..4 {
                face.fill(345., 6., 44., 98., 12., Color32::from_gray(26));
            }
            paint::glass_chip(&face, 345., 6., 44., 98., 12., 0.);
        } else {
            face.fill(345., 6., 44., 98., 12., Color32::from_gray(36));
            face.stroke(345., 6., 44., 98., 12., 1., Color32::from_gray(60));
        }
        let track = face.hit_drag(351., 27., 32., 54., "m-volume-track");
        let mute = face
            .hit(353., 82., 28., 20., "m-volume-mute")
            .on_hover_text(if muted {
                crate::tr!("恢复音乐音量", "Unmute music")
            } else {
                crate::tr!(
                    "静音音乐，保留当前音量",
                    "Mute music and keep the volume level"
                )
            });
        let (hover, press) = face.hover_t(&mute);
        if face.live {
            let action = if mute.clicked() {
                Some(Transport::SetMute(!muted))
            } else if track.clicked() || track.dragged() || track.is_pointer_button_down_on() {
                track.interact_pointer_pos().map(|p| {
                    Transport::SetVolume(
                        ((75. - face.to_local(p).y) * 100. / 43.)
                            .round()
                            .clamp(0., 100.) as u32,
                    )
                })
            } else if ctx.pointer_hover_pos().is_some_and(|p| panel.contains(p)) {
                wheel_volume(c, vol).map(Transport::SetVolume)
            } else {
                None
            };
            if let Some(command) = action {
                self.commit_volume(command, commands);
            }
        }
        let (vol, muted) = self.music_volume_ui.unwrap_or((vol, muted));
        let ink = if muted { theme::GRAY } else { theme::WHITE };
        face.centered_text(
            367.,
            20.,
            &format!("{vol}%"),
            10.5,
            W::Semibold,
            ink,
            H::Center,
        );
        face.fill(
            364.5,
            32.,
            5.,
            43.,
            2.5,
            if glass {
                Color32::from_black_alpha(66)
            } else {
                Color32::from_gray(68)
            },
        );
        let head = 75. - 0.43 * vol as f32;
        if vol > 0 {
            face.fill(364.5, head, 5., (75. - head).max(2.5), 2.5, ink);
        }
        crate::visual::emission::narrow(&face,track.id,face.rect(357.,32.,20.,43.),
            true,vol as f32/100.,vol as f32/100.,false);
        face.circle(367., head, if track.dragged() { 5.5 } else { 4.5 }, ink);
        if glass {
            paint::glass_chip(&face, 353., 82., 28., 20., 6., 0.12 + 0.6 * hover);
        } else {
            face.fill(
                353.,
                82.,
                28.,
                20.,
                6.,
                mix(theme::BTN, theme::BTN_HOVER, if muted { 1. } else { hover }),
            );
        }
        let label = if muted {
            crate::tr!("恢复", "Unmute")
        } else {
            crate::tr!("静音", "Mute")
        };
        face.scaled(367., 92., 1. - 0.06 * press).centered_text(
            367.,
            92.,
            label,
            9.5 * (24. / face.text_w(label, 9.5, W::Semibold)).min(1.),
            W::Semibold,
            theme::WHITE,
            H::Center,
        );
    }
}
fn wheel_volume(c: &Card, current: u32) -> Option<u32> {
    let delta = c.ui.ctx().input(|i| i.raw_scroll_delta.y);
    (delta.abs() > 0.5).then(|| ((current as f32 + delta / 30.).round().clamp(0., 100.)) as u32)
}
