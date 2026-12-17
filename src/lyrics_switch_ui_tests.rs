//! 换歌与歌曲信息补全时的歌词状态：不串歌、不闪烁、不叠加网络线程。
use super::*;
use crate::smtc::NowPlaying;

fn song(source:&str,title:&str,artist:&str,duration:f64)->NowPlaying{
    // 播放器上报为音乐：歌手暂时为空时仍按歌曲处理（与真实客户端一致）。
    NowPlaying{source:source.into(),title:title.into(),artist:artist.into(),duration,playing:true,position:7.0,
        playback_type:crate::smtc::MediaKind::Music,..Default::default()}
}

fn lyrics_on(h:&mut H){h.app.opts.fetch_lyrics=true;h.app.settings.island_lyrics=true;h.app.show_lyrics=true;}

/// 用一个阻塞中的假线程占住网络名额：排队的查询不会真的联网。
fn busy(h:&mut H)->(std::sync::mpsc::Sender<()>,std::thread::ThreadId){
    let (release,wait)=std::sync::mpsc::channel::<()>();
    let worker=std::thread::spawn(move||{let _=wait.recv();});
    let id=worker.thread().id();h.app.ly_worker=Some(worker);(release,id)
}

fn finish(h:&mut H,release:std::sync::mpsc::Sender<()>){
    release.send(()).unwrap();h.app.ly_worker.take().unwrap().join().unwrap();
}

#[test]
fn published_metadata_survives_losing_and_regaining_the_windows_timeline() {
    use crate::smtc::Published;
    let _guard=ENV_LOCK.lock().unwrap_or_else(|err|err.into_inner());
    for source in ["KuGou.exe","cloudmusic.exe","KwMusic.exe","汽水音乐","bodian_pc.exe"] {
        let mut h=H::new();
        lyrics_on(&mut h);
        let (release,_)=busy(&mut h);
        let mut track=song(source,"保留这首歌","歌手",0.0);
        track.position=0.0;
        track.published=Some(Published{status:true,toggle:true,rate:1.0,..Default::default()});
        h.app.show_page(0);
        showing(&mut h,&track,"[00:01]测试歌词");
        h.hover(H::local(180.0,48.0),1.0);
        let visible=|h:&H,needle:&str|h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==needle));
        assert!(visible(&h,"保留这首歌") && visible(&h,"正在播放") && visible(&h,"播放器未提供进度"),"{source}");
        h.click_card_control("current-music-player");
        assert!(h.cmds.iter().any(|action|matches!(action,crate::app::Cmd::OpenMusicPlayer(target) if target==source)));
        assert!(h.app.island_lyric().is_none() && h.app.ly.pending.is_none());
        let slider=egui::Id::new(("card-drag",true,"m-seek"));
        assert!(h.ctx.read_response(slider).is_none());
        track.position=7.0;track.duration=120.0;track.sampled_at=Some(std::time::Instant::now());
        track.published.as_mut().unwrap().timeline=true;
        showing(&mut h,&track,"[00:01]测试歌词");
        assert_eq!(h.app.island_lyric().map(|(_,line)|line),Some("测试歌词"));
        assert!(h.ctx.read_response(slider).is_none(),"a read-only clock cannot seek");
        track.published.as_mut().unwrap().seek=true;
        h.media=track.clone();h.frame(vec![]);
        assert!(h.ctx.read_response(slider).is_some(),"{source} should enable its published seek action");
        track.published=Some(Published::default());
        track.playing=false;track.sampled_at=None;track.duration=0.0;track.position=0.0;
        h.media=track;h.frame(vec![]);h.frame(vec![]);
        assert!(visible(&h,"播放状态未提供") && visible(&h,"保留这首歌"));
        assert!(h.app.island_lyric().is_none() && h.ctx.read_response(slider).is_none());
        finish(&mut h,release);
    }
}

/// 模拟当前歌曲已查到同步歌词。
fn showing(h:&mut H,media:&NowPlaying,lrc:&str){
    h.media=media.clone();h.frame(vec![]);
    h.app.ly=crate::app::LyricsState{
        key:format!("{}|{}|{:.0}",media.title,media.artist,media.duration),
        song:Some(crate::app::LyricSong{source:media.source.clone(),title:media.title.clone(),artist:media.artist.clone(),duration:media.duration,song_id:media.song_id}),
        lyrics:Some(crate::lyrics::parse_lrc(lrc)),..Default::default()
    };
    h.frame(vec![]);
}


