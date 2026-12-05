//! 受控通道切换确认状态机（Serve ↔ Funnel ↔ Cloudflare）。
//!
//! 安全边界：
//! - 绝不静默切换：所有方向（含 Funnel → Serve 降暴露面）均返回 202 并弹出本机桌面专用确认窗；
//! - 仅限本机确认：不经由跨设备 `/approval` 网页代点，防止远端误断联或意外扩大公网暴露面；
//! - Cloudflare 未在本机配置时直接拒绝（409），改为返回脱敏分步指引，绝不经 AI 传递域名凭据或 Token；
//! - 用户确认后延迟 ~500ms 再执行切换，确保当前连接的响应包安全发回后再切换隧道。

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::agent_tokens::AgentPrincipal;
use super::audit::{now_iso, sanitize_diagnostic_text};
use super::token;
use crate::profile::{ProviderKind, ProviderSettings, SavedCloudflareSettings};
use crate::tunnel;

pub(crate) const SWITCH_CONFIRM_TTL_SECS: u64 = 180;
pub(crate) const SWITCH_APPLY_DELAY_MS: u64 = 500;
const SWITCH_RETENTION: Duration = Duration::from_secs(10 * 60);
const MAX_RETAINED_RECORDS: usize = 16;
const SWITCH_RATE_WINDOW: Duration = Duration::from_secs(5 * 60);
const SWITCH_RATE_LIMIT: u32 = 5;
const MAX_REASON_CHARS: usize = 240;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwitchRequestStatus {
    AwaitingConfirmation,
    Applying,
    Completed,
    Failed,
    Denied,
    Expired,
}

