//! Read-only Windows fallback for a window MuseLink already pinned.
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use super::engine::DriverChild;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::watch;

use super::engine::{WindowPin, bundled_directory, configure_child, open_verified};
use super::{DesktopError, DesktopResult};

const DRIVER_SHA256: &str = "886d28f1373088a754604027d48106c5200532fc5346c66bba85f48e3451f45a";
const WORKER_SHA256: &str = "d8ea0ae1a057f04f3be5855fe915885e184171d4d38048b53a133122157fee3a";
const MAX_OUTPUT: u64 = 512 * 1024;
const COMPLETE: DesktopError = DesktopError(409, "window_observation_incomplete");
// Internal only: a proven complete native shell whose renderer is not ready.
const WEB_NOT_READY: DesktopError = DesktopError(409, "window_content_not_ready");

// Overlap file-only preparation with the first Chromium probe. A healthy or
// rejected primary never waits for an unused fallback. Only NotReady waits
// for preparation, and cancellation wins at either stage. This launches no
// driver and reads no window; the normal fallback still checks authorization.
pub(super) async fn prepare_during_probe(
    probe: impl std::future::Future<Output = Result<Value, super::SnapshotError>>,
    preparation: impl std::future::Future,
    mut cancelled: watch::Receiver<bool>,
) -> Result<Value, super::SnapshotError> {
    tokio::pin!(probe, preparation);
    let mut prepared = false;
    let mut observed = None;
    loop {
        tokio::select! {
            biased;
            _ = cancelled.wait_for(|stop| *stop) => {
                return Err(DesktopError::INTERRUPTED.into());
            }
            result = &mut probe, if observed.is_none() => {
                if prepared || !matches!(result, Err(super::SnapshotError::NotReady)) {
                    return result;
                }
                observed = Some(result);
            }
            _ = &mut preparation, if !prepared => {
                prepared = true;
                if let Some(result) = observed.take() {
                    return result;
                }
            }
        }
    }
}

// Cached bytes stay write/delete protected for this runtime's lifetime. No
// driver process, UI tree, policy, window or actionable reference is cached.
pub(super) struct Verified {
    paths: [PathBuf; 2],
    files: [std::fs::File; 2],
}

impl Verified {
    #[cfg(test)]
    pub(super) fn fault_fixture(driver: PathBuf) -> Self {
        use std::os::windows::fs::OpenOptionsExt;
        let files = std::array::from_fn(|_| {
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ)
                .open(&driver)
                .unwrap()
        });
        Self {
            paths: [driver.clone(), driver],
            files,
        }
    }
    pub(super) async fn open() -> DesktopResult<Self> {
        tokio::task::spawn_blocking(|| {
            #[cfg(test)]
            let _timing = super::timing::Span::new("cua.verify_binaries");
            #[cfg(test)]
            let fixture_path = std::env::var_os("MUSELINK_CUA_QA_DIR").map(PathBuf::from);
            #[cfg(not(test))]
            let fixture_path: Option<PathBuf> = None;
            let directory = fixture_path
                .or_else(bundled_directory)
                .ok_or(DesktopError::UNAVAILABLE)?;
            let paths = [
                directory.join("cua-driver.exe"),
                directory.join("cua-driver-uia.exe"),
            ];
            for path in &paths {
                super::super::access::reject_reparse_ancestors(path)
                    .map_err(|_| DesktopError::UNAVAILABLE)?;
            }
            let files = [
                open_verified(&paths[0], DRIVER_SHA256).map_err(|_| DesktopError::UNAVAILABLE)?,
                open_verified(&paths[1], WORKER_SHA256).map_err(|_| DesktopError::UNAVAILABLE)?,
            ];
            Ok(Self { paths, files })
        })
        .await
        .map_err(|_| DesktopError::UNAVAILABLE)?
    }

    fn revalidate(&self) -> DesktopResult<Vec<std::fs::File>> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
        #[cfg(test)]
        let _timing = super::timing::Span::new("cua.revalidate_binaries");
        self.paths
            .iter()
            .zip(&self.files)
            .map(|(path, verified)| {
                super::super::access::reject_reparse_ancestors(path)
                    .map_err(|_| DesktopError::UNAVAILABLE)?;
                let file = std::fs::OpenOptions::new()
                    .read(true)
                    .share_mode(FILE_SHARE_READ)
                    .open(path)
                    .map_err(|_| DesktopError::UNAVAILABLE)?;
                if identity(&file)? != identity(verified)? {
                    return Err(DesktopError::UNAVAILABLE);
                }
                Ok(file)
            })
            .collect()
    }
}

