use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
#[cfg(not(windows))]
use tokio::process::Child;
use tokio::process::Command;
use tokio::sync::watch;

use super::{DesktopError, DesktopResult};

#[cfg(windows)]
#[path = "driver_process.rs"]
mod driver_process;
#[cfg(windows)]
pub(super) use driver_process::{DriverChild, spawn_owned, spawn_owned_with};
#[cfg(not(windows))]
pub(super) type DriverChild = Child;
#[cfg(not(windows))]
pub(super) fn spawn_owned(command: &mut Command) -> DesktopResult<DriverChild> {
    command.spawn().map_err(|_| DesktopError::UNAVAILABLE)
}
#[cfg(not(windows))]
pub(super) fn spawn_owned_with(
    command: &mut Command,
    before_resume: impl FnOnce(),
) -> DesktopResult<DriverChild> {
    let child = spawn_owned(command)?;
    before_resume();
    Ok(child)
}

#[cfg(all(test, windows, target_arch = "x86_64"))]
#[path = "engine_process_tests.rs"]
pub(super) mod process_tests;

#[cfg(all(windows, target_arch = "x86_64"))]
#[path = "engine_hash.rs"]
mod hash;

pub(super) fn bundled_directory() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|parent| parent.join("desktop-engines")))
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(super) fn open_verified(path: &Path, digest: &str) -> std::io::Result<std::fs::File> {
    use std::io::{Error, ErrorKind};
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > 64 * 1024 * 1024 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "invalid desktop engine file",
        ));
    }
    let actual = hash::sha256(&mut file)?
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    if !actual.eq_ignore_ascii_case(digest) {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "invalid desktop engine digest",
        ));
    }
    Ok(file)
}

pub(super) fn configure_child(command: &mut Command, home: &Path) {
    command
        .current_dir(home)
        .env_clear()
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    for key in [
        "SystemRoot",
        "WINDIR",
        "USERPROFILE",
        "TEMP",
        "TMP",
        "LOCALAPPDATA",
    ] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
}

const BINARY: &str = "agent-desktop-win32-x64.exe";
const MAX_OUTPUT: u64 = 2 * 1024 * 1024;
const MAX_SCREENSHOT_OUTPUT: u64 = 12 * 1024 * 1024;
const ENGINE_TIMEOUT: Duration = Duration::from_secs(9);

// Keep the verified file open. On Windows the sharing mode prevents writes
// and replacement while a session can launch this executable.
pub(super) struct Engine {
    path: PathBuf,
    _file: std::fs::File,
    home: tempfile::TempDir,
    #[cfg(all(test, windows, target_arch = "x86_64"))]
    fixture_script: Option<PathBuf>,
}

