#[cfg(test)]
mod tests {
    #[test]
    fn radio_style_titles_are_split_and_stripped_conservatively() {
        assert_eq!(
            split_title_artist("晴天 - 周杰伦"),
            Some(("晴天".into(), "周杰伦".into()))
        );
        assert_eq!(
            split_title_artist("周杰伦 – 晴天"),
            Some(("周杰伦".into(), "晴天".into()))
        );
        assert_eq!(split_title_artist("A - B - C"), None, "多个分隔符时不猜");
        assert_eq!(split_title_artist("Re-Make"), None, "连字符不是分隔符");
        assert_eq!(bare_title("【周末电台】晴天 (DJ版)"), "晴天");
        assert_eq!(bare_title("遥远的她（Live）【现场】"), "遥远的她");
        assert_eq!(
            bare_title("(没有歌名)"),
            "(没有歌名)",
            "去掉后为空时保留原样"
        );
        assert_eq!(bare_title("晴天"), "晴天");
    }
    #[test]
    fn resource_network_and_disk_lyrics_have_input_limits() {
        let oversized = "x".repeat(2 * 1024 * 1024 + 1);
        let (base, worker) = serve(vec![("200 OK", oversized)]);
        assert!(matches!(
            request_json(&base, &base),
            Err(FetchError::InvalidResponse(_))
        ));
        worker.join().unwrap();
        let path =
            std::env::temp_dir().join(format!("daozai-large-lyrics-{}.lrc", std::process::id()));
        std::fs::write(&path, format!("[00:01]{}", "x".repeat(MAX_TEXT))).unwrap();
        assert!(read_cache(&path).is_none());
        std::fs::remove_file(path).unwrap();
        assert!(from_plain(&"x\n".repeat(MAX_LINES + 1)).lines.is_empty());
    }
    #[test]
    fn resource_lyrics_reject_oversized_input_and_timestamp_amplification() {
        assert!(
            parse_lrc(&format!("[00:01]{}", "x".repeat(MAX_LINE_TEXT + 1)))
                .lines
                .is_empty()
        );
        assert!(parse_lrc(&format!("[00:01]{}", "字".repeat(400_000)))
            .lines
            .is_empty());
        let raw = format!("{}{}", "[00:01]".repeat(64), "x".repeat(64 * 1024));
        let lyrics = parse_lrc(&raw);
        assert!(
            lyrics
                .lines
                .iter()
                .map(|line| line.text.len())
                .sum::<usize>()
                <= 2 * 1024 * 1024,
            "重复时间戳不能成倍复制大段歌词"
        );
    }
    #[test]
    fn matching_unifies_featured_credits_across_sources_without_losing_versions() {
        for (title, artist, name, singers) in [
            ("Track (feat. Guest)", "Artist", "Track", "Guest / Artist"),
            (
                "Track ft. Guest",
                "Artist",
                "Track (featuring Guest)",
                "Artist",
            ),
            ("Track ft.Guest", "Artist", "Track (feat. Guest)", "Artist"),
            ("Track", "Artist feat. Guest", "Track", "Artist、Guest"),
            (
                "Track (Live) [FEAT. Guest]",
                "Artist",
                "Track (Live)",
                "Artist & Guest",
            ),
        ] {
            let items = serde_json::json!([{"id":1,"name":name,"artists":[{"name":singers}],"duration":120000}]);
            assert_eq!(
                netease_candidates(items.as_array().unwrap(), title, artist, 120.0),
                vec![1]
            );
            let rows = serde_json::json!([{"trackName":name,"artistName":singers,"duration":120,"syncedLyrics":"[00:01.00]正确歌词"}]);
            let (base, worker) = serve(vec![("200 OK", rows.to_string())]);
            let result = fetch_from(&base, title, artist, 120.0);
            worker.join().unwrap();
            assert!(result.unwrap().synced);
        }
        for (name, singers) in [
            ("Track (Live)", "Artist / Guest"),
            ("Track", "Cover / Guest"),
            ("Track", "Artist / Other"),
            ("Track", "Artist / Guest / Other"),
        ] {
            let items = serde_json::json!([{"id":1,"name":name,"artists":[{"name":singers}],"duration":120000}]);
            assert!(netease_candidates(
                items.as_array().unwrap(),
                "Track (feat. Guest)",
                "Artist",
                120.0
            )
            .is_empty());
        }
    }

