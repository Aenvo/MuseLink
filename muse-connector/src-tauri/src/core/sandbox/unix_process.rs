//! Unix 公共子进程生命周期管理（Linux & macOS 共享）：
//! - 每个子进程通过 `setsid`/`setpgid` 运行在独立进程组中；
//! - 超时、取消或句柄释放（Drop）时向整个进程组发送 SIGTERM → SIGKILL，彻底清理孙进程，
//!   等价于 Windows `JobObject (KILL_ON_JOB_CLOSE)` 语义，避免后台孙进程占用管道写端导致卡死。

#![cfg(unix)]

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::io::{FromRawFd, IntoRawFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::super::exec_policy::ExecMode;
use super::{ExecCommand, ExecSpec, clean_env_pairs};

pub(crate) struct UnixProcess {
    child: Mutex<Child>,
    pgid: i32,
    stdout: Option<File>,
    stderr: Option<File>,
}

impl UnixProcess {
    pub(crate) fn take_pipes(&mut self) -> Option<(File, File)> {
        Some((self.stdout.take()?, self.stderr.take()?))
    }

    pub(crate) fn wait_timeout(&self, timeout_ms: u32) -> io::Result<Option<i32>> {
        let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
        loop {
            {
                let mut child = self.child.lock().unwrap();
                if let Some(status) = child.try_wait()? {
                    return Ok(Some(exit_status_code(status)));
                }
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            std::thread::sleep(remaining.min(Duration::from_millis(10)));
        }
    }

    pub(crate) fn terminate(&self) {
        if self.pgid <= 0 {
            return;
        }
        // 先尝试对整棵进程组发送 SIGTERM，给子进程极短宽限时间，随后立即 SIGKILL 兜底
        // SAFETY: `self.pgid` 是由本进程创建的独立子进程组 ID (> 0)。
        unsafe {
            let _ = libc::killpg(self.pgid, libc::SIGTERM);
        }
        let grace_deadline = Instant::now() + Duration::from_millis(50);
        loop {
            if let Ok(mut child) = self.child.lock()
                && child.try_wait().ok().flatten().is_some()
            {
                // 主进程已退出后仍向进程组补发一次 SIGKILL，清理可能未退出且继承管道的孙进程
                unsafe {
                    let _ = libc::killpg(self.pgid, libc::SIGKILL);
                }
                return;
            }
            if Instant::now() >= grace_deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        unsafe {
            let _ = libc::killpg(self.pgid, libc::SIGKILL);
        }
        if let Ok(mut child) = self.child.lock() {
            let _ = child.try_wait();
        }
    }
}

impl Drop for UnixProcess {
    fn drop(&mut self) {
        if self.pgid > 0 {
            // 无论是否已调用 terminate，释放句柄时确保整棵进程组全部清理并回收僵尸进程
            unsafe {
                let _ = libc::killpg(self.pgid, libc::SIGKILL);
            }
        }
        if let Ok(mut child) = self.child.lock() {
            let _ = child.wait();
        }
    }
}

fn exit_status_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        code
    } else if let Some(sig) = status.signal() {
        128 + sig
    } else {
        1
    }
}

/// 将统一 `ExecCommand` 解析为 Unix 下的 `(可执行文件绝对路径, 参数列表, 审计展示命令)`。
pub(crate) fn resolve_unix_command(
    command: &ExecCommand,
) -> io::Result<(PathBuf, Vec<OsString>, String)> {
    match command {
        ExecCommand::Direct { program, args } => {
            let resolved = resolve_unix_program(program).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("program not found in PATH: {program}"),
                )
            })?;
            let os_args = args.iter().map(OsString::from).collect();
            let display = if args.is_empty() {
                program.clone()
            } else {
                format!("{program} {}", args.join(" "))
            };
            Ok((resolved, os_args, display))
        }
        ExecCommand::Shell { mode, script } => {
            let shell = resolve_unix_shell(*mode)?;
            let label = match mode {
                ExecMode::Sh => "sh",
                ExecMode::Bash => "bash",
                ExecMode::Zsh => "zsh",
                ExecMode::Powershell | ExecMode::Cmd | ExecMode::Direct => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "unsupported shell mode on Unix",
                    ));
                }
            };
            Ok((
                shell,
                vec![OsString::from("-c"), OsString::from(script)],
                format!("{label}: {script}"),
            ))
        }
    }
}