fn identity(file: &std::fs::File) -> DesktopResult<(u32, u32, u32)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(DesktopError::UNAVAILABLE);
    }
    Ok((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}

pub(super) async fn observe(
    verified: &Verified,
    home: &Path,
    pin: &WindowPin,
    mut cancelled: watch::Receiver<bool>,
    launch: impl FnOnce(&mut Command) -> DesktopResult<DriverChild>,
) -> DesktopResult<Value> {
    #[cfg(test)]
    let _timing = super::timing::Span::new("cua.total");
    let _files = verified.revalidate()?;

    let home = home.join("computer-use");
    super::super::access::reject_reparse_ancestors(&home).map_err(|_| DesktopError::UNAVAILABLE)?;
    let temporary = tempfile::Builder::new()
        .prefix("cua-")
        .tempdir_in(home)
        .map_err(|_| DesktopError::UNAVAILABLE)?;
    let pid = pin.window.pid;
    let hwnd = pin.hwnd();
    let policy = temporary.path().join("policy.yaml");
    // JSON is valid YAML. Constrain the only allowed tool to this PID and HWND.
    let permission = json!({
        "allow": { "rules": [{
            "tool": "get_window_state",
            "constraints": {
                "pid": { "min": pid, "max": pid },
                "window_id": { "min": hwnd, "max": hwnd }
            }
        }] }
    });
    std::fs::write(&policy, permission.to_string()).map_err(|_| DesktopError::UNAVAILABLE)?;

    let mut command = Command::new(&verified.paths[0]);
    configure_child(&mut command, temporary.path());
    command
        .args(["mcp", "--direct", "--text-only"])
        .env("CUA_DRIVER_RS_HOME", temporary.path().join("state"))
        .env("CUA_DRIVER_POLICY_FILE", policy)
        .env("CUA_TELEMETRY_ENABLED", "0")
        .stdin(Stdio::piped());
    let mut child = {
        #[cfg(test)]
        let _timing = super::timing::Span::new("cua.spawn");
        launch(&mut command)?
    };
    let mut input = child.stdin.take().ok_or(DesktopError::INTERRUPTED)?;
    let output = child.stdout.take().ok_or(DesktopError::INTERRUPTED)?;
    let mut output = BufReader::new(output).take(MAX_OUTPUT);
    let retry_cancelled = cancelled.clone();
    let exchange =
        async {
            #[cfg(test)]
            let initialization = super::timing::Span::new("cua.initialize");
            send(&mut input, json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-03-26", "capabilities": {},
                "clientInfo": { "name": "MuseLink", "version": env!("CARGO_PKG_VERSION") } },
        })).await?;
            let initialized = receive(&mut output, 1).await?;
            if !initialized["protocolVersion"].is_string() {
                return Err(DesktopError::INTERRUPTED);
            }
            send(
                &mut input,
                json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            )
            .await?;
            #[cfg(test)]
            drop(initialization);
            #[cfg(test)]
            let _timing = super::timing::Span::new("cua.read_window");
            let title_before = pin.current_title();
            send(&mut input, window_request(2, pid, hwnd)).await?;
            let reply = receive(&mut output, 2).await?;
            let title_after = pin.current_title();
            let first = project(
                reply,
                pid,
                hwnd,
                &[title_before.as_str(), title_after.as_str()],
                pin.is_chromium(),
            );
            // One more read in the same owned process may observe a renderer
            // activated by UIA. Never retry incomplete or unproven identities,
            // and never extend the 6s exchange or total observation deadline.
            if matches!(&first, Err(error) if *error == WEB_NOT_READY) {
                if *retry_cancelled.borrow() {
                    return Err(DesktopError::INTERRUPTED);
                }
                if !pin.is_live() {
                    return Err(DesktopError::WINDOW_CHANGED);
                }
                #[cfg(test)]
                let _retry = super::timing::Span::new("cua.read_window_retry");
                let retry_before = pin.current_title();
                send(&mut input, window_request(3, pid, hwnd)).await?;
                let retry_reply = receive(&mut output, 3).await?;
                let retry_after = pin.current_title();
                project(
                    retry_reply,
                    pid,
                    hwnd,
                    &[retry_before.as_str(), retry_after.as_str()],
                    true,
                )
            } else {
                first
            }
        };

    let result = tokio::select! {
        biased;
        _ = cancelled.wait_for(|stop| *stop) => Err(DesktopError::INTERRUPTED),
        result = tokio::time::timeout(Duration::from_secs(6), exchange) => {
            result.unwrap_or(Err(DesktopError::INTERRUPTED))
        }
    };
    drop(input);
    child.terminate_tree();
    let _ = child.kill().await;
    if !pin.is_live() {
        return Err(DesktopError::WINDOW_CHANGED);
    }
    result.map_err(|error| {
        if error == WEB_NOT_READY {
            COMPLETE
        } else {
            error
        }
    })
}

