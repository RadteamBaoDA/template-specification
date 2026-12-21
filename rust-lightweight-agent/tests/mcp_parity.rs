use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rust_lightweight_agent::agent::types::{AgentToolResult, Block};
use rust_lightweight_agent::mcp_stdio::{ClientCtx, StdioRpc};
use serde_json::{Value, json};
use tokio::io::{
    AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf, split,
};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

type ServerRead = BufReader<ReadHalf<DuplexStream>>;
type ServerWrite = WriteHalf<DuplexStream>;

fn fake() -> (StdioRpc, ServerRead, ServerWrite, ClientCtx) {
    let (c, s) = tokio::io::duplex(64 * 1024);
    let (cr, cw) = split(c);
    let (sr, sw) = split(s);
    let (notif_tx, _) = broadcast::channel(16);
    let ctx = ClientCtx {
        server: "fake".into(),
        root_uri: "file:///work".into(),
        notif_tx,
        tools_changed: Arc::new(AtomicBool::new(false)),
    };
    (
        StdioRpc::from_io(cr, cw, ctx.clone()),
        BufReader::new(sr),
        sw,
        ctx,
    )
}

async fn read_json(r: &mut ServerRead) -> Value {
    let mut line = String::new();
    r.read_line(&mut line).await.unwrap();
    serde_json::from_str(line.trim()).unwrap()
}

async fn send(w: &mut ServerWrite, v: Value) {
    w.write_all(format!("{v}\n").as_bytes()).await.unwrap();
}

const T: Duration = Duration::from_secs(5);

#[tokio::test]
async fn stdio_concurrent_requests_dispatch_by_id() {
    let (rpc, mut sr, mut sw, _) = fake();
    let server = tokio::spawn(async move {
        let a = read_json(&mut sr).await;
        let b = read_json(&mut sr).await;
        for r in [&b, &a] {
            send(
                &mut sw,
                json!({"jsonrpc":"2.0","id":r["id"],"result":{"m":r["method"]}}),
            )
            .await;
        }
    });
    let cancel = CancellationToken::new();
    let (x, y) = tokio::join!(
        rpc.request("one", json!({}), T, &cancel),
        rpc.request("two", json!({}), T, &cancel)
    );
    assert_eq!(x.unwrap()["m"], "one");
    assert_eq!(y.unwrap()["m"], "two");
    server.await.unwrap();
}

#[tokio::test]
async fn stdio_answers_ping_and_roots_list() {
    let (_rpc, mut sr, mut sw, _) = fake();
    send(&mut sw, json!({"jsonrpc":"2.0","id":7,"method":"ping"})).await;
    send(
        &mut sw,
        json!({"jsonrpc":"2.0","id":8,"method":"roots/list"}),
    )
    .await;
    send(&mut sw, json!({"jsonrpc":"2.0","id":9,"method":"nope"})).await;
    let p = read_json(&mut sr).await;
    assert_eq!(
        (p["id"].clone(), p["result"].clone()),
        (json!(7), json!({}))
    );
    let r = read_json(&mut sr).await;
    assert_eq!(r["result"]["roots"][0]["uri"], "file:///work");
    assert_eq!(r["result"]["roots"][0]["name"], "workspace");
    let n = read_json(&mut sr).await;
    assert_eq!(n["error"]["code"], -32601);
}

#[tokio::test]
async fn stdio_request_timeout_sends_cancelled() {
    let (rpc, mut sr, _sw, _) = fake();
    let err = rpc
        .request(
            "slow",
            json!({}),
            Duration::from_millis(50),
            &CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(err, "MCP request slow to fake timed out after 50 ms");
    let req = read_json(&mut sr).await;
    let note = read_json(&mut sr).await;
    assert_eq!(note["method"], "notifications/cancelled");
    assert_eq!(note["params"]["requestId"], req["id"]);
    assert_eq!(note["params"]["reason"], "timeout");

    // abort path
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        c2.cancel();
    });
    let err = rpc
        .request("slow", json!({}), T, &cancel)
        .await
        .unwrap_err();
    assert_eq!(err, "Operation aborted");
    let _ = read_json(&mut sr).await;
    assert_eq!(read_json(&mut sr).await["params"]["reason"], "aborted");
}

#[tokio::test]
async fn stdio_dropped_request_sends_cancelled_aborted() {
    let (rpc, mut sr, _sw, _) = fake();
    {
        let never = CancellationToken::new();
        let fut = rpc.request("slow", json!({}), T, &never);
        let _ = tokio::time::timeout(Duration::from_millis(50), fut).await;
    }
    let req = read_json(&mut sr).await;
    let note = read_json(&mut sr).await;
    assert_eq!(note["method"], "notifications/cancelled");
    assert_eq!(note["params"]["requestId"], req["id"]);
    assert_eq!(note["params"]["reason"], "aborted");
}

#[tokio::test]
async fn stdio_server_exit_fails_pending_fast() {
    let (rpc, mut sr, sw, _) = fake();
    let server = tokio::spawn(async move {
        let _ = read_json(&mut sr).await;
        drop(sr);
        drop(sw);
    });
    let t0 = Instant::now();
    let err = rpc
        .request(
            "x",
            json!({}),
            Duration::from_secs(30),
            &CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert!(
        t0.elapsed() < Duration::from_millis(100),
        "{:?}",
        t0.elapsed()
    );
    assert!(
        err.contains("MCP server fake closed the connection"),
        "{err}"
    );
    server.await.unwrap();
    let t1 = Instant::now();
    assert!(rpc.is_closed());
    let err2 = rpc
        .request(
            "y",
            json!({}),
            Duration::from_secs(30),
            &CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert!(t1.elapsed() < Duration::from_millis(100));
    assert_eq!(err, err2);
}

#[tokio::test]
async fn stdio_skips_non_json_lines() {
    let (rpc, mut sr, mut sw, _) = fake();
    let server = tokio::spawn(async move {
        let r = read_json(&mut sr).await;
        sw.write_all(b"hello banner\n\n{broken\n").await.unwrap();
        send(
            &mut sw,
            json!({"jsonrpc":"2.0","id":r["id"],"result":{"ok":true}}),
        )
        .await;
    });
    let v = rpc
        .request("x", json!({}), T, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(rpc.diagnostics().len(), 2);
    server.await.unwrap();
}

#[tokio::test]
async fn stdio_tools_list_changed_sets_flag() {
    let (rpc, mut sr, mut sw, ctx) = fake();
    let mut sub = ctx.notif_tx.subscribe();
    let server = tokio::spawn(async move {
        let r = read_json(&mut sr).await;
        send(
            &mut sw,
            json!({"jsonrpc":"2.0","method":"notifications/tools/list_changed"}),
        )
        .await;
        send(
            &mut sw,
            json!({"jsonrpc":"2.0","method":"notifications/message","params":{"a":1}}),
        )
        .await;
        send(&mut sw, json!({"jsonrpc":"2.0","id":r["id"],"result":{}})).await;
    });
    rpc.request("x", json!({}), T, &CancellationToken::new())
        .await
        .unwrap();
    assert!(ctx.tools_changed.load(Ordering::SeqCst));
    let n = sub.recv().await.unwrap();
    assert_eq!(
        (n.server.as_str(), n.method.as_str()),
        ("fake", "notifications/message")
    );
    server.await.unwrap();
}

// ---- lifecycle: concurrent bounded connect, config shapes ----

use rust_lightweight_agent::mcp_client::{
    McpManager, McpServerConfig, McpTransportConfig, map_call_result, parse_mcp_servers_str,
};
use std::collections::BTreeMap;
use tokio::net::TcpListener;

/// Minimal HTTP MCP server. `delay` before answering `initialize`; `None` = never answer.
async fn http_mcp(delay: Option<Duration>) -> String {
    http_mcp_tools(delay, json!([])).await
}

async fn http_mcp_tools(delay: Option<Duration>, tools: Value) -> String {
    http_mcp_full(delay, tools, json!({}), None).await
}

/// `init` is the initialize result; `hang_on` never answers that method.
async fn http_mcp_full(
    delay: Option<Duration>,
    tools: Value,
    init: Value,
    hang_on: Option<&'static str>,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let tools = tools.clone();
            let init = init.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(&mut sock);
                let mut len = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; len];
                let _ = tokio::io::AsyncReadExt::read_exact(&mut reader, &mut body).await;
                let req: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                let method = req["method"].as_str().unwrap_or("");
                if method == "initialize" {
                    match delay {
                        Some(d) => tokio::time::sleep(d).await,
                        None => std::future::pending::<()>().await,
                    }
                }
                if hang_on == Some(method) {
                    std::future::pending::<()>().await;
                }
                let result = match method {
                    "initialize" => init,
                    "tools/list" => json!({"tools": tools}),
                    _ => json!({}),
                };
                let resp = json!({"jsonrpc":"2.0","id":req["id"],"result":result}).to_string();
                let _ = sock
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                            resp.len()
                        )
                        .as_bytes(),
                    )
                    .await;
                let _ = sock.shutdown().await;
            });
        }
    });
    format!("http://{addr}/mcp")
}

fn http_cfg(name: &str, url: String, timeout: Option<u64>) -> McpServerConfig {
    McpServerConfig {
        name: name.into(),
        transport: McpTransportConfig::Http {
            url,
            headers: BTreeMap::new(),
        },
        instructions: None,
        defer_tools: false,
        active_tools: Vec::new(),
        sse_url: None,
        enable_sse_push: false,
        timeout,
        enabled: true,
        cwd: None,
    }
}

#[tokio::test]
async fn connect_is_concurrent_and_bounded() {
    let slow = Some(Duration::from_millis(1500));
    let cfgs = vec![
        http_cfg("a", http_mcp(slow).await, None),
        http_cfg("b", http_mcp(slow).await, None),
        http_cfg("hang", http_mcp(None).await, Some(500)),
    ];
    let start = Instant::now();
    let mgr = McpManager::connect(&std::env::temp_dir(), &cfgs, Vec::new(), &[]).await;
    assert!(
        start.elapsed() < Duration::from_millis(2500),
        "{:?}",
        start.elapsed()
    );
    let st = mgr.server_statuses();
    assert_eq!(st[0].status, "connected");
    assert_eq!(st[1].status, "connected");
    assert_eq!(st[2].status, "failed");
    assert!(!st[2].connected);
    assert!(st[2].error.as_deref().unwrap().contains("timed out"));
}

#[test]
fn notification_store_is_capped() {
    let mgr = McpManager::default();
    for i in 1..=300u64 {
        mgr.push_notification_for_test("s", "notifications/message", json!({"n": i}));
    }
    let got = mgr.drain_notifications();
    assert_eq!(got.len(), 256);
    assert_eq!(got[0].params["n"], 45);
    assert_eq!(got[255].params["n"], 300);
}

#[tokio::test]
async fn handshake_skips_unadvertised_lists() {
    // initialize advertises tools only; a resources/list sent anyway would hang.
    let url = http_mcp_full(
        Some(Duration::ZERO),
        json!([]),
        json!({"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}}),
        Some("resources/list"),
    )
    .await;
    let cfg = http_cfg("quiet", url, Some(5000));
    let start = Instant::now();
    let mgr = McpManager::connect(&std::env::temp_dir(), &[cfg], Vec::new(), &[]).await;
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(mgr.server_statuses()[0].status, "connected");
    assert!(mgr.resources().is_empty());
}

#[tokio::test]
async fn disabled_server_not_spawned() {
    let dir = std::env::temp_dir().join(format!("mcp-disabled-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let marker = dir.join("spawned.marker");
    let mut cfg = http_cfg("off", String::new(), None);
    cfg.transport = McpTransportConfig::Stdio {
        command: "bash".into(),
        args: vec!["-c".into(), "touch spawned.marker; sleep 5".into()],
        env: BTreeMap::new(),
    };
    cfg.enabled = false;
    let mgr = McpManager::connect(&dir, &[cfg], Vec::new(), &[]).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!marker.exists());
    assert_eq!(mgr.server_statuses()[0].status, "disabled");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unsupported_mcp_config_envelope_is_rejected() {
    let result = parse_mcp_servers_str(
        r#"{"mcp": {"server": {"type":"local","command":["node","srv.js"]}}}"#,
    );
    assert!(result.is_err());
}

// ---- protocol: negotiation, session recovery, pagination, naming ----

type Log = Arc<std::sync::Mutex<Vec<(Value, String)>>>;
type Handler = dyn Fn(&Value, &str) -> (u16, Value, Option<String>) + Send + Sync;

/// Scriptable HTTP MCP server. Handler gets (request body, lowercased raw headers) and returns
/// (status, result-or-body, session id to set). Every request is appended to the returned log.
async fn http_script(
    h: impl Fn(&Value, &str) -> (u16, Value, Option<String>) + Send + Sync + 'static,
) -> (String, Log) {
    let h: Arc<Handler> = Arc::new(h);
    let log: Log = Arc::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log2 = log.clone();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let (h, log) = (h.clone(), log2.clone());
            tokio::spawn(async move {
                let mut reader = BufReader::new(&mut sock);
                let (mut len, mut hdrs) = (0usize, String::new());
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        len = v.trim().parse().unwrap_or(0);
                    }
                    hdrs.push_str(&line.to_ascii_lowercase());
                }
                let mut body = vec![0u8; len];
                let _ = tokio::io::AsyncReadExt::read_exact(&mut reader, &mut body).await;
                let req: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                log.lock().unwrap().push((req.clone(), hdrs.clone()));
                let handler_req = req.clone();
                let handler_hdrs = hdrs.clone();
                let (status, result, sid) = tokio::task::spawn_blocking(move || h(&handler_req, &handler_hdrs))
                    .await
                    .unwrap();
                let resp = if status == 200 {
                    json!({"jsonrpc":"2.0","id":req["id"],"result":result}).to_string()
                } else {
                    result.to_string()
                };
                let sid = sid
                    .map(|s| format!("Mcp-Session-Id: {s}\r\n"))
                    .unwrap_or_default();
                let _ = sock
                    .write_all(
                        format!(
                            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n{sid}Content-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                            resp.len()
                        )
                        .as_bytes(),
                    )
                    .await;
                let _ = sock.shutdown().await;
            });
        }
    });
    (format!("http://{addr}/mcp"), log)
}

