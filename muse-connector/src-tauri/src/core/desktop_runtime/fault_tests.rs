use super::windows::{DesktopFixture, Harness, choose_fixture, launch_fixture, wait_fixture};
use super::*;
use engine::process_tests::SampleProcess;

async fn wait_for_file(path: &std::path::Path) {
    tokio::time::timeout(Duration::from_secs(8), async {
        while !path.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "requires the explicitly built disposable protocol fault driver"]
async fn protocol_faults_have_a_total_deadline_and_reap_all_descendants() {
    let source = PathBuf::from(
        std::env::var_os("MUSELINK_CUA_FAULT_DRIVER").expect("build fault-driver.rs explicitly"),
    );
    for mode in [
        "init",
        "read",
        "eof",
        "incomplete",
        "cancel",
        "partial",
        "web-shell",
        "web-shell-only",
    ] {
        let harness = Harness::new();
        let runtime = &harness.runtime;
        let owner = harness.issue("Protocol fault sample");
        let fixture = DesktopFixture::install(runtime);
        fixture.fault_primary();
        if mode == "partial" {
            fixture.partial_primary();
        }
        let (id, _) = fixture.seed_session(runtime, owner.clone(), true);
        {
            let mut state = runtime.state.lock().unwrap();
            let active = state.current_mut(&id).unwrap().active.as_mut().unwrap();
            Arc::get_mut(&mut active.target).unwrap().window.app_name = "chromium-fixture".into();
        }
        let driver = harness.home.path().join("fault-driver.exe");
        std::fs::copy(&source, &driver).unwrap();
        std::fs::write(
            harness.home.path().join("mode"),
            if mode == "partial" {
                "incomplete"
            } else {
                mode
            },
        )
        .unwrap();
        std::fs::create_dir_all(harness.home.path().join("computer-use")).unwrap();
        assert!(
            runtime
                .cua_engine
                .set(cua::Verified::fault_fixture(driver))
                .is_ok()
        );
        let started = Instant::now();
        let task = tokio::spawn({
            let runtime = runtime.clone();
            let id = id.clone();
            let owner = owner.clone();
            async move { runtime.observe(&id, &owner).await }
        });
        let mut held = Vec::new();
        for name in ["child.pid", "grandchild.pid"] {
            let path = harness.home.path().join(name);
            wait_for_file(&path).await;
            let pid = loop {
                if let Ok(text) = std::fs::read_to_string(&path)
                    && let Ok(pid) = text.trim().parse::<u32>()
                {
                    break pid;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            };
            held.push(SampleProcess::open(pid));
        }
        std::fs::write(harness.home.path().join("go"), "").unwrap();
        let cancel_at = if mode == "cancel" {
            wait_for_file(&harness.home.path().join("reading")).await;
            let now = Instant::now();
            runtime.end(&id, None).unwrap();
            Some(now)
        } else {
            None
        };
        let result = tokio::time::timeout(Duration::from_secs(15), task)
            .await
            .unwrap()
            .unwrap();
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        let deadline = Instant::now() + Duration::from_secs(1);
        while held.iter().any(SampleProcess::alive) && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let survivors = held.iter().filter(|p| p.alive()).count();
        let code = result.as_ref().err().map(|e| e.0);
        eprintln!(
            "DESKTOP_PROTOCOL_FAULT {}",
            json!({"mode":mode,"elapsed_ms":elapsed,
            "cancel_to_result_ms":cancel_at.map(|time|time.elapsed().as_secs_f64()*1000.0),
            "code":code,"descendants_survived":survivors,"primary_calls":fixture.snapshot_calls()})
        );
        assert_eq!(survivors, 0);
        if mode == "web-shell" {
            assert!(
                result
                    .as_ref()
                    .unwrap()
                    .to_string()
                    .contains("Ready web content")
            );
        } else {
            assert!(result.is_err());
        }
        if matches!(mode, "web-shell" | "web-shell-only") {
            assert_eq!(
                std::fs::read_to_string(harness.home.path().join("read-count")).unwrap(),
                "2"
            );
            assert_eq!(
                fixture.snapshot_calls(),
                if mode == "web-shell" { 1 } else { 2 }
            );
        }
        if mode == "partial" {
            assert_eq!(code, Some(409));
            assert_eq!(fixture.snapshot_calls(), 2);
        }
        if matches!(mode, "init" | "read") {
            assert_eq!(code, Some(504));
            assert!(elapsed < 14000.0);
        }
        if mode == "cancel" {
            assert!(cancel_at.unwrap().elapsed() < Duration::from_secs(2));
            assert_eq!(fixture.snapshot_calls(), 1);
        }
    }
}

#[tokio::test]
#[ignore = "requires pinned native drivers and a disposable WPF provider"]
async fn native_hung_provider_and_cancellation_are_bounded() {
    for route in ["primary", "fallback", "cancel"] {
        let harness = Harness::new();
        let runtime = &harness.runtime;
        let owner = harness.issue("Hung provider sample");
        let path = harness.home.path().join("window.json");
        let mut window = launch_fixture(&path, "owned");
        let ready = wait_fixture(&path, |s| s["generation"] == 1).await;
        let id = choose_fixture(
            runtime,
            &owner,
            "hung-provider",
            ready["target"]["handle"].as_u64().unwrap(),
            DesktopMode::Control,
            false,
        )
        .await;
        if route != "primary" {
            assert!(
                runtime
                    .cua_engine
                    .get_or_try_init(cua::Verified::open)
                    .await
                    .is_ok()
            );
            runtime
                .state
                .lock()
                .unwrap()
                .current_mut(&id)
                .unwrap()
                .primary_retry_at = Some(Instant::now() + PRIMARY_RETRY_INTERVAL);
        }
        std::fs::write(path.with_extension("json.hang"), "").unwrap();
        wait_for_file(&path.with_extension("json.hung")).await;
        let begin = Instant::now();
        let task = tokio::spawn({
            let runtime = runtime.clone();
            let owner = owner.clone();
            let id = id.clone();
            async move { runtime.observe(&id, &owner).await }
        });
        let cancel_at = if route == "cancel" {
            tokio::time::sleep(Duration::from_millis(300)).await;
            let now = Instant::now();
            runtime.end(&id, None).unwrap();
            Some(now)
        } else {
            None
        };
        let result = tokio::time::timeout(Duration::from_secs(9), task)
            .await
            .unwrap()
            .unwrap();
        eprintln!(
            "DESKTOP_NATIVE_FAULT {}",
            json!({"route":route,"elapsed_ms":begin.elapsed().as_secs_f64()*1000.0,"cancel_to_result_ms":cancel_at.map(|t|t.elapsed().as_secs_f64()*1000.0),"code":result.as_ref().err().map(|e|e.0)})
        );
        assert!(result.is_err());
        if let Some(time) = cancel_at {
            assert!(time.elapsed() < Duration::from_secs(2));
        }
        if route != "cancel" {
            runtime.end(&id, None).unwrap();
        }
        window.kill().await.unwrap();
    }
}
