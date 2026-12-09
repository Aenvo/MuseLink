use super::*;
use crate::core::agent_tokens::AgentTokenScopes;

#[test]
fn code_editor_text_is_readable_without_advertising_value_replacement() {
    let target = WindowPin::fixture();
    let mut references = HashMap::new();
    let field = json!({"role":"textfield","name":"Synthetic input","value":"Original text","ref_id":"@sample:e1","available_actions":["SetValue"]});
    let normal = sanitize_tree(&field, &target, DesktopMode::Control, &mut references).unwrap();
    assert_eq!(normal["operations"], json!(["set_value"]));
    assert!(normal["reference"].is_string());
    for description in ["editor", "EDITOR"] {
        let mut editor = field.clone();
        editor["role_description"] = json!(description);
        let safe = sanitize_tree(&editor, &target, DesktopMode::Control, &mut references).unwrap();
        assert_eq!(safe["value"], "Original text");
        assert!(safe["operations"].is_null() && safe["reference"].is_null());
    }
    assert_eq!(references.len(), 1);
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[path = "fault_tests.rs"]
mod faults;

#[tokio::test]
async fn incomplete_initial_probe_retries_only_the_primary_once() {
    for case in 0..5 {
        let called = std::sync::atomic::AtomicUsize::new(0);
        let initial = match case {
            2 => Err(DesktopError::FORBIDDEN.into()),
            3 => Err(SnapshotError::NotReady),
            _ => Err(SnapshotError::Incomplete),
        };
        let result = recover_initial_probe(case != 1, initial, || async {
            called.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if case == 4 {
                Err(SnapshotError::Incomplete)
            } else {
                Ok(json!({"complete":true}))
            }
        })
        .await
        .map_err(DesktopError::from);
        assert_eq!(
            called.load(std::sync::atomic::Ordering::Relaxed),
            usize::from(case == 0 || case == 4)
        );
        match case {
            0 => assert_eq!(result, Ok(json!({"complete":true}))),
            2 => assert_eq!(result, Err(DesktopError::FORBIDDEN)),
            _ => assert_eq!(
                result,
                Err(DesktopError(409, "window_observation_incomplete"))
            ),
        }
    }
}

#[test]
fn only_a_proven_primary_readiness_failure_can_select_fallback() {
    let thin = json!({"ok":false,"error":{"code":"ACTION_FAILED","message":"The Chromium tree is still thin after its accessibility build settled"}});
    assert!(primary_tree_not_ready(&thin, true, "w-1"));
    assert!(!primary_tree_not_ready(&thin, false, "w-1"));
    for code in [
        "PERM_DENIED",
        "WINDOW_NOT_FOUND",
        "STALE_REF",
        "ACTION_FAILED",
    ] {
        assert!(!primary_tree_not_ready(
            &json!({"ok":false,"error":{"code":code,"message":"other error"}}),
            true,
            "w-1"
        ));
    }
    assert!(!primary_tree_not_ready(
        &json!({"ok":true,"data":{"complete":false}}),
        true,
        "w-1"
    ));
    for reason in [
        "Operation exceeded its deadline",
        "The Chromium tree is still thin after its accessibility build settled",
    ] {
        let mut reply = json!({"ok":true,"data":{"window":{"id":"w-1"},"complete":false,"identity_unproven":true,"identity_unproven_reason":reason}});
        assert!(primary_tree_not_ready(&reply, true, "w-1"));
        assert!(!primary_tree_not_ready(&reply, false, "w-1"));
        assert!(!primary_tree_not_ready(&reply, true, "w-2"));
        reply["data"]["identity_unproven_reason"] = json!("another identity error");
        assert!(!primary_tree_not_ready(&reply, true, "w-1"));
        reply["data"]["identity_unproven_reason"] = json!(reason);
        reply["data"]["identity_unproven"] = json!(false);
        assert!(!primary_tree_not_ready(&reply, true, "w-1"));
    }
}

#[test]
fn old_token_scopes_do_not_gain_desktop_access() {
    let old = json!({ "search": true, "read": true, "write": true, "exec": true });
    let scopes: AgentTokenScopes = serde_json::from_value(old.clone()).unwrap();
    assert!(!scopes.computer_use);
    assert_eq!(serde_json::to_value(scopes).unwrap(), old);
}

#[test]
fn lost_engine_response_cannot_be_treated_as_a_safe_retry() {
    let receipt = Receipt::from_engine(Err(DesktopError::INTERRUPTED));
    assert_eq!(receipt.delivery, "delivery_uncertain");
    assert_eq!(receipt.retry, "unsafe");
    let receipt = Receipt::from_engine(Ok(json!({
        "ok": false, "error": { "disposition": { "delivery": "not_delivered" } }
    })));
    assert_eq!(receipt.delivery, "not_delivered");
    assert_eq!(receipt.retry, "safe");
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) mod windows {
    use super::*;
    use crate::core::agent_tokens::{AgentTokenDraft, AgentTokenUpdate};
    use crate::profile::{ProfileKind, RuntimeProfile};

    pub(super) struct Harness {
        pub(super) runtime: Arc<DesktopRuntime>,
        pub(super) home: tempfile::TempDir,
    }

    impl Harness {
        pub(super) fn new() -> Self {
            let home = tempfile::tempdir().unwrap();
            let profile = RuntimeProfile {
                kind: ProfileKind::Development,
                home: home.path().into(),
                onboarding_qa: false,
            };
            let (access, error) = AccessRuntime::open(&profile);
            assert!(error.is_none());
            let (audit, _) = Audit::new(home.path().join("audit.log"), 64 * 1024, 2);
            let runtime = DesktopRuntime::new(access, Arc::new(audit), profile.home);
            runtime.set_online(true);
            Self { runtime, home }
        }

        pub(super) fn issue(&self, note: &str) -> AgentPrincipal {
            let issued = self
                .runtime
                .access
                .create_agent_token(
                    AgentTokenDraft {
                        note: note.into(),
                        scopes: desktop_only(),
                        roots: None,
                    },
                    false,
                    |_| {},
                )
                .unwrap();
            self.runtime
                .access
                .authenticate_agent_readonly(Some(&format!("Bearer {}", issued.secret)))
                .unwrap()
        }
    }

    fn desktop_only() -> AgentTokenScopes {
        AgentTokenScopes {
            search: false,
            read: false,
            write: false,
            exec: false,
            computer_use: true,
        }
    }

    fn pending(principal: AgentPrincipal) -> Session {
        Session {
            id: token::generate(),
            request_id: "test-request".into(),
            purpose: "test-purpose".into(),
            principal,
            until: Instant::now() + PENDING_TTL,
            status: "awaiting_approval",
            cancelled: watch::channel(false).0,
            picker: None,
            active: None,
            refs: HashMap::new(),
            actions: Actions::default(),
            primary_retry_at: None,
            initial_primary_probe_done: false,
            receipts: HashMap::new(),
            input_frame: None,
        }
    }

    // The subprocess records clicks independently of the API receipts. It has
    // no GUI, and runs with the production engine's dispatch and cancellation.
    const ENGINE_SCRIPT: &str = r#"
param([string]$operation)
$ErrorActionPreference = 'Stop'
switch ($operation) {
    'batch' {
        if (Test-Path -LiteralPath (Join-Path $PWD 'stale')) {
            '{"version":"2.7","ok":true,"data":{"results":[{"command":"get","execution":"completed","ok":false,"error":{"code":"STALE_REF"}}]}}'
        } else {
            '{"version":"2.7","ok":true,"data":{"results":[{"command":"get","execution":"completed","ok":true,"data":{"value":"Test action"}},{"command":"is","execution":"completed","ok":true,"data":{"result":true}}]}}'
        }
    }
    'snapshot' {
        if (Test-Path -LiteralPath (Join-Path $PWD 'fault-primary')) {
            $calls=Join-Path $PWD 'snapshot-calls'
            $second=Test-Path -LiteralPath $calls
            [IO.File]::AppendAllText($calls,"snapshot"+[Environment]::NewLine)
            if(Test-Path -LiteralPath (Join-Path $PWD 'fault-partial')) {
                if(-not $second) {'{"version":"2.7","ok":true,"data":{"window":{"id":"w-1"},"complete":false,"truncated":true}}'}
                else {'{"version":"2.7","ok":false,"error":{"code":"TIMEOUT"}}'}
                break
            }
            if($second) {Start-Sleep -Seconds 120}
            '{"version":"2.7","ok":false,"error":{"code":"TIMEOUT"}}'
            break
        }
        $counter = Join-Path $PWD 'clicks'
        $count = if (Test-Path -LiteralPath $counter) { @(Get-Content -LiteralPath $counter).Count } else { 0 }
        '{"version":"2.7","ok":true,"data":{"window":{"id":"w-1"},"complete":true,"tree":{"role":"button","name":"Test action","ref_id":"@fixture:e1","available_actions":["Click"],"children":[{"role":"statictext","name":"Exported: ' + $count + '"}]}}}'
    }
    'get' {
        if (Test-Path -LiteralPath (Join-Path $PWD 'stale')) {
            '{"version":"2.7","ok":false,"error":{"code":"STALE_REF"}}'
        } else {
            '{"version":"2.7","ok":true,"data":{"value":"Test action"}}'
        }
    }
    'is' {
        '{"version":"2.7","ok":true,"data":{"result":true}}'
    }
    'list-surfaces' {
        '{"version":"2.7","ok":true,"data":{"pid":1,"surfaces":[]}}'
    }
    'screenshot' {
        '{"version":"2.7","ok":true,"data":{"format":"png","width":1,"height":1,"data":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aMl4AAAAASUVORK5CYII="}}'
    }
    'click' {
        [IO.File]::AppendAllText((Join-Path $PWD 'clicks'), "click" + [Environment]::NewLine)
        if (Test-Path -LiteralPath (Join-Path $PWD 'hold')) { Start-Sleep -Seconds 8 }
        '{"version":"2.7","ok":true,"data":{"disposition":{"delivery":"delivered_unverified"}}}'
    }
    default { throw "Unexpected fixture operation: $operation" }
}
"#;

    type DispatchGate = (
        tokio::sync::oneshot::Sender<()>,
        tokio::sync::oneshot::Receiver<()>,
    );

    pub(crate) struct DesktopFixture {
        engine: Arc<Engine>,
        directory: PathBuf,
        dispatch_gate: Mutex<Option<DispatchGate>>,
    }

    impl DesktopFixture {
        pub(super) fn fault_primary(&self) {
            std::fs::write(self.directory.join("fault-primary"), "").unwrap();
        }
        pub(super) fn partial_primary(&self) {
            std::fs::write(self.directory.join("fault-partial"), "").unwrap();
        }
        pub(super) fn snapshot_calls(&self) -> usize {
            std::fs::read_to_string(self.directory.join("snapshot-calls"))
                .unwrap()
                .lines()
                .count()
        }
        pub(crate) fn install(runtime: &DesktopRuntime) -> Arc<Self> {
            let home = tempfile::tempdir_in(&runtime.home).unwrap();
            let directory = home.path().to_owned();
            let script = directory.join("engine-fixture.ps1");
            std::fs::write(&script, ENGINE_SCRIPT).unwrap();
            let fixture = Arc::new(Self {
                engine: Arc::new(Engine::fixture(script, home)),
                directory,
                dispatch_gate: Mutex::new(None),
            });
            *runtime.fixture.lock().unwrap() = Some(fixture.clone());
            fixture
        }

        pub(crate) fn seed_session(
            &self,
            runtime: &DesktopRuntime,
            principal: AgentPrincipal,
            approved: bool,
        ) -> (String, watch::Receiver<bool>) {
            let mut state = runtime.state.lock().unwrap();
            assert!(state.online);
            assert!(state.current.is_none());
            let mut session = pending(principal);
            if approved {
                session.status = "active";
                session.until = Instant::now() + ACTIVE_TTL;
                session.active = Some(Active {
                    target: WindowPin::fixture(),
                    engine: self.engine.clone(),
                    mode: DesktopMode::Control,
                    screenshot_allowed: true,
                    input_allowed: true,
                });
            }
            let result = (session.id.clone(), session.cancelled.subscribe());
            state.current = Some(session);
            runtime.signal_change();
            result
        }

        pub(crate) fn gate_next_dispatch(
            &self,
        ) -> (
            tokio::sync::oneshot::Receiver<()>,
            tokio::sync::oneshot::Sender<()>,
        ) {
            let (reached, wait_for_dispatch) = tokio::sync::oneshot::channel();
            let (release_dispatch, release) = tokio::sync::oneshot::channel();
            assert!(
                self.dispatch_gate
                    .lock()
                    .unwrap()
                    .replace((reached, release))
                    .is_none()
            );
            (wait_for_dispatch, release_dispatch)
        }

        pub(crate) async fn before_dispatch(&self) {
            let gate = self.dispatch_gate.lock().unwrap().take();
            if let Some((reached, release)) = gate {
                reached.send(()).unwrap();
                release.await.unwrap();
            }
        }

        pub(crate) fn change_target(&self) {
            std::fs::write(self.directory.join("stale"), "").unwrap();
        }

        pub(crate) fn expire_action(&self, runtime: &DesktopRuntime) {
            let mut state = runtime.state.lock().unwrap();
            state.current.as_mut().unwrap().actions.expire_for_test();
        }

        pub(crate) fn clicks(&self) -> usize {
            match std::fs::read_to_string(self.directory.join("clicks")) {
                Ok(text) => text.lines().count(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
                Err(e) => panic!("could not read the fixture counter: {e}"),
            }
        }

        pub(crate) fn hold_receipt(&self) {
            std::fs::write(self.directory.join("hold"), "").unwrap();
        }

        pub(crate) fn release_receipt(&self) {
            std::fs::remove_file(self.directory.join("hold")).unwrap();
        }
    }

    #[tokio::test]
    async fn desktop_only_token_and_permission_lifecycle() {
        let harness = Harness::new();
        let runtime = &harness.runtime;
        let owner = harness.issue("desktop only");
        let other = harness.issue("other Muse");
        assert!(runtime.access.policy().is_none());
        assert!(runtime.access.agent_ready());
        assert!(!runtime.access.file_agent_ready());
        assert!(!owner.allows_exec());

        let session = pending(owner.clone());
        let id = session.id.clone();
        let cancelled = session.cancelled.subscribe();
        runtime.state.lock().unwrap().current = Some(session);
        assert_eq!(runtime.status(&id, &other), Err(DesktopError::MISSING));
        assert_eq!(runtime.end(&id, Some(&other)), Err(DesktopError::MISSING));
        assert_eq!(
            runtime.screenshot(&id, &other).await.err(),
            Some(DesktopError::MISSING)
        );
        assert_eq!(
            runtime.screenshot(&id, &owner).await.err(),
            Some(DesktopError::INACTIVE)
        );
        assert_eq!(
            runtime.observe(&id, &owner).await,
            Err(DesktopError::INACTIVE)
        );
        assert_eq!(
            runtime.status(&id, &owner).unwrap()["status"],
            "awaiting_approval"
        );

        runtime
            .access
            .rotate_agent_token(&owner.token_id, false, |_| {})
            .unwrap();
        runtime.reconcile();
        assert_eq!(runtime.status(&id, &owner), Err(DesktopError::FORBIDDEN));
        assert!(*cancelled.borrow());
        assert!(runtime.local_state().is_none());
    }

    #[test]
    fn denial_expiry_and_pause_release_the_approval_slot() {
        let harness = Harness::new();
        let runtime = &harness.runtime;
        let owner = harness.issue("desktop only");
        for expected in ["denied", "expired", "connection_paused"] {
            let mut session = pending(owner.clone());
            let id = session.id.clone();
            let cancelled = session.cancelled.subscribe();
            if expected == "expired" {
                session.until = Instant::now();
            }
            runtime.state.lock().unwrap().current = Some(session);
            match expected {
                "denied" => runtime.end(&id, None).unwrap(),
                "expired" => runtime.reconcile(),
                _ => runtime.set_online(false),
            }
            assert_eq!(runtime.status(&id, &owner).unwrap()["status"], expected);
            assert!(runtime.local_state().is_none());
            assert!(*cancelled.borrow());
        }
    }

    fn node<'a>(tree: &'a Value, role: &str, name: &str) -> Option<&'a Value> {
        if tree["role"] == role && tree["name"] == name {
            return Some(tree);
        }
        tree["children"]
            .as_array()?
            .iter()
            .find_map(|child| node(child, role, name))
    }

    pub(crate) async fn wait_fixture(
        path: &std::path::Path,
        predicate: impl Fn(&Value) -> bool,
    ) -> Value {
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                if let Ok(contents) = tokio::fs::read(path).await
                    && let Ok(state) = serde_json::from_slice(&contents)
                    && predicate(&state)
                {
                    return state;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("fixture state did not settle")
    }

    pub(crate) async fn choose_fixture(
        runtime: &Arc<DesktopRuntime>,
        owner: &AgentPrincipal,
        request_id: &str,
        hwnd: u64,
        mode: DesktopMode,
        allow_screenshot: bool,
    ) -> String {
        let (_, response) = runtime
            .request(
                owner.clone(),
                SessionRequest {
                    request_id: request_id.into(),
                    purpose: "Disposable WPF fixture".into(),
                },
            )
            .unwrap();
        let id = response["session_id"].as_str().unwrap().to_owned();
        runtime.choices(&id).await.unwrap();
        let choice = {
            let state = runtime.state.lock().unwrap();
            let picker = state.current.as_ref().unwrap().picker.as_ref().unwrap();
            picker
                .windows
                .iter()
                .find(|(_, window)| window.id == format!("w-{hwnd}"))
                .expect("fixture window is missing from local picker")
                .0
                .clone()
        };
        assert_eq!(
            runtime.approve(&id, &choice, mode, allow_screenshot, false),
            Err(DesktopError::WINDOW_CHANGED),
            "approval requires a locally selected window instance"
        );
        runtime.select_window(&id, &choice).unwrap();
        runtime
            .approve(&id, &choice, mode, allow_screenshot, false)
            .unwrap();
        id
    }

    pub(crate) fn launch_fixture(state_path: &std::path::Path, popup_mode: &str) -> Child {
        let fixture =
            std::env::var_os("MUSELINK_DESKTOP_FIXTURE").expect("set the WPF fixture path");
        Command::new("powershell.exe")
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-STA", "-File"])
            .arg(fixture)
            .arg("-StatePath")
            .arg(state_path)
            .args(["-PopupMode", popup_mode])
            .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
            .kill_on_drop(true)
            .spawn()
            .unwrap()
    }

    #[tokio::test]
    #[ignore = "requires interactive Windows, pinned drivers and a disposable WPF fixture"]
    async fn windows_live_read_only_route_boundaries() {
        let harness = Harness::new();
        let runtime = &harness.runtime;
        let principal = harness.issue("Read-only route boundaries");
        let path = harness.home.path().join("state.json");
        let mut worker = launch_fixture(&path, "owned");
        let ready = wait_fixture(&path, |s| s["generation"] == 1).await;
        let hwnd = ready["target"]["handle"].as_u64().unwrap();
        let cover = ready["cover"]["handle"].as_u64().unwrap();
        let id = choose_fixture(
            runtime,
            &principal,
            "cached",
            hwnd,
            DesktopMode::Control,
            false,
        )
        .await;
        let first = runtime.observe(&id, &principal).await.unwrap();
        let reference = node(&first["tree"], "button", "Export fixture").unwrap()["reference"]
            .as_str()
            .unwrap();
        runtime
            .state
            .lock()
            .unwrap()
            .current_mut(&id)
            .unwrap()
            .primary_retry_at = Some(Instant::now() + PRIMARY_RETRY_INTERVAL);
        let fallback = runtime.observe(&id, &principal).await.unwrap();
        assert_eq!(fallback["read_only"], true);
        assert!(
            runtime
                .state
                .lock()
                .unwrap()
                .current_mut(&id)
                .unwrap()
                .refs
                .is_empty()
        );
        let request = serde_json::from_value(
            json!({"request_id":"old-ref", "reference":reference,"operation":"click"}),
        )
        .unwrap();
        assert_eq!(
            runtime.request_action(&id, &principal, request),
            Err(DesktopError(409, "reference_stale_or_action_unavailable"))
        );
        // Expiry permits a healthy primary to restore actionable references.
        runtime
            .state
            .lock()
            .unwrap()
            .current_mut(&id)
            .unwrap()
            .primary_retry_at = Some(Instant::now());
        let recovered = runtime.observe(&id, &principal).await.unwrap();
        assert_ne!(recovered["read_only"], true);
        assert!(
            node(&recovered["tree"], "button", "Export fixture").unwrap()["reference"].is_string()
        );
        // Ending a session discards its routing hint along with its references.
        runtime
            .state
            .lock()
            .unwrap()
            .current_mut(&id)
            .unwrap()
            .primary_retry_at = Some(Instant::now() + PRIMARY_RETRY_INTERVAL);
        runtime.end(&id, None).unwrap();
        assert_eq!(
            runtime.observe(&id, &principal).await,
            Err(DesktopError::INACTIVE)
        );
        let next = choose_fixture(
            runtime,
            &principal,
            "new-session",
            hwnd,
            DesktopMode::Control,
            false,
        )
        .await;
        assert!(
            runtime
                .state
                .lock()
                .unwrap()
                .current_mut(&next)
                .unwrap()
                .primary_retry_at
                .is_none()
        );
        runtime
            .state
            .lock()
            .unwrap()
            .current_mut(&next)
            .unwrap()
            .primary_retry_at = Some(Instant::now() + PRIMARY_RETRY_INTERVAL);
        std::fs::write(path.with_extension("json.recreate"), "").unwrap();
        wait_fixture(&path, |s| s["generation"] == 2).await;
        assert_eq!(
            runtime.observe(&next, &principal).await,
            Err(DesktopError::INACTIVE)
        );
        assert_eq!(
            runtime.status(&next, &principal).unwrap()["status"],
            "window_changed"
        );
        assert!(!path.with_extension(format!("json.{hwnd}.export")).exists());
        assert!(!path.with_extension(format!("json.{cover}.export")).exists());
        worker.kill().await.unwrap();
    }

    #[tokio::test]
    #[ignore = "requires the Windows interactive desktop, pinned engine and an explicit disposable fixture"]
    async fn windows_live_single_window_fixture() {
        let harness = Harness::new();
        let runtime = &harness.runtime;
        let owner = harness.issue("desktop only");
        let state_path = harness.home.path().join("fixture.json");
        let mut worker = launch_fixture(&state_path, "owned");
        let fixture = wait_fixture(&state_path, |state| state["generation"] == 1).await;
        let hwnd = fixture["target"]["handle"].as_u64().unwrap();

        let view = choose_fixture(runtime, &owner, "view", hwnd, DesktopMode::View, false).await;
        assert_eq!(
            runtime.screenshot(&view, &owner).await.err(),
            Some(DesktopError::SCREENSHOT_NOT_GRANTED)
        );
        let observation = runtime.observe(&view, &owner).await.unwrap();
        assert!(
            node(&observation["tree"], "textfield", "Fixture input").unwrap()["reference"]
                .is_null()
        );
        let forbidden = ActionRequest {
            request_id: "view-write".into(),
            reference: "fake".into(),
            operation: Operation::Click,
            value: None,
        };
        assert_eq!(
            runtime.action(view.clone(), owner.clone(), forbidden).await,
            Err(DesktopError(403, "session_is_view_only"))
        );
        runtime.end(&view, None).unwrap();

        let control =
            choose_fixture(runtime, &owner, "control", hwnd, DesktopMode::Control, true).await;
        for (index, (role, name, operation, value)) in [
            (
                "textfield",
                "Fixture input",
                Operation::SetValue,
                Some("muse-qa-value"),
            ),
            ("group", "First row", Operation::Check, None),
            ("button", "Show choices", Operation::Click, None),
            ("button", "Select option", Operation::Click, None),
            ("button", "Submit fixture", Operation::Click, None),
        ]
        .into_iter()
        .enumerate()
        {
            let observation = runtime.observe(&control, &owner).await.unwrap();
            let found = node(&observation["tree"], role, name)
                .or_else(|| {
                    observation["popovers"]
                        .as_array()?
                        .iter()
                        .find_map(|tree| node(tree, role, name))
                })
                .unwrap_or_else(|| panic!("missing fixture control {name}"));
            let found = if name == "First row" {
                node(found, "checkbox", "Include").unwrap()
            } else {
                found
            };
            if index == 0 {
                // Capturing a frame does not replace the current UIA references.
                let png = runtime.screenshot(&control, &owner).await.unwrap();
                assert_eq!(&png.png[..8], b"\x89PNG\r\n\x1a\n");
            }
            let reference = found["reference"]
                .as_str()
                .unwrap_or_else(|| panic!("missing actionable {name} {found}"));
            let request_id = format!("step-{index}");
            let action = || ActionRequest {
                request_id: request_id.clone(),
                reference: reference.into(),
                operation,
                value: value.map(str::to_owned),
            };
            let (_, response) = runtime
                .action(control.clone(), owner.clone(), action())
                .await
                .unwrap();
            let actual = response["disposition"]["delivery"].as_str().unwrap();
            assert!(actual.starts_with("delivered_"), "{name}: {response}");
            let (_, replay) = runtime
                .action(control.clone(), owner.clone(), action())
                .await
                .unwrap();
            assert_eq!(replay["replayed"], true);
            assert_eq!(replay["disposition"], response["disposition"]);
            let mut conflict = action();
            conflict.reference = "different".into();
            assert_eq!(
                runtime
                    .action(control.clone(), owner.clone(), conflict)
                    .await,
                Err(DesktopError(409, "request_id_conflict"))
            );
        }
        let final_state =
            wait_fixture(&state_path, |state| state["target"]["submissions"] == 1).await;
        assert_eq!(final_state["cover"]["submissions"], 0);
        assert_eq!(final_state["cover"]["inputSet"], false);
        let audit = std::fs::read_to_string(harness.home.path().join("audit.log")).unwrap();
        assert!(audit.contains("approved_control"));
        assert!(!audit.contains("muse-qa-value"));

        let observation = runtime.observe(&control, &owner).await.unwrap();
        let replace = node(&observation["tree"], "button", "Recreate fixture window").unwrap();
        let old_reference = replace["reference"].as_str().unwrap().to_owned();
        runtime
            .action(
                control.clone(),
                owner.clone(),
                ActionRequest {
                    request_id: "replace-window".into(),
                    reference: old_reference.clone(),
                    operation: Operation::Click,
                    value: None,
                },
            )
            .await
            .unwrap();
        let replacement = wait_fixture(&state_path, |state| state["generation"] == 2).await;
        assert_eq!(
            runtime.status(&control, &owner).unwrap()["status"],
            "window_changed"
        );
        let replacement = choose_fixture(
            runtime,
            &owner,
            "replacement",
            replacement["target"]["handle"].as_u64().unwrap(),
            DesktopMode::Control,
            true,
        )
        .await;
        assert_eq!(
            runtime
                .action(
                    replacement.clone(),
                    owner.clone(),
                    ActionRequest {
                        request_id: "stale-action".into(),
                        reference: old_reference,
                        operation: Operation::Click,
                        value: None,
                    }
                )
                .await,
            Err(DesktopError(409, "reference_stale_or_action_unavailable"))
        );

        let update = AgentTokenUpdate {
            note: "".into(),
            enabled: false,
            scopes: desktop_only(),
            roots: None,
        };
        runtime
            .access
            .update_agent_token(&owner.token_id, update, false)
            .unwrap();
        runtime.reconcile();
        assert_eq!(
            runtime.observe(&replacement, &owner).await,
            Err(DesktopError::FORBIDDEN)
        );
        assert_eq!(
            runtime.screenshot(&replacement, &owner).await.err(),
            Some(DesktopError::FORBIDDEN)
        );
        assert!(runtime.local_state().is_none());
        worker.kill().await.unwrap();
    }

    #[tokio::test]
    #[ignore = "requires the Windows interactive desktop, pinned engine and an explicit disposable fixture"]
    async fn windows_live_unowned_popup_and_inactive_desktop() {
        use windows_sys::Win32::System::StationsAndDesktops::{
            CloseDesktop, CreateDesktopW, DESKTOP_CREATEWINDOW, DESKTOP_READOBJECTS,
            GetThreadDesktop, SetThreadDesktop,
        };
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GW_OWNER, GetWindow};

        let harness = Harness::new();
        let runtime = &harness.runtime;
        let owner = harness.issue("desktop only");
        let state_path = harness.home.path().join("fixture.json");
        let mut worker = launch_fixture(&state_path, "wpf");
        let fixture = wait_fixture(&state_path, |state| state["generation"] == 1).await;
        let hwnd = fixture["target"]["handle"].as_u64().unwrap();
        let id = choose_fixture(runtime, &owner, "wpf", hwnd, DesktopMode::Control, true).await;
        let observation = runtime.observe(&id, &owner).await.unwrap();
        let opener = node(&observation["tree"], "button", "Show choices").unwrap()["reference"]
            .as_str()
            .unwrap()
            .to_owned();
        let click = |request_id: &str, reference: String| ActionRequest {
            request_id: request_id.into(),
            reference,
            operation: Operation::Click,
            value: None,
        };
        let (_, receipt) = runtime
            .action(id.clone(), owner.clone(), click("open", opener))
            .await
            .unwrap();
        assert!(
            receipt["disposition"]["delivery"]
                .as_str()
                .unwrap()
                .starts_with("delivered_")
        );
        let fixture = wait_fixture(&state_path, |state| state["target"]["popupOpen"] == true).await;
        let popup = fixture["target"]["popupHandle"].as_u64().unwrap();
        assert_ne!(popup, 0);
        assert_ne!(unsafe { GetWindow(popup as _, GW_OWNER) } as u64, hwnd);
        let observation = runtime.observe(&id, &owner).await.unwrap();
        assert_eq!(observation["popovers"], json!([]));
        assert!(node(&observation["tree"], "button", "Select option").is_none());
        assert_eq!(
            runtime
                .action(
                    id.clone(),
                    owner.clone(),
                    click("unowned", format!("w-{popup}"))
                )
                .await,
            Err(DesktopError(409, "reference_stale_or_action_unavailable"))
        );
        let old_ref = node(&observation["tree"], "button", "Show choices").unwrap()["reference"]
            .as_str()
            .unwrap()
            .to_owned();

        // Exercise the watcher using a thread on a real, non-input Windows
        // desktop. No call switches the interactive user's desktop.
        let cancelled = runtime
            .state
            .lock()
            .unwrap()
            .current
            .as_ref()
            .unwrap()
            .cancelled
            .subscribe();
        let test_runtime = runtime.clone();
        std::thread::spawn(move || {
            let name: Vec<u16> = format!("MuseLink-QA-{}", token::generate())
                .encode_utf16()
                .chain([0])
                .collect();
            let original = unsafe { GetThreadDesktop(GetCurrentThreadId()) };
            let desktop = unsafe {
                CreateDesktopW(
                    name.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS,
                    std::ptr::null(),
                )
            };
            assert!(!desktop.is_null(), "{}", std::io::Error::last_os_error());
            assert_ne!(unsafe { SetThreadDesktop(desktop) }, 0);
            assert!(!on_input_desktop());
            tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .unwrap()
                .block_on(async {
                    let mut stopped = cancelled.clone();
                    test_runtime.watch_desktop(cancelled);
                    tokio::time::timeout(Duration::from_secs(2), stopped.wait_for(|value| *value))
                        .await
                        .unwrap()
                        .unwrap();
                });
            assert_ne!(unsafe { SetThreadDesktop(original) }, 0);
            assert_ne!(unsafe { CloseDesktop(desktop) }, 0);
        })
        .join()
        .unwrap();

        assert!(on_input_desktop());
        assert_eq!(
            runtime.status(&id, &owner).unwrap()["status"],
            "desktop_not_interactive"
        );
        assert!(runtime.local_state().is_none());
        assert_eq!(
            runtime.observe(&id, &owner).await,
            Err(DesktopError::INACTIVE)
        );
        assert_eq!(
            runtime.screenshot(&id, &owner).await.err(),
            Some(DesktopError::INACTIVE)
        );
        assert_eq!(
            runtime
                .action(id, owner, click("after-switch", old_ref))
                .await,
            Err(DesktopError::INACTIVE)
        );
        let state: Value = serde_json::from_slice(&std::fs::read(&state_path).unwrap()).unwrap();
        assert_eq!(state["target"]["option"], false);
        assert_eq!(state["cover"]["option"], false);
        worker.kill().await.unwrap();
    }
}
