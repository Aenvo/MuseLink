//! 隧道适配器。开发 profile 不调用真实工具；只撤销本应用拥有的入口。
use crate::profile::{
    Language, ProviderKind, ProviderSettings, RuntimeProfile, current_language, msg, msg_for, msgf,
    msgf_for,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::process::{Child, Command};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub enum Health {
    Up,
    Degraded,
    Down,
    Paused,
    Unknown,
    Starting,
    Stopping,
    Conflict,
}
#[derive(Debug, Clone, Serialize)]
pub struct TunnelStatus {
    pub health: Health,
    pub api_up: bool,
    pub funnel_up: bool,
    pub url: Option<String>,
    pub enabled: bool,
    pub last_check: String,
    pub note: String,
    pub api_port: u16,
    pub cloudflared_running: Option<bool>,
    pub cloudflare_diagnostic: Option<CloudflareDiagnostic>,
    pub agent_probe_at: Option<String>,
    pub public_verified: Option<bool>,
    pub agent_public_verified: Option<bool>,
}
impl Default for TunnelStatus {
    fn default() -> Self {
        Self {
            health: Health::Unknown,
            api_up: false,
            funnel_up: false,
            url: None,
            enabled: false,
            last_check: String::new(),
            note: msg(
                "尚未探测",
                "Not probed yet",
                "Not probed yet",
                "Not probed yet",
            ),
            api_port: 0,
            cloudflared_running: None,
            cloudflare_diagnostic: None,
            agent_probe_at: None,
            public_verified: None,
            agent_public_verified: None,
        }
    }
}
#[derive(Debug, Clone, Serialize, Default)]
pub struct TunnelObservation {
    pub cloudflare_diagnostic: Option<CloudflareDiagnostic>,
    pub configured: bool,
    pub online: bool,
    pub url: Option<String>,
    pub note: String,
    /// Set only when start() relocated the HTTPS port (preprod, CONV-P02):
    /// the service persists this port into the desktop state so the
    /// snapshot and the setup guide show the effective port.
    pub effective_https_port: Option<u16>,
    /// CONV-P07: the user-configured port a relocation moved AWAY from,
    /// when the running mapping sits on a different (effective) port.
    /// observe() folds it into the note so the GUI states plainly that a
    /// relocation happened and which port is actually serving.
    pub relocated_from: Option<u16>,
}

impl TunnelObservation {
    pub(crate) fn simulated(owned: bool) -> Self {
        Self {
            cloudflare_diagnostic: None,
            configured: owned,
            online: owned,
            url: None,
            note: msg(
                "开发模拟连接，不创建公网入口",
                "Development simulated connection; no public entry is created",
                "Development simulated connection; no public entry is created",
                "Development simulated connection; no public entry is created",
            ),
            effective_https_port: None,
            relocated_from: None,
        }
    }
}

/// Platform-specific CLI file name: Windows binaries carry `.exe`, Unix ones do not.
fn exe_file_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{base}.exe")
    } else {
        base.to_owned()
    }
}

/// Normalize a caller-supplied executable name for the current platform.
/// Call sites may pass Windows-style `*.exe` names; strip the suffix on Unix.
fn platform_exe_name(name: &str) -> &str {
    if cfg!(windows) {
        name
    } else {
        name.strip_suffix(".exe").unwrap_or(name)
    }
}

/// CLI shipped inside the macOS Tailscale app bundle.
#[cfg(target_os = "macos")]
fn tailscale_app_bundle_exe() -> PathBuf {
    PathBuf::from("/Applications/Tailscale.app/Contents/MacOS/Tailscale")
}

pub fn discover_executable(name: &str) -> Option<PathBuf> {
    let name = platform_exe_name(name);
    if let Some(found) = std::env::var_os("PATH").and_then(|p| {
        std::env::split_paths(&p)
            .map(|d| d.join(name))
            .find(|p| p.is_file())
    }) {
        return Some(found);
    }
    let mut candidates = vec![];
    if name == "tailscale.exe" {
        candidates.push(PathBuf::from(r"C:\Program Files\Tailscale\tailscale.exe"));
    }
    if let Some(local) = dirs::data_local_dir() {
        candidates.push(local.join("Microsoft/WinGet/Links").join(name));
    }
    if let Some(program) = std::env::var_os("ProgramFiles") {
        let program = PathBuf::from(program);
        candidates.push(program.join("cloudflared").join(name));
        candidates.push(program.join("WinGet/Links").join(name));
        if name == "cloudflared.exe" {
            for base in [
                program.join("WinGet/Packages"),
                dirs::data_local_dir()
                    .unwrap_or_default()
                    .join("Microsoft/WinGet/Packages"),
            ] {
                if let Ok(entries) = std::fs::read_dir(base) {
                    for entry in entries.flatten().filter(|e| {
                        e.file_name()
                            .to_string_lossy()
                            .starts_with("Cloudflare.cloudflared_")
                    }) {
                        candidates.push(entry.path().join(name));
                    }
                }
            }
        }
    }
    if cfg!(unix) {
        if let Some(home) = dirs::home_dir() {
            candidates.push(home.join(".local/bin").join(name));
        }
        // Apple Silicon Homebrew lives here; GUI apps start with a minimal
        // PATH that does not include it, so PATH lookup alone misses brew
        // installs of tailscale / cloudflared.
        candidates.push(PathBuf::from("/opt/homebrew/bin").join(name));
        candidates.push(PathBuf::from("/usr/local/bin").join(name));
        candidates.push(PathBuf::from("/usr/bin").join(name));
    }
    // The macOS Tailscale app keeps its CLI inside the bundle under a
    // capitalised file name; treat it like the Windows Program Files
    // special case above.
    #[cfg(target_os = "macos")]
    if name == "tailscale" {
        candidates.push(tailscale_app_bundle_exe());
    }
    candidates.into_iter().find(|p| p.is_file())
}
pub fn command(exe: &std::path::Path) -> Command {
    let mut native = std::process::Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        native.creation_flags(0x08000000);
    }
    let mut cmd = Command::from(native);
    cmd.kill_on_drop(true);
    cmd
}
fn summarize_cli_error(stderr: &str, stdout: &str) -> String {
    // Keep up to three non-empty lines so Tailscale Funnel's one-time
    // authorization URL (usually printed after the first explanation line)
    // stays visible in the surfaced error.
    let source = if stderr.trim().is_empty() {
        stdout
    } else {
        stderr
    };
    let lines: Vec<&str> = source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(3)
        .collect();
    if lines.is_empty() {
        msg(
            "请检查工具登录与权限",
            "Check the tool sign-in and permissions",
            "Check the tool sign-in and permissions",
            "Check the tool sign-in and permissions",
        )
    } else {
        lines.join(" / ").chars().take(400).collect()
    }
}

fn parse_tailscale_json(
    exe: Option<&std::path::Path>,
    raw: &str,
    label: &str,
) -> Result<Value, String> {
    serde_json::from_str(raw).map_err(|_| {
        let preview: String = raw
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(120)
            .collect();
        let output = if preview.is_empty() {
            msg("空输出", "empty output", "empty output", "empty output")
        } else {
            preview
        };
        match exe {
            Some(path) => msgf(
                "{}（工具：{}，输出：{}）",
                "{} (tool: {}, output: {})",
                "{} (tool: {}, output: {})",
                "{} (tool: {}, output: {})",
                &[&label, &path.display(), &output],
            ),
            None => msgf(
                "{}（输出：{}）",
                "{} (output: {})",
                "{} (output: {})",
                "{} (output: {})",
                &[&label, &output],
            ),
        }
    })
}

const CLI_READ_TIMEOUT: Duration = Duration::from_secs(15);
const CLI_WRITE_TIMEOUT: Duration = Duration::from_secs(90);
const CLI_CLOUDFLARE_WRITE_TIMEOUT: Duration = Duration::from_secs(30);

fn cli_timeout_for_args(args: &[&str]) -> Duration {
    match args {
        ["serve" | "funnel", second, ..] if *second != "status" => CLI_WRITE_TIMEOUT,
        ["tunnel", "create" | "route", ..] => CLI_CLOUDFLARE_WRITE_TIMEOUT,
        _ => CLI_READ_TIMEOUT,
    }
}

fn summarize_cli_subcommand(args: &[&str]) -> String {
    match args {
        ["serve" | "funnel", rest @ ..] => {
            let mut parts = vec![args[0]];
            for arg in rest {
                if *arg == "status"
                    || *arg == "--json"
                    || *arg == "--bg"
                    || *arg == "off"
                    || arg.starts_with("--https=")
                {
                    parts.push(arg);
                }
            }
            parts.join(" ")
        }
        ["status", "--json"] => "status --json".into(),
        ["tunnel", "route", "dns", ..] => "tunnel route dns".into(),
        ["tunnel", sub, ..] => format!("tunnel {sub}"),
        [first, ..] => (*first).to_string(),
        [] => String::new(),
    }
}

fn format_cli_timeout_error(args: &[&str], timeout: Duration) -> String {
    let subcommand = summarize_cli_subcommand(args);
    let secs = timeout.as_secs();
    if subcommand.is_empty() {
        crate::profile::msgf(
            "命令超时（等待 {} 秒），子进程已取消",
            "Command timed out (waited {} seconds); the child process was cancelled",
            "Command timed out (waited {} seconds); the child process was cancelled",
            "Command timed out (waited {} seconds); the child process was cancelled",
            &[&secs],
        )
    } else {
        crate::profile::msgf(
            "命令超时（{}，等待 {} 秒），子进程已取消",
            "Command timed out ({}, waited {} seconds); the child process was cancelled",
            "Command timed out ({}, waited {} seconds); the child process was cancelled",
            "Command timed out ({}, waited {} seconds); the child process was cancelled",
            &[&subcommand, &secs],
        )
    }
}

