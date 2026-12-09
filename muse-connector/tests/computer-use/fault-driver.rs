//! Disposable protocol fault fixture, never bundled or selected in production.
use std::io::{self, BufRead, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;

fn main() {
    let exe = std::env::current_exe().unwrap();
    let root = exe.parent().unwrap();
    let args: Vec<_> = std::env::args().collect();
    let spawn = |role: &str| {
        Command::new(&exe)
            .arg(role)
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .spawn()
            .unwrap()
    };
    if args.iter().any(|s| s == "--grandchild") {
        std::fs::write(root.join("grandchild.pid"), std::process::id().to_string()).unwrap();
        std::thread::sleep(Duration::from_secs(120));
        return;
    }
    if args.iter().any(|s| s == "--child") {
        let _grandchild = spawn("--grandchild");
        std::fs::write(root.join("child.pid"), std::process::id().to_string()).unwrap();
        std::thread::sleep(Duration::from_secs(120));
        return;
    }
    let _child = spawn("--child");
    while !root.join("go").exists() {
        std::thread::sleep(Duration::from_millis(5));
    }
    let mode = std::fs::read_to_string(root.join("mode")).unwrap();
    let mut reads = 0;
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        if line.contains("\"initialize\"") {
            std::fs::write(root.join("initialized"), "").unwrap();
            if mode == "init" {
                std::thread::sleep(Duration::from_secs(120));
            }
            println!(
                "{{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{{\"protocolVersion\":\"2025-03-26\"}}}}"
            );
            io::stdout().flush().unwrap();
        } else if line.contains("tools/call") {
            reads += 1;
            std::fs::write(root.join("reading"), "").unwrap();
            std::fs::write(root.join("read-count"), reads.to_string()).unwrap();
            match mode.as_str() {
                "read" | "cancel" => std::thread::sleep(Duration::from_secs(120)),
                "eof" => return,
                "incomplete" => {
                    println!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{{\"structuredContent\":{{\"elements_complete\":false,\"truncated\":true}}}}}}"
                    );
                    io::stdout().flush().unwrap();
                }
                "web-shell" | "web-shell-only" => {
                    let id = if reads == 1 { 2 } else { 3 };
                    let web = mode == "web-shell" && reads == 2;
                    println!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"structuredContent\":{{\"pid\":1,\"window_id\":0,\"window_title\":\"Desktop test fixture\",\"elements_complete\":true,\"truncated\":false,\"elements\":[{{\"role\":\"Text\",\"label\":\"Ready web content\",\"in_web_content\":{web}}}],\"observations\":[{{\"role\":\"Window\",\"label\":\"Desktop test fixture\",\"depth\":0}}]}}}}}}"
                    );
                    io::stdout().flush().unwrap();
                }
                _ => panic!("unknown fault mode"),
            }
        }
    }
}
