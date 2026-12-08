//! Disposable native samples through the real loopback API. Run serially.
use super::*;
use crate::core::desktop_runtime::{DesktopMode, choose_fixture, launch_fixture, wait_fixture};

fn sample(kind: &str, round: usize, call: usize, phase: &str, start: Instant, extra: Value) {
    eprintln!(
        "DESKTOP_SAMPLE {}",
        json!({
            "kind": kind, "round": round, "call": call, "phase": phase,
            "elapsed_ms": start.elapsed().as_secs_f64() * 1000.0,
            "human_wait_ms": 0, "poll_interval_ms": 0, "result": extra
        })
    );
}

#[tokio::test]
async fn desktop_status_wait_is_bounded_and_wakes_on_end_and_revocation() {
    let (_home, controller) = temporary_controller();
    let state = &controller.api;
    let runtime = &controller.computer_use;
    let fixture = DesktopFixture::install(runtime);
    let token = issue(state, "Waiting Muse");
    let other = issue(state, "Other Muse");
    runtime.set_online(true);
    let (id, _) = seed(state, &token, runtime, &fixture, false);
    let base = format!("{SESSIONS}/{id}");
    let begin = Instant::now();
    let pending = body(
        muse(state, &token, &format!("{base}?wait_ms=80"), None).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(pending["status"], "awaiting_approval");
    assert!(
        begin.elapsed() >= Duration::from_millis(60) && begin.elapsed() < Duration::from_secs(2)
    );
    body(
        muse(state, &other, &format!("{base}?wait_ms=25000"), None).await,
        StatusCode::NOT_FOUND,
    )
    .await;
    let wait = tokio::spawn({
        let state = state.clone();
        let token = token.clone();
        let path = format!("{base}?wait_ms=25000");
        async move { muse(&state, &token, &path, None).await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    runtime.end(&id, None).unwrap();
    assert_eq!(
        body(
            tokio::time::timeout(Duration::from_secs(2), wait)
                .await
                .unwrap()
                .unwrap(),
            StatusCode::OK
        )
        .await["status"],
        "denied"
    );
    let (id, _) = seed(state, &token, runtime, &fixture, false);
    let wait = tokio::spawn({
        let state = state.clone();
        let token = token.clone();
        let path = format!("{SESSIONS}/{id}?wait_ms=25000");
        async move { muse(&state, &token, &path, None).await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    let browser = RemoteBrowser::pair(state).await;
    browser.disable(state, &token).await;
    body(
        tokio::time::timeout(Duration::from_secs(2), wait)
            .await
            .unwrap()
            .unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    controller.shutdown().await;
}

#[tokio::test]
async fn desktop_action_wait_compared_with_three_second_polling() {
    let (_home, controller) = temporary_controller();
    let runtime = &controller.computer_use;
    let fixture = DesktopFixture::install(runtime);
    let clients =
        LoopbackClients::start(&controller, issue(&controller.api, "Wait comparison")).await;
    for round in 1..=3 {
        for long_wait in [false, true] {
            let (id, _) = seed(&controller.api, &clients.token, runtime, &fixture, true);
            let base = format!("{SESSIONS}/{id}");
            let tree = response(clients.agent(GET, &format!("{base}/observe")), 200).await;
            let proposed = response(
                clients
                    .agent(POST, &format!("{base}/actions"))
                    .json(&click("wait", tree["tree"]["reference"].as_str().unwrap())),
                202,
            )
            .await;
            let approval = proposed["approval_id"].as_str().unwrap();
            let route = format!("{base}/actions/{approval}");
            let req = clients.agent(
                GET,
                &format!("{route}?wait_ms={}", if long_wait { 25000 } else { 0 }),
            );
            let second = clients.agent(GET, &route);
            let begin = Instant::now();
            let waiter = tokio::spawn(async move {
                let result = response(req, if long_wait { 200 } else { 202 }).await;
                if long_wait {
                    (result, Instant::now())
                } else {
                    assert_eq!(result["status"], "awaiting_approval");
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    (response(second, 200).await, Instant::now())
                }
            });
            // Controlled stand-in for a human decision; reported separately.
            tokio::time::sleep(Duration::from_millis(100)).await;
            let decision_at = Instant::now();
            response(clients.decision(approval, "deny"), 200).await;
            let (result, detected_at) = tokio::time::timeout(Duration::from_secs(5), waiter)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(result["status"], "denied");
            eprintln!(
                "DESKTOP_POLL {}",
                json!({"round":round,"long_wait":long_wait,
                "poll_interval_ms":if long_wait {0} else {3000},
                "simulated_human_ms":decision_at.duration_since(begin).as_secs_f64()*1000.0,
                "decision_to_result_ms":detected_at.duration_since(decision_at).as_secs_f64()*1000.0,
                "total_ms":detected_at.duration_since(begin).as_secs_f64()*1000.0})
            );
            response(
                clients.agent(POST, &format!("{base}/end")).json(&json!({})),
                200,
            )
            .await;
        }
    }
    assert_eq!(fixture.clicks(), 0);
    clients.cleanup(&controller).await;
}

#[tokio::test]
#[ignore = "requires interactive Windows, pinned drivers and a disposable Electron executable"]
async fn windows_performance_electron() {
    electron_performance(3, 4, false).await;
}

#[tokio::test]
#[ignore = "requires interactive Windows, pinned drivers and a disposable Electron executable"]
async fn windows_performance_electron_cold() {
    for run in 1..=5 {
        eprintln!("DESKTOP_COLD_CONTEXT run={run}");
        // New runtime, credentials, HTTP clients, Electron process/profile and
        // driver verification cache for every sample. No extra tree warmup.
        electron_performance(1, 1, false).await;
    }
}

#[tokio::test]
#[ignore = "requires interactive Windows, pinned drivers and a disposable Electron executable"]
async fn windows_performance_electron_quality_cold() {
    for run in 1..=5 {
        eprintln!("DESKTOP_COLD_CONTEXT quality run={run}");
        electron_performance(1, 1, true).await;
    }
}

async fn electron_performance(rounds: usize, calls: usize, quality: bool) {
    let (home, controller) = temporary_controller();
    let clients =
        LoopbackClients::start(&controller, issue(&controller.api, "Performance sample")).await;
    let principal = controller
        .api
        .access()
        .unwrap()
        .authenticate_agent_readonly(Some(&format!("Bearer {}", clients.token.secret)))
        .unwrap();
    let sample_path = home.path().join("main.cjs");
    std::fs::write(&sample_path, r#"
const {app, BrowserWindow} = require('electron');
const fs = require('node:fs'); const path = require('node:path');
app.setPath('userData', path.join(__dirname, 'profile'));
app.commandLine.appendSwitch('disable-background-networking');
let windows = [];
app.whenReady().then(async () => {
  for (const label of ['Submit fixture', 'Cover only marker']) {
    const quality = process.argv.includes('--quality') && label === 'Submit fixture';
    const w = new BrowserWindow({title:'MuseLink Performance QA', show:false, width:quality?720:460, height:quality?580:300,
      x:label==='Submit fixture'?40:540,y:100,
      webPreferences:{contextIsolation:true,sandbox:true,nodeIntegration:false}});
    windows.push(w);
    const page = path.join(__dirname, windows.length+'.html');
    let content = '<button>'+label+'</button><p>Completed: 0</p>';
    if (quality) {
      content += '<main style="display:grid;grid-template-columns:repeat(4,1fr);gap:4px">';
      for (let i=0;i<24;i++) content += '<section><div><button>Quality action '+i+'</button><p>Quality row '+i+'</p></div></section>';
      content += '</main><p>Content quality final marker</p>';
    }
    fs.writeFileSync(page, '<title>MuseLink Performance QA</title>'+content);
    await w.loadFile(page);
    w.showInactive();
  }
  fs.writeFileSync(path.join(__dirname,'state.json'), JSON.stringify({
    handle:windows[0].getNativeWindowHandle().readUInt32LE(0),
    cover:windows[1].getNativeWindowHandle().readUInt32LE(0)}));
});
"#).unwrap();
    let mut command =
        tokio::process::Command::new(std::env::var_os("MUSELINK_DESKTOP_ELECTRON").unwrap());
    command.arg(sample_path);
    if quality {
        command.arg("--quality");
    }
    let mut worker = command
        .current_dir(home.path())
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let state_path = home.path().join("state.json");
    let ready = wait_fixture(&state_path, |s| s["handle"].is_u64()).await;
    assert_ne!(ready["handle"], ready["cover"]);
    for round in 1..=rounds {
        let begin = Instant::now();
        let id = choose_fixture(
            &controller.computer_use,
            &principal,
            &format!("electron-{round}"),
            ready["handle"].as_u64().unwrap(),
            DesktopMode::Control,
            false,
        )
        .await;
        sample(
            "electron",
            round,
            0,
            "select_and_approve",
            begin,
            Value::Null,
        );
        let base = format!("{SESSIONS}/{id}");
        for call in 1..=calls {
            eprintln!("DESKTOP_CONTEXT electron round={round} call={call}");
            let begin = Instant::now();
            let observed = response(clients.agent(GET, &format!("{base}/observe")), 200).await;
            sample(
                if quality {
                    "electron_quality"
                } else {
                    "electron"
                },
                round,
                call,
                "observe",
                begin,
                json!({
                    "source": observed["observation_source"], "read_only": observed["read_only"], "success": true
                }),
            );
            if !quality {
                assert_eq!(observed["read_only"], true, "{observed}");
            }
            let text = observed["tree"].to_string();
            assert!(
                text.contains("Submit fixture") && !text.contains("Cover only marker"),
                "{text}"
            );
            if observed["read_only"] == true {
                assert!(!text.contains("reference") && !text.contains("operations"));
            }
            if quality {
                for index in 0..24 {
                    assert!(
                        text.contains(&format!("Quality action {index}\"")),
                        "{text}"
                    );
                    assert!(text.contains(&format!("Quality row {index}\"")), "{text}");
                }
                assert!(text.contains("Content quality final marker"), "{text}");
                eprintln!(
                    "DESKTOP_QUALITY {}",
                    json!({
                        "buttons_present":24,"rows_present":24,"final_marker_present":true,
                        "cover_marker_present":false,"read_only":observed["read_only"],
                        "complete":observed["complete"],"tree":observed["tree"]
                    })
                );
            }
            response(
                clients
                    .agent(POST, &format!("{base}/actions"))
                    .json(&click(&format!("forged-{call}"), "forged")),
                409,
            )
            .await;
        }
        response(
            clients.agent(POST, &format!("{base}/end")).json(&json!({})),
            200,
        )
        .await;
        response(clients.agent(GET, &format!("{base}/observe")), 409).await;
    }
    worker.kill().await.unwrap();
    clients.cleanup(&controller).await;
}

#[tokio::test]
#[ignore = "requires interactive Windows, pinned drivers and a disposable WPF fixture"]
async fn windows_performance_wpf() {
    let (home, controller) = temporary_controller();
    let clients =
        LoopbackClients::start(&controller, issue(&controller.api, "Performance sample")).await;
    let principal = controller
        .api
        .access()
        .unwrap()
        .authenticate_agent_readonly(Some(&format!("Bearer {}", clients.token.secret)))
        .unwrap();
    for round in 1..=3 {
        let path = home.path().join(format!("wpf-{round}.json"));
        let mut worker = launch_fixture(&path, "owned");
        let ready = wait_fixture(&path, |s| s["generation"] == 1).await;
        let hwnd = ready["target"]["handle"].as_u64().unwrap();
        let cover = ready["cover"]["handle"].as_u64().unwrap();
        let begin = Instant::now();
        let id = choose_fixture(
            &controller.computer_use,
            &principal,
            &format!("wpf-{round}"),
            hwnd,
            DesktopMode::Control,
            false,
        )
        .await;
        sample("wpf", round, 0, "select_and_approve", begin, Value::Null);
        let base = format!("{SESSIONS}/{id}");
        let mut observed = Value::Null;
        let mut old_reference = String::new();
        for call in 1..=4 {
            eprintln!("DESKTOP_CONTEXT wpf round={round} call={call}");
            let begin = Instant::now();
            observed = response(clients.agent(GET, &format!("{base}/observe")), 200).await;
            sample(
                "wpf",
                round,
                call,
                "observe",
                begin,
                json!({"success": true}),
            );
            assert_ne!(observed["read_only"], true);
            if !old_reference.is_empty() {
                response(
                    clients
                        .agent(POST, &format!("{base}/actions"))
                        .json(&click(&format!("stale-{call}"), &old_reference)),
                    409,
                )
                .await;
            }
            old_reference = named_control(&observed["tree"], "Export fixture")
                .unwrap()
                .to_owned();
        }
        let mut request = click(
            "export",
            named_control(&observed["tree"], "Export fixture").unwrap(),
        );
        request["expected_text"] = json!("Exported: 1");
        let proposed = response(
            clients
                .agent(POST, &format!("{base}/actions"))
                .json(&request),
            202,
        )
        .await;
        let approval = proposed["approval_id"].as_str().unwrap();
        let begin = Instant::now();
        response(clients.decision(approval, "allow_once"), 200).await;
        sample("wpf", round, 0, "approval_api", begin, Value::Null);
        let begin = Instant::now();
        let receipt = response(
            clients
                .agent(POST, &format!("{base}/actions/{approval}/execute"))
                .json(&json!({})),
            200,
        )
        .await;
        sample(
            "wpf",
            round,
            0,
            "execute_and_readback",
            begin,
            json!({
                "delivery": receipt["disposition"]["delivery"], "verification": receipt["verification"]
            }),
        );
        assert_eq!(
            receipt["verification"], "expected_text_observed",
            "{receipt}"
        );
        let replay = response(
            clients
                .agent(POST, &format!("{base}/actions/{approval}/execute"))
                .json(&json!({})),
            200,
        )
        .await;
        assert_eq!(replay["disposition"], receipt["disposition"]);
        let exported = path.with_extension(format!("json.{hwnd}.export"));
        assert_eq!(
            std::fs::read_to_string(exported).unwrap().lines().count(),
            1
        );
        assert!(!path.with_extension(format!("json.{cover}.export")).exists());
        response(
            clients.agent(POST, &format!("{base}/end")).json(&json!({})),
            200,
        )
        .await;
        response(clients.agent(GET, &format!("{base}/observe")), 409).await;
        worker.kill().await.unwrap();
    }
    clients.cleanup(&controller).await;
}
