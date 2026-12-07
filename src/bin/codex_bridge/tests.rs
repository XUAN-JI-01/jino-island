use super::*;

fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}

#[test]
fn desktop_start_is_forwarded_but_cli_commands_are_delegated() {
    assert!(uses_shared_server(&args(&[
        "-c",
        "features.code_mode_host=true",
        "app-server",
        "--analytics-default-enabled",
        "--mcp-launch-cwd",
        r"D:\桌面测试",
        "--plugin-mcp-launch-cwd",
        r"D:\其他目录",
        "--config=analytics.enabled=false",
        "--listen",
        "stdio://",
    ])));
    assert!(uses_shared_server(&args(&["app-server"])));
    for command in [
        &["app-server", "--print-startup-config"][..],
        &["app-server", "--help"],
        &["app-server", "--listen", "unix://"],
        &["app-server", "daemon", "version"],
        &["app-server", "generate-json-schema", "--out", "schema"],
        &["--version"],
        &["exec", "app-server"],
    ] {
        assert!(!uses_shared_server(&args(command)));
    }
}

#[test]
fn endpoint_requires_literal_local_websocket_without_url_credentials() {
    for raw in ["ws://127.0.0.1:3456", "ws://127.0.0.1:3456/rpc"] {
        let (url, address) = endpoint_address(raw).unwrap();
        assert!(address.ip().is_loopback());
        assert!(url.path().starts_with('/'));
    }
    for raw in [
        "ws://localhost:3456",
        "wss://127.0.0.1:3456",
        "ws://127.0.0.2:3456",
        "ws://192.168.1.7:3456",
        "ws://user:pass@127.0.0.1:3456",
        "ws://127.0.0.1:3456/?token=example",
        "ws://127.0.0.1:3456/admin",
        "ws://[::1]:3456",
        "ws://127.0.0.1:0",
    ] {
        assert!(endpoint_address(raw).is_err());
    }
}

#[test]
fn stdio_keeps_json_without_platform_line_terminators() {
    let mut input = io::Cursor::new(b"{\x22id\x22:1}\r\n{\x22id\x22:2}\n{\x22id\x22:3}");
    let mut line = String::new();
    for id in 1..=3 {
        assert!(read_line(&mut input, &mut line).unwrap() > 0);
        assert_eq!(line, format!("{{\x22id\x22:{id}}}"));
    }
    assert_eq!(read_line(&mut input, &mut line).unwrap(), 0);
}
