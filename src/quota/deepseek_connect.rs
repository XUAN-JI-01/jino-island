use super::super::{Account, Config, Provider, Snapshot};
use super::{forget_slot, remember, request};
use std::sync::mpsc;

pub struct Connected {
    key: String,
    slot: String,
    label: String,
    snapshot: Snapshot,
}
pub struct Commit {
    pub id: String,
    pub snapshot: Snapshot,
    pub cleanup_warning: Option<String>,
}
pub struct Connect {
    result: mpsc::Receiver<Result<Connected, String>>,
}

fn references(config: &Config, slot: &str) -> bool {
    config
        .accounts
        .iter()
        .any(|a| a.provider == Provider::DeepSeek && a.slot.as_deref() == Some(slot))
}
pub(crate) fn forget_detached(config: &Config, prior: &Account) -> Result<(), String> {
    match prior.slot.as_deref() {
        Some(slot) if prior.provider == Provider::DeepSeek && !references(config, slot) => {
            forget_slot(slot)
        }
        _ => Ok(()),
    }
}
impl Connected {
    fn prepare(
        alias: String,
        key: String,
        validate: impl FnOnce(&str) -> Result<Snapshot, String>,
    ) -> Result<Self, String> {
        let key = key.trim().to_owned();
        if key.is_empty() || key.chars().any(char::is_whitespace) {
            return Err("请输入有效的 API Key".into());
        }
        let snapshot = validate(&key)?;
        let digest = ring::digest::digest(&ring::digest::SHA256, key.as_bytes());
        let slot = digest.as_ref().iter().map(|x| format!("{x:02x}")).collect();
        let label = if alias.trim().is_empty() {
            "DeepSeek"
        } else {
            alias.trim()
        }
        .to_owned();
        Ok(Self {
            key,
            slot,
            label,
            snapshot,
        })
    }
    pub(crate) fn finish(
        self,
        config: &mut Config,
        target: Option<&str>,
    ) -> Result<Commit, String> {
        self.finish_with(config, target, remember, Config::save_checked, forget_slot)
    }
    fn finish_with(
        self,
        config: &mut Config,
        target: Option<&str>,
        store: impl FnOnce(&str, &str) -> Result<bool, String>,
        save: impl FnOnce(&Config) -> Result<(), String>,
        forget: impl Fn(&str) -> Result<(), String>,
    ) -> Result<Commit, String> {
        let prior = target
            .and_then(|id| {
                config
                    .accounts
                    .iter()
                    .find(|a| a.id == id && a.provider == Provider::DeepSeek)
            })
            .and_then(|a| a.slot.clone());
        let mut candidate = config.clone();
        let id = match target {
            Some(id) => candidate.reconnect_deepseek(id, self.slot.clone(), self.label)?,
            None => candidate.connect_deepseek(self.slot.clone(), self.label),
        };
        let created = store(&self.slot, &self.key)?;
        if let Err(error) = save(&candidate) {
            if created && !references(config, &self.slot) {
                if let Err(reason) = forget(&self.slot) {
                    return Err(format!("{error}；{reason}"));
                }
            }
            return Err(error);
        }
        *config = candidate;
        let cleanup_warning = prior
            .filter(|slot| !references(config, slot))
            .and_then(|slot| forget(&slot).err());
        Ok(Commit {
            id,
            snapshot: self.snapshot,
            cleanup_warning,
        })
    }
}
impl Connect {
    pub fn start(alias: String, key: String) -> Self {
        Self::start_with(alias, key, |secret| {
            request(&super::super::http_agent(), secret).map_err(|(msg, _)| msg)
        })
    }
    fn start_with(
        alias: String,
        key: String,
        validate: impl FnOnce(&str) -> Result<Snapshot, String> + Send + 'static,
    ) -> Self {
        let (send, result) = mpsc::sync_channel(1);
        let _ = std::thread::Builder::new()
            .name("capsule-deepseek-preview".into())
            .spawn(move || {
                let _ = send.send(Connected::prepare(alias, key, validate));
            });
        Self { result }
    }
    pub fn poll(&self) -> Option<Result<Connected, String>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("额度连接线程已结束，请重试".into())),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, time::Duration};
    fn draft() -> Connected {
        Connected::prepare("work".into(), "fixture-without-secrets".into(), |_| {
            Ok(Snapshot::default())
        })
        .unwrap()
    }
    #[test]
    fn refused_key_and_cross_account_collision_never_reach_credential_storage() {
        let denied = Connected::prepare(String::new(), "invalid fixture".into(), |_| {
            panic!("invalid syntax reached the service")
        });
        assert!(denied.is_err());
        let denied = Connected::prepare(String::new(), "denied-fixture".into(), |_| {
            Err("provider refused".into())
        });
        assert!(matches!(denied, Err(reason) if reason == "provider refused"));

        let mut config = Config::default();
        let other = draft();
        let target = config.connect_deepseek("old-binding".into(), "first".into());
        config.connect_deepseek(other.slot.clone(), "second".into());
        let before = config.clone();
        let result = other.finish_with(
            &mut config,
            Some(&target),
            |_, _| panic!("other account's credential would be replaced"),
            |_| panic!("invalid candidate would be saved"),
            |_| panic!("existing credential would be removed"),
        );
        assert!(result.is_err());
        assert_eq!(config, before);
    }
    #[test]
    fn failed_new_ref_rolls_back_but_existing_ref_and_full_preferences_survive() {
        for existing in [true, false] {
            let mut config = Config::default();
            let id = config.connect_deepseek("prior".into(), "start".into());
            config.accounts[0].enabled = false;
            config.accounts[0].pinned = true;
            let before = config.clone();
            let log = RefCell::new(Vec::new());
            let prepared = draft();
            let target = prepared.slot.clone();
            let result = prepared.finish_with(
                &mut config,
                Some(&id),
                |_, _| {
                    log.borrow_mut().push("store".to_owned());
                    Ok(!existing)
                },
                |_| {
                    log.borrow_mut().push("save".to_owned());
                    Err("disk".into())
                },
                |slot| {
                    log.borrow_mut().push(slot.to_owned());
                    Ok(())
                },
            );
            assert!(result.is_err());
            assert_eq!(config, before);
            let mut expected = vec!["store".to_owned(), "save".to_owned()];
            if !existing {
                expected.push(target);
            }
            assert_eq!(*log.borrow(), expected);
        }
    }
    #[test]
    fn commit_deletes_prior_reference_after_durable_save_and_preserves_alias_pins_and_identity() {
        let mut config = Config::default();
        let id = config.connect_deepseek("prior".into(), "a".into());
        config.accounts[0].enabled = false;
        config.accounts[0].pinned = true;
        config
            .colors
            .insert(id.clone(), super::super::super::Accent::Blue);
        let trace = RefCell::new(Vec::new());
        let d = draft();
        let new = d.slot.clone();
        let result = d
            .finish_with(
                &mut config,
                Some(&id),
                |_, _| {
                    trace.borrow_mut().push("remember");
                    Ok(true)
                },
                |saved| {
                    assert_eq!(saved.accounts[0].slot.as_deref(), Some(new.as_str()));
                    trace.borrow_mut().push("saved");
                    Ok(())
                },
                |old| {
                    assert_eq!(old, "prior");
                    trace.borrow_mut().push("cleaned");
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(*trace.borrow(), ["remember", "saved", "cleaned"]);
        assert_eq!(result.id, id);
        assert!(!config.accounts[0].enabled && config.accounts[0].pinned);
        assert_eq!(config.colors[&id], super::super::super::Accent::Blue);
    }
    #[test]
    fn cancellation_discards_an_inflight_draft_without_writing_a_key() {
        let (entered, began) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (finished, observed) = mpsc::channel();
        let validation = Connect::start_with(String::new(), "local-fixture".into(), move |_| {
            entered.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(2)).unwrap();
            finished.send(()).unwrap();
            Ok(Snapshot::default())
        });
        began.recv_timeout(Duration::from_secs(2)).unwrap();
        drop(validation);
        release.send(()).unwrap();
        observed.recv_timeout(Duration::from_secs(2)).unwrap();
    }
}
