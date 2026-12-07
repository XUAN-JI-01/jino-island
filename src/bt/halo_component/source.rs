//! Installer feed for the separately licensed optional receiver helper.
use super::cache::{self, Prepared, Receipt};
use crate::updates;
use serde::Deserialize;
use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use url::Url;

const REPOSITORY: &str = "/xiaotangtoken/xiaotang-daozai-plugins";
const MANIFEST:&str="https://gitee.com/xiaotangtoken/xiaotang-daozai-plugins/raw/master/wireless-battery/component.json";
pub(super) fn bundled() -> Option<&'static [u8]> {
    #[cfg(daozai_bundled_halo)]
    {
        Some(include_bytes!(concat!(env!("OUT_DIR"), "/daozai-halo.exe")))
    }
    #[cfg(not(daozai_bundled_halo))]
    {
        None
    }
}

pub(super) fn version(text: &str) -> Option<[u32; 3]> {
    let mut parsed = [0; 3];
    let mut parts = text.split('.');
    for n in &mut parsed {
        let raw = parts.next()?;
        *n = raw.parse().ok()?;
        if raw != n.to_string() {
            return None;
        }
    }
    parts.next().is_none().then_some(parsed)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    version: String,
    sha256: String,
    size: u64,
}
fn metadata(input: impl Read) -> Result<([u32; 3], updates::Package), String> {
    let fail = "电量组件发布信息无效";
    let mut bytes = Vec::new();
    input
        .take(1025)
        .read_to_end(&mut bytes)
        .map_err(|_| "无法读取组件发布信息")?;
    if bytes.len() > 1024 {
        return Err(fail.into());
    }
    let r = serde_json::from_slice::<Release>(&bytes).map_err(|_| fail)?;
    let number = version(&r.version).ok_or(fail)?;
    let path = format!(
        "https://gitee.com{REPOSITORY}/releases/download/wireless-battery-v{}/daozai-halo.exe",
        r.version
    );
    let p = Receipt {
        hash: r.sha256,
        size: r.size,
    }
    .package(path)
    .ok_or(fail)?;
    Ok((number, p))
}
fn host(url: &Url, domain: &str) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some(domain)
        && url.port().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}
fn numbered(path: &str, start: &str, end: &str) -> bool {
    path.strip_prefix(start)
        .and_then(|s| s.strip_suffix(end))
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}
fn attachment(url: &Url) -> bool {
    host(url, "gitee.com")
        && url
            .path()
            .strip_prefix(REPOSITORY)
            .is_some_and(|p| numbered(p, "/attach_files/", "/download/daozai-halo.exe"))
}
fn next(first: &Url, current: &Url, location: &str, feed: bool) -> Option<Url> {
    let url = current.join(location).ok()?;
    let trusted = match (feed, current == first) {
        (true, true) => {
            host(&url, "raw.giteeusercontent.com")
                && url.path() == first.path()
                && url
                    .query_pairs()
                    .any(|(k, v)| k == "signature" && !v.is_empty())
        }
        (false, true) => attachment(&url),
        (false, false) => {
            attachment(current)
                && host(&url, "foruda.gitee.com")
                && numbered(url.path(), "/attach_file/", "/daozai-halo.exe")
        }
        _ => false,
    };
    trusted.then_some(url)
}
fn get(
    client: &ureq::Agent,
    first: &Url,
    feed: bool,
    cancel: &AtomicBool,
) -> Result<ureq::Response, String> {
    let mut url = first.clone();
    for _ in 0..=2 {
        if cancel.load(Ordering::Acquire) {
            return Err("已取消下载".into());
        }
        let mut request = client
            .get(url.as_str())
            .set(
                "User-Agent",
                concat!("JinoIsland/", env!("CARGO_PKG_VERSION")),
            )
            .set("Accept", "*/*");
        if feed {
            request = request.set("Cache-Control", "no-cache");
        }
        let result = request.call().map_err(|e| match e {
            ureq::Error::Status(404, _) if feed => "官方电量组件暂未发布",
            _ => "无法下载电量组件",
        })?;
        match result.status() {
            200 => return Ok(result),
            301..=303 | 307 | 308 => {
                url = next(
                    first,
                    &url,
                    result.header("Location").ok_or("缺少下载地址")?,
                    feed,
                )
                .ok_or("组件下载地址无效")?
            }
            _ => return Err("无法下载电量组件".into()),
        }
    }
    Err("组件下载地址跳转过多".into())
}
pub(super) fn fetch(
    dir: &Path,
    cancel: &AtomicBool,
    min: Option<[u32; 3]>,
) -> Result<Option<Prepared>, String> {
    let client = updates::http_agent_builder()?.redirects(0).build();
    let meta = Url::parse(MANIFEST).expect("fixed HTTPS feed");
    let (v, p) = metadata(get(&client, &meta, true, cancel)?.into_reader())?;
    if min.is_some_and(|baseline| v <= baseline) {
        return Ok(None);
    }
    let dest = dir.join(format!("daozai-halo-{}.exe", p.hash));
    if cache::verified(dir, cancel) == Some(dest.clone()) {
        return Ok(Some(Prepared::Known(dest)));
    }
    let source = Url::parse(&p.url).map_err(|_| "组件下载地址无效")?;
    cache::stage(
        dir,
        cancel,
        p,
        get(&client, &source, false, cancel)?.into_reader(),
    )
    .map(Some)
}
pub(super) fn preview(cancel: &AtomicBool) -> Result<Option<PathBuf>, String> {
    if option_env!("DAOZAI_TEST_BUILD").is_none() {
        return Ok(None);
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Feed {
        artifact: PathBuf,
        package: Receipt,
    }
    let path = std::env::current_exe()
        .map_err(|_| "无法查找验收程序")?
        .with_file_name("wireless-battery-test.json");
    let f = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("无法读取验收源".into()),
    };
    let mut data = Vec::new();
    f.take(4097)
        .read_to_end(&mut data)
        .map_err(|_| "无法读取验收源")?;
    if data.len() > 4096 {
        return Err("验收源太大".into());
    }
    let spec: Feed = serde_json::from_slice(&data).map_err(|_| "无效的验收源")?;
    if !spec.artifact.is_absolute()
        || spec
            .artifact
            .file_name()
            .is_none_or(|n| n != "daozai-halo.exe")
    {
        return Err("无效的验收程序路径".into());
    }
    let pkg = spec
        .package
        .package(String::new())
        .ok_or("无效的验收摘要")?;
    updates::transfer(
        &mut File::open(&spec.artifact).map_err(|_| "无法读取验收组件")?,
        &mut io::sink(),
        &pkg,
        cancel,
        |_| {},
    )
    .map_err(|_| "验收组件校验失败")?;
    Ok(Some(spec.artifact))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_manifest_bounds_and_component_redirect_authorities_are_enforced() {
        let base = Url::parse(MANIFEST).unwrap();
        assert!(next(
            &base,
            &base,
            &format!(
                "https://raw.giteeusercontent.com{}?signature=ok",
                base.path()
            ),
            true
        )
        .is_some());
        for target in [
            "http://gitee.com/x",
            "https://user@gitee.com/path",
            "https://other.host/path",
            "//gitee.com.evil/path",
        ] {
            assert!(next(&base, &base, target, true).is_none());
            assert!(next(&base, &base, target, false).is_none());
        }
        assert!(metadata(&[b' '; 1025][..]).is_err());
        assert_eq!(version("1.19.2"), Some([1, 19, 2]));
        for v in ["v1.19.2", "1.019.2", "+1.19.2", "1.19", "1.19.2.foo"] {
            assert!(version(v).is_none());
        }
    }
}
