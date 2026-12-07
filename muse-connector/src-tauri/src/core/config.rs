//! 沿用 Python 版 `~/.muse-bridge/config.json` 的路径、字段和默认值。
//! 写回 UTF-8 无 BOM；严格字段类型与现存绝对目录校验属于有意收紧。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_PORT: u16 = 18790;

pub const DEFAULT_EXEC_CONCURRENCY_LIMIT: usize = 8;
pub const MIN_EXEC_CONCURRENCY_LIMIT: usize = 1;
pub const MAX_EXEC_CONCURRENCY_LIMIT: usize = 32;

pub const MIN_EXEC_MEMORY_LIMIT_MB: u64 = 512;
pub const MAX_EXEC_MEMORY_LIMIT_MB: u64 = 262_144;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeConfig {
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_exec_concurrency_limit")]
    pub exec_concurrency_limit: usize,
    /// 可选的本机沙箱命令内存提交上限（MiB，仅限本地 `config.json` 配置）：
    /// - 未配置（`None`）：按主机物理内存动态选择安全默认值（4–16 GiB）；
    /// - `Some(0)`：沙箱内不施加 JobObject 内存提交上限（仍保留 `KILL_ON_JOB_CLOSE` 与进程数/超时限制）；
    /// - `Some(mb)`：钳位至 `512 MiB ..= 256 GiB`。
    /// 显式审批的 `unsandboxed` 命令不施加内存提交上限。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exec_memory_limit_mb: Option<u64>,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub roots: BTreeMap<String, PathBuf>,
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

fn default_exec_concurrency_limit() -> usize {
    DEFAULT_EXEC_CONCURRENCY_LIMIT
}

impl Default for BridgeConfig {
    fn default() -> Self {
        // 与 Python load_config 的兜底一致：默认只暴露 Documents\MuseBridge，只读
        let mut roots = BTreeMap::new();
        if let Some(doc) = dirs::document_dir() {
            roots.insert("bridge".to_string(), doc.join("MuseBridge"));
        }
        Self {
            port: DEFAULT_PORT,
            exec_concurrency_limit: DEFAULT_EXEC_CONCURRENCY_LIMIT,
            exec_memory_limit_mb: None,
            read_only: true,
            roots,
        }
    }
}

/// Canonicalize an OS-provided base directory (such as `%USERPROFILE%` or
/// `%LOCALAPPDATA%`) and strip Windows' `\\?\` verbatim disk prefix so
/// legitimate system-level junctions or symlinks above MuseLink's data folder
/// do not trip `reject_reparse_ancestors`, while `.muse-bridge` itself and
/// everything beneath it remain strictly checked without following links.
pub(crate) fn canonical_host_dir(path: PathBuf) -> PathBuf {
    let Ok(canonical) = std::fs::canonicalize(&path) else {
        return path;
    };
    strip_windows_verbatim_disk(canonical)
}

/// Resolve an explicit directory path's existing parent chain without
/// following a link on the final leaf directory itself.
pub(crate) fn canonicalize_parent_dir(path: PathBuf) -> PathBuf {
    let Some(parent) = path.parent() else {
        return path;
    };
    let Some(name) = path.file_name() else {
        return path;
    };
    if parent.as_os_str().is_empty() {
        return path;
    }
    let resolved_parent = super::path_guard::canonical_non_strict(parent)
        .map(strip_windows_verbatim_disk)
        .unwrap_or_else(|_| parent.to_path_buf());
    resolved_parent.join(name)
}

#[cfg(windows)]
fn strip_windows_verbatim_disk(path: PathBuf) -> PathBuf {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Component, Prefix};

    let is_verbatim_disk = matches!(
        path.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::VerbatimDisk(_))
    );
    if !is_verbatim_disk {
        return path;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.len() >= 6
        && wide.len() <= 4 + 200
        && wide[..4] == [b'\\' as u16, b'\\' as u16, b'?' as u16, b'\\' as u16]
    {
        PathBuf::from(OsString::from_wide(&wide[4..]))
    } else {
        path
    }
}

