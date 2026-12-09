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
    assert!(electron_performance(3, 4, false).await);
}

#[tokio::test]
#[ignore = "requires interactive Windows, pinned drivers and a disposable Electron executable"]
async fn windows_performance_electron_cold() {
    let mut successes = 0;
    for run in 1..=5 {
        eprintln!("DESKTOP_COLD_CONTEXT run={run}");
        // New runtime, credentials, HTTP clients, Electron process/profile and
        // driver verification cache for every sample. No extra tree warmup.
        successes += usize::from(electron_performance(1, 1, false).await);
    }
    // A conservative refusal is a measured outcome, not a reason to discard
    // the remaining cold attempts. Accepted samples still check body quality.
    eprintln!(
        "DESKTOP_RUN_SUMMARY {}",
        json!({"attempts":5,"successes":successes,"kind":"electron_cold"})
    );
}

#[tokio::test]
#[ignore = "requires interactive Windows, pinned drivers and a disposable Electron executable"]
async fn windows_performance_electron_quality_cold() {
    for run in 1..=5 {
        eprintln!("DESKTOP_COLD_CONTEXT quality run={run}");
        assert!(electron_performance(1, 1, true).await);
    }
}

#[tokio::test]
#[ignore = "requires an explicitly isolated application window and synthetic marker"]
async fn windows_external_electron_view_only() {
    let hwnd = std::env::var("MUSELINK_EXTERNAL_ELECTRON_WINDOW")
        .unwrap()
        .parse()
        .unwrap();
    let marker = std::env::var("MUSELINK_EXTERNAL_ELECTRON_MARKER").unwrap();
    let end_marker = std::env::var("MUSELINK_EXTERNAL_ELECTRON_END_MARKER").ok();
    let require_markers =
        std::env::var("MUSELINK_EXTERNAL_ELECTRON_REQUIRE_MARKERS").as_deref() == Ok("1");
    let calls: usize = std::env::var("MUSELINK_EXTERNAL_ELECTRON_CALLS")
        .unwrap_or_else(|_| "1".into())
        .parse()
        .unwrap();
    assert!((1..=5).contains(&calls));
    let screenshot = std::env::var_os("MUSELINK_EXTERNAL_ELECTRON_SCREENSHOT");
    let (_home, controller) = temporary_controller();
    let clients = LoopbackClients::start(
        &controller,
        issue(&controller.api, "Isolated external application"),
    )
    .await;
    let owner = controller
        .api
        .access()
        .unwrap()
        .authenticate_agent_readonly(Some(&format!("Bearer {}", clients.token.secret)))
        .unwrap();
    let id = choose_fixture(
        &controller.computer_use,
        &owner,
        "external-isolated",
        hwnd,
        DesktopMode::View,
        screenshot.is_some(),
    )
    .await;
    let base = format!("{SESSIONS}/{id}");
    for call in 1..=calls {
        let start = Instant::now();
        let reply = clients
            .agent(GET, &format!("{base}/observe"))
            .send()
            .await
            .unwrap();
        let status = reply.status().as_u16();
        let observed = reply.json::<Value>().await.unwrap();
        let text = observed["tree"].to_string();
        let end_seen = end_marker.as_ref().map(|marker| text.contains(marker));
        eprintln!(
            "DESKTOP_EXTERNAL {}",
            json!({"call":call,"status":status,"elapsed_ms":start.elapsed().as_secs_f64()*1000.0,
        "content_marker_seen":text.contains(&marker),"read_only":observed["read_only"],"complete":observed["complete"],
        "end_marker_seen":end_seen,"action_references_present":text.contains("reference")||text.contains("operations"),"error":observed["error"]})
        );
        assert!([200, 409, 504].contains(&status));
        assert!(!text.contains("reference") && !text.contains("operations"));
        if require_markers {
            assert_eq!(status, 200);
            assert_eq!(observed["complete"], true);
            assert!(text.contains(&marker) && end_seen != Some(false));
        }
    }
    if let Some(path) = screenshot {
        let reply = clients
            .agent(GET, &format!("{base}/screenshot"))
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), 200);
        let png = reply.bytes().await.unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        std::fs::write(path, png).unwrap();
    }
    response(
        clients.agent(POST, &format!("{base}/end")).json(&json!({})),
        200,
    )
    .await;
    clients.cleanup(&controller).await;
}