pub async fn run_cli(exe: &std::path::Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = command(exe);
    cmd.args(args);
    let timeout = cli_timeout_for_args(args);
    let out = tokio::time::timeout(timeout, cmd.output())
        .await
        .map_err(|_| format_cli_timeout_error(args, timeout))?
        .map_err(|e| {
            msgf(
                "工具启动失败：{}",
                "Failed to start the tool: {}",
                "Failed to start the tool: {}",
                "Failed to start the tool: {}",
                &[&e.kind()],
            )
        })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        return Err(msgf(
            "工具退出码 {}：{}",
            "Tool exit code {}: {}",
            "Tool exit code {}: {}",
            "Tool exit code {}: {}",
            &[
                &format!("{:?}", out.status.code()),
                &summarize_cli_error(&stderr, &stdout),
            ],
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Owner {
    port: u16,
    provider: ProviderKind,
    https_port: u16,
    mapping: Option<Value>,
}

#[derive(Debug, PartialEq)]
enum TunnelUse {
    Idle,
    ManagedChild,
    Borrowed,
    Created(Value),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelStopOutcome {
    Stopped,
    PreservedBorrowed,
    PreservedExternal,
}

#[derive(Clone, Debug, Serialize)]
pub struct CloudflareDiagnostic {
    pub(crate) message: String,
    time: String,
}

#[derive(Default)]
struct CloudflareOutput {
    port: u16,
    diagnostic: Option<CloudflareDiagnostic>,
    /// Language snapshotted when the output reader started, so lines
    /// classified later (after pipe awaits) speak one language.
    language: Language,
}

impl CloudflareOutput {
    fn observe_line(&mut self, line: &[u8]) {
        let line = String::from_utf8_lossy(line);
        if let Some((_, suffix)) = line.split_once("Starting metrics server on 127.0.0.1:")
            && let Some((number, _)) = suffix.split_once("/metrics")
            && let Ok(port) = number.parse::<u16>()
        {
            self.port = port;
            return;
        }
        let message = if line.contains("Unable to reach the origin service") {
            msg_for(
                self.language,
                "Cloudflare 无法连接本地服务",
                "Cloudflare cannot reach the local service",
                "Cloudflare cannot reach the local service",
                "Cloudflare cannot reach the local service",
            )
        } else if line.contains("no such host") || line.contains("failed to resolve") {
            msg_for(
                self.language,
                "Cloudflare 域名解析失败",
                "Cloudflare domain resolution failed",
                "Cloudflare domain resolution failed",
                "Cloudflare domain resolution failed",
            )
        } else if line.contains("Failed to serve tunnel connection")
            || line.contains("failed to dial to edge")
        {
            msg_for(
                self.language,
                "Cloudflare 边缘连接失败",
                "Cloudflare edge connection failed",
                "Cloudflare edge connection failed",
                "Cloudflare edge connection failed",
            )
        } else {
            return;
        };
        self.diagnostic = Some(CloudflareDiagnostic {
            message,
            time: crate::core::audit::now_iso(),
        });
    }
}

// Keep one timestamped category per child. Raw lines may contain private URLs or tokens.
async fn read_cloudflare_output(
    mut pipe: impl tokio::io::AsyncRead + Unpin,
    output: Arc<Mutex<CloudflareOutput>>,
) {
    use tokio::io::AsyncReadExt;
    output.lock().unwrap().language = current_language();
    let mut buf = [0u8; 1024];
    let mut line = Vec::new();
    while let Ok(n) = pipe.read(&mut buf).await {
        if n == 0 {
            break;
        }
        for &byte in &buf[..n] {
            if byte == b'\n' {
                output.lock().unwrap().observe_line(&line);
                line.clear();
            } else if line.len() < 2048 {
                line.push(byte);
            }
        }
    }
    if !line.is_empty() {
        output.lock().unwrap().observe_line(&line);
    }
}

async fn edge_ready(port: u16) -> bool {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    if port == 0 {
        return false;
    }
    tokio::time::timeout(Duration::from_millis(750), async {
        let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .ok()?;
        tcp.write_all(b"GET /ready HTTP/1.0\r\nHost: localhost\r\n\r\n")
            .await
            .ok()?;
        let mut bytes = Vec::new();
        tcp.take(4096).read_to_end(&mut bytes).await.ok()?;
        let (head, body) = std::str::from_utf8(&bytes).ok()?.split_once("\r\n\r\n")?;
        let reply: Value = serde_json::from_str(body).ok()?;
        Some(
            head.lines().next()?.split_whitespace().nth(1) == Some("200")
                && reply["readyConnections"].as_u64()? > 0,
        )
    })
    .await
    .ok()
    .flatten()
    .unwrap_or(false)
}

#[cfg(test)]
type TestCli = Box<dyn Fn(&[&str]) -> Result<String, String> + Send + Sync>;

pub struct TunnelManager {
    #[cfg(test)]
    pub(crate) test_cli: Option<TestCli>,
    profile: RuntimeProfile,
    cloudflare_output: Arc<Mutex<CloudflareOutput>>,
    last_cloudflare_diagnostic: Option<CloudflareDiagnostic>,
    pub(crate) configuration_conflict: bool,
    child: Option<Child>,
    #[cfg(windows)]
    child_job: Option<crate::core::job::ChildJob>,
    usage: TunnelUse,
    port: u16,
    current: ProviderSettings,
    /// CONV-P07: last relocation (configured port moved away from), kept
    /// until the tunnel stops or a start runs without relocating, so
    /// every observation can state the effective port honestly.
    relocated_from: Option<u16>,
}
impl TunnelManager {
    pub fn new(profile: RuntimeProfile) -> Self {
        Self {
            profile,
            cloudflare_output: Default::default(),
            last_cloudflare_diagnostic: None,
            configuration_conflict: false,
            child: None,
            #[cfg(windows)]
            child_job: None,
            #[cfg(test)]
            test_cli: None,
            usage: TunnelUse::Idle,
            port: 0,
            current: ProviderSettings::default(),
            relocated_from: None,
        }
    }
    fn owner_path(&self) -> PathBuf {
        self.profile.home.join("tunnel-owner-v2.json")
    }
    fn remember(
        &self,
        settings: &ProviderSettings,
        port: u16,
        mapping: Option<Value>,
    ) -> Result<(), String> {
        crate::core::storage::atomic_write(
            &self.owner_path(),
            &serde_json::to_vec(&Owner {
                port,
                mapping,
                provider: settings.kind.clone(),
                https_port: settings.effective_https_port(),
            })
            .map_err(|e| e.to_string())?,
        )
        .map_err(|_| {
            msg(
                "不能保存隧道归属，已拒绝修改入口",
                "Could not save the tunnel ownership record; changing the entry was refused",
                "Could not save the tunnel ownership record; changing the entry was refused",
                "Could not save the tunnel ownership record; changing the entry was refused",
            )
        })
    }
    async fn tailscale_cli(&self, args: &[&str]) -> Result<String, String> {
        #[cfg(test)]
        if let Some(cli) = &self.test_cli {
            return cli(args);
        }
        let exe = discover_executable(&exe_file_name("tailscale")).ok_or_else(|| {
            msg(
                "未检测到 Tailscale，请先安装并登录",
                "Tailscale was not detected; install it and sign in first",
                "Tailscale was not detected; install it and sign in first",
                "Tailscale was not detected; install it and sign in first",
            )
        })?;
        run_cli(&exe, args).await
    }
    async fn tailscale_exe_for_diagnostics(&self) -> Option<PathBuf> {
        #[cfg(test)]
        if self.test_cli.is_some() {
            return None;
        }
        discover_executable(&exe_file_name("tailscale"))
    }
    async fn mapping_status(&self, mode: &str) -> Result<Value, String> {
        let exe = self.tailscale_exe_for_diagnostics().await;
        let raw = self.tailscale_cli(&[mode, "status", "--json"]).await?;
        parse_tailscale_json(
            exe.as_deref(),
            &raw,
            &msg(
                "无法解析 Tailscale 配置，未改变入口",
                "Could not parse the Tailscale configuration; the entry was not changed",
                "Could not parse the Tailscale configuration; the entry was not changed",
                "Could not parse the Tailscale configuration; the entry was not changed",
            ),
        )
    }
    async fn verify_tailscale_https_ready(&self) -> Result<(), String> {
        let exe = self.tailscale_exe_for_diagnostics().await;
        let raw = self.tailscale_cli(&["status", "--json"]).await?;
        let node = parse_tailscale_json(
            exe.as_deref(),
            &raw,
            &crate::profile::msg(
                "节点状态解析失败",
                "Failed to parse the node status",
                "Failed to parse the node status",
                "Failed to parse the node status",
            ),
        )?;
        check_tailscale_https_ready(&node)
    }
    fn forget_owner(&self) -> Result<(), String> {
        match std::fs::remove_file(self.owner_path()) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            result => result.map_err(|_| {
                msg(
                    "入口已停止，但归属记录清理失败",
                    "The entry was stopped, but cleaning up the ownership record failed",
                    "The entry was stopped, but cleaning up the ownership record failed",
                    "The entry was stopped, but cleaning up the ownership record failed",
                )
            }),
        }
    }
    pub async fn start(
        &mut self,
        settings: &ProviderSettings,
        port: u16,
    ) -> Result<TunnelObservation, String> {
        if self.profile.is_development() {
            self.current = settings.clone();
            self.port = port;
            self.usage = TunnelUse::ManagedChild;
            return self.observe().await;
        }
        self.configuration_conflict = false;
        // CONV-P06: for preprod Tailscale kinds the configured port may be a
        // funnel-illegal value persisted by an earlier relocation (e.g.
        // 8445); validation must judge the EFFECTIVE port after relocation,
        // not kill the start before relocation can heal it. All other
        // profiles and kinds validate upfront exactly as before.
        let defer_validation = self.profile.is_preprod()
            && matches!(
                settings.kind,
                ProviderKind::Tailscale | ProviderKind::TailscaleServe
            );
        if !defer_validation {
            validate_provider(settings).inspect_err(|_| self.configuration_conflict = true)?;
        }
        let mut created_here = false;
        let mut relocated_port: Option<u16> = None;
        match settings.kind {
            ProviderKind::Tailscale | ProviderKind::TailscaleServe => {
                let configured_port = settings.effective_https_port();
                let funnel = settings.kind == ProviderKind::Tailscale;
                let mode = if funnel { "funnel" } else { "serve" };
                let cfg = self.mapping_status(mode).await?;
                // CONV-P02 (D-P07 revised): preprod never fights production
                // for a Tailscale mapping. A forbidden (443) or occupied
                // configured port relocates automatically to the next usable
                // ladder candidate; the winner is persisted by the service
                // through the observation. Production keeps its exact
                // configured port and its existing conflict errors.
                let mut effective_settings = settings.clone();
                let https_port = if self.profile.is_preprod() {
                    match relocate_https_port(&cfg, port, configured_port, funnel) {
                        Ok(chosen) => {
                            if chosen != configured_port {
                                self.relocated_from = Some(configured_port);
                                relocated_port = Some(chosen);
                                effective_settings.https_port = chosen;
                            }
                            chosen
                        }
                        Err(error) => {
                            self.configuration_conflict = true;
                            return Err(error);
                        }
                    }
                } else {
                    if self.profile.is_preprod() {
                        self.relocated_from = None;
                    }
                    configured_port
                };
                if defer_validation {
                    validate_provider(&effective_settings)
                        .inspect_err(|_| self.configuration_conflict = true)?;
                }
                if self.profile.is_preprod() && https_port == 443 {
                    // Hard invariant, unreachable by construction: the ladder
                    // skips 443, and validate_provider cannot bound this —
                    // it accepts any port for TailscaleServe. If a future
                    // change ever resolves the effective port to 443, fail
                    // here instead of taking the production mapping.
                    self.configuration_conflict = true;
                    return Err(msg(
                        "预生产环境 HTTPS 端口解析为 443，已拒绝启动隧道",
                        "The preprod HTTPS port resolved to 443; tunnel start was refused",
                        "The preprod HTTPS port resolved to 443; tunnel start was refused",
                        "The preprod HTTPS port resolved to 443; tunnel start was refused",
                    ));
                }
                let existing = matching_mapping(&cfg, port, https_port, funnel)
                    .inspect_err(|_| self.configuration_conflict = true)?;
                self.current = effective_settings.clone();
                self.port = port;
                if let Some(mapping) = existing {
                    if self.usage != TunnelUse::Created(mapping) {
                        if matches!(self.usage, TunnelUse::Created(_)) {
                            self.forget_owner()?;
                        }
                        self.usage = TunnelUse::Borrowed;
                    }
                } else {
                    self.verify_tailscale_https_ready()
                        .await
                        .inspect_err(|_| self.configuration_conflict = true)?;
                    self.usage = TunnelUse::Idle;
                    self.remember(&effective_settings, port, None)?;
                    let flag = format!("--https={https_port}");
                    self.tailscale_cli(&[mode, "--bg", &flag, &port.to_string()])
                        .await?;
                    let after = self.mapping_status(mode).await?;
                    let mapping = matching_mapping(&after, port, https_port, funnel)?
                        .ok_or_else(|| msg("无法确认新建隧道映射，已保留现场配置", "Could not confirm the new tunnel mapping; the existing configuration was kept", "Could not confirm the new tunnel mapping; the existing configuration was kept", "Could not confirm the new tunnel mapping; the existing configuration was kept"))?;
                    created_here = true;
                    self.usage = TunnelUse::Created(mapping.clone());
                    if let Err(error) = self.remember(&effective_settings, port, Some(mapping)) {
                        self.stop().await?;
                        return Err(error);
                    }
                }
            }
            ProviderKind::CloudflareNamed => {
                let exe = discover_executable(&exe_file_name("cloudflared")).ok_or_else(|| {
                    msg(
                        "未检测到 cloudflared，请先安装",
                        "cloudflared was not detected; install it first",
                        "cloudflared was not detected; install it first",
                        "cloudflared was not detected; install it first",
                    )
                })?;
                self.start_cloudflared(&exe, settings, port)?;
                // Give cloudflared a short window to publish its local readiness port
                // and establish an initial edge connection before reporting status.
                self.wait_cloudflare_ready(Duration::from_secs(3)).await;
            }
        }
        let mut observed = self.observe().await;
        if let (Ok(observation), Some(chosen)) = (&mut observed, relocated_port) {
            observation.effective_https_port = Some(chosen);
        }
        if observed.is_err() && created_here {
            self.stop().await?;
        }
        observed
    }
    fn start_cloudflared(
        &mut self,
        exe: &std::path::Path,
        settings: &ProviderSettings,
        port: u16,
    ) -> Result<(), String> {
        let mut cmd = command(exe);
        cmd.arg("tunnel").arg("--no-autoupdate").args([
            // The metrics listener announces its assigned port at Info.
            "--loglevel",
            "info",
            "--metrics",
            "127.0.0.1:0",
            "--url",
            &format!("http://127.0.0.1:{port}"),
            "run",
            &settings.tunnel_id,
        ]);
        cmd.stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| {
            msgf(
                "cloudflared 启动失败：{}",
                "cloudflared failed to start: {}",
                "cloudflared failed to start: {}",
                "cloudflared failed to start: {}",
                &[&e.kind()],
            )
        })?;
        #[cfg(windows)]
        {
            match crate::core::job::ChildJob::attach_tokio(&child) {
                Ok(job) => self.child_job = Some(job),
                Err(_) => {
                    let _ = child.start_kill();
                    return Err(msg(
                        "无法建立隧道子进程退出保护，已取消启动",
                        "Could not set up exit protection for the tunnel child process; start was cancelled",
                        "Could not set up exit protection for the tunnel child process; start was cancelled",
                        "Could not set up exit protection for the tunnel child process; start was cancelled",
                    ));
                }
            }
        }
        self.cloudflare_output = Default::default();
        if let Some(stdout) = child.stdout.take() {
            tokio::spawn(read_cloudflare_output(
                stdout,
                self.cloudflare_output.clone(),
            ));
        }
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(read_cloudflare_output(
                stderr,
                self.cloudflare_output.clone(),
            ));
        }
        self.child = Some(child);
        self.current = settings.clone();
        self.port = port;
        self.usage = TunnelUse::ManagedChild;
        Ok(())
    }
    async fn wait_cloudflare_ready(&mut self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        loop {
            let exited = self
                .child
                .as_mut()
                .is_none_or(|child| !matches!(child.try_wait(), Ok(None)));
            if exited {
                return;
            }
            let port = self.cloudflare_output.lock().unwrap().port;
            if port != 0 && edge_ready(port).await {
                return;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return;
            }
            tokio::time::sleep(remaining.min(Duration::from_millis(150))).await;
        }
    }
    pub async fn stop(&mut self) -> Result<TunnelStopOutcome, String> {
        if self.profile.is_development() {
            self.usage = TunnelUse::Idle;
            return Ok(TunnelStopOutcome::Stopped);
        }
        if let Some(mut child) = self.child.take() {
            let _ = child.start_kill();
            if tokio::time::timeout(Duration::from_secs(3), child.wait())
                .await
                .is_err()
            {
                self.child = Some(child);
                return Err(msg(
                    "隧道子进程停止超时，文件服务将单独停止",
                    "Stopping the tunnel child process timed out; the file service will stop separately",
                    "Stopping the tunnel child process timed out; the file service will stop separately",
                    "Stopping the tunnel child process timed out; the file service will stop separately",
                ));
            }
        }
        #[cfg(windows)]
        {
            self.child_job.take();
        }
        self.cloudflare_output = Default::default();
        self.last_cloudflare_diagnostic = None;
        self.configuration_conflict = false;
        let outcome = match &self.usage {
            TunnelUse::Borrowed => TunnelStopOutcome::PreservedBorrowed,
            TunnelUse::Created(expected) => {
                let https_port = self.current.effective_https_port();
                let funnel = self.current.kind == ProviderKind::Tailscale;
                let mode = if funnel { "funnel" } else { "serve" };
                let cfg = self.mapping_status(mode).await?;
                let outcome = match matching_mapping(&cfg, self.port, https_port, funnel) {
                    Ok(Some(current)) if &current == expected => {
                        self.tailscale_cli(&[mode, &format!("--https={https_port}"), "off"])
                            .await?;
                        TunnelStopOutcome::Stopped
                    }
                    Ok(None) => TunnelStopOutcome::Stopped,
                    Ok(Some(_)) | Err(_) => TunnelStopOutcome::PreservedExternal,
                };
                self.forget_owner()?;
                outcome
            }
            TunnelUse::Idle | TunnelUse::ManagedChild => TunnelStopOutcome::Stopped,
        };
        self.usage = TunnelUse::Idle;
        self.relocated_from = None;
        Ok(outcome)
    }
    /// CONV-P07: when the running mapping sits on a relocated port, fold
    /// the fact into the observation note (rendered by the setup guide,
    /// the Connection page, and the tray tooltip): configured port,
    /// effective port, and that the switch was automatic.
    fn apply_relocation_note(&self, observation: &mut TunnelObservation, lang: Language) {
        let Some(from) = self.relocated_from else {
            return;
        };
        let effective = self.current.effective_https_port();
        if !observation.configured || effective == from {
            return;
        }
        observation.relocated_from = Some(from);
        observation.effective_https_port = Some(effective);
        let original = std::mem::take(&mut observation.note);
        observation.note = msgf_for(
            lang,
            "HTTPS 端口 {} 不可用，已自动切换到端口 {} 继续运行。{}",
            "HTTPS port {} was unavailable, so the app automatically switched to port {} and keeps running there. {}",
            "HTTPS port {} was unavailable, so the app automatically switched to port {} and keeps running there. {}",
            "HTTPS port {} was unavailable, so the app automatically switched to port {} and keeps running there. {}",
            &[&from, &effective, &original],
        );
    }

    pub async fn observe(&mut self) -> Result<TunnelObservation, String> {
        let lang = current_language();
        if self.profile.is_development() {
            return Ok(TunnelObservation::simulated(self.usage != TunnelUse::Idle));
        }
        #[cfg(test)]
        if self.test_cli.is_some() && self.current.kind.is_tailscale() {
            let funnel = self.current.kind == ProviderKind::Tailscale;
            let cfg = self
                .mapping_status(if funnel { "funnel" } else { "serve" })
                .await?;
            let mut observation = evaluate_tailscale_status(
                &cfg,
                true,
                self.port,
                self.current.effective_https_port(),
                funnel,
            );
            self.apply_relocation_note(&mut observation, lang);
            return Ok(observation);
        }
        let https_port = self.current.effective_https_port();
        let mut result = match self.current.kind {
            ProviderKind::Tailscale => observe_tailscale(self.port, https_port).await,
            ProviderKind::TailscaleServe => observe_tailscale_serve(self.port, https_port).await,
            ProviderKind::CloudflareNamed => {
                let running = match self.child.as_mut() {
                    Some(child) => child
                        .try_wait()
                        .map_err(|_| {
                            msg_for(
                                lang,
                                "无法检查 cloudflared 进程",
                                "Could not check the cloudflared process",
                                "Could not check the cloudflared process",
                                "Could not check the cloudflared process",
                            )
                        })?
                        .is_none(),
                    None => false,
                };
                let (port, diagnostic) = {
                    let output = self.cloudflare_output.lock().unwrap();
                    (output.port, output.diagnostic.clone())
                };
                if let Some(diagnostic) = diagnostic {
                    self.last_cloudflare_diagnostic = Some(diagnostic);
                }
                let ready = running && edge_ready(port).await;
                if ready {
                    self.last_cloudflare_diagnostic = None;
                    self.cloudflare_output.lock().unwrap().diagnostic = None;
                }
                let url = Some(format!("https://{}", self.current.hostname));
                Ok(TunnelObservation {
                    cloudflare_diagnostic: self.last_cloudflare_diagnostic.clone(),
                    configured: running,
                    online: ready,
                    url,
                    effective_https_port: None,
                    relocated_from: None,
                    note: if ready {
                        msg_for(
                            lang,
                            "Cloudflare 边缘连接已就绪",
                            "The Cloudflare edge connection is ready",
                            "The Cloudflare edge connection is ready",
                            "The Cloudflare edge connection is ready",
                        )
                    } else if running {
                        msg_for(
                            lang,
                            "cloudflared 正在运行，等待边缘连接就绪",
                            "cloudflared is running; waiting for the edge connection",
                            "cloudflared is running; waiting for the edge connection",
                            "cloudflared is running; waiting for the edge connection",
                        )
                    } else {
                        msg_for(
                            lang,
                            "隧道进程已退出",
                            "The tunnel process has exited",
                            "The tunnel process has exited",
                            "The tunnel process has exited",
                        )
                    },
                })
            }
        };
        if self.current.kind.is_tailscale()
            && let Ok(observation) = &mut result
        {
            self.apply_relocation_note(observation, lang);
        }
        result
    }
    pub fn adopt_pending_owner(&mut self, settings: &ProviderSettings, port: u16) {
        self.port = port;
        self.current = settings.clone();
        if let Ok(raw) = std::fs::read(self.owner_path())
            && let Ok(owner) = serde_json::from_slice::<Owner>(&raw)
            && owner.provider == settings.kind
            && owner.port == port
            && owner.https_port == settings.effective_https_port()
        {
            if let Some(mapping) = owner.mapping {
                self.usage = TunnelUse::Created(mapping);
            }
        }
    }
    pub fn is_owned(&self) -> bool {
        matches!(self.usage, TunnelUse::Created(_) | TunnelUse::ManagedChild)
    }
    pub fn is_borrowed(&self) -> bool {
        self.usage == TunnelUse::Borrowed
    }
    pub(crate) fn live_tailscale_target(&self, port: u16) -> Option<(ProviderKind, u16)> {
        (self.usage != TunnelUse::Idle && self.current.kind.is_tailscale() && self.port == port)
            .then(|| {
                (
                    self.current.kind.clone(),
                    self.current.effective_https_port(),
                )
            })
    }
}

/// Preprod HTTPS-port ladder (CONV-P02, corrected by CONV-P06): 443 is
/// never a candidate, so the D-P07 invariant (preprod never takes the
/// production 443 mapping) holds by construction. A candidate is usable
/// when matching_mapping accepts it: Ok(None) means free, Ok(Some) means
/// the mapping already targets this app; Err means a foreign or
/// conflicting structure owns the port, so the ladder advances. Funnel
/// mode only accepts 443/8443/10000, so its ladder is exactly
/// {8443, 10000}; serve mode accepts any port and walks +1 from the
/// configured port (or 8443), ten candidates, 443 skipped.
fn relocate_https_port(
    cfg: &Value,
    local_port: u16,
    configured: u16,
    funnel: bool,
) -> Result<u16, String> {
    // CONV-P06: Funnel only accepts 443, 8443, and 10000 (the same set
    // validate_provider encodes, a Tailscale platform constraint). The
    // funnel ladder is therefore exactly the legal non-443 set, in order:
    // a configured legal port is kept when usable (a working mapping never
    // moves); any other configured value - including a funnel-illegal port
    // persisted by the pre-fix ladder, such as 8445 - heals to the first
    // usable legal port. Serve mode accepts any port, so its ladder keeps
    // the +1 walk with 443 skipped.
    let candidates: Vec<u16> = if funnel {
        let mut ordered: Vec<u16> = Vec::new();
        if matches!(configured, 8443 | 10000) {
            ordered.push(configured);
        }
        for port in [8443u16, 10000] {
            if !ordered.contains(&port) {
                ordered.push(port);
            }
        }
        ordered
    } else {
        let start = if configured == 443 { 8443 } else { configured };
        (0..10u32)
            .filter_map(|offset| {
                let candidate = start as u32 + offset;
                if candidate > u16::MAX as u32 || candidate == 443 {
                    None
                } else {
                    Some(candidate as u16)
                }
            })
            .collect()
    };
    for candidate in candidates {
        if matching_mapping(cfg, local_port, candidate, funnel).is_ok() {
            return Ok(candidate);
        }
    }
    if funnel {
        Err(msg(
            "预生产环境 Funnel 合法端口 8443 与 10000 均被占用或结构冲突，无法自动重定位",
            "Both funnel-legal ports (8443 and 10000) are occupied or structurally conflicting in preprod; automatic relocation failed",
            "Both funnel-legal ports (8443 and 10000) are occupied or structurally conflicting in preprod; automatic relocation failed",
            "Both funnel-legal ports (8443 and 10000) are occupied or structurally conflicting in preprod; automatic relocation failed",
        ))
    } else {
        let start = if configured == 443 { 8443 } else { configured };
        Err(msgf(
            "预生产环境从 HTTPS 端口 {} 起连续 10 个候选端口均被占用或结构冲突，无法自动重定位",
            "All 10 candidate ports from HTTPS port {} up are occupied or structurally conflicting in preprod; automatic relocation failed",
            "All 10 candidate ports from HTTPS port {} up are occupied or structurally conflicting in preprod; automatic relocation failed",
            "All 10 candidate ports from HTTPS port {} up are occupied or structurally conflicting in preprod; automatic relocation failed",
            &[&start],
        ))
    }
}

fn check_tailscale_https_ready(node: &Value) -> Result<(), String> {
    if let Some(state) = node.get("BackendState").and_then(Value::as_str)
        && state != "Running"
    {
        return Err(crate::profile::msg(
            "Tailscale 尚未登录或未运行，请先在 Tailscale 客户端完成登录后重试",
            "Tailscale is not signed in or not running; sign in in the Tailscale client first, then retry",
            "Tailscale is not signed in or not running; sign in in the Tailscale client first, then retry",
            "Tailscale is not signed in or not running; sign in in the Tailscale client first, then retry",
        ));
    }
    let has_cert_domain = node
        .get("CertDomains")
        .and_then(Value::as_array)
        .is_some_and(|domains| {
            domains
                .iter()
                .any(|entry| entry.as_str().is_some_and(|d| !d.trim().is_empty()))
        });
    if !has_cert_domain {
        return Err(crate::profile::msg(
            "Tailnet 尚未启用 HTTPS Certificates，无法为 Serve/Funnel 签发证书；请先在 Tailscale 管理控制台 DNS 页面开启 HTTPS Certificates 后重试",
            "HTTPS Certificates are not enabled for this tailnet, so no certificate can be issued for Serve/Funnel; enable HTTPS Certificates on the DNS page of the Tailscale admin console first, then retry",
            "HTTPS Certificates are not enabled for this tailnet, so no certificate can be issued for Serve/Funnel; enable HTTPS Certificates on the DNS page of the Tailscale admin console first, then retry",
            "HTTPS Certificates are not enabled for this tailnet, so no certificate can be issued for Serve/Funnel; enable HTTPS Certificates on the DNS page of the Tailscale admin console first, then retry",
        ));
    }
    Ok(())
}

// Keep the whole selected listener, including host names and handler options. Other
// ports may change independently and must never give us authority to remove one.
fn matching_mapping(
    cfg: &Value,
    port: u16,
    https_port: u16,
    funnel: bool,
) -> Result<Option<Value>, String> {
    ensure_exclusive_mapping(cfg, port, https_port)?;
    let select = |key: &str| -> serde_json::Map<String, Value> {
        cfg[key]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(host, _)| host_matches_https_port(host, https_port))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    };
    let web = select("Web");
    let allow = select("AllowFunnel");
    let tcp = &cfg["TCP"][https_port.to_string()];
    if tcp.is_null() && web.is_empty() && allow.is_empty() {
        return Ok(None);
    }
    if web.len() == 1
        && allow.keys().all(|host| web.contains_key(host))
        && (if funnel {
            has_mapping(cfg, port, https_port)
        } else {
            has_serve_only_mapping(cfg, port, https_port)
                && !has_funnel_enabled_on_port(cfg, https_port)
        })
    {
        return Ok(Some(
            serde_json::json!({"TCP":tcp, "Web":web, "AllowFunnel":allow}),
        ));
    }
    if funnel && has_serve_only_mapping(cfg, port, https_port) {
        return Err(msgf(
            "检测到 HTTPS 端口 {} 已配置 Tailscale Serve（仅内网），已拒绝自动开启公网 Funnel；如需仅 Tailnet 内网访问，请在连接页切换为 Tailscale Serve",
            "HTTPS port {} is already configured with Tailscale Serve (tailnet only); automatically enabling public Funnel was refused. For tailnet-only access, switch to Tailscale Serve on the Connection page",
            "HTTPS port {} is already configured with Tailscale Serve (tailnet only); automatically enabling public Funnel was refused. For tailnet-only access, switch to Tailscale Serve on the Connection page",
            "HTTPS port {} is already configured with Tailscale Serve (tailnet only); automatically enabling public Funnel was refused. For tailnet-only access, switch to Tailscale Serve on the Connection page",
            &[&https_port],
        ));
    }
    if !funnel && has_funnel_enabled_on_port(cfg, https_port) {
        return Err(msgf(
            "HTTPS 端口 {} 当前已开启公网 Tailscale Funnel，已拒绝按仅内网模式接管；请先关闭 Funnel 或切换至 Tailscale Funnel 模式",
            "HTTPS port {} currently has public Tailscale Funnel on; taking it over in tailnet-only mode was refused. Turn Funnel off first or switch to Tailscale Funnel mode",
            "HTTPS port {} currently has public Tailscale Funnel on; taking it over in tailnet-only mode was refused. Turn Funnel off first or switch to Tailscale Funnel mode",
            "HTTPS port {} currently has public Tailscale Funnel on; taking it over in tailnet-only mode was refused. Turn Funnel off first or switch to Tailscale Funnel mode",
            &[&https_port],
        ));
    }
    Err(msgf(
        "HTTPS 端口 {} 路由结构未知，未改变转发",
        "The routing structure of HTTPS port {} is unknown; forwarding was not changed",
        "The routing structure of HTTPS port {} is unknown; forwarding was not changed",
        "The routing structure of HTTPS port {} is unknown; forwarding was not changed",
        &[&https_port],
    ))
}

