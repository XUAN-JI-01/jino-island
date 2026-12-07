//! Optional wireless helper lifecycle. A generation owns the right to install;
//! switching the feature off invalidates pending transfers before they commit.
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
};
mod cache;
mod source;
const BUNDLED_VERSION: &str = "1.19.2";

#[derive(Clone)]
pub(crate) struct Component {
    storage: Arc<PathBuf>,
    shared: Arc<Mutex<Installation>>,
}
#[derive(Default)]
struct Installation {
    enabled: bool,
    ticket: Option<Arc<AtomicBool>>,
    executable: Option<PathBuf>,
    error: Option<String>,
    notice: Option<&'static str>,
}
pub(crate) struct Status {
    pub enabled: bool,
    pub busy: bool,
    pub installed: bool,
    pub error: Option<String>,
    pub update_message: Option<&'static str>,
}

impl Component {
    pub(crate) fn load(root: PathBuf) -> Self {
        let directory = std::path::absolute(&root).unwrap_or(root);
        let enabled = fs::File::open(directory.join("enabled"))
            .ok()
            .is_some_and(|f| {
                let mut flag = Vec::new();
                f.take(2).read_to_end(&mut flag).is_ok() && flag == b"1"
            });
        let this = Self {
            storage: Arc::new(directory),
            shared: Arc::new(Mutex::new(Installation {
                enabled,
                ..Default::default()
            })),
        };
        if enabled {
            this.start(false, false, || {});
        }
        this
    }
    fn lock(&self) -> MutexGuard<'_, Installation> {
        self.shared.lock().unwrap_or_else(|p| p.into_inner())
    }
    pub(crate) fn status(&self) -> Status {
        let state = self.lock();
        Status {
            enabled: state.enabled,
            busy: state.ticket.is_some(),
            installed: state.executable.is_some(),
            error: state.error.clone(),
            update_message: state.notice,
        }
    }
    pub(super) fn executable(&self) -> Option<PathBuf> {
        let state = self.lock();
        state.executable.as_ref().filter(|_| state.enabled).cloned()
    }
    pub(crate) fn set_enabled(
        &self,
        on: bool,
        download_usb: bool,
        wake: impl FnOnce() + Send + 'static,
    ) -> Result<(), String> {
        {
            let mut s = self.lock();
            if s.enabled == on {
                return Ok(());
            }
            fs::create_dir_all(&*self.storage)
                .and_then(|_| {
                    crate::model::atomic_write(
                        &self.storage.join("enabled"),
                        if on { b"1" } else { b"0" },
                    )
                })
                .map_err(|_| "无法保存电量增强开关".to_owned())?;
            if let Some(old) = s.ticket.take() {
                old.store(true, Ordering::Release);
            }
            *s = Installation {
                enabled: on,
                ..Default::default()
            };
        }
        if on {
            self.start(download_usb, false, wake);
        } else {
            wake();
        }
        Ok(())
    }
    pub(crate) fn check_update(&self, wake: impl FnOnce() + Send + 'static) {
        self.start(true, true, wake);
    }
    pub(crate) fn retry(&self, wake: impl FnOnce() + Send + 'static) {
        self.start(true, false, wake);
    }
    fn start(&self, network: bool, refresh: bool, wake: impl FnOnce() + Send + 'static) {
        let ticket = Arc::<AtomicBool>::default();
        {
            let mut s = self.lock();
            if !s.enabled || s.ticket.is_some() {
                return;
            }
            s.ticket = Some(ticket.clone());
            s.error = None;
            s.notice = None;
        }
        let service = self.clone();
        let worker_ticket = ticket.clone();
        let result = std::thread::Builder::new()
            .name("capsule-battery-setup".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                let dir = if source::bundled().is_some() {
                    service.storage.join(BUNDLED_VERSION)
                } else {
                    service.storage.as_ref().clone()
                };
                let prepared = prepare(&dir, &worker_ticket, network, refresh);
                {
                    let mut s = service.lock();
                    if s.ticket
                        .as_ref()
                        .is_some_and(|id| Arc::ptr_eq(id, &worker_ticket))
                    {
                        s.ticket = None;
                        match prepared.and_then(|stage| stage.commit(&dir)) {
                            Err(message) => s.error = Some(message),
                            Ok(path) => {
                                if refresh {
                                    s.notice = Some(match &s.executable {
                                        None => crate::tr!("组件已就绪", "Component ready"),
                                        Some(old) if old == &path => {
                                            crate::tr!("已是最新版", "Already up to date")
                                        }
                                        _ => crate::tr!("组件已更新", "Component updated"),
                                    });
                                }
                                s.executable = Some(path);
                            }
                        }
                    }
                }
                wake();
            });
        if result.is_err() {
            let mut s = self.lock();
            if s.ticket.as_ref().is_some_and(|id| Arc::ptr_eq(id, &ticket)) {
                s.ticket = None;
                s.error = Some("无法启动组件安装任务".into());
            }
        }
    }
}

fn prepare(
    folder: &Path,
    cancel: &AtomicBool,
    network: bool,
    refresh: bool,
) -> Result<cache::Prepared, String> {
    if let Some(path) = source::preview(cancel)? {
        return Ok(cache::Prepared::Known(path));
    }
    let bundled = source::bundled();
    if refresh {
        if let Some(release) = source::fetch(
            folder,
            cancel,
            bundled.and_then(|_| source::version(BUNDLED_VERSION)),
        )? {
            return Ok(release);
        }
    }
    if let Some(path) = cache::verified(folder, cancel) {
        return Ok(cache::Prepared::Known(path));
    }
    if let Some(bytes) = bundled {
        let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
        let hash = digest.as_ref().iter().map(|n| format!("{n:02x}")).collect();
        return cache::stage(
            folder,
            cancel,
            crate::updates::Package {
                url: String::new(),
                size: bytes.len() as u64,
                hash,
            },
            bytes,
        );
    }
    if network && !cancel.load(Ordering::Acquire) {
        if let Some(release) = source::fetch(folder, cancel, None)? {
            return Ok(release);
        }
    }
    Err("电量组件需要重新下载".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_helper_starts_disabled_without_touching_the_profile() {
        let dir = std::env::temp_dir().join(format!("capsule-optin-{}", std::process::id()));
        assert!(!dir.exists());
        let c = Component::load(dir.clone());
        let s = c.status();
        assert!(
            !s.enabled
                && !s.installed
                && !s.busy
                && s.error.is_none()
                && s.update_message.is_none()
        );
        assert!(c.executable().is_none());
        c.retry(|| {});
        c.check_update(|| {});
        assert!(!dir.exists());
    }
}
