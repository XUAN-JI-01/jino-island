use super::{
    http_agent_builder, https_host, metadata, package_name, release_info, valid_package_fields, valid_sha256,
    version, CheckFailure, CheckResult, Package, Release, API, MAX_METADATA, MAX_SERVER_WAIT, RELEASES,
    REPOSITORY, RETRY_INTERVAL,
};
use std::{io::Read, time::Duration};
use url::Url;

type HttpResult = Result<ureq::Response, CheckFailure>;
const RAW_REPO: &str = "https://raw.githubusercontent.com/XUAN-JI-01/jino-island";

fn invalid() -> CheckFailure {
    crate::tr!(
        "GitHub 返回的更新信息无效，可打开发布页查看。",
        "Invalid release information from GitHub. See the release page."
    )
    .into()
}

pub(super) fn request(agent: &ureq::Agent, method: &str, url: &str) -> HttpResult {
    let mut request = agent
        .request(method, url)
        .set("User-Agent", concat!("Jino-Island/", env!("CARGO_PKG_VERSION")))
        .set("Accept-Encoding", "identity");
    if url == API {
        request = request.set("Accept", "application/vnd.github+json");
    }
    request.call().map_err(http_error)
}

pub(super) fn http_error(error: ureq::Error) -> CheckFailure {
    let ureq::Error::Status(status, response) = error else {
        return crate::tr!(
            "无法连接 GitHub，请检查网络或代理后重试。",
            "Could not reach GitHub. Check your connection or proxy."
        )
        .into();
    };
    let now = chrono::Utc::now().timestamp();
    let retry = response.header("Retry-After").and_then(|value| {
        value
            .trim()
            .parse::<u64>()
            .ok()
            .map(|seconds| now.saturating_add(seconds.min(MAX_SERVER_WAIT as u64) as i64))
            .or_else(|| {
                chrono::DateTime::parse_from_rfc2822(value)
                    .ok()
                    .map(|date| date.timestamp())
            })
    });
    let exhausted = response.header("X-RateLimit-Remaining") == Some("0");
    let reset = if exhausted {
        response.header("X-RateLimit-Reset").and_then(|s| s.parse::<i64>().ok())
    } else {
        None
    };
    let limited = status == 429
        || status == 403
            && (exhausted
                || response.has("Retry-After")
                || serde_json::from_reader::<_, serde_json::Value>(response.into_reader().take(8192)).is_ok_and(
                    |body| {
                        body["message"]
                            .as_str()
                            .is_some_and(|s| s.to_ascii_lowercase().contains("rate limit"))
                    },
                ));
    if limited || (status == 503 && retry.is_some()) {
        let retry_at = retry
            .into_iter()
            .chain(reset)
            .max()
            .unwrap_or(now + RETRY_INTERVAL.as_secs() as i64)
            .clamp(now + 1, now + MAX_SERVER_WAIT);
        let message = if limited {
            crate::tr!(
                "GitHub 暂时限制了这个网络的更新请求。",
                "GitHub temporarily limited update requests from this network."
            )
        } else {
            crate::tr!(
                "GitHub 更新服务暂时不可用。",
                "The GitHub update service is temporarily unavailable."
            )
        };
        return CheckFailure {
            message: message.into(),
            retry_at: Some(retry_at),
        };
    }
    match status {
        403 => crate::tr!(
            "GitHub 拒绝访问（403），可打开发布页查看。",
            "GitHub denied access (403). See the release page."
        ),
        404 => crate::tr!(
            "未找到正式版本或对应附件，可查看发布页。",
            "The release or its asset was not found. See the release page."
        ),
        _ => crate::tr!(
            "GitHub 更新服务暂时不可用，可稍后再试。",
            "The GitHub update service is unavailable. Try again later."
        ),
    }
    .into()
}

pub(super) fn check_github() -> CheckResult {
    let agent = http_agent_builder()?
        .timeout(Duration::from_secs(6))
        .https_only(true)
        .redirects(0)
        .build();
    check(env!("CARGO_PKG_VERSION"), &|method, url| request(&agent, method, url))
}