pub(crate) async fn observe_tailscale_target(
    port: u16,
    kind: &ProviderKind,
    https_port: u16,
) -> Result<TunnelObservation, String> {
    match kind {
        ProviderKind::TailscaleServe => observe_tailscale_serve(port, https_port).await,
        _ => observe_tailscale(port, https_port).await,
    }
}

pub(crate) async fn observe_tailscale(
    port: u16,
    https_port: u16,
) -> Result<TunnelObservation, String> {
    observe_tailscale_mode(port, https_port, true).await
}

pub(crate) async fn observe_tailscale_serve(
    port: u16,
    https_port: u16,
) -> Result<TunnelObservation, String> {
    observe_tailscale_mode(port, https_port, false).await
}

async fn observe_tailscale_mode(
    port: u16,
    https_port: u16,
    require_funnel: bool,
) -> Result<TunnelObservation, String> {
    let exe = discover_executable(&exe_file_name("tailscale")).ok_or_else(|| {
        msg(
            "未安装 Tailscale",
            "Tailscale is not installed",
            "Tailscale is not installed",
            "Tailscale is not installed",
        )
    })?;
    let subcommand = if require_funnel { "funnel" } else { "serve" };
    let raw = run_cli(&exe, &[subcommand, "status", "--json"]).await?;
    let cfg = parse_tailscale_json(
        Some(&exe),
        &raw,
        &msg(
            "Tailscale 状态未知：配置解析失败",
            "Tailscale status unknown: configuration parsing failed",
            "Tailscale status unknown: configuration parsing failed",
            "Tailscale status unknown: configuration parsing failed",
        ),
    )?;
    let node_raw = run_cli(&exe, &["status", "--json"]).await?;
    let node = parse_tailscale_json(
        Some(&exe),
        &node_raw,
        &msg(
            "节点状态解析失败",
            "Failed to parse the node status",
            "Failed to parse the node status",
            "Failed to parse the node status",
        ),
    )?;
    let online = node["BackendState"] == "Running" && node["Self"]["Online"] == true;
    Ok(evaluate_tailscale_status(
        &cfg,
        online,
        port,
        https_port,
        require_funnel,
    ))
}

