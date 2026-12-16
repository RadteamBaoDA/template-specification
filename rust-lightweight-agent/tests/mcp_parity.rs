use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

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