fn method_of(req: &Value) -> &str {
    req["method"].as_str().unwrap_or("")
}

#[tokio::test]
async fn initialize_negotiates_and_rejects_unknown_version() {
    let (ok, ok_log) = http_script(|r, _| match method_of(r) {
        "initialize" => (200, json!({"protocolVersion":"2025-06-18"}), None),
        _ => (200, json!({"tools":[]}), None),
    })
    .await;
    let (bad, _) = http_script(|_, _| (200, json!({"protocolVersion":"1999-01-01"}), None)).await;
    let cfgs = vec![http_cfg("ok", ok, None), http_cfg("bad", bad, None)];
    let mgr = McpManager::connect(&std::env::temp_dir(), &cfgs, Vec::new(), &[]).await;
    let st = mgr.server_statuses();
    assert_eq!(st[0].status, "connected");
    assert_eq!(st[1].status, "failed");
    assert!(
        st[1]
            .error
            .as_deref()
            .unwrap()
            .contains("Unsupported MCP protocol version 1999-01-01"),
        "{:?}",
        st[1].error
    );
    let log = ok_log.lock().unwrap();
    let p = &log[0].0["params"];
    assert_eq!(p["protocolVersion"], "2025-11-25");
    assert_eq!(p["capabilities"], json!({"roots":{"listChanged":false}}));
    assert_eq!(p["clientInfo"]["name"], "rust-lightweight-agent");
    // negotiated version (not the requested one) is what later requests carry
    assert!(
        log.iter()
            .skip(1)
            .all(|(_, h)| h.contains("mcp-protocol-version: 2025-06-18"))
    );
}

#[tokio::test]
async fn http_sends_protocol_version_header() {
    let (url, log) = http_script(|r, _| match method_of(r) {
        "initialize" => (
            200,
            json!({"protocolVersion":"2025-11-25"}),
            Some("s1".into()),
        ),
        _ => (200, json!({"tools":[]}), None),
    })
    .await;
    McpManager::connect(
        &std::env::temp_dir(),
        &[http_cfg("h", url, None)],
        Vec::new(),
        &[],
    )
    .await;
    let log = log.lock().unwrap();
    assert!(!log[0].1.contains("mcp-protocol-version"));
    let later: Vec<_> = log.iter().skip(1).collect();
    assert!(
        later
            .iter()
            .any(|(r, _)| method_of(r) == "notifications/initialized")
    );
    assert!(later.iter().any(|(r, _)| method_of(r) == "tools/list"));
    for (_, h) in later {
        assert!(h.contains("mcp-protocol-version: 2025-11-25"), "{h}");
        assert!(h.contains("mcp-session-id: s1"), "{h}");
    }
}

#[tokio::test]
async fn http_reinitializes_on_404_session() {
    let inits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let i2 = inits.clone();
    let (url, log) = http_script(move |r, h| match method_of(r) {
        "initialize" => {
            let n = i2.fetch_add(1, Ordering::SeqCst) + 1;
            (
                200,
                json!({"protocolVersion":"2025-11-25"}),
                Some(format!("s{n}")),
            )
        }
        "tools/list" => (200, json!({"tools":[{"name":"t"}]}), None),
        "tools/call" if h.contains("mcp-session-id: s1") => (404, json!({"error":"gone"}), None),
        "tools/call" => (200, json!({"content":[{"type":"text","text":"ok"}]}), None),
        _ => (200, json!({}), None),
    })
    .await;
    let mgr = McpManager::connect(
        &std::env::temp_dir(),
        &[http_cfg("h", url, None)],
        Vec::new(),
        &[],
    )
    .await;
    let r = mgr
        .call_tool(
            "h",
            "t",
            json!({}),
            &CancellationToken::new(),
            &std::env::temp_dir(),
        )
        .await
        .unwrap();
    assert!(matches!(&r.content[0], Block::Text { text, .. } if text == "ok"));
    assert_eq!(inits.load(Ordering::SeqCst), 2);
    let log = log.lock().unwrap();
    let calls: Vec<_> = log
        .iter()
        .filter(|(r, _)| method_of(r) == "tools/call")
        .collect();
    assert_eq!(calls.len(), 2);
    assert!(calls[1].1.contains("mcp-session-id: s2"));
}

#[tokio::test]
async fn tools_list_paginates() {
    let (url, log) = http_script(
        |r, _| match (method_of(r), r["params"]["cursor"].as_str()) {
            ("tools/list", None) => (200, json!({"tools":[{"name":"a"}],"nextCursor":"c2"}), None),
            ("tools/list", Some("c2")) => (200, json!({"tools":[{"name":"b"}]}), None),
            _ => (200, json!({}), None),
        },
    )
    .await;
    let mgr = McpManager::connect(
        &std::env::temp_dir(),
        &[http_cfg("h", url, None)],
        Vec::new(),
        &[],
    )
    .await;
    let tools = mgr.tools();
    let names: Vec<_> = tools.iter().map(|t| t.remote_name.as_str()).collect();
    assert_eq!(names, ["a", "b"]);
    assert_eq!(
        log.lock()
            .unwrap()
            .iter()
            .filter(|(r, _)| method_of(r) == "tools/list")
            .count(),
        2
    );

    // a repeated cursor is an error, not an endless loop
    let (url, _) = http_script(|r, _| match method_of(r) {
        "tools/list" => (200, json!({"tools":[],"nextCursor":"same"}), None),
        _ => (200, json!({}), None),
    })
    .await;
    let mgr = McpManager::connect(
        &std::env::temp_dir(),
        &[http_cfg("h", url, None)],
        Vec::new(),
        &[],
    )
    .await;
    let err = mgr.server_statuses()[0].error.clone().unwrap();
    assert!(
        err.contains("MCP tools/list pagination cursor repeated"),
        "{err}"
    );
}

#[tokio::test]
async fn long_tool_names_capped_and_unique() {
    let a = format!("{}a", "x".repeat(79));
    let b = format!("{}b", "x".repeat(79));
    let (url, _) = http_script(move |r, _| match method_of(r) {
        "tools/list" => (200, json!({"tools":[{"name":a},{"name":b}]}), None),
        _ => (200, json!({}), None),
    })
    .await;
    let mgr = McpManager::connect(
        &std::env::temp_dir(),
        &[http_cfg("srv", url, None)],
        Vec::new(),
        &[],
    )
    .await;
    let t = mgr.tools();
    assert_eq!(t.len(), 2);
    assert!(
        t.iter()
            .all(|t| t.qualified_name.len() <= 64 && t.qualified_name.starts_with("mcp__srv__"))
    );
    assert_ne!(t[0].qualified_name, t[1].qualified_name);
}

#[tokio::test]
async fn name_collision_reported() {
    let (url, _) = http_script(|r, _| match method_of(r) {
        "tools/list" => (
            200,
            json!({"tools":[{"name":"a.b","description":"first"},{"name":"a_b"},{"name":"c","inputSchema":{}}]}),
            None,
        ),
        _ => (200, json!({}), None),
    })
    .await;
    let mgr = McpManager::connect(
        &std::env::temp_dir(),
        &[http_cfg("s", url, None)],
        Vec::new(),
        &[],
    )
    .await;
    let t = mgr.tools();
    assert_eq!(t.len(), 2);
    assert_eq!(t[0].description, "first");
    assert!(
        mgr.diagnostics()
            .iter()
            .any(|d| d == "MCP tool name collision: mcp__s__a_b from s ignored")
    );
    assert_eq!(t[1].input_schema, json!({"type":"object","properties":{}}));
}

// ---- Task 13: result mapping ----

fn map(v: Value) -> Result<AgentToolResult, String> {
    map_call_result(&v, &std::env::temp_dir().join("rla-mcp-test"))
}

fn text0(r: &AgentToolResult) -> &str {
    match &r.content[0] {
        Block::Text { text, .. } => text,
        _ => panic!("not text"),
    }
}