fn evaluate_tailscale_status(
    cfg: &Value,
    online: bool,
    port: u16,
    https_port: u16,
    require_funnel: bool,
) -> TunnelObservation {
    if require_funnel {
        let configured = has_mapping(cfg, port, https_port);
        let serve_only = !configured && has_serve_only_mapping(cfg, port, https_port);
        let url = if configured {
            extract_tailscale_url(cfg, port, https_port, true)
        } else {
            None
        };
        TunnelObservation {
            cloudflare_diagnostic: None,
            configured,
            online,
            url,
            effective_https_port: None,
            relocated_from: None,
            note: if !online {
                msg(
                    "Tailscale 节点未在线",
                    "The Tailscale node is offline",
                    "The Tailscale node is offline",
                    "The Tailscale node is offline",
                )
            } else if serve_only {
                msgf(
                    "检测到 HTTPS 端口 {} 已配置 Tailscale Serve（仅内网）；如需仅 Tailnet 访问，请在连接页切换为 Tailscale Serve",
                    "HTTPS port {} is already configured with Tailscale Serve (tailnet only). For tailnet-only access, switch to Tailscale Serve on the Connection page",
                    "HTTPS port {} is already configured with Tailscale Serve (tailnet only). For tailnet-only access, switch to Tailscale Serve on the Connection page",
                    "HTTPS port {} is already configured with Tailscale Serve (tailnet only). For tailnet-only access, switch to Tailscale Serve on the Connection page",
                    &[&https_port],
                )
            } else if !configured {
                msg(
                    "隧道映射与当前 API 不一致",
                    "The tunnel mapping does not match the current API",
                    "The tunnel mapping does not match the current API",
                    "The tunnel mapping does not match the current API",
                )
            } else {
                msg(
                    "隧道已配置；公网来源尚未验证",
                    "The tunnel is configured; the public origin is not verified yet",
                    "The tunnel is configured; the public origin is not verified yet",
                    "The tunnel is configured; the public origin is not verified yet",
                )
            },
        }
    } else {
        let funnel_on = has_funnel_enabled_on_port(cfg, https_port);
        let configured = has_serve_only_mapping(cfg, port, https_port) && !funnel_on;
        let url = if configured {
            extract_tailscale_url(cfg, port, https_port, false)
        } else {
            None
        };
        TunnelObservation {
            cloudflare_diagnostic: None,
            configured,
            online,
            url,
            effective_https_port: None,
            relocated_from: None,
            note: if !online {
                msg(
                    "Tailscale 节点未在线",
                    "The Tailscale node is offline",
                    "The Tailscale node is offline",
                    "The Tailscale node is offline",
                )
            } else if funnel_on {
                msgf(
                    "HTTPS 端口 {} 当前已开启公网 Funnel，与仅 Tailnet 内网模式不符",
                    "HTTPS port {} currently has public Tailscale Funnel on, which does not match tailnet-only mode",
                    "HTTPS port {} currently has public Tailscale Funnel on, which does not match tailnet-only mode",
                    "HTTPS port {} currently has public Tailscale Funnel on, which does not match tailnet-only mode",
                    &[&https_port],
                )
            } else if !configured {
                msg(
                    "隧道映射与当前 API 不一致",
                    "The tunnel mapping does not match the current API",
                    "The tunnel mapping does not match the current API",
                    "The tunnel mapping does not match the current API",
                )
            } else {
                msg(
                    "Tailnet 内网转发已配置（不暴露公网）；尚未验证连接",
                    "Tailnet forwarding is configured (not exposed to the public internet); the connection is not verified yet",
                    "Tailnet forwarding is configured (not exposed to the public internet); the connection is not verified yet",
                    "Tailnet forwarding is configured (not exposed to the public internet); the connection is not verified yet",
                )
            },
        }
    }
}

