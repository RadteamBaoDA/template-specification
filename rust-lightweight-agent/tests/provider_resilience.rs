use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rust_lightweight_agent::agent::types::{Block, Message, StopReason};
use rust_lightweight_agent::provider::{
    ApiProtocol, ModelProvider as _, OpenAiCompatibleConfig, OpenAiCompatibleProvider,
    ProviderRequest,
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

fn provider(base: String, f: impl FnOnce(&mut OpenAiCompatibleConfig)) -> OpenAiCompatibleProvider {
    let mut cfg = OpenAiCompatibleConfig::new(base, "m");
    cfg.max_retries = 0;
    f(&mut cfg);
    OpenAiCompatibleProvider::new(cfg)
}

fn req() -> ProviderRequest {
    ProviderRequest {
        model: "m".into(),
        messages: vec![],
        tools: vec![],
        thinking_level: "off".into(),
    }
}

const HEAD: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n";

fn delta(t: &str) -> String {
    format!("data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"{t}\"}}}}]}}\n\n")
}

async fn read_request(sock: &mut tokio::net::TcpStream) {
    let mut buf = vec![0u8; 8192];
    let _ = sock.read(&mut buf).await;
}

#[tokio::test]
async fn header_wait_times_out() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        read_request(&mut s).await;
        tokio::time::sleep(Duration::from_secs(10)).await;
    });
    let mut p = provider(format!("http://{addr}/v1"), |c| {
        c.timeout = Duration::from_millis(300)
    });
    let t = Instant::now();
    let res = tokio::time::timeout(
        Duration::from_secs(5),
        p.stream(req(), CancellationToken::new()),
    )
    .await
    .expect("must not hang");
    let err = res.err().expect("expected error");
    assert!(err.contains("Provider response timed out"), "{err}");
    assert!(t.elapsed() < Duration::from_millis(1500));
}

#[tokio::test]
async fn header_timeout_not_retried() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let accepted = Arc::new(AtomicUsize::new(0));
    let counter = accepted.clone();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((s, _)) = l.accept().await {
            counter.fetch_add(1, Ordering::SeqCst);
            held.push(s);
        }
    });
    let mut p = provider(format!("http://{addr}/v1"), |c| {
        c.timeout = Duration::from_millis(300);
        c.max_retries = 3;
    });
    let t = Instant::now();
    let res = tokio::time::timeout(
        Duration::from_secs(5),
        p.stream(req(), CancellationToken::new()),
    )
    .await
    .expect("must not hang");
    let err = res.err().expect("expected error");
    assert!(err.contains("Provider response timed out"), "{err}");
    assert_eq!(accepted.load(Ordering::SeqCst), 1);
    assert!(t.elapsed() < Duration::from_millis(1000));
}

#[tokio::test]
async fn idle_stream_times_out() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        read_request(&mut s).await;
        s.write_all(HEAD.as_bytes()).await.unwrap();
        s.write_all(delta("hi").as_bytes()).await.unwrap();
        tokio::time::sleep(Duration::from_secs(10)).await;
    });
    let mut p = provider(format!("http://{addr}/v1"), |c| {
        c.stream_idle_timeout = Duration::from_millis(300)
    });
    let t = Instant::now();
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut rx = p.stream(req(), CancellationToken::new()).await.unwrap();
        while rx.recv().await.is_some() {}
        match rx.result().await.unwrap() {
            Message::Assistant {
                stop_reason,
                metadata,
                ..
            } => {
                assert_eq!(*stop_reason, StopReason::Error);
                assert!(metadata["errorMessage"].as_str().unwrap().contains("idle"));
            }
            m => panic!("{m:?}"),
        }
    })
    .await
    .expect("must not hang");
    assert!(t.elapsed() < Duration::from_millis(1500));
}

#[tokio::test]
async fn slow_but_steady_stream_is_not_cut() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        read_request(&mut s).await;
        s.write_all(HEAD.as_bytes()).await.unwrap();
        for i in 0..5 {
            s.write_all(delta(&format!("{i}")).as_bytes())
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        s.write_all(b"data: [DONE]\n\n").await.unwrap();
        let _ = s.shutdown().await;
    });
    let mut p = provider(format!("http://{addr}/v1"), |c| {
        c.stream_idle_timeout = Duration::from_millis(300)
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut rx = p.stream(req(), CancellationToken::new()).await.unwrap();
        while rx.recv().await.is_some() {}
        match rx.result().await.unwrap() {
            Message::Assistant {
                stop_reason,
                content,
                ..
            } => {
                assert_eq!(*stop_reason, StopReason::Stop);
                let txt = format!("{content:?}");
                assert!(txt.contains("01234"), "{txt}");
            }
            m => panic!("{m:?}"),
        }
    })
    .await
    .expect("must not hang");
}

