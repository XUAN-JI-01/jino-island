//! RFC 9110 CONNECT tunnel for opt-in IMAP proxy routing.
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};
const PROXY_RESPONSE_LIMIT: usize = 8192;
pub(super) fn connect(host: &str, port: u16, use_windows_proxy: bool) -> Result<TcpStream, String> {
    if !use_windows_proxy {
        let socket = (host, port).to_socket_addrs().and_then(dial);
        return socket.map_err(
            |error| crate::tr!("无法连接 {host}：{error}","Could not connect to {host}: {error}";),
        );
    }
    #[cfg(test)]
    let injected = super::proxy_routing_tests::test_proxy();
    #[cfg(not(test))]
    let injected = None::<String>;
    let url = injected
        .or_else(crate::quota::system_proxy)
        .ok_or(crate::tr!(
            "未检测到可用的 Windows 手动 HTTP 代理，请检查系统代理设置",
            "No manual HTTP proxy was found. Check your Windows proxy settings."
        ))?;
    connect_via_proxy(host, port, &url, Duration::from_secs(8))
}
fn remaining(end: Instant) -> io::Result<Duration> {
    end.checked_duration_since(Instant::now())
        .filter(|v| !v.is_zero())
        .ok_or(io::ErrorKind::TimedOut.into())
}
fn dial(routes: impl Iterator<Item = SocketAddr>) -> io::Result<TcpStream> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let routes: Vec<_> = routes.collect();
    let mut error = io::Error::new(io::ErrorKind::AddrNotAvailable, "No address to connect to");
    for (i, addr) in routes.iter().enumerate() {
        let allowance = remaining(deadline)? / (routes.len() - i) as u32;
        match TcpStream::connect_timeout(addr, allowance.max(Duration::from_millis(1))) {
            Ok(socket) => return Ok(socket),
            Err(e) => error = e,
        }
    }
    Err(error)
}
fn connect_via_proxy(
    host: &str,
    port: u16,
    address: &str,
    timeout: Duration,
) -> Result<TcpStream, String> {
    let invalid =
        || crate::tr!("Windows 系统代理地址无效", "Invalid Windows proxy address").to_owned();
    let url = url::Url::parse(address).map_err(|_| invalid())?;
    if url.scheme() != "http" {
        return Err(crate::tr!(
            "邮箱仅支持 HTTP 类型的 Windows 系统代理",
            "Mail supports HTTP proxies only"
        )
        .into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(crate::tr!(
            "邮箱目前不支持代理认证",
            "Mail does not support proxy authentication"
        )
        .into());
    }
    if url.path() != "/"
        || url.fragment().is_some()
        || url.query().is_some()
        || url.host().is_none()
    {
        return Err(invalid());
    }
    let host = host.trim_matches(|c| c == '[' || c == ']');
    let target = host
        .parse::<std::net::Ipv6Addr>()
        .map(url::Host::Ipv6)
        .or_else(|_| url::Host::parse(host))
        .map_err(|_| crate::tr!("邮箱服务器地址无效", "Invalid mail server address"))?;
    if port == 0 || host.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(crate::tr!("邮箱服务器地址无效", "Invalid mail server address").into());
    }
    let route = url.socket_addrs(|| Some(80)).map_err(|_| invalid())?;
    let mut socket=dial(route.into_iter()).map_err(|error|crate::tr!("无法连接 Windows 系统代理：{error}","Could not connect to the Windows proxy: {error}";))?;
    let site = format!("{target}:{port}");
    let request = format!("CONNECT {site} HTTP/1.1\r\nHost: {site}\r\n\r\n");
    let end = Instant::now() + timeout;
    let mut send = request.as_bytes();
    while !send.is_empty() {
        socket
            .set_write_timeout(Some(remaining(end).map_err(transport_error)?))
            .map_err(transport_error)?;
        let n = socket.write(send).map_err(transport_error)?;
        if n == 0 {
            return Err(transport_error(io::ErrorKind::WriteZero.into()));
        }
        send = &send[n..];
    }
    let mut budget = PROXY_RESPONSE_LIMIT;
    loop {
        let header = read_header(&mut socket, end, &mut budget)?;
        let code = status_code(&header).ok_or(crate::tr!(
            "Windows 系统代理响应无效",
            "Invalid response from the Windows proxy"
        ))?;
        match code {
            200..=299 => break,
            100 | 102..=199 => continue,
            407 => {
                return Err(crate::tr!(
                    "Windows 系统代理需要认证（407）",
                    "The Windows proxy requires authentication (407)"
                )
                .into())
            }
            _ => {
                return Err(
                    crate::tr!("Windows 系统代理拒绝连接（{code}）","The Windows proxy refused the connection ({code})";),
                )
            }
        }
    }
    socket.set_read_timeout(None).map_err(transport_error)?;
    socket.set_write_timeout(None).map_err(transport_error)?;
    Ok(socket)
}
fn transport_error(e: io::Error) -> String {
    if matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    ) {
        return crate::tr!(
            "Windows 系统代理握手超时",
            "The Windows proxy handshake timed out"
        )
        .into();
    }
    crate::tr!("Windows 系统代理握手失败：{e}","Windows proxy handshake failed: {e}";)
}
fn status_code(header: &[u8]) -> Option<u16> {
    let first = std::str::from_utf8(header.split(|b| *b == b'\r').next()?).ok()?;
    let mut words = first.split_ascii_whitespace();
    if !matches!(words.next()?, "HTTP/1.0" | "HTTP/1.1") {
        return None;
    }
    let value = words.next()?;
    (value.len() == 3 && value.bytes().all(|b| b.is_ascii_digit()))
        .then(|| value.parse().ok())
        .flatten()
}
fn read_header(
    socket: &mut TcpStream,
    end: Instant,
    budget: &mut usize,
) -> Result<Vec<u8>, String> {
    let mut header = Vec::with_capacity(256);
    let mut buffer = [0u8; 512];
    loop {
        let size = buffer.len().min(*budget);
        if size == 0 {
            return Err(crate::tr!(
                "Windows 系统代理响应头过长",
                "The Windows proxy response headers are too long"
            )
            .into());
        }
        socket
            .set_read_timeout(Some(remaining(end).map_err(transport_error)?))
            .map_err(transport_error)?;
        // Peek prevents consuming the first application record following a CONNECT response.
        let n = socket.peek(&mut buffer[..size]).map_err(transport_error)?;
        if n == 0 {
            return Err(transport_error(io::ErrorKind::UnexpectedEof.into()));
        }
        let old = header.len();
        header.extend_from_slice(&buffer[..n]);
        let from = old.saturating_sub(3);
        let finish = header[from..]
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|pos| from + pos + 4);
        let consume = finish.map_or(n, |at| at - old);
        socket
            .read_exact(&mut buffer[..consume])
            .map_err(transport_error)?;
        *budget -= consume;
        if let Some(at) = finish {
            header.truncate(at);
            return Ok(header);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interim_response_and_tls_bytes_remain_separate() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let local = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut header = Vec::new();
            while !header.ends_with(b"\r\n\r\n") {
                let mut b = [0];
                socket.read_exact(&mut b).unwrap();
                header.push(b[0])
            }
            assert_eq!(
                header,
                b"CONNECT [::1]:993 HTTP/1.1\r\nHost: [::1]:993\r\n\r\n"
            );
            socket
                .write_all(b"HTTP/1.1 100 Wait\r\n\r\nHTTP/1.0 200 OK\r\n\r\nabc")
                .unwrap();
        });
        let mut stream = connect_via_proxy(
            "::1",
            993,
            &format!("http://{local}"),
            Duration::from_secs(2),
        )
        .unwrap();
        let mut bytes = [0; 3];
        stream.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes, *b"abc");
        server.join().unwrap();
    }
}