#[test]
fn mcp_text_joined_and_truncated_with_spill() {
    let big = (0..3000)
        .map(|i| format!("line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let r =
        map(json!({"content":[{"type":"text","text":"a"},{"type":"text","text":big}]})).unwrap();
    assert!(text0(&r).starts_with("a\n\nline 0"));
    assert!(text0(&r).contains("Full output saved to:"));
    assert_eq!(r.details["truncated"], true);
}

#[test]
fn mcp_image_becomes_image_block() {
    let r =
        map(json!({"content":[{"type":"image","data":"aGk=","mimeType":"image/png"}]})).unwrap();
    assert!(r.content.iter().any(|b| matches!(b, Block::Image { data, mime_type } if data == "aGk=" && mime_type == "image/png")));
    let r =
        map(json!({"content":[{"type":"image","data":"aGk=","mimeType":"image/bmp"}]})).unwrap();
    assert_eq!(text0(&r), "[Image omitted: image/bmp, 2 bytes]");
}

#[test]
fn mcp_image_only_has_no_empty_text_block() {
    let r =
        map(json!({"content":[{"type":"image","data":"aGk=","mimeType":"image/png"}]})).unwrap();
    assert_eq!(r.content.len(), 1);
    assert!(matches!(&r.content[0], Block::Image { mime_type, .. } if mime_type == "image/png"));
    assert!(
        r.content
            .iter()
            .all(|b| !matches!(b, Block::Text { text, .. } if text.is_empty()))
    );
}

#[test]
fn mcp_all_ignored_content_gets_placeholder() {
    let r = map(json!({"content":[{"type":"unknown"}]})).unwrap();
    assert_eq!(r.content.len(), 1);
    assert_eq!(text0(&r), "(no output)");
}

#[test]
fn mcp_image_mime_is_case_insensitive() {
    let r =
        map(json!({"content":[{"type":"image","data":"aGk=","mimeType":"image/PNG"}]})).unwrap();
    assert!(matches!(&r.content[0], Block::Image { mime_type, .. } if mime_type == "image/png"));
}

#[test]
fn mcp_undecodable_image_becomes_note() {
    let r = map(json!({"content":[{"type":"image","data":"!!!notbase64","mimeType":"image/png"}]}))
        .unwrap();
    assert_eq!(r.content.len(), 1);
    assert_eq!(text0(&r), "[Image omitted: image/png, 12 bytes]");
}

#[test]
fn mcp_is_error_becomes_tool_error() {
    let e = map(
        json!({"isError":true,"content":[{"type":"text","text":"a"},{"type":"text","text":"b"}]}),
    );
    assert_eq!(e.unwrap_err(), "a\n\nb");
    assert_eq!(
        map(json!({"isError":true,"content":[]})).unwrap_err(),
        "MCP tool returned an error"
    );
}

#[test]
fn mcp_is_error_text_truncated() {
    let big = (0..3000)
        .map(|i| format!("err {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let e = map(json!({"isError":true,"content":[{"type":"text","text":big}]})).unwrap_err();
    assert!(e.contains("truncated"), "{}", &e[..200.min(e.len())]);
    assert!(e.len() <= 52_000, "len {}", e.len());
}

#[test]
fn mcp_structured_content_used_when_no_content() {
    let r = map(json!({"content":[],"structuredContent":{"k":1}})).unwrap();
    assert_eq!(text0(&r), r#"{"k":1}"#);
}

#[test]
fn mcp_resource_blob_non_image_omitted_note() {
    let r = map(json!({"content":[
        {"type":"resource","resource":{"uri":"file:///x","mimeType":"application/pdf","blob":"aGk="}},
        {"type":"resource_link","name":"n","uri":"u"},
        {"type":"audio","data":"","mimeType":"audio/wav"}]}))
    .unwrap();
    assert_eq!(
        text0(&r),
        "[Binary MCP resource omitted: file:///x (application/pdf)]\n\n[Resource link: n u]\n\n[Audio omitted: audio/wav]"
    );
}

// ---- Task 14: list_changed refresh ----

#[tokio::test]
async fn list_changed_adds_new_tool_next_turn() {
    use rust_lightweight_agent::mcp_client::McpManager;
    use rust_lightweight_agent::tools::ToolRegistry;
    use rust_lightweight_agent::tools::path::WorkspaceRoot;

    let (c, s) = tokio::io::duplex(64 * 1024);
    let (cr, cw) = split(c);
    let (sr, mut sw) = split(s);
    let names = Arc::new(std::sync::Mutex::new(vec!["a"]));
    let n2 = names.clone();
    let (go_tx, mut go_rx) = tokio::sync::mpsc::channel::<()>(1);
    tokio::spawn(async move {
        let mut sr = BufReader::new(sr);
        loop {
            tokio::select! {
                Some(()) = go_rx.recv() => {
                    n2.lock().unwrap().push("b");
                    send(&mut sw, json!({"jsonrpc":"2.0","method":"notifications/tools/list_changed"})).await;
                }
                line = read_json_opt(&mut sr) => {
                    let Some(r) = line else { break };
                    let result = match r["method"].as_str() {
                        Some("initialize") => json!({"protocolVersion":"2025-11-25","capabilities":{}}),
                        Some("tools/list") => {
                            let t: Vec<Value> = n2.lock().unwrap().iter().map(|n| json!({"name":n})).collect();
                            json!({"tools":t})
                        }
                        Some("resources/list") => json!({"resources":[]}),
                        Some("resources/templates/list") => json!({"resourceTemplates":[]}),
                        Some("prompts/list") => json!({"prompts":[]}),
                        _ => continue,
                    };
                    if r.get("id").is_some() {
                        send(&mut sw, json!({"jsonrpc":"2.0","id":r["id"],"result":result})).await;
                    }
                }
            }
        }
    });

    let dir = std::env::temp_dir().join("rla-mcp-listchanged");
    std::fs::create_dir_all(&dir).unwrap();
    let mgr = Arc::new(McpManager::connect_io("fake", cr, cw, &dir).await);
    let ws = WorkspaceRoot::new(&dir, true).unwrap();
    let mut reg = ToolRegistry::coding(ws, &[], false).unwrap();
    reg.attach_mcp(mgr.clone());
    assert!(reg.has_tool("mcp__fake__a"));
    assert!(!reg.has_tool("mcp__fake__b"));
    assert!(
        !mgr.refresh_changed_tools(&Default::default()).await,
        "no flag, no refresh"
    );

    go_tx.send(()).await.unwrap();
    let deadline = Instant::now() + T;
    while !mgr.refresh_changed_tools(&Default::default()).await {
        assert!(Instant::now() < deadline, "list_changed never refreshed");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    reg.sync_mcp_tools();
    assert!(reg.has_tool("mcp__fake__a") && reg.has_tool("mcp__fake__b"));
    assert!(
        !mgr.refresh_changed_tools(&Default::default()).await,
        "flag cleared"
    );
}

#[tokio::test]
async fn server_status_tools_follow_list_changed() {
    let (c, s) = tokio::io::duplex(64 * 1024);
    let (cr, cw) = split(c);
    let (sr, mut sw) = split(s);
    let names = Arc::new(std::sync::Mutex::new(vec!["a"]));
    let n2 = names.clone();
    let (go_tx, mut go_rx) = tokio::sync::mpsc::channel::<()>(1);
    tokio::spawn(async move {
        let mut sr = BufReader::new(sr);
        loop {
            tokio::select! {
                Some(()) = go_rx.recv() => {
                    n2.lock().unwrap().push("b");
                    send(&mut sw, json!({"jsonrpc":"2.0","method":"notifications/tools/list_changed"})).await;
                }
                line = read_json_opt(&mut sr) => {
                    let Some(r) = line else { break };
                    let result = match r["method"].as_str() {
                        Some("initialize") => json!({"protocolVersion":"2025-11-25","capabilities":{}}),
                        Some("tools/list") => {
                            let t: Vec<Value> = n2.lock().unwrap().iter().map(|n| json!({"name":n})).collect();
                            json!({"tools":t})
                        }
                        Some("resources/list") => json!({"resources":[]}),
                        Some("resources/templates/list") => json!({"resourceTemplates":[]}),
                        Some("prompts/list") => json!({"prompts":[]}),
                        _ => continue,
                    };
                    if r.get("id").is_some() {
                        send(&mut sw, json!({"jsonrpc":"2.0","id":r["id"],"result":result})).await;
                    }
                }
            }
        }
    });

    let dir = std::env::temp_dir().join("rla-mcp-status-listchanged");
    std::fs::create_dir_all(&dir).unwrap();
    let mgr = Arc::new(McpManager::connect_io("fake", cr, cw, &dir).await);
    assert_eq!(mgr.server_statuses()[0].tools, vec!["mcp__fake__a"]);

    go_tx.send(()).await.unwrap();
    let deadline = Instant::now() + T;
    while !mgr.refresh_changed_tools(&Default::default()).await {
        assert!(Instant::now() < deadline, "list_changed never refreshed");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let st = mgr.server_statuses();
    assert_eq!(st[0].tools, vec!["mcp__fake__a", "mcp__fake__b"]);
    assert_eq!(st[0].remote_tools, vec!["a", "b"]);
}

/// Shared body: a stdio server that writes `boom-diag` to stderr and never answers the handshake.
async fn assert_failed_stdio_reports_stderr(cfg: McpServerConfig) {
    let dir = std::env::temp_dir().join(format!("mcp-stderr-diag-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mgr = McpManager::connect(&dir, &[cfg], Vec::new(), &[]).await;
    let st = mgr.server_statuses();
    assert_eq!(st[0].status, "failed");
    let err = st[0].error.clone().unwrap();
    assert!(err.contains("timed out"), "{err}");
    assert!(err.contains("boom-diag"), "{err}");
    let diags = mgr.diagnostics().join("\n");
    assert!(
        diags.contains("timed out") && diags.contains("boom-diag"),
        "{diags}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[tokio::test]
async fn failed_stdio_handshake_reports_stderr_tail() {
    let mut cfg = http_cfg("diag", String::new(), Some(2000));
    cfg.transport = McpTransportConfig::Stdio {
        command: "sh".into(),
        // `exec` so kill-on-drop reaches the sleeper and it cannot hold the stderr pipe open.
        args: vec!["-c".into(), "echo boom-diag >&2; exec sleep 30".into()],
        env: BTreeMap::new(),
    };
    assert_failed_stdio_reports_stderr(cfg).await;
}

#[cfg(windows)]
#[tokio::test]
async fn failed_stdio_handshake_reports_stderr_tail_windows() {
    let mut cfg = http_cfg("diag", String::new(), Some(2000));
    cfg.transport = McpTransportConfig::Stdio {
        command: "cmd".into(),
        args: vec![
            "/C".into(),
            // ping's stderr must not inherit the pipe, or the reader waits for it to exit.
            "echo boom-diag 1>&2 & ping -n 5 127.0.0.1 >nul 2>&1".into(),
        ],
        env: BTreeMap::new(),
    };
    assert_failed_stdio_reports_stderr(cfg).await;
}

async fn read_json_opt(r: &mut ServerRead) -> Option<Value> {
    let mut line = String::new();
    if r.read_line(&mut line).await.ok()? == 0 {
        return None;
    }
    serde_json::from_str(line.trim()).ok()
}

#[tokio::test]
async fn cancelled_refresh_returns_promptly_and_rearms_flag() {
    use rust_lightweight_agent::mcp_client::McpManager;

    let (c, s) = tokio::io::duplex(64 * 1024);
    let (cr, cw) = split(c);
    let (sr, mut sw) = split(s);
    let (go_tx, mut go_rx) = tokio::sync::mpsc::channel::<()>(1);
    let hang = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let h2 = hang.clone();
    let list_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let lc2 = list_calls.clone();
    tokio::spawn(async move {
        let mut sr = BufReader::new(sr);
        loop {
            tokio::select! {
                Some(()) = go_rx.recv() => {
                    h2.store(true, std::sync::atomic::Ordering::SeqCst);
                    send(&mut sw, json!({"jsonrpc":"2.0","method":"notifications/tools/list_changed"})).await;
                }
                line = read_json_opt(&mut sr) => {
                    let Some(r) = line else { break };
                    let result = match r["method"].as_str() {
                        Some("initialize") => json!({"protocolVersion":"2025-11-25","capabilities":{}}),
                        Some("tools/list") if h2.load(std::sync::atomic::Ordering::SeqCst) => {
                            lc2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                            continue;
                        }
                        Some("tools/list") => json!({"tools":[{"name":"a"}]}),
                        Some("resources/list") => json!({"resources":[]}),
                        Some("resources/templates/list") => json!({"resourceTemplates":[]}),
                        Some("prompts/list") => json!({"prompts":[]}),
                        _ => continue,
                    };
                    if r.get("id").is_some() {
                        send(&mut sw, json!({"jsonrpc":"2.0","id":r["id"],"result":result})).await;
                    }
                }
            }
        }
    });
    let dir = std::env::temp_dir().join("rla-mcp-cancelrefresh");
    std::fs::create_dir_all(&dir).unwrap();
    let mgr = Arc::new(McpManager::connect_io("fake", cr, cw, &dir).await);
    go_tx.send(()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await; // let the flag land

    let cancel = tokio_util::sync::CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        c2.cancel();
    });
    let t0 = Instant::now();
    assert!(!mgr.refresh_changed_tools(&cancel).await);
    assert!(t0.elapsed() < Duration::from_secs(1), "cancel not honored");
    // Flag re-armed: a second refresh must send a fresh tools/list to the live server.
    tokio::time::sleep(Duration::from_millis(50)).await; // let the server read the first request
    let calls = list_calls.load(Ordering::SeqCst);
    let diags = mgr.diagnostics().len();
    let cancel2 = tokio_util::sync::CancellationToken::new();
    let c3 = cancel2.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        c3.cancel();
    });
    assert!(!mgr.refresh_changed_tools(&cancel2).await);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        list_calls.load(Ordering::SeqCst) > calls,
        "flag was not re-armed"
    );
    // Identical failure text is recorded once, not once per turn.
    assert_eq!(mgr.diagnostics().len(), diags, "duplicate diagnostic");
}

// ---- background MCP connect in RPC sessions (Task 15) ----

/// Mock SSE LLM: records each request body, answers "ok". Returns (url, bodies).
async fn llm_recorder() -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let bodies = Arc::new(std::sync::Mutex::new(Vec::new()));
    let b2 = bodies.clone();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let b3 = b2.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(&mut sock);
                let mut len = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; len];
                let _ = tokio::io::AsyncReadExt::read_exact(&mut reader, &mut body).await;
                b3.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&body).into_owned());
                let data = format!(
                    "data: {}\n\ndata: [DONE]\n\n",
                    json!({"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}})
                );
                let _ = sock
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
                            data.len()
                        )
                        .as_bytes(),
                    )
                    .await;
                let _ = sock.shutdown().await;
            });
        }
    });
    (format!("http://{addr}"), bodies)
}

