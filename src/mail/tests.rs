
/// multipart/alternative 邮件必须同时保留 text/plain 与 text/html 原文，
/// 否则排版层只能拿到被压平的纯文本。
#[test]
fn multipart_message_keeps_html_original(){
    let raw=b"From: Team <team@example.com>\r\nSubject: Weekly\r\n\
Content-Type: multipart/alternative; boundary=\"b\"\r\n\r\n\
--b\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nWeekly  Flat text\r\n\
--b\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<h1>Weekly</h1><ul><li>Flat text</li></ul>\r\n--b--\r\n";
    let parsed=super::parse_message(raw);
    assert!(!parsed.text.trim().is_empty(),"text/plain 仍要保留作摘要与兜底");
    assert!(parsed.html.contains("<h1>"),"HTML 原文必须保留");
    let lines=crate::mail_format::lines(&parsed.html,&parsed.text);
    assert_eq!(lines[0].kind,crate::mail_format::Kind::Title,"真实邮件应走 HTML 排版");
    assert!(lines.iter().any(|l|l.kind==crate::mail_format::Kind::Bullet));
}
#[test]
fn quality_cancelled_meetings_are_not_active_events() {
    let event="BEGIN:VEVENT\nUID:cancelled\nDTSTART:20261101T060000Z\nSTATUS:CANCELLED\nEND:VEVENT";
    assert!(super::meetings_of(event).is_empty());
    let message=format!("BEGIN:VCALENDAR\nMETHOD:CANCEL\n{}\nEND:VCALENDAR",event.replace("STATUS:CANCELLED\n",""));
    assert!(super::meetings_of(&message).is_empty());
}

#[test]
fn quality_alarm_fields_do_not_replace_meeting_fields() {
    let event="BEGIN:VEVENT\nDTSTART:20261101T060000Z\nBEGIN:VALARM\nSUMMARY:闹钟文案\nEND:VALARM\nSUMMARY:正式会议\nEND:VEVENT";
    assert_eq!(super::meetings_of(event)[0].title,"正式会议");
}

#[test]
fn quality_ics_unfolding_preserves_content_spaces() {
    let event="BEGIN:VEVENT\nDTSTART:20261101T060000Z\nSUMMARY:项目\n  评审\nEND:VEVENT";
    assert_eq!(super::meetings_of(event)[0].title,"项目 评审");
}
#[test]
fn email_links_preserve_targets_labels_and_query_parameters() {
    let parsed=super::parse_message(b"Content-Type: text/html; charset=utf-8\r\n\r\n<a href=\"https://example.com/review?a=1&amp;b=2\"><b>Review</b></a><a href='https://example.com/review?a=1&amp;b=2'>Again</a><a href=javascript:alert(1)>Unsafe</a>");
    assert_eq!(super::links_of(&parsed),vec![super::Link{label:"Review".into(),url:"https://example.com/review?a=1&b=2".into()}]);
    let plain=super::parse_message(b"Content-Type: text/plain\r\n\r\nRead https://example.com/docs. Then https://example.com/help");
    let links=super::links_of(&plain);
    assert_eq!(links.len(),2);assert_eq!(links[0].url,"https://example.com/docs");
    assert!(super::web_url("file:///C:/Windows/notepad.exe").is_none());
    assert!(super::web_url("https://").is_none());
    let parens=super::parse_message(b"Content-Type: text/plain\r\n\r\nhttps://example.com/Function_(mathematics). (https://example.com/help)");
    let targets=super::links_of(&parens);
    assert_eq!(targets[0].url,"https://example.com/Function_(mathematics)");
    assert_eq!(targets[1].url,"https://example.com/help");
}
use super::*;
use chrono::TimeZone;

fn raw(subject: &str, body: &str) -> Vec<u8> {
    format!("From: =?UTF-8?B?5bCP54mb?= <hi@example.com>\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{body}").into_bytes()
}

#[test]
fn parses_subject_sender_and_code() {
    let parsed = parse_message(&raw("验证码", "您的验证码是：834921，10分钟内有效。"));
    assert_eq!(parsed.subject, "验证码");
    assert_eq!(parsed.from, "小牛");
    assert_eq!(code_of(&parsed).as_deref(), Some("834921"));
}

#[test]
fn html_only_mail_still_finds_code() {
    let html = "<html><body><p>您正在登录</p><p>验证码：<b>906213</b></p></body></html>";
    let raw = format!("From: a@b.c\r\nSubject: 登录\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}");
    let parsed = parse_message(raw.as_bytes());
    assert_eq!(code_of(&parsed).as_deref(), Some("906213"));
}

