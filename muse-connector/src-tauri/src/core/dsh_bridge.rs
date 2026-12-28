//! DeepSeek Harness (`dsh`) headless bridge helpers.
//!
//! DSH keeps its desktop settings (model providers, the default model, MCP
//! servers) in the `desktop` profile's patch file. The shipped `headless`
//! profile disables the credential services and has no provider routes of its
//! own, so a bare `dsh --profile headless` cannot authenticate. For a managed
//! run we build a temporary `--patch` overlay that:
//!   * copies the desktop profile's `llm-pi-ai` provider block (no secrets in
//!     the file: providers reference `apiKeyEnv` names),
//!   * re-enables the stored-credential services,
//!   * applies the per-run model selection, and
//!   * inserts a `dsh-mcp-client` entry pointing at MuseLink's loopback MCP.
//!
//! The MCP bearer token is never written to disk: the overlay reads
//! `process.env.MUSELINK_DSH_MCP_TOKEN`, which the runner injects per process.

use std::path::{Path, PathBuf};

pub(crate) const DSH_MCP_TOKEN_ENV: &str = "MUSELINK_DSH_MCP_TOKEN";

/// `$DSH_HOME` when set, otherwise `~/.dsh`.
pub(crate) fn dsh_home() -> Option<PathBuf> {
    if let Some(raw) = std::env::var_os("DSH_HOME")
        && !raw.is_empty()
    {
        return Some(PathBuf::from(raw));
    }
    let home = if cfg!(windows) {
        std::env::var_os("USERPROFILE").map(PathBuf::from)
    } else {
        std::env::var_os("HOME").map(PathBuf::from)
    };
    home.map(|h| h.join(".dsh"))
}

fn desktop_profile_patch_path() -> Option<PathBuf> {
    dsh_home().map(|home| {
        home.join("profiles")
            .join("desktop")
            .join("cordis.patch.yml")
    })
}

fn desktop_profile_patch_text() -> Option<String> {
    let path = desktop_profile_patch_path()?;
    let meta = std::fs::metadata(&path).ok()?;
    if meta.len() > 1024 * 1024 {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// Extract one top-level `- id: <id>` entry from a DSH patch-list document.
/// The returned slice keeps the original indentation and trailing newline.
pub(crate) fn patch_block<'a>(text: &'a str, id: &str) -> Option<&'a str> {
    let needle = format!("- id: {id}");
    let mut start: Option<usize> = None;
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        if start.is_none() {
            if bare.trim_end() == needle {
                start = Some(offset);
            }
        } else if bare.starts_with("- ") {
            return Some(&text[start.unwrap_or(0)..offset]);
        }
        offset += line.len();
    }
    start.map(|s| &text[s..])
}

fn strip_quotes(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 {
        let bytes = trimmed.as_bytes();
        if (bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[bytes.len() - 1] == b'\'')
        {
            return trimmed[1..trimmed.len() - 1].to_owned();
        }
    }
    trimmed.to_owned()
}

/// Read a simple scalar field from a block (first `key: value` line).
pub(crate) fn scalar_from_block(block: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}:");
    for line in block.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(&prefix) {
            let value = rest.trim();
            if value.is_empty() || value.starts_with('|') || value.starts_with('>') {
                continue;
            }
            return Some(strip_quotes(value));
        }
    }
    None
}

/// Find which provider declares `model` inside the copied `llm-pi-ai` block.
/// Provider names sit at six-space indentation, model ids at ten-space `- id:`.
pub(crate) fn provider_for_model(block: &str, model: &str) -> Option<String> {
    let mut provider: Option<String> = None;
    for raw in block.lines() {
        let line = raw.trim_end();
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim();
        if indent == 6 && trimmed.ends_with(':') && !trimmed.starts_with('-') {
            provider = Some(strip_quotes(trimmed.trim_end_matches(':')));
        } else if indent == 10
            && let Some(rest) = trimmed.strip_prefix("- id:")
        {
            if strip_quotes(rest) == model {
                return provider;
            }
        }
    }
    None
}