/// 为 Unix 子进程和 `direct` 程序查找补全常见开发工具路径：
/// macOS 桌面应用（`.app` 从访达/Dock/登录项启动）默认只继承极简 `PATH`（`/usr/bin:/bin:/usr/sbin:/sbin`），
/// 不会包含 Homebrew（`/opt/homebrew/bin`）、`/usr/local/bin`、`~/.cargo/bin` 等目录。
/// 始终保留原 `PATH` 顺序在最前，仅追加本机实际存在且尚未收录的标准目录。
pub(crate) fn effective_unix_path(base: Option<&OsStr>) -> OsString {
    let mut dirs_out: Vec<PathBuf> = Vec::new();
    if let Some(raw) = base {
        for dir in std::env::split_paths(raw) {
            if !dir.as_os_str().is_empty() && !dirs_out.contains(&dir) {
                dirs_out.push(dir);
            }
        }
    }
    let mut fallbacks: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "macos")]
    {
        fallbacks.push(PathBuf::from("/opt/homebrew/bin"));
        fallbacks.push(PathBuf::from("/opt/homebrew/sbin"));
    }
    fallbacks.push(PathBuf::from("/usr/local/bin"));
    fallbacks.push(PathBuf::from("/usr/local/sbin"));
    if let Some(home) = dirs::home_dir() {
        fallbacks.push(home.join(".cargo/bin"));
        fallbacks.push(home.join(".local/bin"));
        #[cfg(target_os = "macos")]
        fallbacks.push(home.join("Library/pnpm"));
        #[cfg(not(target_os = "macos"))]
        fallbacks.push(home.join(".local/share/pnpm"));
        fallbacks.push(home.join(".volta/bin"));
        fallbacks.push(home.join(".asdf/shims"));
        fallbacks.push(home.join(".local/share/mise/shims"));
    }
    for sys in ["/usr/bin", "/bin", "/usr/sbin", "/sbin"] {
        fallbacks.push(PathBuf::from(sys));
    }
    for dir in fallbacks {
        if dir.is_dir() && !dirs_out.contains(&dir) {
            dirs_out.push(dir);
        }
    }
    std::env::join_paths(dirs_out).unwrap_or_else(|_| {
        base.map(OsStr::to_os_string)
            .unwrap_or_else(|| OsString::from("/usr/bin:/bin"))
    })
}

pub(crate) fn resolve_unix_program(name: &str) -> Option<PathBuf> {
    let path_var = effective_unix_path(std::env::var_os("PATH").as_deref());
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// 在给定超时内执行轻量沙箱探针命令；超时后强制终止子进程并返回 `false`，避免卡死启动或重检流程。
pub(crate) fn probe_command_with_timeout(mut cmd: Command, timeout: Duration) -> bool {
    let Ok(mut child) = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {}
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        std::thread::sleep(remaining.min(Duration::from_millis(10)));
    }
}

pub(crate) fn resolve_unix_shell(mode: ExecMode) -> io::Result<PathBuf> {
    let candidates: &[&str] = match mode {
        ExecMode::Sh => &["/bin/sh", "/usr/bin/sh"],
        ExecMode::Bash => &["/bin/bash", "/usr/bin/bash", "/opt/homebrew/bin/bash"],
        ExecMode::Zsh => &["/bin/zsh", "/usr/bin/zsh", "/opt/homebrew/bin/zsh"],
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "unsupported shell mode on Unix",
            ));
        }
    };
    for path in candidates {
        let candidate = Path::new(path);
        if is_executable_file(candidate) {
            return Ok(candidate.to_path_buf());
        }
    }
    let fallback_name = match mode {
        ExecMode::Sh => "sh",
        ExecMode::Bash => "bash",
        ExecMode::Zsh => "zsh",
        _ => unreachable!(),
    };
    resolve_unix_program(fallback_name).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("shell not found: {fallback_name}"),
        )
    })
}

pub(crate) fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    meta.is_file() && (meta.permissions().mode() & 0o111) != 0
}

