#[test]
fn seek_confirmation_rejects_unchanged_position_and_accepts_playback_advance(){
    assert!(!seek_arrived(14.0,27.0,2.0));
    assert!(!seek_arrived(180.0,60.0,2.0));
    assert!(seek_arrived(60.0,60.0,0.2));
    assert!(seek_arrived(62.0,60.0,2.0));
    assert!(!seek_arrived(f64::NAN,60.0,2.0));
}

#[test]
fn kugou_repeated_samples_do_not_freeze_lyrics() {
    let mut clock=PlaybackClock::default();
    let start=std::time::Instant::now();
    let mut media=NowPlaying{source:"KuGou.exe".into(),title:"歌曲".into(),artist:"歌手".into(),
        position:42.0,playing:true,sampled_at:Some(start),..Default::default()};
    clock.update(&mut media);
    let lyrics=crate::lyrics::parse_lrc("[00:42.00]第一句\n[00:45.00]第二句");
    for second in 1..=8 {
        let now=start+Duration::from_secs(second);
        media.sampled_at=Some(now);
        clock.update(&mut media);
        let position=media.position+now.duration_since(media.sampled_at.unwrap()).as_secs_f64();
        assert_eq!(position,42.0+second as f64,"重复采样不能把进度拉回原地");
        if second>=3 {assert_eq!(lyrics.index_at(position as f32),Some(1));}
    }
    // 新位置、暂停、恢复、切歌和切换播放器必须建立新的采样基准。
    for (position,playing,title,source) in [(12.0,true,"歌曲","KuGou.exe"),(12.0,false,"歌曲","KuGou.exe"),
        (12.0,true,"歌曲","KuGou.exe"),(12.0,true,"新歌","KuGou.exe"),(12.0,true,"新歌","QQMusic.exe")] {
        let now=media.sampled_at.unwrap()+Duration::from_secs(1);
        media.position=position;media.playing=playing;media.title=title.into();media.source=source.into();media.sampled_at=Some(now);
        clock.update(&mut media);
        assert_eq!(media.sampled_at,Some(now));
        assert_eq!(media.position,position);
    }
}