/// All model ids declared by the desktop profile's `llm-pi-ai` providers.
pub(crate) fn desktop_model_ids() -> Vec<String> {
    let Some(text) = desktop_profile_patch_text() else {
        return Vec::new();
    };
    let Some(block) = patch_block(&text, "llm-pi-ai") else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for raw in block.lines() {
        let line = raw.trim_end();
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim();
        if indent == 10
            && let Some(rest) = trimmed.strip_prefix("- id:")
        {
            let id = strip_quotes(rest);
            if !id.is_empty() && !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    ids
}

/// Reasoning-effort option keys declared per model in the desktop provider block.
pub(crate) fn desktop_effort_options() -> std::collections::BTreeMap<String, Vec<String>> {
    let mut out = std::collections::BTreeMap::new();
    let Some(text) = desktop_profile_patch_text() else {
        return out;
    };
    let Some(block) = patch_block(&text, "llm-pi-ai") else {
        return out;
    };
    let mut current: Option<String> = None;
    let mut in_efforts = false;
    let mut effort_indent = 0usize;
    for raw in block.lines() {
        let line = raw.trim_end();
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim();
        if indent == 10 {
            in_efforts = false;
            current = trimmed
                .strip_prefix("- id:")
                .map(strip_quotes)
                .filter(|id| !id.is_empty());
            continue;
        }
        let Some(model) = current.as_ref() else {
            continue;
        };
        if indent == 12 && trimmed.starts_with("reasoningEfforts:") {
            in_efforts = true;
            effort_indent = indent;
            out.entry(model.clone()).or_insert_with(Vec::new);
            continue;
        }
        if in_efforts && indent > effort_indent {
            if let Some((key, _)) = trimmed.split_once(':') {
                let key = strip_quotes(key);
                if !key.is_empty() {
                    let values = out.entry(model.clone()).or_default();
                    if !values.contains(&key) {
                        values.push(key);
                    }
                }
            }
        } else if in_efforts && indent <= effort_indent && !trimmed.is_empty() {
            in_efforts = false;
        }
    }
    out
}

/// The desktop profile's current default selection, if any.
pub(crate) fn desktop_default_model() -> Option<(String, String, Option<String>)> {
    let text = desktop_profile_patch_text()?;
    let block = patch_block(&text, "agent-default-model")?;
    let provider = scalar_from_block(block, "provider")?;
    let model = scalar_from_block(block, "model")?;
    let effort = scalar_from_block(block, "reasoningEffort");
    Some((provider, model, effort))
}

pub(crate) struct DshPatchOptions<'a> {
    pub mcp_endpoint: Option<&'a str>,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
}

fn yaml_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into())
}