#[tokio::test]
async fn header_dribble_hits_total_deadline() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        read_request(&mut s).await;
        if s.write_all(b"HTTP/1.1 200 OK\r\n").await.is_err() {
            return;
        }
        loop {
            tokio::time::sleep(Duration::from_millis(150)).await;
            if s.write_all(b"X-Slow: 1\r\n").await.is_err() {
                return;
            }
        }
    });
    let mut p = provider(format!("http://{addr}/v1"), |c| {
        c.timeout = Duration::from_millis(400)
    });
    let t = Instant::now();
    let res = tokio::time::timeout(
        Duration::from_secs(5),
        p.stream(req(), CancellationToken::new()),
    )
    .await
    .expect("must not hang");
    let err = res.err().expect("expected error");
    assert!(err.contains("Provider response timed out"), "{err}");
    assert!(t.elapsed() < Duration::from_millis(1500));
}

#[tokio::test]
async fn error_body_stall_is_bounded() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        read_request(&mut s).await;
        s.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 500\r\n\r\npartial")
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_secs(10)).await;
    });
    let mut p = provider(format!("http://{addr}/v1"), |c| {
        c.timeout = Duration::from_millis(300)
    });
    let t = Instant::now();
    let res = tokio::time::timeout(
        Duration::from_secs(5),
        p.stream(req(), CancellationToken::new()),
    )
    .await
    .expect("must not hang");
    let err = res.err().expect("expected error");
    assert!(err.contains("503") && err.contains("partial"), "{err}");
    assert!(t.elapsed() < Duration::from_millis(1500));
}

#[tokio::test]
async fn chunked_idle_stream_times_out() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        read_request(&mut s).await;
        s.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n",
        )
        .await
        .unwrap();
        let d = delta("hi");
        s.write_all(format!("{:x}\r\n{d}\r\n", d.len()).as_bytes())
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_secs(10)).await;
    });
    let mut p = provider(format!("http://{addr}/v1"), |c| {
        c.stream_idle_timeout = Duration::from_millis(300)
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut rx = p.stream(req(), CancellationToken::new()).await.unwrap();
        while rx.recv().await.is_some() {}
        match rx.result().await.unwrap() {
            Message::Assistant {
                stop_reason,
                metadata,
                ..
            } => {
                assert_eq!(*stop_reason, StopReason::Error);
                assert!(metadata["errorMessage"].as_str().unwrap().contains("idle"));
            }
            m => panic!("{m:?}"),
        }
    })
    .await
    .expect("must not hang");
}

fn assistant_text(m: &Message) -> String {
    match m {
        Message::Assistant { content, .. } => content
            .iter()
            .filter_map(|b| match b {
                Block::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect(),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn mid_stream_error_keeps_partial_text() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        read_request(&mut s).await;
        s.write_all(HEAD.as_bytes()).await.unwrap();
        s.write_all(delta("hello ").as_bytes()).await.unwrap();
        s.write_all(delta("world").as_bytes()).await.unwrap();
        tokio::time::sleep(Duration::from_secs(10)).await;
    });
    let mut p = provider(format!("http://{addr}/v1"), |c| {
        c.stream_idle_timeout = Duration::from_millis(300)
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut rx = p.stream(req(), CancellationToken::new()).await.unwrap();
        while rx.recv().await.is_some() {}
        let msg = rx.result().await.unwrap();
        match &msg {
            Message::Assistant {
                stop_reason,
                metadata,
                ..
            } => {
                assert_eq!(*stop_reason, StopReason::Error);
                assert!(metadata["errorMessage"].as_str().unwrap().contains("idle"));
            }
            m => panic!("{m:?}"),
        }
        assert_eq!(assistant_text(msg), "hello world");
    })
    .await
    .expect("must not hang");
}

#[tokio::test]
async fn cancel_mid_stream_keeps_partial_text() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        read_request(&mut s).await;
        s.write_all(HEAD.as_bytes()).await.unwrap();
        s.write_all(delta("partial").as_bytes()).await.unwrap();
        tokio::time::sleep(Duration::from_secs(10)).await;
    });
    let mut p = provider(format!("http://{addr}/v1"), |c| {
        c.stream_idle_timeout = Duration::from_secs(30)
    });
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        trigger.cancel();
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut rx = p.stream(req(), cancel).await.unwrap();
        while rx.recv().await.is_some() {}
        let msg = rx.result().await.unwrap();
        match &msg {
            Message::Assistant { stop_reason, .. } => {
                assert_eq!(*stop_reason, StopReason::Aborted)
            }
            m => panic!("{m:?}"),
        }
        assert_eq!(assistant_text(msg), "partial");
    })
    .await
    .expect("must not hang");
}