#[test]
fn other_clients_repeated_samples_keep_the_clock_running() {
    for source in ["QQMusic.exe","SodaMusic.exe","Spotify.exe","cloudmusic.exe","msedge.exe"] {
        let mut clock=PlaybackClock::default();
        let start=std::time::Instant::now();
        let mut media=NowPlaying{source:source.into(),title:"歌曲".into(),artist:"歌手".into(),album:"专辑".into(),
            position:10.0,duration:120.0,playing:true,sampled_at:Some(start),..Default::default()};
        clock.update(&mut media);
        for second in 1..=5 {
            media.sampled_at=Some(start+Duration::from_secs(second));
            clock.update(&mut media);
            assert_eq!(media.sampled_at,Some(start),"{source} 重复位置不能重置采样时刻");
        }
        for position in [16.0,17.0,4.0,90.0] {
            let now=start+Duration::from_secs(10);
            media.position=position;media.sampled_at=Some(now);
            clock.update(&mut media);
            assert_eq!(media.sampled_at,Some(now),"{source} 必须跟随新位置");
        }
        for change in 0..7 {
            let now=start+Duration::from_secs(20+change);
            match change {
                0=>media.playing=false,
                1=>media.playing=true,
                2=>media.title="新歌".into(),
                3=>media.artist="另一歌手".into(),
                4=>media.album="另一专辑".into(),
                5=>media.song_id=Some(123),
                _=>media.source="另一个播放器".into(),
            }
            media.sampled_at=Some(now);clock.update(&mut media);
            assert_eq!(media.sampled_at,Some(now),"{source} 状态变化必须重置时钟");
        }
        // 会话消失或缺少有效时间轴后，恢复时不能沿用旧计时。
        clock.update(&mut NowPlaying::default());
        let now=start+Duration::from_secs(30);
        media.sampled_at=Some(now);clock.update(&mut media);assert_eq!(media.sampled_at,Some(now));
        media.sampled_at=None;clock.update(&mut media);assert_eq!(media.sampled_at,None);
        media.sampled_at=Some(now);clock.update(&mut media);assert_eq!(media.sampled_at,Some(now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qqmusic_is_recognised_by_old_and_new_session_names(){
        for source in ["QQMusic.exe","qqmusic","Tencent.QQMusic"] {
            assert!(is_qqmusic(source),"{source}");
            let media=NowPlaying{title:"歌".into(),source:source.into(),playback_type:MediaKind::Music,..Default::default()};
            assert!(media.is_music(),"{source} 应按音乐处理");
        }
        for source in ["Tencent.QQ","QQMusic.exe.bak","chrome.exe"] {assert!(!is_qqmusic(source),"{source}");}
        #[cfg(windows)]
        assert_eq!(music_log::player_exe("Tencent.QQMusic"),Some("QQMusic.exe"));
    }
    #[test]
    #[cfg(windows)]
    fn resource_media_metadata_cannot_feed_unbounded_text_to_the_renderer(){
        assert!(media_text(Ok(windows::core::HSTRING::from("字".repeat(4097)))).is_none());
        assert_eq!(media_text(Ok(windows::core::HSTRING::from("正常歌名"))).as_deref(),Some("正常歌名"));
    }
    /// 控制线程全进程只允许一个，用到它的测试需要串行。
    static CONTROL_TESTS:Mutex<()>=Mutex::new(());
    /// 封面线程全进程最多两个，其中一项测试会故意把它们占满；用到封面线程的测试需要串行，否则并行时会互相抢名额而误报。
    static ARTWORK_TESTS:Mutex<()>=Mutex::new(());
    /// 上一个测试释放工作对象后，后台线程要稍后才退出并交还名额；开始前先等名额空出来。
    fn wait_lane_idle(lane:&'static crate::resources::Lane){
        let until=std::time::Instant::now()+Duration::from_secs(5);
        while lane.active()>0 && std::time::Instant::now()<until{std::thread::sleep(Duration::from_millis(5));}
        assert_eq!(lane.active(),0,"{} 名额被其他测试长期占用",lane.name);
    }

    #[test]
    fn queued_seeks_for_the_same_player_run_only_the_latest(){
        let _serial=CONTROL_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::CONTROL);
        let (entered,started)=std::sync::mpsc::channel();let (release,wait)=std::sync::mpsc::channel::<()>();
        let handled=Arc::new(Mutex::new(Vec::new()));let log=handled.clone();
        let worker=ControlWorker::start_with(eframe::egui::Context::default(),move|command,source|{
            if command==Transport::Toggle{let _=entered.send(());let _=wait.recv();}
            log.lock().unwrap().push((command,source.to_string()));true
        }).unwrap();
        worker.submit(Transport::Toggle,"QQMusic.exe".into()).unwrap();started.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut results=Vec::new();
        for (seconds,source) in [(10.0,"QQMusic.exe"),(20.0,"QQMusic.exe"),(30.0,"QQMusic.exe"),(40.0,"Spotify.exe")] {
            results.push(worker.submit(Transport::Seek(seconds),source.into()).unwrap().unwrap());
        }
        worker.submit(Transport::Next,"QQMusic.exe".into()).unwrap();
        drop(release);
        let outcomes:Vec<bool>=results.iter().map(|rx|rx.recv_timeout(Duration::from_secs(2)).unwrap()).collect();
        assert_eq!(outcomes,[false,false,true,true],"被后续跳转覆盖的请求不执行");
        let until=std::time::Instant::now()+Duration::from_secs(2);
        while handled.lock().unwrap().len()<4 && std::time::Instant::now()<until{std::thread::sleep(Duration::from_millis(5));}
        assert_eq!(*handled.lock().unwrap(),vec![(Transport::Toggle,"QQMusic.exe".into()),(Transport::Seek(30.0),"QQMusic.exe".into()),(Transport::Seek(40.0),"Spotify.exe".into()),(Transport::Next,"QQMusic.exe".into())]);
        drop(worker);
    }

    #[test]
    fn music_volume_queue_coalesces_only_the_same_players_volume_changes(){
        let _serial=CONTROL_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::CONTROL);
        let (entered,started)=std::sync::mpsc::channel();let (release,wait)=std::sync::mpsc::channel::<()>();
        let handled=Arc::new(Mutex::new(Vec::new()));let log=handled.clone();
        let worker=ControlWorker::start_with(eframe::egui::Context::default(),move|command,source|{
            if command==Transport::Toggle{let _=entered.send(());let _=wait.recv();}
            log.lock().unwrap().push((command,source.to_string()));true
        }).unwrap();
        worker.submit(Transport::Toggle,"QQMusic.exe".into()).unwrap();started.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut results=Vec::new();
        for (command,source) in [(Transport::SetVolume(10),"QQMusic.exe"),(Transport::SetVolume(20),"QQMusic.exe"),(Transport::SetVolume(30),"cloudmusic.exe"),(Transport::SetMute(true),"QQMusic.exe")]{
            results.push(worker.submit(command,source.into()).unwrap().unwrap());
        }
        drop(release);
        let outcomes:Vec<_>=results.iter().map(|rx|rx.recv_timeout(Duration::from_secs(2)).unwrap()).collect();
        assert_eq!(outcomes,[false,true,true,true]);
        assert_eq!(*handled.lock().unwrap(),vec![(Transport::Toggle,"QQMusic.exe".into()),(Transport::SetVolume(20),"QQMusic.exe".into()),(Transport::SetVolume(30),"cloudmusic.exe".into()),(Transport::SetMute(true),"QQMusic.exe".into())]);
    }

    #[test]
    fn resource_control_queue_stays_bounded_when_the_player_is_stuck(){
        let _serial=CONTROL_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::CONTROL);
        let (entered,started)=std::sync::mpsc::channel();let (release,wait)=std::sync::mpsc::channel::<()>();
        let worker=ControlWorker::start_with(eframe::egui::Context::default(),move|_,_|{let _=entered.send(());let _=wait.recv();true}).unwrap();
        worker.submit(Transport::Next,"player".into()).unwrap();started.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut admitted=0;
        for _ in 0..10_000 {if worker.submit(Transport::Next,"player".into()).is_ok(){admitted+=1;}}
        drop(worker);drop(release);
        let until=std::time::Instant::now()+Duration::from_secs(2);
        while crate::resources::CONTROL.active()>0 && std::time::Instant::now()<until{std::thread::sleep(Duration::from_millis(5));}
        assert_eq!(admitted,8,"播放器卡住时只允许有限的排队操作");assert_eq!(crate::resources::CONTROL.active(),0);
    }
    #[test]
    fn resource_poller_stops_even_when_shared_state_is_still_owned(){
        // 采样线程会建自己的封面缓存并占用封面名额。
        let _serial=ARTWORK_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::ARTWORK);
        let state=shared();let poller=spawn_poller(state.clone(),eframe::egui::Context::default());
        poller.store(false,std::sync::atomic::Ordering::Relaxed);drop(poller);
        let until=std::time::Instant::now()+Duration::from_secs(5);
        while crate::resources::POLLER.active()>0 && std::time::Instant::now()<until{std::thread::sleep(Duration::from_millis(10));}
        assert_eq!(crate::resources::POLLER.active(),0);assert!(state.lock().is_ok());
    }
    #[test]
    fn disabled_music_starts_no_worker_and_pending_result_cannot_restore_old_song() {
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
        let _serial = ARTWORK_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        wait_lane_idle(&crate::resources::POLLER);
        let state = shared();
        let ctx = eframe::egui::Context::default();
        let mut slot = None;
        Poller::sync(&mut slot, &state, &ctx, false);
        assert!(slot.is_none());
        let stop = Arc::new(AtomicBool::new(false));
        let permit = crate::resources::POLLER.acquire().unwrap();
        state.lock().unwrap().title = "old track".into();
        slot = Some(Poller {
            enabled: Arc::new(AtomicBool::new(true)), stop:stop.clone(), worker:None,
            interval_ms: Arc::new(AtomicU32::new(250)),
        });
        Poller::sync(&mut slot, &state, &ctx, false);
        assert!(slot.is_none() && stop.load(Ordering::Acquire));
        assert!(!publish_current(&state, NowPlaying {title:"late result".into(),..Default::default()}, &stop));
        assert!(state.lock().unwrap().title.is_empty());
        Poller::sync(&mut slot, &state, &ctx, true);
        assert!(slot.is_none(), "a still-pending read keeps its sole worker slot");
        drop(permit);
        assert_eq!(crate::resources::POLLER.active(), 0);
    }
    #[test]
    #[cfg(windows)]
    fn resource_full_async_budget_prevents_starting_another_operation(){
        let permits:Vec<_>=(0..4).map(|_|crate::resources::ASYNC.acquire().unwrap()).collect();
        assert!(media_result::<bool>(||panic!("配额耗尽时不能创建 WinRT 请求")).is_none());drop(permits);
    }
    #[test]
    #[cfg(windows)]
    fn diagnostic_media_async_error_keeps_the_operation_and_hresult() {
        use windows::core::{Error, HRESULT};
        static TEST_LANE: crate::resources::Lane = crate::resources::Lane::new("test-media-query", 1);
        let result = media_result_in::<bool>(&TEST_LANE, || Err(Error::from_hresult(HRESULT(0x80070005u32 as i32))));
        assert_eq!(result.unwrap_err().in_operation("RequestAsync").json(), serde_json::json!({
            "Stage": "RequestAsync.Start", "Kind": "WindowsError", "HRESULT": "0x80070005"
        }));
        let retry = media_result_in::<bool>(&TEST_LANE, || panic!("退避期间不能发起请求"));
        assert_eq!(retry.unwrap_err().in_operation("RequestAsync").json(), serde_json::json!({
            "Stage": "RequestAsync.Start", "Kind": "RetryBackoff"
        }));
    }
    #[test]
    fn resource_reconnections_cannot_accumulate_blocked_artwork_workers(){
        let _serial=ARTWORK_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::ARTWORK);
        use std::sync::{Condvar,atomic::{AtomicUsize,Ordering}};
        let gate=Arc::new((Mutex::new(false),Condvar::new()));
        let started=Arc::new(AtomicUsize::new(0));
        for _ in 0..30 {
            let mut cache=ArtworkCache::default();let gate=gate.clone();let started=started.clone();
            cache.poll("song".into(),move||{
                started.fetch_add(1,Ordering::SeqCst);
                let _released=gate.1.wait_while(gate.0.lock().unwrap(),|open|!*open).unwrap();None
            });
            std::thread::sleep(Duration::from_millis(5));
        }
        let count=started.load(Ordering::SeqCst);
        *gate.0.lock().unwrap()=true;gate.1.notify_all();
        assert!(count<=2,"反复断开和重连产生了 {count} 个阻塞封面线程");
    }
    #[test]
    fn resource_artwork_dimensions_are_checked_before_decoding(){
        let image=image::DynamicImage::new_rgba8(4097,1);
        let mut bytes=std::io::Cursor::new(Vec::new());image.write_to(&mut bytes,image::ImageFormat::Png).unwrap();
        assert!(decode_artwork(bytes.get_ref()).is_none(),"超大尺寸封面应在解码前拒绝");
    }


    #[test]
    fn unchanged_cover_does_not_start_a_worker_on_every_poll(){
        let _serial=ARTWORK_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::ARTWORK);
        let mut cache=ArtworkCache::default();
        let now=std::time::Instant::now();
        let calls=Arc::new(std::sync::atomic::AtomicUsize::new(0));
        for _ in 0..30 {
            let calls=calls.clone();
            cache.poll_at("same-song".into(),move ||{calls.fetch_add(1,std::sync::atomic::Ordering::SeqCst);Some(cover_bytes(eframe::egui::Color32::RED))},now);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(cache.image.is_some(),"首张封面仍应及时加载");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst),1,"同一封面不能每次刷新都创建线程和读取系统流");
    }

    #[test]
    fn stable_cover_is_rechecked_rarely_but_a_new_song_starts_fast(){
        let _serial=ARTWORK_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::ARTWORK);
        let mut cache=ArtworkCache::default();
        let now=std::time::Instant::now();
        for _ in 0..3 {cache.get("song".into(),||Some(cover_bytes(eframe::egui::Color32::RED)));}
        assert_eq!(cache.unchanged,2);
        cache.poll_at("song".into(),||None,now);
        assert_eq!(cache.next_poll,Some(now+Duration::from_millis(2000)),"刚拿到封面时仍短间隔复查，接住迟到的真实封面");
        cache.pending=false;cache.next_poll=None;cache.get("song".into(),||Some(cover_bytes(eframe::egui::Color32::RED)));
        cache.poll_at("song".into(),||None,now);
        assert_eq!(cache.next_poll,Some(now+Duration::from_secs(30)),"连续三次相同后放慢到 30 秒");
        cache.get("song".into(),||Some(cover_bytes(eframe::egui::Color32::BLUE)));assert_eq!(cache.unchanged,0,"封面变化后恢复快速复查");
        cache.get("next".into(),||None);assert_eq!(cache.unchanged,0);assert!(cache.next_poll.is_none(),"切歌立即读取新封面");
    }

    #[test]
    fn changing_tracks_reuses_the_cover_worker_without_waiting_for_old_backoff(){
        let _serial=ARTWORK_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::ARTWORK);
        let mut cache=ArtworkCache::default();let mut threads=std::collections::HashSet::new();
        for song in ["first","second","third"] {
            let (tx,rx)=std::sync::mpsc::channel();
            cache.poll(song.into(),move||{tx.send(std::thread::current().id()).unwrap();Some(cover_bytes(eframe::egui::Color32::BLUE))});
            threads.insert(rx.recv_timeout(Duration::from_secs(2)).expect("切歌后应立即读取新封面"));
            let start=std::time::Instant::now();
            while cache.image.is_none(){
                assert!(start.elapsed()<Duration::from_secs(2));
                std::thread::sleep(Duration::from_millis(5));cache.poll(song.into(),||None);
            }
        }
        assert_eq!(threads.len(),1,"连续切歌应复用同一个读取线程");
    }

    #[test]
    fn idle_sampling_slows_down_but_stays_within_two_seconds(){
        assert_eq!(idle_interval(POLL_FAST.as_millis() as u32),1000);
        assert_eq!(idle_interval(POLL_LYRICS.as_millis() as u32),2000);
        assert_eq!(idle_interval(POLL_BACKGROUND.as_millis() as u32),2000);
        assert_eq!(idle_interval(u32::MAX),2000);
    }

    #[cfg(windows)]
    #[test]
    fn idle_cover_reset_preserves_media_events_until_sampling_stops(){
        let mut cache=ArtworkCache{events:Some(MediaEvents::new()),key:"旧封面".into(),..Default::default()};
        cache.clear(true);
        assert!(cache.key.is_empty());
        assert!(cache.events.is_some(),"空闲时要保留事件监听，才能唤醒采样线程");
        cache.clear(false);
        assert!(cache.events.is_none(),"停用采样时应注销事件监听");
    }

    #[cfg(windows)]
    #[test]
    fn failed_event_registration_removes_preceding_tokens(){
        let removed=std::cell::RefCell::new(Vec::new());
        let register=|value|move ||Ok(EventToken{Value:value});
        let remove=|token:EventToken|{removed.borrow_mut().push(token.Value);Ok(())};
        let fail=||Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL));
        assert!(register_media_events([(&register(1),&remove),(&register(2),&remove),(&fail,&remove)]).is_err());
        assert_eq!(*removed.borrow(),[1,2]);
    }

    #[test]
    fn registered_system_media_events_allow_a_slow_safety_poll_for_all_players(){
        let fast=POLL_FAST.as_millis() as u32;
        assert_eq!(event_interval(fast,false,"QQMusic.exe"),1000,"系统会话的变化由事件唤醒，定时检查只需兜底");
        assert_eq!(event_interval(fast,false,"汽水音乐"),1000);
        for source in ["kugou","cloudmusic.exe","bodian_pc.exe","kwmusic.exe"] {
            assert_eq!(event_interval(fast,false,source),1000,"{source} 由系统事件唤醒，定时检查只需兜底");
        }
        assert_eq!(event_interval(2000,false,"QQMusic.exe"),2000,"本来就更慢的不变快");
        assert_eq!(event_interval(fast,true,""),3000,"没在播放时播放器开始放歌也会发事件");
    }

    #[test]
    #[ignore="需要本机存在媒体会话；只读验证关闭音乐页后停止采样、重新打开后恢复"]
    fn live_media_sampling_can_be_disabled_and_resumed(){
        let state=shared();let enabled=spawn_poller(state.clone(),eframe::egui::Context::default());
        let wait=|present:bool|{
            let start=std::time::Instant::now();
            while state.lock().unwrap().title.is_empty()==present {
                assert!(start.elapsed()<Duration::from_secs(10),"媒体采样开关没有生效");
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        wait(true);enabled.store(false,std::sync::atomic::Ordering::Relaxed);wait(false);
        std::thread::sleep(Duration::from_millis(500));assert!(state.lock().unwrap().title.is_empty());
        enabled.store(true,std::sync::atomic::Ordering::Relaxed);wait(true);
    }





    #[test]
    fn slow_cover_does_not_block_metadata_or_replace_a_new_song(){
        let _serial=ARTWORK_TESTS.lock().unwrap_or_else(|e|e.into_inner());wait_lane_idle(&crate::resources::ARTWORK);
        let mut cache=ArtworkCache::default();
        let (release,wait)=std::sync::mpsc::channel();
        let start=std::time::Instant::now();
        let unblock=std::thread::spawn(move ||{std::thread::sleep(Duration::from_millis(150));release.send(()).unwrap();});
        assert!(cache.poll("old".into(),move ||{wait.recv().unwrap();Some(cover_bytes(eframe::egui::Color32::RED))}).is_none());
        assert!(start.elapsed()<Duration::from_millis(100),"封面读取不能阻塞歌曲刷新");
        assert!(cache.poll("new".into(),||None).is_none());
        unblock.join().unwrap();
        std::thread::sleep(Duration::from_millis(30));
        assert!(cache.poll("new".into(),||None).is_none(),"旧歌曲的迟到封面不能覆盖新歌曲");
    }






    fn cover_bytes(color:eframe::egui::Color32)->Vec<u8> {
        let image=image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(2,2,image::Rgba(color.to_array())));
        let mut bytes=std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes,image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn known_music_clients_accept_missing_artist_but_not_video(){
        for source in ["kugou","QQMusic.exe","cloudmusic.exe","汽水音乐","SodaMusic.exe","Spotify.exe","kwmusic.exe","bodian_pc.exe","AppleMusic.exe","AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"] {
            let mut media=NowPlaying{source:source.into(),title:"歌曲".into(),playback_type:MediaKind::Music,..Default::default()};
            assert!(media.is_music(),"{source} 缺少歌手时仍应显示歌曲");
            media.playback_type=MediaKind::Video;assert!(!media.is_music());
        }
    }

    #[cfg(windows)]
    #[test]
    fn transient_system_failure_is_not_the_same_as_player_exit(){
        let mut cache=ArtworkCache::default();let start=std::time::Instant::now();
        let media=NowPlaying{title:"歌".into(),source:"QQMusic.exe".into(),playback_type:MediaKind::Music,..Default::default()};
        cache.system_result(Ok(Some(media)),start);
        assert_eq!(cache.system_result(Err(()),start+Duration::from_secs(1)).unwrap().title,"歌");
        assert!(cache.system_result(Err(()),start+Duration::from_secs(3)).is_none());
        cache.system_result(Ok(None),start+Duration::from_secs(3));
        assert!(cache.system_result(Err(()),start+Duration::from_secs(4)).is_none());
    }

    #[test]
    fn active_music_wins_over_video_and_stale_paused_sessions(){
        let music=NowPlaying{source:"QQMusic.exe".into(),title:"歌".into(),playback_type:MediaKind::Music,playing:true,..Default::default()};
        let video=NowPlaying{source:"Chrome".into(),title:"视频".into(),playback_type:MediaKind::Video,playing:true,..Default::default()};
        let paused=NowPlaying{playing:false,..music.clone()};
        for sessions in [vec![video.clone(),paused.clone(),music.clone()],vec![paused.clone(),music.clone(),video.clone()]] {
            let selected=sessions.iter().min_by_key(|m|media_rank(m)).unwrap();assert!(selected.is_music() && selected.playing);
        }
        assert!(media_rank(&paused)<media_rank(&video));
    }

    #[test]
    fn qq_session_dropouts_and_duration_rounding_keep_one_track(){
        let start=std::time::Instant::now();let mut memory=MediaMemory::default();
        let song=NowPlaying{source:"QQMusic.exe".into(),title:"灰色的夜".into(),artist:"歌手".into(),duration:240.4,playing:true,playback_type:MediaKind::Music,..Default::default()};
        for step in 0..1440 {
            let mut sample=match step%3 {
                0=>song.clone(),
                1=>NowPlaying::default(),
                _=>NowPlaying{duration:240.6,..song.clone()},
            };
            memory.update(&mut sample,start+Duration::from_millis(step*250));
            assert_eq!(sample.title,song.title,"短暂丢失会话不能让歌词条反复收起");
            assert_eq!(sample.duration,song.duration,"时长舍入抖动不能重新取词");
        }
        let mut paused=NowPlaying{playing:false,..song.clone()};
        memory.update(&mut paused,start+Duration::from_secs(360));assert!(!paused.playing);
        let mut gone=NowPlaying::default();
        memory.update(&mut gone,start+Duration::from_secs(363));assert!(gone.title.is_empty());
        let mut next=NowPlaying{title:"下一首".into(),..song};
        memory.update(&mut next,start+Duration::from_secs(364));assert_eq!(next.title,"下一首");
    }

    #[test]
    fn metadata_gap_does_not_clear_lyrics_or_hide_loop_reset(){
        let start=std::time::Instant::now();let mut memory=MediaMemory::default();
        let full=NowPlaying{source:"QQMusic.exe".into(),title:"歌".into(),artist:"歌手".into(),duration:120.0,position:119.0,playing:true,playback_type:MediaKind::Music,..Default::default()};
        memory.update(&mut full.clone(),start);
        let mut gap=NowPlaying{artist:String::new(),duration:0.0,position:0.0,..full.clone()};
        memory.update(&mut gap,start+Duration::from_secs(1));assert_eq!(gap.artist,"歌手");assert_eq!(gap.duration,120.0);assert_eq!(gap.position,0.0);
        let mut expired=NowPlaying{artist:String::new(),duration:0.0,..full.clone()};
        memory.update(&mut expired,start+Duration::from_secs(3));assert!(expired.artist.is_empty());
        let mut other=NowPlaying{title:"另一首".into(),artist:String::new(),duration:0.0,..full};
        memory.update(&mut other,start+Duration::from_millis(1500));assert!(other.artist.is_empty());
        memory.update(&mut NowPlaying::default(),start+Duration::from_secs(4));assert!(memory.last.is_none());
    }

    #[test]
    fn brief_missing_media_id_does_not_clear_memory_for_the_current_song(){
        let system=NowPlaying{source:"cloudmusic.exe".into(),title:"歌曲".into(),artist:"甲 / 乙".into(),playing:true,duration:200.0,playback_type:MediaKind::Music,..Default::default()};
        let start=std::time::Instant::now();let mut memory=MediaMemory::default();
        memory.update(&mut NowPlaying{song_id:Some(42),..system.clone()},start);
        let mut later=system.clone();memory.update(&mut later,start+Duration::from_millis(500));
        assert_eq!(later.song_id,Some(42),"短暂缺少 song_id 不能被当作换歌");
        let mut other=NowPlaying{song_id:Some(43),..system};memory.update(&mut other,start+Duration::from_secs(1));
        assert_eq!(other.song_id,Some(43));
    }



    #[test]
    fn kugou_music_without_artist_is_still_a_song(){
        let mut np=NowPlaying{source:"kugou".into(),title:"想你就写信 (你说想哭就弹琴)".into(),playing:true,playback_type:MediaKind::Music,..Default::default()};
        assert!(np.is_music(),"酷狗漏报歌手不能清空正在播放的音乐");
        np.playback_type=MediaKind::Video;assert!(!np.is_music());
        np.playback_type=MediaKind::Music;np.title.clear();assert!(!np.is_music());
    }

    #[test]
    fn media_kind_checks_video_type_before_song_metadata(){
        let mut np=NowPlaying{title:"Video title".into(),artist:"Video author".into(),playback_type:MediaKind::Video,..Default::default()};
        assert_eq!(np.kind(),MediaKind::Video);
        np.playback_type=MediaKind::Music;np.title="小唐的Token的抖音 - 抖音".into();
        assert_eq!(np.kind(),MediaKind::Video,"浏览器错误上报音乐类型时仍应识别明确的视频标题");
        np.title="Movie - YouTube".into();assert_eq!(np.kind(),MediaKind::Video);
        np.title="阿拉斯加海湾".into();np.artist="蓝心羽".into();assert!(np.is_music());
        np.artist.clear();assert_eq!(np.kind(),MediaKind::Unknown,"只有页面标题不能确认是歌曲");
    }

    #[test]
    fn browser_video_authors_are_not_enough_to_identify_a_song(){
        let mut np=NowPlaying{title:"A video".into(),artist:"Video creator".into(),source:"Chrome".into(),playback_type:MediaKind::Music,..Default::default()};
        assert_eq!(np.kind(),MediaKind::Unknown);
        np.album="YouTube".into();assert_eq!(np.kind(),MediaKind::Video);
        np.title="阿拉斯加海湾".into();np.artist="蓝心羽".into();np.album="阿拉斯加海湾".into();
        assert_eq!(np.kind(),MediaKind::Music,"网易云网页版的完整歌曲元数据仍应识别为音乐");
        np.source="Spotify.exe".into();np.album.clear();assert_eq!(np.kind(),MediaKind::Music,"音乐客户端不强制要求专辑信息");
    }

    #[test]
    fn artwork_discards_encoded_bytes_even_for_large_covers_and_preserves_last_good_image() {
        let mut cache = ArtworkCache::default();
        let mut source = cover_bytes(eframe::egui::Color32::BLUE);
        source.resize(4 * 1024 * 1024, 0);
        let image = cache.get("same".into(), || Some(source)).unwrap();
        assert_eq!(cache.cover_digest.unwrap().len(), 32);
        let previous = cache.cover_digest;
        let kept = cache.get("same".into(), || Some(vec![9; 1024])).unwrap();
        assert_ne!(cache.cover_digest, previous);
        assert!(Arc::ptr_eq(&image, &kept));
        cache.get("next".into(), || None);
        assert!(cache.image.is_none() && cache.cover_digest.is_none());
    }

    #[test]
    fn artwork_cache_retries_late_images_and_clears_on_song_change(){
        let mut cache=ArtworkCache::default();
        assert!(cache.get("first".into(),||None).is_none());
        let first=cache.get("first".into(),||Some(cover_bytes(eframe::egui::Color32::RED))).unwrap();
        let cached=cache.get("first".into(),||Some(cover_bytes(eframe::egui::Color32::RED))).unwrap();
        assert!(Arc::ptr_eq(&first,&cached));
        let missing=cache.get("first".into(),||None).unwrap();
        assert!(Arc::ptr_eq(&first,&missing),"短暂缺失时应保留当前歌曲封面");
        let invalid=cache.get("first".into(),||Some(b"invalid image".to_vec())).unwrap();
        assert!(Arc::ptr_eq(&first,&invalid),"损坏的缩略图不应清空当前有效封面");
        assert!(cache.get("second".into(),||None).is_none(),"切歌后不能保留上一首封面");
    }

    #[test]
    fn artwork_cache_replaces_a_temporary_cover_on_the_same_song(){
        let mut cache=ArtworkCache::default();
        let temporary=cache.get("song".into(),||Some(cover_bytes(eframe::egui::Color32::RED))).unwrap();
        // 网页可能先提供占位图，随后才发布真实封面。
        let actual=cache.get("song".into(),||Some(cover_bytes(eframe::egui::Color32::BLUE))).unwrap();
        assert!(!Arc::ptr_eq(&temporary,&actual),"同一首歌的真实封面到达后必须替换占位图");
        assert_eq!(actual.pixels[0],eframe::egui::Color32::BLUE);
    }

    #[test]
    fn artwork_decodes_png_jpeg_webp_and_rejects_invalid_bytes(){
        let original=image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(600,300,image::Rgb([24,120,210])));
        for format in [image::ImageFormat::Png,image::ImageFormat::Jpeg,image::ImageFormat::WebP] {
            let mut bytes=std::io::Cursor::new(Vec::new());
            original.write_to(&mut bytes,format).unwrap();
            let decoded=decode_artwork(bytes.get_ref()).unwrap();
            assert_eq!(decoded.size,[256,128]);
            assert!(decoded.pixels.iter().all(|p|p.a()==255));
        }
        assert!(decode_artwork(b"invalid image").is_none());
    }



    #[cfg(windows)]
    #[test]
    #[ignore="按指定来源发送一次播放控制，仅用于本机验收"]
    fn live_client_transport(){
        let source=std::env::var("DAOZAI_CONTROL_SOURCE").unwrap();
        let cmd=match std::env::var("DAOZAI_CONTROL").unwrap().as_str(){"next"=>Transport::Next,"prev"=>Transport::Prev,"toggle"=>Transport::Toggle,_=>panic!("未知控制")};
        control(cmd,&source);
    }





    #[cfg(windows)]
    #[test]
    #[ignore="暂停指定客户端之外的系统媒体会话，隔离本机播放验收"]
    fn live_pause_other_clients(){
        let _apartment=init_winrt();
        let keep=std::env::var("DAOZAI_CONTROL_SOURCE").unwrap();
        let manager=media_result(windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager::RequestAsync).unwrap();
        for session in manager.GetSessions().unwrap() {
            let source=session.SourceAppUserModelId().unwrap().to_string();
            if source!=keep {
                println!("暂停 {source}: {:?}",media_result(||session.TryPauseAsync()));
            }
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore="需要读取当前系统媒体会话"]
    fn live_sessions_metadata(){
        let _apartment=init_winrt();
        let manager=windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager::RequestAsync().unwrap().get().unwrap();
        for session in manager.GetSessions().unwrap() {
            let props=session.TryGetMediaPropertiesAsync().unwrap().get().unwrap();
            println!("source={} title={} artist={} type={:?} state={:?} duration={:?}",session.SourceAppUserModelId().unwrap(),props.Title().unwrap(),props.Artist().unwrap(),props.PlaybackType().ok().and_then(|kind|kind.Value().ok()),session.GetPlaybackInfo().unwrap().PlaybackStatus(),session.GetTimelineProperties().unwrap().EndTime());
        }
    }







    #[cfg(windows)]
    #[test]
    #[ignore="需要指定 DAOZAI_EXPECT_SOURCE，并在本机播放该客户端的音乐"]
    fn live_music_client_cover_lyrics_and_progress(){
        let expected=std::env::var("DAOZAI_EXPECT_SOURCE").expect("请指定实测客户端").to_lowercase();
        let state=shared();let _poller=spawn_poller(state.clone(),eframe::egui::Context::default());
        let start=std::time::Instant::now();
        let first=loop{
            let media=state.lock().unwrap().clone();
            if media.source.to_lowercase().contains(&expected) && media.playing && media.artwork.is_some(){break media;}
            assert!(start.elapsed()<Duration::from_secs(15),"客户端未就绪：source={} title={} playing={} cover={}",media.source,media.title,media.playing,media.artwork.is_some());
            std::thread::sleep(Duration::from_millis(100));
        };
        let position=|media:&NowPlaying|media.position+if media.playing{media.sampled_at.map_or(0.0,|at|at.elapsed().as_secs_f64())}else{0.0};
        let before=position(&first);
        let lyrics=crate::lyrics::fetch_for_source(&first.source,&first.title,&first.artist,first.duration,first.song_id).expect("未取得歌词");
        assert!(lyrics.synced && !lyrics.lines.is_empty(),"未取得同步歌词");
        std::thread::sleep(Duration::from_secs(4));
        let next=state.lock().unwrap().clone();let after=position(&next);
        assert_eq!((&next.source,&next.title),(&first.source,&first.title),"采样期间切歌，请重新实测");
        assert!(next.playing && after>before+2.0,"播放进度没有推进：{before:.2} -> {after:.2}");
        let cover=next.artwork.expect("播放中封面消失");
        println!("客户端={} 歌曲={} 歌手={} 封面={}x{} 歌词={}行 进度={before:.2}->{after:.2} 歌词行={:?}->{:?}",
            first.source,first.title,first.artist,cover.size[0],cover.size[1],lyrics.lines.len(),lyrics.index_at(before as f32),lyrics.index_at(after as f32));
    }

    #[cfg(windows)]
    #[test]
    #[ignore="验证指定实际客户端的切歌、暂停和恢复，不依赖在线歌词服务"]
    fn live_playback_switch_pause_progress(){
        let expected=std::env::var("DAOZAI_EXPECT_SOURCE").unwrap().to_lowercase();
        let state=shared();let _poller=spawn_poller(state.clone(),eframe::egui::Context::default());
        let wait=|predicate:&dyn Fn(&NowPlaying)->bool|{
            let start=std::time::Instant::now();loop {
                let media=state.lock().unwrap().clone();
                if media.source.to_lowercase().contains(&expected) && predicate(&media){break media;}
                assert!(start.elapsed()<Duration::from_secs(15),"客户端状态没有就绪：{} / {} playing={}",media.source,media.title,media.playing);
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        let first=wait(&|m|m.is_music() && m.playing && m.artwork.is_some());
        control(Transport::Next,&first.source);
        let next=wait(&|m|m.title!=first.title && m.playing && m.artwork.is_some());
        control(Transport::Toggle,&next.source);let paused=wait(&|m|!m.playing);
        std::thread::sleep(Duration::from_millis(700));assert!(!state.lock().unwrap().playing);
        control(Transport::Toggle,&paused.source);let playing=wait(&|m|m.playing);
        let position=|m:&NowPlaying|m.position+m.sampled_at.map_or(0.0,|at|at.elapsed().as_secs_f64());
        let before=position(&playing);std::thread::sleep(Duration::from_secs(3));let after=state.lock().unwrap().clone();
        assert_eq!(after.title,playing.title);assert!(position(&after)>before+1.0);
        println!("客户端={} 切歌={} -> {} 暂停/恢复通过，进度={} -> {}，曲长={}",first.source,first.title,next.title,playing.position,after.position,after.duration);
    }

    #[cfg(windows)]
    #[test]
    #[ignore="需要当前系统有提供封面的媒体会话"]
    fn live_current_session_artwork(){
        let _apartment=init_winrt();
        let mut cache=ArtworkCache::default();
        let start=std::time::Instant::now();
        let np=loop {
            let np=query(&mut cache).expect("当前没有媒体会话");
            if np.artwork.is_some(){break np;}
            assert!(start.elapsed()<Duration::from_secs(10),"当前媒体会话没有可读封面");
            std::thread::sleep(Duration::from_millis(100));
        };
        println!("当前媒体：{} / {}；来源 {}；类型 {:?}",np.title,np.artist,np.source,np.kind());
        let cover=np.artwork.expect("当前媒体会话没有可读封面");
        println!("系统封面尺寸：{}×{}",cover.size[0],cover.size[1]);
        if let Ok(path)=std::env::var("DAOZAI_ARTWORK_PROBE") {
            let pixels:Vec<u8>=cover.pixels.iter().flat_map(|p|p.to_srgba_unmultiplied()).collect();
            image::save_buffer(path,&pixels,cover.size[0] as u32,cover.size[1] as u32,image::ColorType::Rgba8).unwrap();
        }
    }
}