    #[test]
    fn online_candidates_continue_after_one_lyric_request_fails() {
        let search = serde_json::json!({"code":200,"result":{"songs":[
            {"id":1,"name":"Track","artists":[{"name":"Artist"}],"duration":120000},
            {"id":2,"name":"Track","artists":[{"name":"Artist"}],"duration":120000}
        ]}})
        .to_string();
        let lyric =
            serde_json::json!({"code":200,"lrc":{"lyric":"[00:01.00]正确歌词"}}).to_string();
        let (base, worker) = serve(vec![
            ("200 OK", search),
            ("403 Forbidden", String::new()),
            ("200 OK", lyric),
        ]);
        let result = fetch_netease(&base, "Track", "Artist", 120.0);
        assert!(result.unwrap().synced);
        worker.join().unwrap();
        let search = serde_json::json!({"code":0,"data":{"song":{"list":[
            {"songmid":"first","songname":"Track","singer":[{"name":"Artist"}],"interval":120},
            {"songmid":"second","songname":"Track","singer":[{"name":"Artist"}],"interval":120}
        ]}}})
        .to_string();
        let lyric = serde_json::json!({"code":0,"lyric":"[00:01.00]正确歌词"}).to_string();
        for failure in [
            ("403 Forbidden", String::new()),
            ("200 OK", r#"{"code":-1}"#.into()),
        ] {
            let (base, worker) = serve(vec![
                ("200 OK", search.clone()),
                failure,
                ("200 OK", lyric.clone()),
            ]);
            let result = fetch_qqmusic(&base, "Track", "Artist", 120.0);
            assert!(result.unwrap().synced);
            worker.join().unwrap();
        }
    }

    #[test]
    fn qq_featured_artist_in_title_completes_primary_artist_metadata() {
        let title = "溯 (Reverse)feat. 马吟吟";
        let items = serde_json::json!([
            {"songmid":"correct","songname":title,"singer":[{"name":"CORSAK胡梦周"},{"name":"马吟吟"}],"interval":192},
            {"songmid":"cover","songname":title,"singer":[{"name":"其他歌手"},{"name":"马吟吟"}],"interval":192},
            {"songmid":"extra","songname":title,"singer":[{"name":"CORSAK胡梦周"},{"name":"马吟吟"},{"name":"其他歌手"}],"interval":192},
            {"songmid":"long","songname":title,"singer":[{"name":"CORSAK胡梦周"},{"name":"马吟吟"}],"interval":230}
        ]);
        for artist in ["CORSAK胡梦周", "CORSAK胡梦周 / 马吟吟"] {
            assert_eq!(
                qq_candidates(items.as_array().unwrap(), title, artist, 192.0),
                vec!["correct"]
            );
        }
        assert!(qq_candidates(items.as_array().unwrap(), title, "", 192.0).is_empty());
        assert!(qq_candidates(
            items.as_array().unwrap(),
            "溯 (Reverse)feat. 马吟吟 (Live)",
            "CORSAK胡梦周",
            192.0
        )
        .is_empty());
    }

    #[test]
    #[ignore = "按需验证用户反馈的合唱歌曲，只输出同步状态和行数"]
    fn live_qq_featured_track() {
        let lyrics = fetch_qqmusic(
            "https://c.y.qq.com",
            "溯 (Reverse)feat. 马吟吟",
            "CORSAK胡梦周",
            192.0,
        )
        .unwrap();
        assert!(lyrics.synced && lyrics.lines.len() > 10);
        assert!(lyrics.index_at(150.0) > lyrics.index_at(30.0));
        println!("同步歌词 {} 行，时间轴正常", lyrics.lines.len());
    }

    #[test]
    fn qq_matching_rejects_wrong_artist_version_duration_and_invalid_id() {
        let items = serde_json::json!([
            {"songmid":"wrongartist","songname":"Track","singer":[{"name":"Cover"}],"interval":215},
            {"songmid":"live","songname":"Track (Live)","singer":[{"name":"Artist"}],"interval":215},
            {"songmid":"long","songname":"Track","singer":[{"name":"Artist"}],"interval":300},
            {"songmid":"bad&id=1","songname":"Track","singer":[{"name":"Artist"}],"interval":215},
            {"songmid":"correct","songname":"Track","singer":[{"name":"Artist"}],"interval":215}
        ]);
        assert_eq!(
            qq_candidates(items.as_array().unwrap(), "Track", "Artist", 215.0),
            vec!["correct"]
        );
    }

    #[test]
    fn qq_fetch_handles_synced_missing_and_unavailable_lyrics() {
        let search=serde_json::json!({"code":0,"data":{"song":{"list":[{"songmid":"testMID","songname":"Track","singer":[{"name":"Artist"}],"interval":215}]}}}).to_string();
        for (code, raw, expected) in [
            (0, "[00:01.00]第一句\n[00:05.00]第二句", 0),
            (0, "", 1),
            (-1, "", 2),
        ] {
            let lyric = serde_json::json!({"code":code,"lyric":raw}).to_string();
            let (base, worker) = serve(vec![("200 OK", search.clone()), ("200 OK", lyric)]);
            let result = fetch_qqmusic(&base, "Track", "Artist", 215.0);
            match expected {
                0 => assert!(result.unwrap().synced),
                1 => assert_eq!(result.unwrap_err(), FetchError::NotFound),
                _ => assert!(matches!(result, Err(FetchError::Unavailable(_)))),
            }
            worker.join().unwrap();
        }
    }

    #[test]
    #[ignore = "按需验证用户反馈的 QQ 音乐歌曲，只输出同步状态和行数"]
    fn live_qq_reported_track() {
        let lyrics = fetch_for_source("QQMusic.exe", "兰香如故", "叶炫清", 215.0, None).unwrap();
        assert!(lyrics.synced && lyrics.lines.len() > 10);
        assert!(lyrics.index_at(105.0) > lyrics.index_at(52.0));
        println!("QQ 音乐：同步歌词 {} 行，时间轴正常", lyrics.lines.len());
    }

    #[test]
    #[ignore = "绕过歌词缓存，验证 QQ 在线搜索及取词"]
    fn live_qq_uncached_tracks() {
        for (track, artist, duration) in [
            ("Gotcha", "鹭卓", 153.0),
            ("不死鸟", "霍尊", 265.772),
            ("兰香如故", "叶炫清", 215.0),
        ] {
            let start = std::time::Instant::now();
            let result = fetch_qqmusic("https://c.y.qq.com", track, artist, duration);
            println!(
                "{track}: {:.2}s {:?}",
                start.elapsed().as_secs_f64(),
                result
                    .as_ref()
                    .map(|lyrics| (lyrics.synced, lyrics.lines.len()))
            );
            assert!(result.unwrap().synced);
        }
    }

    #[test]
    fn qq_recovers_from_a_transient_search_failure() {
        let search=serde_json::json!({"code":0,"data":{"song":{"list":[{"songmid":"testMID","songname":"Track","singer":[{"name":"Artist"}],"interval":215}]}}}).to_string();
        let lyric =
            serde_json::json!({"code":0,"lyric":"[00:01.00]第一句\n[00:05.00]第二句"}).to_string();
        let (base, worker) = serve(vec![
            ("502 Bad Gateway", String::new()),
            ("200 OK", search),
            ("200 OK", lyric),
        ]);
        let result = fetch_qqmusic(&base, "Track", "Artist", 215.0).unwrap();
        assert!(result.synced);
        assert_eq!(result.lines.len(), 2);
        worker.join().unwrap();
    }

    #[test]
    fn qq_timeout_retries_once_and_permanent_errors_stay_errors() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            time::Duration,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut stalled, _) = listener.accept().unwrap();
            let mut buffer = [0; 4096];
            stalled.read(&mut buffer).unwrap();
            // 保持第一条连接不响应，第二次请求才返回，真实覆盖五秒读取超时。
            let (mut recovered, _) = listener.accept().unwrap();
            recovered.read(&mut buffer).unwrap();
            write!(
                recovered,
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            )
            .unwrap();
        });
        let started = std::time::Instant::now();
        assert!(request_json_with_retry(&url, &url, true).is_ok());
        assert!(started.elapsed() < Duration::from_secs(8));
        worker.join().unwrap();
        for responses in [
            vec![("503 Service Unavailable", String::new()); 2],
            vec![("403 Forbidden", String::new())],
        ] {
            let (base, worker) = serve(responses);
            assert!(matches!(
                request_json_with_retry(&base, &base, true),
                Err(FetchError::Unavailable(_))
            ));
            worker.join().unwrap();
        }
    }

    use super::*;

    #[test]
    fn krc_short_gaps_hold_previous_line_without_changing_timing() {
        for gap in [20, 390, 1037, 1984, 2126, 2999] {
            let next = 3000 + gap;
            let l = parse_krc(&format!(
                "[1000,2000]<0,2000,0>上一句\n[{next},2000]<0,2000,0>下一句"
            ));
            let next = next as f32 / 1000.0;
            assert!(l.index_at(0.9).is_none());
            for t in [3.0, 3.0 + gap as f32 / 2000.0, next - 0.001] {
                assert_eq!(
                    l.lines[l.index_at(t).unwrap()].text,
                    "上一句",
                    "{gap} 毫秒的行间空隙应保留上一句"
                );
            }
            assert_eq!(l.lines[l.index_at(next).unwrap()].text, "下一句");
            assert_eq!(l.lines[l.index_at(next + 2.0).unwrap()].text, "");
        }
        for gap in [3000, 8000] {
            let l = parse_krc(&format!("[1000,2000]上一句\n[{},2000]下一句", 3000 + gap));
            assert_eq!(l.lines[l.index_at(3.0).unwrap()].text, "");
        }
    }

    #[test]
    fn soda_krc_preserves_real_timing_and_instrumental_gaps() {
        let l =
            parse_krc("[25378,4523]<0,202,0>孤<202,201,0>单\n[34938,5563]<0,202,0>身<202,201,0>边");
        assert!(l.synced);
        assert!((l.lines[0].t - 25.378).abs() < 0.001);
        assert_eq!(l.lines[0].text, "孤单");
        assert_eq!(l.lines[l.index_at(30.0).unwrap()].text, "");
        assert_eq!(l.lines[l.index_at(35.0).unwrap()].text, "身边");
        assert!(!parse_krc("[bad,10]<0,10,0>错").synced);
        assert!(!parse_krc("纯文本歌词").synced);
        assert_eq!(parse_krc("[00:01.20]正文").lines[0].text, "正文");
    }

    #[test]
    #[ignore = "需要实际访问外部歌词服务"]
    fn live_reference_track() {
        let result = fetch("Never Gonna Give You Up", "Rick Astley", 213.0);
        println!(
            "reference: {:?}",
            result.as_ref().map(|l| (l.synced, l.lines.len()))
        );
        assert!(result.is_ok());
    }

    #[test]
    #[ignore = "需要实际访问外部歌词服务"]
    fn live_web_player_track() {
        let result = fetch("スパークル (movie ver.)", "RADWIMPS", 534.0);
        println!(
            "web-player: {:?}",
            result.as_ref().map(|l| (l.synced, l.lines.len()))
        );
        assert!(result.unwrap().synced);
    }

    #[test]
    #[ignore = "需要实际访问外部歌词服务"]
    fn live_chinese_tracks() {
        for (title, artist, duration) in
            [("稀客", "杨千嬅", 190.0), ("阿拉斯加海湾", "蓝心羽", 241.0)]
        {
            let lyrics = fetch_with_sources(
                Some("https://music.163.com"),
                Some("https://c.y.qq.com"),
                Some("https://lrclib.net"),
                title,
                artist,
                duration,
            )
            .unwrap();
            assert!(lyrics.synced);
            let first = lyrics.index_at(30.0).unwrap();
            let later = lyrics.index_at(90.0).unwrap();
            println!(
                "{title} / {artist}: {} 条时间戳，30 秒行号 {first}，90 秒行号 {later}",
                lyrics.lines.len()
            );
            assert!(later > first, "歌词应随播放进度前进");
        }
    }

    #[test]
    fn matching_rejects_covers_wrong_titles_and_other_versions() {
        let items = serde_json::json!([
            {"id":1,"name":"Track","artists":[{"name":"Cover Artist"}],"duration":120000},
            {"id":2,"name":"Different Track","artists":[{"name":"Artist"}],"duration":120000},
            {"id":3,"name":"Track (Live)","artists":[{"name":"Artist"}],"duration":120000},
            {"id":4,"name":"Track","artists":[{"name":"Artist"}],"duration":200000},
            {"id":5,"name":"Track","artists":[{"name":"Artist"}],"duration":121000},
            {"id":6,"name":"Track","ar":[{"name":"Artist"}],"dt":122000}
        ]);
        assert_eq!(
            netease_candidates(items.as_array().unwrap(), "Track", "Artist", 120.0),
            vec![5, 6]
        );
    }

    fn serve(responses: Vec<(&'static str, String)>) -> (String, std::thread::JoinHandle<()>) {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for (status, body) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0; 4096];
                let _ = stream.read(&mut buf).unwrap();
                write!(stream,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
        });
        (base, worker)
    }

    #[test]
    fn fallback_checks_identity_even_when_wrong_recording_has_exact_duration() {
        let candidates = serde_json::json!([
            {"id":1,"name":"合唱","artists":[{"name":"甲"},{"name":"丙"}],"duration":120000},
            {"id":2,"name":"合唱","artists":[{"name":"乙"},{"name":"甲"}],"duration":120000}
        ]);
        assert_eq!(
            netease_candidates(candidates.as_array().unwrap(), "合唱", "甲/乙", 120.0),
            vec![2]
        );
        for (name, artist) in [
            ("Other Track", "Artist"),
            ("Track (Live)", "Artist"),
            ("Track (movie ver.)", "Artist"),
            ("Track", "Cover Artist"),
            ("Track", ""),
        ] {
            let rows = serde_json::json!([{"trackName":name,"artistName":artist,"duration":120,"syncedLyrics":"[00:01.00]不应采用"}]);
            let (base, worker) = serve(vec![("200 OK", rows.to_string())]);
            assert_eq!(
                fetch_from(&base, "Track", "Artist", 120.0).unwrap_err(),
                FetchError::NotFound
            );
            worker.join().unwrap();
        }
        let rows = serde_json::json!([{"trackName":"Track","artistName":"乙、甲","duration":120,"syncedLyrics":"[00:01.00]正确歌词"}]);
        let (base, worker) = serve(vec![("200 OK", rows.to_string())]);
        assert_eq!(
            fetch_from(&base, "Track", "甲/乙", 120.0).unwrap().lines[0].text,
            "正确歌词"
        );
        worker.join().unwrap();
    }

    #[test]
    fn online_resolver_uses_a_working_source_when_the_other_is_down() {
        let search=serde_json::json!({"code":200,"result":{"songs":[{"id":5,"name":"Track","artists":[{"name":"Artist"}],"duration":120000}]}}).to_string();
        let lyric =
            serde_json::json!({"code":200,"lrc":{"lyric":"[00:01.00]first\n[00:05.00]second"}})
                .to_string();
        let (netease, worker) = serve(vec![("200 OK", search), ("200 OK", lyric)]);
        // 不可达的备用地址不应影响主源正常返回。
        assert!(
            fetch_with_sources(
                Some(&netease),
                Some("http://127.0.0.1:1"),
                Some("http://127.0.0.1:1"),
                "Track",
                "Artist",
                120.0
            )
            .unwrap()
            .synced
        );
        worker.join().unwrap();
        let (netease, first) = serve(vec![("503 Service Unavailable", String::new())]);
        let (lrclib,second)=serve(vec![("200 OK",r#"[{"trackName":"Track","artistName":"Artist","duration":120,"syncedLyrics":"[00:01.00]first\n[00:05.00]second"}]"#.into())]);
        assert!(
            fetch_with_sources(
                Some(&netease),
                Some("http://127.0.0.1:1"),
                Some(&lrclib),
                "Track",
                "Artist",
                120.0
            )
            .unwrap()
            .synced
        );
        first.join().unwrap();
        second.join().unwrap();
    }

    #[test]
    fn netease_song_id_fetches_lyrics_without_a_search_request() {
        let lyric =
            serde_json::json!({"code":200,"lrc":{"lyric":"[00:01.00]第一句\n[00:05.00]第二句"}})
                .to_string();
        let (base, worker) = serve(vec![("200 OK", lyric)]);
        let lyrics = fetch_netease_song(&base, 123).unwrap();
        assert!(lyrics.synced);
        assert_eq!(lyrics.lines.len(), 2);
        worker.join().unwrap();
    }

    #[test]
    fn cloud_duration_upgrades_old_lyrics_and_checks_ids() {
        let path = std::env::temp_dir().join(format!("jino-repair-{}-{:?}.lrc",
            std::process::id(), std::thread::current().id()));
        let old = "[ar:Demo]\n[00:00.20]A\n[00:03.789]B\n";
        std::fs::write(&path, old).unwrap();
        let row = serde_json::json!({"id":27,"name":"Song","ar":[{"name":"Demo"}],"dt":184500});
        let (base, worker) = serve(vec![
            ("200 OK", serde_json::json!({"code":200,"result":{"songs":[row.clone()]}}).to_string()),
            ("200 OK", serde_json::json!({"code":200,"songs":[row.clone()]}).to_string()),
            ("200 OK", serde_json::json!({"code":200,"songs":[row]}).to_string()),
        ]);
        let seconds = catalog::lookup_duration(&base,"Song","Demo",None,3.789).unwrap().unwrap();
        assert_eq!(seconds,184.5);
        assert_eq!(catalog::lookup_duration(&base,"Song","Demo",Some(27),3.789).unwrap(),Some(seconds));
        assert_eq!(catalog::lookup_duration(&base,"Song","Demo",Some(42),3.789).unwrap(),None);
        worker.join().unwrap();
        cache::attach_duration(&path, seconds);
        cache::attach_duration(&path, seconds);
        let upgraded = read_cache(&path).unwrap();
        assert_eq!(upgraded.recording_seconds,Some(seconds));
        assert_eq!(std::fs::read_to_string(&path).unwrap(),format!("[jino-duration:184.5]\n{old}"));
        assert!(DurationRepair::prepare("QQMusic.exe","Song","Demo",0.,Some(27)).is_none());
        assert!(DurationRepair::prepare("cloudmusic.exe","Song","Demo",150.,Some(27)).is_none());
        assert!(DurationRepair::prepare("cloudmusic.exe","Song","Demo",0.,Some(27)).is_some());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    #[ignore = "Live public NetEase catalogue fixture, no local playback data"]
    fn live_cloud_runtime_fixture() {
        let base = "https://music.163.com";
        let artist = "冯沁苑(买辣椒也用券)";
        let expected = Some(325.868);
        for id in [None, Some(1330348068)] {
            let total = catalog::lookup_duration(base, "起风了", artist, id, 310.).unwrap();
            assert_eq!(total, expected);
        }
    }

    #[test]
    fn cached_lyrics_preserve_timing_and_invalid_caches_are_ignored() {
        let path = std::env::temp_dir().join(format!(
            "daozai-lrc-cache-{}-{:?}.lrc",
            std::process::id(),
            std::thread::current().id()
        ));
        let mut expected = parse_lrc("[00:01.234]first\n[00:12.567]second\n[01:03.891]third");
        write_cache(&path, &expected);
        assert!(read_cache(&path).unwrap().recording_seconds.is_none());
        expected.recording_seconds = Some(190.125);
        write_cache(&path, &expected);
        let cached = read_cache(&path).unwrap();
        assert_eq!(cached.recording_seconds, expected.recording_seconds);
        assert_eq!(cached.lines.len(), expected.lines.len());
        for (a, b) in cached.lines.iter().zip(&expected.lines) {
            assert_eq!(a.text, b.text);
            assert!((a.t - b.t).abs() < 0.002);
        }
        std::fs::write(&path, "broken cache").unwrap();
        assert!(read_cache(&path).is_none());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn parser_keeps_fractional_colon_times_and_rejects_invalid_timing() {
        let lyrics =
            parse_lrc("[00:12:35]first\n[00:NaN]invalid\n[00:61.00]invalid\n[00:12:35:10]invalid");
        assert_eq!(lyrics.lines.len(), 1);
        assert!((lyrics.lines[0].t - 12.35).abs() < 0.001);
    }

    #[test]
    fn parses_and_sorts_lrc() {
        let raw = "[00:12.50]second\n[00:01.00]first\n[00:20:00]third";
        let l = parse_lrc(raw);
        assert_eq!(l.lines.len(), 3);
        assert_eq!(l.lines[0].text, "first");
        assert_eq!(l.lines[1].text, "second");
        assert!((l.lines[2].t - 20.0).abs() < 1e-3);
        assert!(l.synced);
    }

    #[test]
    fn index_at_tracks_position() {
        let l = parse_lrc("[00:01.00]a\n[00:05.00]b\n[00:09.00]c");
        assert_eq!(l.index_at(0.0), None);
        assert_eq!(l.index_at(6.0), Some(1));
        assert_eq!(l.index_at(100.0), Some(2));
    }

    #[test]
    fn plain_lyrics_have_no_invented_timing() {
        let l = from_plain("one\ntwo\n\nthree");
        assert_eq!(l.lines.len(), 3);
        assert!(!l.synced);
        assert!(l.lines.iter().all(|line| line.t == 0.0));
    }

    #[test]
    fn title_fallback_keeps_meaningful_versions() {
        assert_eq!(
            clean_title("スパークル (movie ver.)"),
            "スパークル (movie ver.)"
        );
        assert_eq!(clean_title("Track (Official Music Video)"), "Track");
        assert_eq!(clean_title("Track (Live)"), "Track (Live)");
    }

    #[test]
    fn matching_prefers_synced_lyrics_and_rejects_other_versions() {
        let items = serde_json::json!([
            {"duration":534,"plainLyrics":"plain"},
            {"duration":535,"syncedLyrics":"[00:01.00]first\n[00:05.00]second"},
            {"duration":200,"syncedLyrics":"[00:01.00]wrong version"}
        ]);
        let result = lyrics_from_items(items.as_array().unwrap(), "Track", 534.0).unwrap();
        assert!(result.synced);
        assert_eq!(result.lines[0].text, "first");
        assert_eq!(
            lyrics_from_items(&[items[2].clone()], "Track", 534.0).unwrap_err(),
            FetchError::NotFound
        );
    }

    #[test]
    fn http_search_and_network_errors_are_distinct_from_missing_lyrics() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        for (status, body, expected) in [
            (
                "200 OK",
                r#"[{"trackName":"Track Name","artistName":"Artist","duration":120,"syncedLyrics":"[00:01.00]first"}]"#,
                0,
            ),
            ("200 OK", "[]", 1),
            ("502 Bad Gateway", "", 2),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let worker = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0; 4096];
                let n = stream.read(&mut buf).unwrap();
                let request = String::from_utf8_lossy(&buf[..n]);
                assert!(request.contains("track_name=Track%20Name&artist_name=Artist"));
                write!(stream,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            });
            let result = fetch_from(&base, "Track Name", "Artist", 120.0);
            worker.join().unwrap();
            match expected {
                0 => assert!(result.unwrap().synced),
                1 => assert_eq!(result.unwrap_err(), FetchError::NotFound),
                _ => assert!(matches!(result, Err(FetchError::Unavailable(_)))),
            }
        }
    }

    #[test]
    fn netease_text_lyrics_with_timed_credits_are_not_treated_as_synced() {
        // 网易云「暂无自动滚动」：只有署名带时间，正文没有时间戳。
        let raw = "[00:00.000] 作词 : 陈玥凝\n[00:01.000] 作曲 : 何佩欣\n第一句正文\n第二句正文\n";
        let lyrics = lyrics_from_text(raw);
        assert!(!lyrics.synced, "只有署名带时间时不能在岛上冒充同步歌词");
        assert_eq!(
            lyrics
                .lines
                .iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>(),
            ["作词 : 陈玥凝", "作曲 : 何佩欣", "第一句正文", "第二句正文"]
        );
        let json = "{\"t\":0,\"c\":[{\"tx\":\"作词: \"},{\"tx\":\"某人\"}]}\n正文";
        assert_eq!(
            lyrics_from_text(json)
                .lines
                .iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>(),
            ["正文"]
        );
        let synced = lyrics_from_text("[00:00.00] 作词 : 甲\n[00:12.00]第一句\n[00:15.00]第二句");
        assert!(
            synced.synced && synced.lines.len() == 3,
            "正常同步歌词保留署名行与时间"
        );
    }

    #[test]
    fn netease_plain_only_song_falls_back_to_other_sources_for_synced_lyrics() {
        let search=serde_json::json!({"code":200,"result":{"songs":[{"id":7,"name":"Track","artists":[{"name":"Artist"}],"duration":120000}]}}).to_string();
        let plain = serde_json::json!({"code":200,"lrc":{"lyric":"只有文本\n第二行"}}).to_string();
        let (netease, first) = serve(vec![("200 OK", search), ("200 OK", plain)]);
        let rows=serde_json::json!([{"trackName":"Track","artistName":"Artist","duration":120,"syncedLyrics":"[00:01.00]同步歌词"}]).to_string();
        let (lrclib, second) = serve(vec![("200 OK", rows)]);
        let lyrics = fetch_with_sources(
            Some(&netease),
            Some("http://127.0.0.1:1"),
            Some(&lrclib),
            "Track",
            "Artist",
            120.0,
        )
        .unwrap();
        assert!(lyrics.synced);
        assert_eq!(lyrics.lines[0].text, "同步歌词");
        first.join().unwrap();
        second.join().unwrap();
        // 其他来源都没有同步歌词时退回网易云的文本歌词，不报错。
        let search=serde_json::json!({"code":200,"result":{"songs":[{"id":7,"name":"Track","artists":[{"name":"Artist"}],"duration":120000}]}}).to_string();
        let plain = serde_json::json!({"code":200,"lrc":{"lyric":"只有文本"}}).to_string();
        let (netease, worker) = serve(vec![("200 OK", search), ("200 OK", plain)]);
        let lyrics =
            fetch_with_sources(Some(&netease), None, None, "Track", "Artist", 120.0).unwrap();
        assert!(!lyrics.synced);
        assert_eq!(lyrics.lines[0].text, "只有文本");
        worker.join().unwrap();
    }

    #[test]
    fn netease_search_retries_with_title_only_when_combined_query_misses() {
        let empty = serde_json::json!({"code":200,"result":{"songCount":0}}).to_string();
        let found=serde_json::json!({"code":200,"result":{"songs":[{"id":9,"name":"Track","artists":[{"name":"甲"},{"name":"乙"}],"duration":120000}]}}).to_string();
        let lyric =
            serde_json::json!({"code":200,"lrc":{"lyric":"[00:01.00]正确歌词"}}).to_string();
        let (base, worker) = serve(vec![
            ("200 OK", empty),
            ("200 OK", found),
            ("200 OK", lyric),
        ]);
        assert!(
            fetch_netease(&base, "Track", "甲 / 乙", 120.0)
                .unwrap()
                .synced
        );
        worker.join().unwrap();
        let (base, worker) = serve(vec![(
            "200 OK",
            serde_json::json!({"code":200,"nolyric":true}).to_string(),
        )]);
        assert_eq!(
            fetch_netease_song(&base, 1).unwrap_err(),
            FetchError::NotFound
        );
        worker.join().unwrap();
    }

    #[test]
    fn same_song_ignores_separator_and_feature_spelling_but_not_other_tracks() {
        assert!(same_song("花见渡月", "何佩欣", "花见渡月", "何佩欣"));
        assert!(same_song("Track", "甲 / 乙", "Track", "乙/甲"));
        assert!(same_song("Track (feat. 乙)", "甲", "Track", "甲、乙"));
        assert!(same_song("Track", "", "Track", "甲"));
        assert!(!same_song("Track (Live)", "甲", "Track", "甲"));
        assert!(!same_song("Track", "甲", "Track", "丙"));
    }

    #[test]
    fn player_reporting_lead_artist_only_still_matches_collaboration() {
        // #202：网易云系统会话只报「雄之助」，候选署名是「雄之助、WaMi」。
        let items = serde_json::json!([
            {"id":1822506511,"name":"Loop","artists":[{"name":"雄之助"},{"name":"WaMi"}],"duration":185000},
            {"id":1,"name":"Loop","artists":[{"name":"RHYM"}],"duration":185000},
            {"id":2,"name":"Loop (Live)","artists":[{"name":"雄之助"}],"duration":185000}
        ]);
        assert_eq!(
            netease_candidates(items.as_array().unwrap(), "Loop", "雄之助", 185.0),
            vec![1822506511]
        );
        assert!(
            netease_candidates(items.as_array().unwrap(), "Loop", "雄之助", 240.0).is_empty(),
            "时长约束不变"
        );
        assert!(
            netease_candidates(items.as_array().unwrap(), "Loop", "WaMi、别人", 185.0).is_empty(),
            "播放侧多位歌手时不放宽"
        );
        // 有完全相同署名的候选时只用它，不混入合唱版。
        let both = serde_json::json!([
            {"id":3,"name":"Loop","artists":[{"name":"雄之助"},{"name":"WaMi"}],"duration":185000},
            {"id":4,"name":"Loop","artists":[{"name":"雄之助"}],"duration":185000}
        ]);
        assert_eq!(
            netease_candidates(both.as_array().unwrap(), "Loop", "雄之助", 185.0),
            vec![4]
        );
        // 歌名带 feat 的严格用例保持拒绝。
        let strict = serde_json::json!([{"id":5,"name":"Track","artists":[{"name":"Artist"},{"name":"Guest"},{"name":"Other"}],"duration":120000}]);
        assert!(netease_candidates(
            strict.as_array().unwrap(),
            "Track (feat. Guest)",
            "Artist",
            120.0
        )
        .is_empty());
        // LRCLIB 同样处理。
        let lrclib = vec![
            serde_json::json!({"trackName":"Loop","artistName":"雄之助, WaMi"}),
            serde_json::json!({"trackName":"Loop","artistName":"RHYM"}),
        ];
        let found = lrclib_matches(lrclib, "Loop", &song_identity("Loop", "雄之助"));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["artistName"], "雄之助, WaMi");
    }

    #[test]
    #[ignore = "联网：按 #202 的播放信息（只有主艺人）真实查询网易云、QQ 音乐、LRCLIB"]
    fn live_lead_artist_only_finds_collaboration_lyrics() {
        let lyrics = fetch("Loop", "雄之助", 0.0).expect("应能找到 Loop - 雄之助、WaMi 的歌词");
        println!("找到 {} 行，同步={}", lyrics.lines.len(), lyrics.synced);
        assert!(lyrics.synced && !lyrics.lines.is_empty());
    }

    #[test]
    fn song_relation_separates_fill_ins_from_other_songs() {
        assert_eq!(song_relation("Track", "甲", "Track", "甲"), Some(true));
        assert_eq!(
            song_relation("Track", "", "Track", "甲"),
            Some(true),
            "歌手从空补全仍是同一首"
        );
        assert_eq!(
            song_relation("Track", "甲 / 乙", "Track", "乙、甲"),
            Some(true)
        );
        assert_eq!(
            song_relation("有点甜", "汪苏泷", "有点甜", "汪苏泷、BY2"),
            Some(false),
            "单人署名补全为合唱"
        );
        assert_eq!(
            song_relation("有点甜", "汪苏泷、BY2", "有点甜", "汪苏泷"),
            Some(false)
        );
        assert_eq!(song_relation("Track", "甲", "Track", "丙"), None);
        assert_eq!(
            song_relation("Track", "甲、乙", "Track", "甲、丙"),
            None,
            "部分重叠不算补全"
        );
        assert_eq!(
            song_relation("Track (Live)", "甲", "Track", "甲"),
            None,
            "不同版本是不同歌曲"
        );
        assert_eq!(song_relation("", "甲", "", "甲"), None);
    }

    #[test]
    fn confirmed_missing_lyrics_are_remembered_for_a_week_but_failures_are_not() {
        let path = std::env::temp_dir().join(format!(
            "daozai-negative-{}-{:?}.lrc",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_file(negative_path(&path));
        assert!(read_negative(&path).is_none());
        write_negative(&path, None);
        assert_eq!(
            read_negative(&path).unwrap().unwrap_err(),
            FetchError::NotFound
        );
        write_negative(&path, Some(&from_plain("第一行\n第二行")));
        let plain = read_negative(&path).unwrap().unwrap();
        assert!(!plain.synced);
        assert_eq!(plain.lines.len(), 2);
        // 超过 7 天视为过期，重新联网查询。
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(negative_path(&path))
            .unwrap();
        file.set_modified(
            std::time::SystemTime::now() - NEGATIVE_TTL - std::time::Duration::from_secs(60),
        )
        .unwrap();
        drop(file);
        assert!(read_negative(&path).is_none());
        std::fs::remove_file(negative_path(&path)).unwrap();
        // 有来源断网时标记失败，调用方不会把「没找到」缓存下来。
        let rows = serde_json::json!([]).to_string();
        let (lrclib, worker) = serve(vec![("200 OK", rows)]);
        let (result, failed) = fetch_with_sources_detail(
            Some("http://127.0.0.1:1"),
            None,
            Some(&lrclib),
            "Track",
            "Artist",
            120.0,
        );
        assert!(result.is_err());
        assert!(failed, "网易云不可达时不能确认没有歌词");
        worker.join().unwrap();
        let (lrclib, worker) = serve(vec![("200 OK", "[]".into())]);
        let (result, failed) =
            fetch_with_sources_detail(None, None, Some(&lrclib), "Track", "Artist", 120.0);
        assert_eq!(result.unwrap_err(), FetchError::NotFound);
        assert!(!failed);
        worker.join().unwrap();
    }

    #[test]
    fn manual_retry_skips_remembered_missing_lyrics_only_during_that_query() {
        let path = std::env::temp_dir().join(format!(
            "daozai-manual-{}-{:?}.lrc",
            std::process::id(),
            std::thread::current().id()
        ));
        write_negative(&path, None);
        assert!(read_negative(&path).is_some());
        {
            let _skip = SkipNegative::set(true);
            assert!(read_negative(&path).is_none(), "手动重试应跳过无歌词记录");
        }
        assert!(
            read_negative(&path).is_some(),
            "查询结束后恢复使用无歌词记录"
        );
        std::fs::remove_file(negative_path(&path)).unwrap();
    }

    #[test]
    fn lookup_steps_are_traced_for_the_local_diagnostic_log() {
        take_trace();
        let (lrclib, worker) = serve(vec![("200 OK", "[]".into())]);
        let _ = fetch_with_sources_detail(None, None, Some(&lrclib), "Track", "Artist", 120.0);
        worker.join().unwrap();
        assert_eq!(take_trace(), vec!["LRCLIB:未找到".to_string()]);
        for _ in 0..100 {
            trace(|| "步骤".into());
        }
        assert_eq!(take_trace().len(), TRACE_LIMIT, "单次记录有上限");
        assert!(take_trace().is_empty());
    }

    #[test]
    fn korean_and_japanese_romanization_is_recognized_without_flagging_real_lyrics() {
        let roman=parse_lrc("[00:01.00]Hoksi ireon na ttaeme himdeureonni\n[00:04.00]Amu daedap eomneun neo\n[00:07.00]Babocheoreom wae\n[00:10.00]Neoreul jiuji mothae");
        let hangul=parse_lrc("[00:01.00]혹시 이런 나 땜에 힘들었니\n[00:04.00]아무 대답 없는 너\n[00:07.00]바보처럼 왜\n[00:10.00]너를 지우지 못해");
        let mixed=parse_lrc("[00:01.00]Baby you know 너를 지우지 못해\n[00:04.00]I just can't let you go 바보처럼 왜\n[00:07.00]Oh oh oh yeah yeah\n[00:10.00]아무 대답 없는 너");
        assert!(romanized("눈,코,입 (EYES,NOSE,LIPS)", &roman));
        assert!(!romanized("눈,코,입 (EYES,NOSE,LIPS)", &hangul));
        assert!(!romanized("눈,코,입", &mixed), "夹杂英文的韩文歌词仍是原文");
        assert!(
            !romanized("Dynamite", &roman),
            "英文歌名的歌曲不做判断，避免把英文歌当成音译"
        );
        assert!(romanized("さくらんぼ",&parse_lrc("[00:01.00]Ai shiteru no hibiki dake de\n[00:05.00]Tsuyoku nareru ki ga shita yo\n[00:09.00]Sasayaka na shiawase")));
        assert!(
            !romanized("눈,코,입", &parse_lrc("[00:01.00]Eyes")),
            "字数太少不判断"
        );
    }

    #[test]
    fn romanized_lyrics_are_only_a_fallback_and_never_cached() {
        let title = "눈,코,입 (EYES,NOSE,LIPS)";
        let roman = r#"[{"trackName":"눈,코,입 (EYES,NOSE,LIPS)","artistName":"TAEYANG","duration":229,"syncedLyrics":"[00:01.00]Hoksi ireon na ttaeme himdeureonni\n[00:04.00]Amu daedap eomneun neo\n[00:07.00]Babocheoreom wae neoreul jiuji mothae"}]"#;
        let both = r#"[{"trackName":"눈,코,입 (EYES,NOSE,LIPS)","artistName":"TAEYANG","duration":229,"syncedLyrics":"[00:01.00]Hoksi ireon na ttaeme himdeureonni\n[00:04.00]Amu daedap eomneun neo\n[00:07.00]Babocheoreom wae neoreul jiuji mothae"},
            {"trackName":"눈,코,입 (EYES,NOSE,LIPS)","artistName":"TAEYANG","duration":235,"syncedLyrics":"[00:01.00]혹시 이런 나 땜에 힘들었니\n[00:04.00]아무 대답 없는 너"}]"#;
        // 同一来源里原文优先，即使罗马音版本时长更接近。
        let (base, worker) = serve(vec![("200 OK", both.into())]);
        assert_eq!(
            fetch_from(&base, title, "TAEYANG", 229.0).unwrap().lines[0].text,
            "혹시 이런 나 땜에 힘들었니"
        );
        worker.join().unwrap();
        // 只有罗马音时仍可显示，作为最后的备选。
        let (base, worker) = serve(vec![("200 OK", roman.into())]);
        let (result, _) =
            fetch_with_sources_detail(None, None, Some(&base), title, "TAEYANG", 229.0);
        assert!(romanized(title, &result.unwrap()));
        worker.join().unwrap();
        // 前面的来源（网易云）给出罗马音时，继续向后（QQ 音乐）找原文。
        let search=serde_json::json!({"code":200,"result":{"songs":[{"id":3,"name":title,"artists":[{"name":"TAEYANG"}],"duration":229000}]}}).to_string();
        let lyric=serde_json::json!({"code":200,"lrc":{"lyric":"[00:01.00]Hoksi ireon na ttaeme himdeureonni\n[00:04.00]Amu daedap eomneun neo\n[00:07.00]Babocheoreom wae neoreul jiuji mothae"}}).to_string();
        let (netease, first) = serve(vec![("200 OK", search), ("200 OK", lyric)]);
        let search=serde_json::json!({"code":0,"data":{"song":{"list":[{"songmid":"abc","songname":title,"singer":[{"name":"TAEYANG"}],"interval":229}]}}}).to_string();
        let lyric=serde_json::json!({"code":0,"lyric":"[00:01.00]혹시 이런 나 땜에 힘들었니\n[00:04.00]아무 대답 없는 너"}).to_string();
        let (qq, second) = serve(vec![("200 OK", search), ("200 OK", lyric)]);
        take_trace();
        let (result, _) =
            fetch_with_sources_detail(Some(&netease), Some(&qq), None, title, "TAEYANG", 229.0);
        assert_eq!(result.unwrap().lines[0].text, "혹시 이런 나 땜에 힘들었니");
        first.join().unwrap();
        second.join().unwrap();
        assert!(take_trace()[0].ends_with("(罗马音)"), "诊断日志标明罗马音");
        // 已缓存的罗马音版本会被忽略。
        let path = std::env::temp_dir().join(format!("daozai-roman-{}.lrc", std::process::id()));
        write_cache(&path,&parse_lrc("[00:01.00]Hoksi ireon na ttaeme himdeureonni\n[00:04.00]Amu daedap eomneun neo\n[00:07.00]Babocheoreom wae neoreul jiuji mothae"));
        assert!(read_cache(&path)
            .filter(|lyrics| !romanized(title, lyrics))
            .is_none());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn urlencode_escapes_spaces_and_symbols() {
        assert_eq!(urlencode("a b&c"), "a%20b%26c");
    }
}