static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn timeout_env_parsing() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let name = "AGENT_CONNECT_TIMEOUT_SECS";
    let prev = std::env::var(name).ok();
    let mut cfg = OpenAiCompatibleConfig::new("http://x/v1", "m");
    // SAFETY: serialized by ENV_LOCK; no other test in this binary reads this var.
    unsafe { std::env::set_var(name, "7") };
    cfg.apply_timeout_env().unwrap();
    assert_eq!(cfg.connect_timeout, Duration::from_secs(7));
    unsafe { std::env::set_var(name, "abc") };
    let err = cfg.apply_timeout_env().unwrap_err();
    assert_eq!(err, format!("Invalid {name} \"abc\""));
    unsafe {
        match prev {
            Some(v) => std::env::set_var(name, v),
            None => std::env::remove_var(name),
        }
    }
}

/// Each accepted connection gets the next response (last one repeats), then closes.
async fn serve(resps: Vec<String>) -> (String, Arc<AtomicUsize>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let n = Arc::new(AtomicUsize::new(0));
    let n2 = n.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = l.accept().await else {
                return;
            };
            let i = n2.fetch_add(1, Ordering::SeqCst).min(resps.len() - 1);
            read_request(&mut s).await;
            let _ = s.write_all(resps[i].as_bytes()).await;
            let _ = s.shutdown().await;
        }
    });
    (format!("http://{addr}/v1"), n)
}

fn err_resp(status: &str, extra: &str) -> String {
    format!("HTTP/1.1 {status}\r\n{extra}Content-Length: 0\r\nConnection: close\r\n\r\n")
}

fn ok_resp() -> String {
    format!("{HEAD}{}data: [DONE]\n\n", delta("ok"))
}

async fn run_ok(p: &mut OpenAiCompatibleProvider) -> String {
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut rx = p.stream(req(), CancellationToken::new()).await.unwrap();
        while rx.recv().await.is_some() {}
        format!("{:?}", rx.result().await.unwrap())
    })
    .await
    .expect("must not hang")
}

#[tokio::test]
async fn retries_429_honoring_retry_after() {
    let (base, n) = serve(vec![
        err_resp("429 Too Many Requests", "Retry-After: 1\r\n"),
        ok_resp(),
    ])
    .await;
    let mut p = provider(base, |c| c.max_retries = 3);
    let t = Instant::now();
    assert!(run_ok(&mut p).await.contains("ok"));
    assert_eq!(n.load(Ordering::SeqCst), 2);
    let e = t.elapsed();
    assert!(
        e >= Duration::from_millis(1000) && e < Duration::from_millis(3000),
        "{e:?}"
    );
}

#[tokio::test]
async fn retry_after_ms_preferred() {
    let (base, n) = serve(vec![
        err_resp(
            "503 Service Unavailable",
            "retry-after-ms: 50\r\nretry-after: 30\r\n",
        ),
        ok_resp(),
    ])
    .await;
    let mut p = provider(base, |c| c.max_retries = 3);
    let t = Instant::now();
    assert!(run_ok(&mut p).await.contains("ok"));
    assert_eq!(n.load(Ordering::SeqCst), 2);
    assert!(t.elapsed() < Duration::from_millis(1500));
}