fn check(current: &str, fetch: &impl Fn(&str, &str) -> HttpResult) -> CheckResult {
    // The documented latest-release link needs no GitHub REST API quota. Read just
    // the redirect; when up to date, no page, asset or changelog is downloaded.
    let public_tag = fetch("HEAD", RELEASES).and_then(|response| latest_tag(&response));
    let tag = match public_tag {
        Ok(tag) => tag,
        Err(error) if error.retry_at.is_some() => return Err(error),
        Err(_) => {
            let response = fetch("GET", API)?;
            if response.status() != 200 {
                return Err(invalid());
            }
            return Ok(release_info(&metadata(response)?, current)?);
        }
    };
    if version(&tag).ok_or_else(invalid)? <= version(current).ok_or_else(invalid)? {
        return Ok(None);
    }

    let mut release = Release {
        page: format!("{REPOSITORY}/releases/tag/{tag}"),
        version: tag.clone(),
        notes: String::new(),
        package: None,
        retry_at: None,
    };
    match published_package(&tag, fetch) {
        Ok(package) => release.package = Some(package),
        Err(error) => release.retry_at = error.retry_at,
    }
    if release.retry_at.is_none() {
        // Pin release notes to the same immutable tag as the archive. A missing
        // changelog never prevents installation of an independently verified ZIP.
        let notes = fetch("GET", &format!("{RAW_REPO}/{tag}/CHANGELOG.md"))
            .and_then(|response| read_text(response, MAX_METADATA));
        match notes {
            Ok(notes) => release.notes = changelog_section(&notes, &tag),
            Err(error) => release.retry_at = error.retry_at,
        }
    }
    Ok(Some(release))
}

fn redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

fn latest_tag(response: &ureq::Response) -> Result<String, CheckFailure> {
    if !redirect(response.status()) {
        return Err(invalid());
    }
    let target = Url::parse(RELEASES)
        .and_then(|base| base.join(response.header("Location").unwrap_or("")))
        .map_err(|_| invalid())?;
    let tag = target
        .as_str()
        .strip_prefix(&format!("{REPOSITORY}/releases/tag/"))
        .ok_or_else(invalid)?;
    version(tag).ok_or_else(invalid)?;
    Ok(tag.to_owned())
}

pub(super) fn asset_response(
    fetch: &impl Fn(&str, &str) -> HttpResult,
    method: &str,
    initial: &str,
) -> HttpResult {
    let path = initial
        .strip_prefix(&format!("{REPOSITORY}/releases/download/"))
        .ok_or_else(invalid)?;
    let (tag, asset) = path.split_once('/').ok_or_else(invalid)?;
    if version(tag).is_none() || (asset != "SHA256SUMS.txt" && asset != package_name(tag)) {
        return Err(invalid());
    }
    let mut address = Url::parse(initial).map_err(|_| invalid())?;
    for _ in 0..4 {
        let response = fetch(method, address.as_str())?;
        if response.status() == 200 {
            return Ok(response);
        }
        if !redirect(response.status()) {
            return Err(invalid());
        }
        let next = address
            .join(response.header("Location").ok_or_else(invalid)?)
            .map_err(|_| invalid())?;
        if !["release-assets.githubusercontent.com", "objects.githubusercontent.com"]
            .iter()
            .any(|host| https_host(&next, host))
        {
            return Err(invalid());
        }
        address = next;
    }
    Err(invalid())
}

fn read_text(response: ureq::Response, limit: usize) -> Result<String, CheckFailure> {
    if response.status() != 200 {
        return Err(invalid());
    }
    let mut text = String::new();
    response
        .into_reader()
        .take(limit as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|_| invalid())?;
    if text.len() > limit {
        return Err(invalid());
    }
    Ok(text)
}

fn published_package(tag: &str, fetch: &impl Fn(&str, &str) -> HttpResult) -> Result<Package, CheckFailure> {
    let base = format!("{REPOSITORY}/releases/download/{tag}");
    let name = package_name(tag);
    let sums = read_text(
        asset_response(fetch, "GET", &format!("{base}/SHA256SUMS.txt"))?,
        16 * 1024,
    )?;
    let mut matches = sums.trim_start_matches('\u{feff}').lines().filter_map(|line| {
        let (digest, path) = line.trim().split_once(char::is_whitespace)?;
        let path = path.trim_start();
        (path.strip_prefix('*').unwrap_or(path) == name).then_some(digest)
    });
    let hash = matches.next().ok_or_else(invalid)?;
    if matches.next().is_some() || !valid_sha256(hash) {
        return Err(invalid());
    }
    let url = format!("{base}/{name}");
    let archive = asset_response(fetch, "HEAD", &url)?;
    let size = archive
        .header("Content-Length")
        .and_then(|size| size.parse::<u64>().ok())
        .ok_or_else(invalid)?;
    if !valid_package_fields(size, hash) {
        return Err(invalid());
    }
    Ok(Package {
        url,
        hash: hash.to_ascii_lowercase(),
        size,
    })
}