#[tokio::test]
#[ignore = "requires an isolated code editor displaying an explicitly disposable synthetic file"]
async fn windows_external_electron_editor_capabilities() {
    let hwnd = std::env::var("MUSELINK_EXTERNAL_ELECTRON_WINDOW")
        .unwrap()
        .parse()
        .unwrap();
    let field = std::env::var("MUSELINK_EXTERNAL_EDITOR_FIELD").unwrap();
    let marker = std::env::var("MUSELINK_EXTERNAL_ELECTRON_MARKER").unwrap();
    let (_home, controller) = temporary_controller();
    let clients = LoopbackClients::start(
        &controller,
        issue(&controller.api, "Isolated editor capabilities"),
    )
    .await;
    let owner = controller
        .api
        .access()
        .unwrap()
        .authenticate_agent_readonly(Some(&format!("Bearer {}", clients.token.secret)))
        .unwrap();
    let id = choose_fixture(
        &controller.computer_use,
        &owner,
        "external-editor-capabilities",
        hwnd,
        DesktopMode::Control,
        false,
    )
    .await;
    let base = format!("{SESSIONS}/{id}");
    let observed = response(clients.agent(GET, &format!("{base}/observe")), 200).await;
    fn editor<'a>(node: &'a Value, name: &str) -> Option<&'a Value> {
        if node["role"] == "textfield" && node["name"] == name {
            return Some(node);
        }
        node["children"]
            .as_array()?
            .iter()
            .find_map(|child| editor(child, name))
    }
    let before = editor(&observed["tree"], &field).expect("editor text missing");
    assert!(before["value"].as_str().unwrap().contains(&marker));
    assert!(before["reference"].is_null() && before["operations"].is_null());
    response(clients.agent(POST, &format!("{base}/actions")).json(&json!({"request_id":"unavailable-editor-write","reference":"forged-editor","operation":"set_value","value":"MUSELINK_MUST_NOT_BE_DISPATCHED"})),409).await;
    let after = response(clients.agent(GET, &format!("{base}/observe")), 200).await;
    assert_eq!(
        editor(&after["tree"], &field).unwrap()["value"],
        before["value"]
    );
    eprintln!(
        "DESKTOP_EXTERNAL_EDITOR_CAPABILITIES {}",
        json!({"body_marker_seen":true,"set_value_advertised":false,"forged_write_status":409,"value_unchanged":true})
    );
    response(
        clients.agent(POST, &format!("{base}/end")).json(&json!({})),
        200,
    )
    .await;
    response(clients.agent(GET, &format!("{base}/observe")), 409).await;
    clients.cleanup(&controller).await;
}

async fn electron_performance(rounds: usize, calls: usize, quality: bool) -> bool {
    electron_variant(rounds, calls, if quality { "rich" } else { "stock" }, 750).await
}

#[tokio::test]
#[ignore = "requires isolated native Electron windows"]
async fn windows_electron_extended_cold() {
    let variant = std::env::var("MUSELINK_ELECTRON_VARIANT").unwrap_or_else(|_| "dense".into());
    assert!(["dense", "delayed", "multi", "short"].contains(&variant.as_str()));
    for run in 1..=5 {
        eprintln!("DESKTOP_COLD_CONTEXT variant={variant} run={run}");
        assert!(electron_variant(1, 1, &variant, if variant == "short" { 200 } else { 750 }).await);
    }
}