#[test]
fn switching_songs_clears_old_lyrics_immediately_even_while_a_request_is_running(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());let mut h=H::new();lyrics_on(&mut h);
    let (release,id)=busy(&mut h);
    showing(&mut h,&song("QQMusic.exe","旧歌","歌手",200.0),"[00:01]旧歌词\n[00:05]第二句");
    assert_eq!(h.app.island_lyric().map(|(_,line)|line),Some("第二句"));
    let (late,rx)=std::sync::mpsc::channel();h.app.ly.rx=Some(rx);
    h.media=song("QQMusic.exe","新歌","歌手",180.0);h.frame(vec![]);
    assert!(h.app.ly.lyrics.is_none(),"换歌后不能继续显示上一首的歌词");
    assert!(h.app.island_lyric().is_none());
    assert!(h.app.ly.loading,"新歌应立即显示查找状态，不等旧请求结束");
    assert!(h.app.ly.key.starts_with("新歌|"));
    assert!(late.send(Ok((crate::lyrics::parse_lrc("[00:01]迟到的旧歌词"),false))).is_err(),"上一首迟到的结果必须丢弃");
    assert!(h.app.ly.pending.is_some() && h.app.ly.rx.is_none(),"在线查询排队，等旧请求结束");
    assert_eq!(h.app.ly_worker.as_ref().unwrap().thread().id(),id,"旧请求未结束时不得另开取词线程");
    finish(&mut h,release);
}

#[test]
fn filled_in_duration_keeps_synced_lyrics_without_a_new_lookup(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());let mut h=H::new();lyrics_on(&mut h);
    let (release,_)=busy(&mut h);
    let mut media=song("QQMusic.exe","晴天","周杰伦",0.0);
    showing(&mut h,&media,"[00:01]故事的小黄花\n[00:05]从出生那年就飘着");
    media.duration=269.0;h.media=media.clone();h.frame(vec![]);
    assert_eq!(h.app.ly.key,"晴天|周杰伦|269");
    assert_eq!(h.app.ly.lyrics.as_ref().unwrap().lines[1].text,"从出生那年就飘着","补全时长不能清空歌词");
    assert!(!h.app.ly.loading && h.app.ly.pending.is_none(),"已有同步歌词时补全时长不再查询");
    assert_eq!(h.app.island_lyric().map(|(_,line)|line),Some("从出生那年就飘着"));
    // 歌手从空补全、写法变化同样视为同一首。
    let mut blank=song("QQMusic.exe","晴天","",269.0);showing(&mut h,&blank,"[00:05]从出生那年就飘着");
    blank.artist="周杰伦".into();h.media=blank;h.frame(vec![]);
    assert!(h.app.ly.lyrics.is_some() && h.app.ly.pending.is_none());
    finish(&mut h,release);
}

#[test]
fn completed_artist_credits_requery_but_keep_showing_current_lyrics(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());let mut h=H::new();lyrics_on(&mut h);
    let (release,_)=busy(&mut h);
    let mut media=song("QQMusic.exe","有点甜","汪苏泷",230.0);
    showing(&mut h,&media,"[00:01]第一句\n[00:05]我的心");
    media.artist="汪苏泷、BY2".into();h.media=media;h.frame(vec![]);
    assert_eq!(h.app.ly.lyrics.as_ref().unwrap().lines[1].text,"我的心","查询期间继续显示已有歌词");
    assert!(!h.app.ly.loading,"已有歌词时不闪查找状态");
    assert!(h.app.ly.pending.is_some(),"署名补全后按完整署名重新查询");
    assert_eq!(h.app.island_lyric().map(|(_,line)|line),Some("我的心"));
    finish(&mut h,release);
}

#[test]
fn same_title_with_other_version_or_artist_is_a_different_song(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for next in [song("QQMusic.exe","Track","甲",300.0),song("QQMusic.exe","Track","丙",240.0),song("QQMusic.exe","Track (Live)","甲",240.0)] {
        let mut h=H::new();lyrics_on(&mut h);let (release,_)=busy(&mut h);
        showing(&mut h,&song("QQMusic.exe","Track","甲",240.0),"[00:01]原版歌词");
        h.media=next.clone();h.frame(vec![]);
        assert!(h.app.ly.lyrics.is_none(),"{} - {}（{} 秒）不能沿用原版歌词",next.title,next.artist,next.duration);
        finish(&mut h,release);
    }
}