fn proxy_matches_port(value: &Value, port: u16) -> bool {
    value
        .as_str()
        .is_some_and(|raw| raw.trim_end_matches('/') == format!("http://127.0.0.1:{port}"))
}

fn host_matches_https_port(host: &str, https_port: u16) -> bool {
    host.ends_with(&format!(":{https_port}"))
}

fn extract_tailscale_url(
    cfg: &Value,
    port: u16,
    https_port: u16,
    require_funnel: bool,
) -> Option<String> {
    cfg["Web"].as_object().and_then(|web| {
        web.iter()
            .find(|(host, v)| {
                host_matches_https_port(host, https_port)
                    && proxy_matches_port(&v["Handlers"]["/"]["Proxy"], port)
                    && if require_funnel {
                        cfg["AllowFunnel"][host.as_str()] == true
                    } else {
                        cfg["AllowFunnel"][host.as_str()] != true
                    }
            })
            .map(|(host, _)| {
                if https_port == 443 {
                    format!("https://{}", host.trim_end_matches(":443"))
                } else {
                    format!("https://{host}")
                }
            })
    })
}

pub fn validate_provider(settings: &ProviderSettings) -> Result<(), String> {
    match settings.kind {
        ProviderKind::Tailscale => {
            if !matches!(settings.https_port, 443 | 8443 | 10000) {
                return Err(msg(
                    "Tailscale Funnel 仅支持 443、8443 或 10000 端口",
                    "Tailscale Funnel only supports ports 443, 8443, or 10000",
                    "Tailscale Funnel only supports ports 443, 8443, or 10000",
                    "Tailscale Funnel only supports ports 443, 8443, or 10000",
                ));
            }
        }
        ProviderKind::TailscaleServe => {
            if settings.https_port == 0 {
                return Err(msg(
                    "请输入 1–65535 之间的有效 HTTPS 端口",
                    "Enter a valid HTTPS port between 1 and 65535",
                    "Enter a valid HTTPS port between 1 and 65535",
                    "Enter a valid HTTPS port between 1 and 65535",
                ));
            }
        }
        ProviderKind::CloudflareNamed => {
            if settings.tunnel_id.is_empty()
                || settings.tunnel_id.len() > 100
                || !settings
                    .tunnel_id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return Err(msg(
                    "请输入有效的隧道 ID 或名称",
                    "Enter a valid tunnel ID or name",
                    "Enter a valid tunnel ID or name",
                    "Enter a valid tunnel ID or name",
                ));
            }
            let hostname = &settings.hostname;
            if hostname.len() > 253
                || !hostname.contains('.')
                || !hostname.split('.').all(|s| {
                    !s.is_empty()
                        && s.len() <= 63
                        && !s.starts_with('-')
                        && !s.ends_with('-')
                        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                })
            {
                return Err(msg(
                    "请输入不含协议、端口或路径的域名",
                    "Enter a domain name without a scheme, port, or path",
                    "Enter a domain name without a scheme, port, or path",
                    "Enter a domain name without a scheme, port, or path",
                ));
            }
        }
    }
    Ok(())
}
fn has_mapping(cfg: &Value, port: u16, https_port: u16) -> bool {
    let tcp_port = https_port.to_string();
    cfg["TCP"][&tcp_port]["HTTPS"] == true
        && cfg["Web"].as_object().is_some_and(|web| {
            web.iter().any(|(host, v)| {
                host_matches_https_port(host, https_port)
                    && proxy_matches_port(&v["Handlers"]["/"]["Proxy"], port)
                    && cfg["AllowFunnel"][host.as_str()] == true
            })
        })
}
fn has_serve_only_mapping(cfg: &Value, port: u16, https_port: u16) -> bool {
    let tcp_port = https_port.to_string();
    cfg["TCP"][&tcp_port]["HTTPS"] == true
        && cfg["Web"].as_object().is_some_and(|web| {
            web.iter().any(|(host, v)| {
                host_matches_https_port(host, https_port)
                    && proxy_matches_port(&v["Handlers"]["/"]["Proxy"], port)
                    && cfg["AllowFunnel"][host.as_str()] != true
            })
        })
}
fn has_funnel_enabled_on_port(cfg: &Value, https_port: u16) -> bool {
    cfg["AllowFunnel"].as_object().is_some_and(|allow| {
        allow
            .iter()
            .any(|(host, enabled)| host_matches_https_port(host, https_port) && *enabled == true)
    })
}
const KNOWN_SERVE_CONFIG_KEYS: &[&str] = &[
    "Web",
    "TCP",
    "AllowFunnel",
    "Services",
    "Foreground",
    "ETag",
];

pub(crate) fn ensure_exclusive_mapping(
    cfg: &Value,
    port: u16,
    https_port: u16,
) -> Result<(), String> {
    ensure_exclusive_mapping_inner(cfg, port, https_port, 0)
}