fn window_request(id: u64, pid: u32, hwnd: usize) -> Value {
    json!({
        "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": { "name": "get_window_state", "arguments": {
            "pid": pid, "window_id": hwnd, "include_screenshot": false,
            "tree_format": "elements", "max_elements": 250, "timeout_ms": 4000
        } }
    })
}

async fn send(to: &mut (impl AsyncWriteExt + Unpin), message: Value) -> DesktopResult<()> {
    to.write_all(message.to_string().as_bytes())
        .await
        .map_err(|_| DesktopError::INTERRUPTED)?;
    to.write_all(b"\n")
        .await
        .map_err(|_| DesktopError::INTERRUPTED)
}

async fn receive(from: &mut (impl AsyncBufReadExt + Unpin), id: u64) -> DesktopResult<Value> {
    loop {
        let mut line = Vec::new();
        if from
            .read_until(b'\n', &mut line)
            .await
            .map_err(|_| DesktopError::INTERRUPTED)?
            == 0
            || line.last() != Some(&b'\n')
        {
            return Err(DesktopError::INTERRUPTED);
        }
        let mut message: Value =
            serde_json::from_slice(&line).map_err(|_| DesktopError::INTERRUPTED)?;
        if message["jsonrpc"] != "2.0" {
            return Err(DesktopError::INTERRUPTED);
        }
        if message["id"].as_u64() == Some(id) {
            let result = message["result"].take();
            return if result.is_object() {
                Ok(result)
            } else {
                Err(DesktopError::INTERRUPTED)
            };
        }
    }
}

fn readable_role(row: &Value) -> Option<&'static str> {
    match row["role"].as_str()? {
        "Button" => Some("button"),
        "CheckBox" => Some("checkbox"),
        "ComboBox" => Some("combobox"),
        "ListItem" => Some("listitem"),
        "TabItem" => Some("tab"),
        "Text" => Some("text"),
        _ => None,
    }
}

