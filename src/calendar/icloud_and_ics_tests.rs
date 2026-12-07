    use super::*;

    #[test]
    fn new_providers_round_trip_and_custom_server_is_validated() {
        for p in Provider::ALL { assert_eq!(Provider::parse(p.key()), p); }
        assert!(Provider::ICloud.all_calendars() && !Provider::Feishu.all_calendars());
        assert_eq!(normalize_server("cloud.example.com/remote.php/dav").as_deref(), Some("https://cloud.example.com/remote.php/dav"));
        assert_eq!(normalize_server("webcal://p01-caldav.icloud.com/x").as_deref(), Some("https://p01-caldav.icloud.com/x"));
        assert!(normalize_server("http://example.com/dav").is_none(), "非本机地址必须 https");
        assert!(normalize_server("http://127.0.0.1:5232/").is_some());
        assert!(normalize_server("https://user:pw@example.com/").is_none());
        assert!(normalize_server("  ").is_none());
        let cfg = Config { provider: Provider::Custom, username: "me".into(), href: None, server: Some("https://dav.example.com/".into()) };
        let back = decode_config(&encode_config(&cfg)).unwrap();
        assert_eq!(back, cfg);
    }

    #[test]
    fn icloud_may_move_to_partition_hosts_but_others_stay_same_origin() {
        let base = url::Url::parse("https://caldav.icloud.com/").unwrap();
        let part = url::Url::parse("https://p52-caldav.icloud.com/1234/calendars/home/").unwrap();
        assert!(same_service(Provider::ICloud, &part, &base));
        assert!(!same_service(Provider::ICloud, &url::Url::parse("https://evil.example.com/").unwrap(), &base));
        assert!(!same_service(Provider::ICloud, &url::Url::parse("http://p52-caldav.icloud.com/").unwrap(), &base));
        assert!(!same_service(Provider::Custom, &part, &url::Url::parse("https://dav.example.com/").unwrap()));
    }

    #[test]
    fn event_calendars_skip_reminder_lists_and_inbox() {
        let xml = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
<d:response><d:href>/1234/calendars/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
<d:response><d:href>/1234/calendars/home/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
<c:supported-calendar-component-set><c:comp name="VEVENT"/></c:supported-calendar-component-set></d:prop></d:propstat></d:response>
<d:response><d:href>/1234/calendars/tasks/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
<c:supported-calendar-component-set><c:comp name="VTODO"/></c:supported-calendar-component-set></d:prop></d:propstat></d:response>
<d:response><d:href>/1234/calendars/work/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/><c:calendar/></d:resourcetype></d:prop></d:propstat></d:response>
<d:response><d:href>/1234/calendars/inbox/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/><c:schedule-inbox/></d:resourcetype></d:prop></d:propstat></d:response>
</d:multistatus>"#;
        assert_eq!(event_calendars(xml, "https://p52-caldav.icloud.com/1234/calendars/"),
            vec!["https://p52-caldav.icloud.com/1234/calendars/home/".to_string(), "https://p52-caldav.icloud.com/1234/calendars/work/".to_string()]);
    }

    #[test]
    fn ics_file_events_expand_weekly_repeats() {
        let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Apple Inc.//macOS//EN\r\nBEGIN:VEVENT\r\nUID:apple-1\r\nSUMMARY:周会 & 复盘\r\nDTSTART:20261102T020000Z\r\nDTEND:20261102T030000Z\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:apple-2\r\nSUMMARY:体检\r\nDTSTART;VALUE=DATE:20261110\r\nDTEND;VALUE=DATE:20261111\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let lo = chrono::DateTime::parse_from_rfc3339("2026-11-01T00:00:00Z").unwrap().with_timezone(&chrono::Utc);
        let hi = chrono::DateTime::parse_from_rfc3339("2027-01-01T00:00:00Z").unwrap().with_timezone(&chrono::Utc);
        let events = events_from_ics(ics, lo, hi).unwrap();
        assert_eq!(events.iter().filter(|e| e.title == "周会 & 复盘").count(), 3);
        assert!(events.iter().any(|e| e.title == "体检" && e.all_day));
        assert!(events_from_ics("hello", lo, hi).is_err());
    }
