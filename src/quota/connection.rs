use std::time::Duration;

pub(crate) fn http_agent() -> ureq::Agent {
    http_agent_with_connect_timeout(Duration::from_secs(30))
}
pub(crate) fn http_agent_with_connect_timeout(connect: Duration) -> ureq::Agent {
    let builder = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(connect)
        .timeout(Duration::from_secs(15));
    let from_env = [
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ]
    .into_iter()
    .find_map(|key| ureq::Proxy::new(std::env::var(key).ok()?.trim()).ok());
    let proxy = from_env.or_else(|| ureq::Proxy::new(system_proxy()?).ok());
    match proxy {
        Some(proxy) => builder.proxy(proxy),
        None => builder,
    }
    .build()
}
#[cfg(any(windows, test))]
fn proxy_endpoint(setting: &str) -> Option<String> {
    let setting = setting.trim();
    let server = if setting.contains('=') {
        ["https", "http"].into_iter().find_map(|preferred| {
            setting
                .split(';')
                .filter_map(|entry| entry.split_once('='))
                .find_map(|(scheme, host)| {
                    let host = host.trim();
                    (scheme.trim().eq_ignore_ascii_case(preferred) && !host.is_empty())
                        .then_some(host)
                })
        })?
    } else {
        setting
    };
    if server.is_empty() {
        return None;
    }
    Some(if server.contains("://") {
        server.to_owned()
    } else {
        format!("http://{server}")
    })
}
#[cfg(not(windows))]
pub(crate) fn system_proxy() -> Option<String> {
    None
}
#[cfg(windows)]
pub(crate) fn system_proxy() -> Option<String> {
    use windows::{
        core::w,
        Win32::System::Registry::{
            RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
        },
    };
    let root = w!(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings");
    let mut enabled = 0u32;
    let mut length = std::mem::size_of_val(&enabled) as u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            root,
            w!("ProxyEnable"),
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::from_mut(&mut enabled).cast()),
            Some(&mut length),
        )
        .ok()
        .ok()?;
        if enabled == 0 || length != 4 {
            return None;
        }
        length = 0;
        RegGetValueW(
            HKEY_CURRENT_USER,
            root,
            w!("ProxyServer"),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut length),
        )
        .ok()
        .ok()?;
        if !(2..=65536).contains(&length) || length % 2 != 0 {
            return None;
        }
        let mut buffer = vec![0u16; (length / 2) as usize];
        RegGetValueW(
            HKEY_CURRENT_USER,
            root,
            w!("ProxyServer"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut length),
        )
        .ok()
        .ok()?;
        let end = buffer.iter().position(|u| *u == 0).unwrap_or(buffer.len());
        proxy_endpoint(&String::from_utf16(&buffer[..end]).ok()?)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_proxy_list_prefers_https_and_accepts_plain_endpoints() {
        assert_eq!(
            proxy_endpoint("HTTP=old:80; HTTPS = proxy.test:443; socks=local"),
            Some("http://proxy.test:443".into())
        );
        assert_eq!(
            proxy_endpoint("http=127.0.0.1:1081"),
            Some("http://127.0.0.1:1081".into())
        );
        assert_eq!(proxy_endpoint("socks=skip"), None);
        assert_eq!(proxy_endpoint("  "), None);
        assert_eq!(
            proxy_endpoint("https://proxy.test:8443"),
            Some("https://proxy.test:8443".into())
        );
    }
}