#[cfg(not(windows))]
fn strip_windows_verbatim_disk(path: PathBuf) -> PathBuf {
    path
}

/// If `path` starts with the OS-reported user home directory (`raw_home`) and
/// that home directory itself traverses a junction or symlink, rewrite ONLY
/// the leading home-directory prefix to its canonical target without resolving
/// any components beneath it. Subsequent reparse/handle checks still reject
/// junctions or symlinks on any subfolder or file inside the user's home.
pub(crate) fn normalize_host_home_prefix_with(path: PathBuf, raw_home: Option<&Path>) -> PathBuf {
    let Some(raw_home) = raw_home else {
        return path;
    };
    let real_home = canonical_host_dir(raw_home.to_path_buf());
    if paths_same_spelling(raw_home, &real_home) {
        return path;
    }
    let Some(rest) = strip_path_prefix(&path, raw_home) else {
        return path;
    };
    if rest.as_os_str().is_empty() {
        real_home
    } else {
        real_home.join(rest)
    }
}

pub(crate) fn normalize_host_home_prefix(path: PathBuf) -> PathBuf {
    normalize_host_home_prefix_with(path, dirs::home_dir().as_deref())
}

fn paths_same_spelling(lhs: &Path, rhs: &Path) -> bool {
    strip_path_prefix(lhs, rhs).is_some_and(|rest| rest.as_os_str().is_empty())
}

fn strip_path_prefix(path: &Path, prefix: &Path) -> Option<PathBuf> {
    use std::path::Component;

    if path.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    let mut path_iter = path.components();
    for prefix_comp in prefix.components() {
        let path_comp = path_iter.next()?;
        if !components_equal(&path_comp, &prefix_comp) {
            return None;
        }
    }
    Some(path_iter.collect())
}

#[cfg(not(windows))]
fn components_equal(lhs: &std::path::Component<'_>, rhs: &std::path::Component<'_>) -> bool {
    lhs == rhs
}

#[cfg(windows)]
fn components_equal(lhs: &std::path::Component<'_>, rhs: &std::path::Component<'_>) -> bool {
    use std::ffi::OsStr;
    use std::path::{Component, Prefix};

    fn eq_name(a: &OsStr, b: &OsStr) -> bool {
        a == b || a.to_string_lossy().to_uppercase() == b.to_string_lossy().to_uppercase()
    }

    match (lhs, rhs) {
        (Component::Prefix(l), Component::Prefix(r)) => match (l.kind(), r.kind()) {
            (
                Prefix::Disk(a) | Prefix::VerbatimDisk(a),
                Prefix::Disk(b) | Prefix::VerbatimDisk(b),
            ) => a.eq_ignore_ascii_case(&b),
            (
                Prefix::UNC(lh, ls) | Prefix::VerbatimUNC(lh, ls),
                Prefix::UNC(rh, rs) | Prefix::VerbatimUNC(rh, rs),
            ) => eq_name(lh, rh) && eq_name(ls, rs),
            _ => l == r,
        },
        (Component::Normal(l), Component::Normal(r)) => eq_name(l, r),
        _ => lhs == rhs,
    }
}

pub(crate) fn bridge_home_from(home: Option<PathBuf>) -> PathBuf {
    home.map(canonical_host_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".muse-bridge")
}

/// `~/.muse-bridge`
pub fn bridge_home() -> PathBuf {
    bridge_home_from(dirs::home_dir())
}

pub fn config_path() -> PathBuf {
    bridge_home().join("config.json")
}

pub fn token_path() -> PathBuf {
    bridge_home().join("token")
}

pub fn audit_path() -> PathBuf {
    bridge_home().join("audit.log")
}

impl BridgeConfig {
    /// The effective exec concurrency ceiling: the configured value clamped
    /// into `MIN_EXEC_CONCURRENCY_LIMIT..=MAX_EXEC_CONCURRENCY_LIMIT`. There
    /// is deliberately no 0/unbounded mode; clamping (rather than rejecting)
    /// keeps a hand-edited config from failing to load over one bad number.
    pub fn exec_concurrency_limit(&self) -> usize {
        self.exec_concurrency_limit
            .clamp(MIN_EXEC_CONCURRENCY_LIMIT, MAX_EXEC_CONCURRENCY_LIMIT)
    }

