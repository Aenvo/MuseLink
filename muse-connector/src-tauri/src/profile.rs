//! 不可变运行 profile；开发入口不能用可编辑配置切换到生产资源。
use crate::core::{config::BridgeConfig, storage, token};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProfileKind {
    Development,
    Production,
    Preprod,
}

#[derive(Debug, Clone)]
pub struct RuntimeProfile {
    pub kind: ProfileKind,
    pub home: PathBuf,
    pub onboarding_qa: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    #[default]
    #[serde(alias = "cloudflare_quick")]
    Tailscale,
    TailscaleServe,
    CloudflareNamed,
}

impl ProviderKind {
    pub fn is_tailscale(&self) -> bool {
        matches!(self, Self::Tailscale | Self::TailscaleServe)
    }
}

pub fn default_tailscale_https_port() -> u16 {
    443
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ProviderSettings {
    pub kind: ProviderKind,
    pub tunnel_id: String,
    pub hostname: String,
    #[serde(default = "default_tailscale_https_port")]
    pub https_port: u16,
}

impl Default for ProviderSettings {
    fn default() -> Self {
        Self {
            kind: ProviderKind::default(),
            tunnel_id: String::new(),
            hostname: String::new(),
            https_port: default_tailscale_https_port(),
        }
    }
}

impl ProviderSettings {
    pub fn effective_https_port(&self) -> u16 {
        if self.https_port == 0 {
            default_tailscale_https_port()
        } else {
            self.https_port
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum Language {
    #[serde(rename = "zh-CN")]
    Chinese,
    #[default]
    #[serde(rename = "en")]
    English,
    #[serde(rename = "ja")]
    Japanese,
    #[serde(rename = "ko")]
    Korean,
}

impl Language {
    pub fn detect_system() -> Self {
        Self::from_locale_tags(system_locale_tags())
    }

    pub fn from_locale_tag(tag: &str) -> Option<Self> {
        let primary = normalize_locale_primary(tag)?;
        match primary.as_str() {
            "zh" | "zho" | "chi" => Some(Self::Chinese),
            "ja" | "jpn" => Some(Self::Japanese),
            "ko" | "kor" => Some(Self::Korean),
            "en" | "eng" | "c" | "posix" => Some(Self::English),
            _ => None,
        }
    }

    pub fn from_locale_tags<I, S>(tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for tag in tags {
            if let Some(language) = Self::from_locale_tag(tag.as_ref()) {
                return language;
            }
        }
        Self::English
    }

    pub fn text(
        self,
        chinese: &'static str,
        english: &'static str,
        japanese: &'static str,
        korean: &'static str,
    ) -> &'static str {
        match self {
            Self::Chinese => chinese,
            Self::English => english,
            Self::Japanese => japanese,
            Self::Korean => korean,
        }
    }

    pub fn product_name(self) -> &'static str {
        self.text("Muse连接器", "MuseLink", "MuseLink", "MuseLink")
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Chinese => "zh-CN",
            Self::English => "en",
            Self::Japanese => "ja",
            Self::Korean => "ko",
        }
    }
}

/// CONV-P04 shared language cell: the one process-wide source of the app
/// language for backend-composed strings. ServiceController seeds it at
/// open from the loaded desktop state and updates it in save_language, so
/// every backend surface (tunnel, service, commands, core runtimes) composes
/// in the same language the UI uses. Before any controller opens it defaults
/// to English, matching Language::default.
static CURRENT_LANGUAGE: std::sync::RwLock<Language> = std::sync::RwLock::new(Language::English);

pub fn current_language() -> Language {
    *CURRENT_LANGUAGE.read().unwrap()
}

pub fn set_current_language(language: Language) {
    *CURRENT_LANGUAGE.write().unwrap() = language;
}

/// Localized backend message in the current app language. Follows the
/// Language::text quadruple convention; ja/ko may ride the English text
/// until the wave-2 pass completes them (CONV-P04).
pub fn msg(
    chinese: &'static str,
    english: &'static str,
    japanese: &'static str,
    korean: &'static str,
) -> String {
    current_language()
        .text(chinese, english, japanese, korean)
        .to_owned()
}

/// msg() with positional `{}` substitution, applied in argument order.
pub fn msgf(
    chinese: &str,
    english: &str,
    japanese: &str,
    korean: &str,
    args: &[&dyn std::fmt::Display],
) -> String {
    msgf_for(current_language(), chinese, english, japanese, korean, args)
}

/// msg() for a caller that already holds an explicit language (e.g. a
/// function that snapshots the language once at entry so a long async
/// operation speaks one language throughout).
pub fn msg_for(
    language: Language,
    chinese: &'static str,
    english: &'static str,
    japanese: &'static str,
    korean: &'static str,
) -> String {
    language.text(chinese, english, japanese, korean).to_owned()
}

pub fn msgf_for(
    language: Language,
    chinese: &str,
    english: &str,
    japanese: &str,
    korean: &str,
    args: &[&dyn std::fmt::Display],
) -> String {
    let template = match language {
        Language::Chinese => chinese,
        Language::English => english,
        Language::Japanese => japanese,
        Language::Korean => korean,
    };
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    for arg in args {
        match rest.find("{}") {
            Some(i) => {
                out.push_str(&rest[..i]);
                out.push_str(&arg.to_string());
                rest = &rest[i + 2..];
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

fn normalize_locale_primary(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Strip POSIX encoding (`.UTF-8`) and modifier (`@euro` / `@latin`).
    let base = trimmed.split(['.', '@']).next().unwrap_or("").trim();
    if base.is_empty() {
        return None;
    }
    let primary = base.split(['-', '_']).next().unwrap_or("").trim();
    if primary.is_empty() {
        None
    } else {
        Some(primary.to_ascii_lowercase())
    }
}

#[cfg(any(unix, test))]
fn is_posix_c_locale(raw: &str) -> bool {
    let base = raw.trim().split(['.', '@']).next().unwrap_or("").trim();
    base.eq_ignore_ascii_case("c") || base.eq_ignore_ascii_case("posix")
}

#[cfg(any(unix, test))]
fn posix_locale_tags(
    lc_all: Option<&str>,
    lc_messages: Option<&str>,
    lang: Option<&str>,
    language_list: Option<&str>,
) -> Vec<String> {
    fn non_empty(value: Option<&str>) -> Option<&str> {
        value.map(str::trim).filter(|s| !s.is_empty())
    }
    let primary = non_empty(lc_all)
        .or_else(|| non_empty(lc_messages))
        .or_else(|| non_empty(lang));
    if let Some(primary) = primary
        && is_posix_c_locale(primary)
    {
        // Per GNU gettext, `LANGUAGE` is ignored when the effective POSIX locale is `C` or `POSIX`.
        return vec![primary.to_owned()];
    }
    let mut tags = Vec::new();
    if let Some(list) = non_empty(language_list) {
        for item in list.split(':') {
            let trimmed = item.trim();
            if !trimmed.is_empty() {
                tags.push(trimmed.to_owned());
            }
        }
    }
    if let Some(primary) = primary {
        tags.push(primary.to_owned());
    }
    tags
}

#[cfg(unix)]
fn posix_locale_tags_from_env() -> Vec<String> {
    let lc_all = std::env::var("LC_ALL").ok();
    let lc_messages = std::env::var("LC_MESSAGES").ok();
    let lang = std::env::var("LANG").ok();
    let language_list = std::env::var("LANGUAGE").ok();
    posix_locale_tags(
        lc_all.as_deref(),
        lc_messages.as_deref(),
        lang.as_deref(),
        language_list.as_deref(),
    )
}

#[cfg(windows)]
fn system_locale_tags() -> Vec<String> {
    use windows_sys::Win32::Globalization::{
        GetUserDefaultLocaleName, GetUserPreferredUILanguages, MUI_LANGUAGE_NAME,
    };

    const MAX_UI_LANG_BUFFER: u32 = 16 * 1024;
    let mut count = 0_u32;
    let mut len = 0_u32;
    if unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            std::ptr::null_mut(),
            &mut len,
        )
    } != 0
        && (2..=MAX_UI_LANG_BUFFER).contains(&len)
    {
        let mut buffer = vec![0_u16; len as usize];
        if unsafe {
            GetUserPreferredUILanguages(
                MUI_LANGUAGE_NAME,
                &mut count,
                buffer.as_mut_ptr(),
                &mut len,
            )
        } != 0
        {
            let used = (len as usize).min(buffer.len());
            let tags: Vec<String> = buffer[..used]
                .split(|&ch| ch == 0)
                .filter(|slice| !slice.is_empty())
                .map(String::from_utf16_lossy)
                .collect();
            if !tags.is_empty() {
                return tags;
            }
        }
    }

    // LOCALE_NAME_MAX_LENGTH is 85 UTF-16 code units including the trailing NUL.
    let mut locale = [0_u16; 85];
    let written = unsafe { GetUserDefaultLocaleName(locale.as_mut_ptr(), locale.len() as i32) };
    if written > 1 {
        let end = ((written as usize) - 1).min(locale.len());
        let name = String::from_utf16_lossy(&locale[..end]);
        if !name.trim().is_empty() {
            return vec![name];
        }
    }
    Vec::new()
}

#[cfg(target_os = "macos")]
fn system_locale_tags() -> Vec<String> {
    let tags: Vec<String> = objc2_foundation::NSLocale::preferredLanguages()
        .to_vec()
        .into_iter()
        .map(|item| item.to_string())
        .filter(|item| !item.trim().is_empty())
        .collect();
    if !tags.is_empty() {
        return tags;
    }
    posix_locale_tags_from_env()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn system_locale_tags() -> Vec<String> {
    posix_locale_tags_from_env()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceNameUpdate {
    pub id: String,
    pub pending: bool,
}

fn default_true() -> bool {
    true
}

fn default_language() -> Language {
    Language::detect_system()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopState {
    pub schema_version: u32,
    pub desired_enabled: bool,
    pub provider: ProviderSettings,
    pub start_minimized: bool,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default = "default_true")]
    pub update_notifications_enabled: bool,
    #[serde(default = "default_language")]
    pub language: Language,
    pub device_name: String,
    pub device_name_update: Option<DeviceNameUpdate>,
    pub exec_enabled: bool,
    pub remote_approval_enabled: bool,
    pub remote_approval_mode: crate::core::remote_approval::RemoteApprovalMode,
    pub legacy_api_enabled: bool,
    pub permission_mode: String,
    pub capabilities: Vec<String>,
    pub agent_token_ref: Option<String>,
}
impl Default for DesktopState {
    fn default() -> Self {
        Self {
            schema_version: 1,
            desired_enabled: false,
            provider: ProviderSettings::default(),
            start_minimized: false,
            close_to_tray: true,
            update_notifications_enabled: true,
            language: default_language(),
            device_name: String::new(),
            device_name_update: None,
            exec_enabled: false,
            remote_approval_enabled: false,
            remote_approval_mode: crate::core::remote_approval::RemoteApprovalMode::default(),
            legacy_api_enabled: false,
            permission_mode: "request_approval".into(),
            capabilities: vec![],
            agent_token_ref: None,
        }
    }
}

pub(crate) fn valid_device_name(name: &str) -> bool {
    (1..=32).contains(&name.chars().count())
        && !name.starts_with(' ')
        && !name.ends_with(' ')
        && name
            .chars()
            .all(|c| c.is_alphabetic() || c.is_ascii_digit() || matches!(c, ' ' | '-' | '_'))
}
impl RuntimeProfile {
    pub fn discover() -> Result<Self, String> {
        let args: Vec<_> = std::env::args().collect();
        let requested = args
            .windows(2)
            .find(|p| p[0] == "--profile")
            .map(|p| p[1].as_str());
        if cfg!(debug_assertions) && requested == Some("production") {
            return Err(msg(
                "调试版本不能操作生产 profile",
                "A debug build cannot operate the production profile",
                "A debug build cannot operate the production profile",
                "A debug build cannot operate the production profile",
            ));
        }
        let onboarding_qa = requested == Some("onboarding-qa");
        let preprod = requested == Some("preprod");
        let development = !preprod
            && (cfg!(debug_assertions)
                || onboarding_qa
                || matches!(requested, Some("dev" | "development")));
        if requested.is_some_and(|p| {
            ![
                "dev",
                "development",
                "onboarding-qa",
                "production",
                "preprod",
            ]
            .contains(&p)
        }) {
            return Err(msg(
                "未知运行 profile",
                "Unknown runtime profile",
                "Unknown runtime profile",
                "Unknown runtime profile",
            ));
        }
        let home = if development {
            std::env::var_os("MUSE_CONNECTOR_DEV_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    dirs::data_local_dir()
                        .unwrap_or_else(std::env::temp_dir)
                        .join("MuseConnector")
                        .join(if onboarding_qa {
                            "onboarding-qa"
                        } else {
                            "development"
                        })
                })
        } else if preprod {
            std::env::var_os("MUSE_CONNECTOR_PREPROD_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    dirs::data_local_dir()
                        .unwrap_or_else(std::env::temp_dir)
                        .join("MuseConnector")
                        .join("preprod")
                })
        } else {
            crate::core::config::bridge_home()
        };
        let profile = Self {
            kind: if development {
                ProfileKind::Development
            } else if preprod {
                ProfileKind::Preprod
            } else {
                ProfileKind::Production
            },
            home,
            onboarding_qa,
        };
        if !profile.is_production()
            && same_location(&profile.home, &crate::core::config::bridge_home())
        {
            return Err(msg(
                "开发数据目录不能指向生产目录",
                "The development data directory cannot point at the production directory",
                "The development data directory cannot point at the production directory",
                "The development data directory cannot point at the production directory",
            ));
        }
        Ok(profile)
    }
    pub fn is_development(&self) -> bool {
        self.kind == ProfileKind::Development
    }
    pub fn is_production(&self) -> bool {
        self.kind == ProfileKind::Production
    }
    pub fn is_preprod(&self) -> bool {
        self.kind == ProfileKind::Preprod
    }
    pub fn window_title(&self, language: Language) -> String {
        let suffix = if self.onboarding_qa {
            language.text(
                " · 首次配置验收",
                " · Setup QA",
                " · 初回設定の確認",
                " · 초기 설정 검증",
            )
        } else if self.is_development() {
            language.text(
                " · 开发隔离",
                " · Development",
                " · 開発モード",
                " · 개발 모드",
            )
        } else if self.is_preprod() {
            language.text(
                " · 预生产",
                " · Pre-production",
                " · プレプロダクション",
                " · 사전 운영",
            )
        } else {
            ""
        };
        format!("{}{suffix}", language.product_name())
    }
    pub fn require_production(&self) -> Result<(), String> {
        if self.is_development() {
            Err(msg(
                "开发模式使用模拟适配器，禁止修改生产任务、隧道与自启项",
                "Development mode uses simulated adapters; changing production tasks, tunnels, and autostart entries is forbidden",
                "Development mode uses simulated adapters; changing production tasks, tunnels, and autostart entries is forbidden",
                "Development mode uses simulated adapters; changing production tasks, tunnels, and autostart entries is forbidden",
            ))
        } else {
            Ok(())
        }
    }
    /// Periodic update checks run only for the production profile:
    /// development is simulated and pre-production is a fork rehearsal
    /// build that must not chase upstream releases (D-P10).
    pub fn auto_update_check_eligible(&self) -> bool {
        self.is_production()
    }
    /// Stricter gate for actions that belong to the production installation
    /// itself (autostart, legacy takeover/restore, in-app update install):
    /// only the real production profile may run them. Pre-production is an
    /// isolated rehearsal of production behavior, never its owner.
    pub fn require_production_only(&self) -> Result<(), String> {
        if self.is_production() {
            Ok(())
        } else {
            Err(msg(
                "该操作仅适用于生产 profile",
                "This operation only applies to the production profile",
                "This operation only applies to the production profile",
                "This operation only applies to the production profile",
            ))
        }
    }
    pub fn validate_config_scope(&self, config: &BridgeConfig) -> Result<(), String> {
        if !self.is_development() {
            return Ok(());
        }
        let base = std::fs::canonicalize(&self.home).map_err(|_| {
            msg(
                "开发数据目录不可用",
                "The development data directory is unavailable",
                "The development data directory is unavailable",
                "The development data directory is unavailable",
            )
        })?;
        for root in config.roots.values() {
            let resolved = std::fs::canonicalize(root).map_err(|_| {
                msg(
                    "开发测试目录不存在",
                    "The development test directory does not exist",
                    "The development test directory does not exist",
                    "The development test directory does not exist",
                )
            })?;
            if !resolved.starts_with(&base) {
                return Err(msg(
                    "开发模式只允许开放独立开发数据目录内的测试文件夹",
                    "Development mode may only share test folders inside the separate development data directory",
                    "Development mode may only share test folders inside the separate development data directory",
                    "Development mode may only share test folders inside the separate development data directory",
                ));
            }
        }
        Ok(())
    }
    pub fn config_path(&self) -> PathBuf {
        self.home.join("config.json")
    }
    pub fn token_path(&self) -> PathBuf {
        self.home.join("token")
    }
    pub fn state_path(&self) -> PathBuf {
        self.home.join("desktop-state.json")
    }
    pub fn default_port(&self) -> u16 {
        if self.is_development() {
            18795
        } else if self.is_preprod() {
            18796
        } else {
            18790
        }
    }
    pub fn load_desktop(&self) -> Result<DesktopState, String> {
        self.load_desktop_with_meta().map(|(state, _)| state)
    }
    pub fn load_desktop_with_meta(&self) -> Result<(DesktopState, bool), String> {
        match std::fs::read_to_string(self.state_path()) {
            Ok(raw) => {
                let cleaned = raw.trim_start_matches('\u{feff}');
                let value: serde_json::Value = serde_json::from_str(cleaned).map_err(|_| {
                    msg(
                        "桌面状态损坏，请先修复或恢复配置",
                        "The desktop state is corrupted; repair or restore the configuration first",
                        "The desktop state is corrupted; repair or restore the configuration first",
                        "The desktop state is corrupted; repair or restore the configuration first",
                    )
                })?;
                let legacy_api_explicit = value
                    .as_object()
                    .is_some_and(|map| map.contains_key("legacy_api_enabled"));
                let state: DesktopState = serde_json::from_value(value).map_err(|_| {
                    msg(
                        "桌面状态损坏，请先修复或恢复配置",
                        "The desktop state is corrupted; repair or restore the configuration first",
                        "The desktop state is corrupted; repair or restore the configuration first",
                        "The desktop state is corrupted; repair or restore the configuration first",
                    )
                })?;
                if state.schema_version != 1 {
                    return Err(msg(
                        "桌面状态版本不受支持",
                        "The desktop state version is not supported",
                        "The desktop state version is not supported",
                        "The desktop state version is not supported",
                    ));
                }
                // 当前只有结构预留，不能通过编辑 JSON 获得尚未实施的 Agent 权限。
                if !state.capabilities.is_empty()
                    || state.agent_token_ref.is_some()
                    || state.permission_mode != "request_approval"
                {
                    return Err(msg(
                        "Agent 能力尚未启用，不能通过配置授予权限",
                        "Agent capabilities are not enabled yet; permissions cannot be granted through configuration",
                        "Agent capabilities are not enabled yet; permissions cannot be granted through configuration",
                        "Agent capabilities are not enabled yet; permissions cannot be granted through configuration",
                    ));
                }
                Ok((state, legacy_api_explicit))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Ok((DesktopState::default(), false))
            }
            Err(_) => Err(msg(
                "无法读取桌面状态",
                "Could not read the desktop state",
                "Could not read the desktop state",
                "Could not read the desktop state",
            )),
        }
    }
    pub fn save_desktop(&self, state: &DesktopState) -> Result<(), String> {
        let mut value = std::fs::read_to_string(self.state_path())
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .filter(|v| v.is_object())
            .unwrap_or_else(|| serde_json::json!({}));
        for (k, v) in serde_json::to_value(state)
            .map_err(|e| e.to_string())?
            .as_object()
            .unwrap()
        {
            value[k] = v.clone();
        }
        storage::atomic_write(
            &self.state_path(),
            &serde_json::to_vec_pretty(&value).map_err(|e| e.to_string())?,
        )
        .map_err(|_| {
            msg(
                "保存桌面状态失败",
                "Failed to save the desktop state",
                "Failed to save the desktop state",
                "Failed to save the desktop state",
            )
        })
    }
    pub fn initialize_development(&self) -> Result<(), String> {
        #[cfg(unix)]
        token::prepare_home(&self.home).map_err(|_| {
            msg(
                "无法保护凭证目录权限",
                "Could not protect the credential directory permissions",
                "Could not protect the credential directory permissions",
                "Could not protect the credential directory permissions",
            )
        })?;
        if !self.is_development() {
            return Ok(());
        }
        std::fs::create_dir_all(&self.home).map_err(|e| e.to_string())?;
        if self.onboarding_qa {
            let sample = self.home.join("files");
            std::fs::create_dir_all(&sample).map_err(|e| e.to_string())?;
            let canonical = std::fs::canonicalize(&sample).map_err(|e| e.to_string())?;
            let home = std::fs::canonicalize(&self.home).map_err(|e| e.to_string())?;
            if !canonical.starts_with(home) {
                return Err(msg(
                    "验收目录必须位于独立开发数据目录内",
                    "The QA directory must be inside the separate development data directory",
                    "The QA directory must be inside the separate development data directory",
                    "The QA directory must be inside the separate development data directory",
                ));
            }
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(sample.join("hello.txt"))
            {
                Ok(mut file) => std::io::Write::write_all(&mut file, b"Hello, Muse!\n")
                    .map_err(|e| e.to_string())?,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e.to_string()),
            }
            return Ok(());
        }
        if !self.config_path().exists() {
            let root = self.home.join("files");
            std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
            let cfg = BridgeConfig {
                port: 18795,
                read_only: true,
                roots: [("development".into(), root)].into(),
            };
            cfg.save_to(&self.config_path())
                .map_err(|e| e.to_string())?;
        }
        if !self.token_path().exists() {
            token::save(&self.token_path(), &token::generate()).map_err(|_| {
                msg(
                    "初始化开发令牌失败",
                    "Failed to initialize the development token",
                    "Failed to initialize the development token",
                    "Failed to initialize the development token",
                )
            })?;
        }
        Ok(())
    }
}
fn same_location(a: &Path, b: &Path) -> bool {
    let normalize = |p: &Path| {
        crate::core::path_guard::canonical_non_strict(p)
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .trim_end_matches(['/', '\\'])
            .to_lowercase()
    };
    let a = normalize(a);
    let b = normalize(b);
    // Accept both Windows (`\`) and Unix (`/`) separators so nested-home checks work on Linux.
    a == b
        || a.starts_with(&(b.clone() + "\\"))
        || b.starts_with(&(a.clone() + "\\"))
        || a.starts_with(&(b.clone() + "/"))
        || b.starts_with(&(a + "/"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn msgf_substitutes_positionally_per_language() {
        let args: &[&dyn std::fmt::Display] = &[&8443, &"x"];
        assert_eq!(
            msgf_for(
                Language::English,
                "端口 {} 与 {}",
                "port {} and {}",
                "port {} and {}",
                "port {} and {}",
                args
            ),
            "port 8443 and x"
        );
        assert_eq!(
            msgf_for(
                Language::Chinese,
                "端口 {} 与 {}",
                "port {} and {}",
                "port {} and {}",
                "port {} and {}",
                args
            ),
            "端口 8443 与 x"
        );
    }
    #[test]
    fn language_cell_roundtrips() {
        set_current_language(Language::Japanese);
        assert_eq!(current_language(), Language::Japanese);
        set_current_language(Language::English);
        assert_eq!(current_language(), Language::English);
    }
    /// CONV-P04 guard: no hardcoded CJK string may appear in production code
    /// outside a localization call (msg/msgf/msg_for/msgf_for/Language::text) — files still
    /// being converted are listed in UNCONVERTED_FILES and removed one by
    /// one as their chunk lands; the list must end empty. Lines that are
    /// genuinely not user-visible carry a trailing `i18n-allow` marker.
    #[test]
    fn no_hardcoded_cjk_outside_localization_calls() {
        const UNCONVERTED_FILES: &[&str] = &[];
        fn scan(path: &std::path::Path, rel: &str, out: &mut Vec<String>) {
            let Ok(raw) = std::fs::read_to_string(path) else {
                return;
            };
            // Normalize CRLF: the offset math below assumes one byte per
            // line break; a CRLF checkout (Windows autocrlf) would drift
            // the exempt-span offsets and flag localized strings.
            let text = raw.replace("\r\n", "\n");
            // Exempt spans: the argument lists of msg(/msgf(/msg_for(/
            // msgf_for(/.text( calls (rustfmt splits them across lines, so
            // line matching is not enough). Span ends at the call's
            // matching close paren; parentheses inside the message strings
            // are balanced.
            let bytes = text.as_bytes();
            let mut exempt = vec![false; bytes.len()];
            for needle in ["msg(", "msgf(", "msg_for(", "msgf_for(", ".text(", "pick2("] {
                let mut at = 0usize;
                while let Some(found) = text[at..].find(needle) {
                    let open = at + found + needle.len() - 1;
                    let mut depth = 0i32;
                    let mut i = open;
                    while i < bytes.len() {
                        match bytes[i] {
                            b'(' => depth += 1,
                            b')' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                        i += 1;
                    }
                    for slot in exempt
                        .iter_mut()
                        .take(i.min(bytes.len() - 1) + 1)
                        .skip(open)
                    {
                        *slot = true;
                    }
                    at = open + 1;
                }
            }
            let mut depth = 0i32;
            let mut in_tests = false;
            let mut offset = 0usize;
            for (n, line) in text.lines().enumerate() {
                if line.contains("mod tests {") {
                    in_tests = true;
                }
                if in_tests {
                    depth += line.matches('{').count() as i32;
                    depth -= line.matches('}').count() as i32;
                    if depth <= 0 && n > 0 {
                        in_tests = false;
                    }
                    offset += line.len() + 1;
                    continue;
                }
                if !line.trim_start().starts_with("//") && !line.contains("i18n-allow") {
                    for (j, ch) in line.char_indices() {
                        if ('\u{4e00}'..='\u{9fff}').contains(&ch)
                            && !exempt.get(offset + j).copied().unwrap_or(false)
                        {
                            out.push(format!("{rel}:{}", n + 1));
                            break;
                        }
                    }
                }
                offset += line.len() + 1;
            }
        }
        fn walk(dir: &std::path::Path, base: &std::path::Path, out: &mut Vec<String>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, base, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let rel = path
                        .strip_prefix(base)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    if !UNCONVERTED_FILES.contains(&rel.as_str()) {
                        scan(&path, &rel, out);
                    }
                }
            }
        }
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut violations = Vec::new();
        walk(&src, &src, &mut violations);
        assert!(
            violations.is_empty(),
            "hardcoded CJK outside localization calls: {violations:?}"
        );
    }

    use super::*;

    #[test]
    fn preprod_profile_identity_gates_and_port() {
        let home = std::env::temp_dir().join(format!("muse-preprod-{}", token::generate()));
        std::fs::create_dir(&home).unwrap();
        let profile = RuntimeProfile {
            kind: ProfileKind::Preprod,
            home: home.clone(),
            onboarding_qa: false,
        };
        assert!(profile.is_preprod());
        assert!(!profile.is_development());
        assert!(!profile.is_production());
        assert_eq!(profile.default_port(), 18796);
        assert_eq!(
            profile.window_title(Language::English),
            "MuseLink \u{00b7} Pre-production"
        );
        // Tunnel/public-verification commands stay available (require_production),
        // while production-installation actions are blocked (require_production_only).
        assert!(profile.require_production().is_ok());
        assert!(profile.require_production_only().is_err());
        assert!(!profile.auto_update_check_eligible());
        // No development seed and no fixture scope lock for preprod.
        profile.initialize_development().unwrap();
        assert!(!profile.config_path().exists());
        let mut roots = std::collections::BTreeMap::new();
        roots.insert("outside".to_string(), std::env::temp_dir());
        let config = BridgeConfig {
            port: 18796,
            read_only: true,
            roots,
        };
        assert!(profile.validate_config_scope(&config).is_ok());
        assert_eq!(
            serde_json::to_string(&ProfileKind::Preprod).unwrap(),
            "\"preprod\""
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn desktop_language_defaults_for_existing_state_and_survives_reload() {
        let home = std::env::temp_dir().join(format!("muse-language-{}", token::generate()));
        std::fs::create_dir(&home).unwrap();
        let profile = RuntimeProfile {
            kind: ProfileKind::Development,
            home: home.clone(),
            onboarding_qa: false,
        };
        let detected = Language::detect_system();
        let fresh = profile.load_desktop().unwrap();
        assert_eq!(fresh.language, detected);
        assert!(
            !profile.state_path().exists(),
            "first-run locale detection must not pre-create desktop-state.json"
        );

        std::fs::write(profile.state_path(), r#"{"start_minimized":true}"#).unwrap();
        let mut state = profile.load_desktop().unwrap();
        assert_eq!(state.language, detected);
        state.language = Language::English;
        profile.save_desktop(&state).unwrap();

        let reopened = profile.load_desktop().unwrap();
        assert_eq!(reopened.language, Language::English);
        assert!(reopened.start_minimized);
        assert_eq!(
            profile.window_title(reopened.language),
            "MuseLink · Development"
        );
        state.language = Language::Chinese;
        profile.save_desktop(&state).unwrap();
        let reopened_zh = profile.load_desktop().unwrap();
        assert_eq!(reopened_zh.language, Language::Chinese);
        assert_eq!(
            profile.window_title(reopened_zh.language),
            "Muse连接器 · 开发隔离"
        );
        state.language = Language::Japanese;
        profile.save_desktop(&state).unwrap();
        let reopened_ja = profile.load_desktop().unwrap();
        assert_eq!(reopened_ja.language, Language::Japanese);
        assert_eq!(
            profile.window_title(reopened_ja.language),
            "MuseLink · 開発モード"
        );
        state.language = Language::Korean;
        profile.save_desktop(&state).unwrap();
        let reopened_ko = profile.load_desktop().unwrap();
        assert_eq!(reopened_ko.language, Language::Korean);
        assert_eq!(
            profile.window_title(reopened_ko.language),
            "MuseLink · 개발 모드"
        );
        assert!(!DesktopState::default().start_minimized);
        assert!(DesktopState::default().close_to_tray);
        assert!(DesktopState::default().update_notifications_enabled);
        std::fs::write(
            profile.state_path(),
            r#"{"close_to_tray":false,"provider":{"kind":"cloudflare_quick"}}"#,
        )
        .unwrap();
        let legacy = profile.load_desktop().unwrap();
        assert!(!legacy.close_to_tray);
        assert!(legacy.update_notifications_enabled);
        assert_eq!(legacy.provider.kind, ProviderKind::Tailscale);
        std::fs::write(
            profile.state_path(),
            r#"{"provider":{"kind":"tailscale_serve"}}"#,
        )
        .unwrap();
        let serve = profile.load_desktop().unwrap();
        assert_eq!(serve.provider.kind, ProviderKind::TailscaleServe);
        assert!(serve.provider.kind.is_tailscale());
        assert_eq!(serve.provider.https_port, 443);
        std::fs::write(
            profile.state_path(),
            r#"{"provider":{"kind":"tailscale_serve","https_port":8443}}"#,
        )
        .unwrap();
        let serve_custom = profile.load_desktop().unwrap();
        assert_eq!(serve_custom.provider.kind, ProviderKind::TailscaleServe);
        assert_eq!(serve_custom.provider.https_port, 8443);
        std::fs::remove_file(profile.state_path()).unwrap();
        std::fs::remove_dir(home).unwrap();
    }

    #[test]
    fn locale_tags_map_supported_languages_and_fallback_to_english() {
        for tag in [
            "zh",
            "zh-CN",
            "zh_CN.UTF-8",
            "zh-Hans",
            "zh-Hans-CN",
            "zh-SG",
            "zh-TW",
            "zh_TW.UTF-8",
            "zh-HK",
            "zh-Hant-HK",
            "ZH_CN",
        ] {
            assert_eq!(
                Language::from_locale_tag(tag),
                Some(Language::Chinese),
                "expected Chinese for {tag}"
            );
        }
        for tag in ["ja", "ja-JP", "ja_JP.UTF-8", "JA_JP@euro"] {
            assert_eq!(
                Language::from_locale_tag(tag),
                Some(Language::Japanese),
                "expected Japanese for {tag}"
            );
        }
        for tag in ["ko", "ko-KR", "ko_KR.UTF-8", "KO_KR@euro"] {
            assert_eq!(
                Language::from_locale_tag(tag),
                Some(Language::Korean),
                "expected Korean for {tag}"
            );
        }
        for tag in ["en", "en-US", "en_GB.UTF-8", "C", "C.UTF-8", "POSIX"] {
            assert_eq!(
                Language::from_locale_tag(tag),
                Some(Language::English),
                "expected English for {tag}"
            );
        }
        for tag in ["", "  ", "fr-FR", "de_DE.UTF-8", "es-ES", "ru_RU"] {
            assert_eq!(
                Language::from_locale_tag(tag),
                None,
                "expected None for unsupported {tag}"
            );
        }

        assert_eq!(
            Language::from_locale_tags(["fr-FR", "de-DE"]),
            Language::English
        );
        assert_eq!(
            Language::from_locale_tags(["en-US", "zh-CN"]),
            Language::English
        );
        assert_eq!(
            Language::from_locale_tags(["fr-FR", "en-GB", "zh-CN"]),
            Language::English
        );
        assert_eq!(
            Language::from_locale_tags(["zh-TW", "en-US"]),
            Language::Chinese
        );
        assert_eq!(
            Language::from_locale_tags(["de-DE", "ja-JP"]),
            Language::Japanese
        );
        assert_eq!(
            Language::from_locale_tags(["de-DE", "ko-KR"]),
            Language::Korean
        );
        assert_eq!(
            Language::from_locale_tags([] as [&str; 0]),
            Language::English
        );
    }

    #[test]
    fn posix_locale_env_follows_priority_and_c_locale_fallback() {
        assert_eq!(
            Language::from_locale_tags(posix_locale_tags(None, None, None, None)),
            Language::English
        );
        assert_eq!(
            Language::from_locale_tags(posix_locale_tags(
                Some("C"),
                None,
                Some("zh_CN.UTF-8"),
                Some("zh_CN:ja")
            )),
            Language::English
        );
        assert_eq!(
            Language::from_locale_tags(posix_locale_tags(None, None, Some("POSIX"), Some("zh_CN"))),
            Language::English
        );
        assert_eq!(
            Language::from_locale_tags(posix_locale_tags(
                None,
                None,
                Some("C.UTF-8"),
                Some("ja_JP")
            )),
            Language::English
        );
        assert_eq!(
            Language::from_locale_tags(posix_locale_tags(
                None,
                Some("ja_JP.UTF-8"),
                Some("zh_CN.UTF-8"),
                None
            )),
            Language::Japanese
        );
        assert_eq!(
            Language::from_locale_tags(posix_locale_tags(
                Some("fr_FR.UTF-8"),
                None,
                Some("zh_CN.UTF-8"),
                None
            )),
            Language::English
        );
        assert_eq!(
            Language::from_locale_tags(posix_locale_tags(
                None,
                None,
                Some("en_US.UTF-8"),
                Some("fr:zh_TW:en")
            )),
            Language::Chinese
        );
        assert_eq!(
            Language::from_locale_tags(posix_locale_tags(None, None, Some("zh_CN.UTF-8"), None)),
            Language::Chinese
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_system_locale_query_returns_non_empty_tags() {
        let tags = system_locale_tags();
        assert!(
            !tags.is_empty(),
            "Windows UI locale query should return at least one tag"
        );
    }

    #[test]
    fn development_cannot_write_production_and_pause_survives_reload() {
        let home = std::env::temp_dir().join(format!("muse-profile-{}", token::generate()));
        let p = RuntimeProfile {
            kind: ProfileKind::Development,
            home: home.clone(),
            onboarding_qa: false,
        };
        assert!(p.require_production().is_err());
        p.initialize_development().unwrap();
        let mut cfg = BridgeConfig::load_from(&p.config_path()).unwrap();
        assert!(p.validate_config_scope(&cfg).is_ok());
        cfg.roots.insert("outside".into(), std::env::temp_dir());
        assert!(p.validate_config_scope(&cfg).is_err());
        assert!(same_location(&home, home.parent().unwrap()));
        assert!(same_location(home.parent().unwrap(), &home));
        let mut state = DesktopState {
            desired_enabled: true,
            ..Default::default()
        };
        p.save_desktop(&state).unwrap();
        state.desired_enabled = false;
        p.save_desktop(&state).unwrap();
        assert!(!p.load_desktop().unwrap().desired_enabled);
        assert_eq!(
            BridgeConfig::load_from(&p.config_path()).unwrap().port,
            18795
        );
        std::fs::remove_dir_all(home).unwrap();
    }
}
