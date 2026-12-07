use std::io::{BufRead, Read};
use std::{
    env,
    ffi::OsString,
    fs, io,
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::PathBuf,
    process::Command,
    time::Duration,
};
use tungstenite::{
    client::{client_with_config, IntoClientRequest},
    handshake::HandshakeError,
    http::{header::AUTHORIZATION, HeaderValue},
    Error, WebSocket,
};
use url::Url;

mod stream;
#[cfg(test)]
mod tests;
const ADDRESS: &str = "DAOZAI_CODEX_APP_SERVER_URL";
const SECRET_FILE: &str = "DAOZAI_CODEX_APP_SERVER_TOKEN_FILE";
const CLI: &str = "DAOZAI_CODEX_REAL_CLI";
const STARTUP: Duration = Duration::from_secs(5);
const BAD_ADDRESS: &str = "共享 Codex 地址须是 127.0.0.1 上的 ws:// 地址，路径为 / 或 /rpc";
type Result<T> = std::result::Result<T, &'static str>;

pub(super) fn run() -> Result<i32> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    if !uses_shared_server(&args) {
        return local_cli(args);
    }
    let mut server = connect()?;
    stream::forward(&mut server)?;
    Ok(0)
}

/// Match only the desktop stdio entry point. Hand unknown switches and subcommands to the CLI intact.
fn uses_shared_server(args: &[OsString]) -> bool {
    let mut inside = false;
    let mut parts = args.iter();
    while let Some(raw) = parts.next() {
        let Some(word) = raw.to_str() else {
            return false;
        };
        if !inside && word == "app-server" {
            inside = true;
            continue;
        }
        let (name, inline) = word
            .split_once('=')
            .map_or((word, None), |(n, v)| (n, Some(v)));
        let takes_value = matches!(name, "-c" | "--config" | "--enable" | "--disable")
            || inside
                && matches!(
                    name,
                    "--mcp-launch-cwd" | "--plugin-mcp-launch-cwd" | "--startup-client-info"
                );
        if takes_value {
            if inline.is_none() && parts.next().is_none() {
                return false;
            }
            continue;
        }
        if !inside {
            return false;
        }
        match name {
            "--stdio" | "--analytics-default-enabled" | "--strict-config" if inline.is_none() => {}
            "--listen"
                if inline.or_else(|| parts.next().and_then(|v| v.to_str())) == Some("stdio://") => {
            }
            _ => return false,
        }
    }
    inside
}

fn absolute_file(variable: &str) -> Option<PathBuf> {
    let path = PathBuf::from(env::var_os(variable)?);
    (path.is_absolute() && path.is_file()).then_some(path)
}

fn local_cli(args: Vec<OsString>) -> Result<i32> {
    let target =
        absolute_file(CLI).ok_or("请在 DAOZAI_CODEX_REAL_CLI 中设置真实 Codex CLI 的绝对路径")?;
    let executable = target
        .canonicalize()
        .map_err(|_| "无法定位真实 Codex CLI")?;
    let this = env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|_| "无法定位Jino的小岛 Codex 启动适配器")?;
    if this == executable {
        return Err("DAOZAI_CODEX_REAL_CLI 指向了Jino的小岛启动适配器自身");
    }
    let mut cli = Command::new(&executable);
    for local_only in [ADDRESS, SECRET_FILE] {
        cli.env_remove(local_only);
    }
    cli.args(args)
        .status()
        .map(|s| s.code().unwrap_or(1))
        .map_err(|_| "无法启动真实 Codex CLI")
}

fn endpoint_address(raw: &str) -> Result<(Url, SocketAddr)> {
    let address = Url::parse(raw).map_err(|_| BAD_ADDRESS)?;
    // Validate the spelling before URL normalization so aliases cannot select a different local interface.
    let origin = raw
        .strip_prefix("ws://")
        .and_then(|s| s.split(['/', '?', '#']).next())
        .ok_or(BAD_ADDRESS)?;
    if origin.split(':').next() != Some("127.0.0.1")
        || address.host_str() != Some("127.0.0.1")
        || !matches!(
            (
                address.username(),
                address.password(),
                address.query(),
                address.fragment()
            ),
            ("", None, None, None)
        )
        || !matches!(address.path(), "/" | "/rpc")
    {
        return Err(BAD_ADDRESS);
    }
    let port = address
        .port_or_known_default()
        .filter(|&n| n != 0)
        .ok_or(BAD_ADDRESS)?;
    Ok((address, SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port)))
}

fn local_header() -> Result<HeaderValue> {
    const BAD: &str = "共享 Codex 本机令牌格式无效";
    let path = absolute_file(SECRET_FILE).ok_or("请设置共享 Codex 本机令牌文件")?;
    let file = fs::File::open(path).map_err(|_| "无法读取共享 Codex 本机令牌")?;
    let mut bytes = Vec::new();
    file.take(4097)
        .read_to_end(&mut bytes)
        .map_err(|_| "无法读取共享 Codex 本机令牌")?;
    if bytes.len() > 4096 {
        return Err(BAD);
    }
    let token = std::str::from_utf8(&bytes).map_err(|_| BAD)?.trim();
    if token.is_empty()
        || token
            .bytes()
            .any(|b| !(b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b)))
    {
        return Err(BAD);
    }
    let mut bearer = b"Bearer ".to_vec();
    bearer.extend_from_slice(token.as_bytes());
    let mut header = HeaderValue::from_bytes(&bearer).map_err(|_| BAD)?;
    header.set_sensitive(true);
    Ok(header)
}

fn connect() -> Result<WebSocket<TcpStream>> {
    let (url, local) =
        endpoint_address(&env::var(ADDRESS).map_err(|_| "请设置共享 Codex 本机地址")?)?;
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|_| BAD_ADDRESS)?;
    request.headers_mut().insert(AUTHORIZATION, local_header()?);
    let socket =
        TcpStream::connect_timeout(&local, STARTUP).map_err(|_| "无法连接共享 Codex 服务")?;
    socket
        .set_read_timeout(Some(STARTUP))
        .and_then(|()| socket.set_write_timeout(Some(STARTUP)))
        .map_err(|_| "无法设置共享 Codex 连接超时")?;
    let (server, _) = client_with_config(request, socket, None).map_err(|err| match err {
        HandshakeError::Failure(Error::Http(reply))
            if matches!(reply.status().as_u16(), 401 | 403) =>
        {
            "共享 Codex 服务未接受本机令牌"
        }
        _ => "共享 Codex 服务握手失败",
    })?;
    Ok(server)
}

fn read_line(reader: &mut impl BufRead, text: &mut String) -> io::Result<usize> {
    const LIMIT: u64 = 64 << 20;
    text.clear();
    let count = reader.take(LIMIT + 1).read_line(text)?;
    if count as u64 > LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Codex 请求行过长",
        ));
    }
    if text.ends_with('\n') {
        text.truncate(text.trim_end_matches('\n').len());
        if text.ends_with('\r') {
            text.pop();
        }
    }
    Ok(count)
}
