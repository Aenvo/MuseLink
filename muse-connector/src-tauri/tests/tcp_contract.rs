//! 真正监听临时端口验证 HTTP 契约，不加载 ~/.muse-bridge。
use muse_connector_lib::core::{
    api::{self, ApiOptions, ApiState, BridgePaths},
    config::{BridgeConfig, DEFAULT_EXEC_CONCURRENCY_LIMIT},
    token,
};
use serde_json::{Value, json};
use std::path::PathBuf;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let base = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        if let Ok(target) = std::fs::canonicalize(&self.0) {
            assert!(target.starts_with(base));
            let _ = std::fs::remove_dir_all(target);
        }
    }
}
async fn request(port: u16, method: &str, uri: &str, auth: bool, body: &str) -> (u16, Value) {
    let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let auth = if auth {
        "Authorization: Bearer disposable-integration-token\r\n"
    } else {
        ""
    };
    let data = format!(
        "{method} {uri} HTTP/1.1\r\nHost: localhost\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    tcp.write_all(data.as_bytes()).await.unwrap();
    let mut output = Vec::new();
    tcp.read_to_end(&mut output).await.unwrap();
    let response = String::from_utf8(output).unwrap();
    let (headers, body) = response.split_once("\r\n\r\n").unwrap();
    let code = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
    (code, serde_json::from_str(body).unwrap())
}
#[tokio::test]
async fn real_http_preserves_encoding_and_audits_wrong_methods() {
    let fixture = Fixture(std::env::temp_dir().join(format!("muse-tcp-{}", token::generate())));
    let root = fixture.0.join("root");
    std::fs::create_dir_all(&root).unwrap();
    let cfg = BridgeConfig {
        port: 0,
        exec_concurrency_limit: DEFAULT_EXEC_CONCURRENCY_LIMIT,
        exec_memory_limit_mb: None,
        read_only: false,
        roots: [("r".into(), root.clone())].into(),
    };
    let paths = BridgePaths {
        config: fixture.0.join("config.json"),
        token: fixture.0.join("token"),
        audit: fixture.0.join("audit.log"),
    };
    let (state, _) = ApiState::new(
        cfg,
        "disposable-integration-token".into(),
        paths,
        ApiOptions::default(),
    );
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let (shutdown, rx) = tokio::sync::watch::channel(false);
    let api = state.clone();
    let task = tokio::spawn(async move { api::serve_listener(api, listener, rx).await });
    // 默认关闭旧版 /api：即使携带旧令牌也返回 404，不计入文件活动统计。
    assert_eq!(request(port, "GET", "/api/health", true, "").await.0, 404);
    assert_eq!(state.stats_snapshot()["file_activity"]["total"], 0);
    // 显式开启旧版 /api 后，恢复完整 v0.3 HTTP 契约。
    state.set_legacy_api_enabled(true);
    let write =
        json!({"root":"r","path":"中文 a.txt","content":"你好，Muse\nsecond line"}).to_string();
    assert_eq!(
        request(port, "POST", "/api/write", true, &write).await.0,
        200
    );
    let missing = json!({"root":"r","path":"中文 a.txt"}).to_string();
    assert_eq!(
        request(port, "POST", "/api/write", true, &missing).await.0,
        400
    );
    let (code, read) = request(
        port,
        "GET",
        "/api/read?root=&root=r&path=%E4%B8%AD%E6%96%87+a.txt",
        true,
        "",
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(read["content"], "你好，Muse\nsecond line");
    assert_eq!(request(port, "POST", "/api/health", false, "").await.0, 401);
    assert_eq!(request(port, "POST", "/api/health", true, "").await.0, 404);
    assert_eq!(state.audit().recent(None, 20).entries.len(), 6);
    shutdown.send(true).unwrap();
    task.await.unwrap().unwrap();
}

async fn raw_request(port: u16, method: &str, uri: &str) -> (u16, String, String) {
    let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let data = format!("{method} {uri} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    tcp.write_all(data.as_bytes()).await.unwrap();
    let mut output = Vec::new();
    tcp.read_to_end(&mut output).await.unwrap();
    let response = String::from_utf8(output).unwrap();
    let (headers, body) = response.split_once("\r\n\r\n").unwrap();
    let code = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
    (code, headers.to_owned(), body.to_owned())
}

#[tokio::test]
async fn root_status_answers_get_and_head_over_tcp_without_opening_legacy_surface() {
    let fixture =
        Fixture(std::env::temp_dir().join(format!("muse-tcp-root-{}", token::generate())));
    let root = fixture.0.join("root");
    std::fs::create_dir_all(&root).unwrap();
    let cfg = BridgeConfig {
        port: 0,
        exec_concurrency_limit: DEFAULT_EXEC_CONCURRENCY_LIMIT,
        exec_memory_limit_mb: None,
        read_only: false,
        roots: [("r".into(), root.clone())].into(),
    };
    let paths = BridgePaths {
        config: fixture.0.join("config.json"),
        token: fixture.0.join("token"),
        audit: fixture.0.join("audit.log"),
    };
    let (state, _) = ApiState::new(
        cfg,
        "disposable-integration-token".into(),
        paths,
        ApiOptions::default(),
    );
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let (shutdown, rx) = tokio::sync::watch::channel(false);
    let api = state.clone();
    let task = tokio::spawn(async move { api::serve_listener(api, listener, rx).await });

    // 默认模式下（旧版 /api 关闭），GET / 与 HEAD / 均返回 200 极简状态，且带 Cache-Control: no-store。
    let (get_code, get_headers, get_body) = raw_request(port, "GET", "/").await;
    assert_eq!(get_code, 200);
    assert!(
        get_headers
            .to_ascii_lowercase()
            .contains("cache-control: no-store")
    );
    let parsed: Value = serde_json::from_str(&get_body).unwrap();
    assert_eq!(parsed, json!({"ok": true}));

    let (head_code, head_headers, head_body) = raw_request(port, "HEAD", "/").await;
    assert_eq!(head_code, 200);
    assert!(
        head_headers
            .to_ascii_lowercase()
            .contains("cache-control: no-store")
    );
    assert!(head_body.is_empty());

    // 其他未定义路径、POST / 与旧版 /api 仍保持 404，/agent/v1 仍要求独立鉴权返回 401。
    assert_eq!(raw_request(port, "POST", "/").await.0, 404);
    assert_eq!(raw_request(port, "GET", "/unknown").await.0, 404);
    assert_eq!(raw_request(port, "GET", "/api/health").await.0, 404);
    assert_eq!(
        raw_request(port, "GET", "/agent/v1/connection").await.0,
        401
    );

    shutdown.send(true).unwrap();
    task.await.unwrap().unwrap();
}
