//! Additional Dreamina sign-ins are isolated by the official CLI, never by copying tokens.
use super::*;
use crate::app::Cmd;
use crate::quota::{Account, Event, Provider, Snapshot};

fn new_id() -> Result<String, String> {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0u8; 12];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "无法生成登录标识")?;
    Ok(format!(
        "jino-{}",
        bytes.iter().map(|x| format!("{x:02x}")).collect::<String>()
    ))
}
fn profile(a: &Account) -> Result<&str, String> {
    let id = a.slot.as_deref().unwrap_or_default();
    if a.provider != Provider::Jimeng
        || a.id != id
        || !id
            .strip_prefix("jino-")
            .is_some_and(|v| v.len() == 24 && v.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("此即梦账号没有有效的独立登录，请重新添加。".into());
    }
    Ok(id)
}
pub(crate) fn snapshot(n: f64) -> Snapshot {
    Snapshot {
        at: chrono::Utc::now().timestamp(),
        credits: Some(crate::quota::workbuddy::Credits {
            remaining: n,
            packages: Vec::new(),
        }),
        ..Default::default()
    }
}
pub(crate) fn fetch_profile(a: &Account) -> Result<Snapshot, String> {
    let id = profile(a)?;
    let p = find_cli("").ok_or("找不到即梦官方工具，请在账号详情中重新连接。")?;
    link::read_profile(Some(id), &p, &AtomicBool::new(false)).map(snapshot)
}
pub(crate) fn clear_button(ui: &mut egui::Ui, key: &str) -> bool {
    let id = egui::Id::new(("clear-jimeng", key));
    let mut confirmed = false;
    let now = ui.input(|i| i.time);
    let expiry = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(-1.);
    let armed = now < expiry;
    let action = ui
        .button(if armed { "确认清除" } else { "清除" })
        .on_hover_text("只清除小岛里的账号与读数，保留官方工具登录。");
    if action.clicked() {
        confirmed = armed;
        ui.data_mut(|d| d.insert_temp(id, if armed { -1. } else { now + 5. }));
        ui.ctx().request_repaint_after(Duration::from_secs(5));
    } else if armed
        && (action.clicked_elsewhere() || ui.input(|i| i.key_pressed(egui::Key::Escape)))
    {
        ui.data_mut(|d| d.remove::<f64>(id));
    }
    confirmed
}
pub(crate) struct Login {
    id: String,
    rx: mpsc::Receiver<Progress>,
    cancel: Arc<AtomicBool>,
    link: Option<(String, Option<String>)>,
    notice: String,
}
impl Drop for Login {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Login {
    fn start(ctx: &egui::Context, id: String) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let ctx = ctx.clone();
        let key = id.clone();
        std::thread::Builder::new()
            .name("jimeng-profile".into())
            .spawn(move || {
                let post = |event| {
                    let _ = tx.send(event);
                    ctx.request_repaint();
                };
                let result = link::connect_profile(Some(&key), "", &stop, post);
                post(Progress::Done(result));
            })
            .map_err(|_| "无法启动即梦登录。")?;
        Ok(Self {
            id,
            rx,
            cancel,
            link: None,
            notice: "正在准备独立登录…".into(),
        })
    }
}
impl App {
    fn commit_profile(&mut self, id: String, n: f64) -> Result<(), String> {
        let mut next = self.quota.config.clone();
        let alias = self.quota.alias.trim();
        if let Some(key) = &self.quota.connect_target {
            let a = next
                .accounts
                .iter_mut()
                .find(|a| &a.id == key)
                .ok_or("原账号已移除")?;
            if profile(a)? != id {
                return Err("账号已更改，请重新连接。".into());
            }
            a.enabled = true;
            if !alias.is_empty() {
                a.alias = alias.to_owned();
            }
        } else {
            if next.accounts.iter().any(|a| a.id == id) {
                return Err("请重新开始登录。".into());
            }
            let mut index = if self.settings.dabai.jimeng_enabled {
                2
            } else {
                1
            };
            while next
                .accounts
                .iter()
                .any(|a| a.alias == format!("即梦 {index}"))
            {
                index += 1
            }
            let alias = if alias.is_empty() {
                format!("即梦 {index}")
            } else {
                alias.to_owned()
            };
            let a = Account {
                id: id.clone(),
                alias,
                provider: Provider::Jimeng,
                source: Default::default(),
                slot: Some(id.clone()),
                enabled: true,
                pinned: true,
            };
            profile(&a)?;
            next.accounts.push(a);
        }
        next.selected = id.clone();
        next.save_checked()?;
        self.dabai.jimeng.selected = false;
        self.quota.config = next;
        self.quota_event(Event {
            id,
            result: Ok(snapshot(n)),
        });
        self.pending.push(Cmd::QuotaConnected);
        self.quota.note = "即梦账号已连接，可在详情中修改名称和常驻设置。".into();
        Ok(())
    }
    pub(crate) fn jimeng_profile_form(&mut self, ui: &mut egui::Ui) -> bool {
        ui.label("每个账号独立授权。请在即梦网页确认当前账号，登录完成后同步积分。");
        if let Some(login) = self.quota.jimeng_login.as_mut() {
            let mut done = None;
            loop {
                match login.rx.try_recv() {
                    Ok(Progress::Authorize { url, user_code }) => {
                        login.link = Some((url.clone(), user_code));
                        login.notice = "请在网页中确认授权。".into();
                        self.pending.push(Cmd::OpenUrl(url));
                    }
                    Ok(Progress::Preparing(v)) => login.notice = v.to_string(),
                    Ok(Progress::Done(v)) => {
                        done = Some(v);
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        done = Some(Err("即梦工具已退出。".into()));
                        break;
                    }
                }
            }
            if let Some(result) = done {
                let id = login.id.clone();
                self.quota.jimeng_login.take();
                match result.and_then(|n| self.commit_profile(id, n)) {
                    Ok(()) => {
                        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                        return true;
                    }
                    Err(e) => self.quota.note = e,
                }
                return false;
            }
            ui.label(&login.notice);
            if let Some((url, code)) = &login.link {
                if let Some(code) = code {
                    ui.label(format!("网页验证码  {code}"));
                }
                if ui.button("重新打开授权页").clicked() {
                    self.pending.push(Cmd::OpenUrl(url.clone()));
                }
            }
            if ui.button("取消登录").clicked() {
                self.quota.jimeng_login.take();
            }
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        } else {
            ui.weak("首次使用时会按需下载并校验官方工具。清除账号只移除小岛里的记录。");
            let existing = self.quota.connect_target.as_deref();
            if ui
                .button(if existing.is_some() {
                    "重新连接即梦"
                } else {
                    "登录新账号"
                })
                .clicked()
            {
                let id = match existing {
                    None => new_id(),
                    Some(key) => self
                        .quota
                        .config
                        .accounts
                        .iter()
                        .find(|a| a.id == key)
                        .ok_or("原账号不存在".to_owned())
                        .and_then(|a| profile(a).map(str::to_owned)),
                };
                self.quota.note.clear();
                match id.and_then(|id| Login::start(ui.ctx(), id)) {
                    Ok(v) => self.quota.jimeng_login = Some(v),
                    Err(e) => self.quota.note = e,
                }
            }
            if existing.is_none()
                && self.settings.dabai.jimeng_hidden
                && ui.button("恢复默认即梦入口").clicked()
            {
                self.settings.dabai.jimeng_hidden = false;
                self.settings.save();
                self.quota.detail_account = Some("@jimeng".into());
                return true;
            }
        }
        false
    }
}
#[test]
fn jimeng_profiles_124() {
    let _g = crate::ui_tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let old = std::env::var_os("DAOZAI_DATA_DIR");
    let root = std::env::temp_dir().join(new_id().unwrap());
    std::env::set_var("DAOZAI_DATA_DIR", &root);
    let mut a = App::new(
        &egui::Context::default(),
        crate::app::Options {
            fetch_lyrics: false,
            pet_idle: 1e9,
        },
    );
    let first = new_id().unwrap();
    let second = new_id().unwrap();
    a.quota.alias = "设计".into();
    a.commit_profile(first.clone(), 749.).unwrap();
    a.quota.alias = "个人".into();
    a.commit_profile(second.clone(), 38.56).unwrap();
    let mut next = crate::quota::Config::load();
    assert_eq!(next.accounts.len(), 2);
    assert_eq!(profile(&next.accounts[0]).unwrap(), first);
    assert_eq!(profile(&next.accounts[1]).unwrap(), second);
    assert!(next.accounts.iter().all(|a| a.pinned));
    let val = |a: &App, id: &str| {
        a.quota.rows[id]
            .as_ref()
            .unwrap()
            .credits
            .as_ref()
            .unwrap()
            .remaining
    };
    assert_eq!(val(&a, &first), 749.);
    assert_eq!(val(&a, &second), 38.56);
    a.quota_event(Event {
        id: first.clone(),
        result: Ok(snapshot(49.)),
    });
    assert_eq!(val(&a, &first), 49.);
    assert_eq!(val(&a, &second), 38.56);
    a.quota_remove_account(&first);
    assert_eq!(crate::quota::Config::load().accounts.len(), 1);
    a.quota_event(Event {
        id: first.clone(),
        result: Ok(snapshot(88.)),
    });
    assert!(!a.quota.rows.contains_key(&first));
    assert_eq!(val(&a, &second), 38.56);
    next.accounts[1].slot = Some(first);
    assert!(profile(&next.accounts[1]).is_err());
    if let Some(old) = old {
        std::env::set_var("DAOZAI_DATA_DIR", old)
    } else {
        std::env::remove_var("DAOZAI_DATA_DIR")
    }
}