/// 以独立进程组启动 Unix 命令（允许调用方注入 `pre_exec` 钩子以在 exec 前施加 Landlock 等内核约束）。
pub(crate) fn spawn_unix_command<F>(
    program: &Path,
    args: &[OsString],
    spec: &ExecSpec,
    cancel: Option<&AtomicBool>,
    extra_pre_exec: Option<F>,
) -> io::Result<UnixProcess>
where
    F: Fn() -> io::Result<()> + Send + Sync + 'static,
{
    std::fs::create_dir_all(&spec.temp_dir)?;
    if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
    }

    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(&spec.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_clear();

    let mut has_path = false;
    for (k, v) in clean_env_pairs(std::env::vars_os(), &spec.temp_dir) {
        if k == OsStr::new("PATH") {
            has_path = true;
            cmd.env(&k, effective_unix_path(Some(v.as_os_str())));
        } else {
            cmd.env(k, v);
        }
    }
    if !has_path {
        cmd.env("PATH", effective_unix_path(None));
    }

    // SAFETY: `pre_exec` 闭包仅调用 async-signal-safe 的 POSIX/Linux 系统调用
    // （`setsid` / `setpgid` / `setrlimit` / Landlock syscall）。
    unsafe {
        cmd.pre_exec(move || {
            // 将子进程放入独立会话与进程组（PGID == 子进程 PID），使父进程可通过 killpg 清理整棵进程树
            if libc::setsid() == -1 && libc::setpgid(0, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            // 禁止 core dump，防止进程内存中意外泄露任何工作区或环境敏感内容
            let zero_core = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            let _ = libc::setrlimit(libc::RLIMIT_CORE, &zero_core);
            if let Some(hook) = &extra_pre_exec {
                hook()?;
            }
            Ok(())
        });
    }

    let mut child = cmd.spawn()?;
    let pgid = i32::try_from(child.id()).unwrap_or(0);
    let stdout = child
        .stdout
        .take()
        .map(|s| unsafe { File::from_raw_fd(s.into_raw_fd()) });
    let stderr = child
        .stderr
        .take()
        .map(|s| unsafe { File::from_raw_fd(s.into_raw_fd()) });

    Ok(UnixProcess {
        child: Mutex::new(child),
        pgid,
        stdout,
        stderr,
    })
}

/// 启动无沙箱的 Unix 命令（仅在用户已明确审批 `unsandboxed = true` 时调用）。
pub(crate) fn spawn_unsandboxed_unix(
    spec: &ExecSpec,
    cancel: Option<&AtomicBool>,
) -> io::Result<(UnixProcess, String)> {
    let (program, args, display_cmd) = resolve_unix_command(&spec.command)?;
    let proc = spawn_unix_command::<fn() -> io::Result<()>>(&program, &args, spec, cancel, None)?;
    Ok((proc, display_cmd))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::sandbox::JobLimits;

    #[test]
    fn terminate_and_drop_kill_entire_process_group_including_grandchildren() {
        let base =
            std::env::temp_dir().join(format!("muse-unix-pgid-{}", crate::core::token::generate()));
        let work = base.join("work");
        let tmp = base.join("tmp");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&tmp).unwrap();

        // 启动一个派生后台孙进程并保持管道写端打开的 shell 命令；
        // 若进程组终止有效，terminate 后 stdout 读端应立刻收到 EOF 而不会挂起。
        let spec = ExecSpec {
            command: ExecCommand::Shell {
                mode: ExecMode::Sh,
                script: "sleep 60 & echo ready; sleep 60".into(),
            },
            cwd: work,
            temp_dir: tmp,
            sandboxed: false,
            write_workspace: true,
            limits: JobLimits::default(),
            muse_home: None,
        };
        let (mut proc, _) = spawn_unsandboxed_unix(&spec, None).unwrap();
        let (mut stdout, mut stderr) = proc.take_pipes().unwrap();

        let out_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = std::io::Read::read_to_end(&mut stdout, &mut buf);
            buf
        });
        let err_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = std::io::Read::read_to_end(&mut stderr, &mut buf);
            buf
        });

        std::thread::sleep(Duration::from_millis(120));
        let started = Instant::now();
        proc.terminate();
        drop(proc);

        let _ = out_thread.join().unwrap();
        let _ = err_thread.join().unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "grandchild kept pipe open after process group termination"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn effective_unix_path_preserves_order_dedups_and_appends_standard_dirs() {
        let joined = effective_unix_path(Some(OsStr::new("/usr/bin:/bin:/usr/bin")));
        let parts: Vec<PathBuf> = std::env::split_paths(&joined).collect();
        assert_eq!(
            parts.first().map(PathBuf::as_path),
            Some(Path::new("/usr/bin"))
        );
        assert_eq!(parts.get(1).map(PathBuf::as_path), Some(Path::new("/bin")));
        assert_eq!(
            parts.iter().filter(|p| *p == Path::new("/usr/bin")).count(),
            1,
            "duplicate PATH entries should be removed"
        );
        #[cfg(target_os = "macos")]
        if Path::new("/opt/homebrew/bin").is_dir() {
            assert!(parts.contains(&PathBuf::from("/opt/homebrew/bin")));
        }
    }
}