#[test]
fn artist_filled_in_later_requeries_lyrics_with_the_full_credit(){
    // 波点：换歌后本机歌曲库约 30 秒才写入，先只有歌名，随后补上歌手和歌曲 ID。
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());let mut h=H::new();lyrics_on(&mut h);
    let (release,_)=busy(&mut h);
    let bare=song("bodian_pc.exe","微风细雨","",229.3);
    h.media=bare.clone();h.frame(vec![]);
    let first=h.app.ly.pending.is_some().then(||h.app.ly.song.as_ref().map(|song|(song.title.clone(),song.artist.clone()))).flatten();
    println!("只有歌名时排队的查询：{first:?}，key={}",h.app.ly.key);
    let mut full=bare.clone();full.artist="邓丽君".into();full.song_id=Some(27148558);
    h.media=full;h.frame(vec![]);
    let second=h.app.ly.pending.is_some().then(||h.app.ly.song.as_ref().map(|song|(song.title.clone(),song.artist.clone()))).flatten();
    println!("补上歌手后排队的查询：{second:?}，key={}",h.app.ly.key);
    assert_eq!(second,Some(("微风细雨".into(),"邓丽君".into())),"补上歌手后要按完整署名重新查询");
    finish(&mut h,release);
}


#[test]
fn cloud_duration_without_playhead_survives_then_switches_cleanly() {
    use crate::smtc::{LyricFallback, Published};
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    lyrics_on(&mut h);
    let (release, _) = busy(&mut h);
    let mut m = song("cloudmusic.exe", "沿途的风", "演示音乐", 0.);
    m.position = 0.;
    m.published = Some(Published {
        status: true, rate: 1., seek: true,
        lyric_fallback: Some(LyricFallback::AwaitingLine),
        ..Default::default()
    });
    h.app.show_page(crate::app::MUSIC_PAGE);
    showing(&mut h, &m, "[00:01]测试第一句\n[00:12]测试第二句");
    let (tx, rx) = std::sync::mpsc::channel();
    h.app.ly.duration_rx = Some(rx);
    tx.send(184.5).unwrap();
    let visible = |h: &H, text: &str| h.shapes.iter().any(|s|
        matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == text));
    let seek_id = egui::Id::new(("card-drag", true, "m-seek"));
    for index in 0..2 {
        if index == 1 {
            h.media.published.as_mut().unwrap().lyric_fallback = Some(LyricFallback::Estimated);
            h.media.position = 14.;
        }
        h.hover(H::local(170., 70.), 0.8);
        assert!(visible(&h, "03:04"), "total should be visible even without a position");
        assert_eq!(visible(&h, "--:--"), index == 0);
        assert_eq!(visible(&h, "估算"), index == 1);
        assert!(!h.app.media.can_seek() && h.ctx.read_response(seek_id).is_none());
        assert_eq!(h.app.media.duration, 0.);
    }
    h.media.duration = 200.;
    h.frame(vec![]);
    assert_eq!(h.app.music_duration_hint(), Some(200.));
    let (late, rx) = std::sync::mpsc::channel();
    h.app.ly.duration_rx = Some(rx);
    h.media.title = "另一首歌".into();
    h.media.duration = 0.;
    h.frame(vec![]);
    assert!(late.send(299.).is_err());
    assert_eq!(h.app.music_duration_hint(), None);
    assert!(!visible(&h, "03:04"));
    finish(&mut h, release);
}

#[test]
#[ignore = "Render synthetic CloudMusic timeline states from the first texture upload"]
fn cloud_runtime_gallery() {
    use crate::smtc::{LyricFallback, Published};
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = std::path::PathBuf::from(std::env::var_os("CAPSULE_DESK_SHOTS").unwrap());
    for (timing, name) in [(LyricFallback::AwaitingLine, "duration-only"), (LyricFallback::Estimated, "duration-estimated")] {
        let mut h = H::new();
        h.app.opts.fetch_lyrics = false;
        h.app.show_lyrics = true;
        h.app.settings.visible_pages.fill(true);
        h.app.settings.skin = crate::model::Skin::Classic;
        h.media = song("cloudmusic.exe", "沿途的风", "演示音乐", 0.);
        h.media.position = if timing == LyricFallback::Estimated { 66. } else { 0. };
        h.media.volume = Some((62, false));
        h.media.published = Some(Published {
            status: true, rate: 1., window_controls: true,
            lyric_fallback: Some(timing), ..Default::default()
        });
        h.app.media.clone_from(&h.media);
        let mut text = crate::lyrics::parse_lrc("[00:50]月色落在山脊上\n[01:00]小岛在晚风里摇晃\n[01:15]等远处的第一盏灯亮");
        text.recording_seconds = Some(184.5);
        h.app.set_lyrics(&h.media.title, &h.media.artist, 0., text);
        h.app.show_page(crate::app::MUSIC_PAGE);
        h.app.forced_open_until = 30.;
        shoot_feature(&mut h, &mut feature_raster(), &path, name, 85, None, "2026-12-17");
    }
}
