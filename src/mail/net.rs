//! The only credential-bearing connection is an explicitly configured IMAP server over TLS.
use super::Account;
use native_tls::{Protocol, TlsConnector, TlsStream};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpStream,
    time::Duration,
};

const SOCKET_TIMEOUT: Duration = Duration::from_secs(20);
const DIALOG_BYTES: usize = 8 * 1024;
pub(crate) struct Transport(BufReader<TlsStream<TcpStream>>);
impl Read for Transport {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        self.0.read(dst)
    }
}
impl Write for Transport {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.get_mut().write(data)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.get_mut().flush()
    }
}
impl imap::extensions::idle::SetReadTimeout for Transport {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> imap::Result<()> {
        self.0
            .get_ref()
            .get_ref()
            .set_read_timeout(Some(timeout.unwrap_or(SOCKET_TIMEOUT)))?;
        Ok(())
    }
}
fn banner_failure() -> String {
    crate::tr!(
        "邮箱服务器返回了无效的 IMAP 问候。",
        "Invalid IMAP greeting from the mail server."
    )
    .into()
}
fn until_tag(input: &mut impl BufRead, tag: &[u8], greeting: bool) -> Result<(), String> {
    let mut left = DIALOG_BYTES;
    let mut line = Vec::new();
    for _ in 0..32 {
        line.clear();
        let n = input
            .take(left as u64)
            .read_until(b'\n', &mut line)
            .map_err(|_| banner_failure())?;
        if n == 0 || !line.ends_with(b"\r\n") {
            return Err(banner_failure());
        }
        left -= n;
        let mut fields = line
            .split(|b| b.is_ascii_whitespace())
            .filter(|f| !f.is_empty());
        let first = fields.next().unwrap_or_default();
        let state = fields.next().unwrap_or_default();
        if first == b"*" && state.eq_ignore_ascii_case(b"BYE") {
            return Err(crate::tr!(
                "邮箱服务器已断开连接。",
                "The mail server closed the connection."
            )
            .into());
        }
        if first.eq_ignore_ascii_case(tag) {
            if state.eq_ignore_ascii_case(b"OK")
                || greeting && state.eq_ignore_ascii_case(b"PREAUTH")
            {
                return Ok(());
            }
            if !greeting {
                return Err(crate::tr!(
                    "邮箱服务器拒绝了客户端标识。",
                    "The mail server rejected the client identification."
                )
                .into());
            }
        }
    }
    Err(banner_failure())
}
pub(crate) fn connect(
    account: &Account,
    password: &str,
) -> Result<imap::Session<Transport>, String> {
    let (host, port, username) = account.endpoint()?;
    let tls = TlsConnector::builder()
        .min_protocol_version(Some(Protocol::Tlsv12))
        .build()
        .map_err(|_| crate::tr!("无法初始化 TLS。", "TLS initialization failed."))?;
    let socket = super::mail_proxy::connect(&host, port, account.uses_windows_proxy())?;
    let timeout = Some(SOCKET_TIMEOUT);
    socket
        .set_read_timeout(timeout)
        .and_then(|_| socket.set_write_timeout(timeout))
        .map_err(|_| crate::tr!("无法设置连接超时。", "Could not set the socket timeout."))?;
    let verified = tls.connect(&host, socket).map_err(|_| {
        crate::tr!(
            "TLS 握手失败，请核对邮箱主机和证书。",
            "TLS handshake failed. Check the mail host and its certificate."
        )
    })?;
    let mut io = Transport(BufReader::new(verified));
    until_tag(&mut io.0, b"*", true)?;
    if account.provider.needs_id() {
        write!(
            io,
            "db0 ID (\"name\" \"Jino Island\" \"version\" \"{}\")\r\n",
            env!("CARGO_PKG_VERSION")
        )
        .and_then(|_| io.flush())
        .map_err(|_| {
            crate::tr!(
                "未能发送客户端标识。",
                "Could not send the IMAP ID command."
            )
        })?;
        until_tag(&mut io.0, b"db0", false)?;
    }
    login_session(imap::Client::new(io), &username, password)
}
fn login_session<S: Read + Write>(
    client: imap::Client<S>,
    username: &str,
    password: &str,
) -> Result<imap::Session<S>, String> {
    match client.login(username, password) {
        Ok(mut connection) => {
            connection.ignore_unsolicited_responses();
            Ok(connection)
        }
        Err((reason, _)) => Err(login_error(reason)),
    }
}
pub fn login_error(error: imap::Error) -> String {
    match error{
        imap::Error::Bad(_)|imap::Error::No(_)=>crate::tr!("登录被拒绝，请检查用户名、授权码和组织的 IMAP 策略。OAuth-only 账号需要其他授权方式。","Login rejected. Check the username, app password and IMAP policy. OAuth-only accounts require a different sign-in method."),
        imap::Error::Io(_)=>crate::tr!("登录连接已中断，请重试。","The connection closed during sign-in. Try again."),
        _=>crate::tr!("IMAP 登录失败，请确认服务器和授权方式。","IMAP login failed. Check the server and authentication method.")
    }.to_owned()
}
pub(super) fn probe(account: &Account, password: &str) -> Result<(), String> {
    let mut session = connect(account, password)?;
    let check = session
        .examine("INBOX")
        .map(|_| ())
        .map_err(|_| crate::tr!("无法打开收件箱。", "Could not open the inbox.").to_owned());
    let _ = session.logout();
    check
}
#[cfg(test)]
mod tests;
#[cfg(test)]
mod handshake {
    use super::*;
    #[test]
    fn strict_ack_keeps_trailing_protocol_bytes() {
        let mut wire = io::Cursor::new(b"* ID NIL\r\ndb0 OK ready\r\na1 OK next\r\n");
        until_tag(&mut wire, b"db0", false).unwrap();
        assert_eq!(
            &wire.get_ref()[wire.position() as usize..],
            b"a1 OK next\r\n"
        );
        for line in [
            b"db0 BAD not OK\r\n".as_slice(),
            b"db01 OK other\r\n",
            b"db0 OK short",
            b"* BYE closed\r\n",
        ] {
            assert!(until_tag(&mut io::Cursor::new(line), b"db0", false).is_err());
        }
        assert!(until_tag(
            &mut io::Cursor::new(vec![b'x'; DIALOG_BYTES + 1]),
            b"*",
            true
        )
        .is_err());
    }
}