#[test]
fn accounts_roundtrip_without_secrets() {
    let items = vec![
        Account { custom: None, email: "a@qq.com".into(), provider: Provider::Qq, enabled: true, use_windows_proxy: false },
        Account { custom: None, email: "b@163.com".into(), provider: Provider::Mail163, enabled: false, use_windows_proxy: false },
    ];
    let bytes = encode_accounts(&items);
    assert_eq!(decode_accounts(&bytes), items);
    let text = String::from_utf8(bytes).unwrap();
    assert!(!text.contains("password") && !text.contains("auth"));
    assert_eq!(decode_accounts(b"not json"), Vec::new());
}

#[test]
fn gmail_proxy_setting_is_per_account_and_legacy_defaults_to_direct() {
    let old_accounts = br#"[
        {"email":"old@gmail.com","provider":"gmail"},
        {"email":"work@gmail.com","provider":"gmail","enabled":false},
        {"email":"old@qq.com","provider":"qq","use_windows_proxy":true}
    ]"#;
    let mut accounts = decode_accounts(old_accounts);
    assert_eq!(accounts.len(), 3);
    assert!(accounts.iter().all(|account| !account.use_windows_proxy));
    let original_key = accounts[1].credential_key();
    accounts[1].use_windows_proxy = true;
    let encoded = encode_accounts(&accounts);
    assert_eq!(decode_accounts(&encoded), accounts);
    assert_eq!(accounts[1].credential_key(), original_key);
    assert!(!accounts[1].enabled);
    let encoded = serde_json::from_slice::<serde_json::Value>(&encoded).unwrap();
    assert!(encoded[0].get("use_windows_proxy").is_none());
    assert_eq!(encoded[1]["use_windows_proxy"].as_bool(), Some(true));
    assert!(encoded[2].get("use_windows_proxy").is_none());
}

#[test]
fn provider_presets_cover_six_kinds() {
    assert_eq!(Provider::ALL.len(), 8);
    assert_eq!(Provider::parse("gmail"), Provider::Gmail);
    assert_eq!(Provider::Gmail.host(), "imap.gmail.com");
    assert_eq!(Provider::Gmail.port(), 993);
    let gmail=Account {custom: None, email:"demo@gmail.com".into(),provider:Provider::Gmail,enabled:true,use_windows_proxy:false};
    assert_eq!(decode_accounts(&encode_accounts(&[gmail.clone()])),vec![gmail]);
    assert!(Provider::Mail163.needs_id() && Provider::Mail126.needs_id());
    assert!(!Provider::Qq.needs_id());
    assert_eq!(Provider::parse("exmail").host(), "imap.exmail.qq.com");
}

#[test]
fn summary_flattens_body_and_caps_length() {
    let parsed = parse_message(&raw("周会", "第一行\n\n  第二行   有空格\r\n第三行"));
    assert_eq!(summary_of(&parsed), "第一行 第二行 有空格 第三行");
    let long = "字".repeat(400);
    let parsed = parse_message(&raw("长", &long));
    let s = summary_of(&parsed);
    assert_eq!(s.chars().count(), 201, "200 字 + 省略号");
    assert!(s.ends_with('…'));
    // 没有正文时摘要为空，界面只显示主题
    assert_eq!(summary_of(&parse_message(&raw("空", ""))), "");
}

#[test]
fn full_body_keeps_paragraphs_and_content_beyond_preview_and_old_fetch_limit() {
    let text=format!("第一段\n\n{}\n\n最后一段：完整正文结束", "正文内容".repeat(10000));
    let parsed=parse_message(&raw("长邮件",&text));
    assert_eq!(body_of(&parsed),text);
    let html=parse_message(b"Content-Type: text/html; charset=utf-8\r\n\r\n<p>First paragraph</p><p>Last paragraph</p>");
    assert_eq!(body_of(&html),"First paragraph\nLast paragraph");
}

const ICS: &str = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:demo-1@example.com\r\n\
SUMMARY:产品评审会\r\n\
DTSTART;TZID=Asia/Shanghai:20261030T143000\r\n\
DTEND;TZID=Asia/Shanghai:20261030T153000\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

