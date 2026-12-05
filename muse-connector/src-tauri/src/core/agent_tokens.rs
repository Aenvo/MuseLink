//! 多命名 Agent 令牌存储、SHA-256 哈希鉴权、权限交集与 Muse 名称同步校验。

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use super::access::{Operation, reject_reparse_ancestors};
use super::audit::now_iso;
use super::token;

pub(crate) const AGENT_TOKENS_FILE: &str = "agent-tokens.json";
pub(crate) const LEGACY_AGENT_TOKEN_FILE: &str = "agent-token";
pub(crate) const AGENT_TOKEN_PREFIX: &str = "mfa_";
pub(crate) const MAX_AGENT_TOKENS: usize = 32;
pub(crate) const LEGACY_DEFAULT_TOKEN_ID: &str = "legacy-default";

const STORE_VERSION: u32 = 1;
const MAX_STORE_BYTES: u64 = 256 * 1024;
const MAX_NOTE_CHARS: usize = 48;
const MAX_MUSE_NAME_CHARS: usize = 32;
const IDENTITY_RATE_WINDOW: Duration = Duration::from_secs(60);
const IDENTITY_RATE_LIMIT: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentTokenScopes {
    pub search: bool,
    pub read: bool,
    pub write: bool,
    pub exec: bool,
}

impl Default for AgentTokenScopes {
    fn default() -> Self {
        Self {
            search: true,
            read: true,
            write: true,
            exec: true,
        }
    }
}

impl AgentTokenScopes {
    pub fn permits(self, op: Operation) -> bool {
        match op {
            Operation::Search => self.search,
            Operation::Read => self.read,
            Operation::Write => self.write,
        }
    }

    pub fn any_enabled(self) -> bool {
        self.search || self.read || self.write || self.exec
    }
}

/// CONV-P08 (D-T02), final model (Bos, 2026-12-04): per-token command
/// execution mode, settable only from the local desktop GUI
/// (AgentTokenUpdate via the Tauri command) - never through the agent
/// API. The mode is the SANDBOX axis only: Sandboxed jobs always run
/// sandboxed, FullAccess jobs always run unsandboxed. It never
/// approves anything; approval is the separate Turbo axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ExecMode {
    #[default]
    Sandboxed,
    FullAccess,
}

