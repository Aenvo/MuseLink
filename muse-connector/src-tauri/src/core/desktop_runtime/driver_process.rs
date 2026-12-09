//! Start each driver suspended, bind its descendants to a job, then resume.
use super::super::super::job::ChildJob;
use super::super::{DesktopError, DesktopResult};
use std::io;
use std::ops::{Deref, DerefMut};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use tokio::process::{Child, Command};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Diagnostics::ProcessSnapshotting::*;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, GetProcessIdOfThread, OpenThread, ResumeThread,
    THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
};

pub(crate) struct DriverChild {
    inner: Child,
    job: ChildJob,
}
impl Deref for DriverChild {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.inner
    }
}
impl DerefMut for DriverChild {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.inner
    }
}
impl DriverChild {
    pub(crate) fn terminate_tree(&self) {
        self.job.terminate();
    }
}

pub(crate) fn spawn_owned(command: &mut Command) -> DesktopResult<DriverChild> {
    spawn_owned_with(command, || {})
}

pub(crate) fn spawn_owned_with(
    command: &mut Command,
    before_resume: impl FnOnce(),
) -> DesktopResult<DriverChild> {
    command
        .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(|_| DesktopError::UNAVAILABLE)?;
    let result = (|| {
        let job = ChildJob::attach_tokio(&child)?;
        let thread = open_initial_thread(
            child
                .raw_handle()
                .ok_or_else(|| io::Error::other("driver handle missing"))? as HANDLE,
            child
                .id()
                .ok_or_else(|| io::Error::other("driver exited before resume"))?,
        )?;
        Ok::<_, io::Error>((job, thread))
    })();
    match result {
        Ok((job, thread)) => {
            // A write reservation is consumed before any driver instruction can run.
            before_resume();
            if unsafe { ResumeThread(thread.as_raw_handle()) } != 1 {
                job.terminate();
                let _ = child.start_kill();
                // Once resume was attempted, a write must conservatively stay uncertain.
                return Err(DesktopError::INTERRUPTED);
            }
            Ok(DriverChild { inner: child, job })
        }
        Err(_) => {
            let _ = child.start_kill();
            Err(DesktopError::UNAVAILABLE)
        }
    }
}

#[cfg(all(test, target_arch = "x86_64"))]
mod tests {
    use super::*;
    #[tokio::test]
    async fn owned_driver_resumes_under_its_job_and_dies_on_drop() {
        let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/ping.exe");
        let mut command = Command::new(exe);
        command
            .args(["-n", "120", "127.0.0.1"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let resumed = std::cell::Cell::new(false);
        let child = spawn_owned_with(&mut command, || resumed.set(true)).unwrap();
        assert!(resumed.get());
        let held = super::super::process_tests::SampleProcess::open(child.id().unwrap());
        assert!(held.alive());
        drop(child);
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while held.alive() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }
}

fn checked(status: u32) -> io::Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

struct Snapshot {
    process: HANDLE,
    snapshot: HPSS,
    marker: HPSSWALK,
}
impl Drop for Snapshot {
    fn drop(&mut self) {
        unsafe {
            if !self.marker.is_null() {
                PssWalkMarkerFree(self.marker);
            }
            if !self.snapshot.is_null() {
                PssFreeSnapshot(self.process, self.snapshot);
            }
        }
    }
}

fn open_initial_thread(process: HANDLE, pid: u32) -> io::Result<OwnedHandle> {
    // Capture only this suspended driver's threads, not the system thread table.
    // No VA clone, context, handles, or target-application state is captured.
    let mut snapshot = Snapshot {
        process,
        snapshot: std::ptr::null_mut(),
        marker: std::ptr::null_mut(),
    };
    checked(unsafe {
        PssCaptureSnapshot(process, PSS_CAPTURE_THREADS, 0, &mut snapshot.snapshot)
    })?;
    let mut info = PSS_THREAD_INFORMATION::default();
    checked(unsafe {
        PssQuerySnapshot(
            snapshot.snapshot,
            PSS_QUERY_THREAD_INFORMATION,
            (&mut info as *mut PSS_THREAD_INFORMATION).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    })?;
    if info.ThreadsCaptured != 1 {
        return Err(io::Error::other("suspended driver has unexpected threads"));
    }
    checked(unsafe { PssWalkMarkerCreate(std::ptr::null(), &mut snapshot.marker) })?;
    let mut entry = PSS_THREAD_ENTRY::default();
    checked(unsafe {
        PssWalkSnapshot(
            snapshot.snapshot,
            PSS_WALK_THREADS,
            snapshot.marker,
            (&mut entry as *mut PSS_THREAD_ENTRY).cast(),
            std::mem::size_of_val(&entry) as u32,
        )
    })?;
    if entry.ProcessId != pid {
        return Err(io::Error::other("driver thread snapshot identity changed"));
    }
    let tid = entry.ThreadId;
    let raw = unsafe {
        OpenThread(
            THREAD_SUSPEND_RESUME | THREAD_QUERY_LIMITED_INFORMATION,
            0,
            tid,
        )
    };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    let thread = unsafe { OwnedHandle::from_raw_handle(raw) };
    if unsafe { GetProcessIdOfThread(thread.as_raw_handle()) } != pid {
        return Err(io::Error::other("driver thread identity changed"));
    }
    Ok(thread)
}
