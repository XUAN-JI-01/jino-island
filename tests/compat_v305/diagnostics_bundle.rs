// V3.0.5 compatibility fixtures; see LICENSE.
    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn archive_keeps_allowed_logs_and_redacts_paths_without_reading_credentials() {
            let root = std::env::temp_dir().join(format!(
                "daozai-diagnostics-fixture-{}-{}",
                std::process::id(),
                chrono::Utc::now().timestamp_nanos_opt().unwrap()
            ));
            let diag = root.join("diagnostics");
            fs::create_dir_all(&diag).unwrap();
            let account_dir = r"C:\Users\Fixture";
            let raw_path = r"c:\users\fixture\Player\player.exe";
            fs::write(
                diag.join("resources.log"),
                json!({"Path":raw_path}).to_string(),
            )
            .unwrap();
            fs::write(diag.join("frames.log"), raw_path).unwrap();
            fs::write(diag.join("frames.previous.log"), "previous").unwrap();
            fs::write(diag.join("music-gaps.log"), "missing album").unwrap();
            fs::write(diag.join("credentials.json"), "synthetic-oauth-token").unwrap();
            fs::write(root.join("settings.txt"), "dock=left\nlyrics_enabled=1\nnotifications=some-secret\nemail=private@example.test\nvisible_pages=11111111101\npage_order=10,0,1,2,3,4,5,6,7,8,9\npage_order=11\nvisible_pages=111111111111").unwrap();

            let mut snapshot = Map::from_iter([("Path".into(), json!(raw_path))]);
            environment::record_media_query(
                &mut snapshot,
                Err(crate::smtc::MediaQueryError::windows(
                    "GetSessions",
                    windows::core::Error::from_hresult(windows::core::HRESULT(0x80070005u32 as i32)),
                )),
            );
            let masks = [("USERPROFILE", account_dir.into())];
            assert!(save(&root, &diag.join("frames.log"), snapshot.clone(), &masks).is_err());
            let output = root.join("out");
            let archive = save(&root, &output, snapshot, &masks).unwrap();
            assert_eq!(fs::read_dir(&output).unwrap().count(), 1);
            {
                let mut zip = zip::ZipArchive::new(fs::File::open(archive).unwrap()).unwrap();
                let mut text = |name: &str| {
                    let mut body = String::new();
                    zip.by_name(name)
                        .unwrap()
                        .read_to_string(&mut body)
                        .unwrap();
                    body
                };
                let resources: Value = serde_json::from_str(&text("resources.log")).unwrap();
                assert_eq!(resources["Path"], r"%USERPROFILE%\Player\player.exe");
                assert_eq!(text("frames.log"), r"%USERPROFILE%\Player\player.exe");
                assert_eq!(text("frames.previous.log"), "previous");
                assert_eq!(text("music-gaps.log"), "missing album");
                let environment: Value = serde_json::from_str(&text("environment.json")).unwrap();
                assert_eq!(environment["Path"], r"%USERPROFILE%\Player\player.exe");
                assert_eq!(environment["MediaQuery"], "无法读取系统媒体会话");
                assert_eq!(environment["MediaQueryError"], json!({
                    "Stage": "GetSessions", "Kind": "WindowsError", "HRESULT": "0x80070005"
                }));
                assert!(environment.get("MediaSessions").is_none());
                assert_eq!(environment["DisplaySettings"], json!(["dock=left"]));
                assert_eq!(
                    environment["FeatureSettings"],
                    json!([
                        "lyrics_enabled=1",
                        "visible_pages=11111111101",
                        "page_order=10,0,1,2,3,4,5,6,7,8,9"
                    ])
                );
                assert!(environment["MissingLogs"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("lyrics.log")));
                assert!(zip.by_name("credentials.json").is_err());
                assert!(zip.by_name("settings.txt").is_err());
            }
            fs::remove_dir_all(root).unwrap();
        }
    }