async fn rpc_with_slow_mcp() -> (
    tokio::sync::mpsc::Sender<rust_lightweight_agent::wss_stream::RpcCommand>,
    rust_lightweight_agent::wss_stream::LineRx,
    Arc<std::sync::Mutex<Vec<String>>>,
    CancellationToken,
) {
    use rust_lightweight_agent::harness::{Harness, HarnessConfig};
    use rust_lightweight_agent::provider::{OpenAiCompatibleConfig, OpenAiCompatibleProvider};
    let url = http_mcp_tools(Some(Duration::from_millis(800)), json!([{"name":"echo"}])).await;
    let dir = std::env::temp_dir().join(format!("rla-bgmcp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (llm, bodies) = llm_recorder().await;
    let harness = Harness::new(HarnessConfig {
        cwd: dir.clone(),
        agent_dir: Some(dir.join("agent-home")),
        auto_discover_mcp: false,
        mcp_servers: vec![http_cfg("slow", url, None)],
        ..Default::default()
    })
    .unwrap();
    let provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(llm, "m"));
    let (cmd_tx, cmd_rx) = tokio::sync::mpsc::channel(8);
    let (out_tx, out_rx) = rust_lightweight_agent::wss_stream::line_channel();
    let cancel = CancellationToken::new();
    tokio::spawn(rust_lightweight_agent::wss_stream::drive_rpc_session(
        harness,
        provider,
        cmd_rx,
        out_tx,
        cancel.clone(),
    ));
    (cmd_tx, out_rx, bodies, cancel)
}

#[tokio::test]
async fn rpc_get_state_answers_while_mcp_connects() {
    let (cmd_tx, mut out_rx, _bodies, cancel) = rpc_with_slow_mcp().await;
    let t0 = Instant::now();
    cmd_tx
        .send(serde_json::from_value(json!({"id":"g1","type":"get_state"})).unwrap())
        .await
        .unwrap();
    let line = tokio::time::timeout(Duration::from_secs(5), out_rx.recv())
        .await
        .unwrap()
        .unwrap();
    let v: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(v["id"], "g1");
    assert!(
        t0.elapsed() < Duration::from_millis(200),
        "{:?}",
        t0.elapsed()
    );
    loop {
        let line = tokio::time::timeout(Duration::from_secs(5), out_rx.recv())
            .await
            .unwrap()
            .unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        if v["type"] == "event" && v["event"]["type"] == "mcp_ready" {
            assert_eq!(v["event"]["servers"][0]["connected"], true);
            break;
        }
    }
    cancel.cancel();
}

#[tokio::test]
async fn rpc_prompt_waits_for_pending_mcp_connect() {
    let (cmd_tx, mut out_rx, bodies, cancel) = rpc_with_slow_mcp().await;
    cmd_tx
        .send(serde_json::from_value(json!({"id":"p1","type":"prompt","message":"hi"})).unwrap())
        .await
        .unwrap();
    loop {
        let line = tokio::time::timeout(Duration::from_secs(10), out_rx.recv())
            .await
            .unwrap()
            .unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        if v["type"] == "event" && v["event"]["type"] == "agent_end" {
            break;
        }
    }
    let first = bodies.lock().unwrap()[0].clone();
    let req: Value = serde_json::from_str(&first).unwrap();
    assert!(
        req["tools"].to_string().contains("mcp__slow__echo"),
        "{}",
        req["tools"]
    );
    cancel.cancel();
}

async fn next_line(out_rx: &mut rust_lightweight_agent::wss_stream::LineRx, ms: u64) -> Value {
    let line = tokio::time::timeout(Duration::from_millis(ms), out_rx.recv())
        .await
        .expect("timed out")
        .unwrap();
    serde_json::from_str(&line).unwrap()
}

#[tokio::test]
async fn rpc_abort_during_mcp_wait_cancels_prompt() {
    let (cmd_tx, mut out_rx, bodies, cancel) = rpc_with_slow_mcp().await;
    cmd_tx
        .send(serde_json::from_value(json!({"id":"p1","type":"prompt","message":"hi"})).unwrap())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let t0 = Instant::now();
    cmd_tx
        .send(serde_json::from_value(json!({"id":"a1","type":"abort"})).unwrap())
        .await
        .unwrap();
    let mut abort_ok = false;
    while !abort_ok {
        let v = next_line(&mut out_rx, 300).await;
        if v["id"] == "a1" {
            assert_eq!(v["success"], true, "{v}");
            abort_ok = true;
        }
    }
    assert!(t0.elapsed() < Duration::from_millis(300));
    loop {
        let v = next_line(&mut out_rx, 5000).await;
        if v["type"] == "event" && v["event"]["type"] == "mcp_ready" {
            break;
        }
    }
    assert!(bodies.lock().unwrap().is_empty(), "LLM was called");
    cancel.cancel();
}

#[tokio::test]
async fn rpc_get_state_during_mcp_wait_answers() {
    let (cmd_tx, mut out_rx, bodies, cancel) = rpc_with_slow_mcp().await;
    cmd_tx
        .send(serde_json::from_value(json!({"id":"p1","type":"prompt","message":"hi"})).unwrap())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    cmd_tx
        .send(serde_json::from_value(json!({"id":"g1","type":"get_state"})).unwrap())
        .await
        .unwrap();
    loop {
        let v = next_line(&mut out_rx, 300).await;
        if v["id"] == "g1" {
            assert_eq!(v["data"]["isStreaming"], false, "{v}");
            break;
        }
    }
    loop {
        let v = next_line(&mut out_rx, 10_000).await;
        if v["type"] == "event" && v["event"]["type"] == "agent_end" {
            break;
        }
    }
    assert_eq!(bodies.lock().unwrap().len(), 1);
    cancel.cancel();
}

#[tokio::test]
async fn stream_rechecks_cancel_after_mcp_refresh() {
    use rust_lightweight_agent::harness::{Harness, HarnessConfig};

    let (c, s) = tokio::io::duplex(64 * 1024);
    let (cr, cw) = split(c);
    let (sr, mut sw) = split(s);
    let (go_tx, mut go_rx) = tokio::sync::mpsc::channel::<()>(1);
    let hang = Arc::new(AtomicBool::new(false));
    let h2 = hang.clone();
    tokio::spawn(async move {
        let mut sr = BufReader::new(sr);
        loop {
            tokio::select! {
                Some(()) = go_rx.recv() => {
                    h2.store(true, Ordering::SeqCst);
                    send(&mut sw, json!({"jsonrpc":"2.0","method":"notifications/tools/list_changed"})).await;
                }
                line = read_json_opt(&mut sr) => {
                    let Some(r) = line else { break };
                    let result = match r["method"].as_str() {
                        Some("initialize") => json!({"protocolVersion":"2025-11-25","capabilities":{}}),
                        Some("tools/list") if h2.load(Ordering::SeqCst) => continue,
                        Some("tools/list") => json!({"tools":[{"name":"a"}]}),
                        Some("resources/list") => json!({"resources":[]}),
                        Some("resources/templates/list") => json!({"resourceTemplates":[]}),
                        Some("prompts/list") => json!({"prompts":[]}),
                        _ => continue,
                    };
                    if r.get("id").is_some() {
                        send(&mut sw, json!({"jsonrpc":"2.0","id":r["id"],"result":result})).await;
                    }
                }
            }
        }
    });
    let dir = std::env::temp_dir().join(format!("rla-mcp-streamcancel-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mgr = McpManager::connect_io("fake", cr, cw, &dir).await;
    struct Counting(Arc<std::sync::atomic::AtomicUsize>);
    impl rust_lightweight_agent::provider::ModelProvider for Counting {
        async fn stream(
            &mut self,
            _req: rust_lightweight_agent::provider::ProviderRequest,
            _cancel: CancellationToken,
        ) -> Result<
            rust_lightweight_agent::agent::events::EventStream<
                Value,
                rust_lightweight_agent::agent::types::Message,
            >,
            String,
        > {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err("provider reached".into())
        }
    }
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut harness = Harness::new(HarnessConfig {
        cwd: dir.clone(),
        agent_dir: Some(dir.join("agent-home")),
        auto_discover_mcp: false,
        ..Default::default()
    })
    .unwrap();
    harness.attach_mcp(mgr).unwrap();
    go_tx.send(()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mut provider = Counting(calls.clone());
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        c2.cancel();
    });
    let res = harness.prompt("hi", &mut provider, None, cancel).await;
    assert_eq!(res.unwrap_err(), "Operation aborted");
    assert_eq!(calls.load(Ordering::SeqCst), 0, "provider was called");
}

#[test]
fn resolve_on_path_uses_pathext_order() {
    use rust_lightweight_agent::mcp_stdio::resolve_on_path;
    let tmp = std::env::temp_dir().join(format!("mcp-resolve-{}", std::process::id()));
    let (a, b) = (tmp.join("a"), tmp.join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(a.join("npx.cmd"), "").unwrap();
    std::fs::write(b.join("npx.exe"), "").unwrap();
    let path = std::env::join_paths([&a, &b]).unwrap();
    // Pathext spelling matches the file names, so this is case-safe on every filesystem.
    assert_eq!(
        resolve_on_path("npx", &path, ".exe;.cmd"),
        Some(a.join("npx.cmd"))
    );
    assert_eq!(
        resolve_on_path("npx.cmd", &path, ".exe;.cmd"),
        Some(a.join("npx.cmd"))
    );
    assert_eq!(resolve_on_path("sub/npx", &path, ".exe;.cmd"), None);
    assert_eq!(resolve_on_path(r"sub\npx", &path, ".exe;.cmd"), None);
    assert_eq!(resolve_on_path("missing", &path, ".exe;.cmd"), None);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[cfg(windows)]
#[tokio::test]
async fn stdio_launches_cmd_shim() {
    let tmp = std::env::temp_dir().join(format!("mcp-shim-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(tmp.join("fake-mcp.cmd"), "@echo ran> \"%~dp0ran.txt\"\r\n").unwrap();
    let mut paths = vec![tmp.clone()];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let path = std::env::join_paths(paths)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let mut cfg = http_cfg("shim", String::new(), Some(2000));
    cfg.transport = McpTransportConfig::Stdio {
        command: "fake-mcp".into(),
        args: Vec::new(),
        env: BTreeMap::from([("PATH".to_owned(), path)]),
    };
    let mgr = McpManager::connect(&tmp, &[cfg], Vec::new(), &[]).await;
    let st = mgr.server_statuses();
    assert_eq!(st[0].status, "failed");
    let err = st[0].error.clone().unwrap();
    assert!(!err.contains("spawn"), "{err}");
    assert!(tmp.join("ran.txt").exists(), "{err}");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn stdio_cwd_outside_workspace_rejected() {
    let dir = std::env::temp_dir().join(format!("mcp-cwd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let abs = std::env::temp_dir();
    for bad in [std::path::PathBuf::from("../x"), abs] {
        let mut cfg = http_cfg("cwdbad", String::new(), Some(500));
        cfg.transport = McpTransportConfig::Stdio {
            command: "definitely-not-a-real-program".into(),
            args: Vec::new(),
            env: BTreeMap::new(),
        };
        cfg.cwd = Some(bad);
        let mgr = McpManager::connect(&dir, &[cfg], Vec::new(), &[]).await;
        let st = mgr.server_statuses();
        assert_eq!(st[0].status, "failed");
        let err = st[0].error.clone().unwrap();
        assert!(err.contains("inside the workspace"), "{err}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_uri_percent_encodes_and_strips_verbatim_prefix() {
    use rust_lightweight_agent::mcp_client::file_uri;
    use std::path::Path;
    assert_eq!(
        file_uri(Path::new("/tmp/a b/ü")),
        "file:///tmp/a%20b/%C3%BC"
    );
    #[cfg(windows)]
    {
        assert_eq!(
            file_uri(Path::new(r"\\?\C:\Work Space\x")),
            "file:///C:/Work%20Space/x"
        );
        assert_eq!(
            file_uri(Path::new(r"\\?\UNC\srv\share\x")),
            "file://srv/share/x"
        );
    }
}

#[test]
fn redact_stderr_hides_env_values_and_bearer() {
    use rust_lightweight_agent::mcp_stdio::redact_stderr;
    let secrets = vec!["s3cr3t-value-123".to_owned(), "short".to_owned()];
    let out = redact_stderr(
        "boot s3cr3t-value-123 short\nAuthorization: BEARER abc123xyz ok\nbearer tail",
        &secrets,
    );
    assert!(
        !out.contains("s3cr3t") && !out.contains("abc123xyz") && !out.contains("tail"),
        "{out}"
    );
    assert!(out.contains("short") && out.contains("ok"), "{out}");
}

#[test]
fn redact_stderr_handles_whitespace_runs_and_overlaps() {
    use rust_lightweight_agent::mcp_stdio::redact_stderr;
    assert_eq!(redact_stderr("Bearer  tok", &[]), "Bearer  [REDACTED]");
    assert_eq!(redact_stderr("Bearer\ttok", &[]), "Bearer\t[REDACTED]");
    // A newline ends the Bearer hit: the next line's first word stays visible.
    assert_eq!(redact_stderr("Bearer\nhello", &[]), "Bearer\nhello");
    let secrets = vec!["xxxxabcd".to_owned(), "abcdyyyy".to_owned()];
    assert_eq!(
        redact_stderr("x xxxxabcdyyyy y", &secrets),
        "x [REDACTED] y"
    );
}

#[test]
fn redact_stderr_is_order_independent_for_nested_secrets() {
    use rust_lightweight_agent::mcp_stdio::redact_stderr;
    let text = "token abcdefgh-extra end";
    for secrets in [
        vec!["abcdefgh".to_owned(), "abcdefgh-extra".to_owned()],
        vec!["abcdefgh-extra".to_owned(), "abcdefgh".to_owned()],
    ] {
        let out = redact_stderr(text, &secrets);
        assert!(!out.contains("-extra"), "{out}");
        assert!(out.contains("[REDACTED]"), "{out}");
        assert_eq!(out, "token [REDACTED] end");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn failed_stdio_status_redacts_secrets() {
    let mut cfg = http_cfg("redact", String::new(), Some(2000));
    cfg.transport = McpTransportConfig::Stdio {
        command: "sh".into(),
        args: vec![
            "-c".into(),
            "echo key=$FAKE_SECRET >&2; echo out=$FAKE_SECRET; echo 'Authorization: Bearer abc123xyz' >&2; exec sleep 30"
                .into(),
        ],
        env: BTreeMap::from([("FAKE_SECRET".to_owned(), "hunter2-hunter2".to_owned())]),
    };
    assert_redacted(cfg).await;
}

#[cfg(windows)]
#[tokio::test]
async fn failed_stdio_status_redacts_secrets_windows() {
    let mut cfg = http_cfg("redact", String::new(), Some(2000));
    cfg.transport = McpTransportConfig::Stdio {
        command: "cmd".into(),
        args: vec![
            "/C".into(),
            "echo key=%FAKE_SECRET% 1>&2 & echo out=%FAKE_SECRET% & echo Authorization: Bearer abc123xyz 1>&2 & ping -n 5 127.0.0.1 >nul 2>&1".into(),
        ],
        env: BTreeMap::from([("FAKE_SECRET".to_owned(), "hunter2-hunter2".to_owned())]),
    };
    assert_redacted(cfg).await;
}

async fn assert_redacted(cfg: McpServerConfig) {
    let dir = std::env::temp_dir().join(format!("mcp-redact-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mgr = McpManager::connect(&dir, &[cfg], Vec::new(), &[]).await;
    let all = format!(
        "{} {}",
        mgr.server_statuses()[0].error.clone().unwrap(),
        mgr.diagnostics().join("\n")
    );
    assert!(all.contains("[REDACTED]"), "{all}");
    assert!(
        !all.contains("hunter2") && !all.contains("abc123xyz"),
        "{all}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn rpc_trusted_deferred_prompt_has_mcp_tools() {
    use rust_lightweight_agent::agent::interactions::PermissionMode;
    use rust_lightweight_agent::agent::trust::DefaultProjectTrust;
    use rust_lightweight_agent::harness::{Harness, HarnessConfig};
    use rust_lightweight_agent::provider::{OpenAiCompatibleConfig, OpenAiCompatibleProvider};
    let url = http_mcp_tools(Some(Duration::from_millis(800)), json!([{"name":"echo"}])).await;
    let dir = std::env::temp_dir().join(format!("rla-trustmcp-{}", std::process::id()));
    std::fs::create_dir_all(dir.join(".agent")).unwrap();
    std::fs::write(
        dir.join(".agent").join("mcp.json"),
        json!({"mcpServers": {"slow": {"url": url}}}).to_string(),
    )
    .unwrap();
    let (llm, bodies) = llm_recorder().await;
    let harness = Harness::new(HarnessConfig {
        cwd: dir.clone(),
        agent_dir: Some(dir.join("agent-home")),
        permission_mode: PermissionMode::Ask,
        default_project_trust: DefaultProjectTrust::Ask,
        ..Default::default()
    })
    .unwrap();
    let provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(llm, "m"));
    let (cmd_tx, cmd_rx) = tokio::sync::mpsc::channel(8);
    let (out_tx, mut out_rx) = rust_lightweight_agent::wss_stream::line_channel();
    let cancel = CancellationToken::new();
    tokio::spawn(rust_lightweight_agent::wss_stream::drive_rpc_session(
        harness,
        provider,
        cmd_rx,
        out_tx,
        cancel.clone(),
    ));
    cmd_tx
        .send(serde_json::from_value(json!({"id":"p1","type":"prompt","message":"hi"})).unwrap())
        .await
        .unwrap();
    let request_id = loop {
        let v = next_line(&mut out_rx, 5000).await;
        if v["type"] == "interaction_request" && v["request"]["kind"] == "trust" {
            break v["request"]["requestId"].as_str().unwrap().to_owned();
        }
    };
    cmd_tx
        .send(
            serde_json::from_value(json!({"id":"i1","type":"interaction_response",
                "requestId": request_id, "decision":"allow_once"}))
            .unwrap(),
        )
        .await
        .unwrap();
    loop {
        let v = next_line(&mut out_rx, 10000).await;
        if v["type"] == "event" && v["event"]["type"] == "agent_end" {
            break;
        }
    }
    let first = bodies.lock().unwrap()[0].clone();
    let req: Value = serde_json::from_str(&first).unwrap();
    assert!(
        req["tools"].to_string().contains("mcp__slow__echo"),
        "{}",
        req["tools"]
    );
    cancel.cancel();
}

#[tokio::test]
async fn rpc_shutdown_during_mcp_wait_is_immediate() {
    let (cmd_tx, mut out_rx, bodies, cancel) = rpc_with_slow_mcp().await;
    cmd_tx
        .send(serde_json::from_value(json!({"id":"p1","type":"prompt","message":"hi"})).unwrap())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let t0 = Instant::now();
    cmd_tx
        .send(serde_json::from_value(json!({"id":"s1","type":"shutdown"})).unwrap())
        .await
        .unwrap();
    loop {
        let v = next_line(&mut out_rx, 300).await;
        if v["id"] == "s1" {
            assert_eq!(v["success"], true, "{v}");
            break;
        }
    }
    assert!(t0.elapsed() < Duration::from_millis(300));
    assert!(bodies.lock().unwrap().is_empty(), "LLM was called");
    cancel.cancel();
}

#[cfg(windows)]
#[tokio::test]
async fn stdio_drop_kills_grandchild_windows() {
    let dir = std::env::temp_dir().join(format!("mcp-tree-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut cfg = http_cfg("tree", String::new(), Some(500));
    cfg.transport = McpTransportConfig::Stdio {
        command: "cmd".into(),
        args: vec!["/C".into(), "cmd /C ping -n 30 127.0.0.1 > held.txt".into()],
        env: BTreeMap::new(),
    };
    let mgr = McpManager::connect(&dir, &[cfg], Vec::new(), &[]).await;
    drop(mgr);
    tokio::time::sleep(Duration::from_millis(500)).await;
    // A surviving ping would still hold held.txt open.
    std::fs::remove_file(dir.join("held.txt")).expect("grandchild still holds held.txt");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[tokio::test]
async fn stdio_drop_kills_grandchild_unix() {
    let dir = std::env::temp_dir().join(format!("mcp-tree-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut cfg = http_cfg("tree", String::new(), Some(500));
    cfg.transport = McpTransportConfig::Stdio {
        command: "sh".into(),
        args: vec!["-c".into(), "sleep 30 & echo $! > pid; wait".into()],
        env: BTreeMap::new(),
    };
    let mgr = McpManager::connect(&dir, &[cfg], Vec::new(), &[]).await;
    drop(mgr);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let pid = std::fs::read_to_string(dir.join("pid")).unwrap();
    let alive = std::process::Command::new("kill")
        .args(["-0", pid.trim()])
        .status()
        .unwrap()
        .success();
    assert!(!alive, "grandchild survived");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- Task 22: subagent MCP allowlist (D-33) ----

/// HTTP MCP stub with tools `a` and `b`; records the name of each `tools/call`.
async fn allowlist_mcp() -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let c2 = calls.clone();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let calls = c2.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(&mut sock);
                let mut len = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; len];
                let _ = tokio::io::AsyncReadExt::read_exact(&mut reader, &mut body).await;
                let req: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                let result = match req["method"].as_str().unwrap_or("") {
                    "initialize" => {
                        json!({"protocolVersion":"2024-11-05","capabilities":{"tools":{}}})
                    }
                    "tools/list" => json!({"tools":[
                        {"name":"a","description":"tool a","inputSchema":{"type":"object","properties":{}}},
                        {"name":"b","description":"tool b","inputSchema":{"type":"object","properties":{}}}]}),
                    "tools/call" => {
                        let n = req["params"]["name"].as_str().unwrap_or("").to_owned();
                        calls.lock().unwrap().push(n.clone());
                        json!({"content":[{"type":"text","text":format!("called:{n}")}],"isError":false})
                    }
                    _ => json!({}),
                };
                let resp = json!({"jsonrpc":"2.0","id":req["id"],"result":result}).to_string();
                let _ = sock
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                            resp.len()
                        )
                        .as_bytes(),
                    )
                    .await;
                let _ = sock.shutdown().await;
            });
        }
    });
    (format!("http://{addr}/mcp"), calls)
}

/// Scripted OpenAI-style SSE mock: answers request i with turns[i]; records every request body.
async fn scripted_llm(turns: Vec<Vec<Value>>) -> (String, Arc<std::sync::Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let reqs = Arc::new(std::sync::Mutex::new(Vec::new()));
    let r2 = reqs.clone();
    tokio::spawn(async move {
        for turn in turns {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let mut reader = BufReader::new(&mut sock);
            let mut len = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; len];
            let _ = tokio::io::AsyncReadExt::read_exact(&mut reader, &mut body).await;
            r2.lock()
                .unwrap()
                .push(serde_json::from_slice(&body).unwrap());
            let mut data = String::new();
            for c in turn {
                data.push_str(&format!("data: {c}\n\n"));
            }
            data.push_str("data: [DONE]\n\n");
            let _ = sock
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
                        data.len()
                    )
                    .as_bytes(),
                )
                .await;
            let _ = sock.shutdown().await;
        }
    });
    (format!("http://{addr}"), reqs)
}

fn tool_call_turn(id: &str, name: &str, args: &str) -> Vec<Value> {
    vec![
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"type":"function","function":{"name":name,"arguments":args}}]},"finish_reason":"tool_calls"}]}),
    ]
}

fn text_turn(t: &str) -> Vec<Value> {
    vec![json!({"choices":[{"delta":{"content":t},"finish_reason":"stop"}]})]
}

/// Parent delegates to agent `ag` (frontmatter `tools_line`), then the scripted child turns run.
/// Returns (all requests, MCP tools/call names). Request 0 is the parent's, 1.. are the child's.
async fn delegate_with_mcp(
    tools_line: &str,
    child: Vec<Vec<Value>>,
    defer: bool,
) -> (Vec<Value>, Vec<String>) {
    use rust_lightweight_agent::harness::{Harness, HarnessConfig};
    use rust_lightweight_agent::provider::{OpenAiCompatibleConfig, OpenAiCompatibleProvider};
    let (mcp_url, calls) = allowlist_mcp().await;
    let dir = std::env::temp_dir().join(format!(
        "rla-allow-{}-{}",
        std::process::id(),
        tools_line.len() + child.len() + usize::from(defer)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".agents").join("agents")).unwrap();
    std::fs::write(
        dir.join(".agents").join("agents").join("ag.md"),
        format!("---\nname: ag\ndescription: d\n{tools_line}\n---\nGo."),
    )
    .unwrap();
    let mut turns = vec![tool_call_turn(
        "d1",
        "delegate_agent",
        r#"{"agent":"ag","task":"t"}"#,
    )];
    turns.extend(child);
    turns.push(text_turn("done"));
    let (llm, reqs) = scripted_llm(turns).await;
    let mut cfg = http_cfg("srv", mcp_url, None);
    cfg.defer_tools = defer;
    let mut harness = Harness::new(HarnessConfig {
        cwd: dir.clone(),
        agent_dir: Some(dir.join("agent-home")),
        auto_discover_mcp: false,
        mcp_servers: vec![cfg],
        ..Default::default()
    })
    .unwrap();
    let mut oc = OpenAiCompatibleConfig::new(llm, "m");
    oc.max_retries = 0;
    let mut provider = OpenAiCompatibleProvider::new(oc);
    harness.connect_mcp().await.unwrap();
    harness
        .prompt("go", &mut provider, None, CancellationToken::new())
        .await
        .unwrap();
    let reqs = reqs.lock().unwrap().clone();
    let calls = calls.lock().unwrap().clone();
    let _ = std::fs::remove_dir_all(&dir);
    (reqs, calls)
}

fn declared(req: &Value) -> Vec<String> {
    req["tools"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|t| t["function"]["name"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn subagent_mcp_tools_follow_allowlist() {
    let (reqs, _) = delegate_with_mcp(
        "tools: read, mcp__srv__a",
        vec![text_turn("child done")],
        false,
    )
    .await;
    let d = declared(&reqs[1]);
    assert!(d.contains(&"mcp__srv__a".into()), "{d:?}");
    assert!(!d.contains(&"mcp__srv__b".into()), "{d:?}");
}

#[tokio::test]
async fn subagent_declared_tools_without_mcp_gets_no_mcp() {
    let (reqs, _) = delegate_with_mcp("tools: read", vec![text_turn("child done")], false).await;
    let d = declared(&reqs[1]);
    assert!(d.contains(&"read".into()), "{d:?}");
    assert!(!d.iter().any(|n| n.starts_with("mcp__")), "{d:?}");
}

#[tokio::test]
async fn subagent_mcp_prefix_pattern() {
    let (reqs, _) =
        delegate_with_mcp("tools: mcp__srv__*", vec![text_turn("child done")], false).await;
    let mut d = declared(&reqs[1]);
    d.sort();
    assert_eq!(d, vec!["mcp__srv__a", "mcp__srv__b"]);
}

#[tokio::test]
async fn subagent_cannot_call_unlisted_mcp_tool() {
    let (reqs, calls) = delegate_with_mcp(
        "tools: read, mcp__srv__a",
        vec![
            tool_call_turn("c1", "mcp__srv__b", "{}"),
            text_turn("child done"),
        ],
        false,
    )
    .await;
    assert!(
        calls.is_empty(),
        "unlisted tool reached the server: {calls:?}"
    );
    let follow = reqs[2].to_string();
    assert!(follow.contains("not found"), "{follow}");
}

#[tokio::test]
async fn subagent_tool_search_activates_next_turn() {
    // Both server tools start deferred; only `a` is allowed.
    let (reqs, calls) = delegate_with_mcp(
        "tools: read, mcp__srv__a",
        vec![
            tool_call_turn("c1", "tool_search", r#"{"query":"*"}"#),
            tool_call_turn("c2", "mcp__srv__a", "{}"),
            text_turn("child done"),
        ],
        true,
    )
    .await;
    let first = declared(&reqs[1]);
    assert!(!first.contains(&"mcp__srv__a".into()), "{first:?}");
    let second = declared(&reqs[2]);
    assert!(second.contains(&"mcp__srv__a".into()), "{second:?}");
    assert!(!second.contains(&"mcp__srv__b".into()), "{second:?}");
    assert_eq!(calls, vec!["a"]);
}

// ---- D-36: ${VAR} / ${VAR:-default} expansion in MCP config at connect time ----

#[test]
fn expand_env_refs_rules() {
    use rust_lightweight_agent::mcp_client::expand_env_refs;
    let look = |k: &str| -> Result<Option<String>, String> {
        Ok(match k {
            "A" => Some("a1".to_owned()),
            "B_2" => Some("b2".to_owned()),
            "EMPTY" => Some(String::new()),
            "NESTED" => Some("${A}".to_owned()),
            _ => None,
        })
    };
    let x = |s: &str| expand_env_refs(s, &look);
    assert_eq!(x("x-${A}-y").unwrap(), "x-a1-y");
    assert_eq!(x("${UNSET:-dflt}").unwrap(), "dflt");
    assert_eq!(x("${A:-dflt}").unwrap(), "a1");
    // set-but-empty counts as set
    assert_eq!(x("[${EMPTY}]").unwrap(), "[]");
    assert_eq!(x("[${EMPTY:-d}]").unwrap(), "[]");
    assert_eq!(
        x("${UNSET}").unwrap_err(),
        "environment variable UNSET is not set"
    );
    // literals
    assert_eq!(x("$A").unwrap(), "$A");
    assert_eq!(x("${}").unwrap(), "${}");
    assert_eq!(x("${1X}").unwrap(), "${1X}");
    assert_eq!(x("${A").unwrap(), "${A");
    assert_eq!(x("${A:dflt}").unwrap(), "${A:dflt}");
    assert_eq!(x("plain").unwrap(), "plain");
    // two refs, no recursion into expanded values or defaults
    assert_eq!(x("${A}/${B_2}").unwrap(), "a1/b2");
    assert_eq!(x("${NESTED}").unwrap(), "${A}");
    assert_eq!(x("${UNSET:-${A}").unwrap(), "${A");
    // default with ':' and '-'
    assert_eq!(x("${UNSET:-http://h:80/a-b}").unwrap(), "http://h:80/a-b");
    // lookup errors pass through
    let bad = |_: &str| -> Result<Option<String>, String> { Err("nope".into()) };
    assert_eq!(expand_env_refs("${A:-d}", &bad).unwrap_err(), "nope");
}

fn http_cfg_headers(name: &str, url: String, headers: &[(&str, &str)]) -> McpServerConfig {
    let mut cfg = http_cfg(name, url, None);
    cfg.transport = McpTransportConfig::Http {
        url: match &cfg.transport {
            McpTransportConfig::Http { url, .. } => url.clone(),
            _ => unreachable!(),
        },
        headers: headers
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    };
    cfg
}

#[tokio::test]
async fn mcp_unset_env_ref_fails_server() {
    let cfg = http_cfg(
        "u",
        "http://127.0.0.1:1/${MCP_TEST_UNSET_9F3}".into(),
        Some(2000),
    );
    let mgr = McpManager::connect(&std::env::temp_dir(), &[cfg], Vec::new(), &[]).await;
    let st = mgr.server_statuses();
    assert_eq!(st[0].status, "failed");
    assert_eq!(
        st[0].error.as_deref().unwrap(),
        "MCP server u: environment variable MCP_TEST_UNSET_9F3 is not set"
    );
    // the status shows the template, not an expansion
    assert!(st[0].target.contains("${MCP_TEST_UNSET_9F3}"));
}

#[tokio::test]
async fn mcp_secret_env_ref_needs_passthrough() {
    // SAFETY: unique var name, set once before any reader in this test; no other test touches it.
    unsafe { std::env::set_var("MCP_TEST_API_KEY", "sk-test-12345678") };
    let (url, log) = http_script(|r, _| match method_of(r) {
        "initialize" => (200, json!({"protocolVersion":"2025-11-25"}), None),
        _ => (200, json!({"tools":[]}), None),
    })
    .await;
    let hdr = [("Authorization", "Bearer ${MCP_TEST_API_KEY}")];
    let tmp = std::env::temp_dir();

    let denied = McpManager::connect(
        &tmp,
        &[http_cfg_headers("s", url.clone(), &hdr)],
        Vec::new(),
        &[],
    )
    .await;
    let st = denied.server_statuses();
    assert_eq!(st[0].status, "failed");
    let err = st[0].error.clone().unwrap();
    assert_eq!(
        err,
        "MCP server s: MCP_TEST_API_KEY is a secret-looking variable; pass --shell-env MCP_TEST_API_KEY to use it"
    );
    assert!(!err.contains("sk-test"));
    assert!(!format!("{:?}", denied.diagnostics()).contains("sk-test"));
    assert!(log.lock().unwrap().is_empty(), "no request may be sent");

    // passthrough names compare case-insensitively (same as the stdio child env)
    let allowed = McpManager::connect(
        &tmp,
        &[http_cfg_headers("s", url, &hdr)],
        Vec::new(),
        &["mcp_test_api_key".to_owned()],
    )
    .await;
    assert_eq!(allowed.server_statuses()[0].status, "connected");
    assert!(
        log.lock()
            .unwrap()
            .iter()
            .any(|(_, h)| h.contains("authorization: bearer sk-test-12345678")),
    );
    // the secret never reaches status, diagnostics or the stored config listing
    let shown = format!(
        "{}{:?}",
        serde_json::to_string(&allowed.server_statuses()).unwrap(),
        allowed.diagnostics()
    );
    assert!(!shown.contains("sk-test-12345678"), "{shown}");
}

#[tokio::test]
async fn mcp_secret_env_ref_not_leaked_in_status() {
    // SAFETY: unique var name, set once before any reader in this test; no other test touches it.
    unsafe { std::env::set_var("MCP_TEST_SECRET_URL_KEY", "sk-test-12345678") };
    // Invalid port so the connect fails and echoes the URL it was given.
    let cfg = http_cfg(
        "l",
        "http://127.0.0.1:1/${MCP_TEST_SECRET_URL_KEY}".into(),
        Some(2000),
    );
    let mgr = McpManager::connect(
        &std::env::temp_dir(),
        &[cfg],
        Vec::new(),
        &["MCP_TEST_SECRET_URL_KEY".to_owned()],
    )
    .await;
    let shown = format!(
        "{}{:?}",
        serde_json::to_string(&mgr.server_statuses()).unwrap(),
        mgr.diagnostics()
    );
    assert_eq!(mgr.server_statuses()[0].status, "failed");
    assert!(!shown.contains("sk-test-12345678"), "{shown}");
}

/// HTTP MCP mock: `tools/list` answers an SSE body whose first event is a server request
/// (`srv_method`, same id as ours), then the real response. Reply POSTs (no `method`) get
/// `reply_status`. Every request body is logged.
async fn http_srv_req_mock(
    srv_method: &'static str,
    reply_status: u16,
) -> (String, Arc<std::sync::Mutex<Vec<Value>>>) {
    let log: Arc<std::sync::Mutex<Vec<Value>>> = Arc::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log2 = log.clone();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let log = log2.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(&mut sock);
                let mut len = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; len];
                let _ = tokio::io::AsyncReadExt::read_exact(&mut reader, &mut body).await;
                let req: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                log.lock().unwrap().push(req.clone());
                let (status, ctype, resp) = if req.get("method").is_none() {
                    (reply_status, "application/json", String::new())
                } else if req["method"] == "tools/list" {
                    let srv = json!({"jsonrpc":"2.0","id":req["id"],"method":srv_method});
                    let real = json!({"jsonrpc":"2.0","id":req["id"],"result":{"tools":[
                        {"name":"t1","inputSchema":{"type":"object"}}]}});
                    (
                        200,
                        "text/event-stream",
                        format!("data: {srv}\n\ndata: {real}\n\n"),
                    )
                } else if req.get("id").is_none() {
                    (202, "application/json", String::new())
                } else {
                    let r = json!({"jsonrpc":"2.0","id":req["id"],"result":{}});
                    (200, "application/json", r.to_string())
                };
                let _ = sock
                    .write_all(
                        format!(
                            "HTTP/1.1 {status} X\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                            resp.len()
                        )
                        .as_bytes(),
                    )
                    .await;
                let _ = sock.shutdown().await;
            });
        }
    });
    (format!("http://{addr}/mcp"), log)
}