#[test]
fn ics_meeting_title_and_start() {
    let m = meeting_of(ICS).expect("应当识别出会议");
    assert_eq!(m.title, "产品评审会");
    let start = chrono::Utc
        .with_ymd_and_hms(2026, 10, 30, 6, 30, 0)
        .earliest()
        .unwrap();
    assert_eq!(m.at, start.with_timezone(&chrono::Local).format("%m-%d %H:%M").to_string());
    let expect = start.timestamp();
    assert_eq!(m.start, expect);
    assert_eq!(m.end,Some(expect+3600));
}

#[test]
fn ics_end_time_keeps_its_timezone_and_never_invents_a_duration() {
    let ics="BEGIN:VEVENT\nDTSTART;TZID=Asia/Shanghai:20261030T143000\nDTEND:20261030T073000Z\nEND:VEVENT";
    let meeting=meeting_of(ics).unwrap();
    assert_eq!(meeting.end,Some(meeting.start+3600));
    let ics="BEGIN:VEVENT\nDTSTART:20261030T063000Z\nDTEND;TZID=Asia/Shanghai:20261030T153000\nEND:VEVENT";
    let meeting=meeting_of(ics).unwrap();
    assert_eq!(meeting.end,Some(meeting.start+3600));
    for end in ["","DTEND:20261030T060000Z\n","DTEND:invalid\n","DTEND;TZID=Unknown/Zone:20261030T153000\n"] {
        let meeting=meeting_of(&format!("BEGIN:VEVENT\nDTSTART:20261030T063000Z\n{end}END:VEVENT")).unwrap();
        assert!(meeting.end.is_none(),"缺失或无效的结束时间应保留为空");
    }
}

#[test]
fn ics_utc_and_folded_lines() {
    // 折行：CRLF + 一个空格被删掉，"Design s" + "ync" = "Design sync"
    let utc = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:Design s\n ync\nDTSTART:20261030T063000Z\nEND:VEVENT\nEND:VCALENDAR\n";
    let m = meeting_of(utc).expect("Z 时间应能解析");
    assert_eq!(m.title, "Design sync");
    let local = chrono::DateTime::from_timestamp(m.start, 0)
        .unwrap()
        .with_timezone(&chrono::Local)
        .format("%m-%d %H:%M")
        .to_string();
    assert_eq!(m.at, local);
}

#[test]
fn ics_named_time_zone_uses_its_own_offset() {
    let ics = "BEGIN:VEVENT\nSUMMARY:跨时区会议\nDTSTART;TZID=America/New_York:20261030T090000\nEND:VEVENT\n";
    let m = meeting_of(ics).unwrap();
    assert_eq!(m.start, chrono::DateTime::parse_from_rfc3339("2026-10-30T13:00:00Z").unwrap().timestamp());
    let unknown = "BEGIN:VEVENT\nDTSTART;TZID=Unknown/Zone:20261030T090000\nEND:VEVENT\n";
    assert!(meeting_of(unknown).is_none());
}

#[test]
fn all_day_calendar_event_has_exclusive_end() {
    let event=meeting_of("BEGIN:VEVENT\nUID:all-day\nSUMMARY:全天\nDTSTART;VALUE=DATE:20261103\nDTEND;VALUE=DATE:20261105\nEND:VEVENT").expect("全天日程应可展示");
    assert_eq!(event.end.unwrap()-event.start,2*86400);
}

#[test]
fn no_ics_means_no_meeting() {
    // 普通邮件没有日历部分，不从正文猜测日期。
    let all_day = "BEGIN:VEVENT\nSUMMARY:放假\nDTSTART;VALUE=DATE:20261030\nEND:VEVENT\n";
    assert!(meeting_of(all_day).unwrap().all_day);
    assert!(meeting_of("").is_none());
    assert!(meeting_of("会议时间：10月30日 14:30").is_none());
}

#[test]
fn calendar_part_is_collected_from_mime() {
    let raw = format!(
        "From: a@b.c\r\nSubject: 邀请\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=XYZ\r\n\r\n--XYZ\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n会议邀请见附件\r\n--XYZ\r\nContent-Type: text/calendar; charset=utf-8; method=REQUEST\r\n\r\n{ICS}\r\n--XYZ--\r\n"
    );
    let parsed = parse_message(raw.as_bytes());
    assert!(parsed.calendar.contains("产品评审会"));
    let m = meeting_of(&parsed.calendar).unwrap();
    assert_eq!(m.title, "产品评审会");
    assert_eq!(summary_of(&parsed), "会议邀请见附件");
}