impl Engine {
    fn candidates() -> impl Iterator<Item = PathBuf> {
        let beside_app = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|parent| parent.join(BINARY)));
        let npm =
            dirs::data_dir().map(|dir| dir.join("npm/node_modules/agent-desktop/bin").join(BINARY));
        bundled_directory()
            .map(|path| path.join(BINARY))
            .into_iter()
            .chain(beside_app)
            .chain(npm)
    }

    pub(super) fn installed() -> bool {
        cfg!(all(windows, target_arch = "x86_64")) && Self::candidates().any(|path| path.is_file())
    }

    pub(super) fn open(home: &Path) -> DesktopResult<Self> {
        #[cfg(all(windows, target_arch = "x86_64"))]
        {
            let home = home.join("computer-use");
            super::super::access::reject_reparse_ancestors(&home)
                .map_err(|_| DesktopError::UNAVAILABLE)?;
            std::fs::create_dir_all(&home).map_err(|_| DesktopError::UNAVAILABLE)?;
            super::super::access::reject_reparse_ancestors(&home)
                .map_err(|_| DesktopError::UNAVAILABLE)?;

            // Native Windows x64 artifact from agent-desktop 1.4.0.
            const HASH: &str = "0a07be6eb122c0a27e3a21e559fe060feedf78178facb98ea8d55db7d2a9f8ff";
            for path in Self::candidates() {
                let Ok(path) = path.canonicalize() else {
                    continue;
                };
                let Ok(file) = open_verified(&path, HASH) else {
                    continue;
                };
                let home = tempfile::Builder::new()
                    .prefix("desktop-")
                    .tempdir_in(&home)
                    .map_err(|_| DesktopError::UNAVAILABLE)?;
                return Ok(Self {
                    path,
                    _file: file,
                    home,
                    #[cfg(all(test, target_arch = "x86_64"))]
                    fixture_script: None,
                });
            }
        }
        let _ = home;
        Err(DesktopError::UNAVAILABLE)
    }

    #[cfg(all(test, windows, target_arch = "x86_64"))]
    pub(super) fn fixture(script: PathBuf, home: tempfile::TempDir) -> Self {
        let path = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe");
        Self {
            _file: std::fs::File::open(&path).unwrap(),
            path,
            home,
            fixture_script: Some(script),
        }
    }

    pub(super) async fn run(
        &self,
        args: &[&str],
        input: Option<&str>,
        mut cancelled: watch::Receiver<bool>,
        launch: impl FnOnce(&mut Command) -> DesktopResult<DriverChild>,
    ) -> DesktopResult<Value> {
        #[cfg(test)]
        if std::env::var_os("MUSELINK_DESKTOP_PERF").is_some() {
            eprintln!(
                "DESKTOP_COMMAND {}",
                serde_json::json!({
                    "command": args.first(),
                    "budget_ms": args.windows(2).find(|pair|pair[0]=="--timeout-ms").map(|pair|pair[1])
                })
            );
        }
        #[cfg(test)]
        let _timing = super::timing::Span::new(match args.first().copied() {
            Some("snapshot") => "engine.snapshot",
            Some("list-surfaces") => "engine.list_surfaces",
            Some("get") => "engine.get",
            Some("is") => "engine.is",
            Some("batch") => "engine.reference_checks",
            Some("click" | "set-value" | "check" | "uncheck") => "engine.dispatch",
            _ => "engine.other",
        });
        let mut command = Command::new(&self.path);
        #[cfg(all(test, windows, target_arch = "x86_64"))]
        if let Some(script) = &self.fixture_script {
            command
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                ])
                .arg(script);
        }
        configure_child(&mut command, self.home.path());
        command
            .args(args)
            // The engine must create this directory to apply its private DACL.
            .env("AGENT_DESKTOP_HOME", self.home.path().join("engine"))
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            });

        let mut child = {
            #[cfg(test)]
            let _timing = super::timing::Span::new("engine.spawn");
            launch(&mut command)?
        };
        let output_limit = if args.first() == Some(&"screenshot") {
            MAX_SCREENSHOT_OUTPUT
        } else {
            MAX_OUTPUT
        };
        let stdout = child.stdout.take().ok_or(DesktopError::INTERRUPTED)?;
        let mut stdin = child.stdin.take();
        let wait = async {
            let write = async {
                if let (Some(mut writer), Some(input)) = (stdin.take(), input) {
                    writer.write_all(input.as_bytes()).await?;
                }
                Ok::<(), std::io::Error>(())
            };
            let read = async {
                let mut bytes = Vec::new();
                stdout
                    .take(output_limit + 1)
                    .read_to_end(&mut bytes)
                    .await?;
                Ok::<_, std::io::Error>(bytes)
            };
            let completed = async {
                let result = child.wait().await;
                #[cfg(windows)]
                child.terminate_tree();
                result
            };
            let (_, bytes, _) = tokio::try_join!(write, read, completed)?;
            Ok::<_, std::io::Error>(bytes)
        };
        let bytes = tokio::select! {
            biased;
            _ = cancelled.wait_for(|stop| *stop) => None,
            result = tokio::time::timeout(ENGINE_TIMEOUT, wait) => result.ok().and_then(Result::ok),
        };
        let Some(bytes) = bytes else {
            #[cfg(windows)]
            child.terminate_tree();
            let _ = child.kill().await;
            return Err(DesktopError::INTERRUPTED);
        };
        if bytes.len() as u64 > output_limit {
            return Err(DesktopError::INTERRUPTED);
        }
        let envelope: Value =
            serde_json::from_slice(&bytes).map_err(|_| DesktopError::INTERRUPTED)?;
        if envelope["version"] != "2.7" || !envelope["ok"].is_boolean() {
            return Err(DesktopError::INTERRUPTED);
        }
        Ok(envelope)
    }
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
pub(super) struct Window {
    pub id: String,
    pub title: String,
    pub app_name: String,
    pub pid: u32,
    pub process_instance: String,
}

impl Window {
    fn handle(&self) -> Option<usize> {
        parse_handle(&self.id)
    }