impl SwitchRequestStatus {
    pub(crate) fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Denied | Self::Expired
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExposureChange {
    ExpandToPublic,
    NarrowToTailnet,
    SamePublic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchPromptEvent {
    Requested,
    Drained,
    Updated,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwitchRequestInput {
    pub provider: String,
    #[serde(default)]
    pub https_port: Option<u16>,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ConnectionSwitchView {
    pub id: String,
    pub token_id: String,
    pub muse_name: Option<String>,
    pub previous_muse_name: Option<String>,
    pub token_note: String,
    pub token_hint: String,
    pub from_provider: &'static str,
    pub from_exposure: &'static str,
    pub from_https_port: Option<u16>,
    pub to_provider: &'static str,
    pub to_exposure: &'static str,
    pub to_https_port: Option<u16>,
    pub exposure_change: ExposureChange,
    pub address_will_change: bool,
    pub reason: String,
    pub created_at: String,
    pub expires_at_ms: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct SwitchStatusView {
    pub request_id: String,
    pub status: SwitchRequestStatus,
    pub from_provider: &'static str,
    pub to_provider: &'static str,
    pub to_https_port: Option<u16>,
    pub exposure_change: ExposureChange,
    pub address_will_change: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_in_sec: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SwitchAccepted {
    pub request_id: String,
    pub status: SwitchRequestStatus,
    pub from_provider: &'static str,
    pub to_provider: &'static str,
    pub to_https_port: Option<u16>,
    pub exposure_change: ExposureChange,
    pub address_will_change: bool,
    pub expires_in_sec: u64,
    pub message: &'static str,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SwitchSubmitError {
    Invalid(String),
    AlreadyActive,
    TailscaleNotReady,
    CloudflareNotConfigured { cloudflared_cli_ready: bool },
    PendingExists { retry_after_sec: u64 },
    RateLimited,
}

pub(crate) enum ResolvedSwitch {
    Denied(ConnectionSwitchView),
    Approved {
        view: ConnectionSwitchView,
        target: ProviderSettings,
    },
}

struct PendingEntry {
    view: ConnectionSwitchView,
    target: ProviderSettings,
    expires_at: Instant,
}

struct HistoryRecord {
    id: String,
    token_id: String,
    status: SwitchRequestStatus,
    from_provider: &'static str,
    to_provider: &'static str,
    to_https_port: Option<u16>,
    exposure_change: ExposureChange,
    address_will_change: bool,
    expires_at: Option<Instant>,
    error: Option<String>,
    updated_at: Instant,
}

impl HistoryRecord {
    fn to_view(&self, now: Instant) -> SwitchStatusView {
        let expires_in_sec = if self.status == SwitchRequestStatus::AwaitingConfirmation {
            self.expires_at
                .map(|exp| exp.saturating_duration_since(now).as_secs())
        } else {
            None
        };
        SwitchStatusView {
            request_id: self.id.clone(),
            status: self.status,
            from_provider: self.from_provider,
            to_provider: self.to_provider,
            to_https_port: self.to_https_port,
            exposure_change: self.exposure_change,
            address_will_change: self.address_will_change,
            expires_in_sec,
            error: self.error.clone(),
        }
    }
}

#[derive(Default)]
struct State {
    pending: Option<PendingEntry>,
    applying_id: Option<String>,
    records: VecDeque<HistoryRecord>,
    rate_hits: HashMap<String, (Instant, u32)>,
}

impl State {
    fn prune(&mut self, now: Instant) -> bool {
        let mut drained = false;
        if let Some(pending) = self.pending.as_ref()
            && now >= pending.expires_at
        {
            let expired_id = pending.view.id.clone();
            self.pending = None;
            drained = true;
            if let Some(rec) = self.records.iter_mut().find(|r| r.id == expired_id)
                && rec.status == SwitchRequestStatus::AwaitingConfirmation
            {
                rec.status = SwitchRequestStatus::Expired;
                rec.expires_at = None;
                rec.updated_at = now;
            }
        }
        while self.records.len() > MAX_RETAINED_RECORDS {
            if self.records.front().is_some_and(|r| r.status.is_terminal()) {
                self.records.pop_front();
            } else {
                break;
            }
        }
        self.records.retain(|r| {
            !r.status.is_terminal()
                || now.saturating_duration_since(r.updated_at) < SWITCH_RETENTION
        });
        drained
    }

    fn check_rate_limit(&mut self, token_id: &str, now: Instant) -> bool {
        let entry = self
            .rate_hits
            .entry(token_id.to_owned())
            .or_insert((now, 0));
        if now.saturating_duration_since(entry.0) >= SWITCH_RATE_WINDOW {
            *entry = (now, 0);
        }
        entry.1 += 1;
        entry.1 <= SWITCH_RATE_LIMIT
    }
}

pub(crate) struct ConnectionSwitchRuntime {
    state: Mutex<State>,
    notifier: OnceLock<Arc<dyn Fn(SwitchPromptEvent) + Send + Sync>>,
}

impl ConnectionSwitchRuntime {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State::default()),
            notifier: OnceLock::new(),
        })
    }

    pub(crate) fn attach_notifier(&self, notifier: Arc<dyn Fn(SwitchPromptEvent) + Send + Sync>) {
        let _ = self.notifier.set(notifier);
    }

    fn notify(&self, event: SwitchPromptEvent) {
        if let Some(cb) = self.notifier.get() {
            cb(event);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn submit(
        &self,
        principal: &AgentPrincipal,
        input: SwitchRequestInput,
        current: &ProviderSettings,
        saved_cloudflare: Option<&SavedCloudflareSettings>,
        tailscale_cli_ready: bool,
        cloudflared_cli_ready: bool,
    ) -> Result<SwitchAccepted, SwitchSubmitError> {
        let reason = sanitize_reason(&input.reason)?;
        let target_kind = parse_target_provider(&input.provider)?;
        let target = build_target_provider(
            target_kind,
            input.https_port,
            current,
            saved_cloudflare,
            tailscale_cli_ready,
            cloudflared_cli_ready,
        )?;
        tunnel::validate_provider(&target).map_err(SwitchSubmitError::Invalid)?;

        let same_kind = current.kind == target.kind;
        let same_port = match target.kind {
            ProviderKind::CloudflareNamed => true,
            ProviderKind::Tailscale | ProviderKind::TailscaleServe => {
                current.effective_https_port() == target.effective_https_port()
            }
        };
        if same_kind && same_port {
            return Err(SwitchSubmitError::AlreadyActive);
        }

        let now = Instant::now();
        let mut state = self.state.lock().unwrap();
        let drained = state.prune(now);

        if let Some(pending) = state.pending.as_ref() {
            let retry_after_sec = pending
                .expires_at
                .saturating_duration_since(now)
                .as_secs()
                .max(1);
            drop(state);
            if drained {
                self.notify(SwitchPromptEvent::Drained);
            }
            return Err(SwitchSubmitError::PendingExists { retry_after_sec });
        }
        if state.applying_id.is_some() {
            drop(state);
            if drained {
                self.notify(SwitchPromptEvent::Drained);
            }
            return Err(SwitchSubmitError::PendingExists { retry_after_sec: 5 });
        }
        if !state.check_rate_limit(&principal.token_id, now) {
            drop(state);
            if drained {
                self.notify(SwitchPromptEvent::Drained);
            }
            return Err(SwitchSubmitError::RateLimited);
        }

        let id = format!("sw_{}", &token::generate()[..20]);
        let (from_provider, from_exposure, from_https_port) = provider_descriptor(current);
        let (to_provider, to_exposure, to_https_port) = provider_descriptor(&target);
        let exposure_change = match (from_exposure, to_exposure) {
            ("tailnet", "public") => ExposureChange::ExpandToPublic,
            ("public", "tailnet") => ExposureChange::NarrowToTailnet,
            _ => ExposureChange::SamePublic,
        };
        let address_will_change = (current.kind == ProviderKind::CloudflareNamed)
            != (target.kind == ProviderKind::CloudflareNamed)
            || (current.kind.is_tailscale()
                && target.kind.is_tailscale()
                && current.effective_https_port() != target.effective_https_port());

        let ttl = Duration::from_secs(SWITCH_CONFIRM_TTL_SECS);
        let expires_at = now + ttl;
        let expires_at_ms = epoch_ms_after(ttl);
        let view = ConnectionSwitchView {
            id: id.clone(),
            token_id: principal.token_id.clone(),
            muse_name: principal.muse_name.clone(),
            previous_muse_name: principal.previous_muse_name.clone(),
            token_note: principal.note.clone(),
            token_hint: principal.token_hint.clone(),
            from_provider,
            from_exposure,
            from_https_port,
            to_provider,
            to_exposure,
            to_https_port,
            exposure_change,
            address_will_change,
            reason,
            created_at: now_iso(),
            expires_at_ms,
        };
        state.pending = Some(PendingEntry {
            view,
            target,
            expires_at,
        });
        state.records.push_back(HistoryRecord {
            id: id.clone(),
            token_id: principal.token_id.clone(),
            status: SwitchRequestStatus::AwaitingConfirmation,
            from_provider,
            to_provider,
            to_https_port,
            exposure_change,
            address_will_change,
            expires_at: Some(expires_at),
            error: None,
            updated_at: now,
        });
        drop(state);
        self.notify(SwitchPromptEvent::Requested);

        Ok(SwitchAccepted {
            request_id: id,
            status: SwitchRequestStatus::AwaitingConfirmation,
            from_provider,
            to_provider,
            to_https_port,
            exposure_change,
            address_will_change,
            expires_in_sec: SWITCH_CONFIRM_TTL_SECS,
            message: "Awaiting local confirmation on MuseLink desktop. Current connection remains active until confirmed.",
        })
    }

    pub(crate) fn pending_view(&self) -> Option<ConnectionSwitchView> {
        let now = Instant::now();
        let mut state = self.state.lock().unwrap();
        let drained = state.prune(now);
        let view = state.pending.as_ref().map(|p| p.view.clone());
        drop(state);
        if drained {
            self.notify(SwitchPromptEvent::Drained);
        }
        view
    }

    pub(crate) fn has_pending(&self) -> bool {
        self.pending_view().is_some()
    }

    /// 供 `GET /agent/v1/connection` 返回的脱敏摘要（不暴露发起令牌、原因或请求 ID）。
    pub(crate) fn pending_posture_summary(&self) -> Option<Value> {
        let now = Instant::now();
        let mut state = self.state.lock().unwrap();
        let drained = state.prune(now);
        let summary = if let Some(pending) = state.pending.as_ref() {
            Some(json!({
                "status": SwitchRequestStatus::AwaitingConfirmation,
                "target_provider": pending.view.to_provider,
                "target_https_port": pending.view.to_https_port,
                "expires_in_sec": pending.expires_at.saturating_duration_since(now).as_secs(),
            }))
        } else if let Some(applying_id) = state.applying_id.as_deref()
            && let Some(rec) = state.records.iter().find(|r| r.id == applying_id)
        {
            Some(json!({
                "status": SwitchRequestStatus::Applying,
                "target_provider": rec.to_provider,
                "target_https_port": rec.to_https_port,
            }))
        } else {
            None
        };
        drop(state);
        if drained {
            self.notify(SwitchPromptEvent::Drained);
        }
        summary
    }

    pub(crate) fn get_status_for(&self, token_id: &str, id: &str) -> Option<SwitchStatusView> {
        let now = Instant::now();
        let mut state = self.state.lock().unwrap();
        let drained = state.prune(now);
        let view = state
            .records
            .iter()
            .find(|r| r.id == id && r.token_id == token_id)
            .map(|r| r.to_view(now));
        drop(state);
        if drained {
            self.notify(SwitchPromptEvent::Drained);
        }
        view
    }

    pub(crate) fn begin_resolve(&self, id: &str, approve: bool) -> Option<ResolvedSwitch> {
        let now = Instant::now();
        let mut state = self.state.lock().unwrap();
        let drained = state.prune(now);
        let matches_pending = state.pending.as_ref().is_some_and(|p| p.view.id == id);
        if !matches_pending {
            drop(state);
            if drained {
                self.notify(SwitchPromptEvent::Drained);
            }
            return None;
        }
        let pending = state.pending.take().unwrap();
        let resolved = if approve {
            state.applying_id = Some(id.to_owned());
            if let Some(rec) = state.records.iter_mut().find(|r| r.id == id) {
                rec.status = SwitchRequestStatus::Applying;
                rec.expires_at = None;
                rec.updated_at = now;
            }
            ResolvedSwitch::Approved {
                view: pending.view,
                target: pending.target,
            }
        } else {
            if let Some(rec) = state.records.iter_mut().find(|r| r.id == id) {
                rec.status = SwitchRequestStatus::Denied;
                rec.expires_at = None;
                rec.error = Some("denied by user".into());
                rec.updated_at = now;
            }
            ResolvedSwitch::Denied(pending.view)
        };
        drop(state);
        self.notify(SwitchPromptEvent::Drained);
        Some(resolved)
    }

    pub(crate) fn finish_apply(&self, id: &str, result: Result<(), String>) {
        let now = Instant::now();
        let mut state = self.state.lock().unwrap();
        if state.applying_id.as_deref() == Some(id) {
            state.applying_id = None;
        }
        if let Some(rec) = state.records.iter_mut().find(|r| r.id == id) {
            match result {
                Ok(()) => {
                    rec.status = SwitchRequestStatus::Completed;
                    rec.error = None;
                }
                Err(err) => {
                    let (clean, _) = sanitize_diagnostic_text(&err, true, 240);
                    rec.status = SwitchRequestStatus::Failed;
                    rec.error = Some(clean);
                }
            }
            rec.updated_at = now;
        }
        drop(state);
        self.notify(SwitchPromptEvent::Updated);
    }

    pub(crate) fn abort_token(&self, token_id: &str, reason: &str) {
        let now = Instant::now();
        let mut state = self.state.lock().unwrap();
        let mut drained = state.prune(now);
        if state
            .pending
            .as_ref()
            .is_some_and(|p| p.view.token_id == token_id)
        {
            let pending = state.pending.take().unwrap();
            drained = true;
            if let Some(rec) = state.records.iter_mut().find(|r| r.id == pending.view.id) {
                rec.status = SwitchRequestStatus::Denied;
                rec.expires_at = None;
                rec.error = Some(reason.to_owned());
                rec.updated_at = now;
            }
        }
        drop(state);
        if drained {
            self.notify(SwitchPromptEvent::Drained);
        }
    }

    pub(crate) fn abort_pending(&self, reason: &str) {
        let now = Instant::now();
        let mut state = self.state.lock().unwrap();
        let mut drained = state.prune(now);
        if let Some(pending) = state.pending.take() {
            drained = true;
            if let Some(rec) = state.records.iter_mut().find(|r| r.id == pending.view.id) {
                rec.status = SwitchRequestStatus::Denied;
                rec.expires_at = None;
                rec.error = Some(reason.to_owned());
                rec.updated_at = now;
            }
        }
        drop(state);
        if drained {
            self.notify(SwitchPromptEvent::Drained);
        }
    }
}

pub(crate) fn provider_descriptor(
    settings: &ProviderSettings,
) -> (&'static str, &'static str, Option<u16>) {
    match settings.kind {
        ProviderKind::Tailscale => (
            "tailscale_funnel",
            "public",
            Some(settings.effective_https_port()),
        ),
        ProviderKind::TailscaleServe => (
            "tailscale_serve",
            "tailnet",
            Some(settings.effective_https_port()),
        ),
        ProviderKind::CloudflareNamed => ("cloudflare_named", "public", None),
    }
}

pub(crate) fn cloudflare_setup_guidance(cloudflared_cli_ready: bool) -> Value {
    json!({
        "error": "cloudflare_not_configured",
        "message": "Cloudflare Named Tunnel is not configured on this computer. Guide the user to configure it locally in MuseLink (Connection tab); never ask the user to send Cloudflare credentials or tokens in chat.",
        "cloudflared_cli_ready": cloudflared_cli_ready,
        "manual_setup_required": true,
        "steps": [
            "Install cloudflared on this computer if it is not installed yet.",
            "Open MuseLink -> Connection -> Connection method, and choose Cloudflare Named Tunnel.",
            "Use the local Named Tunnel wizard in MuseLink to authorize in the browser (cloudflared tunnel login), choose or create a tunnel, enter your hostname, and bind DNS.",
            "Click Apply and Switch locally in MuseLink, then update the Custom Connector HTTPS base URL in Muse."
        ]
    })
}

pub(crate) fn tailscale_setup_guidance() -> Value {
    json!({
        "error": "tailscale_not_ready",
        "message": "Tailscale CLI is not installed or not detected on this computer. Ask the user to install and sign in to Tailscale locally before switching.",
        "tailscale_cli_ready": false,
        "manual_setup_required": true,
        "steps": [
            "Install Tailscale on this computer and sign in.",
            "Ensure MagicDNS and HTTPS Certificates are enabled in the Tailscale admin console (DNS page).",
            "For Tailscale Funnel (public HTTPS), also ensure Funnel is enabled in the Tailnet ACL policy.",
            "Retry switching after Tailscale is ready."
        ]
    })
}

fn is_bidi_or_invisible_spoof(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

fn sanitize_reason(raw: &str) -> Result<String, SwitchSubmitError> {
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if count == 0 || count > MAX_REASON_CHARS {
        return Err(SwitchSubmitError::Invalid(
            "reason must be 1 to 240 characters".into(),
        ));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || is_bidi_or_invisible_spoof(c))
    {
        return Err(SwitchSubmitError::Invalid(
            "reason contains disallowed control characters".into(),
        ));
    }
    Ok(trimmed.to_owned())
}

fn parse_target_provider(raw: &str) -> Result<ProviderKind, SwitchSubmitError> {
    match raw.trim() {
        "tailscale_funnel" => Ok(ProviderKind::Tailscale),
        "tailscale_serve" => Ok(ProviderKind::TailscaleServe),
        "cloudflare_named" => Ok(ProviderKind::CloudflareNamed),
        _ => Err(SwitchSubmitError::Invalid(
            "provider must be tailscale_serve, tailscale_funnel, or cloudflare_named".into(),
        )),
    }
}

fn build_target_provider(
    kind: ProviderKind,
    requested_port: Option<u16>,
    current: &ProviderSettings,
    saved_cloudflare: Option<&SavedCloudflareSettings>,
    tailscale_cli_ready: bool,
    cloudflared_cli_ready: bool,
) -> Result<ProviderSettings, SwitchSubmitError> {
    match kind {
        ProviderKind::Tailscale => {
            if !tailscale_cli_ready {
                return Err(SwitchSubmitError::TailscaleNotReady);
            }
            let port = match requested_port {
                Some(p) => p,
                None if current.kind.is_tailscale()
                    && matches!(current.effective_https_port(), 443 | 8443 | 10000) =>
                {
                    current.effective_https_port()
                }
                None => 443,
            };
            if !matches!(port, 443 | 8443 | 10000) {
                return Err(SwitchSubmitError::Invalid(
                    "Tailscale Funnel only supports HTTPS port 443, 8443, or 10000".into(),
                ));
            }
            Ok(ProviderSettings {
                kind: ProviderKind::Tailscale,
                tunnel_id: String::new(),
                hostname: String::new(),
                https_port: port,
            })
        }
        ProviderKind::TailscaleServe => {
            if !tailscale_cli_ready {
                return Err(SwitchSubmitError::TailscaleNotReady);
            }
            let port = match requested_port {
                Some(0) => {
                    return Err(SwitchSubmitError::Invalid(
                        "https_port must be between 1 and 65535".into(),
                    ));
                }
                Some(p) => p,
                None if current.kind.is_tailscale() => current.effective_https_port(),
                None => 443,
            };
            Ok(ProviderSettings {
                kind: ProviderKind::TailscaleServe,
                tunnel_id: String::new(),
                hostname: String::new(),
                https_port: port,
            })
        }
        ProviderKind::CloudflareNamed => {
            if requested_port.is_some() {
                return Err(SwitchSubmitError::Invalid(
                    "https_port is not supported for cloudflare_named".into(),
                ));
            }
            let Some(cf) = saved_cloudflare.filter(|_| cloudflared_cli_ready) else {
                return Err(SwitchSubmitError::CloudflareNotConfigured {
                    cloudflared_cli_ready,
                });
            };
            let settings = ProviderSettings {
                kind: ProviderKind::CloudflareNamed,
                tunnel_id: cf.tunnel_id.trim().to_owned(),
                hostname: cf.hostname.trim().to_owned(),
                https_port: 443,
            };
            if tunnel::validate_provider(&settings).is_err() {
                return Err(SwitchSubmitError::CloudflareNotConfigured {
                    cloudflared_cli_ready,
                });
            }
            Ok(settings)
        }
    }
}

fn epoch_ms_after(delta: Duration) -> u64 {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    now_ms
        .saturating_add(delta.as_millis())
        .min(u64::MAX as u128) as u64
}