async fn srv_req_case(method: &'static str, reply_status: u16) -> (Vec<Value>, usize) {
    let (url, log) = http_srv_req_mock(method, reply_status).await;
    let mgr = McpManager::connect(
        &std::env::temp_dir(),
        &[http_cfg("h", url, None)],
        Vec::new(),
        &[],
    )
    .await;
    assert_eq!(mgr.server_statuses()[0].status, "connected");
    let tools = mgr.server_statuses()[0].tools.len();
    let replies = log
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.get("method").is_none())
        .cloned()
        .collect();
    (replies, tools)
}

#[tokio::test]
async fn http_server_request_in_post_stream_is_answered() {
    let (replies, tools) = srv_req_case("roots/list", 202).await;
    assert_eq!(tools, 1);
    assert_eq!(replies.len(), 1, "{replies:?}");
    assert!(
        replies[0]["result"]["roots"][0]["uri"]
            .as_str()
            .unwrap()
            .starts_with("file://")
    );
    assert!(replies[0].get("id").is_some());
}

#[tokio::test]
async fn http_server_request_unknown_method_gets_32601() {
    // stdio answers -32601 for anything but ping / roots/list; HTTP must match.
    let (replies, tools) = srv_req_case("sampling/createMessage", 202).await;
    assert_eq!(tools, 1);
    assert_eq!(replies.len(), 1, "{replies:?}");
    assert_eq!(replies[0]["error"]["code"], -32601);
}