async fn electron_variant(rounds: usize, calls: usize, variant: &str, probe_ms: u64) -> bool {
    let quality = variant != "stock";
    let cells = match variant {
        "stock" => 0,
        "dense" => 96,
        "multi" => 48,
        _ => 24,
    };
    let kind = match variant {
        "stock" => "electron".to_owned(),
        "rich" => "electron_quality".to_owned(),
        _ => format!("electron_{variant}"),
    };
    let (home, controller) = temporary_controller();
    controller.computer_use.set_initial_probe_ms(probe_ms);
    let clients =
        LoopbackClients::start(&controller, issue(&controller.api, "Performance sample")).await;
    let principal = controller
        .api
        .access()
        .unwrap()
        .authenticate_agent_readonly(Some(&format!("Bearer {}", clients.token.secret)))
        .unwrap();
    let sample_path = home.path().join("main.cjs");
    std::fs::write(
        home.path().join("config.json"),
        json!({
            "cells":cells,"delay_ms":if variant=="delayed" {900} else {0},"multi":variant=="multi"
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(&sample_path, r#"
const {app, BrowserWindow} = require('electron');
const fs = require('node:fs'); const path = require('node:path');
const config = JSON.parse(fs.readFileSync(path.join(__dirname,'config.json'),'utf8'));
app.setPath('userData', path.join(__dirname, 'profile'));
app.commandLine.appendSwitch('disable-background-networking');
let windows = [];
app.whenReady().then(async () => {
  const labels = ['Submit fixture', 'Cover only marker'];
  if(config.multi) labels.push('Second cover marker');
  for (const label of labels) {
    const quality = config.cells > 0 && label === 'Submit fixture';
    const w = new BrowserWindow({title:'MuseLink Performance QA', show:false, width:quality?720:460, height:quality?580:300,
      x:label==='Submit fixture'?40:540,y:100,
      webPreferences:{contextIsolation:true,sandbox:true,nodeIntegration:false}});
    windows.push(w);
    const page = path.join(__dirname, windows.length+'.html');
    let content = '<button>'+label+'</button><p>Completed: 0</p>';
    if (quality) {
      content += '<main style="display:grid;grid-template-columns:repeat(4,1fr);gap:4px">';
      for (let i=0;i<config.cells;i++) content += '<section><div><button>Quality action '+i+'</button><p>Quality row '+i+'</p></div></section>';
      content += '</main><p>Content quality final marker</p>';
    }
    fs.writeFileSync(page, '<title>MuseLink Performance QA</title>'+(quality&&config.delay_ms ? '<p>Loading fixture</p>' : content));
    await w.loadFile(page);
    w.showInactive();
    if(quality&&config.delay_ms) await w.webContents.executeJavaScript('new Promise(resolve=>setTimeout(()=>{document.body.innerHTML='+JSON.stringify(content)+';resolve()},'+config.delay_ms+'))');
  }
  fs.writeFileSync(path.join(__dirname,'state.json'), JSON.stringify({
    handle:windows[0].getNativeWindowHandle().readUInt32LE(0),
    cover:windows[1].getNativeWindowHandle().readUInt32LE(0),
    cover2:windows[2] ? windows[2].getNativeWindowHandle().readUInt32LE(0) : 0}));
});
"#).unwrap();
    let mut command =
        tokio::process::Command::new(std::env::var_os("MUSELINK_DESKTOP_ELECTRON").unwrap());
    command.arg(sample_path);
    if quality {
        command.arg("--quality");
    }
    let launch_begin = Instant::now();
    let mut worker = command
        .current_dir(home.path())
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let state_path = home.path().join("state.json");
    let ready = wait_fixture(&state_path, |s| s["handle"].is_u64()).await;
    sample(
        &kind,
        0,
        0,
        "process_start_to_app_ready",
        launch_begin,
        json!({"variant":variant,"cells":cells}),
    );
    assert_ne!(ready["handle"], ready["cover"]);
    if variant == "multi" {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
        let mut pids = Vec::new();
        for key in ["handle", "cover", "cover2"] {
            let mut pid = 0;
            assert_ne!(
                unsafe {
                    GetWindowThreadProcessId(ready[key].as_u64().unwrap() as usize as _, &mut pid)
                },
                0
            );
            pids.push(pid);
        }
        assert!(pids.iter().all(|pid| *pid == pids[0]));
    }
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
        sample(&kind, round, 0, "select_and_approve", begin, Value::Null);
        let base = format!("{SESSIONS}/{id}");
        for call in 1..=calls {
            eprintln!("DESKTOP_CONTEXT electron round={round} call={call}");
            let begin = Instant::now();
            let reply = clients
                .agent(GET, &format!("{base}/observe"))
                .send()
                .await
                .unwrap();
            let status = reply.status().as_u16();
            let observed = reply.json::<Value>().await.unwrap();
            sample(
                &kind,
                round,
                call,
                "observe",
                begin,
                json!({
                    "source": observed["observation_source"], "read_only": observed["read_only"], "success": status==200,
                    "status":status,"error":observed["error"],"variant":variant,
                    "process_start_to_observation_ms":launch_begin.elapsed().as_secs_f64()*1000.0
                }),
            );
            if status != 200 {
                worker.kill().await.unwrap();
                clients.cleanup(&controller).await;
                assert!(
                    [409, 504].contains(&status)
                        && matches!(
                            observed["error"].as_str(),
                            Some("window_observation_incomplete" | "window_observation_timeout")
                        ),
                    "{observed}"
                );
                return false;
            }
            assert_eq!(observed["complete"], true, "{observed}");
            let text = observed["tree"].to_string();
            assert!(
                text.contains("Submit fixture")
                    && !text.contains("Cover only marker")
                    && !text.contains("Second cover marker"),
                "{text}"
            );
            if observed["read_only"] == true {
                assert!(!text.contains("reference") && !text.contains("operations"));
            }
            if quality {
                for index in 0..cells {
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
                        "variant":variant,"buttons_present":cells,"rows_present":cells,"final_marker_present":true,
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
    true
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