fn changelog_section(text: &str, tag: &str) -> String {
    let mut lines = text.lines().skip_while(|line| {
        let Some(header) = line.strip_prefix("## ") else {
            return true;
        };
        let number = header
            .trim_start_matches(['v', 'V'])
            .split(|c: char| !c.is_ascii_digit() && c != '.')
            .next()
            .unwrap_or("");
        let heading = if number.matches('.').count() == 1 {
            format!("{number}.0")
        } else {
            number.to_owned()
        };
        version(&heading) != version(tag)
    });
    if lines.next().is_none() {
        return String::new();
    }
    lines
        .take_while(|line| !line.starts_with("## "))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn location(target: &str) -> ureq::Response {
        format!("HTTP/1.1 302 Found\r\nLocation: {target}\r\n\r\n")
            .parse()
            .unwrap()
    }

    #[test]
    fn up_to_date_needs_only_one_public_request_and_no_api_quota() {
        for installed in ["3.0.1", "10.0.0"] {
            let calls = Cell::new(0);
            let result = check(installed, &|method, url| {
                calls.set(calls.get() + 1);
                assert_eq!((method, url), ("HEAD", RELEASES));
                Ok(location("/XUAN-JI-01/jino-island/releases/tag/v3.0.1"))
            })
            .unwrap();
            assert!(result.is_none());
            assert_eq!(calls.get(), 1);
        }
    }

    #[test]
    fn public_release_pins_notes_and_verified_archive_to_the_same_tag_without_rest() {
        let hash = "A3".repeat(32);
        let name = package_name("v3.1.0");
        let base = format!("{REPOSITORY}/releases/download/v3.1.0");
        let zip = format!("{base}/{name}");
        let release = check("3.0.9", &|method, url| match (method, url) {
            ("HEAD", RELEASES) => Ok(location(&format!("{REPOSITORY}/releases/tag/v3.1.0"))),
            ("GET", value) if value == format!("{base}/SHA256SUMS.txt") => {
                Ok(location("https://release-assets.githubusercontent.com/sums"))
            }
            ("GET", "https://release-assets.githubusercontent.com/sums") => Ok(ureq::Response::new(
                200,
                "OK",
                &format!("{}  ignored.exe\r\n{hash}  {name}\r\n", "1".repeat(64)),
            )
            .unwrap()),
            ("HEAD", value) if value == zip => {
                Ok(location("https://release-assets.githubusercontent.com/archive"))
            }
            ("HEAD", "https://release-assets.githubusercontent.com/archive") => {
                Ok("HTTP/1.1 200 OK\r\nContent-Length: 15354514\r\n\r\n".parse().unwrap())
            }
            ("GET", value) if value == format!("{RAW_REPO}/v3.1.0/CHANGELOG.md") => Ok(ureq::Response::new(
                200,
                "OK",
                "# 更新日志\r\n## V3.1（正式版）\r\n- 这次的改动\r\n\r\n## V3.0\r\n- 上次的改动\r\n",
            )
            .unwrap()),
            _ => panic!("unexpected {method} {url}"),
        })
        .unwrap()
        .unwrap();
        let package = release.package.unwrap();
        assert_eq!(
            (release.version.as_str(), release.notes.as_str()),
            ("v3.1.0", "- 这次的改动")
        );
        assert_eq!(package.url, zip);
        assert_eq!(package.hash, hash.to_ascii_lowercase());
        assert_eq!(package.size, 15_354_514);
    }

    #[test]
    fn rejects_unrelated_tags_and_untrusted_or_ambiguous_assets() {
        for page in [
            "https://example.com/releases/tag/v8.0.0",
            "https://github.com/unrelated/repo/releases/tag/v8.0.0",
            "/XUAN-JI-01/jino-island/releases/tag/v3.1.0-beta",
            "/XUAN-JI-01/jino-island/releases/tag/v3.1.0?query=1",
        ] {
            assert!(latest_tag(&location(page)).is_err());
        }
        let name = package_name("v3.1.0");
        let valid = format!("{}  {name}", "f".repeat(64));
        for (body, size) in [
            ("", "123"),
            ("not-a-hash  Jino-Island-v3.1.0-windows-x64.zip", "123"),
            (&format!("{valid}\n{valid}"), "123"),
            (&valid, "0"),
            (&valid, "9999999999"),
        ] {
            let result = published_package("v3.1.0", &|method, url| {
                if url.ends_with("SHA256SUMS.txt") {
                    return Ok(ureq::Response::new(200, "OK", body).unwrap());
                }
                assert_eq!(method, "HEAD");
                Ok(format!("HTTP/1.1 200 OK\r\nContent-Length: {size}\r\n\r\n")
                    .parse()
                    .unwrap())
            });
            assert!(result.is_err());
        }
        for target in [
            "https://example.com/file",
            "http://objects.githubusercontent.com/file",
            "https://guest@release-assets.githubusercontent.com/file",
            "https://github.com/unrelated/repo",
        ] {
            assert!(asset_response(
                &|_, url| {
                    assert!(url.starts_with(REPOSITORY), "unexpected outgoing request to {url}");
                    Ok(location(target))
                },
                "GET",
                &format!("{REPOSITORY}/releases/download/v3.1.0/{name}")
            )
            .is_err());
        }
    }

    #[test]
    fn proxy_rewritten_page_or_unknown_redirect_falls_back_only_to_the_official_api() {
        for rewritten in [true, false] {
            let result = check("3.0.1", &|method, url| match (method, url) {
                ("HEAD", RELEASES) if rewritten => Ok(ureq::Response::new(200, "OK", "cached HTML").unwrap()),
                ("HEAD", RELEASES) => Ok(location("https://example.com/unrelated/release/tag/v9.0.0")),
                ("GET", API) => Ok(ureq::Response::new(
                    200,
                    "OK",
                    r#"{"tag_name":"v3.0.2","draft":false,"prerelease":false,"body":"正式版"}"#,
                )
                .unwrap()),
                _ => panic!("unexpected outgoing request: {method} {url}"),
            })
            .unwrap()
            .unwrap();
            assert_eq!(result.version, "v3.0.2");
            assert_eq!(result.notes, "正式版");
        }
    }

    #[test]
    fn public_page_outage_still_uses_rest_and_respects_rate_limit_deadlines() {
        let reset = chrono::Utc::now().timestamp() + 900;
        let error = check("3.0.1", &|method, url| match (method, url) {
            ("HEAD", RELEASES) => Err("network unavailable".into()),
            ("GET", API) => {
                let response = format!("HTTP/1.1 403 Forbidden\r\nX-RateLimit-Remaining: 0\r\nX-RateLimit-Reset: {reset}\r\nRetry-After: 60\r\n\r\n").parse().unwrap();
                Err(http_error(ureq::Error::Status(403, response)))
            }
            _ => panic!("unexpected {method} {url}"),
        }).unwrap_err();
        assert_eq!(error.retry_at, Some(reset));
        let date = chrono::DateTime::from_timestamp(reset, 0).unwrap().to_rfc2822();
        let response = format!("HTTP/1.1 503 Unavailable\r\nRetry-After: {date}\r\n\r\n")
            .parse()
            .unwrap();
        assert_eq!(http_error(ureq::Error::Status(503, response)).retry_at, Some(reset));
    }

    #[test]
    fn a_known_new_release_remains_visible_if_checksums_are_unavailable() {
        let reset = chrono::Utc::now().timestamp() + 120;
        let result = check("3.0.1", &|method, url| match (method, url) {
            ("HEAD", RELEASES) => Ok(location(&format!("{REPOSITORY}/releases/tag/v3.0.2"))),
            ("GET", url) if url.ends_with("SHA256SUMS.txt") => Err(CheckFailure {
                message: "retry later".into(),
                retry_at: Some(reset),
            }),
            _ => panic!("unexpected {method} {url}"),
        })
        .unwrap()
        .unwrap();
        assert_eq!(result.page, format!("{REPOSITORY}/releases/tag/v3.0.2"));
        assert!(result.package.is_none());
        assert_eq!(result.retry_at, Some(reset));
    }

    #[test]
    #[ignore = "checks the real public release metadata over HTTPS"]
    fn live_public_release_supplies_a_verified_update_without_using_the_api() {
        let agent = http_agent_builder().unwrap().https_only(true).redirects(0).build();
        let fetch = |method: &str, url: &str| {
            assert_ne!(url, API);
            request(&agent, method, url)
        };
        let release = check("0.0.0", &fetch).unwrap().unwrap();
        let package = release.package.expect("latest official ZIP and checksum");
        assert!(valid_package_fields(package.size, &package.hash));
        assert!(release.page.ends_with(&release.version));
        assert!(!release.notes.is_empty());
        let archive = asset_response(&fetch, "GET", &package.url).unwrap();
        super::super::transfer(
            &mut archive.into_reader(),
            &mut std::io::sink(),
            &package,
            &std::sync::atomic::AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        println!(
            "Public release {} verified: {} bytes, SHA-256 {}",
            release.version, package.size, package.hash
        );
    }
}