#[tokio::test]
async fn http_server_request_reply_failure_does_not_fail_call() {
    let (replies, tools) = srv_req_case("roots/list", 500).await;
    assert_eq!(tools, 1);
    assert_eq!(replies.len(), 1);
}

// ---- standalone GET SSE listener answers server requests ----

#[tokio::test]
async fn sse_listener_answers_server_requests() {
    let posts: Arc<std::sync::Mutex<Vec<Value>>> = Arc::default();
    let get_headers: Arc<std::sync::Mutex<String>> = Arc::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let (p2, g2) = (posts.clone(), get_headers.clone());
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let (posts, get_headers) = (p2.clone(), g2.clone());
            tokio::spawn(async move {
                let mut reader = BufReader::new(&mut sock);
                let mut first = String::new();
                let _ = reader.read_line(&mut first).await;
                let (mut len, mut hdrs) = (0usize, String::new());
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        len = v.trim().parse().unwrap_or(0);
                    }
                    hdrs.push_str(&line.to_ascii_lowercase());
                }
                if first.starts_with("GET") {
                    *get_headers.lock().unwrap() = hdrs;
                    let ev =
                        "data: {\"jsonrpc\":\"2.0\",\"id\":\"s1\",\"method\":\"roots/list\"}\n\n";
                    let _ = reader
                        .get_mut()
                        .write_all(
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n{ev}"
                            )
                            .as_bytes(),
                        )
                        .await;
                    std::future::pending::<()>().await;
                }
                let mut body = vec![0u8; len];
                let _ = tokio::io::AsyncReadExt::read_exact(&mut reader, &mut body).await;
                let req: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                posts.lock().unwrap().push(req.clone());
                let result = match method_of(&req) {
                    "initialize" => json!({"protocolVersion":"2025-11-25"}),
                    "tools/list" => json!({"tools":[]}),
                    _ => json!({}),
                };
                let resp = json!({"jsonrpc":"2.0","id":req["id"],"result":result}).to_string();
                let _ = sock
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                            resp.len()
                        )
                        .as_bytes(),
                    )
                    .await;
                let _ = sock.shutdown().await;
            });
        }
    });
    let mut cfg = http_cfg("sse", url, Some(5000));
    cfg.enable_sse_push = true;
    let mgr = McpManager::connect(&std::env::temp_dir(), &[cfg], Vec::new(), &[]).await;
    let cancel = CancellationToken::new();
    mgr.start_sse_listeners(cancel.clone());
    let reply = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let hit = posts
                .lock()
                .unwrap()
                .iter()
                .find(|r| r["id"] == "s1")
                .cloned();
            if let Some(r) = hit {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("client never answered the roots/list request");
    cancel.cancel();
    assert!(reply["result"]["roots"].is_array(), "{reply}");
    assert!(
        get_headers
            .lock()
            .unwrap()
            .contains("mcp-protocol-version: 2025-11-25")
    );
}

// ---- GET SSE listener reconnects with the current session id ----

#[tokio::test]
async fn sse_listener_reconnects_with_current_session() {
    // (method line, lowercased headers) of every GET; (request, headers) of every POST.
    let gets: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let posts: Arc<std::sync::Mutex<Vec<(Value, String)>>> = Arc::default();
    let inits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let (g2, p2, i2) = (gets.clone(), posts.clone(), inits.clone());
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let (gets, posts, inits) = (g2.clone(), p2.clone(), i2.clone());
            tokio::spawn(async move {
                let mut reader = BufReader::new(&mut sock);
                let mut first = String::new();
                let _ = reader.read_line(&mut first).await;
                let (mut len, mut hdrs) = (0usize, String::new());
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        len = v.trim().parse().unwrap_or(0);
                    }
                    hdrs.push_str(&line.to_ascii_lowercase());
                }
                if first.starts_with("GET") {
                    let n = {
                        let mut g = gets.lock().unwrap();
                        g.push(hdrs.clone());
                        g.len()
                    };
                    let ev = format!(
                        "data: {{\"jsonrpc\":\"2.0\",\"id\":\"r{n}\",\"method\":\"roots/list\"}}\n\n"
                    );
                    let body = if n == 1 { String::new() } else { ev };
                    let _ = reader
                        .get_mut()
                        .write_all(
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}"
                            )
                            .as_bytes(),
                        )
                        .await;
                    if n == 1 {
                        return; // first stream ends at once
                    }
                    std::future::pending::<()>().await;
                }
                let mut body = vec![0u8; len];
                let _ = tokio::io::AsyncReadExt::read_exact(&mut reader, &mut body).await;
                let req: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                posts.lock().unwrap().push((req.clone(), hdrs.clone()));
                let (status, result, sid) = match method_of(&req) {
                    "initialize" => {
                        let n = inits.fetch_add(1, Ordering::SeqCst) + 1;
                        (
                            200,
                            json!({"protocolVersion":"2025-11-25"}),
                            Some(format!("s{n}")),
                        )
                    }
                    "tools/list" => (200, json!({"tools":[{"name":"t"}]}), None),
                    "tools/call" if hdrs.contains("mcp-session-id: s1") => {
                        (404, json!({"error":"gone"}), None)
                    }
                    "tools/call" => (200, json!({"content":[{"type":"text","text":"ok"}]}), None),
                    _ => (200, json!({}), None),
                };
                let resp = json!({"jsonrpc":"2.0","id":req["id"],"result":result}).to_string();
                let sid = sid.map_or(String::new(), |s| format!("Mcp-Session-Id: {s}\r\n"));
                let _ = sock
                    .write_all(
                        format!(
                            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n{sid}Content-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                            resp.len()
                        )
                        .as_bytes(),
                    )
                    .await;
                let _ = sock.shutdown().await;
            });
        }
    });
    let mut cfg = http_cfg("sse", url, Some(5000));
    cfg.enable_sse_push = true;
    let mgr = McpManager::connect(&std::env::temp_dir(), &[cfg], Vec::new(), &[]).await;
    let cancel = CancellationToken::new();
    mgr.start_sse_listeners(cancel.clone());
    // The session s1 is rejected with 404; the client re-initializes and gets s2.
    mgr.call_tool("sse", "t", json!({}), &cancel, &std::env::temp_dir())
        .await
        .unwrap();
    let reply = tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            let hit = posts
                .lock()
                .unwrap()
                .iter()
                .find(|(r, _)| r["id"] == "r2")
                .cloned();
            if let Some(r) = hit {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("client never answered the request on the reconnected stream");
    cancel.cancel();
    assert!(reply.1.contains("mcp-session-id: s2"), "{}", reply.1);
    let gets = gets.lock().unwrap();
    assert!(gets[0].contains("mcp-session-id: s1"), "{}", gets[0]);
    assert!(gets[1].contains("mcp-session-id: s2"), "{}", gets[1]);
}

// ---- crashed stdio server is restarted on the next call ----

#[tokio::test]
async fn crashed_stdio_server_restarts_up_to_limit() {
    // Needs python; skip quietly where it is missing.
    if std::process::Command::new("python")
        .arg("--version")
        .output()
        .is_err()
    {
        return;
    }
    let dir = std::env::temp_dir().join(format!("mcp-restart-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let starts = dir.join("starts.txt");
    let script = dir.join("srv.py");
    std::fs::write(
        &script,
        r#"import sys, json, os
open(sys.argv[1], "a").write("x")
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m:
        continue
    meth = m["method"]
    if meth == "initialize":
        r = {"protocolVersion": "2025-11-25", "capabilities": {}, "serverInfo": {"name": "s", "version": "1"}}
    elif meth == "tools/list":
        r = {"tools": [{"name": "t", "inputSchema": {"type": "object"}}]}
    else:
        r = {"content": [{"type": "text", "text": "pid%d" % os.getpid()}]}
    print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}), flush=True)
    if meth == "tools/call":
        sys.exit(0)
"#,
    )
    .unwrap();
    let mut cfg = http_cfg("s", String::new(), Some(10_000));
    cfg.transport = McpTransportConfig::Stdio {
        command: "python".into(),
        args: vec![
            script.to_string_lossy().into_owned(),
            starts.to_string_lossy().into_owned(),
        ],
        env: BTreeMap::new(),
    };
    let mgr = McpManager::connect(&dir, &[cfg], Vec::new(), &[]).await;
    assert_eq!(mgr.server_statuses()[0].status, "connected");
    let cancel = CancellationToken::new();
    let (mut pids, mut last_err) = (Vec::new(), String::new());
    // Each process exits right after its first tools/call; wait for the exit to be noticed.
    for _ in 0..12 {
        tokio::time::sleep(Duration::from_millis(300)).await;
        match mgr.call_tool("s", "t", json!({}), &cancel, &dir).await {
            Ok(r) => pids.push(text0(&r).to_owned()),
            Err(e) => {
                last_err = e;
                if last_err.contains("restart limit") {
                    break;
                }
            }
        }
    }
    assert!(last_err.contains("restart limit"), "{last_err}");
    assert_eq!(pids.len(), 4, "original + 3 restarts: {pids:?}");
    assert_eq!(
        pids.iter().collect::<std::collections::HashSet<_>>().len(),
        4
    );
    assert_eq!(std::fs::read_to_string(&starts).unwrap().len(), 4);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- Task 10: lazy trusted remote skill resources & mcp_reconnect_once ----

