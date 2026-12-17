use std::time::{Duration, Instant};

use rust_lightweight_agent::agent::types::{Message, StopReason};
use rust_lightweight_agent::provider::{
    ModelProvider as _, OpenAiCompatibleConfig, OpenAiCompatibleProvider, ProviderRequest,
};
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
