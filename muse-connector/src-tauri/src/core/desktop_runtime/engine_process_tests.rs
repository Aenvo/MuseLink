//! Real disposable descendants; keep handles so cleanup never targets a recycled PID.
use super::*;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Instant;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
};

pub(crate) struct SampleProcess(OwnedHandle);
impl SampleProcess {
    pub(crate) fn open(pid: u32) -> Self {
        let raw = unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid) };
        assert!(!raw.is_null());
        Self(unsafe { OwnedHandle::from_raw_handle(raw) })
    }
    pub(crate) fn alive(&self) -> bool {
        (unsafe { WaitForSingleObject(self.0.as_raw_handle(), 0) }) == 258
    }
}
impl Drop for SampleProcess {
    fn drop(&mut self) {
        if self.alive() {
            unsafe {
                TerminateProcess(self.0.as_raw_handle(), 1);
                WaitForSingleObject(self.0.as_raw_handle(), 1000);
            }
        }
    }
}

#[tokio::test]
#[ignore = "requires the explicitly compiled native descendant fixture"]
async fn completion_timeout_and_cancellation_reap_the_entire_driver_tree() {
    let native = PathBuf::from(
        std::env::var_os("MUSELINK_CUA_FAULT_DRIVER").expect("build fault-driver.rs explicitly"),
    );
    for mode in ["complete", "cancel", "timeout"] {
        let home = tempfile::tempdir().unwrap();
        std::fs::copy(&native, home.path().join("fault-driver.exe")).unwrap();
        let script = home.path().join("root.ps1");
        std::fs::write(
            home.path().join("grandchild.ps1"),
            r#"
[IO.File]::WriteAllText((Join-Path $PSScriptRoot 'grandchild.pid'),[string]$PID)
Start-Sleep -Seconds 120
"#,
        )
        .unwrap();
        std::fs::write(home.path().join("child.ps1"), r#"
$start=New-Object Diagnostics.ProcessStartInfo
$start.FileName=Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
$start.Arguments='-NoLogo -NoProfile -NonInteractive -File "'+(Join-Path $PSScriptRoot 'grandchild.ps1')+'"'
$start.UseShellExecute=$false; $start.CreateNoWindow=$true
$descendant=[Diagnostics.Process]::Start($start)
[IO.File]::WriteAllText((Join-Path $PSScriptRoot 'child.pid'),[string]$PID)
Start-Sleep -Seconds 120
"#).unwrap();
        std::fs::write(&script, r#"
param([string]$operation)
$start=New-Object Diagnostics.ProcessStartInfo
$start.FileName=Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
$start.Arguments='-NoLogo -NoProfile -NonInteractive -File "'+(Join-Path $PSScriptRoot 'child.ps1')+'"'
if(Test-Path -LiteralPath (Join-Path $PSScriptRoot 'fault-driver.exe')) {
    $start.FileName=Join-Path $PSScriptRoot 'fault-driver.exe'
    $start.Arguments='--child'
}
$start.UseShellExecute=$false; $start.CreateNoWindow=$true
$descendant=[Diagnostics.Process]::Start($start)
while(-not(Test-Path -LiteralPath (Join-Path $PSScriptRoot 'release'))) { Start-Sleep -Milliseconds 10 }
if((Get-Content -LiteralPath (Join-Path $PSScriptRoot 'mode')) -eq 'complete') {
    '{"version":"2.7","ok":true,"data":{"complete":true}}'
} else { Start-Sleep -Seconds 120 }
"#).unwrap();
        std::fs::write(home.path().join("mode"), mode).unwrap();
        let engine = Arc::new(Engine::fixture(script, home));
        let (stop, cancelled) = watch::channel(false);
        let begin = Instant::now();
        let worker = tokio::spawn({
            let engine = engine.clone();
            async move {
                engine
                    .run(&["snapshot"], None, cancelled, spawn_owned)
                    .await
            }
        });
        let processes = tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                let first = std::fs::read_to_string(engine.home.path().join("child.pid"));
                let second = std::fs::read_to_string(engine.home.path().join("grandchild.pid"));
                if let (Ok(first), Ok(second)) = (first, second) {
                    if let (Ok(first), Ok(second)) = (first.trim().parse(), second.trim().parse()) {
                        break [SampleProcess::open(first), SampleProcess::open(second)];
                    }
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert!(processes.iter().all(SampleProcess::alive));
        let release_at = Instant::now();
        std::fs::write(engine.home.path().join("release"), "").unwrap();
        let cancel_at = if mode == "cancel" {
            stop.send(true).unwrap();
            Some(Instant::now())
        } else {
            None
        };
        let result = tokio::time::timeout(Duration::from_secs(12), worker)
            .await
            .unwrap()
            .unwrap();
        let cleanup_deadline = Instant::now() + Duration::from_secs(1);
        while processes.iter().any(SampleProcess::alive) && Instant::now() < cleanup_deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let survived = processes.iter().filter(|p| p.alive()).count();
        eprintln!(
            "DESKTOP_PROCESS_TREE {}",
            serde_json::json!({
                "mode":mode,"elapsed_ms":begin.elapsed().as_secs_f64()*1000.0,
            "release_to_result_ms":release_at.elapsed().as_secs_f64()*1000.0,
                "cancel_to_result_ms":cancel_at.map(|time|time.elapsed().as_secs_f64()*1000.0),
                "descendants_survived":survived,"result_ok":result.is_ok()
            })
        );
        drop(processes); // Baseline failures also clean the exact processes we created.
        assert_eq!(survived, 0, "{mode}: driver descendants outlived the call");
        if mode == "complete" {
            assert!(result.is_ok());
        } else {
            assert_eq!(result, Err(DesktopError::INTERRUPTED));
        }
    }
}