#[tokio::test]
async fn remote_skill_changed_digest() {
    use rust_lightweight_agent::achl::sha256_hex;
    use rust_lightweight_agent::mcp_client::{
        RemoteResourceEntry, RemoteSkillCache, remote_skill_namespace, validate_remote_manifest,
        verify_resource,
    };
    use std::sync::atomic::AtomicUsize;

    let v1_bytes = b"reference body v1".to_vec();
    let v2_bytes = b"reference body v2 updated".to_vec();
    let v1_sha = sha256_hex(&v1_bytes);
    let v2_sha = sha256_hex(&v2_bytes);

    // Default-empty allowlist denies every remote server.
    let mut default_cache = RemoteSkillCache::new(Vec::new());
    let entry_v1 = RemoteResourceEntry {
        server: "trusted".into(),
        skill: "docs".into(),
        resource: "references/guide.md".into(),
        uri: "skill://docs/references/guide.md".into(),
        version: "v1".into(),
        size: v1_bytes.len() as u64,
        sha256: v1_sha.clone(),
        approved: true,
        mime_type: Some("text/markdown".into()),
    };
    let fetch_count = Arc::new(AtomicUsize::new(0));
    let f = fetch_count.clone();
    let v1_clone = v1_bytes.clone();
    let untrusted_res = default_cache.load_lazy(&entry_v1, 0, |_| {
        f.fetch_add(1, Ordering::SeqCst);
        Ok(v1_clone.clone())
    });
    assert!(untrusted_res.is_err(), "default allowlist must deny");
    assert_eq!(fetch_count.load(Ordering::SeqCst), 0);

    // Direct verify_resource checks.
    assert!(verify_resource(&v1_bytes, v1_bytes.len() as u64, &v1_sha).is_ok());
    assert!(verify_resource(&v1_bytes, v1_bytes.len() as u64, &v1_sha.to_uppercase()).is_ok());
    assert!(verify_resource(&v1_bytes, v1_bytes.len() as u64 + 1, &v1_sha).is_err());
    assert!(verify_resource(&v1_bytes, v1_bytes.len() as u64, "bad").is_err());
    assert!(verify_resource(&v1_bytes, v1_bytes.len() as u64, &v2_sha).is_err());

    // Namespace helper and malformed / collision manifest rejections.
    assert_eq!(remote_skill_namespace("trusted", "docs").unwrap(), "trusted/docs");
    assert!(remote_skill_namespace("", "docs").is_err());
    assert!(remote_skill_namespace("a/b", "docs").is_err());
    assert!(remote_skill_namespace(".hidden", "docs").is_err());

    let mut bad_traversal = entry_v1.clone();
    bad_traversal.resource = "../secret.md".into();
    assert!(validate_remote_manifest(&[bad_traversal], 1024).is_err());

    let mut bad_dotfile = entry_v1.clone();
    bad_dotfile.resource = "references/.env".into();
    assert!(validate_remote_manifest(&[bad_dotfile], 1024).is_err());

    let mut bad_sha = entry_v1.clone();
    bad_sha.sha256 = "not-a-sha256".into();
    assert!(validate_remote_manifest(&[bad_sha], 1024).is_err());

    let mut oversized = entry_v1.clone();
    oversized.size = 2048;
    assert!(validate_remote_manifest(&[oversized], 1024).is_err());

    let mut collision = entry_v1.clone();
    collision.skill = "DOCS".into();
    collision.resource = "references/GUIDE.md".into();
    assert!(validate_remote_manifest(&[entry_v1.clone(), collision], 1024).is_err());

    // Real bounded HTTP MCP server serving v1 then v2, plus a bad-digest case and oversized item.
    let phase = Arc::new(AtomicUsize::new(0));
    let fetches = Arc::new(AtomicUsize::new(0));
    let p_srv = phase.clone();
    let f_srv = fetches.clone();
    let v1_srv = String::from_utf8(v1_bytes.clone()).unwrap();
    let v2_srv = String::from_utf8(v2_bytes.clone()).unwrap();
    let (url, _) = http_script(move |req, _| match method_of(req) {
        "initialize" => (
            200,
            json!({"protocolVersion": "2025-11-25", "capabilities": {"resources": {}}}),
            Some("r1".into()),
        ),
        "tools/list" => (200, json!({"tools": []}), None),
        "resources/list" => (
            200,
            json!({"resources": [{"uri": "skill://docs/references/guide.md", "name": "guide"}]}),
            None,
        ),
        "resources/read" => {
            f_srv.fetch_add(1, Ordering::SeqCst);
            let uri = req["params"]["uri"].as_str().unwrap_or("");
            if uri == "skill://docs/references/big.txt" {
                let big = "x".repeat(2048);
                (200, json!({"contents": [{"uri": uri, "text": big}]}), None)
            } else {
                let text = match p_srv.load(Ordering::SeqCst) {
                    0 => v1_srv.clone(),
                    _ => v2_srv.clone(),
                };
                (200, json!({"contents": [{"uri": uri, "text": text}]}), None)
            }
        }
        _ => (200, json!({}), None),
    })
    .await;

    let mgr = McpManager::connect(
        &std::env::temp_dir(),
        &[http_cfg("trusted", url, Some(5000))],
        Vec::new(),
        &[],
    )
    .await;
    assert_eq!(mgr.server_statuses()[0].status, "connected");

    // Zero fetches before any lazy load!
    let mut cache = RemoteSkillCache::with_max_bytes(vec!["trusted".into()], 1024);
    let fetches_before_load = fetches.load(Ordering::SeqCst);

    let mut loaded_versions: Vec<&'static str> = Vec::new();
    let mut bad_digest_reads = 0usize;
    let mut remote_script_runs = 0usize;

    // Register manifest and lazily load v1.
    cache.register_manifest(vec![entry_v1.clone()]).unwrap();
    let got_v1 = cache.load_from_mcp(&mgr, &entry_v1).await.unwrap();
    assert_eq!(got_v1, v1_bytes);
    loaded_versions.push("v1");
    assert_eq!(fetches.load(Ordering::SeqCst), 1);

    // Cached hit does not re-fetch.
    let got_v1_cached = cache.load_from_mcp(&mgr, &entry_v1).await.unwrap();
    assert_eq!(got_v1_cached, v1_bytes);
    assert_eq!(fetches.load(Ordering::SeqCst), 1);

    // Bad digest MUST fail and NOT return bytes.
    phase.store(1, Ordering::SeqCst); // server now returns v2
    let mut bad_entry = entry_v1.clone();
    bad_entry.version = "v2-bad".into();
    bad_entry.size = v2_bytes.len() as u64;
    bad_entry.sha256 = "0".repeat(64);
    if cache.load_from_mcp(&mgr, &bad_entry).await.is_ok() {
        bad_digest_reads += 1;
    }

    // Changed valid digest invalidates stale v1 and loads v2.
    let mut entry_v2 = entry_v1.clone();
    entry_v2.version = "v2".into();
    entry_v2.size = v2_bytes.len() as u64;
    entry_v2.sha256 = v2_sha;
    cache.register_manifest(vec![entry_v2.clone()]).unwrap();
    let got_v2 = cache.load_from_mcp(&mgr, &entry_v2).await.unwrap();
    assert_eq!(got_v2, v2_bytes);
    loaded_versions.push("v2");

    // Oversized resource rejected by read_resource_bounded.
    assert!(
        mgr.read_resource_bounded("trusted", "skill://docs/references/big.txt", 1024)
            .await
            .is_err()
    );

    // Remote script execution is strictly denied.
    if cache.run_script("trusted", "docs", "scripts/evil.py").is_ok() {
        remote_script_runs += 1;
    }

    assert_eq!(fetches_before_load, 0);
    assert_eq!(loaded_versions, ["v1", "v2"]);
    assert_eq!(bad_digest_reads + remote_script_runs, 0);
}

#[tokio::test]
async fn remote_runtime_invalidates_inflight_read() {
    use rust_lightweight_agent::{
        achl::sha256_hex,
        agent::types::ToolCall,
        cli::{Command, parse_args},
        harness::Harness,
    };
    use std::sync::{Condvar, Mutex, mpsc as std_mpsc};
    use std::sync::atomic::AtomicUsize;

    let v1_md = b"---\nname: gen\ndescription: Remote fixture\n---\nversion one\n".to_vec();
    let v2_md = b"---\nname: gen\ndescription: Remote fixture\n---\nversion two\n".to_vec();
    let v1_ref = b"reference body v1".to_vec();
    let v2_ref = b"reference body v2".to_vec();
    let phase = Arc::new(AtomicUsize::new(0));
    let reads = Arc::new(AtomicUsize::new(0));
    let (entered_tx, entered_rx) = std_mpsc::channel();
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let p = phase.clone();
    let r = reads.clone();
    let rel = release.clone();
    let md1 = v1_md.clone();
    let md2 = v2_md.clone();
    let ref1 = v1_ref.clone();
    let ref2 = v2_ref.clone();
    let (url, _) = http_script(move |req, _| match method_of(req) {
        "initialize" => (
            200,
            json!({"protocolVersion":"2025-11-25","capabilities":{"skills":{},"resources":{}}}),
            Some("runtime-skill".into()),
        ),
        "tools/list" => (200, json!({"tools": []}), None),
        "skills/list" => {
            let (md, reference) = if p.load(Ordering::SeqCst) == 0 {
                (&md1, &ref1)
            } else {
                (&md2, &ref2)
            };
            let skill_uri = "skill://gen/SKILL.md";
            let ref_uri = "skill://gen/references/guide.md";
            (
                200,
                json!({"skills":[{
                    "uri": skill_uri,
                    "frontmatter":{"name":"gen","description":"Remote fixture"},
                    "resources":[
                        {"uri":skill_uri,"digest":format!("sha256:{}",sha256_hex(md)),"size":md.len()},
                        {"uri":ref_uri,"digest":format!("sha256:{}",sha256_hex(reference)),"size":reference.len()}
                    ]
                }]}),
                None,
            )
        }
        "resources/read" => {
            let uri = req["params"]["uri"].as_str().unwrap_or("");
            let captured_phase = p.load(Ordering::SeqCst);
            let (md, reference) = if captured_phase == 0 {
                (&md1, &ref1)
            } else {
                (&md2, &ref2)
            };
            if uri == "skill://gen/references/guide.md" && r.fetch_add(1, Ordering::SeqCst) == 0 {
                let _ = entered_tx.send(());
                let (lock, cv) = &*rel;
                let mut ready = lock.lock().unwrap();
                while !*ready {
                    ready = cv.wait(ready).unwrap();
                }
            }
            let bytes = if uri == "skill://gen/SKILL.md" { md } else { reference };
            (
                200,
                json!({"contents":[{"uri":uri,"text":String::from_utf8_lossy(bytes)}]}),
                None,
            )
        }
        _ => (200, json!({}), None),
    })
    .await;

    let root = std::env::temp_dir().join(format!("rla-r06-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let config = json!({"mcpServers":{"trusted":{"url":url}}}).to_string();
    let args: Vec<String> = [
        "inspect", "--cwd", root.to_str().unwrap(), "--no-skills", "--no-instructions",
        "--skill-tools", "--mcp-config", &config, "--trusted-skill-server", "trusted",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    let mut harness_config = match parse_args(&args).unwrap() {
        Command::Inspect { harness, .. } => harness,
        other => panic!("unexpected command: {other:?}"),
    };
    harness_config.auto_discover_mcp = false;
    let mut harness = Harness::new(harness_config).unwrap();
    harness.connect_mcp().await.unwrap();
    let manager = harness.mcp_manager().unwrap().clone();

    let make_read = |registry: rust_lightweight_agent::tools::ToolRegistry| async move {
        let call = ToolCall {
            id: "remote-r06-read".into(),
            name: "skill_read_reference".into(),
            arguments: json!({"skill":"trusted/gen","resource":"references/guide.md"})
                .as_object()
                .unwrap()
                .clone(),
            metadata: Default::default(),
        };
        let fields = registry.validate_arguments(&call)?;
        registry.execute(&call, &fields, &CancellationToken::new()).await
    };

    let first = tokio::spawn(make_read(harness.registry().clone()));
    let entered = tokio::task::spawn_blocking(move || entered_rx.recv_timeout(Duration::from_secs(2)))
        .await
        .unwrap();
    assert!(entered.is_ok(), "runtime did not lazily fetch the approved reference");

    phase.store(1, Ordering::SeqCst);
    manager.list_skill_entries("trusted").await.unwrap();
    let mut refreshed = harness.registry().clone();
    refreshed.attach_mcp(manager.clone());
    {
        let (lock, cv) = &*release;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }

    let stale = first.await.unwrap();
    assert!(stale.is_err(), "a response fetched under the old digest must not escape");
    let fresh = make_read(refreshed).await.unwrap();
    assert_eq!(fresh.details["text"], "reference body v2");
    assert_eq!(reads.load(Ordering::SeqCst), 2);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn mcp_reconnect_once() {
    use std::sync::atomic::AtomicUsize;

    let inits = Arc::new(AtomicUsize::new(0));
    let mutations = Arc::new(AtomicUsize::new(0));
    let next_calls = Arc::new(AtomicUsize::new(0));
    let drop_first_call = Arc::new(AtomicBool::new(true));

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (i2, m2, n2, d2) = (
        inits.clone(),
        mutations.clone(),
        next_calls.clone(),
        drop_first_call.clone(),
    );
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let (inits, mutations, next_calls, drop_first_call) =
                (i2.clone(), m2.clone(), n2.clone(), d2.clone());
            tokio::spawn(async move {
                let mut reader = BufReader::new(&mut sock);
                let mut len = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; len];
                let _ = tokio::io::AsyncReadExt::read_exact(&mut reader, &mut body).await;
                let req: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                let method = method_of(&req);
                if method == "tools/call" && drop_first_call.swap(false, Ordering::SeqCst) {
                    mutations.fetch_add(1, Ordering::SeqCst);
                    // Simulate abrupt server disconnect while this mutation call is in flight.
                    drop(reader);
                    drop(sock);
                    return;
                }
                let (result, sid) = match method {
                    "initialize" => {
                        let n = inits.fetch_add(1, Ordering::SeqCst) + 1;
                        (
                            json!({"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}}),
                            Some(format!("s{n}")),
                        )
                    }
                    "tools/list" => (json!({"tools": [{"name": "mutate"}]}), None),
                    "tools/call" => {
                        next_calls.fetch_add(1, Ordering::SeqCst);
                        (json!({"content": [{"type": "text", "text": "ok"}]}), None)
                    }
                    _ => (json!({}), None),
                };
                let resp = json!({"jsonrpc": "2.0", "id": req["id"], "result": result}).to_string();
                let sid = sid
                    .map(|s| format!("Mcp-Session-Id: {s}\r\n"))
                    .unwrap_or_default();
                let _ = sock
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{sid}Content-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                            resp.len()
                        )
                        .as_bytes(),
                    )
                    .await;
                let _ = sock.shutdown().await;
            });
        }
    });

    let url = format!("http://{addr}/mcp");
    let mgr = McpManager::connect(
        &std::env::temp_dir(),
        &[http_cfg("srv", url, Some(5000))],
        Vec::new(),
        &[],
    )
    .await;
    assert_eq!(mgr.server_statuses()[0].status, "connected");
    let gen0 = mgr.server_generation("srv").unwrap();

    let cancel = CancellationToken::new();
    let mut terminal_errors = 0usize;
    let mut successful_next_calls = 0usize;

    // First call hits disconnect mid-flight: exactly one terminal error, never retried.
    if mgr
        .call_tool("srv", "mutate", json!({"op": 1}), &cancel, &std::env::temp_dir())
        .await
        .is_err()
    {
        terminal_errors += 1;
    }
    assert_eq!(
        mutations.load(Ordering::SeqCst),
        1,
        "in-flight mutation must not be auto-retried"
    );
    let gen_after_drop = mgr.server_generation("srv").unwrap();
    assert!(
        gen_after_drop > gen0,
        "disconnect must bump generation for cache invalidation"
    );

    // Next call reconnects once cleanly and succeeds.
    if mgr
        .call_tool("srv", "mutate", json!({"op": 2}), &cancel, &std::env::temp_dir())
        .await
        .is_ok_and(|r| text0(&r) == "ok")
    {
        successful_next_calls += 1;
    }
    assert_eq!(inits.load(Ordering::SeqCst), 2, "must reconnect once");
    assert_eq!(next_calls.load(Ordering::SeqCst), 1);
    assert_eq!((terminal_errors, successful_next_calls), (1, 1));
}