#[tokio::test]
async fn retries_529_overloaded() {
    let (base, n) = serve(vec![err_resp("529 Overloaded", ""), ok_resp()]).await;
    let mut p = provider(base, |c| c.max_retries = 3);
    assert!(run_ok(&mut p).await.contains("ok"));
    assert_eq!(n.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn retries_408() {
    let (base, n) = serve(vec![err_resp("408 Request Timeout", ""), ok_resp()]).await;
    let mut p = provider(base, |c| c.max_retries = 3);
    assert!(run_ok(&mut p).await.contains("ok"));
    assert_eq!(n.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn retry_after_above_cap_fails_fast() {
    let (base, n) = serve(vec![err_resp(
        "429 Too Many Requests",
        "Retry-After: 120\r\n",
    )])
    .await;
    let mut p = provider(base, |c| c.max_retries = 3);
    let t = Instant::now();
    let err = p
        .stream(req(), CancellationToken::new())
        .await
        .err()
        .unwrap();
    assert!(err.contains("Provider HTTP 429"), "{err}");
    assert_eq!(n.load(Ordering::SeqCst), 1);
    assert!(t.elapsed() < Duration::from_millis(1000));
}

#[tokio::test]
async fn http_date_retry_after_is_ignored() {
    let (base, n) = serve(vec![
        err_resp(
            "429 Too Many Requests",
            "Retry-After: Wed, 21 Oct 2037 07:28:00 GMT\r\n",
        ),
        ok_resp(),
    ])
    .await;
    let mut p = provider(base, |c| c.max_retries = 3);
    assert!(run_ok(&mut p).await.contains("ok"));
    assert_eq!(n.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn non_retryable_400_fails_once() {
    let (base, n) = serve(vec![err_resp("400 Bad Request", "")]).await;
    let mut p = provider(base, |c| c.max_retries = 3);
    let err = p
        .stream(req(), CancellationToken::new())
        .await
        .err()
        .unwrap();
    assert!(err.contains("Provider HTTP 400"), "{err}");
    assert_eq!(n.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn cancel_during_retry_wait_aborts() {
    let (base, _n) = serve(vec![err_resp(
        "429 Too Many Requests",
        "Retry-After: 5\r\n",
    )])
    .await;
    let mut p = provider(base, |c| c.max_retries = 3);
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        c2.cancel();
    });
    let t = Instant::now();
    let res = tokio::time::timeout(Duration::from_secs(5), p.stream(req(), cancel))
        .await
        .expect("must not hang");
    assert_eq!(res.err().unwrap(), "Operation aborted");
    assert!(t.elapsed() < Duration::from_millis(500));
}

/// Serves `body` after the headers, then closes the connection (no `[DONE]` unless the body has it).
async fn stream_outcome(body: String, protocol: ApiProtocol) -> (StopReason, String, Vec<Block>) {
    serve_outcome(HEAD.as_bytes().to_vec(), body.into_bytes(), protocol).await
}

/// Serves `chunks` as an HTTP chunked body (one HTTP chunk per element, then the zero-size chunk).
async fn chunked_outcome(chunks: &[&[u8]]) -> (StopReason, String, Vec<Block>) {
    let mut wire = Vec::new();
    for c in chunks {
        wire.extend_from_slice(format!("{:x}\r\n", c.len()).as_bytes());
        wire.extend_from_slice(c);
        wire.extend_from_slice(b"\r\n");
    }
    wire.extend_from_slice(b"0\r\n\r\n");
    let head =
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";
    serve_outcome(
        head.as_bytes().to_vec(),
        wire,
        ApiProtocol::OpenaiCompletions,
    )
    .await
}

async fn serve_outcome(
    head: Vec<u8>,
    body: Vec<u8>,
    protocol: ApiProtocol,
) -> (StopReason, String, Vec<Block>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        read_request(&mut s).await;
        s.write_all(&head).await.unwrap();
        s.write_all(&body).await.unwrap();
        let _ = s.shutdown().await;
    });
    let mut p = provider(format!("http://{addr}/v1"), |c| c.api_protocol = protocol);
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut rx = p.stream(req(), CancellationToken::new()).await.unwrap();
        while rx.recv().await.is_some() {}
        match rx.result().await.unwrap() {
            Message::Assistant {
                stop_reason,
                content,
                metadata,
                ..
            } => (
                *stop_reason,
                metadata
                    .get("errorMessage")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_owned(),
                content.clone(),
            ),
            m => panic!("{m:?}"),
        }
    })
    .await
    .expect("must not hang")
}

fn has_text(content: &[Block], expected: &str) -> bool {
    content
        .iter()
        .any(|b| matches!(b, Block::Text { text, .. } if text == expected))
}

fn tool_chunk(args: &str) -> String {
    let c = json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"tc1","type":"function","function":{"name":"read","arguments":args}}]}}]});
    format!("data: {c}\n\n")
}

fn finish_chunk(reason: &str) -> String {
    let c = json!({"choices":[{"index":0,"delta":{},"finish_reason":reason}]});
    format!("data: {c}\n\n")
}