    pub(super) fn is_live(&self) -> bool {
        self.pid != std::process::id()
            && self
                .handle()
                .is_some_and(|handle| platform::visible_process(handle) == Some(self.pid))
            && platform::process_instance(self.pid).as_deref() == Some(&self.process_instance)
    }

    pub(super) fn has_current_title(&self) -> bool {
        self.handle().and_then(platform::window_title).as_deref() == Some(self.title.as_str())
    }
}

fn parse_handle(id: &str) -> Option<usize> {
    id.strip_prefix("w-")?
        .parse::<usize>()
        .ok()
        .filter(|id| *id != 0)
}

// A property belongs to the HWND instance and disappears when it is
// destroyed, including when the same process later reuses its numeric HWND.
pub(super) struct WindowPin {
    pub window: Window,
    handle: usize,
    marker: Vec<u16>,
    owner: Option<Arc<WindowPin>>,
}

impl WindowPin {
    #[cfg(all(test, windows, target_arch = "x86_64"))]
    pub(super) fn fixture() -> Arc<Self> {
        Arc::new(Self {
            window: Window {
                id: "w-1".into(),
                title: "Desktop test fixture".into(),
                app_name: "desktop-fixture".into(),
                pid: 1,
                process_instance: "fixture".into(),
            },
            handle: 0,
            marker: Vec::new(),
            owner: None,
        })
    }

    pub(super) fn new(window: Window, owner: Option<Arc<Self>>) -> DesktopResult<Self> {
        let handle = window.handle().ok_or(DesktopError::WINDOW_CHANGED)?;
        let marker = format!("MuseLink.{}", super::token::generate())
            .encode_utf16()
            .chain([0])
            .collect::<Vec<_>>();
        let pin = Self {
            window,
            handle,
            marker,
            owner,
        };
        if !pin.matches_window() || !platform::set_marker(pin.handle, &pin.marker) || !pin.is_live()
        {
            return Err(DesktopError::WINDOW_CHANGED);
        }
        Ok(pin)
    }

    fn matches_window(&self) -> bool {
        self.window.is_live()
            && self.owner.as_ref().is_none_or(|owner| {
                owner.is_live()
                    && self.window.pid == owner.window.pid
                    && platform::owner(self.handle) == owner.handle
            })
    }

    pub(super) fn is_live(&self) -> bool {
        #[cfg(all(test, windows, target_arch = "x86_64"))]
        if self.marker.is_empty() {
            return true;
        }
        self.matches_window() && platform::has_marker(self.handle, &self.marker)
    }

    pub(super) fn current_title(&self) -> String {
        #[cfg(all(test, windows, target_arch = "x86_64"))]
        if self.marker.is_empty() {
            return self.window.title.clone();
        }
        platform::window_title(self.handle).unwrap_or_else(|| self.window.title.clone())
    }

    #[cfg(any(test, all(windows, target_arch = "x86_64")))]
    pub(super) fn hwnd(&self) -> usize {
        self.handle
    }

    pub(super) fn is_minimized(&self) -> bool {
        platform::is_minimized(self.handle)
    }

    pub(super) fn is_chromium(&self) -> bool {
        #[cfg(all(test, windows, target_arch = "x86_64"))]
        if self.marker.is_empty() {
            return self.window.app_name == "chromium-fixture";
        }
        // A routing hint only; launch and returned data still prove the pinned
        // window instance independently. Never infer authorization from class.
        platform::is_chromium(self.handle)
    }

    pub(super) fn popover(self: &Arc<Self>, id: &str) -> Option<Arc<Self>> {
        let mut window = self.window.clone();
        window.id = id.to_owned();
        Self::new(window, Some(self.clone())).ok().map(Arc::new)
    }
}

impl Drop for WindowPin {
    fn drop(&mut self) {
        #[cfg(all(test, windows, target_arch = "x86_64"))]
        if self.marker.is_empty() {
            return;
        }
        if platform::has_marker(self.handle, &self.marker) {
            platform::remove_marker(self.handle, &self.marker);
        }
    }
}

pub(super) use platform::on_input_desktop;