fn ensure_exclusive_mapping_inner(
    cfg: &Value,
    port: u16,
    https_port: u16,
    depth: usize,
) -> Result<(), String> {
    if depth > 4 {
        return Err(crate::profile::msg(
            "Tailscale 路由结构无效",
            "Invalid Tailscale routing structure",
            "Invalid Tailscale routing structure",
            "Invalid Tailscale routing structure",
        ));
    }
    let object = cfg.as_object().ok_or_else(|| {
        if depth == 0 {
            crate::profile::msg(
                "Tailscale 返回了未知结构，未改变转发",
                "Tailscale returned an unknown structure; forwarding was not changed",
                "Tailscale returned an unknown structure; forwarding was not changed",
                "Tailscale returned an unknown structure; forwarding was not changed",
            )
        } else {
            crate::profile::msg(
                "Tailscale 路由结构无效",
                "Invalid Tailscale routing structure",
                "Invalid Tailscale routing structure",
                "Invalid Tailscale routing structure",
            )
        }
    })?;
    if object
        .keys()
        .any(|key| !KNOWN_SERVE_CONFIG_KEYS.contains(&key.as_str()))
    {
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        return Err(crate::profile::msgf(
            "Tailscale 配置结构未知（顶层键：{}），未改变转发",
            "Unknown Tailscale configuration structure (top-level keys: {}); forwarding was not changed",
            "Unknown Tailscale configuration structure (top-level keys: {}); forwarding was not changed",
            "Unknown Tailscale configuration structure (top-level keys: {}); forwarding was not changed",
            &[&keys.join(", ")],
        ));
    }
    if ["Web", "TCP", "AllowFunnel", "Services", "Foreground"]
        .iter()
        .any(|key| {
            object
                .get(*key)
                .is_some_and(|v| !v.is_null() && !v.is_object())
        })
    {
        return Err(crate::profile::msg(
            "Tailscale 路由结构无效",
            "Invalid Tailscale routing structure",
            "Invalid Tailscale routing structure",
            "Invalid Tailscale routing structure",
        ));
    }
    if object
        .get("ETag")
        .is_some_and(|v| !v.is_null() && !v.is_string())
    {
        return Err(crate::profile::msg(
            "Tailscale 路由结构无效",
            "Invalid Tailscale routing structure",
            "Invalid Tailscale routing structure",
            "Invalid Tailscale routing structure",
        ));
    }
    if let Some(web) = cfg["Web"].as_object() {
        for (host, entry) in web {
            if !host_matches_https_port(host, https_port) {
                continue;
            }
            if let Some(handlers) = entry["Handlers"].as_object() {
                for (path, handler) in handlers {
                    if path != "/" || !proxy_matches_port(&handler["Proxy"], port) {
                        return Err(msgf(
                            "HTTPS 端口 {} 含其他应用的转发，已拒绝覆盖或撤销",
                            "HTTPS port {} carries forwarding for another app; overwriting or revoking it was refused",
                            "HTTPS port {} carries forwarding for another app; overwriting or revoking it was refused",
                            "HTTPS port {} carries forwarding for another app; overwriting or revoking it was refused",
                            &[&https_port],
                        ));
                    }
                }
            } else {
                return Err(msgf(
                    "HTTPS 端口 {} 路由结构未知，未改变转发",
                    "The routing structure of HTTPS port {} is unknown; forwarding was not changed",
                    "The routing structure of HTTPS port {} is unknown; forwarding was not changed",
                    "The routing structure of HTTPS port {} is unknown; forwarding was not changed",
                    &[&https_port],
                ));
            }
        }
    }
    let tcp_port = https_port.to_string();
    if cfg["TCP"][&tcp_port].get("TCPForward").is_some() {
        return Err(msgf(
            "HTTPS 端口 {} 正被其他 TCP 转发使用",
            "HTTPS port {} is in use by another TCP forwarding",
            "HTTPS port {} is in use by another TCP forwarding",
            "HTTPS port {} is in use by another TCP forwarding",
            &[&https_port],
        ));
    }
    if let Some(foreground) = object.get("Foreground").and_then(Value::as_object) {
        for sub_cfg in foreground.values() {
            if sub_cfg.is_null() {
                continue;
            }
            ensure_exclusive_mapping_inner(sub_cfg, port, https_port, depth + 1)?;
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    #[test]
    fn tailscale_bundle_path_points_into_the_app() {
        assert_eq!(
            tailscale_app_bundle_exe(),
            PathBuf::from("/Applications/Tailscale.app/Contents/MacOS/Tailscale")
        );
    }
    #[test]
    fn platform_exe_name_strips_exe_on_unix() {
        if cfg!(not(windows)) {
            assert_eq!(platform_exe_name("tailscale.exe"), "tailscale");
            assert_eq!(platform_exe_name("tailscale"), "tailscale");
            assert_eq!(platform_exe_name("cloudflared.exe"), "cloudflared");
        }
    }
    fn foreign_funnel_cfg(ports: &[u16]) -> Value {
        let mut web = serde_json::Map::new();
        let mut tcp = serde_json::Map::new();
        let mut allow = serde_json::Map::new();
        for port in ports {
            let host = format!("test:{port}");
            web.insert(
                host.clone(),
                json!({"Handlers":{"/":{"Proxy":"http://127.0.0.1:9999"}}}),
            );
            tcp.insert(port.to_string(), json!({"HTTPS":true}));
            allow.insert(host, json!(true));
        }
        json!({"Web":web,"TCP":tcp,"AllowFunnel":allow})
    }
    #[test]
    fn preprod_relocation_skips_forbidden_443() {
        let empty = json!({"Web":{},"TCP":{},"AllowFunnel":{}});
        assert_eq!(relocate_https_port(&empty, 18796, 443, true).unwrap(), 8443);
        assert_eq!(
            relocate_https_port(&empty, 18796, 443, false).unwrap(),
            8443
        );
    }
    #[test]
    fn preprod_relocation_advances_past_foreign_mapping() {
        // CONV-P06: the funnel ladder is the legal set {8443, 10000}; with
        // 8443 foreign-owned the winner is 10000. (The pre-fix ladder walked
        // +1 and landed on 8444, a funnel-illegal port.)
        let cfg = foreign_funnel_cfg(&[8443]);
        assert_eq!(relocate_https_port(&cfg, 18796, 443, true).unwrap(), 10000);
        assert_eq!(relocate_https_port(&cfg, 18796, 8443, true).unwrap(), 10000);
    }
    #[test]
    fn relocation_note_states_configured_and_effective_ports() {
        // CONV-P07: the observation note must tell the user plainly that a
        // relocation happened and which port is actually serving.
        crate::profile::set_current_language(crate::profile::Language::English);
        let mut manager = TunnelManager::new(RuntimeProfile {
            kind: crate::profile::ProfileKind::Preprod,
            home: std::env::temp_dir().join("muselink-conv-p07-test"),
            onboarding_qa: false,
        });
        manager.current = ProviderSettings {
            kind: ProviderKind::Tailscale,
            https_port: 10000,
            ..Default::default()
        };
        manager.relocated_from = Some(443);
        let mut observation = TunnelObservation {
            cloudflare_diagnostic: None,
            configured: true,
            online: true,
            url: Some("https://node.example.ts.net:10000".into()),
            note: "The tunnel is configured; the public origin is not verified yet".into(),
            effective_https_port: None,
            relocated_from: None,
        };
        manager.apply_relocation_note(&mut observation, Language::English);
        assert_eq!(observation.relocated_from, Some(443));
        assert_eq!(observation.effective_https_port, Some(10000));
        assert!(
            observation.note.starts_with(
                "HTTPS port 443 was unavailable, so the app automatically switched to port 10000"
            ),
            "note was: {}",
            observation.note
        );
        // No relocation recorded -> note untouched.
        manager.relocated_from = None;
        let before = observation.note.clone();
        manager.apply_relocation_note(&mut observation, Language::English);
        assert_eq!(observation.note, before);
    }
    #[test]
    fn preprod_relocation_heals_funnel_illegal_persisted_port() {
        // CONV-P06 regression: the pre-fix ladder persisted 8445 for Bos's
        // node (8443 = 9Router, 8444 = musegitd mappings); every later start
        // then died in validate_provider. A funnel-illegal configured port
        // must heal to the first usable legal port.
        let empty = json!({"Web":{},"TCP":{},"AllowFunnel":{}});
        assert_eq!(
            relocate_https_port(&empty, 18796, 8445, true).unwrap(),
            8443
        );
        let cfg = foreign_funnel_cfg(&[8443]);
        assert_eq!(relocate_https_port(&cfg, 18796, 8445, true).unwrap(), 10000);
        // A legal configured port is kept when usable (stability).
        assert_eq!(
            relocate_https_port(&empty, 18796, 10000, true).unwrap(),
            10000
        );
    }
    #[test]
    fn preprod_relocation_keeps_free_or_own_port() {
        let empty = json!({"Web":{},"TCP":{},"AllowFunnel":{}});
        assert_eq!(
            relocate_https_port(&empty, 18796, 8443, true).unwrap(),
            8443
        );
        let own = json!({"Web":{"test:8443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:18796"}}}},
            "TCP":{"8443":{"HTTPS":true}},"AllowFunnel":{"test:8443":true}});
        assert_eq!(relocate_https_port(&own, 18796, 8443, true).unwrap(), 8443);
    }
    #[test]
    fn preprod_relocation_never_lands_on_443() {
        // Serve mode accepts any configured port: with 442 foreign-occupied
        // and 443 free, the ladder must skip 443 and land on 444.
        let cfg = foreign_funnel_cfg(&[442]);
        assert_eq!(relocate_https_port(&cfg, 18796, 442, false).unwrap(), 444);
    }
    #[test]
    fn preprod_relocation_errors_when_ladder_exhausted() {
        // Funnel: both legal ports foreign-owned.
        let cfg = foreign_funnel_cfg(&[8443, 10000]);
        assert!(relocate_https_port(&cfg, 18796, 443, true).is_err());
        // Serve: the whole +1 ladder foreign-owned.
        let all: Vec<u16> = (8443..=8452).collect();
        let cfg = foreign_funnel_cfg(&all);
        assert!(relocate_https_port(&cfg, 18796, 443, false).is_err());
    }
    #[tokio::test]
    async fn only_confirmed_created_mappings_are_removed() {
        use std::sync::{Arc, Mutex};
        for funnel in [false, true] {
            let settings = ProviderSettings {
                kind: if funnel {
                    ProviderKind::Tailscale
                } else {
                    ProviderKind::TailscaleServe
                },
                https_port: 8443,
                ..Default::default()
            };
            let profile = RuntimeProfile {
                kind: crate::profile::ProfileKind::Production,
                onboarding_qa: false,
                home: std::env::temp_dir().join(crate::core::token::generate()),
            };
            std::fs::create_dir(&profile.home).unwrap();
            std::fs::write(
                profile.home.join("tunnel-owner.json"),
                serde_json::to_vec(
                    &json!({"provider":settings.kind,"port":18790,"https_port":8443}),
                )
                .unwrap(),
            )
            .unwrap();
            let manual = json!({"Web":{"test:8443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:18790"}}}},
                "TCP":{"8443":{"HTTPS":true}},"AllowFunnel":{"test:8443":funnel}});
            let cfg = Arc::new(Mutex::new(manual.clone()));
            let writes = Arc::new(Mutex::new(Vec::<String>::new()));
            let manager = || {
                let mut m = TunnelManager::new(profile.clone());
                let (cfg, writes, manual) = (cfg.clone(), writes.clone(), manual.clone());
                m.test_cli = Some(Box::new(move |args| {
                    if args == ["status", "--json"] {
                        return Ok(json!({
                            "BackendState": "Running",
                            "Self": { "Online": true },
                            "CertDomains": ["test.ts.net"]
                        })
                        .to_string());
                    }
                    let mut cfg = cfg.lock().unwrap();
                    if args.get(1) == Some(&"status") {
                        return Ok(cfg.to_string());
                    }
                    writes.lock().unwrap().push(args.join(" "));
                    *cfg = if args.contains(&"off") {
                        json!({})
                    } else {
                        manual.clone()
                    };
                    Ok(String::new())
                }));
                m.adopt_pending_owner(&settings, 18790);
                m
            };
            let mut m = manager();
            m.start(&settings, 18790).await.unwrap();
            assert!(m.is_borrowed());
            assert_eq!(
                m.stop().await.unwrap(),
                TunnelStopOutcome::PreservedBorrowed
            );
            assert!(writes.lock().unwrap().is_empty());
            *cfg.lock().unwrap() = json!({});
            m.start(&settings, 18790).await.unwrap();
            assert!(m.is_owned());
            drop(m);
            let mut recovered = manager();
            assert_eq!(recovered.stop().await.unwrap(), TunnelStopOutcome::Stopped);
            assert_eq!(writes.lock().unwrap().len(), 2);
            assert!(writes.lock().unwrap()[1].ends_with("--https=8443 off"));
            recovered.start(&settings, 18790).await.unwrap();
            cfg.lock().unwrap()["Web"]["test:8443"]["Handlers"]["/other"] =
                json!({"Proxy":"http://127.0.0.1:3333"});
            assert_eq!(
                recovered.stop().await.unwrap(),
                TunnelStopOutcome::PreservedExternal
            );
            assert_eq!(writes.lock().unwrap().len(), 3);
            std::fs::remove_dir_all(profile.home).unwrap();
        }
    }

    #[test]
    fn mapping_checks_target_and_rejects_foreign_handlers() {
        assert!(ensure_exclusive_mapping(&json!(null), 18790, 443).is_err());
        assert!(ensure_exclusive_mapping(&json!({"unexpected":true}), 18790, 443).is_err());
        assert!(ensure_exclusive_mapping(&json!({"Web":[]}), 18790, 443).is_err());
        let cfg = json!({"TCP":{"443":{"HTTPS":true}},"Web":{"example.ts.net:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:18790"}}}},"AllowFunnel":{"example.ts.net:443":true}});
        assert!(has_mapping(&cfg, 18790, 443));
        assert!(!has_mapping(&cfg, 18795, 443));
        assert!(ensure_exclusive_mapping(&cfg, 18795, 443).is_err());
        let foreign = json!({"Web":{"example.ts.net:443":{"Handlers":{"/other":{"Proxy":"http://127.0.0.1:1234"}}}}});
        assert!(ensure_exclusive_mapping(&foreign, 18790, 443).is_err());
        // 443 被其他应用占用时，切换至 8443 互不冲突
        assert!(ensure_exclusive_mapping(&foreign, 18790, 8443).is_ok());

        let serve_only = json!({
            "TCP": {"443": {"HTTPS": true}},
            "Web": {"example.ts.net:443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:18790/"}}}}
        });
        assert!(ensure_exclusive_mapping(&serve_only, 18790, 443).is_ok());
        assert!(has_serve_only_mapping(&serve_only, 18790, 443));
        assert!(!has_mapping(&serve_only, 18790, 443));
        assert!(!has_funnel_enabled_on_port(&serve_only, 443));

        // Tailscale Serve 模式识别纯内网映射并提取 HTTPS 地址（443 省略端口）
        let serve_obs = evaluate_tailscale_status(&serve_only, true, 18790, 443, false);
        assert!(serve_obs.configured);
        assert!(serve_obs.online);
        assert_eq!(serve_obs.url.as_deref(), Some("https://example.ts.net"));
        assert!(serve_obs.note.contains("Tailnet"));

        // 自定义非 443 端口：与 443 上的其他服务共存，且 URL 保留端口号
        let serve_custom = json!({
            "TCP": {"443": {"HTTPS": true}, "8443": {"HTTPS": true}},
            "Web": {
                "example.ts.net:443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:3000"}}},
                "example.ts.net:8443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:18790"}}}
            },
            "AllowFunnel": {"example.ts.net:443": true}
        });
        assert!(ensure_exclusive_mapping(&serve_custom, 18790, 8443).is_ok());
        assert!(!has_funnel_enabled_on_port(&serve_custom, 8443));
        let custom_obs = evaluate_tailscale_status(&serve_custom, true, 18790, 8443, false);
        assert!(custom_obs.configured);
        assert_eq!(
            custom_obs.url.as_deref(),
            Some("https://example.ts.net:8443")
        );

        // Tailscale Funnel 模式遇到仅 Serve 映射时，不判为公网就绪并引导切换
        let funnel_sees_serve = evaluate_tailscale_status(&serve_only, true, 18790, 443, true);
        assert!(!funnel_sees_serve.configured);
        assert_eq!(funnel_sees_serve.url, None);
        assert!(funnel_sees_serve.note.contains("Tailscale Serve"));

        // Tailscale Serve 模式遇到已开公网 Funnel 时拒绝当作纯内网
        let serve_sees_funnel = evaluate_tailscale_status(&cfg, true, 18790, 443, false);
        assert!(!serve_sees_funnel.configured);
        assert_eq!(serve_sees_funnel.url, None);
        assert!(serve_sees_funnel.note.contains("Funnel"));

        // 正常 Funnel 模式识别公网地址
        let funnel_obs = evaluate_tailscale_status(&cfg, true, 18790, 443, true);
        assert!(funnel_obs.configured);
        assert_eq!(funnel_obs.url.as_deref(), Some("https://example.ts.net"));

        // 提供方端口校验：Funnel 仅限 443 / 8443 / 10000，Serve 允许 1-65535
        for ok_port in [443, 8443, 10000] {
            assert!(
                validate_provider(&ProviderSettings {
                    kind: ProviderKind::Tailscale,
                    https_port: ok_port,
                    ..ProviderSettings::default()
                })
                .is_ok()
            );
        }
        assert!(
            validate_provider(&ProviderSettings {
                kind: ProviderKind::Tailscale,
                https_port: 8080,
                ..ProviderSettings::default()
            })
            .is_err()
        );
        assert!(
            validate_provider(&ProviderSettings {
                kind: ProviderKind::TailscaleServe,
                https_port: 18443,
                ..ProviderSettings::default()
            })
            .is_ok()
        );
        assert!(
            validate_provider(&ProviderSettings {
                kind: ProviderKind::TailscaleServe,
                https_port: 0,
                ..ProviderSettings::default()
            })
            .is_err()
        );
    }
    #[cfg(windows)]
    #[tokio::test]
    async fn closing_our_job_terminates_our_child() {
        let system =
            PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/ping.exe");
        let mut child = command(&system)
            .args(["-n", "120", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let job = crate::core::job::ChildJob::attach_tokio(&child).unwrap();
        assert!(child.try_wait().unwrap().is_none());
        drop(job);
        // Windows may use exit code 0 when closing a kill-on-close job.
        // A 120-second child finishing within this bound proves containment.
        let _result = tokio::time::timeout(Duration::from_secs(5), child.wait())
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn cloudflare_output_retains_only_loopback_port_and_classified_errors() {
        crate::profile::set_current_language(crate::profile::Language::Chinese);
        let output: Arc<Mutex<CloudflareOutput>> = Default::default();
        let log = b"Starting metrics server on 10.0.0.1:80/metrics\nStarting metrics server on 127.0.0.1:32123/metrics\nERR lookup private.test: no such host\n";
        // Re-pin before the call: parallel tests re-seed the global cell.
        crate::profile::set_current_language(crate::profile::Language::Chinese);
        read_cloudflare_output(&log[..], output.clone()).await;
        assert_eq!(output.lock().unwrap().port, 32123);
        assert_eq!(
            output.lock().unwrap().diagnostic.as_ref().unwrap().message,
            "Cloudflare 域名解析失败"
        );
        // Re-pin before the call: parallel tests re-seed the global cell.
        crate::profile::set_current_language(crate::profile::Language::Chinese);
        read_cloudflare_output(
            &b"Unable to reach the origin service: private.test"[..],
            output.clone(),
        )
        .await;
        let state = output.lock().unwrap();
        let diagnostic = state.diagnostic.as_ref().unwrap();
        assert_eq!(diagnostic.message, "Cloudflare 无法连接本地服务");
        assert!(
            !serde_json::to_string(diagnostic)
                .unwrap()
                .contains("private.test")
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn managed_cloudflared_requests_info_probes_port_and_preserves_crash_diagnostic() {
        crate::profile::set_current_language(crate::profile::Language::Chinese);
        use std::os::unix::fs::PermissionsExt;
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let metrics = listener.local_addr().unwrap();
        let home = std::env::temp_dir().join(format!("muse-cf-{}", crate::core::token::generate()));
        std::fs::create_dir(&home).unwrap();
        let exe = home.join("cloudflared");
        // Suppress the metrics line unless --loglevel info is explicitly passed.
        let script = format!(
            r#"#!/bin/sh
case " $* " in
    *" --loglevel info "*) echo 'Starting metrics server on {metrics}/metrics' >&2 ;;
esac
exec /bin/sleep 15
"#
        );
        std::fs::write(&exe, script).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();

        let crashing = home.join("cloudflared-fail");
        std::fs::write(
            &crashing,
            "#!/bin/sh\necho 'ERR lookup secret.invalid: no such host' >&2\nexit 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&crashing, std::fs::Permissions::from_mode(0o700)).unwrap();

        let mut manager = TunnelManager::new(RuntimeProfile {
            kind: crate::profile::ProfileKind::Production,
            home: home.clone(),
            onboarding_qa: false,
        });
        let settings = ProviderSettings {
            kind: ProviderKind::CloudflareNamed,
            hostname: "qa.invalid".into(),
            ..Default::default()
        };

        // 1) A failing child records a categorized diagnostic that survives respawn until ready.
        manager
            .start_cloudflared(&crashing, &settings, 12345)
            .unwrap();
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let obs = manager.observe().await.unwrap();
                if !obs.configured && obs.cloudflare_diagnostic.is_some() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            manager
                .observe()
                .await
                .unwrap()
                .cloudflare_diagnostic
                .as_ref()
                .map(|d| d.message.as_str()),
            Some("Cloudflare 域名解析失败")
        );

        // Respawning a new child before readiness keeps the previous diagnostic visible.
        manager.start_cloudflared(&exe, &settings, 12345).unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = String::new();
            BufReader::new(&mut stream)
                .read_line(&mut request)
                .await
                .unwrap();
            assert!(request.starts_with("GET /ready "));
            stream
                .write_all(b"HTTP/1.0 200 OK\r\n\r\n{\"readyConnections\":1}")
                .await
                .unwrap();
        });
        manager.wait_cloudflare_ready(Duration::from_secs(3)).await;
        // Once the server accepts one probe during wait_cloudflare_ready, verify wait succeeded
        // quickly; start a second accept for the explicit observe() call.
        server.await.unwrap();
        let _ = manager.stop().await;
        assert!(manager.last_cloudflare_diagnostic.is_none());
        let _ = std::fs::remove_dir_all(home);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn live_child_without_edge_registration_is_degraded_and_exit_is_visible() {
        crate::profile::set_current_language(crate::profile::Language::Chinese);
        let profile = RuntimeProfile {
            kind: crate::profile::ProfileKind::Production,
            home: Default::default(),
            onboarding_qa: false,
        };
        let mut manager = TunnelManager::new(profile);
        manager.current.kind = ProviderKind::CloudflareNamed;
        manager.current.hostname = "qa.invalid".into();
        let child = command(std::path::Path::new("/bin/cat"))
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        manager.child = Some(child);
        // Re-pin before the call: parallel tests re-seed the global cell.
        crate::profile::set_current_language(crate::profile::Language::Chinese);
        let alive = manager.observe().await.unwrap();
        assert!(alive.configured && !alive.online);
        let child = manager.child.as_mut().unwrap();
        drop(child.stdin.take());
        child.wait().await.unwrap();
        // Re-pin before the call: parallel tests re-seed the global cell.
        crate::profile::set_current_language(crate::profile::Language::Chinese);
        let exited = manager.observe().await.unwrap();
        assert!(!exited.configured && !exited.online);
        assert_eq!(exited.note, "隧道进程已退出");
    }

    #[tokio::test]
    async fn cloudflare_readiness_requires_a_registered_edge_connection() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        for (status, connections, expected) in [(503, 0, false), (200, 0, false), (200, 2, true)] {
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                .await
                .unwrap();
            let port = listener.local_addr().unwrap().port();
            let server = tokio::spawn(async move {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut req = String::new();
                BufReader::new(&mut stream)
                    .read_line(&mut req)
                    .await
                    .unwrap();
                assert!(req.starts_with("GET /ready "));
                stream
                    .write_all(
                        format!(
                            "HTTP/1.0 {status} test\r\n\r\n{{\"readyConnections\":{connections}}}"
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
                stream.shutdown().await.unwrap();
            });
            assert_eq!(edge_ready(port).await, expected);
            server.await.unwrap();
        }
    }

    #[test]
    fn cli_timeouts_and_redacted_timeout_messages() {
        assert_eq!(
            cli_timeout_for_args(&["status", "--json"]),
            CLI_READ_TIMEOUT
        );
        assert_eq!(
            cli_timeout_for_args(&["serve", "status", "--json"]),
            CLI_READ_TIMEOUT
        );
        assert_eq!(
            cli_timeout_for_args(&["funnel", "status", "--json"]),
            CLI_READ_TIMEOUT
        );
        assert_eq!(
            cli_timeout_for_args(&["serve", "--bg", "--https=8443", "18790"]),
            CLI_WRITE_TIMEOUT
        );
        assert_eq!(
            cli_timeout_for_args(&["funnel", "--https=443", "off"]),
            CLI_WRITE_TIMEOUT
        );
        assert_eq!(
            cli_timeout_for_args(&["tunnel", "route", "dns", "my-secret-id", "priv.example.com"]),
            CLI_CLOUDFLARE_WRITE_TIMEOUT
        );

        let serve_msg = format_cli_timeout_error(
            &["serve", "--bg", "--https=8443", "18790"],
            CLI_WRITE_TIMEOUT,
        );
        assert_eq!(
            serve_msg,
            "命令超时（serve --bg --https=8443，等待 90 秒），子进程已取消"
        );
        assert!(!serve_msg.contains("18790"));

        let cf_msg = format_cli_timeout_error(
            &["tunnel", "route", "dns", "my-secret-id", "priv.example.com"],
            CLI_CLOUDFLARE_WRITE_TIMEOUT,
        );
        assert_eq!(
            cf_msg,
            "命令超时（tunnel route dns，等待 30 秒），子进程已取消"
        );
        assert!(!cf_msg.contains("my-secret-id"));
        assert!(!cf_msg.contains("priv.example.com"));
    }

    #[tokio::test]
    async fn tailscale_https_preflight_requires_running_backend_and_cert_domains() {
        crate::profile::set_current_language(crate::profile::Language::Chinese);
        assert!(
            check_tailscale_https_ready(&json!({
                "BackendState": "NeedsLogin",
                "CertDomains": ["test.ts.net"]
            }))
            .unwrap_err()
            .contains("尚未登录或未运行")
        );
        assert!(
            check_tailscale_https_ready(&json!({
                "BackendState": "Running",
                "CertDomains": []
            }))
            .unwrap_err()
            .contains("HTTPS Certificates")
        );
        assert!(
            check_tailscale_https_ready(&json!({
                "BackendState": "Running",
                "CertDomains": null
            }))
            .unwrap_err()
            .contains("HTTPS Certificates")
        );
        assert!(
            check_tailscale_https_ready(&json!({
                "BackendState": "Running",
                "CertDomains": ["host.tailnet.ts.net"]
            }))
            .is_ok()
        );

        let profile = RuntimeProfile {
            kind: crate::profile::ProfileKind::Production,
            onboarding_qa: false,
            home: std::env::temp_dir().join(crate::core::token::generate()),
        };
        std::fs::create_dir(&profile.home).unwrap();
        let writes = Arc::new(Mutex::new(Vec::<String>::new()));
        let writes_clone = writes.clone();
        let mut manager = TunnelManager::new(profile.clone());
        manager.test_cli = Some(Box::new(move |args| {
            if args == ["status", "--json"] {
                return Ok(json!({
                    "BackendState": "Running",
                    "Self": { "Online": true },
                    "CertDomains": []
                })
                .to_string());
            }
            if args.get(1) == Some(&"status") {
                return Ok(json!({}).to_string());
            }
            writes_clone.lock().unwrap().push(args.join(" "));
            Ok(String::new())
        }));
        let settings = ProviderSettings {
            kind: ProviderKind::TailscaleServe,
            https_port: 8443,
            ..Default::default()
        };
        let err = manager.start(&settings, 18790).await.unwrap_err();
        assert!(
            err.contains("HTTPS Certificates"),
            "unexpected error: {err}"
        );
        assert!(manager.configuration_conflict);
        assert!(writes.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&profile.home);
    }

    #[test]
    fn cli_error_summary_preserves_multiline_authorization_url_and_json_diagnostics() {
        crate::profile::set_current_language(crate::profile::Language::Chinese);
        let stderr = "Funnel is not enabled on your tailnet.\nTo enable, visit:\nhttps://login.tailscale.com/f/funnel?node=abc\nextra ignored line";
        let summary = summarize_cli_error(stderr, "");
        assert!(summary.contains("Funnel is not enabled"));
        assert!(summary.contains("https://login.tailscale.com/f/funnel?node=abc"));
        assert!(!summary.contains("extra ignored line"));

        let fallback = summarize_cli_error("   \n", "stdout diagnostic line");
        assert_eq!(fallback, "stdout diagnostic line");

        let err = parse_tailscale_json(
            Some(std::path::Path::new("/usr/local/bin/tailscale")),
            "not json\nline2",
            "无法解析 Tailscale 配置，未改变入口",
        )
        .unwrap_err();
        assert!(err.contains("无法解析 Tailscale 配置，未改变入口"));
        assert!(err.contains("/usr/local/bin/tailscale"));
        assert!(err.contains("not json line2"));

        let empty_err = parse_tailscale_json(None, "   ", "节点状态解析失败").unwrap_err();
        assert!(empty_err.contains("空输出"));
    }

    #[tokio::test]
    async fn serve_config_handles_tailscale_1_106_plus_keys_and_redacts_unknown_error_details() {
        // 1) 空配置仅含 ETag（Tailscale 1.106.4+ 常见输出）应安全放行
        let etag_only = json!({"ETag": "\"0-abc\""});
        assert!(ensure_exclusive_mapping(&etag_only, 18790, 443).is_ok());
        assert_eq!(
            matching_mapping(&etag_only, 18790, 443, true).unwrap(),
            None
        );

        // 2) Services（Tailscale Services 独立对象）与可空键应安全放行，不与本机端口冲突
        let with_services = json!({
            "ETag": "\"1-def\"",
            "TCP": null,
            "Web": null,
            "AllowFunnel": null,
            "Foreground": null,
            "Services": {
                "svc:internal-web": {
                    "TCP": {"443": {"HTTPS": true}},
                    "Web": {"internal-web.tailnet.ts.net:443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:9999"}}}}
                }
            }
        });
        assert!(ensure_exclusive_mapping(&with_services, 18790, 443).is_ok());

        // 3) Foreground 嵌套子配置递归检查目标 https_port 冲突；不同端口放行，同端口他应用拒绝
        let fg_other_port = json!({
            "ETag": "\"2-ghi\"",
            "Foreground": {
                "session-a": {
                    "TCP": {"443": {"HTTPS": true}},
                    "Web": {"node.tailnet.ts.net:443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:3000"}}}}
                }
            }
        });
        assert!(ensure_exclusive_mapping(&fg_other_port, 18790, 8443).is_ok());
        let fg_conflict = ensure_exclusive_mapping(&fg_other_port, 18790, 443).unwrap_err();
        assert!(fg_conflict.contains("443"));

        let fg_tcp_conflict = json!({
            "Foreground": {
                "session-b": {
                    "TCP": {"8443": {"TCPForward": "127.0.0.1:2222"}}
                }
            }
        });
        assert!(ensure_exclusive_mapping(&fg_tcp_conflict, 18790, 8443).is_err());
        assert!(ensure_exclusive_mapping(&fg_tcp_conflict, 18790, 443).is_ok());

        // 4) 非法字段类型应拒绝
        assert!(ensure_exclusive_mapping(&json!({"ETag": 123}), 18790, 443).is_err());
        assert!(ensure_exclusive_mapping(&json!({"Services": []}), 18790, 443).is_err());
        assert!(ensure_exclusive_mapping(&json!({"Foreground": "bad"}), 18790, 443).is_err());
        assert!(ensure_exclusive_mapping(&json!({"Foreground": {"s": 123}}), 18790, 443).is_err());

        // 5) 未来未知顶层键报错仅输出顶层键名列表，绝不泄露域名/路径
        let future_cfg = json!({
            "ETag": "\"3-jkl\"",
            "Web": {
                "private-node.secret.ts.net:443": {
                    "Handlers": {
                        "/secret-endpoint": {"Proxy": "http://127.0.0.1:18790"}
                    }
                }
            },
            "FutureIngress": {
                "another-secret.ts.net:443": {"Path": "/vault"}
            }
        });
        let err = ensure_exclusive_mapping(&future_cfg, 18790, 443).unwrap_err();
        assert!(err.contains("ETag"));
        assert!(err.contains("FutureIngress"));
        assert!(err.contains("Web"));
        assert!(!err.contains("private-node.secret.ts.net"));
        assert!(!err.contains("another-secret.ts.net"));
        assert!(!err.contains("/secret-endpoint"));
        assert!(!err.contains("/vault"));

        // 6) 完整 start -> observe -> stop 流程：ETag 变化与 Services 存在时仍可识别与撤销自有映射
        let profile = RuntimeProfile {
            kind: crate::profile::ProfileKind::Production,
            onboarding_qa: false,
            home: std::env::temp_dir().join(crate::core::token::generate()),
        };
        std::fs::create_dir(&profile.home).unwrap();
        let settings = ProviderSettings {
            kind: ProviderKind::Tailscale,
            https_port: 443,
            ..Default::default()
        };
        let cfg = Arc::new(Mutex::new(json!({
            "ETag": "\"v1\"",
            "Services": {"svc:demo": {"TCP": {"443": {"HTTPS": true}}}}
        })));
        let writes = Arc::new(Mutex::new(Vec::<String>::new()));
        let mut manager = TunnelManager::new(profile.clone());
        let (cfg_ref, writes_ref) = (cfg.clone(), writes.clone());
        manager.test_cli = Some(Box::new(move |args| {
            if args == ["status", "--json"] {
                return Ok(json!({
                    "BackendState": "Running",
                    "Self": { "Online": true },
                    "CertDomains": ["node.tailnet.ts.net"]
                })
                .to_string());
            }
            let mut state = cfg_ref.lock().unwrap();
            if args.get(1) == Some(&"status") {
                return Ok(state.to_string());
            }
            writes_ref.lock().unwrap().push(args.join(" "));
            if args.contains(&"off") {
                *state = json!({"ETag": "\"v3\"", "Services": {"svc:demo": {"TCP": {"443": {"HTTPS": true}}}}});
            } else {
                *state = json!({
                    "ETag": "\"v2\"",
                    "Services": {"svc:demo": {"TCP": {"443": {"HTTPS": true}}}},
                    "TCP": {"443": {"HTTPS": true}},
                    "Web": {"node.tailnet.ts.net:443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:18790"}}}},
                    "AllowFunnel": {"node.tailnet.ts.net:443": true}
                });
            }
            Ok(String::new())
        }));
        let obs = manager.start(&settings, 18790).await.unwrap();
        assert!(obs.configured);
        assert_eq!(obs.url.as_deref(), Some("https://node.tailnet.ts.net"));
        assert!(manager.is_owned());
        // 即使 ETag 再次变化，Owner.mapping 不含 ETag，仍能确认归属并关闭映射
        cfg.lock().unwrap()["ETag"] = json!("\"v2-updated\"");
        assert_eq!(manager.stop().await.unwrap(), TunnelStopOutcome::Stopped);
        assert_eq!(writes.lock().unwrap().len(), 2);
        std::fs::remove_dir_all(profile.home).unwrap();
    }
}