impl ExecMode {
    pub(crate) fn is_full_access(self) -> bool {
        matches!(self, Self::FullAccess)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentTokenRecord {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muse_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_muse_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muse_name_updated_at: Option<String>,
    #[serde(default)]
    pub note: String,
    pub token_hash: String,
    pub token_hint: String,
    pub enabled: bool,
    pub scopes: AgentTokenScopes,
    #[serde(default)]
    pub exec_mode: ExecMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roots: Option<BTreeSet<String>>,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentTokenStore {
    version: u32,
    tokens: Vec<AgentTokenRecord>,
}

#[derive(Debug, Clone)]
pub(crate) struct LoadedAgentToken {
    pub record: AgentTokenRecord,
    pub digest: [u8; 32],
}

#[derive(Debug, Clone)]
pub(crate) struct AgentPrincipal {
    pub token_id: String,
    pub muse_name: Option<String>,
    pub previous_muse_name: Option<String>,
    pub note: String,
    pub token_hint: String,
    pub scopes: AgentTokenScopes,
    pub exec_mode: ExecMode,
    pub roots: Option<BTreeSet<String>>,
}

impl AgentPrincipal {
    pub(crate) fn from_record(record: &AgentTokenRecord) -> Self {
        Self {
            token_id: record.id.clone(),
            muse_name: record.muse_name.clone(),
            previous_muse_name: record.previous_muse_name.clone(),
            note: record.note.clone(),
            token_hint: record.token_hint.clone(),
            scopes: record.scopes,
            exec_mode: record.exec_mode,
            roots: record.roots.clone(),
        }
    }

    pub(crate) fn allows_operation(&self, op: Operation) -> bool {
        self.scopes.permits(op)
    }

    pub(crate) fn allows_exec(&self) -> bool {
        self.scopes.exec
    }

    pub(crate) fn allows_root(&self, alias: &str) -> bool {
        let Some(allowed) = self.roots.as_ref() else {
            return true;
        };
        allowed.contains(alias)
            || allowed
                .iter()
                .any(|entry| split_root_scope(entry).0 == alias)
    }

    pub(crate) fn scope_entries(&self) -> Option<&BTreeSet<String>> {
        self.roots.as_ref()
    }

    pub(crate) fn display_label(&self) -> String {
        format_token_label(self.muse_name.as_deref(), &self.note, &self.token_hint)
    }
}

pub(crate) fn format_token_label(muse_name: Option<&str>, note: &str, token_hint: &str) -> String {
    let name = muse_name.map(str::trim).filter(|s| !s.is_empty());
    let note = note.trim();
    match (name, note.is_empty()) {
        (Some(name), false) => format!("{name} ({note})"),
        (Some(name), true) => name.to_owned(),
        (None, false) => note.to_owned(),
        (None, true) => token_hint.to_owned(),
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentTokenDraft {
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub scopes: AgentTokenScopes,
    #[serde(default)]
    pub exec_mode: ExecMode,
    #[serde(default)]
    pub roots: Option<BTreeSet<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentTokenUpdate {
    #[serde(default)]
    pub note: String,
    pub enabled: bool,
    pub scopes: AgentTokenScopes,
    #[serde(default)]
    pub exec_mode: ExecMode,
    #[serde(default)]
    pub roots: Option<BTreeSet<String>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentTokenView {
    pub id: String,
    pub muse_name: Option<String>,
    pub previous_muse_name: Option<String>,
    pub muse_name_updated_at: Option<String>,
    pub note: String,
    pub token_hint: String,
    pub enabled: bool,
    pub scopes: AgentTokenScopes,
    pub exec_mode: ExecMode,
    pub roots: Option<Vec<String>>,
    pub created_at: String,
    pub last_used_at: Option<String>,
    pub effective_search: bool,
    pub effective_read: bool,
    pub effective_write: bool,
    pub effective_exec: bool,
    pub effective_roots: Vec<String>,
    pub has_effective_grant: bool,
    pub has_pending_secret: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct IssuedAgentToken {
    pub token: AgentTokenView,
    pub secret: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClientIdentityResult {
    pub name: String,
    pub previous_name: Option<String>,
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum IdentityUpdateError {
    Invalid(String),
    RateLimited,
    NotFound,
    SaveFailed,
}

#[derive(Default)]
pub(crate) struct IdentityRateLimiter {
    hits: HashMap<String, (Instant, u32)>,
}

impl IdentityRateLimiter {
    pub(crate) fn check(&mut self, token_id: &str, now: Instant) -> bool {
        let entry = self.hits.entry(token_id.to_owned()).or_insert((now, 0));
        if now.duration_since(entry.0) >= IDENTITY_RATE_WINDOW {
            *entry = (now, 0);
        }
        entry.1 += 1;
        entry.1 <= IDENTITY_RATE_LIMIT
    }
}

pub(crate) fn hash_secret(secret: &str) -> ([u8; 32], String) {
    let digest: [u8; 32] = Sha256::digest(secret.as_bytes()).into();
    let hex = digest.iter().map(|b| format!("{b:02x}")).collect();
    (digest, hex)
}

pub(crate) fn decode_hex_digest(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    let bytes = hex.as_bytes();
    for i in 0..32 {
        let hi = (bytes[i * 2] as char).to_digit(16)?;
        let lo = (bytes[i * 2 + 1] as char).to_digit(16)?;
        out[i] = ((hi << 4) | lo) as u8;
    }
    Some(out)
}

pub(crate) fn token_hint(secret: &str) -> String {
    let body = secret.strip_prefix(AGENT_TOKEN_PREFIX).unwrap_or(secret);
    if body.len() >= 8 {
        format!(
            "{AGENT_TOKEN_PREFIX}{}…{}",
            &body[..4],
            &body[body.len() - 4..]
        )
    } else {
        format!("{AGENT_TOKEN_PREFIX}…")
    }
}

pub(crate) fn generate_secret() -> (String, String, [u8; 32], String) {
    let secret = format!("{AGENT_TOKEN_PREFIX}{}", token::generate());
    let (digest, hash_hex) = hash_secret(&secret);
    let hint = token_hint(&secret);
    (secret, hash_hex, digest, hint)
}

pub(crate) fn generate_token_id() -> String {
    format!("tok_{}", &token::generate()[..12])
}

pub(crate) fn extract_bearer(header: Option<&str>) -> Option<&str> {
    header?
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub(crate) fn authenticate_index(
    tokens: &[LoadedAgentToken],
    header: Option<&str>,
) -> Option<usize> {
    let raw = extract_bearer(header)?;
    let (digest, _) = hash_secret(raw);
    let mut matched = None;
    for (idx, item) in tokens.iter().enumerate() {
        let same = item.digest.ct_eq(&digest).unwrap_u8() == 1;
        if item.record.enabled && same {
            matched = Some(idx);
        }
    }
    matched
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

pub(crate) fn sanitize_note(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.chars().count() > MAX_NOTE_CHARS {
        return Err(crate::profile::msg(
            "备注长度不能超过 48 个字符",
            "The note cannot exceed 48 characters",
            "The note cannot exceed 48 characters",
            "The note cannot exceed 48 characters",
        ));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || is_bidi_or_invisible_spoof(c))
    {
        return Err(crate::profile::msg(
            "备注包含不允许的控制字符",
            "The note contains disallowed control characters",
            "The note contains disallowed control characters",
            "The note contains disallowed control characters",
        ));
    }
    Ok(trimmed.to_owned())
}

pub(crate) fn sanitize_muse_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if count == 0 || count > MAX_MUSE_NAME_CHARS {
        return Err(crate::profile::msg(
            "Muse 名称长度须为 1 至 32 个字符",
            "The Muse name must be 1 to 32 characters",
            "The Muse name must be 1 to 32 characters",
            "The Muse name must be 1 to 32 characters",
        ));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || is_bidi_or_invisible_spoof(c))
    {
        return Err(crate::profile::msg(
            "Muse 名称包含不允许的控制字符",
            "The Muse name contains disallowed control characters",
            "The Muse name contains disallowed control characters",
            "The Muse name contains disallowed control characters",
        ));
    }
    Ok(trimmed.to_owned())
}

pub(crate) fn split_root_scope(entry: &str) -> (&str, Option<&str>) {
    match entry.split_once('/') {
        Some((alias, rel)) if !rel.is_empty() => (alias, Some(rel)),
        _ => (entry, None),
    }
}

pub(crate) fn sanitize_roots(
    roots: Option<BTreeSet<String>>,
) -> Result<Option<BTreeSet<String>>, String> {
    let Some(roots) = roots else {
        return Ok(None);
    };
    if roots.is_empty() {
        return Err(crate::profile::msg(
            "请至少选择一个授权目录，或设为跟随全局授权",
            "Select at least one authorized folder, or set it to follow the global authorization",
            "Select at least one authorized folder, or set it to follow the global authorization",
            "Select at least one authorized folder, or set it to follow the global authorization",
        ));
    }
    let mut normalized = Vec::new();
    for raw in roots {
        let trimmed = raw.trim().trim_matches('/');
        if trimmed.is_empty()
            || trimmed.len() > 512
            || trimmed.contains(['\\', ':'])
            || trimmed
                .chars()
                .any(|c| c.is_control() || is_bidi_or_invisible_spoof(c))
        {
            return Err(crate::profile::msg(
                "目录范围无效",
                "The folder scope is invalid",
                "The folder scope is invalid",
                "The folder scope is invalid",
            ));
        }
        let mut segments = Vec::new();
        for seg in trimmed.split('/') {
            if seg.is_empty() || seg == "." || seg == ".." {
                return Err(crate::profile::msg(
                    "目录范围无效",
                    "The folder scope is invalid",
                    "The folder scope is invalid",
                    "The folder scope is invalid",
                ));
            }
            segments.push(seg);
        }
        if segments[0].len() > 64 {
            return Err(crate::profile::msg(
                "目录别名无效",
                "The folder alias is invalid",
                "The folder alias is invalid",
                "The folder alias is invalid",
            ));
        }
        normalized.push(segments.join("/"));
    }
    normalized.sort();
    normalized.dedup();
    let mut cleaned = BTreeSet::new();
    for entry in normalized {
        let covered_by_parent = cleaned.iter().any(|existing: &String| {
            entry == *existing
                || entry
                    .strip_prefix(existing.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        });
        if !covered_by_parent {
            cleaned.insert(entry);
        }
    }
    Ok(Some(cleaned))
}

pub(crate) fn validate_token_record(record: &AgentTokenRecord) -> Result<[u8; 32], String> {
    if record.id.trim().is_empty() || record.id.len() > 64 {
        return Err(crate::profile::msg(
            "无效的令牌 ID",
            "Invalid token ID",
            "Invalid token ID",
            "Invalid token ID",
        ));
    }
    if let Some(name) = record.muse_name.as_deref() {
        sanitize_muse_name(name)?;
    }
    if let Some(prev) = record.previous_muse_name.as_deref() {
        sanitize_muse_name(prev)?;
    }
    sanitize_note(&record.note)?;
    sanitize_roots(record.roots.clone())?;
    decode_hex_digest(&record.token_hash).ok_or_else(|| {
        crate::profile::msg(
            "无效的令牌哈希",
            "Invalid token hash",
            "Invalid token hash",
            "Invalid token hash",
        )
    })
}

pub(crate) fn load_store(path: &Path) -> io::Result<Vec<LoadedAgentToken>> {
    if path
        .symlink_metadata()
        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
    {
        return Err(io::ErrorKind::NotFound.into());
    }
    reject_reparse_ancestors(path).map_err(io::Error::other)?;
    let bytes = token::load_bytes_limited(path, MAX_STORE_BYTES)?;
    let text = String::from_utf8(bytes).map_err(|_| io::Error::other("invalid store utf8"))?;
    let store: AgentTokenStore =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(io::Error::other)?;
    if store.version != STORE_VERSION {
        return Err(io::Error::other("unsupported agent token store version"));
    }
    if store.tokens.len() > MAX_AGENT_TOKENS {
        return Err(io::Error::other("too many agent tokens"));
    }
    let mut seen_ids = BTreeSet::new();
    let mut loaded = Vec::with_capacity(store.tokens.len());
    for record in store.tokens {
        if !seen_ids.insert(record.id.clone()) {
            return Err(io::Error::other("duplicate agent token id"));
        }
        let digest = validate_token_record(&record).map_err(io::Error::other)?;
        loaded.push(LoadedAgentToken { record, digest });
    }
    Ok(loaded)
}

pub(crate) fn save_store(path: &Path, tokens: &[LoadedAgentToken]) -> io::Result<()> {
    reject_reparse_ancestors(path).map_err(io::Error::other)?;
    let store = AgentTokenStore {
        version: STORE_VERSION,
        tokens: tokens.iter().map(|item| item.record.clone()).collect(),
    };
    let bytes = serde_json::to_vec_pretty(&store).map_err(io::Error::other)?;
    token::save_bytes(path, &bytes)
}

pub(crate) fn load_legacy_token(path: &Path) -> io::Result<String> {
    if path
        .symlink_metadata()
        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
    {
        return Err(io::ErrorKind::NotFound.into());
    }
    reject_reparse_ancestors(path).map_err(io::Error::other)?;
    let secret = token::load_limited(path, 64)?;
    if secret
        .strip_prefix(AGENT_TOKEN_PREFIX)
        .is_some_and(|value| {
            value.len() == 43
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
    {
        Ok(secret)
    } else {
        Err(io::Error::other("invalid Agent credential"))
    }
}

pub(crate) fn migrate_legacy_record(legacy_secret: &str) -> LoadedAgentToken {
    let (digest, hash_hex) = hash_secret(legacy_secret);
    LoadedAgentToken {
        record: AgentTokenRecord {
            id: LEGACY_DEFAULT_TOKEN_ID.to_owned(),
            muse_name: None,
            previous_muse_name: None,
            muse_name_updated_at: None,
            note: String::new(),
            token_hash: hash_hex,
            token_hint: token_hint(legacy_secret),
            enabled: true,
            scopes: AgentTokenScopes::default(),
            exec_mode: ExecMode::Sandboxed,
            roots: None,
            created_at: now_iso(),
            last_used_at: None,
        },
        digest,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_record_without_exec_mode_defaults_to_sandboxed() {
        // CONV-P08: stores written before exec_mode existed must load
        // with the historical behavior - Sandboxed - never FullAccess.
        let legacy = r#"{
            "id": "tok_legacy",
            "note": "",
            "token_hash": "x",
            "token_hint": "hint",
            "enabled": true,
            "scopes": {"search": true, "read": true, "write": true, "exec": true},
            "created_at": "2026-01-01T00:00:00Z"
        }"#;
        let record: AgentTokenRecord = serde_json::from_str(legacy).unwrap();
        assert_eq!(record.exec_mode, ExecMode::Sandboxed);
        assert!(!record.exec_mode.is_full_access());
        let full = legacy.replace(
            "\"created_at\"",
            "\"exec_mode\": \"full_access\", \"created_at\"",
        );
        let record: AgentTokenRecord = serde_json::from_str(&full).unwrap();
        assert_eq!(record.exec_mode, ExecMode::FullAccess);
    }
}