#[tokio::test]
async fn openai_error_chunk_ends_with_error() {
    let body = delta("a") + "data: {\"error\":{\"message\":\"overloaded\"}}\n\n";
    let (stop, err, content) = stream_outcome(body, ApiProtocol::OpenaiCompletions).await;
    assert_eq!(stop, StopReason::Error);
    assert!(err.contains("overloaded"), "{err}");
    assert!(has_text(&content, "a"), "{content:?}");
}

#[tokio::test]
async fn eof_without_done_or_finish_is_error() {
    let (stop, err, content) = stream_outcome(delta("a"), ApiProtocol::OpenaiCompletions).await;
    assert_eq!(stop, StopReason::Error);
    assert!(
        err.contains("Provider stream ended before completion"),
        "{err}"
    );
    assert!(has_text(&content, "a"), "{content:?}");
}

#[tokio::test]
async fn eof_after_finish_reason_is_ok() {
    let body = delta("a") + &finish_chunk("stop");
    let (stop, err, _) = stream_outcome(body, ApiProtocol::OpenaiCompletions).await;
    assert_eq!(stop, StopReason::Stop, "{err}");
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len())
        .position(|w| w == needle)
        .expect("needle present")
}

#[tokio::test]
async fn chunked_utf8_split_across_chunks() {
    // Split inside the 3-byte "ế" and inside the 4-byte emoji: neither may be decoded alone.
    let body = delta("Tiếng Việt 🎉").into_bytes();
    let a = find_bytes(&body, "ế".as_bytes()) + 1;
    let b = find_bytes(&body, "🎉".as_bytes()) + 2;
    let body = body.as_slice();
    let (stop, err, content) =
        chunked_outcome(&[&body[..a], &body[a..b], &body[b..], b"data: [DONE]\n\n"]).await;
    assert_eq!(stop, StopReason::Stop, "{err}");
    assert!(has_text(&content, "Tiếng Việt 🎉"), "{content:?}");
}

#[tokio::test]
async fn chunked_last_line_without_newline_is_kept() {
    // The final SSE line has no trailing newline; it must still be applied at the zero-size chunk.
    let last = finish_chunk("stop");
    let last = last.trim_end();
    let first = delta("a");
    let (stop, err, content) = chunked_outcome(&[first.as_bytes(), last.as_bytes()]).await;
    assert_eq!(stop, StopReason::Stop, "{err}");
    assert!(has_text(&content, "a"), "{content:?}");
}

#[tokio::test]
async fn unchunked_last_line_without_newline_is_kept() {
    let body = delta("a") + finish_chunk("stop").trim_end();
    let (stop, err, content) = stream_outcome(body, ApiProtocol::OpenaiCompletions).await;
    assert_eq!(stop, StopReason::Stop, "{err}");
    assert!(has_text(&content, "a"), "{content:?}");
}

#[tokio::test]
async fn truncated_tool_args_end_with_error() {
    let body = tool_chunk("{\"path\":\"a") + &finish_chunk("tool_calls") + "data: [DONE]\n\n";
    let (stop, err, _) = stream_outcome(body, ApiProtocol::OpenaiCompletions).await;
    assert_eq!(stop, StopReason::Error);
    assert!(err.contains("incomplete arguments"), "{err}");
}

#[tokio::test]
async fn truncated_tool_args_at_length_name_output_limit() {
    let body = tool_chunk("{\"path\":\"a") + &finish_chunk("length") + "data: [DONE]\n\n";
    let (stop, err, _) = stream_outcome(body, ApiProtocol::OpenaiCompletions).await;
    assert_eq!(stop, StopReason::Error);
    assert_eq!(
        err,
        "Output limit reached inside tool call read; raise max_tokens or write smaller pieces"
    );
}

#[tokio::test]
async fn content_filter_maps_to_error() {
    let body = delta("a") + &finish_chunk("content_filter") + "data: [DONE]\n\n";
    let (stop, err, content) = stream_outcome(body, ApiProtocol::OpenaiCompletions).await;
    assert_eq!(stop, StopReason::Error);
    assert_eq!(err, "Provider stopped: content_filter");
    assert!(has_text(&content, "a"), "{content:?}");
}

#[tokio::test]
async fn anthropic_refusal_maps_to_error() {
    let body = "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"refusal\"}}\n\n\
                data: {\"type\":\"message_stop\"}\n\n"
        .to_string();
    let (stop, err, _) = stream_outcome(body, ApiProtocol::AnthropicMessages).await;
    assert_eq!(stop, StopReason::Error);
    assert_eq!(err, "Provider stopped: refusal");
}

