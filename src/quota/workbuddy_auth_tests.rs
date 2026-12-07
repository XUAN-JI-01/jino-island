use super::*;
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
};

impl Connect {
    /// A manually completed grant for UI lifetime tests. No worker or browser is started.
    pub(crate) fn pending_for_ui_test() -> (Self, impl FnOnce(), mpsc::Receiver<()>) {
        let (send, events) = mpsc::channel();
        let (alive, stop) = mpsc::channel();
        let pending = Self {
            events,
            _alive: alive,
            done: false,
        };
        let finish = move || {
            let _ = send.send(Err(Problem::Authorization));
        };
        (pending, finish, stop)
    }
}

// All account IDs, grants and responses are inert fixture values. No transport,
// browser, desktop client, DPAPI store or user profile is touched in this suite.
struct Fake {
    origin: &'static str,
    steps: RefCell<VecDeque<(&'static str, Result<Value, Problem>)>>,
    operations: RefCell<Vec<&'static str>>,
}
impl Fake {
    fn new(steps: impl IntoIterator<Item = (&'static str, Result<Value, Problem>)>) -> Self {
        Self {
            origin: CODEBUDDY,
            steps: RefCell::new(steps.into_iter().collect()),
            operations: RefCell::default(),
        }
    }
    fn done(&self) {
        assert!(self.steps.borrow().is_empty());
    }
}
impl Endpoint for Fake {
    fn exchange(&self, origin: &str, op: Operation<'_>) -> Result<Value, Problem> {
        assert_eq!(origin, self.origin);
        let action = match op {
            Operation::Begin => "begin",
            Operation::Poll(state) => {
                assert_eq!(state, "fixture-state");
                "poll"
            }
            Operation::Accounts(_) => "accounts",
            Operation::Credits(_) => "credits",
            Operation::Renew(_) => "renew",
        };
        self.operations.borrow_mut().push(action);
        let (expected, result) = self
            .steps
            .borrow_mut()
            .pop_front()
            .expect("unexpected endpoint");
        assert_eq!(action, expected);
        result
    }
}
fn sample(uid: &str) -> Session {
    Session {
        origin: CODEBUDDY.into(),
        auth: Grant {
            access_token: "sample-access".into(),
            refresh_token: "sample-refresh".into(),
            uid: uid.into(),
            domain: "fixture".into(),
        },
    }
}
fn points() -> Value {
    json!({"code":0,"data":{"Packages":[{"CycleRemainCapacity":37.5}],"CreditGroups":[]}})
}
fn ticket(url: &str) -> Value {
    json!({"code":0,"data":{"state":"fixture-state","authUrl":url}})
}
fn start_ticket() -> Value {
    ticket("https://www.codebuddy.cn/login?state=fixture-state&platform=daozai")
}
fn accepted() -> Value {
    json!({"code":0,"data":{"accessToken":"fixture-only","refreshToken":"fixture-only-new"}})
}
fn accounts() -> Value {
    json!({"code":0,"data":{"accounts":[{"uid":"corp","enterpriseId":"corp-id"},{"uid":"alice"}]}})
}

#[test]
fn accepts_only_own_state_client_and_portal_and_never_an_external_destination() {
    let good = invitation(&start_ticket()).unwrap();
    assert_eq!(good.state, "fixture-state");
    assert_eq!(good.login.host_str(), Some("www.codebuddy.cn"));
    let short = invitation(&ticket(
        "https://www.codebuddy.cn/login?state=fixture-state",
    ))
    .unwrap();
    assert!(short
        .login
        .query_pairs()
        .any(|(k, v)| k == "platform" && v == "daozai"));
    for url in [
        "https://www.codebuddy.cn.evil.invalid/login?state=fixture-state",
        "http://www.codebuddy.cn/login?state=fixture-state",
        "https://www.codebuddy.cn:4431/login?state=fixture-state",
        "https://somebody@www.codebuddy.cn/login?state=fixture-state",
        "https://www.codebuddy.cn/other?state=fixture-state",
        "https://www.codebuddy.cn/login?state=wrong",
        "https://www.codebuddy.cn/login?state=fixture-state&state=another",
        "https://www.codebuddy.cn/login?state=fixture-state&platform=another",
        "https://www.codebuddy.cn/login?state=fixture-state&redirect_uri=https://bad.invalid",
        "https://www.codebuddy.cn/login?state=fixture-state#another",
    ] {
        assert!(invitation(&ticket(url)).is_err(), "{url}");
    }
}

#[test]
fn prior_island_grants_restore_without_login_cookie_sessions_and_mismatched_users_do_not() {
    let id = account_slot("alice");
    let record = json!({"origin":CODEBUDDY,"ua":"","cookie":"","auth":{
        "uid":"alice","accessToken":"sample-access","refreshToken":"sample-refresh","domain":""}});
    let bytes = serde_json::to_vec(&record).unwrap();
    let session = Session::decode(&bytes, &id).unwrap();
    let old_shape: Value = serde_json::from_slice(&session.encode().unwrap()).unwrap();
    assert_eq!(
        (old_shape["ua"].as_str(), old_shape["cookie"].as_str()),
        (Some(""), Some(""))
    );
    assert_eq!(old_shape["auth"]["uid"], "alice");
    let service = Fake::new([("credits", Ok(points()))]);
    let result = latest_balance(
        &service,
        &id,
        session,
        |_| panic!("valid grant should not be changed"),
        || panic!(),
    )
    .unwrap();
    assert_eq!(result.credits.unwrap().remaining, 37.5);
    service.done();
    assert!(Session::decode(&bytes, &account_slot("bob")).is_err());
    for wrong in [
        json!({"origin":CODEBUDDY,"cookie":"unused-placeholder","auth":null}),
        json!({"origin":"https://elsewhere.invalid","auth":record["auth"]}),
        json!({"origin":CODEBUDDY,"auth":{"uid":"alice","accessToken":"test\r\nX-Test:bad"}}),
    ] {
        assert!(Session::decode(&serde_json::to_vec(&wrong).unwrap(), &id).is_err());
    }
    assert!(!valid_slot("../profile") && !valid_slot("not-a-slot"));
}

#[test]
fn renewal_saves_the_rotated_grant_before_retry_and_preserves_unreturned_fields() {
    let id = account_slot("alice");
    let fresh = json!({"code":0,"data":{"accessToken":"new-sample"}});
    let service = Fake::new([
        ("credits", Err(Problem::Denied(401))),
        ("renew", Ok(fresh)),
        ("credits", Err(Problem::Network)),
    ]);
    let committed = Cell::new(false);
    let result = latest_balance(
        &service,
        &id,
        sample("alice"),
        |s| {
            assert_eq!(
                (
                    s.auth.uid.as_str(),
                    s.auth.access_token.as_str(),
                    s.auth.refresh_token.as_str(),
                    s.auth.domain.as_str()
                ),
                ("alice", "new-sample", "sample-refresh", "fixture")
            );
            assert_eq!(
                &*service.operations.borrow(),
                &["credits", "renew"]
            );
            committed.set(true);
            Ok(true)
        },
        || panic!(),
    );
    assert!(committed.get() && matches!(result, Err(Problem::Network)));
    service.done();
}

#[test]
fn renewal_never_switches_accounts_or_recreates_a_removed_connection() {
    let id = account_slot("alice");
    let switched = json!({"code":0,"data":{"uid":"bob","accessToken":"new-sample"}});
    let service = Fake::new([
        ("credits", Err(Problem::Denied(401))),
        ("renew", Ok(switched)),
    ]);
    assert!(matches!(
        latest_balance(&service, &id, sample("alice"), |_| panic!(), || panic!()),
        Err(Problem::Authorization)
    ));
    service.done();
    let service = Fake::new([
        ("credits", Err(Problem::Denied(401))),
        ("renew", Ok(accepted())),
    ]);
    assert!(matches!(
        latest_balance(
            &service,
            &id,
            sample("alice"),
            |_| Ok(false),
            || Err(Problem::Authorization)
        ),
        Err(Problem::Authorization)
    ));
    service.done();
    let service = Fake::new([("credits", Err(Problem::Rate(95)))]);
    assert_eq!(
        latest_balance(&service, &id, sample("alice"), |_| panic!(), || panic!())
            .err()
            .unwrap()
            .report()
            .1,
        95
    );
    service.done();
}

#[test]
fn pending_browser_authorization_binds_a_personal_account_after_the_user_accepts() {
    let service = Fake::new([
        ("begin", Ok(start_ticket())),
        ("poll", Ok(json!({"code":11217}))),
        ("poll", Ok(accepted())),
        ("accounts", Ok(accounts())),
        ("credits", Ok(points())),
    ]);
    let visits = Cell::new(0);
    let id = account_slot("alice");
    let approved = authorize(
        &service,
        "  历史账号  ".into(),
        Some(&id),
        |_| Ok(()),
        |url| {
            assert_eq!(url.host_str(), Some("www.codebuddy.cn"));
            visits.set(visits.get() + 1);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(visits.get(), 1);
    assert_eq!(approved.result.slot, id);
    assert_eq!(approved.result.label, "历史账号");
    assert_eq!(
        approved
            .result
            .snapshot
            .as_ref()
            .unwrap()
            .credits
            .as_ref()
            .unwrap()
            .remaining,
        37.5
    );
    service.done();
    let (tx, events) = mpsc::sync_channel(1);
    let (alive, _stop) = mpsc::channel();
    let mut ui = Connect {
        events,
        _alive: alive,
        done: false,
    };
    assert!(ui.poll_with(|_, _| panic!()).is_none());
    tx.send(Ok(approved)).unwrap();
    let accepted = ui
        .poll_with(|slot, s| {
            assert!(s.matches(slot));
            Ok(())
        })
        .unwrap()
        .unwrap();
    assert_eq!(accepted.slot, id);
    assert!(ui.poll_with(|_, _| panic!()).is_none());
}

#[test]
fn cancel_while_waiting_or_choose_another_personal_account_never_reaches_the_balance() {
    let service = Fake::new([("begin", Ok(start_ticket()))]);
    let cancelled = authorize(
        &service,
        String::new(),
        None,
        |d| {
            if d.is_zero() {
                Ok(())
            } else {
                Err(Problem::Other(CANCELLED))
            }
        },
        |_| Ok(()),
    );
    assert!(matches!(cancelled, Err(Problem::Other(CANCELLED))));
    service.done();
    let service = Fake::new([
        ("begin", Ok(start_ticket())),
        ("poll", Ok(accepted())),
        ("accounts", Ok(accounts())),
    ]);
    assert!(authorize(
        &service,
        String::new(),
        Some(&account_slot("bob")),
        |_| Ok(()),
        |_| Ok(())
    )
    .is_err());
    service.done();
    let ambiguous = json!({"data":{"accounts":[{"uid":"alice"},{"uid":"bob"}]}});
    assert!(personal_account(&ambiguous, None, "").is_err());
    assert!(personal_account(&ambiguous, Some(&account_slot("bob")), "alice").is_err());
    assert_eq!(
        personal_account(&ambiguous, None, "alice").unwrap(),
        "alice"
    );
    assert_eq!(
        personal_account(&ambiguous, Some(&account_slot("bob")), "").unwrap(),
        "bob"
    );
    assert!(personal_account(&accounts(), Some(&account_slot("corp")), "").is_err());
}

#[test]
fn real_pending_envelope_allows_confirmation_with_nullable_optional_fields_and_bearer_scheme() {
    let pending = ureq::Response::new(200, "OK", r#"{"code":11217,"data":null}"#).unwrap();
    let parsed = decode_response(pending, true).unwrap();
    assert_eq!(service_code(&parsed), Some(WAITING));
    let response = json!({"code":0,"data":{"accessToken":"Bearer sample-placeholder","uid":null,"domain":null,"refreshToken":null}});
    let token = grant(&response).unwrap();
    assert_eq!(token.access_token, "sample-placeholder");
    assert!(token.refresh_token.is_empty() && token.uid.is_empty() && token.domain.is_empty());
    let service = Fake::new([
        ("begin", Ok(start_ticket())),
        ("poll", Ok(parsed)),
        ("poll", Ok(response)),
        ("accounts", Ok(accounts())),
        ("credits", Ok(points())),
    ]);
    let approved = authorize(&service, String::new(), None, |_| Ok(()), |_| Ok(())).unwrap();
    assert_eq!(approved.result.slot, account_slot("alice"));
    assert_eq!(
        approved
            .result
            .snapshot
            .as_ref()
            .unwrap()
            .credits
            .as_ref()
            .unwrap()
            .remaining,
        37.5
    );
    assert_eq!(approved.session.auth.access_token, "sample-placeholder");
    service.done();
    let old = json!({"origin":CODEBUDDY,"auth":{"uid":"alice","domain":null,"refreshToken":null,"accessToken":"bEaReR  sample-placeholder"}});
    let loaded =
        Session::decode(&serde_json::to_vec(&old).unwrap(), &account_slot("alice")).unwrap();
    assert_eq!(loaded.auth.access_token, "sample-placeholder");
    for token in [
        "Bearer ",
        "Bearer test\r\nAnother-Header: x",
        "Bearer Bearer duplicated",
    ] {
        assert!(grant(&json!({"data":{"accessToken":token}})).is_err());
    }
}

#[test]
fn login_failure_explains_its_actual_step_and_never_echoes_the_response() {
    let failure = |service: &Fake| {
        let message = authorize(service, String::new(), None, |_| Ok(()), |_| Ok(()))
            .err()
            .unwrap()
            .text();
        assert_ne!(message, LOGIN_REQUIRED);
        assert!(!message.contains("never-show"));
        service.done();
        message
    };
    for missing in [
        json!({"code":0,"data":{"serverNote":"never-show"}}),
        json!({"code":0,"data":{"accessToken":null,"serverNote":"never-show"}}),
    ] {
        let service = Fake::new([("begin", Ok(start_ticket())), ("poll", Ok(missing))]);
        let why = failure(&service);
        assert!(why.contains(TOKEN_STEP) && why.contains("accessToken"));
    }
    let service = Fake::new([
        ("begin", Ok(start_ticket())),
        ("poll", Ok(accepted())),
        ("accounts", Err(Problem::Denied(403))),
    ]);
    let why = failure(&service);
    assert!(why.contains(ACCOUNT_STEP) && why.contains("403"));
    let service = Fake::new([
        ("begin", Ok(start_ticket())),
        ("poll", Ok(accepted())),
        ("accounts", Ok(accounts())),
        ("credits", Err(Problem::Denied(401))),
    ]);
    let approved = authorize(&service, String::new(), None, |_| Ok(()), |_| Ok(())).unwrap();
    assert!(approved.session.matches(&account_slot("alice")));
    let why = approved.result.snapshot.err().unwrap();
    assert!(why.contains(CREDIT_STEP) && why.contains("401"));
    assert_ne!(why, LOGIN_REQUIRED);
    service.done();
    let fail = decode_response(
        ureq::Response::new(200, "OK", r#"{"code":14042,"message":"never-show"}"#).unwrap(),
        false,
    )
    .err()
    .unwrap()
    .text();
    assert!(fail.contains("14042") && !fail.contains("never-show"));
}

#[test]
fn old_stored_grants_still_prompt_reauthorization_after_an_unsuccessful_renewal() {
    let id = account_slot("alice");
    let service = Fake::new([
        ("credits", Err(Problem::Denied(401))),
        ("renew", Ok(json!({"code":0,"data":{"refreshToken":null}}))),
    ]);
    let failure = latest_balance(&service, &id, sample("alice"), |_| panic!(), || panic!())
        .err()
        .unwrap();
    assert_eq!(failure.text(), LOGIN_REQUIRED);
    service.done();
    let signal = decode_response(ureq::Response::new(403, "Forbidden", "").unwrap(), false)
        .err()
        .unwrap();
    assert_eq!(signal, Problem::Denied(403));
    assert_eq!(signal.text(), LOGIN_REQUIRED);
}

#[test]
fn retained_authorization_can_fetch_later_if_billing_is_unavailable_after_account_confirmation() {
    let service = Fake::new([
        ("begin", Ok(start_ticket())),
        ("poll", Ok(accepted())),
        ("accounts", Ok(accounts())),
        ("credits", Err(Problem::Network)),
        ("credits", Ok(points())),
    ]);
    let approved = authorize(&service, "个人".into(), None, |_| Ok(()), |_| Ok(())).unwrap();
    let (send, events) = mpsc::channel();
    let (alive, _stop) = mpsc::channel();
    let mut ui = Connect {
        events,
        _alive: alive,
        done: false,
    };
    send.send(Ok(approved)).unwrap();
    let mut stored = None;
    let ready = ui
        .poll_with(|id, s| {
            stored = Some(Session::decode(&s.encode()?, id)?);
            Ok(())
        })
        .unwrap()
        .unwrap();
    assert!(ready.snapshot.err().unwrap().contains(CREDIT_STEP));
    let balance = latest_balance(
        &service,
        &ready.slot,
        stored.unwrap(),
        |_| panic!(),
        || panic!(),
    )
    .unwrap();
    assert_eq!(balance.credits.unwrap().remaining, 37.5);
    service.done();
}

#[test]
fn billing_403_keeps_the_bound_account_and_returns_the_status_without_retry() {
    let service = Fake::new([("credits", Err(Problem::Denied(403)))]);
    let why = latest_balance(
        &service,
        &account_slot("alice"),
        sample("alice"),
        |_| panic!("a refused balance must not replace the grant"),
        || panic!(),
    )
    .unwrap_err()
    .text();
    assert!(why.contains("403") && why != LOGIN_REQUIRED);
    service.done();
}

#[test]
fn credits_and_rotation_only_use_the_grants_saved_origin() {
    for (issuer, other) in [(WORKBUDDY, CODEBUDDY), (CODEBUDDY, WORKBUDDY)] {
        let mut service = Fake::new([
            ("credits", Err(Problem::Denied(401))),
            ("renew", Ok(accepted())),
            ("credits", Ok(points())),
        ]);
        service.origin = issuer;
        let mut session = sample("alice");
        session.origin = issuer.into();
        session.auth.domain = other.into();
        let snapshot = latest_balance(
            &service,
            &account_slot("alice"),
            session,
            |next| {
                assert_eq!(next.origin, issuer);
                Ok(true)
            },
            || panic!(),
        )
        .unwrap();
        assert_eq!(snapshot.credits.unwrap().remaining, 37.5);
        service.done();
    }
}
