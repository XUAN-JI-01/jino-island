use super::{Provider, ReadReport};
use std::{error::Error, io};
use ureq::rustls::{CertificateError, Error as TlsError};

type Cause = dyn Error + 'static;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub status: Option<u16>,
    pub message: String,
    pub(super) request_url: Option<String>,
    pub(super) report: Option<ReadReport>,
    pub(super) kind: &'static str,
}
impl Failure {
    pub(super) fn text(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind: "calendar",
            request_url: None,
            report: None,
            status: None,
        }
    }
    pub(super) fn status(provider: Provider, code: u16) -> Self {
        let message = if code == 401 && !provider.custom_server() {
            crate::tr!("验证账号失败（401），请核对用户名和{}提供的专用密码", "Check your username and the app password issued by {} (401)."; provider.label())
        } else {
            let label = match code {
                401 => crate::tr!(
                    "验证账号失败（401），请核对用户名和密码",
                    "Sign-in failed (401). Check the username and password."
                ),
                403 => crate::tr!(
                    "日历服务器拒绝访问（403），请检查日历的共享授权",
                    "Calendar access denied (403). Check sharing permissions."
                ),
                404 => crate::tr!("服务器地址不对（404）", "Calendar address not found (404)."),
                405 => crate::tr!(
                    "此地址未提供 CalDAV 服务（405）",
                    "CalDAV is unavailable at this address (405)."
                ),
                407 => crate::tr!(
                    "代理服务器需要身份验证（407）",
                    "The network proxy requires credentials (407)."
                ),
                429 => crate::tr!(
                    "请求太频繁（429），稍后再试",
                    "Too many calendar requests (429). Try again later."
                ),
                _ => "",
            };
            if !label.is_empty() {
                label.to_owned()
            } else if code >= 500 {
                crate::tr!("日历服务器暂不可用（{code}），稍后重试", "Calendar service unavailable ({code}). Try again later.";)
            } else {
                crate::tr!("日历服务器返回 {code}", "Calendar server returned {code}.";)
            }
        };
        Self {
            status: Some(code),
            kind: "http",
            ..Self::text(message)
        }
    }
    pub(super) fn dav_resource(provider: Provider, code: u16) -> Self {
        if code != 403 && code != 401 {
            return Self::status(provider, code);
        }
        Self {
            status: Some(code),
            kind: "resource_permission",
            ..Self::text(
                crate::tr!("没有这个日历的读取权限（{code}），请检查共享设置", "Calendar sharing does not permit reading ({code}).";),
            )
        }
    }
    pub(super) fn at_url(mut self, url: &url::Url) -> Self {
        self.request_url = Some(url.as_str().to_owned());
        self
    }
    pub(super) fn with_report(mut self, report: ReadReport) -> Self {
        self.report = Some(report);
        self
    }
    pub(super) fn at_stage(mut self, stage: &str) -> Self {
        if !(self.status == Some(401) && self.kind == "http") {
            self.message = crate::tr!("{}失败，{}", "{} failed: {}"; stage,self.message);
        }
        self
    }
    pub(super) fn transport(error: &Cause) -> Self {
        let (kind, detail) = network_detail(error);
        Self {
            kind,
            ..Self::text(detail)
        }
    }
}
#[derive(Clone, Copy)]
enum NetworkError {
    UnknownCa,
    Dates,
    Host,
    Revoked,
    Cert,
    Handshake,
    Deadline,
    Dns,
    Refused,
    Proxy,
    Other,
}
impl NetworkError {
    fn detail(self) -> (&'static str, &'static str) {
        use NetworkError::*;
        match self {
            UnknownCa => (
                "certificate_untrusted",
                crate::tr!(
                    "日历服务器证书不受信任，请检查 Windows 信任的颁发机构",
                    "Calendar certificate is untrusted. Check the issuing authority in Windows."
                ),
            ),
            Dates => (
                "certificate_validity",
                crate::tr!(
                    "服务器证书不在有效期内，请检查日期与时间",
                    "The certificate is outside its validity period. Check the system clock."
                ),
            ),
            Host => (
                "certificate_name",
                crate::tr!(
                    "证书与服务器地址不匹配，请核对域名",
                    "The certificate does not match the calendar hostname."
                ),
            ),
            Revoked => (
                "certificate_revoked",
                crate::tr!(
                    "日历证书已被吊销，请联系管理员",
                    "The calendar certificate was revoked. Contact the administrator."
                ),
            ),
            Cert => (
                "certificate_invalid",
                crate::tr!(
                    "无法验证日历服务器的证书链",
                    "Calendar certificate validation failed."
                ),
            ),
            Handshake => (
                "tls_handshake",
                crate::tr!(
                    "TLS 握手失败，请检查日历服务器的安全连接配置",
                    "Calendar TLS handshake failed."
                ),
            ),
            Deadline => (
                "timeout",
                crate::tr!(
                    "日历服务器连接超时，请稍后重试",
                    "Calendar connection timed out. Try again later."
                ),
            ),
            Dns => (
                "dns",
                crate::tr!(
                    "无法解析日历服务器域名，请核对地址",
                    "Could not resolve the calendar hostname."
                ),
            ),
            Refused => (
                "connection_refused",
                crate::tr!(
                    "日历服务器拒绝连接，请核对端口",
                    "Calendar server refused the connection. Check the port."
                ),
            ),
            Proxy => (
                "proxy",
                crate::tr!(
                    "代理服务器无法连接，请检查系统代理设置",
                    "Could not connect through the configured proxy."
                ),
            ),
            Other => (
                "network",
                crate::tr!(
                    "无法连接日历服务，请检查网络后重试",
                    "Could not reach the calendar service. Check the network."
                ),
            ),
        }
    }
    #[cfg(windows)]
    fn windows(code: i32) -> Option<Self> {
        use NetworkError::*;
        let issues: &[(&[u32], NetworkError)] = &[
            (&[0x8009_0325, 0x800b_0109, 0x800b_010a], UnknownCa),
            (&[0x8009_0328, 0x800b_0101], Dates),
            (&[0x8009_0322, 0x800b_010f], Host),
            (&[0x8009_2010, 0x800b_010c], Revoked),
            (&[10060], Deadline),
            (&[10061], Refused),
            (&[11001, 11004], Dns),
        ];
        let n = code as u32;
        issues
            .iter()
            .find_map(|(codes, issue)| codes.contains(&n).then_some(*issue))
            .or_else(|| (0x800b_0100..=0x800b_0114).contains(&n).then_some(Cert))
    }
    fn certificate(problem: &CertificateError) -> Self {
        use CertificateError as C;
        match problem {
            C::UnknownIssuer => Self::UnknownCa,
            C::Revoked => Self::Revoked,
            C::ExpiredContext { .. }
            | C::NotValidYetContext { .. }
            | C::Expired
            | C::NotValidYet => Self::Dates,
            C::NotValidForNameContext { .. } | C::NotValidForName => Self::Host,
            _ => Self::Cert,
        }
    }
}
fn network_detail(first: &Cause) -> (&'static str, &'static str) {
    let mut next = Some(first);
    let mut fallback = NetworkError::Other;
    while let Some(cause) = next.take() {
        next = cause.source();
        if let Some(ureq::Error::Transport(transport)) = cause.downcast_ref::<ureq::Error>() {
            next = Some(transport);
            continue;
        }
        if let Some(transport) = cause.downcast_ref::<ureq::Transport>() {
            use ureq::ErrorKind as K;
            match transport.kind() {
                K::Dns => return NetworkError::Dns.detail(),
                K::ProxyConnect | K::ProxyUnauthorized | K::InvalidProxyUrl => {
                    return NetworkError::Proxy.detail()
                }
                _ => {}
            }
            if transport.message().is_some_and(|m| {
                m == "tls connection init failed" || m == "native_tls connect failed"
            }) {
                fallback = NetworkError::Handshake;
            }
        }
        if let Some(error) = cause.downcast_ref::<io::Error>() {
            #[cfg(windows)]
            if let Some(issue) = error.raw_os_error().and_then(NetworkError::windows) {
                return issue.detail();
            }
            match error.kind() {
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => {
                    return NetworkError::Deadline.detail()
                }
                io::ErrorKind::ConnectionRefused => return NetworkError::Refused.detail(),
                _ => {}
            }
            if let Some(inner) = error.get_ref() {
                next = Some(inner);
            }
        }
        if let Some(problem) = cause.downcast_ref::<TlsError>() {
            return match problem {
                TlsError::InvalidCertificate(reason) => NetworkError::certificate(reason),
                _ => NetworkError::Handshake,
            }
            .detail();
        }
        #[cfg(windows)]
        if let Some(native) = cause.downcast_ref::<native_tls::Error>() {
            let shown = native.to_string();
            return shown
                .trim_end_matches(')')
                .rsplit_once("(os error ")
                .and_then(|(_, n)| n.parse().ok())
                .and_then(NetworkError::windows)
                .unwrap_or(NetworkError::Handshake)
                .detail();
        }
    }
    fallback.detail()
}
pub fn human_error(provider: Provider, status: Option<u16>) -> String {
    status
        .map(|code| Failure::status(provider, code).message)
        .unwrap_or_else(|| NetworkError::Other.detail().1.to_owned())
}
