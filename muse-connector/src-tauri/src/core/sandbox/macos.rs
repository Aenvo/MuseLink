//! macOS 写受限执行沙箱：基于系统内置 `/usr/bin/sandbox-exec` (Seatbelt) 动态生成配置。
//! - 参考 Codex / Anthropic `sandbox-runtime` / `ai-jail` 的成熟基线；
//! - 默认拒绝全盘写入，仅放行当前工作区（写模式）、单任务临时目录与标准设备节点；
//! - 显式锁死工作区内 `.git/hooks` 不可写，并遮蔽 `~/.muse-bridge` 等敏感目录读/写。
//!
//! 注：本模块已完整接入跨平台抽象层，待 macOS 实机验收通过后于 `sandbox/mod.rs` 解锁 `platform_exec_supported()`。

#![cfg(target_os = "macos")]

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::unix_process::{
    UnixProcess, is_executable_file, resolve_unix_command, spawn_unix_command,
    spawn_unsandboxed_unix,
};
use super::{ExecSpec, SandboxBackend, collect_unix_sensitive_dirs};

const SANDBOX_EXEC_PATH: &str = "/usr/bin/sandbox-exec";

pub(crate) fn detect_backend() -> SandboxBackend {
    if is_executable_file(Path::new(SANDBOX_EXEC_PATH)) {
        SandboxBackend::MacosSeatbelt
    } else {
        SandboxBackend::Unsupported
    }
}

pub(crate) fn spawn_exec(
    spec: &ExecSpec,
    cancel: Option<&AtomicBool>,
) -> io::Result<(UnixProcess, String)> {
    if !spec.sandboxed {
        return spawn_unsandboxed_unix(spec, cancel);
    }
    if !is_executable_file(Path::new(SANDBOX_EXEC_PATH)) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "macOS sandbox-exec is unavailable",
        ));
    }
    std::fs::create_dir_all(&spec.temp_dir)?;
    if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
    }

    let (program, prog_args, display_cmd) = resolve_unix_command(&spec.command)?;
    let canonical_cwd = std::fs::canonicalize(&spec.cwd)?;
    let canonical_tmp = std::fs::canonicalize(&spec.temp_dir)?;
    let sensitive_dirs = collect_unix_sensitive_dirs(spec.muse_home.as_deref(), &canonical_cwd);
    let profile = build_seatbelt_profile(
        &canonical_cwd,
        &canonical_tmp,
        spec.write_workspace,
        &sensitive_dirs,
    );

    let mut args = Vec::with_capacity(prog_args.len() + 4);
    args.push(OsString::from("-p"));
    args.push(OsString::from(profile));
    args.push(OsString::from("--"));
    args.push(program.as_os_str().to_os_string());
    args.extend(prog_args);

    let proc = spawn_unix_command::<fn() -> io::Result<()>>(
        Path::new(SANDBOX_EXEC_PATH),
        &args,
        spec,
        cancel,
        None,
    )?;
    Ok((proc, display_cmd))
}

fn escape_sbpl(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            _ => out.push(ch),
        }
    }
    out
}

/// 生成 macOS Seatbelt (SBPL) 写受限配置。
/// Seatbelt 同类规则遵循「后写规则优先」，因此先放行全局读取与允许写入范围，再收紧敏感目录与 `.git/hooks`。
pub(crate) fn build_seatbelt_profile(
    canonical_cwd: &Path,
    canonical_tmp: &Path,
    write_workspace: bool,
    sensitive_dirs: &[PathBuf],
) -> String {
    let mut lines = vec![
        "(version 1)".to_owned(),
        "(allow default)".to_owned(),
        "(deny file-write*)".to_owned(),
        // 允许常规标准设备写入
        "(allow file-write* (literal \"/dev/null\") (literal \"/dev/zero\") (literal \"/dev/dtracehelper\") (literal \"/dev/tty\"))".to_owned(),
        // 允许写入单任务隔离临时目录
        format!("(allow file-write* (subpath \"{}\"))", escape_sbpl(canonical_tmp)),
    ];

    if write_workspace {
        lines.push(format!(
            "(allow file-write* (subpath \"{}\"))",
            escape_sbpl(canonical_cwd)
        ));
        // 锁定工作区内 .git/hooks，避免沙箱内命令通过 git hook 持久化逃逸
        let git_hooks = canonical_cwd.join(".git").join("hooks");
        lines.push(format!(
            "(deny file-write* (subpath \"{}\"))",
            escape_sbpl(&git_hooks)
        ));
    }

    // 显式拦截常见持久化与启动项目录写入
    for launch_dir in ["/Library/LaunchAgents", "/Library/LaunchDaemons"] {
        lines.push(format!("(deny file-write* (subpath \"{launch_dir}\"))"));
    }
    if let Some(home) = dirs::home_dir() {
        let user_launch = home.join("Library").join("LaunchAgents");
        lines.push(format!(
            "(deny file-write* (subpath \"{}\"))",
            escape_sbpl(&user_launch)
        ));
    }

    // 对 MuseLink 自身数据目录与常见凭证目录禁止读写（若 job_temp 位于其内，则在最后重新放行 job_temp）
    for dir in sensitive_dirs {
        lines.push(format!(
            "(deny file-read* file-write* (subpath \"{}\"))",
            escape_sbpl(dir)
        ));
    }
    lines.push(format!(
        "(allow file-read* file-write* (subpath \"{}\"))",
        escape_sbpl(canonical_tmp)
    ));

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seatbelt_profile_locks_git_hooks_and_sensitive_dirs() {
        let cwd = Path::new("/Users/tester/work/demo");
        let tmp = Path::new("/Users/tester/.muse-bridge/exec-tmp/job_1");
        let muse_home = PathBuf::from("/Users/tester/.muse-bridge");
        let profile = build_seatbelt_profile(cwd, tmp, true, &[muse_home]);
        assert!(profile.contains("(deny file-write*)"));
        assert!(profile.contains("(allow file-write* (subpath \"/Users/tester/work/demo\"))"));
        assert!(
            profile.contains("(deny file-write* (subpath \"/Users/tester/work/demo/.git/hooks\"))")
        );
        assert!(
            profile
                .contains("(deny file-read* file-write* (subpath \"/Users/tester/.muse-bridge\"))")
        );
        assert!(profile.ends_with(
            "(allow file-read* file-write* (subpath \"/Users/tester/.muse-bridge/exec-tmp/job_1\"))"
        ));
    }
}
