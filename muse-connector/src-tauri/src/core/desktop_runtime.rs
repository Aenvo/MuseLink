//! Approval and execution for a short-lived, single-window Windows session.
mod actions;
#[cfg(all(windows, target_arch = "x86_64"))]
mod cua;
mod engine;
#[cfg(test)]
mod input;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) mod timing;

#[cfg(all(test, windows, target_arch = "x86_64"))]
pub(crate) use tests::windows::{DesktopFixture, choose_fixture, launch_fixture, wait_fixture};

use actions::Actions;
pub(crate) use actions::{ActionApproval, SemanticRequest};

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
#[cfg(test)]
use tokio::process::Child;
use tokio::process::Command;
use tokio::sync::{Semaphore, watch};

use super::access_runtime::AccessRuntime;
use super::agent_tokens::AgentPrincipal;
use super::audit::{Audit, AuditEntry, now_iso};
use super::token;
use engine::{Engine, Window, WindowPin, on_input_desktop};
#[cfg(test)]
use input::{FrameGeometry, WindowInput};

const PENDING_TTL: Duration = Duration::from_secs(120);
const ACTIVE_TTL: Duration = Duration::from_secs(600);
const DESKTOP_CHECK_INTERVAL: Duration = Duration::from_millis(250);
const MAX_RECEIPTS: usize = 100;
const OBSERVATION_TIMEOUT: Duration = Duration::from_secs(12);
#[cfg(all(windows, target_arch = "x86_64"))]
const PRIMARY_RETRY_INTERVAL: Duration = Duration::from_secs(30);
#[cfg(test)]
const INPUT_FRAME_TTL: Duration = Duration::from_secs(45);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DesktopError(pub u16, pub &'static str);
type DesktopResult<T> = Result<T, DesktopError>;

enum SnapshotError {
    NotReady,
    Incomplete,
    Rejected(DesktopError),
}

impl From<DesktopError> for SnapshotError {
    fn from(error: DesktopError) -> Self {
        Self::Rejected(error)
    }
}

fn primary_tree_not_ready(reply: &Value, chromium: bool, window_id: &str) -> bool {
    let error = reply["ok"] == false
        && (reply["error"]["code"] == "TIMEOUT"
            || (chromium
                && reply["error"]["code"] == "ACTION_FAILED"
                && reply["error"]["message"]
                    == "The Chromium tree is still thin after its accessibility build settled"));
    // The pinned engine also preserves a failed whole-window census as its
    // exact error message in identity_unproven_reason (window_capture.rs).
    // Recognize those two explicit readiness/deadline errors, never a partial
    // tree by itself, a different window, or an arbitrary identity failure.
    let data = &reply["data"];
    error
        || (chromium
            && reply["ok"] == true
            && reply["error"].is_null()
            && data["window"]["id"] == window_id
            && data["complete"] == false
            && data["identity_unproven"] == true
            && matches!(
                data["identity_unproven_reason"].as_str(),
                Some(
                    "Operation exceeded its deadline"
                        | "The Chromium tree is still thin after its accessibility build settled"
                )
            ))
}

impl From<SnapshotError> for DesktopError {
    fn from(error: SnapshotError) -> Self {
        match error {
            SnapshotError::NotReady | SnapshotError::Incomplete => {
                Self(409, "window_observation_incomplete")
            }
            SnapshotError::Rejected(error) => error,
        }
    }
}

// Never accept partial data or authorize fallback from it. A first Chromium
// probe may retry the primary once; only the fresh result can restore refs.
async fn recover_initial_probe<F: std::future::Future<Output = Result<Value, SnapshotError>>>(
    initial: bool,
    result: Result<Value, SnapshotError>,
    retry: impl FnOnce() -> F,
) -> Result<Value, SnapshotError> {
    if initial && matches!(result, Err(SnapshotError::Incomplete)) {
        #[cfg(test)]
        eprintln!("DESKTOP_RECOVERY primary_only_after_incomplete_probe");
        retry().await
    } else {
        result
    }
}

impl DesktopError {
    const OBSERVATION_TIMEOUT: Self = Self(504, "window_observation_timeout");
    const UNAVAILABLE: Self = Self(503, "computer_use_engine_unavailable");
    const INTERRUPTED: Self = Self(503, "computer_use_engine_interrupted");
    const NOT_INTERACTIVE: Self = Self(409, "desktop_not_interactive");
    const WINDOW_CHANGED: Self = Self(409, "window_changed");
    const INACTIVE: Self = Self(409, "session_inactive");
    const BUSY: Self = Self(409, "computer_use_busy");
    const MISSING: Self = Self(404, "session_not_found");
    const FORBIDDEN: Self = Self(403, "computer_use_not_granted");
    const INVALID: Self = Self(400, "invalid_computer_use_request");
    const SCREENSHOT_NOT_GRANTED: Self = Self(403, "screenshot_not_granted");
    const SCREENSHOT_UNAVAILABLE: Self = Self(409, "window_screenshot_unavailable");
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DesktopMode {
    View,
    Control,
}

#[derive(Clone, Serialize)]
pub(crate) struct DesktopStateView {
    pub session_id: String,
    pub requester: String,
    pub token_hint: String,
    pub purpose: String,
    pub status: &'static str,
    pub remaining_seconds: u64,
    pub mode: Option<DesktopMode>,
    pub screenshot_allowed: bool,
    pub input_allowed: bool,
    pub window_title: Option<String>,
    pub application: Option<String>,
    pub pending_action: Option<ActionApproval>,
}

#[derive(Clone, Serialize)]
pub(crate) struct DesktopChoice {
    pub id: String,
    pub title: String,
    pub application: String,
    pub process_id: u32,
    pub position: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SessionRequest {
    pub request_id: String,
    pub purpose: String,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Operation {
    Click,
    SetValue,
    Check,
    Uncheck,
}

impl Operation {
    fn cli(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::SetValue => "set-value",
            Self::Check => "check",
            Self::Uncheck => "uncheck",
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg(test)]
pub(crate) struct ActionRequest {
    request_id: String,
    reference: String,
    operation: Operation,
    value: Option<String>,
}

#[derive(Clone, Copy, Serialize)]
struct Receipt {
    delivery: &'static str,
    retry: &'static str,
    effect: &'static str,
}

impl Receipt {
    const NOT_DELIVERED: Self = Self {
        delivery: "not_delivered",
        retry: "safe",
        effect: "unknown",
    };
    const UNCERTAIN: Self = Self {
        delivery: "delivery_uncertain",
        retry: "unsafe",
        effect: "unknown",
    };
    const RUNNING: Self = Self {
        delivery: "in_progress",
        retry: "unsafe",
        effect: "unknown",
    };

    fn from_engine(result: DesktopResult<Value>) -> Self {
        let Ok(result) = result else {
            return Self::UNCERTAIN;
        };
        let payload = &result[if result["ok"] == true {
            "data"
        } else {
            "error"
        }];
        let delivery = payload["disposition"]["delivery"].as_str();
        let effect = match payload["effect"].as_str() {
            Some("observed") => "observed",
            Some("not_observed") => "not_observed",
            Some("indeterminate") => "indeterminate",
            _ => "unknown",
        };
        match delivery {
            Some("not_delivered") => Self::NOT_DELIVERED,
            Some("delivered_verified") => Self {
                delivery: "delivered_verified",
                retry: "unsafe",
                effect,
            },
            Some("delivered_unverified") => Self {
                delivery: "delivered_unverified",
                retry: "unsafe",
                effect,
            },
            _ => Self::UNCERTAIN,
        }
    }
}

#[cfg(test)]
struct StoredReceipt {
    fingerprint: [u8; 32],
    result: Receipt,
}

#[derive(Clone)]
struct Reference {
    target: Arc<WindowPin>,
    engine_ref: String,
    role: String,
    name: String,
    operations: Vec<Operation>,
}

struct Picker {
    engine: Arc<Engine>,
    windows: HashMap<String, Window>,
    selected: Option<(String, Arc<WindowPin>)>,
}

#[derive(Clone)]
struct Active {
    engine: Arc<Engine>,
    target: Arc<WindowPin>,
    mode: DesktopMode,
    screenshot_allowed: bool,
    input_allowed: bool,
}

struct Session {
    id: String,
    request_id: String,
    purpose: String,
    principal: AgentPrincipal,
    until: Instant,
    status: &'static str,
    cancelled: watch::Sender<bool>,
    picker: Option<Picker>,
    active: Option<Active>,
    refs: HashMap<String, Reference>,
    actions: Actions,
    #[cfg(all(windows, target_arch = "x86_64"))]
    primary_retry_at: Option<Instant>,
    #[cfg(all(windows, target_arch = "x86_64"))]
    initial_primary_probe_done: bool,
    #[cfg(test)]
    receipts: HashMap<String, StoredReceipt>,
    #[cfg(test)]
    input_frame: Option<InputFrame>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg(test)]
pub(crate) struct InputRequest {
    request_id: String,
    frame_id: String,
    input: WindowInput,
}

#[cfg(test)]
struct InputFrame {
    id: String,
    geometry: FrameGeometry,
    width: u32,
    height: u32,
    until: Instant,
}

pub(crate) struct Screenshot {
    pub png: Vec<u8>,
    #[cfg(test)]
    pub frame_id: Option<String>,
}

impl Session {
    fn remote(&self) -> Value {
        json!({
            "session_id": self.id,
            "status": self.status,
            "remaining_seconds": seconds_left(self.until),
            "mode": self.active.as_ref().map(|active| active.mode),
            "screenshot_allowed": self.active.as_ref().is_some_and(|active| active.screenshot_allowed),
            "input_allowed": self.active.as_ref().is_some_and(|active| active.input_allowed),
        })
    }

    fn local(&self) -> DesktopStateView {
        DesktopStateView {
            session_id: self.id.clone(),
            requester: self.principal.display_label(),
            token_hint: self.principal.token_hint.clone(),
            purpose: self.purpose.clone(),
            status: self.status,
            remaining_seconds: seconds_left(self.until),
            mode: self.active.as_ref().map(|active| active.mode),
            screenshot_allowed: self
                .active
                .as_ref()
                .is_some_and(|active| active.screenshot_allowed),
            input_allowed: self
                .active
                .as_ref()
                .is_some_and(|active| active.input_allowed),
            window_title: self
                .active
                .as_ref()
                .map(|active| active.target.current_title()),
            application: self
                .active
                .as_ref()
                .map(|active| active.target.window.app_name.clone()),
            pending_action: self.actions.pending(self),
        }
    }

    fn owned_by(&self, principal: &AgentPrincipal) -> bool {
        self.principal.token_id == principal.token_id
            && self.principal.credential_revision == principal.credential_revision
    }
}

#[derive(Default)]
struct State {
    online: bool,
    current: Option<Session>,
    recent: VecDeque<Session>,
}

impl State {
    fn owned_mut(&mut self, id: &str, principal: &AgentPrincipal) -> DesktopResult<&mut Session> {
        self.current
            .iter_mut()
            .chain(self.recent.iter_mut())
            .find(|session| session.id == id && session.owned_by(principal))
            .ok_or(DesktopError::MISSING)
    }

    fn current_mut(&mut self, id: &str) -> DesktopResult<&mut Session> {
        self.current
            .as_mut()
            .filter(|session| session.id == id)
            .ok_or(DesktopError::INACTIVE)
    }
}

pub(crate) struct DesktopRuntime {
    access: Arc<AccessRuntime>,
    audit: Arc<Audit>,
    home: PathBuf,
    state: Mutex<State>,
    engine_job: Arc<Semaphore>,
    changes: watch::Sender<u64>,
    #[cfg(test)]
    initial_probe_ms: std::sync::atomic::AtomicU64,
    #[cfg(all(windows, target_arch = "x86_64"))]
    cua_engine: tokio::sync::Mutex<Option<Arc<cua::Verified>>>,
    #[cfg(all(test, windows, target_arch = "x86_64"))]
    fixture: Mutex<Option<Arc<DesktopFixture>>>,
}

impl DesktopRuntime {
    pub(crate) fn new(access: Arc<AccessRuntime>, audit: Arc<Audit>, home: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            access,
            audit,
            home,
            state: Mutex::new(State::default()),
            engine_job: Arc::new(Semaphore::new(1)),
            changes: watch::channel(0).0,
            #[cfg(test)]
            initial_probe_ms: std::sync::atomic::AtomicU64::new(750),
            #[cfg(all(windows, target_arch = "x86_64"))]
            cua_engine: tokio::sync::Mutex::new(None),
            #[cfg(all(test, windows, target_arch = "x86_64"))]
            fixture: Mutex::new(None),
        })
    }

    pub(crate) fn supported() -> bool {
        cfg!(all(windows, target_arch = "x86_64"))
    }

    #[cfg(test)]
    pub(crate) fn set_initial_probe_ms(&self, milliseconds: u64) {
        self.initial_probe_ms
            .store(milliseconds, std::sync::atomic::Ordering::Relaxed);
    }

    pub(crate) fn installed() -> bool {
        Engine::installed()
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    fn signal_change(&self) {
        self.changes.send_modify(|seq| *seq += 1);
    }

    pub(crate) fn available_for(&self, principal: &AgentPrincipal) -> bool {
        principal.scopes.computer_use && Self::installed()
    }

    pub(crate) fn set_online(&self, online: bool) {
        let mut state = self.state.lock().unwrap();
        state.online = online;
        if !online {
            self.finish(&mut state, "connection_paused", "system");
            #[cfg(all(windows, target_arch = "x86_64"))]
            if let Ok(mut guard) = self.cua_engine.try_lock() {
                guard.take();
            }
        }
    }

    /// Wait for any cancelled in-flight driver job to unwind and release cached
    /// driver file handles (e.g. before in-place Windows updates or shutdown).
    pub(crate) async fn release_drivers(&self) {
        // `set_online(false)` already cancelled any active session; draining the
        // single-slot engine semaphore ensures cloned `Active`/`Engine` handles
        // held by in-flight tasks have dropped before an installer overwrites
        // `desktop-engines/`. Bound the wait so update prep cannot hang forever.
        let _ = tokio::time::timeout(Duration::from_secs(5), self.engine_job.acquire()).await;
        #[cfg(all(windows, target_arch = "x86_64"))]
        {
            self.cua_engine.lock().await.take();
        }
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    async fn cua_driver(&self) -> DesktopResult<Arc<cua::Verified>> {
        let mut slot = self.cua_engine.lock().await;
        if let Some(driver) = slot.as_ref() {
            return Ok(driver.clone());
        }
        let driver = Arc::new(cua::Verified::open().await?);
        *slot = Some(driver.clone());
        Ok(driver)
    }

    pub(crate) fn reconcile(&self) {
        let _access = self.access.legacy_requests.read().unwrap();
        self.prune(&mut self.state.lock().unwrap());
    }

    // Called while the access write gate is held after the token was disabled.
    pub(crate) fn revoke_token(&self, token_id: &str, actor: &str) {
        let mut state = self.state.lock().unwrap();
        if state
            .current
            .as_ref()
            .is_some_and(|session| session.principal.token_id == token_id)
        {
            self.finish(&mut state, "permission_revoked", actor);
        }
    }

    pub(crate) fn request(
        self: &Arc<Self>,
        principal: AgentPrincipal,
        mut request: SessionRequest,
    ) -> DesktopResult<(u16, Value)> {
        request.purpose = request.purpose.trim().to_owned();
        if !valid_id(&request.request_id)
            || request.purpose.is_empty()
            || request.purpose.chars().count() > 240
            || request.purpose.chars().any(char::is_control)
        {
            return Err(DesktopError::INVALID);
        }
        let _access = self.access.legacy_requests.read().unwrap();
        self.check_grant(&principal)?;
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        if let Some(existing) = state
            .current
            .iter()
            .chain(state.recent.iter())
            .find(|existing| {
                existing.owned_by(&principal) && existing.request_id == request.request_id
            })
        {
            return if existing.purpose == request.purpose {
                Ok((200, existing.remote()))
            } else {
                Err(DesktopError(409, "request_id_conflict"))
            };
        }
        if !state.online || !Self::installed() {
            return Err(DesktopError::UNAVAILABLE);
        }
        self.require_input_desktop(&mut state)?;
        if state.current.is_some() {
            return Err(DesktopError::BUSY);
        }
        let session = Session {
            id: token::generate(),
            request_id: request.request_id,
            principal,
            purpose: request.purpose,
            until: Instant::now() + PENDING_TTL,
            status: "awaiting_approval",
            cancelled: watch::channel(false).0,
            picker: None,
            active: None,
            refs: HashMap::new(),
            actions: Actions::default(),
            #[cfg(all(windows, target_arch = "x86_64"))]
            primary_retry_at: None,
            #[cfg(all(windows, target_arch = "x86_64"))]
            initial_primary_probe_done: false,
            #[cfg(test)]
            receipts: HashMap::new(),
            #[cfg(test)]
            input_frame: None,
        };
        let response = session.remote();
        let cancelled = session.cancelled.subscribe();
        self.audit(&session, "request", "awaiting_approval", "muse", 202);
        state.current = Some(session);
        self.signal_change();
        self.watch_desktop(cancelled);
        Ok((202, response))
    }

    pub(crate) fn status(&self, id: &str, principal: &AgentPrincipal) -> DesktopResult<Value> {
        let _access = self.access.legacy_requests.read().unwrap();
        self.check_grant(principal)?;
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        Ok(state.owned_mut(id, principal)?.remote())
    }

    pub(crate) async fn wait_status(
        &self,
        id: &str,
        principal: &AgentPrincipal,
        approval_id: Option<&str>,
        wait_ms: u64,
    ) -> DesktopResult<(u16, Value)> {
        // Subscribe before reading so approval between the read and await is
        // not lost. No state/access/engine guard is held while waiting.
        let mut changes = self.subscribe();
        let deadline = tokio::time::Instant::now() + Duration::from_millis(wait_ms.min(25_000));
        loop {
            let result = match approval_id {
                Some(approval) => self.action_status(id, principal, approval)?,
                None => (200, self.status(id, principal)?),
            };
            let pending = matches!(
                result.1["status"].as_str(),
                Some("awaiting_approval" | "running")
            );
            let now = tokio::time::Instant::now();
            if !pending || now >= deadline {
                return Ok(result);
            }
            // Also prune expiry and recheck grants when no event is emitted.
            tokio::select! {
                _ = changes.changed() => {},
                _ = tokio::time::sleep_until(deadline.min(now + DESKTOP_CHECK_INTERVAL)) => {},
            }
        }
    }

    pub(crate) fn local_state(&self) -> Option<DesktopStateView> {
        let _access = self.access.legacy_requests.read().unwrap();
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        state.current.as_ref().map(Session::local)
    }

    pub(crate) async fn choices(&self, id: &str) -> DesktopResult<Vec<DesktopChoice>> {
        let _permit = self
            .engine_job
            .try_acquire()
            .map_err(|_| DesktopError::BUSY)?;
        let cancelled = self.pending(id)?;
        let home = self.home.clone();
        let engine = tokio::task::spawn_blocking(move || Engine::open(&home))
            .await
            .map_err(|_| DesktopError::UNAVAILABLE)??;
        let response = engine
            .run(&["list-windows"], None, cancelled, |command| {
                self.launch(id, None, command)
            })
            .await?;
        if response["ok"] != true {
            return Err(DesktopError::INTERRUPTED);
        }
        let mut windows = HashMap::new();
        let mut choices = Vec::new();
        for entry in response["data"]
            .as_array()
            .ok_or(DesktopError::INTERRUPTED)?
        {
            if entry["accessible"] != true || entry["minimized"] == true {
                continue;
            }
            let Ok(window) = serde_json::from_value::<Window>(entry.clone()) else {
                continue;
            };
            if !window.is_live() {
                continue;
            }
            let id = token::generate();
            let position = entry["bounds"]["x"]
                .as_f64()
                .zip(entry["bounds"]["y"].as_f64())
                .map(|(x, y)| format!("{x:.0}, {y:.0}"));
            choices.push(DesktopChoice {
                id: id.clone(),
                title: window.title.clone(),
                application: window.app_name.clone(),
                process_id: window.pid,
                position,
            });
            windows.insert(id, window);
        }
        let _access = self.access.legacy_requests.read().unwrap();
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        let session = state.current_mut(id)?;
        if session.status != "awaiting_approval" {
            return Err(DesktopError::INACTIVE);
        }
        session.picker = Some(Picker {
            engine: Arc::new(engine),
            windows,
            selected: None,
        });
        Ok(choices)
    }

    pub(crate) fn select_window(&self, id: &str, choice: &str) -> DesktopResult<()> {
        let _access = self.access.legacy_requests.read().unwrap();
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        self.require_input_desktop(&mut state)?;
        let session = state.current_mut(id)?;
        if session.status != "awaiting_approval" {
            return Err(DesktopError::INACTIVE);
        }
        let picker = session
            .picker
            .as_mut()
            .ok_or(DesktopError::WINDOW_CHANGED)?;
        picker.selected = None;
        let window = picker
            .windows
            .get(choice)
            .ok_or(DesktopError::WINDOW_CHANGED)?;
        // Attach the identity marker when the local user selects the window.
        // Confirmation can then use the same instance until the request expires.
        let target = WindowPin::new(window.clone(), None)?;
        if !target.window.has_current_title() {
            return Err(DesktopError::WINDOW_CHANGED);
        }
        picker.selected = Some((choice.to_owned(), Arc::new(target)));
        Ok(())
    }

    pub(crate) fn approve(
        self: &Arc<Self>,
        id: &str,
        choice: &str,
        mode: DesktopMode,
        allow_screenshot: bool,
        allow_input: bool,
    ) -> DesktopResult<()> {
        if allow_input && (mode != DesktopMode::Control || !allow_screenshot) {
            return Err(DesktopError::INVALID);
        }
        let _access = self.access.legacy_requests.read().unwrap();
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        self.require_input_desktop(&mut state)?;
        let session = state.current_mut(id)?;
        if session.status != "awaiting_approval" {
            return Err(DesktopError::INACTIVE);
        }
        let picker = session
            .picker
            .as_ref()
            .ok_or(DesktopError::WINDOW_CHANGED)?;
        let (_, target) = picker
            .selected
            .as_ref()
            .filter(|(selected, target)| {
                selected == choice && target.is_live() && target.window.has_current_title()
            })
            .ok_or(DesktopError::WINDOW_CHANGED)?;
        let active = Active {
            engine: picker.engine.clone(),
            target: target.clone(),
            mode,
            screenshot_allowed: allow_screenshot,
            input_allowed: allow_input,
        };
        session.status = "active";
        session.until = Instant::now() + ACTIVE_TTL;
        session.picker = None;
        session.active = Some(active);
        let event = match mode {
            DesktopMode::View => "approved_view",
            DesktopMode::Control => "approved_control",
        };
        self.audit(session, "approval", event, "desktop", 200);
        if allow_screenshot {
            self.audit(session, "approval", "approved_screenshot", "desktop", 200);
        }
        if allow_input {
            self.audit(
                session,
                "approval",
                "approved_foreground_input",
                "desktop",
                200,
            );
        }
        self.signal_change();
        Ok(())
    }

    pub(crate) fn end(&self, id: &str, principal: Option<&AgentPrincipal>) -> DesktopResult<()> {
        let _access = self.access.legacy_requests.read().unwrap();
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        let actor = if let Some(principal) = principal {
            self.check_grant(principal)?;
            state.owned_mut(id, principal)?;
            "muse"
        } else {
            "desktop"
        };
        if let Ok(session) = state.current_mut(id) {
            let reason = if principal.is_none() && session.status == "awaiting_approval" {
                "denied"
            } else {
                "ended"
            };
            self.finish(&mut state, reason, actor);
        } else if principal.is_none() {
            return Err(DesktopError::MISSING);
        }
        Ok(())
    }

    pub(crate) async fn observe(
        &self,
        id: &str,
        principal: &AgentPrincipal,
    ) -> DesktopResult<Value> {
        let _permit = self
            .engine_job
            .try_acquire()
            .map_err(|_| DesktopError::BUSY)?;
        let (active, cancelled) = {
            let _access = self.access.legacy_requests.read().unwrap();
            self.check_grant(principal)?;
            let mut state = self.state.lock().unwrap();
            self.prune(&mut state);
            let session = state.owned_mut(id, principal)?;
            let active = session.active.clone().ok_or(DesktopError::INACTIVE)?;
            self.close_action(session, "observation_replaced", "muse");
            session.refs.clear();
            (active, session.cancelled.subscribe())
        };
        self.capture_audited(id, principal, &active, cancelled, "observe")
            .await
    }

    pub(crate) async fn screenshot(
        &self,
        id: &str,
        principal: &AgentPrincipal,
    ) -> DesktopResult<Screenshot> {
        let _permit = self
            .engine_job
            .try_acquire()
            .map_err(|_| DesktopError::BUSY)?;
        let (active, cancelled) = {
            let _access = self.access.legacy_requests.read().unwrap();
            self.check_grant(principal)?;
            let mut state = self.state.lock().unwrap();
            self.prune(&mut state);
            let session = state.owned_mut(id, principal)?;
            let active = session.active.clone().ok_or(DesktopError::INACTIVE)?;
            if !active.screenshot_allowed {
                self.audit(session, "screenshot", "screenshot_not_granted", "muse", 403);
                return Err(DesktopError::SCREENSHOT_NOT_GRANTED);
            }
            #[cfg(test)]
            {
                session.input_frame = None;
            }
            (active, session.cancelled.subscribe())
        };
        let pin = &active.target;
        #[cfg(test)]
        let geometry = active
            .input_allowed
            .then(|| self.capture_frame_geometry(pin))
            .flatten();
        let capture = if pin.is_minimized() {
            Err(DesktopError::SCREENSHOT_UNAVAILABLE)
        } else {
            active
                .engine
                .run(
                    &["screenshot", "--window-id", &pin.window.id],
                    None,
                    cancelled,
                    |command| self.launch(id, Some(pin), command),
                )
                .await
                .and_then(|reply| screenshot_png(&reply))
        };

        // Check the authorization and window instance again before handing pixels
        // to the response, including after a cancellation during capture.
        let _access = self.access.legacy_requests.read().unwrap();
        self.check_grant(principal)?;
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        let desktop = self.require_input_desktop(&mut state);
        let session = state.owned_mut(id, principal)?;
        let result = if let Err(error) = desktop {
            Err(error)
        } else if session.active.is_none() {
            Err(DesktopError::INACTIVE)
        } else if !pin.is_live() {
            Err(DesktopError::WINDOW_CHANGED)
        } else if pin.is_minimized() {
            Err(DesktopError::SCREENSHOT_UNAVAILABLE)
        } else {
            capture.map(|(png, _width, _height)| {
                #[cfg(test)]
                let (width, height) = (_width, _height);
                #[cfg(test)]
                let frame_id = geometry
                    .filter(|geometry| {
                        geometry.matches_image(width, height)
                            && self.capture_frame_geometry(pin).as_ref() == Some(geometry)
                    })
                    .map(|geometry| {
                        let id = token::generate();
                        session.input_frame = Some(InputFrame {
                            id: id.clone(),
                            geometry,
                            width,
                            height,
                            until: Instant::now() + INPUT_FRAME_TTL,
                        });
                        id
                    });
                Screenshot {
                    png,
                    #[cfg(test)]
                    frame_id,
                }
            })
        };
        let (code, status) = match &result {
            Ok(_) => (200, "captured"),
            Err(error) => (error.0, error.1),
        };
        self.audit(session, "screenshot", status, "muse", code);
        result
    }

    #[cfg(test)]
    fn capture_frame_geometry(&self, pin: &WindowPin) -> Option<FrameGeometry> {
        #[cfg(all(test, windows, target_arch = "x86_64"))]
        if self.fixture.lock().unwrap().is_some() {
            return Some(FrameGeometry::fixture());
        }
        FrameGeometry::capture(pin.hwnd(), pin.window.pid)
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn input(
        &self,
        id: &str,
        principal: &AgentPrincipal,
        request: InputRequest,
    ) -> DesktopResult<(u16, Value)> {
        if !valid_id(&request.request_id)
            || !valid_id(&request.frame_id)
            || !request.input.is_valid()
        {
            return Err(DesktopError::INVALID);
        }
        let encoded = serde_json::to_vec(&request).map_err(|_| DesktopError::INVALID)?;
        let fingerprint = Sha256::digest(encoded).into();
        let _access = self.access.legacy_requests.read().unwrap();
        self.check_grant(principal)?;
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        self.require_input_desktop(&mut state)?;
        let session = state.owned_mut(id, principal)?;
        if let Some(stored) = session.receipts.get(&request.request_id) {
            return if stored.fingerprint == fingerprint {
                Ok(receipt_response(
                    &request.request_id,
                    stored.result,
                    true,
                    None,
                ))
            } else {
                Err(DesktopError(409, "request_id_conflict"))
            };
        }
        let active = session.active.as_ref().ok_or(DesktopError::INACTIVE)?;
        if !active.input_allowed {
            return Err(DesktopError(403, "foreground_input_not_granted"));
        }
        if session.receipts.len() >= MAX_RECEIPTS {
            return Err(DesktopError(429, "session_action_limit"));
        }
        let _permit = self
            .engine_job
            .try_acquire()
            .map_err(|_| DesktopError::BUSY)?;
        if !session
            .input_frame
            .as_ref()
            .is_some_and(|frame| frame.id == request.frame_id && frame.until > Instant::now())
        {
            return Err(DesktopError(409, "input_frame_stale"));
        }
        let frame = session.input_frame.take().expect("validated input frame");
        let pin = &active.target;
        if !pin.is_live() {
            return Err(DesktopError::WINDOW_CHANGED);
        }
        let input = frame.geometry.prepare(
            pin.hwnd(),
            pin.window.pid,
            frame.width,
            frame.height,
            &request.input,
        )?;
        // No await or focus change between the checks and the targeted dispatch.
        // Windows queues each message for the selected HWND, never for the current global focus.
        let receipt = input.dispatch();
        session.refs.clear();
        session.receipts.insert(
            request.request_id.clone(),
            StoredReceipt {
                fingerprint,
                result: receipt,
            },
        );
        self.audit(
            session,
            request.input.audit_name(),
            receipt.delivery,
            "muse",
            200,
        );
        Ok(receipt_response(&request.request_id, receipt, false, None))
    }

    #[cfg(test)]
    pub(crate) async fn action(
        self: &Arc<Self>,
        id: String,
        principal: AgentPrincipal,
        request: ActionRequest,
    ) -> DesktopResult<(u16, Value)> {
        if !valid_id(&request.request_id)
            || !valid_id(&request.reference)
            || (request.value.is_some() != (request.operation == Operation::SetValue))
            || request
                .value
                .as_ref()
                .is_some_and(|value| value.len() > 8192 || value.contains('\0'))
        {
            return Err(DesktopError::INVALID);
        }
        let fingerprint =
            Sha256::digest(serde_json::to_vec(&request).map_err(|_| DesktopError::INVALID)?).into();
        let (active, reference, cancelled, permit) = {
            let _access = self.access.legacy_requests.read().unwrap();
            self.check_grant(&principal)?;
            let mut state = self.state.lock().unwrap();
            self.prune(&mut state);
            let session = state.owned_mut(&id, &principal)?;
            if let Some(receipt) = session.receipts.get(&request.request_id) {
                return if receipt.fingerprint == fingerprint {
                    Ok(receipt_response(
                        &request.request_id,
                        receipt.result,
                        true,
                        None,
                    ))
                } else {
                    Err(DesktopError(409, "request_id_conflict"))
                };
            }
            let active = session.active.clone().ok_or(DesktopError::INACTIVE)?;
            if active.mode != DesktopMode::Control {
                return Err(DesktopError(403, "session_is_view_only"));
            }
            if session.receipts.len() >= MAX_RECEIPTS {
                return Err(DesktopError(429, "session_action_limit"));
            }
            let permit = self
                .engine_job
                .clone()
                .try_acquire_owned()
                .map_err(|_| DesktopError::BUSY)?;
            let reference = session
                .refs
                .get(&request.reference)
                .filter(|reference| reference.operations.contains(&request.operation))
                .cloned()
                .ok_or(DesktopError(409, "reference_stale_or_action_unavailable"))?;
            session.refs.clear();
            #[cfg(test)]
            {
                session.input_frame = None;
            }
            session.receipts.insert(
                request.request_id.clone(),
                StoredReceipt {
                    fingerprint,
                    result: Receipt::RUNNING,
                },
            );
            (active, reference, session.cancelled.subscribe(), permit)
        };

        // Complete the receipt even when the HTTPS client disconnects.
        let runtime = self.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let mut args = vec![
                request.operation.cli(),
                &reference.engine_ref,
                "--timeout-ms",
                "5000",
            ];
            if request.value.is_some() {
                args.push("--stdin");
            }
            #[cfg(all(test, windows, target_arch = "x86_64"))]
            {
                let fixture = runtime.fixture.lock().unwrap().clone();
                if let Some(fixture) = fixture {
                    fixture.before_dispatch().await;
                }
            }
            let mut dispatched = false;
            let result = active
                .engine
                .run(
                    &args,
                    request.value.as_deref(),
                    cancelled.clone(),
                    |command| {
                        let child = runtime.launch(&id, Some(&reference.target), command)?;
                        dispatched = true;
                        Ok(child)
                    },
                )
                .await;
            let receipt = if dispatched {
                Receipt::from_engine(result)
            } else {
                Receipt::NOT_DELIVERED
            };
            {
                let mut state = runtime.state.lock().unwrap();
                if let Ok(session) = state.owned_mut(&id, &principal) {
                    if let Some(stored) = session.receipts.get_mut(&request.request_id) {
                        stored.result = receipt;
                    }
                    runtime.audit(
                        session,
                        request.operation.cli(),
                        receipt.delivery,
                        "muse",
                        200,
                    );
                }
            }
            // A new snapshot is evidence for the caller to inspect. The
            // application's intended outcome is never inferred from delivery.
            let observation = if dispatched && receipt.delivery != "not_delivered" {
                runtime
                    .capture_audited(&id, &principal, &active, cancelled, "action_readback")
                    .await
                    .ok()
            } else {
                None
            };
            Ok(receipt_response(
                &request.request_id,
                receipt,
                false,
                observation,
            ))
        })
        .await
        .map_err(|_| DesktopError::INTERRUPTED)?
    }

    async fn capture_audited(
        &self,
        id: &str,
        principal: &AgentPrincipal,
        active: &Active,
        cancelled: watch::Receiver<bool>,
        operation: &str,
    ) -> DesktopResult<Value> {
        let capture = self.capture(id, active, cancelled, operation == "observe");
        let result = tokio::time::timeout(OBSERVATION_TIMEOUT, capture)
            .await
            .unwrap_or(Err(DesktopError::OBSERVATION_TIMEOUT));
        if let Ok(session) = self.state.lock().unwrap().owned_mut(id, principal) {
            let (code, status) = match result.as_ref() {
                Ok(_) => (200, "observed"),
                Err(error) => (error.0, error.1),
            };
            self.audit(session, operation, status, "muse", code);
        }
        result
    }

    async fn capture(
        &self,
        id: &str,
        active: &Active,
        cancelled: watch::Receiver<bool>,
        allow_fallback: bool,
    ) -> DesktopResult<Value> {
        // Remember a primary readiness failure only within this approved HWND
        // instance. Action preflight/readback always uses the primary engine.
        #[cfg(all(windows, target_arch = "x86_64"))]
        if allow_fallback {
            let prefer_read_only = {
                let _access = self.access.legacy_requests.read().unwrap();
                let mut state = self.state.lock().unwrap();
                self.prune(&mut state);
                self.require_input_desktop(&mut state)?;
                let session = state.current_mut(id)?;
                if !active.target.is_live() {
                    return Err(DesktopError::WINDOW_CHANGED);
                }
                session
                    .primary_retry_at
                    .is_some_and(|until| until > Instant::now())
            };
            if prefer_read_only {
                let result = self.capture_read_only(id, active, cancelled).await;
                if result.is_err()
                    && let Ok(session) = self.state.lock().unwrap().current_mut(id)
                {
                    // A failed fallback must not hide a recovered primary.
                    session.primary_retry_at = None;
                }
                return result;
            }
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        let first_chromium_read = if allow_fallback && active.target.is_chromium() {
            let mut state = self.state.lock().unwrap();
            let session = state.current_mut(id)?;
            let first = !session.initial_primary_probe_done;
            session.initial_primary_probe_done = true;
            first
        } else {
            false
        };
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        let first_chromium_read = false;
        #[cfg(test)]
        let initial_ms = self
            .initial_probe_ms
            .load(std::sync::atomic::Ordering::Relaxed)
            .to_string();
        #[cfg(not(test))]
        let initial_ms = "750";
        let timeout_ms = if first_chromium_read {
            &initial_ms
        } else {
            "6500"
        };
        #[cfg(all(windows, target_arch = "x86_64"))]
        let mut retried_primary = false;
        let snapshot = async {
            let initial = self
                .snapshot_with_timeout(
                    id,
                    active,
                    &active.target,
                    "window",
                    cancelled.clone(),
                    timeout_ms,
                )
                .await;
            #[cfg(all(windows, target_arch = "x86_64"))]
            {
                retried_primary =
                    first_chromium_read && matches!(initial, Err(SnapshotError::Incomplete));
            }
            recover_initial_probe(first_chromium_read, initial, || {
                self.snapshot(id, active, &active.target, "window", cancelled.clone())
            })
            .await
        };
        #[cfg(all(windows, target_arch = "x86_64"))]
        let snapshot = if first_chromium_read {
            cua::prepare_during_probe(snapshot, self.cua_driver(), cancelled.clone()).await
        } else {
            snapshot.await
        };
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        let snapshot = snapshot.await;
        let data = match snapshot {
            Ok(data) => data,
            #[cfg(all(windows, target_arch = "x86_64"))]
            Err(SnapshotError::NotReady) if allow_fallback => {
                let result = self.capture_read_only(id, active, cancelled.clone()).await;
                if result.is_ok()
                    && let Ok(session) = self.state.lock().unwrap().current_mut(id)
                {
                    session.primary_retry_at = Some(Instant::now() + PRIMARY_RETRY_INTERVAL);
                }
                match result {
                    Ok(result) => return Ok(result),
                    Err(error @ (DesktopError::WINDOW_CHANGED | DesktopError::NOT_INTERACTIVE)) => {
                        return Err(error);
                    }
                    // If the short probe cannot obtain a fallback, preserve
                    // the normal primary budget for a slower healthy window.
                    Err(_) if first_chromium_read && !retried_primary => self
                        .snapshot(id, active, &active.target, "window", cancelled.clone())
                        .await
                        .map_err(DesktopError::from)?,
                    Err(error) => return Err(error),
                }
            }
            Err(error) => {
                let _ = allow_fallback;
                return Err(error.into());
            }
        };
        let mut refs = HashMap::new();
        let tree = sanitize_tree(&data["tree"], &active.target, active.mode, &mut refs)?;
        let mut popovers = Vec::new();
        let inventory = active
            .engine
            .run(
                &["list-surfaces", "--app", &active.target.window.app_name],
                None,
                cancelled.clone(),
                |command| self.launch(id, Some(&active.target), command),
            )
            .await;
        if let Ok(inventory) = inventory {
            let data = &inventory["data"];
            if data["pid"] == active.target.window.pid {
                for surface in data["surfaces"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|surface| surface["type"] == "popover")
                    .take(3)
                {
                    let Some(target) = surface["id"]
                        .as_str()
                        .and_then(|id| active.target.popover(id))
                    else {
                        continue;
                    };
                    if let Ok(data) = self
                        .snapshot(id, active, &target, "popover", cancelled.clone())
                        .await
                    {
                        if let Ok(tree) =
                            sanitize_tree(&data["tree"], &target, active.mode, &mut refs)
                        {
                            popovers.push(tree);
                        }
                    }
                }
            }
        }
        let _access = self.access.legacy_requests.read().unwrap();
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        self.require_input_desktop(&mut state)?;
        let session = state.current_mut(id)?;
        if !active.target.is_live() {
            return Err(DesktopError::WINDOW_CHANGED);
        }
        session.actions.record_observation(&tree);
        self.verify_action(session);
        session.refs = refs;
        Ok(json!({ "complete": true, "tree": tree, "popovers": popovers }))
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    async fn capture_read_only(
        &self,
        id: &str,
        active: &Active,
        cancelled: watch::Receiver<bool>,
    ) -> DesktopResult<Value> {
        let target = &active.target;
        let tree = async {
            let driver = self.cua_driver().await?;
            cua::observe(&driver, &self.home, target, cancelled, |command| {
                self.launch(id, Some(target), command)
            })
            .await
        }
        .await
        .map_err(|error| match error {
            DesktopError::WINDOW_CHANGED | DesktopError::NOT_INTERACTIVE => error,
            _ => SnapshotError::NotReady.into(),
        })?;
        let _access = self.access.legacy_requests.read().unwrap();
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        self.require_input_desktop(&mut state)?;
        state.current_mut(id)?;
        if !target.is_live() {
            return Err(DesktopError::WINDOW_CHANGED);
        }
        Ok(json!({
            "complete": true,
            "tree": tree,
            "popovers": [],
            "read_only": true,
            "observation_source": "cua_driver"
        }))
    }

    async fn snapshot(
        &self,
        id: &str,
        active: &Active,
        target: &WindowPin,
        surface: &str,
        cancelled: watch::Receiver<bool>,
    ) -> Result<Value, SnapshotError> {
        self.snapshot_with_timeout(id, active, target, surface, cancelled, "6500")
            .await
    }

    async fn snapshot_with_timeout(
        &self,
        id: &str,
        active: &Active,
        target: &WindowPin,
        surface: &str,
        cancelled: watch::Receiver<bool>,
        timeout_ms: &str,
    ) -> Result<Value, SnapshotError> {
        // Chromium workbenches can put editor fields beyond the CLI's default
        // depth even when it reports a complete read. Keep a bounded deeper
        // projection for these windows; native windows retain the default.
        let max_depth = if target.is_chromium() { "25" } else { "10" };
        let response = active
            .engine
            .run(
                &[
                    "snapshot",
                    "--app",
                    &target.window.app_name,
                    "--window-id",
                    &target.window.id,
                    "--surface",
                    surface,
                    "--timeout-ms",
                    timeout_ms,
                    "--max-depth",
                    max_depth,
                ],
                None,
                cancelled,
                |command| self.launch(id, Some(target), command),
            )
            .await?;
        let data = &response["data"];
        if response["error"]["code"] == "PERM_DENIED" {
            return Err(DesktopError(409, "desktop_access_denied").into());
        }
        if primary_tree_not_ready(&response, target.is_chromium(), &target.window.id)
            && target.is_live()
        {
            #[cfg(test)]
            eprintln!(
                "DESKTOP_READINESS {}",
                json!({"preserved_census_error":response["ok"] == true,"budget_ms":timeout_ms})
            );
            return Err(SnapshotError::NotReady);
        }
        if response["ok"] != true
            || data["window"]["id"] != target.window.id
            || data["complete"] != true
            || !target.is_live()
        {
            #[cfg(test)]
            eprintln!(
                "DESKTOP_REJECTION {}",
                json!({
                    "budget_ms":timeout_ms,"ok":response["ok"],"code":response["error"]["code"],
                    "complete":data["complete"],"truncated":data["truncated"],
                    "identity_unproven":data["identity_unproven"],
                    "identity_unproven_reason":data["identity_unproven_reason"],
                    "nodes_observed":data["nodes_observed"],
                    "window_matches":data["window"]["id"] == target.window.id,
                    "window_alive":target.is_live()
                })
            );
            if response["ok"] == true
                && data["complete"] == false
                && data["window"]["id"] == target.window.id
                && target.is_live()
            {
                return Err(SnapshotError::Incomplete);
            }
            return Err(DesktopError(409, "window_observation_incomplete").into());
        }
        Ok(data.clone())
    }

    fn launch(
        &self,
        id: &str,
        target: Option<&WindowPin>,
        command: &mut Command,
    ) -> DesktopResult<engine::DriverChild> {
        // Keep both guards through spawn. Local stop, pause, and access edits
        // can then linearize before dispatch, or cancel a child already started.
        let _access = self.access.legacy_requests.read().unwrap();
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        self.require_input_desktop(&mut state)?;
        let session = state.current_mut(id)?;
        let allowed = match target {
            None => session.status == "awaiting_approval",
            Some(window) => session.status == "active" && window.is_live(),
        };
        if !allowed {
            return Err(DesktopError::WINDOW_CHANGED);
        }
        engine::spawn_owned(command)
    }

    fn pending(&self, id: &str) -> DesktopResult<watch::Receiver<bool>> {
        let _access = self.access.legacy_requests.read().unwrap();
        let mut state = self.state.lock().unwrap();
        self.prune(&mut state);
        let session = state.current_mut(id)?;
        if session.status != "awaiting_approval" {
            return Err(DesktopError::INACTIVE);
        }
        Ok(session.cancelled.subscribe())
    }

    fn check_grant(&self, principal: &AgentPrincipal) -> DesktopResult<()> {
        if principal.scopes.computer_use
            && principal.credential_revision.is_some()
            && self.access.computer_use_grant(&principal.token_id) == principal.credential_revision
        {
            Ok(())
        } else {
            Err(DesktopError::FORBIDDEN)
        }
    }

    fn prune(&self, state: &mut State) {
        let now = Instant::now();
        state.recent.retain(|session| session.until > now);
        let reason = state.current.as_ref().and_then(|session| {
            if self.check_grant(&session.principal).is_err() {
                Some("permission_revoked")
            } else if session.until <= now {
                Some("expired")
            } else if session
                .active
                .as_ref()
                .is_some_and(|active| !active.target.is_live())
            {
                Some("window_changed")
            } else {
                None
            }
        });
        if let Some(reason) = reason {
            self.finish(state, reason, "system");
        } else if let Some(session) = state.current.as_mut() {
            self.prune_action(session, now);
        }
    }

    fn finish(&self, state: &mut State, status: &'static str, actor: &str) {
        if let Some(mut session) = state.current.take() {
            session.cancelled.send_replace(true);
            self.close_action(&mut session, status, actor);
            self.clear_action_evidence(&mut session, status, actor);
            self.audit(&session, "end", status, actor, 200);
            session.status = status;
            session.active = None;
            session.picker = None;
            session.refs.clear();
            #[cfg(test)]
            {
                session.input_frame = None;
            }
            session.until = Instant::now() + ACTIVE_TTL;
            state.recent.push_back(session);
            while state.recent.len() > 32 {
                state.recent.pop_front();
            }
            self.signal_change();
        }
    }

    fn require_input_desktop(&self, state: &mut State) -> DesktopResult<()> {
        #[cfg(all(test, windows, target_arch = "x86_64"))]
        if self.fixture.lock().unwrap().is_some() {
            return Ok(());
        }
        if on_input_desktop() {
            return Ok(());
        }
        self.finish(state, DesktopError::NOT_INTERACTIVE.1, "system");
        Err(DesktopError::NOT_INTERACTIVE)
    }

    fn watch_desktop(self: &Arc<Self>, mut cancelled: watch::Receiver<bool>) {
        let runtime: Weak<Self> = Arc::downgrade(self);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(DESKTOP_CHECK_INTERVAL);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    biased;
                    _ = cancelled.wait_for(|stop| *stop) => break,
                    _ = interval.tick() => {}
                }
                let Some(runtime) = runtime.upgrade() else {
                    break;
                };
                let _access = runtime.access.legacy_requests.read().unwrap();
                let mut state = runtime.state.lock().unwrap();
                // A replaced session owns its own watcher.
                if *cancelled.borrow() {
                    break;
                }
                let _ = runtime.require_input_desktop(&mut state);
                runtime.prune(&mut state);
            }
        });
    }

    fn audit(&self, session: &Session, operation: &str, status: &str, actor: &str, code: u16) {
        self.audit_with_path(session, operation, status, actor, code);
    }

    fn audit_with_path(
        &self,
        session: &Session,
        operation: &str,
        path: &str,
        actor: &str,
        code: u16,
    ) {
        self.audit.record(&AuditEntry {
            ts: now_iso(),
            client: actor.to_owned(),
            method: operation.to_owned(),
            endpoint: Some("/agent/v1/computer-use".to_owned()),
            authed: true,
            root: session
                .active
                .as_ref()
                .map(|active| active.target.window.app_name.clone()),
            path: Some(path.to_owned()),
            code,
            bytes: None,
            search_backend: None,
            search_ms: None,
            token_id: Some(session.principal.token_id.clone()),
            token_name: Some(session.principal.display_label()),
            actor: Some(actor.to_owned()),
            error: None,
        });
    }
}

fn seconds_left(until: Instant) -> u64 {
    until.saturating_duration_since(Instant::now()).as_secs()
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == b'-' || ch == b'_')
}

#[cfg(test)]
fn receipt_response(
    id: &str,
    receipt: Receipt,
    replayed: bool,
    observation: Option<Value>,
) -> (u16, Value) {
    (
        if receipt.delivery == "in_progress" {
            202
        } else {
            200
        },
        json!({
            "request_id": id, "disposition": receipt, "replayed": replayed, "observation": observation,
        }),
    )
}

fn screenshot_png(reply: &Value) -> DesktopResult<(Vec<u8>, u32, u32)> {
    let data = &reply["data"];
    if reply["ok"] != true || data["format"] != "png" {
        return Err(DesktopError::SCREENSHOT_UNAVAILABLE);
    }
    let png = STANDARD
        .decode(
            data["data"]
                .as_str()
                .ok_or(DesktopError::SCREENSHOT_UNAVAILABLE)?,
        )
        .map_err(|_| DesktopError::SCREENSHOT_UNAVAILABLE)?;
    if png.get(..16) != Some(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") || png.len() < 33 {
        return Err(DesktopError::SCREENSHOT_UNAVAILABLE);
    }
    let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(png[20..24].try_into().unwrap());
    if width == 0
        || height == 0
        || u64::from(width) * u64::from(height) > 32_000_000
        || data["width"].as_u64() != Some(u64::from(width))
        || data["height"].as_u64() != Some(u64::from(height))
    {
        return Err(DesktopError::SCREENSHOT_UNAVAILABLE);
    }
    Ok((png, width, height))
}

fn sanitize_tree(
    node: &Value,
    target: &Arc<WindowPin>,
    mode: DesktopMode,
    refs: &mut HashMap<String, Reference>,
) -> DesktopResult<Value> {
    let Some(role) = node["role"].as_str() else {
        return Err(DesktopError(409, "window_observation_incomplete"));
    };
    let states = node["states"].as_array();
    let has_state =
        |value: &str| states.is_some_and(|states| states.iter().any(|state| state == value));
    if has_state("secure") || role == "securetextfield" {
        return Ok(json!({ "role": "protected" }));
    }
    let mut safe = json!({ "role": role });
    for key in ["name", "value"] {
        if let Some(text) = node[key].as_str() {
            safe[key] = json!(text.chars().take(4096).collect::<String>());
        }
    }
    if let Some(states) = states {
        safe["states"] = json!(
            states
                .iter()
                .filter_map(Value::as_str)
                .filter(|state| matches!(
                    *state,
                    "checked"
                        | "unchecked"
                        | "mixed"
                        | "disabled"
                        | "readonly"
                        | "selected"
                        | "expanded"
                        | "collapsed"
                        | "offscreen"
                ))
                .collect::<Vec<_>>()
        );
    }
    if mode == DesktopMode::Control && !has_state("disabled") && refs.len() < 2000 {
        let available = |name: &str| {
            node["available_actions"]
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item == name))
        };
        let mut operations = Vec::new();
        if available("Click") {
            operations.push(Operation::Click);
        }
        // Code editors can expose a textarea Value pattern whose replacement
        // becomes insertion or never reaches the editor model. A field-value
        // receipt cannot prove editor replacement; keep these controls readable.
        let code_editor = node["role_description"]
            .as_str()
            .is_some_and(|description| description.eq_ignore_ascii_case("editor"));
        if role == "textfield" && !has_state("readonly") && !code_editor && available("SetValue") {
            operations.push(Operation::SetValue);
        }
        if role == "checkbox" && available("Toggle") {
            operations.extend([Operation::Check, Operation::Uncheck]);
        }
        if let Some(engine_ref) = node["ref_id"]
            .as_str()
            .filter(|value| value.starts_with('@') && value.contains(":e"))
            && !operations.is_empty()
        {
            let id = token::generate();
            safe["reference"] = json!(id);
            safe["operations"] = json!(operations);
            refs.insert(
                id,
                Reference {
                    target: target.clone(),
                    engine_ref: engine_ref.to_owned(),
                    role: role.to_owned(),
                    name: node["name"].as_str().unwrap_or_default().to_owned(),
                    operations,
                },
            );
        }
    }
    if let Some(children) = node["children"].as_array() {
        let children = children
            .iter()
            .map(|node| sanitize_tree(node, target, mode, refs))
            .collect::<DesktopResult<Vec<_>>>()?;
        safe["children"] = json!(children);
    }
    Ok(safe)
}
