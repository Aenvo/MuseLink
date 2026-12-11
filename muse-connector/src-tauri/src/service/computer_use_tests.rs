use super::*;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use tower::ServiceExt;

use crate::core::agent_tokens::AgentTokenScopes;
use crate::core::desktop_runtime::{DesktopFixture, DesktopRuntime};
use crate::core::remote_approval::RemoteApprovalMode;

#[path = "computer_use_tests/performance.rs"]
mod performance;

const GET: reqwest::Method = reqwest::Method::GET;
const POST: reqwest::Method = reqwest::Method::POST;
const SESSIONS: &str = "/agent/v1/computer-use/sessions";

struct RemoteBrowser {
    cookie: String,
    csrf: String,
    actor: String,
}

impl RemoteBrowser {
    async fn pair(state: &ApiState) -> Self {
        let remote = state.remote_approval().unwrap();
        remote.set_config(true, RemoteApprovalMode::RemotePreferred);
        let code = remote.create_pairing_code("Regression browser").unwrap();
        let response = api::router(state.clone())
            .oneshot(
                Request::post("/approval/api/pair")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({"code": code.code}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let cookie = response.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();
        let result = body(response, StatusCode::OK).await;
        let device = &result["device"];
        Self {
            cookie,
            csrf: result["csrf_token"].as_str().unwrap().to_owned(),
            actor: format!(
                "remote_web:{}:{}",
                device["id"].as_str().unwrap(),
                device["label"].as_str().unwrap()
            ),
        }
    }

    async fn decide(&self, state: &ApiState, approval: &str, decision: &str) -> Value {
        let response = api::router(state.clone())
            .oneshot(
                Request::post(format!("/approval/api/desktop-actions/{approval}/decide"))
                    .header(header::COOKIE, &self.cookie)
                    .header("x-muselink-csrf", &self.csrf)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({"decision": decision}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        body(response, StatusCode::OK).await
    }

    async fn disable(&self, state: &ApiState, token: &IssuedAgentToken) -> Value {
        let response = api::router(state.clone())
            .oneshot(
                Request::post(format!("/approval/api/tokens/{}/disable", token.token.id))
                    .header(header::COOKIE, &self.cookie)
                    .header("x-muselink-csrf", &self.csrf)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        body(response, StatusCode::OK).await
    }
}

fn temporary_controller() -> (tempfile::TempDir, Arc<ServiceController>) {
    let home = tempfile::tempdir().unwrap();
    let profile = RuntimeProfile {
        kind: crate::profile::ProfileKind::Development,
        home: home.path().into(),
        onboarding_qa: false,
    };
    (home, ServiceController::open_inner(profile, Some(0)))
}

fn issue(state: &ApiState, note: &str) -> IssuedAgentToken {
    state
        .access()
        .unwrap()
        .create_agent_token(
            AgentTokenDraft {
                note: note.into(),
                scopes: AgentTokenScopes {
                    search: false,
                    read: false,
                    write: false,
                    exec: false,
                    computer_use: true,
                },
                roots: None,
            },
            false,
            |secret| state.audit().protect_secret(secret),
        )
        .unwrap()
}

fn seed(
    state: &ApiState,
    token: &IssuedAgentToken,
    runtime: &DesktopRuntime,
    fixture: &DesktopFixture,
    approved: bool,
) -> (String, watch::Receiver<bool>) {
    let principal = state
        .access()
        .unwrap()
        .authenticate_agent_readonly(Some(&format!("Bearer {}", token.secret)))
        .unwrap();
    fixture.seed_session(runtime, principal, approved)
}

async fn muse(
    state: &ApiState,
    token: &IssuedAgentToken,
    path: &str,
    payload: Option<Value>,
) -> Response {
    let request = Request::builder()
        .method(if payload.is_some() { "POST" } else { "GET" })
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {}", token.secret))
        .header(header::CONTENT_TYPE, "application/json")
        .body(payload.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .unwrap();
    api::router(state.clone()).oneshot(request).await.unwrap()
}

async fn body(response: Response, status: StatusCode) -> Value {
    let actual = response.status();
    let bytes = to_bytes(response.into_body(), 32 * 1024).await.unwrap();
    assert_eq!(actual, status, "{}", String::from_utf8_lossy(&bytes));
    serde_json::from_slice(&bytes).unwrap()
}

fn click(request_id: &str, reference: &str) -> Value {
    json!({"request_id":request_id, "reference":reference, "operation":"click"})
}

async fn request_click(
    state: &ApiState,
    token: &IssuedAgentToken,
    base: &str,
    request_id: &str,
    reference: &str,
) -> Value {
    body(
        muse(
            state,
            token,
            &format!("{base}/actions"),
            Some(click(request_id, reference)),
        )
        .await,
        StatusCode::ACCEPTED,
    )
    .await
}

fn audit_entries(state: &ApiState) -> Vec<Value> {
    state
        .audit()
        .recent(None, 1000)
        .entries
        .into_iter()
        .map(|record| serde_json::from_str(&record.text).unwrap())
        .collect()
}

async fn assert_active_revocation(
    state: &ApiState,
    runtime: &Arc<DesktopRuntime>,
    revoke_before_dispatch: bool,
) {
    let browser = RemoteBrowser::pair(state).await;
    let fixture = DesktopFixture::install(runtime);
    runtime.set_online(true);
    let a = issue(state, "Muse A");
    let b = issue(state, "Muse B");
    let (a_session, cancelled) = seed(state, &a, runtime, &fixture, true);
    let base = format!("{SESSIONS}/{a_session}");

    let observed = body(
        muse(state, &a, &format!("{base}/observe"), None).await,
        StatusCode::OK,
    )
    .await;
    let reference = observed["tree"]["reference"].as_str().unwrap();
    let screenshot = muse(state, &a, &format!("{base}/screenshot"), None).await;
    assert_eq!(screenshot.status(), StatusCode::OK);
    assert_eq!(screenshot.headers()[header::CONTENT_TYPE], "image/png");
    let frame = screenshot.headers()["x-muselink-frame-id"]
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        &to_bytes(screenshot.into_body(), 1024).await.unwrap()[..8],
        b"\x89PNG\r\n\x1a\n"
    );
    assert_eq!(fixture.clicks(), 0);

    let approval = request_click(state, &a, &base, "racing-action", reference).await;
    let approval_id = approval["approval_id"].as_str().unwrap();
    browser.decide(state, approval_id, "allow_once").await;
    assert_eq!(fixture.clicks(), 0);
    let gate = if revoke_before_dispatch {
        Some(fixture.gate_next_dispatch())
    } else {
        fixture.hold_receipt();
        None
    };
    let action = tokio::spawn({
        let state = state.clone();
        let a = a.clone();
        let path = format!("{base}/actions/{approval_id}/execute");
        async move { muse(&state, &a, &path, Some(json!({}))).await }
    });
    let (release, previous_clicks, delivery, retry) = if let Some((reached, release)) = gate {
        tokio::time::timeout(Duration::from_secs(10), reached)
            .await
            .unwrap()
            .unwrap();
        (Some(release), 0, "not_delivered", "safe")
    } else {
        tokio::time::timeout(Duration::from_secs(10), async {
            while fixture.clicks() == 0 {
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
        })
        .await
        .unwrap();
        (None, 1, "delivery_uncertain", "unsafe")
    };
    assert_eq!(fixture.clicks(), previous_clicks);

    assert_eq!(browser.disable(state, &a).await["changed"], true);
    assert!(*cancelled.borrow(), "the route must cancel before replying");
    if let Some(release) = release {
        release.send(()).unwrap();
    }
    let receipt = body(action.await.unwrap(), StatusCode::OK).await;
    assert_eq!(receipt["disposition"]["delivery"], delivery);
    assert_eq!(receipt["disposition"]["retry"], retry);
    assert!(receipt["verification"].is_null());

    for suffix in ["", "/observe", "/screenshot"] {
        assert_eq!(
            muse(state, &a, &format!("{base}{suffix}"), None)
                .await
                .status(),
            401
        );
    }
    for (path, request) in [
        (format!("{base}/actions"), click("racing-action", reference)),
        (format!("{base}/actions"), click("new-action", reference)),
        (
            format!("{base}/input"),
            json!({"request_id":"old-frame","frame_id":frame,"input":{"kind":"click","x":0,"y":0}}),
        ),
        (
            SESSIONS.into(),
            json!({"request_id":"new-session","purpose":"Try again"}),
        ),
    ] {
        assert_eq!(muse(state, &a, &path, Some(request)).await.status(), 401);
    }
    assert_eq!(fixture.clicks(), previous_clicks);
    assert!(runtime.local_state().is_none());

    let (b_session, b_cancelled) = seed(state, &b, runtime, &fixture, true);
    assert_eq!(browser.disable(state, &a).await["changed"], false);
    assert!(!*b_cancelled.borrow());
    assert_eq!(muse(state, &b, &base, None).await.status(), 404);
    let b_observed = body(
        muse(state, &b, &format!("{SESSIONS}/{b_session}/observe"), None).await,
        StatusCode::OK,
    )
    .await;
    let b_reference = b_observed["tree"]["reference"].as_str().unwrap();
    assert_ne!(b_reference, reference);
    assert_eq!(fixture.clicks(), previous_clicks);
    if !revoke_before_dispatch {
        fixture.release_receipt();
    }
    let b_actions = format!("{SESSIONS}/{b_session}/actions");
    let b_click = click("own-action", b_reference);
    let b_approval = request_click(
        state,
        &b,
        &format!("{SESSIONS}/{b_session}"),
        "own-action",
        b_reference,
    )
    .await;
    let b_approval_id = b_approval["approval_id"].as_str().unwrap();
    browser.decide(state, b_approval_id, "allow_once").await;
    let b_receipt = body(
        muse(
            state,
            &b,
            &format!("{b_actions}/{b_approval_id}/execute"),
            Some(json!({})),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(b_receipt["disposition"]["delivery"], "delivered_unverified");
    assert!(b_receipt["verification"].is_null());
    let b_replay = body(
        muse(state, &b, &b_actions, Some(b_click)).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(b_replay["replayed"], true);
    assert_eq!(fixture.clicks(), previous_clicks + 1);

    let entries = audit_entries(state);
    assert_eq!(
        entries
            .iter()
            .filter(|entry| entry["method"] == "end"
                && entry["path"] == "permission_revoked"
                && entry["token_id"] == a.token.id
                && entry["actor"] == browser.actor)
            .count(),
        1
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry["endpoint"] == "/approval/api/tokens/disable"
                && entry["path"] == format!("disable_token:{}:changed=true", a.token.id)
                && entry["actor"] == browser.actor)
    );
    assert!(entries.iter().any(|entry| entry["method"] == "disposition"
        && entry["path"] == format!("{a_session}/{approval_id}/{delivery}")
        && entry["token_id"] == a.token.id
        && entry["actor"] == browser.actor));
    assert!(entries.iter().any(|entry| entry["method"] == "observe"
        && entry["path"] == "observed"
        && entry["token_id"] == b.token.id));
}

#[tokio::test]
async fn remote_disable_on_controller_cancels_before_dispatch() {
    let (_home, controller) = temporary_controller();
    assert!(controller.api.controller().is_some());
    assert_active_revocation(&controller.api, &controller.computer_use, true).await;
    controller.shutdown().await;
}

#[tokio::test]
async fn remote_disable_without_controller_preserves_uncertain_delivery() {
    let (_home, controller) = temporary_controller();
    let home = controller.profile.home.clone();
    let state = ApiState::new(
        BridgeConfig::default(),
        token::generate(),
        controller.api.paths().clone(),
        ApiOptions::default(),
    )
    .0;
    state.attach_access(controller.access.clone());
    state.attach_exec(controller.exec.clone());
    state.attach_remote_approval(controller.remote_approval.clone());
    let runtime = state.attach_computer_use(controller.access.clone(), home);
    assert!(state.controller().is_none());
    assert_active_revocation(&state, &runtime, false).await;
    runtime.set_online(false);
    controller.shutdown().await;
}

#[tokio::test]
async fn remote_disable_removes_pending_session_and_leaves_other_token_enabled() {
    let (_home, controller) = temporary_controller();
    let state = &controller.api;
    let runtime = &controller.computer_use;
    let browser = RemoteBrowser::pair(state).await;
    let fixture = DesktopFixture::install(runtime);
    runtime.set_online(true);
    let a = issue(state, "Muse A");
    let b = issue(state, "Muse B");
    let (id, cancelled) = seed(state, &a, runtime, &fixture, false);
    let path = format!("{SESSIONS}/{id}");
    assert_eq!(
        body(muse(state, &a, &path, None).await, StatusCode::OK).await["status"],
        "awaiting_approval"
    );
    assert_eq!(browser.disable(state, &a).await["changed"], true);
    assert!(*cancelled.borrow());
    assert_eq!(muse(state, &a, &path, None).await.status(), 401);
    assert!(runtime.local_state().is_none());
    assert_eq!(fixture.clicks(), 0);

    let (id, _) = seed(state, &b, runtime, &fixture, true);
    assert_eq!(
        muse(state, &b, &format!("{SESSIONS}/{id}/observe"), None)
            .await
            .status(),
        200
    );
    controller.shutdown().await;
}

#[tokio::test]
async fn desktop_sessions_end_on_tray_pause_shutdown_restart_and_update() {
    let (_home, controller) = temporary_controller();
    let b = issue(&controller.api, "Lifecycle Muse");
    controller.toggle(true).await.unwrap();
    let fixture = DesktopFixture::install(&controller.computer_use);

    for (entry, status) in [
        ("tray", "ended"),
        ("pause", "connection_paused"),
        ("update", "connection_paused"),
        ("shutdown", "connection_paused"),
    ] {
        let (id, cancelled) = seed(
            &controller.api,
            &b,
            &controller.computer_use,
            &fixture,
            true,
        );
        match entry {
            "tray" => crate::tray::end_desktop_session(&controller),
            "pause" => {
                controller.toggle(false).await.unwrap();
                controller.toggle(true).await.unwrap();
            }
            "update" => {
                controller.suspend_for_update().await.unwrap();
                assert!(!controller.status().api_up);
                controller.resume_after_update_failure().await;
            }
            "shutdown" => controller.shutdown().await,
            _ => unreachable!(),
        }
        assert!(*cancelled.borrow(), "{entry}");
        assert!(controller.computer_use.local_state().is_none(), "{entry}");
        let path = format!("{SESSIONS}/{id}");
        assert_eq!(
            body(muse(&controller.api, &b, &path, None).await, StatusCode::OK).await["status"],
            status,
            "{entry}"
        );
        assert_eq!(
            muse(&controller.api, &b, &format!("{path}/screenshot"), None)
                .await
                .status(),
            409,
            "{entry}"
        );

        if entry == "shutdown" {
            let profile = controller.profile.clone();
            drop(controller);
            let reopened = ServiceController::open_inner(profile, Some(0));
            reopened.toggle(true).await.unwrap();
            assert!(reopened.computer_use.local_state().is_none());
            assert_eq!(muse(&reopened.api, &b, &path, None).await.status(), 404);
            reopened.shutdown().await;
            break;
        }
    }
    assert_eq!(fixture.clicks(), 0);
}

#[tokio::test]
async fn remote_desktop_action_approval_enforces_configured_pin() {
    let (_home, controller) = temporary_controller();
    let state = &controller.api;
    let runtime = &controller.computer_use;
    let fixture = DesktopFixture::install(runtime);
    let token = issue(state, "Pinned Desktop Muse");
    runtime.set_online(true);
    let (session_id, _) = seed(state, &token, runtime, &fixture, true);
    let base = format!("{SESSIONS}/{session_id}");
    let observed = body(
        muse(state, &token, &format!("{base}/observe"), None).await,
        StatusCode::OK,
    )
    .await;
    let reference = observed["tree"]["reference"].as_str().unwrap().to_owned();
    let browser = RemoteBrowser::pair(state).await;
    state.remote_approval().unwrap().set_pin("246810").unwrap();

    let proposed = request_click(state, &token, &base, "pin-1", &reference).await;
    let approval = proposed["approval_id"].as_str().unwrap().to_owned();
    let decide = |payload: Value| {
        let state = state.clone();
        let url = format!("/approval/api/desktop-actions/{approval}/decide");
        let cookie = browser.cookie.clone();
        let csrf = browser.csrf.clone();
        async move {
            api::router(state)
                .oneshot(
                    Request::post(url)
                        .header(header::COOKIE, cookie)
                        .header("x-muselink-csrf", csrf)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(payload.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap()
        }
    };

    let missing = body(
        decide(json!({"decision": "allow_once"})).await,
        StatusCode::FORBIDDEN,
    )
    .await;
    assert_eq!(missing["error"], "pin_required");
    assert!(runtime.pending_action().is_some());

    let wrong = body(
        decide(json!({"decision": "allow_once", "pin": "000000"})).await,
        StatusCode::FORBIDDEN,
    )
    .await;
    assert_eq!(wrong["error"], "pin_invalid");
    assert!(runtime.pending_action().is_some());

    // Deny remains PIN-free.
    body(decide(json!({"decision": "deny"})).await, StatusCode::OK).await;
    assert!(runtime.pending_action().is_none());

    // A fresh action succeeds with the correct PIN.
    let proposed_ok = request_click(state, &token, &base, "pin-2", &reference).await;
    let approval_ok = proposed_ok["approval_id"].as_str().unwrap().to_owned();
    let ok_response = api::router(state.clone())
        .oneshot(
            Request::post(format!(
                "/approval/api/desktop-actions/{approval_ok}/decide"
            ))
            .header(header::COOKIE, &browser.cookie)
            .header("x-muselink-csrf", &browser.csrf)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({"decision": "allow_once", "pin": "246810"}).to_string(),
            ))
            .unwrap(),
        )
        .await
        .unwrap();
    body(ok_response, StatusCode::OK).await;
    assert!(runtime.pending_action().is_none());
    assert_eq!(
        body(
            muse(
                state,
                &token,
                &format!("{SESSIONS}/{session_id}/actions/{approval_ok}"),
                None
            )
            .await,
            StatusCode::OK,
        )
        .await["status"],
        "approved"
    );
    controller.shutdown().await;
}

#[tokio::test]
async fn action_wait_status_completes_after_readback_and_releases_engine_slot() {
    let (_home, controller) = temporary_controller();
    let state = &controller.api;
    let runtime = &controller.computer_use;
    let fixture = DesktopFixture::install(runtime);
    let token = issue(state, "Wait status Muse");
    runtime.set_online(true);
    let (session_id, _) = seed(state, &token, runtime, &fixture, true);
    let base = format!("{SESSIONS}/{session_id}");
    let observed = body(
        muse(state, &token, &format!("{base}/observe"), None).await,
        StatusCode::OK,
    )
    .await;
    let reference = observed["tree"]["reference"].as_str().unwrap().to_owned();
    let browser = RemoteBrowser::pair(state).await;

    let mut request = click("wait-after-readback", &reference);
    request["expected_text"] = json!("Exported: 1");
    let proposed = body(
        muse(state, &token, &format!("{base}/actions"), Some(request)).await,
        StatusCode::ACCEPTED,
    )
    .await;
    let approval_id = proposed["approval_id"].as_str().unwrap().to_owned();
    browser.decide(state, &approval_id, "allow_once").await;

    let (reached, release) = fixture.gate_next_dispatch();
    let execute = tokio::spawn({
        let state = state.clone();
        let token = token.clone();
        let path = format!("{base}/actions/{approval_id}/execute");
        async move { muse(&state, &token, &path, Some(json!({}))).await }
    });
    tokio::time::timeout(Duration::from_secs(5), reached)
        .await
        .unwrap()
        .unwrap();
    // Simulate caller disconnect while the server finishes dispatch + readback.
    execute.abort();
    let _ = execute.await;

    let wait_poll = tokio::spawn({
        let state = state.clone();
        let token = token.clone();
        let path = format!("{base}/actions/{approval_id}?wait_ms=25000");
        async move { muse(&state, &token, &path, None).await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    release.send(()).unwrap();

    let waited = body(
        tokio::time::timeout(Duration::from_secs(20), wait_poll)
            .await
            .unwrap()
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(waited["status"], "complete");
    assert_eq!(waited["disposition"]["delivery"], "delivered_unverified");
    assert_eq!(waited["verification"], "expected_text_observed");

    // Immediately after `wait_ms` wakes on `complete`, the engine slot must already be free.
    let next_observe = muse(state, &token, &format!("{base}/observe"), None).await;
    assert_eq!(next_observe.status(), StatusCode::OK);
    controller.shutdown().await;
}

#[tokio::test]
async fn suspend_for_update_waits_for_inflight_engine_job_to_unwind() {
    let (_home, controller) = temporary_controller();
    let token = issue(&controller.api, "Update drain Muse");
    controller.toggle(true).await.unwrap();
    let fixture = DesktopFixture::install(&controller.computer_use);
    let (session_id, cancelled) = seed(
        &controller.api,
        &token,
        &controller.computer_use,
        &fixture,
        true,
    );
    let base = format!("{SESSIONS}/{session_id}");
    let observed = body(
        muse(&controller.api, &token, &format!("{base}/observe"), None).await,
        StatusCode::OK,
    )
    .await;
    let reference = observed["tree"]["reference"].as_str().unwrap().to_owned();
    let browser = RemoteBrowser::pair(&controller.api).await;
    let proposed = request_click(&controller.api, &token, &base, "drain-1", &reference).await;
    let approval_id = proposed["approval_id"].as_str().unwrap().to_owned();
    browser
        .decide(&controller.api, &approval_id, "allow_once")
        .await;

    let (reached, release) = fixture.gate_next_dispatch();
    let inflight = tokio::spawn({
        let state = controller.api.clone();
        let token = token.clone();
        let path = format!("{base}/actions/{approval_id}/execute");
        async move { muse(&state, &token, &path, Some(json!({}))).await }
    });
    tokio::time::timeout(Duration::from_secs(5), reached)
        .await
        .unwrap()
        .unwrap();

    let mut suspend = tokio::spawn({
        let controller = controller.clone();
        async move { controller.suspend_for_update().await }
    });
    // `suspend_for_update` cancels the active session immediately, yet waits for the
    // in-flight task holding the engine semaphore/handle to finish unwinding.
    tokio::time::timeout(Duration::from_secs(5), async {
        while !*cancelled.borrow() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(150), &mut suspend)
            .await
            .is_err(),
        "suspend_for_update must wait until the in-flight engine job drops its handles"
    );

    release.send(()).unwrap();
    let suspend_result = tokio::time::timeout(Duration::from_secs(5), suspend)
        .await
        .unwrap()
        .unwrap();
    assert!(suspend_result.is_ok());
    let receipt = body(inflight.await.unwrap(), StatusCode::OK).await;
    assert_eq!(receipt["disposition"]["delivery"], "not_delivered");
    controller.shutdown().await;
}

struct LoopbackClients {
    origin: String,
    muse: reqwest::Client,
    approver: reqwest::Client,
    token: IssuedAgentToken,
    cookie: String,
    csrf: String,
}

impl LoopbackClients {
    async fn start(controller: &ServiceController, token: IssuedAgentToken) -> Self {
        let port = controller.toggle(true).await.unwrap().api_port;
        let remote = controller.api.remote_approval().unwrap();
        remote.set_config(true, RemoteApprovalMode::RemotePreferred);
        let code = remote
            .create_pairing_code("Loopback approval client")
            .unwrap();
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = || {
            reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(35))
                .build()
                .unwrap()
        };
        let approver = client();
        let origin = format!("http://127.0.0.1:{port}");
        let paired = approver
            .post(format!("{origin}/approval/api/pair"))
            .json(&json!({"code":code.code}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let cookie = paired.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();
        let csrf = paired.json::<Value>().await.unwrap()["csrf_token"]
            .as_str()
            .unwrap()
            .to_owned();
        Self {
            origin,
            approver,
            muse: client(),
            token,
            cookie,
            csrf,
        }
    }

    fn agent(&self, method: reqwest::Method, route: &str) -> reqwest::RequestBuilder {
        self.muse
            .request(method, format!("{}{route}", self.origin))
            .bearer_auth(&self.token.secret)
    }

    fn web(&self, method: reqwest::Method, route: &str) -> reqwest::RequestBuilder {
        self.approver
            .request(method, format!("{}{route}", self.origin))
            .header(header::COOKIE, &self.cookie)
    }

    fn decision(&self, action_id: &str, decision: &str) -> reqwest::RequestBuilder {
        self.web(
            reqwest::Method::POST,
            &format!("/approval/api/desktop-actions/{action_id}/decide"),
        )
        .header("x-muselink-csrf", &self.csrf)
        .json(&json!({"decision": decision}))
    }

    async fn cleanup(self, controller: &ServiceController) {
        let port = controller.status().api_port;
        controller.shutdown().await;
        assert!(
            tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .is_err()
        );
        eprintln!("loopback listener released: {port}");
    }
}

async fn response(req: reqwest::RequestBuilder, code: u16) -> Value {
    let reply = req.send().await.unwrap();
    let status = reply.status().as_u16();
    let payload = reply.text().await.unwrap();
    assert_eq!(status, code, "{payload}");
    serde_json::from_str(&payload).unwrap()
}

fn named_control<'a>(tree: &'a Value, name: &str) -> Option<&'a str> {
    if tree["name"] == name
        && let Some(reference) = tree["reference"].as_str()
    {
        return Some(reference);
    }
    tree["children"]
        .as_array()?
        .iter()
        .find_map(|child| named_control(child, name))
}

#[tokio::test]
async fn desktop_loopback_two_clients_replay_and_verify() {
    let (_home, controller) = temporary_controller();
    let desktop = &controller.computer_use;
    let fixture = DesktopFixture::install(desktop);
    let token = issue(&controller.api, "Isolated Muse client");
    let clients = LoopbackClients::start(&controller, token).await;
    for round in 1..=3 {
        let start = Instant::now();
        let (session, _) = seed(&controller.api, &clients.token, desktop, &fixture, true);
        let base = format!("{SESSIONS}/{session}");
        let tree = response(clients.agent(GET, &format!("{base}/observe")), 200).await;
        let reference = tree["tree"]["reference"].as_str().unwrap();
        let mut request = click("export", reference);
        if round > 1 {
            request["expected_text"] = json!(format!("Exported: {round}"));
        }
        let initial = response(clients.web(GET, "/approval/api/state"), 200).await;
        let seq = initial["seq"].as_u64().unwrap();
        let long_poll = tokio::spawn(
            clients
                .web(GET, &format!("/approval/api/poll?since={seq}&wait_ms=9000"))
                .send(),
        );
        let actions = format!("{base}/actions");
        let proposal = response(clients.agent(POST, &actions).json(&request), 202).await;
        let action_id = proposal["approval_id"].as_str().unwrap();
        let action = format!("{actions}/{action_id}");
        let execute = format!("{action}/execute");
        let decide_path = format!("/approval/api/desktop-actions/{action_id}/decide");

        let push = tokio::time::timeout(Duration::from_secs(8), async {
            let mut result = long_poll
                .await
                .unwrap()
                .unwrap()
                .error_for_status()
                .unwrap()
                .json::<Value>()
                .await
                .unwrap();
            // A concurrent command/lifecycle event can wake the same poll first.
            while result["desktop_action"].is_null() {
                let since = result["seq"].as_u64().unwrap();
                result = response(
                    clients.web(
                        GET,
                        &format!("/approval/api/poll?since={since}&wait_ms=2000"),
                    ),
                    200,
                )
                .await;
            }
            result
        })
        .await
        .unwrap();
        assert_eq!(push["desktop_action"]["id"], action_id);
        assert_eq!(push["desktop_action"]["control"], "Test action");
        assert_eq!(push["desktop_action"]["operation"], "click");
        assert_eq!(push["desktop_action"]["requester"], "Isolated Muse client");

        if round == 1 {
            assert_eq!(
                response(clients.agent(POST, &execute).json(&json!({})), 202).await["status"],
                "awaiting_approval"
            );
            assert_eq!(
                response(
                    clients
                        .agent(POST, &decide_path)
                        .json(&json!({"decision":"allow_once"})),
                    403
                )
                .await["error"],
                "agent_token_not_allowed"
            );
            assert_eq!(
                response(clients.web(POST, &execute).json(&json!({})), 401).await["error"],
                "unauthorized"
            );
            assert_eq!(
                response(
                    clients
                        .web(POST, &decide_path)
                        .json(&json!({"decision":"allow_once"})),
                    403
                )
                .await["error"],
                "csrf_invalid"
            );
            assert_eq!(
                response(
                    clients
                        .decision(action_id, "allow_once")
                        .header("sec-fetch-site", "cross-site"),
                    403
                )
                .await["error"],
                "cross_site_rejected"
            );
            assert_eq!(
                response(clients.decision(action_id, "allow_session"), 400).await["error"],
                "invalid_decision"
            );
            assert_eq!(
                response(
                    clients
                        .agent(POST, &format!("{base}/input"))
                        .json(&json!({})),
                    403
                )
                .await["error"],
                "foreground_input_not_granted"
            );
        }
        assert_eq!(fixture.clicks(), round - 1);
        response(clients.decision(action_id, "allow_once"), 200).await;
        assert_eq!(fixture.clicks(), round - 1, "approval must not dispatch");

        if round == 1 {
            // The bounded diagnostics feed can drop the decision during later receipt polling.
            let logs = response(clients.agent(GET, "/agent/v1/logs?kind=audit"), 200).await;
            let path = format!("{session}/{action_id}/approved");
            assert!(logs["entries"].as_array().unwrap().iter().any(|entry| {
                entry["endpoint"] == "/agent/v1/computer-use"
                    && entry["method"] == "decision"
                    && entry["path"] == path
                    && entry["actor_kind"] == "remote_web"
            }));
            let exported = logs.to_string();
            assert!(!exported.contains("Loopback approval client"));
            assert!(!exported.contains(&clients.token.secret));
            assert!(!exported.contains(&clients.csrf));
            assert!(!exported.contains(&clients.cookie));
        }
        assert_eq!(
            response(
                clients
                    .agent(POST, &execute)
                    .json(&json!({"request_id":"substitute"})),
                400
            )
            .await["error"],
            "invalid_computer_use_request"
        );

        let (reached, release) = fixture.gate_next_dispatch();
        let first = tokio::spawn(clients.agent(POST, &execute).json(&json!({})).send());
        tokio::time::timeout(Duration::from_secs(5), reached)
            .await
            .unwrap()
            .unwrap();
        let concurrent = response(clients.agent(POST, &execute).json(&json!({})), 202).await;
        assert_eq!(concurrent["disposition"]["delivery"], "in_progress");
        assert_eq!(concurrent["approval_id"], action_id);
        first.abort();
        let _ = first.await;
        release.send(()).unwrap();

        let receipt = tokio::time::timeout(Duration::from_secs(40), async {
            loop {
                let receipt = clients
                    .agent(GET, &action)
                    .send()
                    .await
                    .unwrap()
                    .json::<Value>()
                    .await
                    .unwrap();
                if receipt["status"] == "complete" {
                    assert_eq!(
                        receipt["disposition"]["delivery"], "delivered_unverified",
                        "{receipt}"
                    );
                    if round == 1 || receipt["verification"] == "expected_text_observed" {
                        break receipt;
                    }
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(receipt["disposition"]["delivery"], "delivered_unverified");
        assert_eq!(fixture.clicks(), round);
        let same = response(clients.agent(POST, &actions).json(&request), 200).await;
        assert_eq!(same["disposition"], receipt["disposition"]);
        let replay = response(clients.agent(POST, &execute).json(&json!({})), 200).await;
        assert_eq!(replay["disposition"], receipt["disposition"]);

        if round == 1 {
            assert!(receipt["verification"].is_null());
            let fresh = tokio::time::timeout(Duration::from_secs(40), async {
                loop {
                    let res = clients
                        .agent(GET, &format!("{base}/observe"))
                        .send()
                        .await
                        .unwrap();
                    if res.status().is_success() {
                        break res.json::<Value>().await.unwrap();
                    }
                    assert_eq!(res.status(), 409);
                    tokio::time::sleep(Duration::from_millis(150)).await;
                }
            })
            .await
            .unwrap();
            let fresh_ref = fresh["tree"]["reference"].as_str().unwrap();
            let changed_id = response(
                clients
                    .agent(POST, &actions)
                    .json(&click("export-retry-1", fresh_ref)),
                409,
            )
            .await;
            assert_eq!(changed_id["error"], "desktop_action_needs_verification");
            assert_eq!(
                fixture.clicks(),
                1,
                "new ID must not repeat an unverified export"
            );
        }
        eprintln!(
            "loopback round {round}: count={}, verification={}, elapsed_ms={}",
            fixture.clicks(),
            receipt["verification"],
            start.elapsed().as_millis()
        );
        response(
            clients.agent(POST, &format!("{base}/end")).json(&json!({})),
            200,
        )
        .await;
    }
    clients.cleanup(&controller).await;
}

#[tokio::test]
async fn desktop_approval_denial_expiry_target_change_and_pause() {
    let (_home, controller) = temporary_controller();
    let state = &controller.api;
    let desktop = &controller.computer_use;
    let browser = RemoteBrowser::pair(state).await;
    let fixture = DesktopFixture::install(desktop);
    let token = issue(state, "Desktop negative cases");
    desktop.set_online(true);

    for (case, expected) in [
        ("deny", "denied"),
        ("pending-expiry", "expired"),
        ("approval-expiry", "expired"),
        ("observe", "observation_replaced"),
        ("pause", "connection_paused"),
        ("stale", "reference_stale_or_action_unavailable"),
    ] {
        let (session, _) = seed(state, &token, desktop, &fixture, true);
        let base = format!("{SESSIONS}/{session}");
        let tree = body(
            muse(state, &token, &format!("{base}/observe"), None).await,
            StatusCode::OK,
        )
        .await;
        let reference = tree["tree"]["reference"].as_str().unwrap();
        let proposal = request_click(state, &token, &base, case, reference).await;
        let approval_id = proposal["approval_id"].as_str().unwrap();
        match case {
            "deny" => {
                browser.decide(state, approval_id, "deny").await;
            }
            "pending-expiry" => fixture.expire_action(desktop),
            "approval-expiry" => {
                browser.decide(state, approval_id, "allow_once").await;
                fixture.expire_action(desktop);
            }
            "observe" => {
                body(
                    muse(state, &token, &format!("{base}/observe"), None).await,
                    StatusCode::OK,
                )
                .await;
                let stale = body(
                    muse(
                        state,
                        &token,
                        &format!("{base}/actions"),
                        Some(click("stale-ref", reference)),
                    )
                    .await,
                    StatusCode::CONFLICT,
                )
                .await;
                assert_eq!(stale["error"], "reference_stale_or_action_unavailable");
            }
            "pause" => {
                browser.decide(state, approval_id, "allow_once").await;
                desktop.set_online(false);
                desktop.set_online(true);
            }
            "stale" => {
                browser.decide(state, approval_id, "allow_once").await;
                fixture.change_target();
            }
            _ => unreachable!(),
        }
        let receipt = body(
            muse(
                state,
                &token,
                &format!("{base}/actions/{approval_id}/execute"),
                Some(json!({})),
            )
            .await,
            StatusCode::OK,
        )
        .await;
        assert_eq!(receipt["reason"], expected, "{case}");
        assert_eq!(
            receipt["disposition"]["delivery"], "not_delivered",
            "{case}"
        );
        assert_eq!(fixture.clicks(), 0, "{case}");
        body(
            muse(state, &token, &format!("{base}/end"), Some(json!({}))).await,
            StatusCode::OK,
        )
        .await;
    }
    controller.shutdown().await;
}

#[tokio::test]
#[ignore = "requires a Windows interactive desktop, pinned engine, and disposable WPF fixture"]
async fn windows_live_approved_export_two_clients() {
    use crate::core::desktop_runtime::{DesktopMode, choose_fixture, launch_fixture, wait_fixture};

    let (home, controller) = temporary_controller();
    let token = issue(&controller.api, "Native export Muse client");
    let clients = LoopbackClients::start(&controller, token).await;
    let principal = controller
        .api
        .access()
        .unwrap()
        .authenticate_agent_readonly(Some(&format!("Bearer {}", clients.token.secret)))
        .unwrap();
    for scenario in [
        "export-1",
        "export-2",
        "export-3",
        "disabled-control",
        "recreated-window",
    ] {
        let start = Instant::now();
        let state_path = home.path().join(format!("{scenario}.json"));
        let mut worker = launch_fixture(&state_path, "owned");
        let ready = wait_fixture(&state_path, |state| state["generation"] == 1).await;
        let target = ready["target"]["handle"].as_u64().unwrap();
        let cover = ready["cover"]["handle"].as_u64().unwrap();
        assert_ne!(target, cover);
        let id = choose_fixture(
            &controller.computer_use,
            &principal,
            scenario,
            target,
            DesktopMode::Control,
            true,
        )
        .await;
        let base = format!("{SESSIONS}/{id}");
        let tree = response(clients.agent(GET, &format!("{base}/observe")), 200).await;
        let control =
            named_control(&tree["tree"], "Export fixture").expect("Export fixture button");
        let actions = format!("{base}/actions");
        let mut request = click("export", control);
        request["expected_text"] = json!("Exported: 1");
        let proposed = response(clients.agent(POST, &actions).json(&request), 202).await;
        let action_id = proposed["approval_id"].as_str().unwrap();
        let pending = response(clients.web(GET, "/approval/api/state"), 200).await;
        assert_eq!(
            pending["desktop_action"]["window_handle"],
            format!("w-{target}")
        );
        assert_eq!(
            pending["desktop_action"]["window_title"],
            "MuseLink Computer Use Fixture"
        );
        assert_eq!(pending["desktop_action"]["control"], "Export fixture");
        let target_file = state_path.with_extension(format!("json.{target}.export"));
        let cover_file = state_path.with_extension(format!("json.{cover}.export"));
        assert!(!target_file.exists() && !cover_file.exists());
        response(clients.decision(action_id, "allow_once"), 200).await;
        assert!(!target_file.exists() && !cover_file.exists());

        if scenario == "disabled-control" {
            std::fs::write(state_path.with_extension("json.disable-export"), "").unwrap();
            wait_fixture(&state_path, |state| {
                state["target"]["exportEnabled"] == false
            })
            .await;
        }
        if scenario == "recreated-window" {
            std::fs::write(state_path.with_extension("json.recreate"), "").unwrap();
            wait_fixture(&state_path, |state| state["generation"] == 2).await;
        }
        let execute = format!("{actions}/{action_id}/execute");
        let receipt = response(clients.agent(POST, &execute).json(&json!({})), 200).await;
        if scenario.starts_with("export") {
            assert_eq!(
                receipt["verification"], "expected_text_observed",
                "{scenario}: {receipt}"
            );
            let replay = response(clients.agent(POST, &execute).json(&json!({})), 200).await;
            assert_eq!(replay["disposition"], receipt["disposition"]);
            assert_eq!(
                std::fs::read_to_string(&target_file)
                    .unwrap()
                    .lines()
                    .collect::<Vec<_>>(),
                ["fixture-export"]
            );
            assert!(!cover_file.exists());
        } else {
            assert_eq!(
                receipt["disposition"]["delivery"], "not_delivered",
                "{scenario}: {receipt}"
            );
            assert!(receipt["verification"].is_null());
            assert!(!target_file.exists() && !cover_file.exists());
        }
        eprintln!(
            "WPF {scenario}: delivery={}, verification={}, reason={}, target_file={}, same_title_file={}, elapsed_ms={}",
            receipt["disposition"]["delivery"],
            receipt["verification"],
            receipt["reason"],
            target_file.exists(),
            cover_file.exists(),
            start.elapsed().as_millis()
        );

        if scenario == "export-1" {
            for (operation, name, value, fixture_field, expected) in [
                (
                    "set_value",
                    "Fixture input",
                    Some("muse-qa-value"),
                    "inputSet",
                    true,
                ),
                ("check", "Include", None, "first", true),
                ("uncheck", "Include", None, "first", false),
            ] {
                let observed = response(clients.agent(GET, &format!("{base}/observe")), 200).await;
                let mut request = json!({
                    "request_id":operation,
                    "reference":named_control(&observed["tree"], name).unwrap(),
                    "operation":operation,
                });
                if let Some(value) = value {
                    request["value"] = json!(value);
                }
                let proposed = response(clients.agent(POST, &actions).json(&request), 202).await;
                let approval_id = proposed["approval_id"].as_str().unwrap();
                let pending = response(clients.web(GET, "/approval/api/state"), 200).await;
                assert_eq!(
                    pending["desktop_action"]["value_preview"],
                    value.map_or(Value::Null, |value| json!(format!("{value:?}")))
                );
                response(clients.decision(approval_id, "allow_once"), 200).await;
                let receipt = response(
                    clients
                        .agent(POST, &format!("{actions}/{approval_id}/execute"))
                        .json(&json!({})),
                    200,
                )
                .await;
                assert_eq!(
                    receipt["verification"], "control_state_confirmed",
                    "{operation}: {receipt}"
                );
                let current = wait_fixture(&state_path, |state| {
                    state["target"][fixture_field] == expected
                })
                .await;
                assert_eq!(current["cover"][fixture_field], false);
                assert_eq!(current["target"]["second"], false);
                eprintln!("WPF {operation}: readback confirmed in target only");
            }
            let audit = serde_json::to_string(&audit_entries(&controller.api)).unwrap();
            assert!(!audit.contains("muse-qa-value") && !audit.contains(&clients.token.secret));
        }
        response(
            clients.agent(POST, &format!("{base}/end")).json(&json!({})),
            200,
        )
        .await;
        worker.kill().await.unwrap();
    }
    clients.cleanup(&controller).await;
}

#[tokio::test]
#[ignore = "requires an interactive desktop and a local Electron executable"]
async fn windows_live_electron_stock_observation_and_screenshot() {
    use crate::core::desktop_runtime::{DesktopMode, choose_fixture, wait_fixture};

    let use_cua = std::env::var_os("MUSELINK_CUA_QA_DIR").is_some()
        || std::env::current_exe().ok().is_some_and(|exe| {
            exe.with_file_name("desktop-engines")
                .join("cua-driver.exe")
                .is_file()
        });
    let (home, controller) = temporary_controller();
    let clients =
        LoopbackClients::start(&controller, issue(&controller.api, "Electron observation")).await;
    let principal = controller
        .api
        .access()
        .unwrap()
        .authenticate_agent_readonly(Some(&format!("Bearer {}", clients.token.secret)))
        .unwrap();
    let state_path = home.path().join("state.json");
    let sample = home.path().join("main.cjs");
    let page = home.path().join("index.html");
    std::fs::write(
        &sample,
        r#"
const {app, BrowserWindow} = require('electron');
const fs = require('node:fs');
const path = require('node:path');
app.setPath('userData', path.join(__dirname, 'electron-profile'));
app.commandLine.appendSwitch('disable-background-networking');
let window;
app.whenReady().then(async () => {
    window = new BrowserWindow({title:'MuseLink Electron QA', show:false, width:600, height:420,
        webPreferences:{contextIsolation:true, sandbox:true, nodeIntegration:false}});
    await window.loadFile(path.join(__dirname, 'index.html'));
    window.showInactive();
    const handle = window.getNativeWindowHandle().readUInt32LE(0);
    fs.writeFileSync(path.join(__dirname, 'state.json'), JSON.stringify({handle}));
});
"#,
    )
    .unwrap();
    std::fs::write(
        &page,
        r#"
<!doctype html><html lang="en"><meta charset="utf-8"><title>MuseLink Electron QA</title>
<main><h1>MuseLink Electron QA</h1><label>Fixture input <input type="text"></label>
<p><label><input type="checkbox"> Fixture include</label></p><button>Submit fixture</button>
<output aria-live="polite">Completed: 0</output></main>
"#,
    )
    .unwrap();
    let executable =
        std::env::var_os("MUSELINK_DESKTOP_ELECTRON").expect("set the local Electron executable");
    let mut worker = tokio::process::Command::new(executable)
        .arg(&sample)
        .current_dir(home.path())
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let started = wait_fixture(&state_path, |state| state["handle"].as_u64().is_some()).await;
    let id = choose_fixture(
        &controller.computer_use,
        &principal,
        "electron-stock",
        started["handle"].as_u64().unwrap(),
        if use_cua {
            DesktopMode::Control
        } else {
            DesktopMode::View
        },
        true,
    )
    .await;
    let base = format!("{SESSIONS}/{id}");
    let start = Instant::now();
    let observation = clients
        .agent(GET, &format!("{base}/observe"))
        .send()
        .await
        .unwrap();
    let status = observation.status().as_u16();
    let observed = observation.json::<Value>().await.unwrap();
    assert!(
        status == 200 || (status == 409 && observed["error"] == "window_observation_incomplete"),
        "Electron observation returned {status}: {observed}"
    );
    if use_cua {
        assert_eq!(status, 200, "{observed}");
        assert_eq!(observed["observation_source"], "cua_driver");
        assert_eq!(observed["read_only"], true);
        assert!(
            observed["tree"]["children"]
                .as_array()
                .unwrap()
                .iter()
                .any(|node| { node["name"] == "Submit fixture" })
        );
        let tree = observed["tree"].to_string();
        assert!(!tree.contains("reference"));
        assert!(!tree.contains("operations"));
        let refused = response(
            clients
                .agent(POST, &format!("{base}/actions"))
                .json(&json!({"request_id":"read-only-fallback", "reference":"forged", "operation":"click"})),
            409,
        )
        .await;
        assert_eq!(refused["error"], "reference_stale_or_action_unavailable");
        eprintln!(
            "Cua fallback returned read-only targets and rejected an action without a reference"
        );
    }
    eprintln!(
        "Electron stock observation: status={status}, error={}, elapsed_ms={}",
        observed["error"],
        start.elapsed().as_millis()
    );
    let result = clients
        .agent(GET, &format!("{base}/screenshot"))
        .send()
        .await
        .unwrap();
    assert_eq!(result.status(), 200);
    assert_eq!(result.headers()[header::CONTENT_TYPE], "image/png");
    assert!(!result.headers().contains_key("x-muselink-frame-id"));
    let png = result.bytes().await.unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(png[20..24].try_into().unwrap());
    assert!(width > 300 && height > 200);
    if let Some(path) = std::env::var_os("MUSELINK_DESKTOP_ELECTRON_EVIDENCE") {
        std::fs::write(path, &png).unwrap();
    }
    assert_eq!(
        response(
            clients
                .agent(POST, &format!("{base}/input"))
                .json(&json!({})),
            403
        )
        .await["error"],
        "foreground_input_not_granted"
    );
    eprintln!(
        "Electron stock screenshot: {width}x{height}, {} bytes, coordinate input denied",
        png.len()
    );
    worker.kill().await.unwrap();
    clients.cleanup(&controller).await;
}