#[cfg(windows)]
mod platform {
    use std::ptr;

    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND};
    use windows_sys::Win32::System::StationsAndDesktops::{
        CloseDesktop, DESKTOP_READOBJECTS, GetThreadDesktop, GetUserObjectInformationW,
        OpenInputDesktop, UOI_NAME,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentThreadId, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GW_OWNER, GetClassNameW, GetPropW, GetWindow, GetWindowTextW, GetWindowThreadProcessId,
        IsIconic, IsWindowVisible, RemovePropW, SetPropW,
    };

    pub(in super::super) fn on_input_desktop() -> bool {
        fn default_name(desktop: HANDLE) -> bool {
            let mut name = [0u16; 64];
            let ok = unsafe {
                GetUserObjectInformationW(
                    desktop,
                    UOI_NAME,
                    name.as_mut_ptr().cast(),
                    size_of_val(&name) as u32,
                    ptr::null_mut(),
                )
            };
            ok != 0
                && name
                    .iter()
                    .copied()
                    .take_while(|unit| *unit != 0)
                    .eq("Default".encode_utf16())
        }
        let input = unsafe { OpenInputDesktop(0, 0, DESKTOP_READOBJECTS) };
        if input.is_null() {
            return false;
        }
        let desktop = unsafe { GetThreadDesktop(GetCurrentThreadId()) };
        let matches = default_name(input) && default_name(desktop);
        unsafe { CloseDesktop(input) };
        matches
    }

    pub(super) fn visible_process(handle: usize) -> Option<u32> {
        let mut pid = 0;
        let window = handle as HWND;
        let thread = unsafe { GetWindowThreadProcessId(window, &mut pid) };
        (thread != 0 && unsafe { IsWindowVisible(window) } != 0).then_some(pid)
    }

    pub(super) fn is_minimized(handle: usize) -> bool {
        unsafe { IsIconic(handle as HWND) != 0 }
    }

    pub(super) fn is_chromium(handle: usize) -> bool {
        let mut name = [0u16; 64];
        let length = unsafe { GetClassNameW(handle as HWND, name.as_mut_ptr(), name.len() as i32) };
        length > 0
            && name[..length as usize]
                .iter()
                .copied()
                .eq("Chrome_WidgetWin_1".encode_utf16())
    }

    pub(super) fn window_title(handle: usize) -> Option<String> {
        // Match the pinned engine's title buffer. Read only cross-process captions.
        if visible_process(handle)? == std::process::id() {
            return None;
        }
        let mut title = [0u16; 512];
        let len = unsafe { GetWindowTextW(handle as HWND, title.as_mut_ptr(), title.len() as i32) };
        Some(String::from_utf16_lossy(&title[..len.max(0) as usize]))
    }

    pub(super) fn process_instance(pid: u32) -> Option<String> {
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if process.is_null() {
            return None;
        }
        let mut created = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let ok =
            unsafe { GetProcessTimes(process, &mut created, &mut exit, &mut kernel, &mut user) };
        unsafe { CloseHandle(process) };
        let ticks = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
        (ok != 0 && ticks != 0).then(|| {
            format!(
                "windows-proc-v1:{}:{}",
                ticks / 10_000_000,
                ticks % 10_000_000
            )
        })
    }

    pub(super) fn owner(handle: usize) -> usize {
        unsafe { GetWindow(handle as HWND, GW_OWNER) as usize }
    }

    pub(super) fn set_marker(handle: usize, marker: &[u16]) -> bool {
        unsafe { SetPropW(handle as HWND, marker.as_ptr(), std::ptr::dangling_mut()) != 0 }
    }

    pub(super) fn has_marker(handle: usize, marker: &[u16]) -> bool {
        unsafe { GetPropW(handle as HWND, marker.as_ptr()) == std::ptr::dangling_mut() }
    }

    pub(super) fn remove_marker(handle: usize, marker: &[u16]) {
        unsafe { RemovePropW(handle as HWND, marker.as_ptr()) };
    }
}

#[cfg(not(windows))]
mod platform {
    pub(in super::super) fn on_input_desktop() -> bool {
        false
    }
    pub(super) fn visible_process(_: usize) -> Option<u32> {
        None
    }
    pub(super) fn is_minimized(_: usize) -> bool {
        false
    }
    pub(super) fn is_chromium(_: usize) -> bool {
        false
    }
    pub(super) fn window_title(_: usize) -> Option<String> {
        None
    }
    pub(super) fn process_instance(_: u32) -> Option<String> {
        None
    }
    pub(super) fn owner(_: usize) -> usize {
        0
    }
    pub(super) fn set_marker(_: usize, _: &[u16]) -> bool {
        false
    }
    pub(super) fn has_marker(_: usize, _: &[u16]) -> bool {
        false
    }
    pub(super) fn remove_marker(_: usize, _: &[u16]) {}
}
