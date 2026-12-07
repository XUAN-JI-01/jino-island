use super::{dav_xml::Reply, digest, Config, Failure, Provider};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{collections::HashSet, io::Read, time::Duration};
use url::{Origin, Position, Url};

pub(super) fn agent() -> Result<ureq::Agent, Failure> {
    let seconds = Duration::from_secs;
    let config = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(seconds(30))
        .timeout_connect(seconds(10))
        .timeout_write(seconds(20))
        .timeout_read(seconds(20))
        .user_agent(concat!("JinoIsland/", env!("CARGO_PKG_VERSION")));
    #[cfg(windows)]
    let config = config.tls_connector(std::sync::Arc::new(
        native_tls::TlsConnector::new().map_err(|e| Failure::transport(&e))?,
    ));
    Ok(config.build())
}
pub fn basic_auth(username: &str, password: &str) -> String {
    let mut credential = String::with_capacity(username.len() + password.len() + 1);
    credential.push_str(username);
    credential.push(':');
    credential.push_str(password);
    let mut header = String::from("Basic ");
    STANDARD.encode_string(credential, &mut header);
    header
}
pub(super) fn same_service(provider: Provider, target: &Url, base: &Url) -> bool {
    fn apple(host: &str) -> bool {
        host == "caldav.icloud.com"
            || host
                .strip_suffix("-caldav.icloud.com")
                .and_then(|s| s.strip_prefix('p'))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
    }
    if base.origin() == target.origin() {
        return true;
    }
    provider == Provider::ICloud
        && [base, target]
            .into_iter()
            .all(|u| u.scheme() == "https" && u.port().is_none() && u.host_str().is_some_and(apple))
}
pub(super) fn bad_url() -> Failure {
    Failure::text(crate::tr!(
        "日历地址无效，请核对同步地址",
        "Invalid calendar sync URL."
    ))
}
pub(super) fn untrusted() -> Failure {
    Failure::text(crate::tr!(
        "日历返回了不可信地址，请重新连接",
        "The calendar returned an untrusted address. Reconnect to the calendar."
    ))
}
struct Request<'a> {
    verb: &'a str,
    depth: &'a str,
    body: &'a str,
}
impl Request<'_> {
    fn send(
        &self,
        agent: &ureq::Agent,
        url: &Url,
        header: Option<&str>,
    ) -> Result<ureq::Response, ureq::Error> {
        let mut request = agent
            .request_url(self.verb, url)
            .set("Content-Type", "application/xml; charset=utf-8")
            .set("Depth", self.depth);
        if let Some(auth) = header {
            request = request.set_sensitive("Authorization", auth);
        }
        request.send_string(self.body)
    }
}
pub(super) struct DavClient<'a> {
    http: &'a ureq::Agent,
    pub(super) cfg: &'a Config,
    secret: &'a str,
    pub(super) base: Url,
    digest_hosts: HashSet<Origin>,
}
impl<'a> DavClient<'a> {
    #[cfg(test)]
    pub(super) fn read(
        &mut self,
        verb: &str,
        url: &str,
        depth: &str,
        body: &str,
    ) -> Result<(Reply, String), Failure> {
        self.query(verb, url, depth, body, true)
    }
    pub(super) fn new(
        http: &'a ureq::Agent,
        cfg: &'a Config,
        secret: &'a str,
    ) -> Result<Self, Failure> {
        let mut base = Url::parse(cfg.base().trim()).map_err(|_| bad_url())?;
        base.set_fragment(None);
        Ok(Self {
            base,
            cfg,
            http,
            secret,
            digest_hosts: HashSet::new(),
        })
    }
    fn credentials_allowed(&self, to: &Url) -> bool {
        let local = to.host().is_some_and(|host| match host {
            url::Host::Ipv4(ip) => ip.is_loopback(),
            url::Host::Ipv6(ip) => ip.is_loopback(),
            _ => false,
        });
        matches!(to.scheme(), "https") || local && to.scheme() == "http"
    }
    fn send(&mut self, to: &Url, call: &Request<'_>) -> Result<ureq::Response, Failure> {
        let previously_challenged = self.digest_hosts.contains(&to.origin());
        let send = |authorization: Option<&str>| -> Result<ureq::Response, Failure> {
            call.send(self.http, to, authorization)
                .or_else(|e| match e {
                    ureq::Error::Status(_, res) => Ok(res),
                    transport => Err(Failure::transport(&transport)),
                })
        };
        let basic = || basic_auth(&self.cfg.username, self.secret);
        let first = send((!previously_challenged).then(basic).as_deref())?;
        if first.status() != 401 {
            return Ok(first);
        }
        let classify = |kind: digest::ChallengeError| {
            let (code, message) = match kind {
                digest::ChallengeError::Malformed => (
                    "auth_invalid",
                    crate::tr!(
                        "日历服务器返回的 Digest 认证信息无效（401）",
                        "Invalid Digest challenge from the calendar server (401)."
                    ),
                ),
                digest::ChallengeError::Unsupported => (
                    "auth_unsupported",
                    crate::tr!(
                        "日历服务器要求的认证方式暂不支持（401）",
                        "The calendar authentication method is unsupported (401)."
                    ),
                ),
            };
            Failure {
                kind: code,
                status: Some(401),
                ..Failure::text(message)
            }
            .at_url(to)
        };
        let headers = first.all("WWW-Authenticate");
        let Some(mut challenge) = digest::challenge(&headers).map_err(classify)? else {
            if digest::offers_basic(&headers) {
                return if previously_challenged {
                    send(Some(&basic()))
                } else {
                    Ok(first)
                };
            }
            if headers.iter().all(|s| s.trim().is_empty()) {
                return Ok(first);
            }
            return Err(classify(digest::ChallengeError::Unsupported));
        };
        self.digest_hosts.insert(to.origin());
        let address = if to.query() == Some("") {
            to.path()
        } else {
            &to[Position::BeforePath..Position::AfterQuery]
        };
        for retry in 0..2 {
            let header = challenge
                .authorization(
                    &self.cfg.username,
                    self.secret,
                    call.verb,
                    address,
                    call.body,
                )
                .map_err(classify)?;
            let response = send(Some(&header))?;
            if response.status() != 401 {
                return Ok(response);
            }
            if retry == 0 {
                let auth = response.all("WWW-Authenticate");
                if let Some(replacement) = digest::challenge(&auth).map_err(classify)? {
                    if replacement.is_stale() && replacement.nonce() != challenge.nonce() {
                        challenge = replacement;
                        continue;
                    }
                }
            }
            break;
        }
        let mut error = Failure::status(self.cfg.provider, 401).at_url(to);
        error.kind = "auth_digest_rejected";
        Err(error)
    }
    pub(super) fn query(
        &mut self,
        verb: &str,
        start: &str,
        depth: &str,
        body: &str,
        strict: bool,
    ) -> Result<(Reply, String), Failure> {
        let call = Request { verb, depth, body };
        let mut uri = Url::parse(start).map_err(|_| bad_url())?;
        let mut redirects = 0;
        loop {
            uri.set_fragment(None);
            if !self.credentials_allowed(&uri)
                || !same_service(self.cfg.provider, &uri, &self.base)
                || uri.password().is_some()
                || !uri.username().is_empty()
            {
                return Err(untrusted());
            }
            let result = self.send(&uri, &call)?;
            let status = result.status();
            if matches!(status, 301 | 302 | 303 | 307 | 308) && redirects < 3 {
                let location = result.header("Location").ok_or_else(bad_url)?;
                uri = uri.join(location).map_err(|_| bad_url())?;
                redirects += 1;
                continue;
            }
            if !(200..300).contains(&status) {
                return Err(Failure::status(self.cfg.provider, status).at_url(&uri));
            }
            const BYTES: u64 = 10 * 1024 * 1024;
            let mut raw = String::new();
            result
                .into_reader()
                .take(BYTES + 1)
                .read_to_string(&mut raw)
                .map_err(|e| Failure::transport(&e))?;
            if raw.len() as u64 > BYTES {
                return Err(Failure::text(crate::tr!(
                    "日历服务器响应过大，请缩小日程范围",
                    "The calendar response is too large."
                )));
            }
            let reply = if strict {
                Reply::multistatus(&raw).ok_or_else(||Failure::text(crate::tr!("服务器未返回有效的 CalDAV 响应，请核对同步地址和登录方式","The server returned invalid CalDAV data. Check the sync address and sign-in method.")))?
            } else {
                Reply::read(&raw)
            };
            return Ok((reply, uri.into()));
        }
    }
}
