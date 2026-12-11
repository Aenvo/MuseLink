//! Single-use approvals for semantic writes within a locally selected window.
use super::*;

const APPROVAL_TTL: Duration = Duration::from_secs(60);
const EXECUTE_TTL: Duration = Duration::from_secs(30);
const MISSING: DesktopError = DesktopError(404, "desktop_action_not_found");
const STALE: DesktopError = DesktopError(409, "reference_stale_or_action_unavailable");
const UNVERIFIED: DesktopError = DesktopError(409, "desktop_action_needs_verification");

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SemanticRequest {
    request_id: String,
    reference: String,
    operation: Operation,
    value: Option<String>,
    expected_text: Option<String>,
}

#[derive(Clone, Serialize)]
pub(crate) struct ActionApproval {
    pub id: String,
    pub requester: String,
    pub token_hint: String,
    pub application: String,
    pub window_title: String,
    pub window_handle: String,
    pub process_id: u32,
    pub control: String,
    pub role: String,
    operation: Operation,
    pub value_preview: Option<String>,
    pub expected_text: Option<String>,
    pub remaining_seconds: u64,
}

struct Proposal {
    reference: String,
    operation: Operation,
    value: Option<String>,
    expected_text: Option<String>,
}

impl Proposal {
    fn control_state_confirmed(&self, reply: &Value) -> bool {
        if reply["ok"] != true || reply["data"]["disposition"]["delivery"] != "delivered_verified" {
            return false;
        }
        let data = &reply["data"];
        let scope = &data["details"]["verification_scope"];
        let role = &data["post_state"]["role"];
        if data["action"] != self.operation.cli() {
            return false;
        }
        // The engine proves the requested element postcondition before reporting
        // these scopes. It can omit sensitive values from the returned state.
        match self.operation {
            Operation::Click => false,
            Operation::SetValue => scope == "element_value" && role == "textfield",
            Operation::Check | Operation::Uncheck => scope == "element_state" && role == "checkbox",
        }
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Pending,
    Approved,
    Running { started: bool },
    Verifying(Receipt),
    Closed(&'static str),
    Complete(Receipt),
}

struct Entry {
    id: String,
    request_id: String,
    fingerprint: [u8; 32],
    phase: Phase,
    until: Instant,
    proposal: Option<Proposal>,
    expected_text: Option<String>,
    verified: Option<&'static str>,
    reason: Option<&'static str>,
}

impl Entry {
    fn blocks_writes(&self) -> bool {
        match self.phase {
            Phase::Pending | Phase::Approved | Phase::Running { .. } | Phase::Verifying(_) => true,
            Phase::Complete(receipt) => receipt.retry == "unsafe" && self.verified.is_none(),
            Phase::Closed(_) => false,
        }
    }

    fn response(&self, replayed: bool) -> (u16, Value) {
        let (code, status, receipt) = match self.phase {
            Phase::Pending => (202, "awaiting_approval", None),
            Phase::Approved => (200, "approved", None),
            Phase::Closed(reason) => (200, reason, Some(Receipt::NOT_DELIVERED)),
            Phase::Running { .. } | Phase::Verifying(_) => (202, "running", Some(Receipt::RUNNING)),
            Phase::Complete(receipt) => (200, "complete", Some(receipt)),
        };
        (
            code,
            json!({
                "request_id": self.request_id,
                "approval_id": self.id,
                "status": status,
                "remaining_seconds": if receipt.is_none() { seconds_left(self.until) } else { 0 },
                "disposition": receipt,
                "verification": self.verified,
                "reason": self.reason,
                "replayed": replayed,
            }),
        )
    }
}

#[derive(Default)]
pub(super) struct Actions {
    entries: Vec<Entry>,
    visible_text: HashMap<String, usize>,
}

impl Actions {
    #[cfg(all(test, windows, target_arch = "x86_64"))]
    pub(super) fn expire_for_test(&mut self) {
        self.entries.last_mut().unwrap().until = Instant::now();
    }

    pub(super) fn record_observation(&mut self, tree: &Value) {
        self.visible_text.clear();
        collect_text(tree, &mut self.visible_text);
    }

    fn get(&mut self, id: &str) -> DesktopResult<&mut Entry> {
        self.entries
            .iter_mut()
            .find(|entry| entry.id == id)
            .ok_or(MISSING)
    }

    pub(super) fn pending(&self, session: &Session) -> Option<ActionApproval> {
        let entry = self.entries.last()?;
        if !matches!(entry.phase, Phase::Pending) {
            return None;
        }
        let proposal = entry.proposal.as_ref()?;
        let reference = session.refs.get(&proposal.reference)?;
        let active = session.active.as_ref()?;
        if !reference.target.is_live() || !active.target.is_live() {
            return None;
        }
        let window = &active.target.window;
        Some(ActionApproval {
            id: entry.id.clone(),
            requester: session.principal.display_label(),
            token_hint: session.principal.token_hint.clone(),
            application: window.app_name.clone(),
            window_title: active.target.current_title(),
            window_handle: window.id.clone(),
            process_id: window.pid,
            control: reference.name.escape_debug().to_string(),
            role: reference.role.clone(),
            operation: proposal.operation,
            value_preview: proposal
                .value
                .as_ref()
                .map(|value| format!("\"{}\"", value.escape_debug())),
            expected_text: proposal.expected_text.clone(),
            remaining_seconds: seconds_left(entry.until),
        })
    }
}

fn collect_text(node: &Value, seen: &mut HashMap<String, usize>) {
    if node["role"] == "statictext"
        && !node["states"]
            .as_array()
            .is_some_and(|states| states.iter().any(|s| s == "offscreen"))
        && let Some(name) = node["name"].as_str()
    {
        *seen.entry(name.to_owned()).or_default() += 1;
    }
    for child in node["children"].as_array().into_iter().flatten() {
        collect_text(child, seen);
    }
}

impl DesktopRuntime {
    pub(crate) fn pending_action(&self) -> Option<ActionApproval> {
        let _access = self.access.legacy_requests.read().unwrap();
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        let session = state.current.as_ref()?;
        session.actions.pending(session)
    }

    pub(crate) fn request_action(
        &self,
        id: &str,
        principal: &AgentPrincipal,
        request: SemanticRequest,
    ) -> DesktopResult<(u16, Value)> {
        if !valid_id(&request.request_id)
            || !valid_id(&request.reference)
            || request.value.is_some() != (request.operation == Operation::SetValue)
            || request
                .value
                .as_ref()
                .is_some_and(|value| value.chars().count() > 512 || value.contains('\0'))
            || request.expected_text.as_ref().is_some_and(|value| {
                value.is_empty()
                    || value.chars().count() > 160
                    || value.chars().any(char::is_control)
            })
        {
            return Err(DesktopError::INVALID);
        }
        let fingerprint: [u8; 32] =
            Sha256::digest(serde_json::to_vec(&request).map_err(|_| DesktopError::INVALID)?).into();
        let _access = self.access.legacy_requests.read().unwrap();
        self.check_grant(principal)?;
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        let session = state.owned_mut(id, principal)?;
        if let Some(entry) = session
            .actions
            .entries
            .iter()
            .find(|entry| entry.request_id == request.request_id)
        {
            return if entry.fingerprint == fingerprint {
                Ok(entry.response(true))
            } else {
                Err(DesktopError(409, "request_id_conflict"))
            };
        }
        self.require_input_desktop(&mut state)?;
        let session = state.current_mut(id)?;
        let active = session.active.as_ref().ok_or(DesktopError::INACTIVE)?;
        if active.mode != DesktopMode::Control {
            return Err(DesktopError(403, "session_is_view_only"));
        }
        if let Some(entry) = session
            .actions
            .entries
            .last()
            .filter(|entry| entry.blocks_writes())
        {
            return Err(if matches!(entry.phase, Phase::Complete(_)) {
                UNVERIFIED
            } else {
                DesktopError(409, "desktop_action_pending")
            });
        }
        if session.actions.entries.len() >= MAX_RECEIPTS {
            return Err(DesktopError(429, "session_action_limit"));
        }
        if request
            .expected_text
            .as_ref()
            .is_some_and(|text| session.actions.visible_text.contains_key(text))
        {
            return Err(DesktopError(409, "expected_text_already_present"));
        }
        session
            .refs
            .get(&request.reference)
            .filter(|reference| {
                reference.target.is_live() && reference.operations.contains(&request.operation)
            })
            .ok_or(STALE)?;
        let approval_id = token::generate();
        let entry = Entry {
            id: approval_id.clone(),
            request_id: request.request_id,
            fingerprint,
            phase: Phase::Pending,
            until: (Instant::now() + APPROVAL_TTL).min(session.until),
            proposal: Some(Proposal {
                reference: request.reference,
                operation: request.operation,
                value: request.value,
                expected_text: request.expected_text,
            }),
            expected_text: None,
            verified: None,
            reason: None,
        };
        let response = entry.response(false);
        session.actions.entries.push(entry);
        self.action_audit(
            session,
            &approval_id,
            request.operation.cli(),
            "awaiting_approval",
            "muse",
            202,
        );
        self.signal_change();
        Ok(response)
    }

    pub(crate) fn action_status(
        &self,
        id: &str,
        principal: &AgentPrincipal,
        approval_id: &str,
    ) -> DesktopResult<(u16, Value)> {
        let _access = self.access.legacy_requests.read().unwrap();
        self.check_grant(principal)?;
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        Ok(state
            .owned_mut(id, principal)?
            .actions
            .get(approval_id)?
            .response(true))
    }

    pub(crate) async fn decide_action(
        &self,
        approval_id: &str,
        allow: bool,
        actor: &str,
        authorized: impl Fn() -> bool + Send,
    ) -> DesktopResult<()> {
        let _permit = self
            .engine_job
            .try_acquire()
            .map_err(|_| DesktopError::BUSY)?;
        let (id, active, reference, cancelled) = {
            let _access = self.access.legacy_requests.read().unwrap();
            let mut state = self.state.lock().unwrap();
            self.prune(&mut state);
            self.require_input_desktop(&mut state)?;
            if !authorized() {
                return Err(DesktopError(401, "approval_device_inactive"));
            }
            let session = state.current.as_mut().ok_or(MISSING)?;
            let entry = session.actions.get(approval_id)?;
            if !matches!(entry.phase, Phase::Pending) {
                return Err(DesktopError(409, "desktop_action_not_pending"));
            }
            if !allow {
                self.close_action(session, "denied", actor);
                return Ok(());
            }
            let proposal = entry.proposal.as_ref().ok_or(MISSING)?;
            let reference = session
                .refs
                .get(&proposal.reference)
                .cloned()
                .ok_or(STALE)?;
            let active = session.active.clone().ok_or(DesktopError::INACTIVE)?;
            (
                session.id.clone(),
                active,
                reference,
                session.cancelled.subscribe(),
            )
        };
        let valid = self
            .check_reference(&id, &active, &reference, cancelled)
            .await;
        let _access = self.access.legacy_requests.read().unwrap();
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        self.require_input_desktop(&mut state)?;
        if !authorized() {
            return Err(DesktopError(401, "approval_device_inactive"));
        }
        let session = state.current_mut(&id)?;
        let entry = session.actions.get(approval_id)?;
        if !matches!(entry.phase, Phase::Pending) {
            return Err(DesktopError(409, "desktop_action_not_pending"));
        }
        if let Err(error) = valid {
            self.close_action(session, "target_changed", actor);
            return Err(error);
        }
        if !reference.target.is_live() || !active.target.is_live() {
            self.close_action(session, "target_changed", actor);
            return Err(STALE);
        }
        entry.phase = Phase::Approved;
        entry.until = (Instant::now() + EXECUTE_TTL).min(session.until);
        self.action_audit(session, approval_id, "decision", "approved", actor, 200);
        self.signal_change();
        Ok(())
    }

    pub(crate) async fn execute_action(
        self: &Arc<Self>,
        id: String,
        principal: AgentPrincipal,
        approval_id: String,
    ) -> DesktopResult<(u16, Value)> {
        let (active, reference, proposal, cancelled, permit) = {
            let _access = self.access.legacy_requests.read().unwrap();
            self.check_grant(&principal)?;
            let mut state = self.state.lock().unwrap();
            self.prune(&mut state);
            let entry = state
                .owned_mut(&id, &principal)?
                .actions
                .get(&approval_id)?;
            if !matches!(entry.phase, Phase::Approved) {
                return Ok(entry.response(true));
            }
            self.require_input_desktop(&mut state)?;
            let session = state.current_mut(&id)?;
            let active = session.active.clone().ok_or(DesktopError::INACTIVE)?;
            let entry = session.actions.get(&approval_id)?;
            let pending = entry.proposal.as_ref().ok_or(MISSING)?;
            let reference = session.refs.get(&pending.reference).cloned().ok_or(STALE)?;
            let permit = self
                .engine_job
                .clone()
                .try_acquire_owned()
                .map_err(|_| DesktopError::BUSY)?;
            let proposal = entry.proposal.take().ok_or(MISSING)?;
            entry.phase = Phase::Running { started: false };
            self.signal_change();
            #[cfg(test)]
            {
                session.input_frame = None;
            }
            (
                active,
                reference,
                proposal,
                session.cancelled.subscribe(),
                permit,
            )
        };
        // The caller may disconnect after the reservation. The reservation and
        // its final receipt remain owned by the server.
        let runtime = self.clone();
        tokio::spawn(async move {
            let mut permit = Some(permit);
            #[cfg(all(test, windows, target_arch = "x86_64"))]
            {
                let fixture = runtime.fixture.lock().unwrap().clone();
                if let Some(fixture) = fixture {
                    fixture.before_dispatch().await;
                }
            }
            let mut started = false;
            let mut verified_control = false;
            let mut refusal = None;
            let preflight = async {
                if let Some(text) = &proposal.expected_text {
                    // Compare against a fresh complete snapshot of the pinned window.
                    // A marker that appeared while approval was pending is not evidence.
                    let before = runtime
                        .snapshot(&id, &active, &active.target, "window", cancelled.clone())
                        .await?;
                    let mut seen = HashMap::new();
                    collect_text(&before["tree"], &mut seen);
                    if seen.contains_key(text) {
                        return Err(DesktopError(409, "expected_text_already_present"));
                    }
                }
                runtime
                    .check_reference(&id, &active, &reference, cancelled.clone())
                    .await
            }
            .await;
            let receipt = if preflight.is_ok() {
                let mut args = vec![
                    proposal.operation.cli(),
                    &reference.engine_ref,
                    "--timeout-ms",
                    "5000",
                ];
                if proposal.value.is_some() {
                    args.push("--stdin");
                }
                let result = active
                    .engine
                    .run(
                        &args,
                        proposal.value.as_deref(),
                        cancelled.clone(),
                        |command| match runtime.launch_action(
                            &id,
                            &approval_id,
                            &reference.target,
                            command,
                        ) {
                            Ok(child) => {
                                started = true;
                                Ok(child)
                            }
                            Err(error) => {
                                if error == DesktopError::INTERRUPTED {
                                    started = true;
                                }
                                refusal = Some(error.1);
                                Err(error)
                            }
                        },
                    )
                    .await;
                if started {
                    verified_control = result
                        .as_ref()
                        .is_ok_and(|reply| proposal.control_state_confirmed(reply));
                    Receipt::from_engine(result)
                } else {
                    Receipt::NOT_DELIVERED
                }
            } else {
                refusal = preflight.err().map(|error| error.1);
                Receipt::NOT_DELIVERED
            };

            let run_readback = started && receipt.retry == "unsafe";
            if !run_readback {
                drop(active);
                permit.take();
                let _access = runtime.access.legacy_requests.read().unwrap();
                let mut state = runtime.state.lock().unwrap();
                runtime.prune(&mut state);
                let session = state.owned_mut(&id, &principal)?;
                let entry = session.actions.get(&approval_id)?;
                if !matches!(entry.phase, Phase::Running { .. }) {
                    return Ok(entry.response(true));
                }
                entry.phase = Phase::Complete(receipt);
                entry.reason = refusal;
                let response = entry.response(false);
                runtime.action_audit(
                    session,
                    &approval_id,
                    "receipt",
                    receipt.delivery,
                    "muse",
                    200,
                );
                if let Some(reason) = refusal {
                    runtime.action_audit(session, &approval_id, "dispatch", reason, "system", 409);
                }
                runtime.signal_change();
                return Ok(response);
            }

            {
                let _access = runtime.access.legacy_requests.read().unwrap();
                let mut state = runtime.state.lock().unwrap();
                runtime.prune(&mut state);
                let session = state.owned_mut(&id, &principal)?;
                let entry = session.actions.get(&approval_id)?;
                if !matches!(entry.phase, Phase::Running { .. }) {
                    drop(active);
                    permit.take();
                    return Ok(entry.response(true));
                }
                // Keep status as `running` while post-action readback holds the
                // engine semaphore so long-pollers receive verified receipts and
                // do not race `computer_use_busy` on the next call.
                entry.phase = Phase::Verifying(receipt);
                entry.reason = refusal;
                entry.expected_text = proposal.expected_text;
                if verified_control && entry.expected_text.is_none() {
                    entry.verified = Some("control_state_confirmed");
                }
                let verified = entry.verified;
                runtime.action_audit(
                    session,
                    &approval_id,
                    "receipt",
                    receipt.delivery,
                    "muse",
                    200,
                );
                if let Some(reason) = refusal {
                    runtime.action_audit(session, &approval_id, "dispatch", reason, "system", 409);
                }
                if let Some(verified) = verified {
                    runtime.action_audit(session, &approval_id, "verify", verified, "system", 200);
                }
            }
            let _ = runtime
                .capture_audited(&id, &principal, &active, cancelled, "action_readback")
                .await;
            // Drop `active` (its `Arc<Engine>` file lock) and the engine semaphore
            // before publishing `complete` so callers woken by `signal_change()`
            // can immediately observe without 409 busy and `release_drivers()`
            // observes dropped handles as soon as the semaphore frees.
            drop(active);
            permit.take();
            let _access = runtime.access.legacy_requests.read().unwrap();
            let mut state = runtime.state.lock().unwrap();
            runtime.prune(&mut state);
            let session = state.owned_mut(&id, &principal)?;
            let entry = session.actions.get(&approval_id)?;
            if let Phase::Verifying(done) = entry.phase {
                entry.phase = Phase::Complete(done);
                runtime.signal_change();
            }
            Ok(entry.response(false))
        })
        .await
        .map_err(|_| DesktopError::INTERRUPTED)?
    }

    async fn check_reference(
        &self,
        id: &str,
        active: &Active,
        reference: &Reference,
        cancelled: watch::Receiver<bool>,
    ) -> DesktopResult<()> {
        if !active.target.is_live() || !reference.target.is_live() {
            return Err(STALE);
        }
        // These are read-only checks. Reuse one adapter/process while keeping
        // the actual mutation behind launch_action's single-use reservation.
        let checks = json!([
            {"command":"get", "args":{"ref_id":reference.engine_ref,"property":"title"}},
            {"command":"is", "args":{"ref_id":reference.engine_ref,"property":"enabled"}}
        ])
        .to_string();
        let reply = active
            .engine
            .run(
                &["batch", &checks, "--stop-on-error", "--timeout-ms", "6500"],
                None,
                cancelled,
                |command| self.launch(id, Some(&reference.target), command),
            )
            .await?;
        if reference_confirmed(&reply, &reference.name) {
            Ok(())
        } else {
            Err(STALE)
        }
    }

    fn launch_action(
        &self,
        id: &str,
        approval_id: &str,
        target: &WindowPin,
        command: &mut Command,
    ) -> DesktopResult<engine::DriverChild> {
        let _access = self.access.legacy_requests.read().unwrap();
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        self.require_input_desktop(&mut state)?;
        let session = state.current_mut(id)?;
        let active = session.active.as_ref().ok_or(DesktopError::INACTIVE)?;
        if !target.is_live() || !active.target.is_live() {
            return Err(STALE);
        }
        let entry = session.actions.get(approval_id)?;
        if !matches!(entry.phase, Phase::Running { started: false }) {
            return Err(DesktopError::INACTIVE);
        }
        engine::spawn_owned_with(command, || {
            session
                .actions
                .get(approval_id)
                .expect("validated reservation")
                .phase = Phase::Running { started: true };
            session.refs.clear();
            self.action_audit(session, approval_id, "dispatch", "started", "muse", 202);
        })
    }

    pub(super) fn close_action(&self, session: &mut Session, reason: &'static str, actor: &str) {
        let Some(entry) = session.actions.entries.last_mut() else {
            return;
        };
        let (event, disposition) = match entry.phase {
            Phase::Pending | Phase::Approved => {
                entry.phase = Phase::Closed(reason);
                ("decision", Receipt::NOT_DELIVERED.delivery)
            }
            Phase::Running { started } => {
                let receipt = if started {
                    Receipt::UNCERTAIN
                } else {
                    Receipt::NOT_DELIVERED
                };
                entry.phase = Phase::Complete(receipt);
                ("receipt", receipt.delivery)
            }
            Phase::Verifying(receipt) => {
                // Dispatch receipt was already recorded; finalize without
                // downgrading known delivery or duplicating the receipt audit.
                entry.phase = Phase::Complete(receipt);
                entry.proposal = None;
                self.signal_change();
                return;
            }
            _ => return,
        };
        entry.reason = Some(reason);
        entry.proposal = None;
        let approval_id = entry.id.clone();
        self.action_audit(session, &approval_id, event, reason, actor, 200);
        if reason != disposition {
            self.action_audit(
                session,
                &approval_id,
                "disposition",
                disposition,
                actor,
                200,
            );
        }
        self.signal_change();
    }

    pub(super) fn prune_action(&self, session: &mut Session, now: Instant) {
        let Some(entry) = session.actions.entries.last() else {
            return;
        };
        if (matches!(
            entry.phase,
            Phase::Pending | Phase::Approved | Phase::Running { started: false }
        )) && entry.until <= now
        {
            self.close_action(session, "expired", "system");
        } else if entry.proposal.as_ref().is_some_and(|proposal| {
            !session
                .refs
                .get(&proposal.reference)
                .is_some_and(|reference| reference.target.is_live())
        }) {
            self.close_action(session, "target_changed", "system");
        }
    }

    pub(super) fn clear_action_evidence(
        &self,
        session: &mut Session,
        reason: &'static str,
        actor: &str,
    ) {
        session.actions.visible_text.clear();
        let Some(entry) = session.actions.entries.last_mut() else {
            return;
        };
        entry.expected_text = None;
        if matches!(entry.phase, Phase::Complete(receipt) if receipt.retry == "unsafe")
            && entry.verified.is_none()
            && entry.reason.is_none()
        {
            let approval_id = entry.id.clone();
            self.action_audit(session, &approval_id, "verify", reason, actor, 409);
        }
    }

    pub(super) fn verify_action(&self, session: &mut Session) {
        let Some(entry) = session.actions.entries.last_mut() else {
            return;
        };
        let (receipt, completed) = match entry.phase {
            Phase::Verifying(receipt) => (receipt, false),
            Phase::Complete(receipt) => (receipt, true),
            _ => return,
        };
        if receipt.retry == "unsafe"
            && entry.verified.is_none()
            && entry
                .expected_text
                .as_ref()
                .is_some_and(|text| session.actions.visible_text.get(text) == Some(&1))
        {
            entry.verified = Some("expected_text_observed");
            entry.expected_text = None;
            let approval_id = entry.id.clone();
            self.action_audit(
                session,
                &approval_id,
                "verify",
                "expected_text_observed",
                "system",
                200,
            );
            if completed {
                self.signal_change();
            }
        }
    }

    fn action_audit(
        &self,
        session: &Session,
        approval_id: &str,
        event: &str,
        status: &str,
        actor: &str,
        code: u16,
    ) {
        self.audit_with_path(
            session,
            event,
            &format!("{}/{approval_id}/{status}", session.id),
            actor,
            code,
        );
    }
}

fn reference_confirmed(reply: &Value, name: &str) -> bool {
    let Some(rows) = reply["data"]["results"].as_array() else {
        return false;
    };
    reply["ok"] == true
        && rows.len() == 2
        && rows[0]["command"] == "get"
        && rows[1]["command"] == "is"
        && rows
            .iter()
            .all(|row| row["ok"] == true && row["execution"] == "completed")
        && rows[0]["data"]["value"].as_str() == Some(name)
        && rows[1]["data"]["result"] == true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_batch_requires_both_completed_checks() {
        let valid = json!({"ok":true,"data":{"results":[
            {"command":"get","execution":"completed","ok":true,"data":{"value":"Export"}},
            {"command":"is","execution":"completed","ok":true,"data":{"result":true}}
        ]}});
        assert!(reference_confirmed(&valid, "Export"));
        assert!(!reference_confirmed(&valid, "Other"));
        for (index, key, value) in [
            (0, "ok", json!(false)),
            (1, "ok", json!(false)),
            (1, "execution", json!("not_started")),
            (1, "command", json!("get")),
        ] {
            let mut invalid = valid.clone();
            invalid["data"]["results"][index][key] = value;
            assert!(!reference_confirmed(&invalid, "Export"));
        }
        let mut invalid = valid.clone();
        invalid["data"]["results"][1]["data"]["result"] = json!(false);
        assert!(!reference_confirmed(&invalid, "Export"));
        invalid["data"]["results"].as_array_mut().unwrap().pop();
        assert!(!reference_confirmed(&invalid, "Export"));
    }
}