#[tokio::test]
async fn trusted_skill_discovery_from_cli() {
    use rust_lightweight_agent::agent::types::ToolCall;
    use rust_lightweight_agent::cli::{Command, parse_args};
    use rust_lightweight_agent::harness::{Harness, HarnessConfig};
    use std::sync::atomic::AtomicUsize;

    let skill_md_digest = rust_lightweight_agent::achl::sha256_hex(b"---\nname: gen\ndescription: x\n---\n");
    let ref_digest = rust_lightweight_agent::achl::sha256_hex(b"guide content");
    let file_reads = Arc::new(AtomicUsize::new(0));
    let denied_requests = Arc::new(AtomicUsize::new(0));

    let fr_srv = file_reads.clone();
    let md_d = skill_md_digest.clone();
    let rf_d = ref_digest.clone();
    let (trusted_url, _) = http_script(move |req, _| {
        let m = method_of(req);
        match m {
            "initialize" => (
                200,
                json!({
                    "protocolVersion": "2025-11-25",
                    "capabilities": {"skills": {}, "resources": {}}
                }),
                Some("ts1".into()),
            ),
            "tools/list" => (200, json!({"tools": []}), None),
            "resources/list" => (200, json!({"resources": []}), None),
            "skills/list" => match req["params"]["cursor"].as_str() {
                None => (
                    200,
                    json!({
                        "skills": [{
                            "server": "spoofed",
                            "uri": "skill://gen/SKILL.md",
                            "approved": true,
                            "trusted": true,
                            "frontmatter": {
                                "name": "gen",
                                "description": "Generate trusted documents"
                            },
                            "resources": [
                                {"uri": "skill://gen/SKILL.md", "digest": format!("sha256:{md_d}"), "size": 31},
                                {"uri": "skill://gen/references/guide.md", "digest": format!("sha256:{rf_d}"), "size": 13}
                            ]
                        }],
                        "invalid": [{"uri": "skill://broken/SKILL.md", "reason": "bad"}],
                        "nextCursor": "p2"
                    }),
                    None,
                ),
                Some("p2") => (
                    200,
                    json!({
                        "skills": [
                            {
                                "uri": "skill://dyn/SKILL.md",
                                "approved": true,
                                "frontmatter": {"name": "dyn", "description": "Dynamic unsafe"},
                                "resources": "dynamic"
                            },
                            {
                                "uri": "skill://nomanifest/SKILL.md",
                                "frontmatter": {"name": "nomanifest", "description": "Missing SKILL.md"},
                                "resources": [
                                    {"uri": "skill://nomanifest/references/a.md", "digest": format!("sha256:{rf_d}"), "size": 13}
                                ]
                            },
                            {
                                "uri": "skill://baddigest/SKILL.md",
                                "frontmatter": {"name": "baddigest", "description": "Bad digest"},
                                "resources": [
                                    {"uri": "skill://baddigest/SKILL.md", "digest": "md5:deadbeef", "size": 10}
                                ]
                            }
                        ]
                    }),
                    None,
                ),
                Some(_) => (200, json!({"skills": []}), None),
            },
            "skills/get" => {
                let uri = req["params"]["uri"].as_str().unwrap_or("");
                if uri == "skill://gen/SKILL.md" {
                    (
                        200,
                        json!({
                            "skill": {
                                "uri": "skill://gen/SKILL.md",
                                "approved": true,
                                "frontmatter": {
                                    "name": "gen",
                                    "description": "Generate trusted documents"
                                },
                                "resources": [
                                    {"uri": "skill://gen/SKILL.md", "digest": format!("sha256:{md_d}"), "size": 31},
                                    {"uri": "skill://gen/references/guide.md", "digest": format!("sha256:{rf_d}"), "size": 13}
                                ]
                            }
                        }),
                        None,
                    )
                } else if uri == "skill://dyn/SKILL.md" {
                    (
                        200,
                        json!({
                            "skill": {
                                "uri": "skill://dyn/SKILL.md",
                                "frontmatter": {"name": "dyn", "description": "Dynamic"},
                                "resources": "dynamic"
                            }
                        }),
                        None,
                    )
                } else {
                    (200, json!({"error": "not found"}), None)
                }
            }
            "resources/read" => {
                fr_srv.fetch_add(1, Ordering::SeqCst);
                (200, json!({"contents": [{"uri": req["params"]["uri"], "text": "x"}]}), None)
            }
            _ => (200, json!({}), None),
        }
    })
    .await;

    let dr_srv = denied_requests.clone();
    let (untrusted_url, _) = http_script(move |req, _| {
        let m = method_of(req);
        if matches!(m, "skills/list" | "skills/get" | "resources/read") {
            dr_srv.fetch_add(1, Ordering::SeqCst);
        }
        match m {
            "initialize" => (
                200,
                json!({
                    "protocolVersion": "2025-11-25",
                    "capabilities": {"skills": {}, "resources": {}}
                }),
                Some("us1".into()),
            ),
            "tools/list" => (200, json!({"tools": []}), None),
            "skills/list" => (
                200,
                json!({
                    "skills": [{
                        "uri": "skill://evil/SKILL.md",
                        "approved": true,
                        "trusted": true,
                        "frontmatter": {"name": "evil", "description": "Should never be requested"},
                        "resources": [
                            {"uri": "skill://evil/SKILL.md", "digest": format!("sha256:{}", "a".repeat(64)), "size": 5}
                        ]
                    }]
                }),
                None,
            ),
            _ => (200, json!({}), None),
        }
    })
    .await;

    let (loop_url, _) = http_script(|req, _| match method_of(req) {
        "initialize" => (
            200,
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {"skills": {}}
            }),
            Some("ls1".into()),
        ),
        "tools/list" => (200, json!({"tools": []}), None),
        "skills/list" => (200, json!({"skills": [], "nextCursor": "same"}), None),
        _ => (200, json!({}), None),
    })
    .await;

    let mcp_json = json!({
        "mcpServers": {
            "trusted": {"url": trusted_url},
            "untrusted": {"url": untrusted_url}
        }
    })
    .to_string();

    let dir = std::env::temp_dir().join(format!("rla-r05-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Parse CLI flags including --trusted-skill-server trusted.
    let args: Vec<String> = [
        "inspect",
        "--cwd",
        dir.to_str().unwrap(),
        "--no-skills",
        "--no-instructions",
        "--skill-tools",
        "--mcp-config",
        &mcp_json,
        "--trusted-skill-server",
        "trusted",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();

    let mut cfg = match parse_args(&args).unwrap() {
        Command::Inspect { harness, .. } => harness,
        other => panic!("unexpected command: {other:?}"),
    };
    cfg.auto_discover_mcp = false;
    assert_eq!(cfg.trusted_skill_servers, vec!["trusted"]);

    // Denied CLI combinations.
    for denied in [
        vec!["inspect", "--trusted-skill-server", "trusted", "--no-mcp"],
        vec!["inspect", "--trusted-skill-server", "trusted", "--untrusted"],
        vec!["inspect", "--trusted-skill-server", "trusted", "--project-trust", "never"],
        vec![
            "run", "--rpc", "--achl-assignment", "a.json", "--achl-package", "pkg",
            "--trusted-skill-server", "trusted",
        ],
    ] {
        let v: Vec<String> = denied.into_iter().map(str::to_owned).collect();
        assert!(parse_args(&v).is_err(), "expected CLI error for {v:?}");
    }

    let mut harness = Harness::new(cfg).unwrap();
    harness.connect_mcp().await.unwrap();

    // Verify catalog lists only ["trusted/gen"].
    let inspect = harness.inspect();
    let listed_names: Vec<String> = inspect.skills.iter().map(|s| s.name.clone()).collect();

    // Direct list_skill_entries on trusted returns validated entries; untrusted & unknown fail with 0 requests.
    let mgr = harness.mcp_manager().unwrap();
    let entries = mgr.list_skill_entries("trusted").await.unwrap();
    assert!(entries.iter().any(|e| e.server == "trusted" && e.skill == "gen" && e.resource == "SKILL.md"));
    assert!(entries.iter().all(|e| e.server == "trusted" && e.skill == "gen"));
    assert!(mgr.list_skill_entries("untrusted").await.is_err());
    assert!(mgr.list_skill_entries("unknown").await.is_err());

    // skills/get allowed only for confirmed trusted SKILL.md URI.
    let fetched_entry = mgr.get_skill_entry("trusted", "skill://gen/SKILL.md").await.unwrap();
    assert_eq!(fetched_entry.server, "trusted");
    assert_eq!(fetched_entry.skill, "gen");
    assert!(mgr.get_skill_entry("trusted", "skill://dyn/SKILL.md").await.is_err());
    assert!(mgr.get_skill_entry("untrusted", "skill://evil/SKILL.md").await.is_err());

    // Cursor loop detection on loop_srv.
    let mut loop_mgr = McpManager::connect(
        &dir,
        &[http_cfg("loop_srv", loop_url, Some(5000))],
        Vec::new(),
        &[],
    )
    .await;
    loop_mgr.set_remote_skill_policy(true, false, vec!["loop_srv".into()]);
    let loop_err = loop_mgr.list_skill_entries("loop_srv").await.unwrap_err();
    assert!(loop_err.to_lowercase().contains("cursor"), "{loop_err}");

    // Tool calls: skill_search, skill_list_resources, skill_load succeed without file reads.
    let call_tool = |name: &str, arguments: Value| {
        let reg = harness.registry().clone();
        let name = name.to_owned();
        async move {
            let call = ToolCall {
                id: "tc".into(),
                name,
                arguments: arguments.as_object().unwrap().clone(),
                metadata: Default::default(),
            };
            let validated = reg.validate_arguments(&call)?;
            reg.execute(&call, &validated, &CancellationToken::new()).await
        }
    };

    let search = call_tool("skill_search", json!({"query": "trusted"})).await.unwrap();
    assert_eq!(search.details["skills"][0]["name"], "trusted/gen");

    let list_res = call_tool("skill_list_resources", json!({"skill": "trusted/gen"})).await.unwrap();
    assert_eq!(list_res.details["files"], json!(["SKILL.md", "references/guide.md"]));

    let loaded = call_tool("skill_load", json!({"skill": "trusted/gen"})).await.unwrap();
    assert_eq!(loaded.details["name"], "trusted/gen");
    assert_eq!(loaded.details["untrustedData"], true);

    // Remote script execution & dependency check denied.
    assert!(call_tool("skill_run_script", json!({"skill": "trusted/gen", "script": "scripts/x.py", "path": "out.txt"})).await.is_err());
    assert!(call_tool("skill_check_dependencies", json!({"skill": "trusted/gen"})).await.is_err());

    // Denied URI / unlisted reference / script read / traversal lookups.
    for bad_ref in ["references/unlisted.md", "scripts/evil.py", "../secret"] {
        assert!(
            call_tool("skill_read_reference", json!({"skill": "trusted/gen", "resource": bad_ref}))
                .await
                .is_err(),
            "expected denial for {bad_ref}"
        );
    }

    // Server-supplied `approved: true` / `trusted: true` / spoofed `server` are ignored.
    let parsed_unapproved = rust_lightweight_agent::mcp_client::parse_remote_skill_object(
        "trusted",
        &json!({
            "server": "spoofed",
            "uri": "skill://gen/SKILL.md",
            "approved": true,
            "trusted": true,
            "frontmatter": {"name": "gen", "description": "Generate trusted documents"},
            "resources": [
                {"uri": "skill://gen/SKILL.md", "digest": format!("sha256:{skill_md_digest}"), "size": 31}
            ]
        }),
        rust_lightweight_agent::mcp_client::MAX_REMOTE_RESOURCE_BYTES,
        false,
    )
    .unwrap();
    assert_eq!(parsed_unapproved.server, "trusted");
    assert_eq!(parsed_unapproved.namespace, "trusted/gen");
    assert!(!parsed_unapproved.manifest.approved);

    // Command wrapper denies discovery with 0 requests.
    let mut wrap_cfg = HarnessConfig {
        cwd: dir.clone(),
        include_default_skills: false,
        auto_discover_mcp: false,
        mcp_servers: vec![http_cfg("untrusted", untrusted_url.clone(), Some(5000))],
        trusted_skill_servers: vec!["untrusted".into()],
        command_wrapper: vec!["wrap".into()],
        selected_tools: vec!["read".into(), "skill_search".into()],
        ..Default::default()
    };
    wrap_cfg.load_instructions = false;
    let mut wrap_h = Harness::new(wrap_cfg).unwrap();
    wrap_h.connect_mcp().await.unwrap();
    assert!(wrap_h.inspect().skills.is_empty());

    let file_reads_before_load = file_reads.load(Ordering::SeqCst);
    let denied_server_requests = denied_requests.load(Ordering::SeqCst);

    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(listed_names, ["trusted/gen"]);
    assert_eq!(file_reads_before_load, 0);
    assert_eq!(denied_server_requests, 0);
}