    pub fn resolve_exec_memory_limit_bytes(
        configured_mb: Option<u64>,
        default_bytes: u64,
    ) -> Option<u64> {
        match configured_mb {
            None => Some(default_bytes),
            Some(0) => None,
            Some(mb) => Some(
                mb.clamp(MIN_EXEC_MEMORY_LIMIT_MB, MAX_EXEC_MEMORY_LIMIT_MB)
                    .saturating_mul(1024 * 1024),
            ),
        }
    }

    pub fn load() -> std::io::Result<Self> {
        Self::load_from(&config_path())
    }

    pub fn load_from(path: &Path) -> std::io::Result<Self> {
        let raw = std::fs::read_to_string(path)?;
        let mut cfg: BridgeConfig = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
        cfg.roots = cfg
            .roots
            .into_iter()
            .filter_map(|(name, path)| {
                let expanded = expand_path(&path);
                if expanded.is_dir() {
                    Some((name, expanded))
                } else {
                    None
                }
            })
            .collect();
        if cfg.roots.is_empty() {
            return Err(std::io::Error::other(crate::profile::msg(
                "没有可用的目录白名单",
                "No directory allowlist is available",
                "利用可能なディレクトリ許可リストがありません",
                "사용 가능한 디렉터리 허용 목록이 없습니다",
            )));
        }
        Ok(cfg)
    }

    pub fn save(&self) -> std::io::Result<()> {
        Self::save_to(self, &config_path())
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        // 保留 Python/未来版本的未知字段，不用反序列化后的结构覆盖整份配置。
        let mut value = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| {
                serde_json::from_str::<serde_json::Value>(s.trim_start_matches('\u{feff}')).ok()
            })
            .filter(|v| v.is_object())
            .unwrap_or_else(|| serde_json::json!({}));
        let known = serde_json::to_value(self)?;
        for (key, val) in known.as_object().unwrap() {
            value[key] = val.clone();
        }
        super::storage::atomic_write(path, &serde_json::to_vec_pretty(&value)?)
    }

    /// 只验证用户选定目录，不因配置拼写错误创建新目录。
    pub fn ensure_roots(&self) -> std::io::Result<()> {
        for p in self.roots.values() {
            if !p.is_absolute() || !p.is_dir() {
                return Err(std::io::Error::other(crate::profile::msg(
                    "根目录必须是已存在的绝对目录",
                    "A root must be an existing absolute directory",
                    "ルートディレクトリは実在する絶対パスである必要があります",
                    "루트 디렉터리는 존재하는 절대 경로여야 합니다",
                )));
            }
        }
        Ok(())
    }
}