/// Reads one HTTP request (headers + Content-Length body) and returns the body text.
async fn read_full_body(sock: &mut tokio::net::TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = sock.read(&mut chunk).await.unwrap();
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
            let len = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if buf.len() >= end + 4 + len {
                return String::from_utf8_lossy(&buf[end + 4..end + 4 + len]).into_owned();
            }
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

/// Sends one Anthropic request through the public provider; returns the JSON body the mock received.
async fn anthropic_request_body(
    max_tokens: Option<u32>,
    temperature: Option<f32>,
    thinking_level: &str,
) -> serde_json::Value {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        let body = read_full_body(&mut s).await;
        let _ = tx.send(body);
        let sse = "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
        let resp = format!("{HEAD}{sse}");
        let _ = s.write_all(resp.as_bytes()).await;
        let _ = s.shutdown().await;
    });
    let mut p = provider(format!("http://{addr}/v1"), |c| {
        c.api_protocol = ApiProtocol::AnthropicMessages;
        c.max_tokens = max_tokens;
        c.temperature = temperature;
    });
    let mut r = req();
    r.thinking_level = thinking_level.into();
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut rx_ev = p.stream(r, CancellationToken::new()).await.unwrap();
        while rx_ev.recv().await.is_some() {}
    })
    .await
    .expect("must not hang");
    let raw = rx.await.expect("request recorded");
    serde_json::from_str(&raw).expect("request body is JSON")
}

#[tokio::test]
async fn anthropic_thinking_omits_temperature() {
    let body = anthropic_request_body(None, Some(0.2), "medium").await;
    assert!(body.get("thinking").is_some(), "{body}");
    assert!(body.get("temperature").is_none(), "{body}");
}

#[tokio::test]
async fn anthropic_default_max_tokens() {
    let body = anthropic_request_body(None, None, "off").await;
    assert_eq!(body["max_tokens"], json!(8192), "{body}");
}

#[tokio::test]
async fn anthropic_default_max_tokens_leaves_answer_room_with_thinking() {
    // No configured limit: the thinking budget is added on top of the 8192 default.
    let body = anthropic_request_body(None, None, "high").await;
    assert_eq!(body["thinking"]["budget_tokens"], json!(8192), "{body}");
    assert_eq!(body["max_tokens"], json!(16384), "{body}");
}

#[tokio::test]
async fn anthropic_temperature_kept_without_thinking() {
    let body = anthropic_request_body(None, Some(0.2), "off").await;
    assert!(body.get("thinking").is_none(), "{body}");
    let t = body["temperature"].as_f64().expect("temperature present");
    assert!((t - 0.2).abs() < 1e-6, "{body}");
}

#[tokio::test]
async fn anthropic_thinking_budget_stays_within_bounds() {
    // Anthropic: 1024 <= budget_tokens < max_tokens whenever `thinking` is sent.
    for max in [None, Some(8192), Some(2000), Some(1280), Some(1100)] {
        for level in ["minimal", "low", "medium", "high", "xhigh"] {
            let body = anthropic_request_body(max, None, level).await;
            let max_sent = body["max_tokens"].as_u64().unwrap();
            if let Some(t) = body.get("thinking") {
                let b = t["budget_tokens"].as_u64().unwrap();
                assert!(
                    b >= 1024 && b < max_sent,
                    "level {level} max {max_sent}: {body}"
                );
            }
        }
    }
}

// ---- CA bundles (D-27) ----

fn make_ca() -> (rcgen::Certificate, rcgen::Issuer<'static, rcgen::KeyPair>) {
    let mut params = rcgen::CertificateParams::new(vec![]).unwrap();
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    let key = rcgen::KeyPair::generate().unwrap();
    let cert = params.self_signed(&key).unwrap();
    (cert, rcgen::Issuer::new(params, key))
}

fn pem(label: &str, der: &[u8]) -> String {
    use base64::prelude::*;
    let b64 = BASE64_STANDARD.encode(der);
    let body: Vec<&str> = b64
        .as_bytes()
        .chunks(64)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect();
    format!(
        "-----BEGIN {label}-----\n{}\n-----END {label}-----\n",
        body.join("\n")
    )
}

fn ca_tmp(name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("ca-{}-{name}", std::process::id()));
    std::fs::write(&p, bytes).unwrap();
    p
}

