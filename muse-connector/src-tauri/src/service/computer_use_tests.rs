use super::*;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use tower::ServiceExt;

use crate::core::agent_tokens::AgentTokenScopes;
use crate::core::desktop_runtime::{DesktopFixture, DesktopRuntime};
use crate::core::remote_approval::RemoteApprovalMode;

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

    let gate = if revoke_before_dispatch {
        Some(fixture.gate_next_dispatch())
    } else {
        fixture.hold_receipt();
        None
    };
    let action = tokio::spawn({
        let state = state.clone();
        let a = a.clone();
        let path = format!("{base}/actions");
        let request = click("racing-action", reference);
        async move { muse(&state, &a, &path, Some(request)).await }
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
    assert!(receipt["observation"].is_null());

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
    let b_receipt = body(
        muse(state, &b, &b_actions, Some(b_click.clone())).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(b_receipt["disposition"]["delivery"], "delivered_unverified");
    assert!(b_receipt["observation"]["tree"].is_object());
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
    assert!(entries.iter().any(|entry| entry["method"] == "click"
        && entry["path"] == delivery
        && entry["token_id"] == a.token.id
        && entry["actor"] == "muse"));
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
