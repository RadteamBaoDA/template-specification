//! D-71 `web_fetch`: SSRF refusal, redirects, caps, text conversion, permissions.

use rust_lightweight_agent::agent::interactions::{
    InteractionBroker, PermissionDecision, PermissionMode,
};
use rust_lightweight_agent::agent::types::{Block, Fields, ToolCall};
use rust_lightweight_agent::tools::ToolRegistry;
use rust_lightweight_agent::tools::path::WorkspaceRoot;
use rust_lightweight_agent::tools::web_fetch::{is_public_ip, resolve_location, resolve_public};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

/// Serves `route(path)` (raw HTTP response bytes) on a loopback port, one response per connection.
async fn mock(route: fn(&str) -> Vec<u8>) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = l.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_owned();
                let _ = s.write_all(&route(&path)).await;
                let _ = s.shutdown().await;
            });
        }
    });
    port
}

fn ok(ctype: &str, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

fn redirect(to: &str) -> Vec<u8> {
    format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n").into_bytes()
}

fn routes(path: &str) -> Vec<u8> {
    match path {
        "/html" => ok(
            "text/html; charset=utf-8",
            "<html><head><title>x</title></head><body><script>bad()</script><h1>Title &amp; more</h1><p>Hello<br>world</p></body></html>",
        ),
        "/a" => redirect("b"),
        "/b" => redirect("/final"),
        "/final" => ok("text/plain", "done"),
        "/loop" => redirect("/loop"),
        "/big" => ok("text/plain", &"x".repeat(5000)),
        "/png" => ok("image/png", "\u{1}\u{2}\u{3}"),
        "/chunked" => b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n".to_vec(),
        "/missing" => b"HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\nContent-Length: 9\r\n\r\nno such.."
            .to_vec(),
        _ => ok("text/plain", "root"),
    }
}

fn registry(allow_private: bool) -> ToolRegistry {
    let dir = std::env::temp_dir();
    let ws = WorkspaceRoot::new(&dir, true).unwrap();
    ToolRegistry::coding(ws, &[], false)
        .unwrap()
        .with_web_fetch_allow_private(allow_private)
}

async fn fetch(reg: &ToolRegistry, args: Value) -> Result<String, String> {
    let Value::Object(args): Value = args else {
        unreachable!()
    };
    let call = ToolCall {
        id: "w".into(),
        name: "web_fetch".into(),
        arguments: args.clone(),
        metadata: Fields::new(),
    };
    reg.execute(&call, &args, &CancellationToken::new())
        .await
        .map(|r| {
            r.content
                .iter()
                .filter_map(|b| match b {
                    Block::Text { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
}

#[tokio::test]
async fn loopback_is_refused_by_default() {
    let port = mock(routes).await;
    let reg = registry(false);
    for host in ["127.0.0.1", "localhost", "[::1]"] {
        let e = fetch(&reg, json!({"url": format!("http://{host}:{port}/")}))
            .await
            .unwrap_err();
        assert!(
            e.contains("non-public") || e.contains("Cannot resolve"),
            "{host}: {e}"
        );
    }
}

#[tokio::test]
async fn html_becomes_text() {
    let port = mock(routes).await;
    let out = fetch(
        &registry(true),
        json!({"url": format!("http://127.0.0.1:{port}/html")}),
    )
    .await
    .unwrap();
    assert!(
        out.starts_with(&format!(
            "URL: http://127.0.0.1:{port}/html\nStatus: 200\nContent-Type: text/html"
        )),
        "{out}"
    );
    assert!(out.ends_with("Title & more\nHello\nworld"), "{out}");
    assert!(!out.contains("bad()") && !out.contains('<'), "{out}");
}

#[tokio::test]
async fn follows_relative_redirects_and_limits_them() {
    let port = mock(routes).await;
    let reg = registry(true);
    let out = fetch(&reg, json!({"url": format!("http://127.0.0.1:{port}/a")}))
        .await
        .unwrap();
    assert!(
        out.contains(&format!("URL: http://127.0.0.1:{port}/final")) && out.ends_with("done"),
        "{out}"
    );
    let e = fetch(
        &reg,
        json!({"url": format!("http://127.0.0.1:{port}/loop")}),
    )
    .await
    .unwrap_err();
    assert!(e.contains("Too many redirects"), "{e}");
}

#[tokio::test]
async fn max_bytes_chunked_binary_and_errors() {
    let port = mock(routes).await;
    let reg = registry(true);
    let u = |p: &str| format!("http://127.0.0.1:{port}{p}");
    let out = fetch(&reg, json!({"url": u("/big"), "max_bytes": 100}))
        .await
        .unwrap();
    assert!(
        out.contains(&"x".repeat(100)) && !out.contains(&"x".repeat(101)),
        "{out}"
    );
    assert!(out.ends_with("[truncated at 100 bytes]"), "{out}");
    let out = fetch(&reg, json!({"url": u("/chunked")})).await.unwrap();
    assert!(out.ends_with("\n\nhello world"), "{out}");
    let out = fetch(&reg, json!({"url": u("/png")})).await.unwrap();
    assert!(
        out.ends_with("[binary content image/png, 3 bytes]"),
        "{out}"
    );
    let e = fetch(&reg, json!({"url": u("/missing")}))
        .await
        .unwrap_err();
    assert!(e.contains("Status: 404") && e.ends_with("no such.."), "{e}");
}

#[tokio::test]
async fn bad_urls_are_rejected() {
    let reg = registry(true);
    for url in [
        "ftp://example.com/x",
        "file:///etc/passwd",
        "http://user:pw@example.com/",
        "http://exa mple.com/",
        "example.com",
    ] {
        assert!(fetch(&reg, json!({"url": url})).await.is_err(), "{url}");
    }
    assert!(
        fetch(&reg, json!({"url": "http://example.com/", "max_bytes": 0}))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn every_redirect_target_goes_through_the_public_check() {
    // The fetch loop resolves each Location with these two functions.
    let next =
        resolve_location("http://example.com/start", "http://169.254.169.254/latest").unwrap();
    assert_eq!(next, "http://169.254.169.254/latest");
    let e = resolve_public("169.254.169.254", 80, false)
        .await
        .unwrap_err();
    assert!(e.contains("non-public"), "{e}");
    assert!(resolve_public("localhost", 80, false).await.is_err());
    assert!(resolve_public("10.0.0.5", 80, false).await.is_err());
    assert!(resolve_public("1.1.1.1", 80, false).await.is_ok());
    assert!(is_public_ip("2606:4700::1111".parse().unwrap()));
}

#[test]
fn asks_in_every_mode_except_bypass() {
    for (mode, expect_ask) in [
        (PermissionMode::Ask, true),
        (PermissionMode::AskAll, true),
        (PermissionMode::AutoEdit, true),
        (PermissionMode::Bypass, false),
    ] {
        let d = InteractionBroker::new(mode, false).evaluate_tool("web_fetch", false, None, None);
        assert_eq!(d == PermissionDecision::Ask, expect_ask, "{mode:?}");
    }
    assert!(!registry(false).is_tool_read_only("web_fetch"));
    assert!(
        ToolRegistry::coding(
            WorkspaceRoot::new(std::env::temp_dir(), true).unwrap(),
            &[],
            true
        )
        .unwrap()
        .selected_names()
        .iter()
        .all(|n| n != "web_fetch")
    );
}