fn project(
    result: Value,
    pid: u32,
    hwnd: usize,
    allowed_titles: &[&str],
    chromium: bool,
) -> DesktopResult<Value> {
    let data = &result["structuredContent"];
    let title = data["window_title"]
        .as_str()
        .filter(|value| allowed_titles.contains(value))
        .ok_or(COMPLETE)?;
    if result["isError"] == true
        || data["pid"] != pid
        || data["window_id"] != hwnd
        || data["elements_complete"] != true
        || data["truncated"] != false
    {
        return Err(COMPLETE);
    }
    let elements = data["elements"].as_array().ok_or(COMPLETE)?;
    let observations = data["observations"].as_array().ok_or(COMPLETE)?;
    let rows = elements.iter().chain(observations);
    let mut windows = rows.clone().filter(|row| row["role"] == "Window");
    let root = windows.next().ok_or(COMPLETE)?;
    if root["depth"] != 0 || root["label"] != title || windows.next().is_some() {
        return Err(COMPLETE);
    }

    // A complete native shell is not evidence that Chromium's renderer tree
    // exists. The pinned driver explicitly marks rows beneath web content.
    let web_content = rows.clone().any(|row| {
        row["in_web_content"] == true
            && row["is_password"] != true
            && readable_role(row).is_some()
            && row["label"]
                .as_str()
                .is_some_and(|text| !text.trim().is_empty())
    });
    #[cfg(test)]
    eprintln!(
        "DESKTOP_CUA_SHAPE {}",
        json!({"chromium":chromium,"readable_web_content":web_content,"rows":rows.clone().count()})
    );
    if chromium && !web_content {
        return Err(WEB_NOT_READY);
    }

    // No Cua token, value, bounds, image, driver instructions or references
    // cross the API. Exclude fields and their labels even with password flags.
    let children = rows
        .filter(|row| row["is_password"] != true)
        .filter_map(|row| {
            let role = readable_role(row)?;
            let name: String = row["label"].as_str()?.chars().take(512).collect();
            (!name.trim().is_empty()).then(|| json!({ "role": role, "name": name }))
        })
        .collect::<Vec<_>>();
    if children.is_empty() {
        return Err(COMPLETE);
    }
    Ok(json!({ "role": "window", "name": title, "children": children }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn healthy_and_rejected_probes_do_not_wait_for_preparation() {
        let (_stop, cancelled) = watch::channel(false);
        for expected in [Ok(json!({"primary": true})), Err(DesktopError::FORBIDDEN)] {
            let result = expected.clone().map_err(super::super::SnapshotError::from);
            let (started, ready) = tokio::sync::oneshot::channel();
            let preparation = async {
                started.send(()).unwrap();
                std::future::pending::<()>().await;
            };
            let probe = async {
                ready.await.unwrap();
                result
            };
            let outcome = tokio::time::timeout(
                Duration::from_secs(1),
                prepare_during_probe(probe, preparation, cancelled.clone()),
            )
            .await
            .unwrap()
            .map_err(DesktopError::from);
            assert_eq!(outcome, expected);
        }
    }

    #[tokio::test]
    async fn not_ready_waits_for_the_same_preparation_and_can_be_cancelled() {
        for cancel in [false, true] {
            let (stop, cancelled) = watch::channel(false);
            let (started, ready) = tokio::sync::oneshot::channel();
            let (finish, release) = tokio::sync::oneshot::channel();
            let task = tokio::spawn(prepare_during_probe(
                async { Err(super::super::SnapshotError::NotReady) },
                async move {
                    started.send(()).unwrap();
                    release.await.unwrap();
                },
                cancelled,
            ));
            ready.await.unwrap();
            assert!(!task.is_finished());
            if cancel {
                stop.send(true).unwrap();
            } else {
                finish.send(()).unwrap();
            }
            let result = tokio::time::timeout(Duration::from_secs(1), task)
                .await
                .unwrap()
                .unwrap();
            if cancel {
                assert_eq!(
                    result.map_err(DesktopError::from),
                    Err(DesktopError::INTERRUPTED)
                );
            } else {
                assert!(matches!(result, Err(super::super::SnapshotError::NotReady)));
            }
        }
    }

    #[tokio::test]
    async fn failed_preparation_does_not_override_primary_or_disable_cancellation() {
        for cancel in [false, true] {
            let (stop, cancelled) = watch::channel(false);
            let (started, ready) = tokio::sync::oneshot::channel();
            let (prepared, preparation_done) = tokio::sync::oneshot::channel();
            let probe = async move {
                ready.await.unwrap();
                if cancel {
                    std::future::pending::<()>().await;
                }
                Ok(json!({"primary": true}))
            };
            let task = tokio::spawn(prepare_during_probe(
                probe,
                async move {
                    started.send(()).unwrap();
                    prepared.send(()).unwrap();
                    Err::<(), _>(DesktopError::UNAVAILABLE)
                },
                cancelled,
            ));
            preparation_done.await.unwrap();
            if cancel {
                stop.send(true).unwrap();
            }
            let result = tokio::time::timeout(Duration::from_secs(1), task)
                .await
                .unwrap()
                .unwrap()
                .map_err(DesktopError::from);
            assert_eq!(
                result,
                if cancel {
                    Err(DesktopError::INTERRUPTED)
                } else {
                    Ok(json!({"primary": true}))
                }
            );
        }
    }

    #[test]
    fn cached_binaries_stay_pinned_and_reject_another_file_identity() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
        let home = tempfile::tempdir().unwrap();
        let paths = [home.path().join("driver"), home.path().join("worker")];
        for path in &paths {
            std::fs::write(path, "fixture bytes").unwrap();
        }
        let files = paths.each_ref().map(|path| {
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(path)
                .unwrap()
        });
        let mut verified = Verified { paths, files };
        assert!(verified.revalidate().is_ok());
        assert!(std::fs::write(&verified.paths[0], "changed").is_err());
        assert!(std::fs::rename(&verified.paths[0], home.path().join("renamed")).is_err());
        let other = home.path().join("other");
        std::fs::write(&other, "fixture bytes").unwrap();
        verified.paths[0] = other;
        assert!(matches!(
            verified.revalidate(),
            Err(DesktopError::UNAVAILABLE)
        ));
    }

    fn synthetic() -> Value {
        json!({ "structuredContent": {
            "pid": 7, "window_id": 42, "window_title": "Fixture",
            "elements_complete": true, "truncated": false,
            "elements": [
                { "role": "Button", "label": "Export", "element_token": "s00000001:1" },
                { "role": "Edit", "label": "Password", "value": "synthetic", "is_password": true }
            ],
            "observations": [{ "role": "Window", "depth": 0, "label": "Fixture" }]
        } })
    }

    #[test]
    fn chromium_fallback_requires_readable_web_content_not_only_native_chrome() {
        let mut result = synthetic();
        assert_eq!(
            project(result.clone(), 7, 42, &["Fixture"], true),
            Err(WEB_NOT_READY)
        );
        result["structuredContent"]["elements"][0]["in_web_content"] = json!(true);
        assert!(project(result.clone(), 7, 42, &["Fixture"], true).is_ok());
        assert!(project(result.clone(), 7, 42, &["*Fixture", "Fixture"], true).is_ok());
        result["structuredContent"]["elements"][0]["is_password"] = json!(true);
        assert_eq!(
            project(result.clone(), 7, 42, &["Fixture"], true),
            Err(WEB_NOT_READY)
        );
        result["structuredContent"]["elements_complete"] = json!(false);
        assert_eq!(
            project(result.clone(), 7, 42, &["Fixture"], true),
            Err(COMPLETE)
        );
        result["structuredContent"]["elements_complete"] = json!(true);
        assert_eq!(project(result, 7, 43, &["Fixture"], true), Err(COMPLETE));
    }

    #[test]
    fn projects_only_readable_labels_from_one_proven_root() {
        let mut result = synthetic();
        assert_eq!(
            project(result.clone(), 7, 42, &["Fixture"], false).unwrap()["children"],
            json!([{ "role": "button", "name": "Export" }])
        );
        assert_eq!(
            project(result.clone(), 7, 43, &["Fixture"], false),
            Err(COMPLETE)
        );

        result["structuredContent"]["observations"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "role": "Window", "depth": 0, "label": "Fixture" }));
        assert_eq!(project(result, 7, 42, &["Fixture"], false), Err(COMPLETE));
    }
}