fn expand_path(path: &Path) -> PathBuf {
    let mut s = path.to_string_lossy().to_string();
    if (s == "~" || s.starts_with("~/") || s.starts_with("~\\"))
        && let Some(home) = dirs::home_dir().map(canonical_host_dir)
    {
        s = format!("{}{}", home.display(), &s[1..]);
    }
    // 与 Windows Python expandvars 的 %NAME% 兼容；未知变量保持原样。
    let mut out = String::new();
    let mut rest = s.as_str();
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let tail = &rest[start + 1..];
        if let Some(end) = tail.find('%') {
            let name = &tail[..end];
            out.push_str(&std::env::var(name).unwrap_or_else(|_| format!("%{name}%")));
            rest = &tail[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    normalize_host_home_prefix(PathBuf::from(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_memory_limit_resolves_default_zero_and_clamped_values() {
        let default_bytes = 8 * 1024 * 1024 * 1024u64;
        assert_eq!(
            BridgeConfig::resolve_exec_memory_limit_bytes(None, default_bytes),
            Some(default_bytes)
        );
        assert_eq!(
            BridgeConfig::resolve_exec_memory_limit_bytes(Some(0), default_bytes),
            None
        );
        assert_eq!(
            BridgeConfig::resolve_exec_memory_limit_bytes(Some(64), default_bytes),
            Some(MIN_EXEC_MEMORY_LIMIT_MB * 1024 * 1024)
        );
        assert_eq!(
            BridgeConfig::resolve_exec_memory_limit_bytes(Some(12_288), default_bytes),
            Some(12_288 * 1024 * 1024)
        );
        assert_eq!(
            BridgeConfig::resolve_exec_memory_limit_bytes(Some(999_999), default_bytes),
            Some(MAX_EXEC_MEMORY_LIMIT_MB * 1024 * 1024)
        );
    }

    #[test]
    fn exec_concurrency_limit_defaults_to_eight_and_clamps() {
        let mut cfg = BridgeConfig::default();
        assert_eq!(cfg.exec_concurrency_limit(), DEFAULT_EXEC_CONCURRENCY_LIMIT);
        assert_eq!(cfg.exec_concurrency_limit(), 8);
        cfg.exec_concurrency_limit = 1;
        assert_eq!(cfg.exec_concurrency_limit(), 1);
        cfg.exec_concurrency_limit = 32;
        assert_eq!(cfg.exec_concurrency_limit(), 32);
        cfg.exec_concurrency_limit = 0;
        assert_eq!(cfg.exec_concurrency_limit(), 1);
        cfg.exec_concurrency_limit = 33;
        assert_eq!(cfg.exec_concurrency_limit(), 32);
    }

    #[test]
    fn exec_concurrency_limit_loads_with_default_and_survives_out_of_range() {
        let dir =
            std::env::temp_dir().join(format!("muse-config-{}", crate::core::token::generate()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        std::fs::write(
            &path,
            serde_json::json!({"roots":{"r":dir.clone()}}).to_string(),
        )
        .unwrap();
        let cfg = BridgeConfig::load_from(&path).unwrap();
        assert_eq!(cfg.exec_concurrency_limit(), 8);
        std::fs::write(
            &path,
            serde_json::json!({"roots":{"r":dir},"exec_concurrency_limit":33}).to_string(),
        )
        .unwrap();
        let cfg = BridgeConfig::load_from(&path).unwrap();
        assert_eq!(cfg.exec_concurrency_limit, 33);
        assert_eq!(cfg.exec_concurrency_limit(), 32);
    }
    #[test]
    fn legacy_defaults_and_unknown_fields_survive_atomic_save() {
        let dir =
            std::env::temp_dir().join(format!("muse-config-{}", crate::core::token::generate()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let input = serde_json::json!({"roots":{"r":dir},"future_option":{"enabled":true}});
        std::fs::write(&path, format!("\u{feff}{input}")).unwrap();
        let mut cfg = BridgeConfig::load_from(&path).unwrap();
        assert_eq!(cfg.port, 18790);
        assert!(!cfg.read_only);
        cfg.read_only = true;
        cfg.save_to(&path).unwrap();
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(value["future_option"]["enabled"], true);
        assert_eq!(value["read_only"], true);
        assert!(!std::fs::read(&path).unwrap().starts_with(&[239, 187, 191]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn bridge_home_from_resolves_junction_home_while_rejecting_reparse_data_dir() {
        use std::process::Command;

        let root = std::env::temp_dir().join(format!(
            "muse-junction-home-{}",
            crate::core::token::generate()
        ));
        let real_home = root.join("real-home");
        let junction_home = root.join("junction-home");
        let evil_target = root.join("evil-target");
        std::fs::create_dir_all(&real_home).unwrap();
        std::fs::create_dir_all(&evil_target).unwrap();

        let status = Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junction_home.to_string_lossy(),
                &real_home.to_string_lossy(),
            ])
            .status()
            .expect("invoke mklink /J");
        assert!(status.success(), "mklink /J for junction_home failed");
        assert!(crate::core::access::is_reparse(
            &junction_home.symlink_metadata().unwrap()
        ));

        let sample = vec![crate::core::agent_tokens::migrate_legacy_record(
            "mfa_test-junction-home-secret",
        )];

        // Without host-home canonicalization, saving directly through the junction fails.
        let raw_tokens_path = junction_home.join(".muse-bridge").join("agent-tokens.json");
        assert!(crate::core::agent_tokens::save_store(&raw_tokens_path, &sample).is_err());

        // With bridge_home_from, the OS home junction is resolved while `.muse-bridge` is kept
        // as a normal directory under the real target, so token/index stores work cleanly.
        let resolved_home = bridge_home_from(Some(junction_home.clone()));
        assert!(
            !resolved_home.to_string_lossy().starts_with(r"\\?\"),
            "normal Windows home path should not leak verbatim prefix: {}",
            resolved_home.display()
        );
        let tokens_path = resolved_home.join("agent-tokens.json");
        crate::core::agent_tokens::save_store(&tokens_path, &sample)
            .expect("save agent tokens under junction user home");
        let loaded =
            crate::core::agent_tokens::load_store(&tokens_path).expect("reload agent tokens");
        assert_eq!(loaded.len(), 1);
        assert!(
            real_home
                .join(".muse-bridge")
                .join("agent-tokens.json")
                .is_file()
        );
        crate::core::index_storage::clear(&resolved_home)
            .expect("clear index storage under junction user home");

        // Security boundary: if `.muse-bridge` itself is swapped with a junction, it must still
        // be rejected by `reject_reparse_ancestors`.
        std::fs::remove_dir_all(real_home.join(".muse-bridge")).unwrap();
        let data_junction = real_home.join(".muse-bridge");
        let status = Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &data_junction.to_string_lossy(),
                &evil_target.to_string_lossy(),
            ])
            .status()
            .expect("invoke mklink /J for .muse-bridge");
        assert!(status.success(), "mklink /J for .muse-bridge failed");

        let recheck_home = bridge_home_from(Some(junction_home.clone()));
        assert!(
            crate::core::agent_tokens::save_store(&recheck_home.join("agent-tokens.json"), &sample)
                .is_err(),
            "a junction at .muse-bridge itself must still be rejected"
        );

        let _ = std::fs::remove_dir(&data_junction);
        let _ = std::fs::remove_dir(&junction_home);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn normalize_host_home_prefix_allows_real_home_subfolder_but_still_rejects_inner_junction() {
        use std::collections::BTreeMap;
        use std::process::Command;

        use crate::core::access::{AccessPolicy, GrantScope, ScopeMode};

        let root = canonical_host_dir(std::env::temp_dir()).join(format!(
            "muse-home-prefix-{}",
            crate::core::token::generate()
        ));
        let real_home = root.join("real-home");
        let junction_home = root.join("junction-home");
        let sibling_dir = root.join("junction-home2");
        let desktop = real_home.join("Desktop");
        let outside_target = root.join("outside-target");
        let inner_junction = real_home.join("LinkedDocs");
        let outside_junction = root.join("outside-junction");
        std::fs::create_dir_all(&desktop).unwrap();
        std::fs::create_dir_all(&sibling_dir).unwrap();
        std::fs::create_dir_all(&outside_target).unwrap();

        for (link, target) in [
            (&junction_home, &real_home),
            (&inner_junction, &outside_target),
            (&outside_junction, &outside_target),
        ] {
            let status = Command::new("cmd")
                .args([
                    "/C",
                    "mklink",
                    "/J",
                    &link.to_string_lossy(),
                    &target.to_string_lossy(),
                ])
                .status()
                .expect("invoke mklink /J");
            assert!(status.success(), "mklink /J failed for {}", link.display());
        }

        // Case-insensitive match on Windows rewrites ONLY the home junction prefix.
        let picked_desktop = PathBuf::from(
            junction_home
                .join("Desktop")
                .to_string_lossy()
                .to_lowercase(),
        );
        let normalized_desktop =
            normalize_host_home_prefix_with(picked_desktop, Some(&junction_home));
        assert!(
            paths_same_spelling(&normalized_desktop, &desktop),
            "expected {} to match {}",
            normalized_desktop.display(),
            desktop.display()
        );
        let policy = AccessPolicy {
            mode: ScopeMode::Folders,
            roots: BTreeMap::from([("desktop".into(), normalized_desktop)]),
            search: GrantScope::Folders,
            read: GrantScope::Folders,
            write: GrantScope::Off,
            ..Default::default()
        };
        assert!(
            policy.validate(&[], None).is_ok(),
            "normalized subfolder under junction home should pass validation"
        );

        // Component boundary: `junction-home2` must NOT match `junction-home`.
        assert_eq!(
            normalize_host_home_prefix_with(sibling_dir.clone(), Some(&junction_home)),
            sibling_dir
        );

        // ParentDir traversal must NOT be rewritten.
        let traversal = junction_home.join("..").join("outside-target");
        assert_eq!(
            normalize_host_home_prefix_with(traversal.clone(), Some(&junction_home)),
            traversal
        );

        // Security boundary 1: a junction INSIDE the user home (`LinkedDocs`) is NOT resolved,
        // so `AccessPolicy::validate` still rejects it.
        let normalized_inner =
            normalize_host_home_prefix_with(junction_home.join("LinkedDocs"), Some(&junction_home));
        assert!(paths_same_spelling(&normalized_inner, &inner_junction));
        let inner_policy = AccessPolicy {
            mode: ScopeMode::Folders,
            roots: BTreeMap::from([("linked".into(), normalized_inner)]),
            read: GrantScope::Folders,
            ..Default::default()
        };
        assert!(
            inner_policy.validate(&[], None).is_err(),
            "a junction inside the real user home must still be rejected"
        );

        // Security boundary 2: an arbitrary junction outside the user home stays untouched & rejected.
        let normalized_outside =
            normalize_host_home_prefix_with(outside_junction.clone(), Some(&junction_home));
        assert_eq!(normalized_outside, outside_junction);
        let outside_policy = AccessPolicy {
            mode: ScopeMode::Folders,
            roots: BTreeMap::from([("out".into(), normalized_outside)]),
            read: GrantScope::Folders,
            ..Default::default()
        };
        assert!(outside_policy.validate(&[], None).is_err());

        let _ = std::fs::remove_dir(&outside_junction);
        let _ = std::fs::remove_dir(&inner_junction);
        let _ = std::fs::remove_dir(&junction_home);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn bridge_home_from_resolves_symlink_home_while_rejecting_symlink_data_dir() {
        let root = std::env::temp_dir().join(format!(
            "muse-symlink-home-{}",
            crate::core::token::generate()
        ));
        let real_home = root.join("real-home");
        let symlink_home = root.join("symlink-home");
        let evil_target = root.join("evil-target");
        std::fs::create_dir_all(&real_home).unwrap();
        std::fs::create_dir_all(&evil_target).unwrap();
        std::os::unix::fs::symlink(&real_home, &symlink_home).unwrap();

        let sample = vec![crate::core::agent_tokens::migrate_legacy_record(
            "mfa_test-symlink-home-secret",
        )];

        let raw_tokens_path = symlink_home.join(".muse-bridge").join("agent-tokens.json");
        assert!(crate::core::agent_tokens::save_store(&raw_tokens_path, &sample).is_err());

        let resolved_home = bridge_home_from(Some(symlink_home.clone()));
        let tokens_path = resolved_home.join("agent-tokens.json");
        crate::core::agent_tokens::save_store(&tokens_path, &sample)
            .expect("save agent tokens under symlink user home");
        let loaded =
            crate::core::agent_tokens::load_store(&tokens_path).expect("reload agent tokens");
        assert_eq!(loaded.len(), 1);
        assert!(
            real_home
                .join(".muse-bridge")
                .join("agent-tokens.json")
                .is_file()
        );

        std::fs::remove_dir_all(real_home.join(".muse-bridge")).unwrap();
        let data_symlink = real_home.join(".muse-bridge");
        std::os::unix::fs::symlink(&evil_target, &data_symlink).unwrap();

        let recheck_home = bridge_home_from(Some(symlink_home.clone()));
        assert!(
            crate::core::agent_tokens::save_store(&recheck_home.join("agent-tokens.json"), &sample)
                .is_err(),
            "a symlink at .muse-bridge itself must still be rejected"
        );

        let _ = std::fs::remove_file(&data_symlink);
        let _ = std::fs::remove_file(&symlink_home);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