/// Build the per-run overlay. Pure function so it can be unit tested.
pub(crate) fn build_patch(options: &DshPatchOptions<'_>) -> String {
    let desktop = desktop_profile_patch_text();
    let provider_block = desktop
        .as_deref()
        .and_then(|text| patch_block(text, "llm-pi-ai"));
    let default_block = desktop
        .as_deref()
        .and_then(|text| patch_block(text, "agent-default-model"));

    let mut out = String::new();
    if let Some(block) = provider_block {
        out.push_str(block.trim_end());
        out.push_str("\n\n");
    }

    // The headless profile disables the credential store; re-enable the same
    // services the desktop app uses so stored provider keys resolve.
    out.push_str(
        "- id: credentials\n  disabled: false\n\
         - id: authorization\n  disabled: false\n\
         - id: deepseek-account\n  disabled: false\n",
    );
    // The composed sandbox/approval defaults can fail to match a shipped preset
    // (for example when the host deployment sets the approval policy to "never"),
    // and the permission service then refuses to construct before CLI options are
    // applied. Name the default preset explicitly so `--permission-mode` works.
    out.push_str("- id: permission\n  config:\n    defaultPreset: workspace-write\n");

    let requested_model = options.model.map(str::trim).filter(|m| !m.is_empty());
    let requested_effort = options.effort.map(str::trim).filter(|e| !e.is_empty());
    let default_provider = default_block.and_then(|b| scalar_from_block(b, "provider"));
    let default_model = default_block.and_then(|b| scalar_from_block(b, "model"));
    let default_effort = default_block.and_then(|b| scalar_from_block(b, "reasoningEffort"));
    // With no explicit selection, mirror the desktop app's default route; the
    // headless bundle default (deepseek-official) has no credentials of its own.
    let model = requested_model.map(str::to_owned).or(default_model.clone());
    if let Some(model) = model {
        let provider = provider_block
            .and_then(|block| provider_for_model(block, &model))
            .or(default_provider)
            .unwrap_or_else(|| "deepseek-official".to_owned());
        let effort = match requested_effort {
            Some(effort) => Some(effort.to_owned()),
            None if default_model.as_deref() == Some(model.as_str()) => default_effort,
            None => None,
        };
        out.push_str("- id: agent-default-model\n  config:\n");
        out.push_str(&format!("    provider: {}\n", yaml_string(&provider)));
        out.push_str(&format!("    model: {}\n", yaml_string(&model)));
        if let Some(effort) = effort {
            out.push_str(&format!("    reasoningEffort: {}\n", yaml_string(&effort)));
        }
    }

    if let Some(endpoint) = options.mcp_endpoint {
        out.push_str(
            "- insert:\n    - id: muselink-mcp\n      name: '@deepseek-ai/dsh-mcp-client'\n      config:\n        serverName: muselink\n        transport: streamable-http\n",
        );
        out.push_str(&format!("        url: {}\n", yaml_string(endpoint)));
        out.push_str(
            "        headers:\n          Authorization: !!js '`Bearer ${process.env.MUSELINK_DSH_MCP_TOKEN}`'\n        startupTimeoutMs: 5000\n",
        );
    }
    out
}

fn safe_task_file_stem(task_id: &str) -> String {
    task_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub(crate) fn write_patch_file(task_id: &str, patch: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("muselink-dsh");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("failed to create DSH patch directory: {e}"))?;
    let path = dir.join(format!("{}.patch.yml", safe_task_file_stem(task_id)));
    std::fs::write(&path, patch).map_err(|e| format!("failed to write DSH patch: {e}"))?;
    Ok(path)
}

/// Locate the CLI entry (`lib/bin.js`) shipped inside the DSH desktop app.
/// `exe` is the Electron host executable (`DeepSeek Harness.exe` on Windows).
pub(crate) fn dsh_desktop_bin_js(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    let rel = [
        "resources/app/dsh/node_modules/@deepseek-ai/dsh/lib/bin.js",
        "../Resources/app/dsh/node_modules/@deepseek-ai/dsh/lib/bin.js",
    ];
    rel.iter().map(|r| dir.join(r)).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_block_extracts_top_level_entry_only() {
        let text = "- id: llm-pi-ai\n  config:\n    providers:\n      qwen:\n        models:\n          - id: m1\n- id: ui-chat\n  config: {}\n";
        let block = patch_block(text, "llm-pi-ai").unwrap();
        assert!(block.contains("qwen:"));
        assert!(!block.contains("ui-chat"));
        assert!(patch_block(text, "missing").is_none());
    }

    #[test]
    fn provider_for_model_uses_indentation() {
        let block = "- id: llm-pi-ai\n  config:\n    providers:\n      qwen:\n        models:\n          - id: a\n          - id: b\n      other:\n        models:\n          - id: c\n";
        assert_eq!(provider_for_model(block, "a").as_deref(), Some("qwen"));
        assert_eq!(provider_for_model(block, "c").as_deref(), Some("other"));
        assert_eq!(provider_for_model(block, "missing"), None);
    }

    #[test]
    fn build_patch_includes_mcp_and_model() {
        let patch = build_patch(&DshPatchOptions {
            mcp_endpoint: Some("http://127.0.0.1:18796/mcp"),
            model: Some("some-model"),
            effort: Some("max"),
        });
        assert!(patch.contains("serverName: muselink"));
        assert!(patch.contains("MUSELINK_DSH_MCP_TOKEN"));
        assert!(patch.contains("model: \"some-model\""));
        assert!(patch.contains("reasoningEffort: \"max\""));
        assert!(patch.contains("credentials"));
        assert!(patch.contains("defaultPreset: workspace-write"));
    }
}