#[test]
fn load_ca_certs_reads_every_pem_block() {
    let (a, _) = make_ca();
    let (b, _) = make_ca();
    // CRLF line endings and a leading BOM/whitespace must be tolerated.
    let pem = format!(
        "\u{feff}\r\n{}\r\n{}\r\n",
        pem("CERTIFICATE", a.der()),
        pem("CERTIFICATE", b.der())
    )
    .replace('\n', "\r\n");
    let path = ca_tmp("bundle.pem", pem.as_bytes());
    let certs = rust_lightweight_agent::wss_stream::load_ca_certs(&path).unwrap();
    assert_eq!(certs.len(), 2);
    assert_eq!(certs[0].as_ref(), a.der().as_ref());
    assert_eq!(certs[1].as_ref(), b.der().as_ref());
}

#[test]
fn load_ca_certs_accepts_der() {
    let (a, _) = make_ca();
    let path = ca_tmp("one.der", a.der());
    let certs = rust_lightweight_agent::wss_stream::load_ca_certs(&path).unwrap();
    assert_eq!(certs.len(), 1);
    assert_eq!(certs[0].as_ref(), a.der().as_ref());
}

#[test]
fn load_ca_certs_rejects_pem_without_cert() {
    let key = rcgen::KeyPair::generate().unwrap();
    let path = ca_tmp(
        "key.pem",
        pem("PRIVATE KEY", &key.serialize_der()).as_bytes(),
    );
    let err = rust_lightweight_agent::wss_stream::load_ca_certs(&path).unwrap_err();
    assert!(err.contains("CERTIFICATE"), "{err}");
}

#[tokio::test]
#[allow(deprecated)]
async fn provider_trusts_ca_bundle() {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    let (ca1, _) = make_ca();
    let (ca2, issuer2) = make_ca();
    let leaf_key = rcgen::KeyPair::generate().unwrap();
    let leaf = rcgen::CertificateParams::new(vec!["127.0.0.1".into()])
        .unwrap()
        .signed_by(&leaf_key, &issuer2)
        .unwrap();
    let server_cfg = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![CertificateDer::from(leaf.der().to_vec())],
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der())),
    )
    .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server_cfg));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        let (s, _) = l.accept().await.unwrap();
        let Ok(mut tls) = acceptor.accept(s).await else {
            return;
        };
        let mut buf = vec![0u8; 8192];
        let _ = tls.read(&mut buf).await;
        let _ = tls.write_all(ok_resp().as_bytes()).await;
        let _ = tls.shutdown().await;
    });
    let path = ca_tmp(
        "trust.pem",
        format!(
            "{}{}",
            pem("CERTIFICATE", ca1.der()),
            pem("CERTIFICATE", ca2.der())
        )
        .as_bytes(),
    );
    let mut p = provider(format!("https://127.0.0.1:{}/v1", addr.port()), |c| {
        c.ca_file = Some(path)
    });
    assert!(run_ok(&mut p).await.contains("ok"));
}

/// Like `stream_outcome`, but returns the normalized `usage` metadata of the final message.
async fn openai_usage_of(
    body: String,
    rates: impl FnOnce(&mut OpenAiCompatibleConfig),
) -> serde_json::Value {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        read_request(&mut s).await;
        s.write_all(HEAD.as_bytes()).await.unwrap();
        s.write_all(body.as_bytes()).await.unwrap();
        let _ = s.shutdown().await;
    });
    let mut p = provider(format!("http://{addr}/v1"), |c| {
        c.api_protocol = ApiProtocol::OpenaiCompletions;
        rates(c);
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut rx = p.stream(req(), CancellationToken::new()).await.unwrap();
        while rx.recv().await.is_some() {}
        match rx.result().await.unwrap() {
            Message::Assistant { metadata, .. } => {
                metadata.get("usage").cloned().expect("usage metadata")
            }
            m => panic!("{m:?}"),
        }
    })
    .await
    .expect("must not hang")
}

