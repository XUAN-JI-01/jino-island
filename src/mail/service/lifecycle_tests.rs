use super::*;

fn fake_login() -> Account {
    Account {
        email: "fixture@example.test".into(),
        provider: Provider::Custom,
        custom: None,
        enabled: true,
        use_windows_proxy: false,
    }
}

#[test]
fn removing_an_account_releases_pending_messages_and_wakes_its_worker() {
    let service = Service::start();
    let stop = Arc::new(AtomicBool::new(false));
    let (sender, receiver) = mpsc::sync_channel(1);
    sender
        .send(Event::Status {
            account: "fixture".into(),
            status: Status::Ready,
        })
        .unwrap();
    let (done, finished) = channel();
    let events = AccountEvents(sender);
    let thread = thread::spawn(move || {
        let accepted = events.emit(Event::Status {
            account: "fixture".into(),
            status: Status::Idle,
        });
        done.send(accepted).unwrap();
    });
    service.watches.lock().unwrap().accounts.push(Watch {
        config: fake_login(),
        stop: stop.clone(),
        thread,
        events: receiver,
    });
    service.sync(&[], 120);
    assert!(stop.load(Ordering::Acquire));
    assert!(!finished
        .recv_timeout(Duration::from_secs(2))
        .expect("released the pending sender"));
    assert!(
        service.try_recv().is_none(),
        "stale account updates must not reach a new roster"
    );
    assert!(service.watches.lock().unwrap().accounts.is_empty());
}
#[test]
fn starting_without_enabled_accounts_has_no_mailbox_thread() {
    let service = Service::start();
    let mut config = fake_login();
    config.enabled = false;
    service.sync(&[config], 1);
    assert!(service.watches.lock().unwrap().accounts.is_empty());
    assert_eq!(service.interval.load(Ordering::Relaxed), 30);
}