#[tokio::test]
async fn openai_cached_tokens_not_double_counted() {
    // OpenAI's prompt_tokens already includes the cached prompt tokens.
    let usage_chunk = json!({"choices":[],"usage":{"prompt_tokens":1000,"completion_tokens":10,"total_tokens":1010,"prompt_tokens_details":{"cached_tokens":800}}});
    let body = format!(
        "data: {usage_chunk}\n\n{}data: [DONE]\n\n",
        finish_chunk("stop")
    );
    let u = openai_usage_of(body, |c| {
        c.cost_input_per_m = 2.0;
        c.cost_output_per_m = 8.0;
        c.cost_cache_read_per_m = 0.5;
    })
    .await;
    assert_eq!(u["input"], 200, "{u}");
    assert_eq!(u["cacheRead"], 800, "{u}");
    assert_eq!(u["output"], 10, "{u}");
    assert_eq!(u["totalTokens"], 1010, "{u}");
    // Input billed at the input rate, cached tokens at the cache-read rate.
    let close = |v: &serde_json::Value, want: f64| {
        let got = v.as_f64().unwrap();
        assert!((got - want).abs() < 1e-12, "got {got}, want {want}: {u}");
    };
    close(&u["cost"]["input"], 200.0 * 2.0 / 1e6);
    close(&u["cost"]["cacheRead"], 800.0 * 0.5 / 1e6);
    close(&u["cost"]["output"], 10.0 * 8.0 / 1e6);
}

/// Builds an SSE body from raw `delta` objects, then a `tool_calls` finish and `[DONE]`.
fn tool_deltas_body(deltas: &[Value]) -> String {
    let mut body = String::new();
    for d in deltas {
        body += &format!("data: {}\n\n", json!({"choices":[{"index":0,"delta":d}]}));
    }
    body + &finish_chunk("tool_calls") + "data: [DONE]\n\n"
}

/// (name, arguments) of every tool call in `content`, in order.
fn calls_of(content: &[Block]) -> Vec<(String, Value)> {
    content
        .iter()
        .filter_map(|b| match b {
            Block::ToolCall(tc) => Some((
                tc.name.clone(),
                serde_json::to_value(&tc.arguments).unwrap(),
            )),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn tool_calls_without_index_stay_separate() {
    let body = tool_deltas_body(&[
        json!({"tool_calls":[{"id":"c1","type":"function","function":{"name":"read","arguments":"{\"path\":\"a\"}"}}]}),
        json!({"tool_calls":[{"id":"c2","type":"function","function":{"name":"ls","arguments":"{\"dir\":\"b\"}"}}]}),
    ]);
    let (stop, err, content) = stream_outcome(body, ApiProtocol::OpenaiCompletions).await;
    assert_eq!(stop, StopReason::ToolUse, "{err}");
    assert_eq!(
        calls_of(&content),
        vec![
            ("read".to_owned(), json!({"path": "a"})),
            ("ls".to_owned(), json!({"dir": "b"})),
        ],
        "{content:?}"
    );
}

#[tokio::test]
async fn tool_calls_with_index_unchanged() {
    // Two interleaved indexed calls, each with split arguments.
    let body = tool_deltas_body(&[
        json!({"tool_calls":[{"index":0,"id":"a1","type":"function","function":{"name":"read","arguments":"{\"path\":"}}]}),
        json!({"tool_calls":[{"index":1,"id":"b2","type":"function","function":{"name":"ls","arguments":"{\"dir\":"}}]}),
        json!({"tool_calls":[{"index":0,"function":{"arguments":"\"a\"}"}}]}),
        json!({"tool_calls":[{"index":1,"function":{"arguments":"\"b\"}"}}]}),
    ]);
    let (stop, err, content) = stream_outcome(body, ApiProtocol::OpenaiCompletions).await;
    assert_eq!(stop, StopReason::ToolUse, "{err}");
    assert_eq!(
        calls_of(&content),
        vec![
            ("read".to_owned(), json!({"path": "a"})),
            ("ls".to_owned(), json!({"dir": "b"})),
        ],
        "{content:?}"
    );
}

#[tokio::test]
async fn tool_call_without_index_joins_arguments_across_three_deltas() {
    let body = tool_deltas_body(&[
        json!({"tool_calls":[{"id":"c1","type":"function","function":{"name":"read","arguments":"{\"pa"}}]}),
        json!({"tool_calls":[{"function":{"arguments":"th\":\"a"}}]}),
        json!({"tool_calls":[{"function":{"arguments":"\"}"}}]}),
    ]);
    let (stop, err, content) = stream_outcome(body, ApiProtocol::OpenaiCompletions).await;
    assert_eq!(stop, StopReason::ToolUse, "{err}");
    assert_eq!(
        calls_of(&content),
        vec![("read".to_owned(), json!({"path": "a"}))],
        "{content:?}"
    );
}
