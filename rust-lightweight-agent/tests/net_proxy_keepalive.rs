//! D-70: proxy tunnelling and keep-alive reuse for the provider client.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rust_lightweight_agent::net::ProxyConfig;
use rust_lightweight_agent::provider::{
    ModelProvider as _, OpenAiCompatibleConfig, OpenAiCompatibleProvider, ProviderRequest,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

fn req() -> ProviderRequest {
    ProviderRequest {
        model: "m".into(),
        messages: vec![],
        tools: vec![],
        thinking_level: "off".into(),
    }
}

const SSE: &str =
    "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"}}]}\n\ndata: [DONE]\n\n";

fn length_resp(extra: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n{extra}Content-Length: {}\r\n\r\n{SSE}",
        SSE.len()
    )
}

fn chunked_resp() -> String {
    let (a, b) = SSE.split_at(20);
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{a}\r\n{:x}\r\n{b}\r\n0\r\n\r\n",
        a.len(),
        b.len()
    )
}

/// Reads one full request (head + Content-Length body); `None` on EOF.
async fn read_request(s: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..p]).into_owned();
            let cl = head
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            if buf.len() >= p + 4 + cl {
                return Some(head);
            }
        }
        let n = s.read(&mut tmp).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
}

/// Serves keep-alive connections; request i gets `resps[i]` (last repeats). Returns (addr, accepts).
async fn serve(resps: Vec<String>) -> (std::net::SocketAddr, Arc<AtomicUsize>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let accepts = Arc::new(AtomicUsize::new(0));
    let served = Arc::new(AtomicUsize::new(0));
    let a2 = accepts.clone();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            a2.fetch_add(1, Ordering::SeqCst);
            let (resps, served) = (resps.clone(), served.clone());
            tokio::spawn(async move {
                while read_request(&mut s).await.is_some() {
                    let i = served.fetch_add(1, Ordering::SeqCst).min(resps.len() - 1);
                    let _ = s.write_all(resps[i].as_bytes()).await;
                    if resps[i].contains("Connection: close") {
                        break;
                    }
                }
            });
        }
    });
    (addr, accepts)
}

async fn run(p: &mut OpenAiCompatibleProvider) -> Result<String, String> {
    let mut rx = p.stream(req(), CancellationToken::new()).await?;
    while rx.recv().await.is_some() {}
    let r = format!("{:?}", rx.result().await.unwrap());
    // Let the stream task hand the connection back to the pool.
    tokio::time::sleep(Duration::from_millis(100)).await;
    Ok(r)
}

fn provider(base: String, proxy: ProxyConfig) -> OpenAiCompatibleProvider {
    let mut cfg = OpenAiCompatibleConfig::new(base, "m");
    cfg.max_retries = 0;
    cfg.timeout = Duration::from_secs(5);
    cfg.proxy = proxy;
    OpenAiCompatibleProvider::new(cfg)
}

#[tokio::test]
async fn keep_alive_reuses_connection_for_length_and_chunked() {
    let (addr, accepts) = serve(vec![length_resp(""), chunked_resp(), length_resp("")]).await;
    let mut p = provider(format!("http://{addr}/v1"), ProxyConfig::default());
    for _ in 0..3 {
        assert!(run(&mut p).await.unwrap().contains("ok"));
    }
    assert_eq!(accepts.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn connection_close_is_not_reused() {
    let (addr, accepts) = serve(vec![length_resp("Connection: close\r\n")]).await;
    let mut p = provider(format!("http://{addr}/v1"), ProxyConfig::default());
    for _ in 0..2 {
        assert!(run(&mut p).await.unwrap().contains("ok"));
    }
    assert_eq!(accepts.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn stale_pooled_connection_is_replaced_once() {
    // First connection answers once, then the server closes it silently.
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let accepts = Arc::new(AtomicUsize::new(0));
    let a2 = accepts.clone();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            a2.fetch_add(1, Ordering::SeqCst);
            if read_request(&mut s).await.is_some() {
                let _ = s.write_all(length_resp("").as_bytes()).await;
            }
            // drop: closes without Connection: close having been announced
        }
    });
    let mut p = provider(format!("http://{addr}/v1"), ProxyConfig::default());
    for _ in 0..2 {
        assert!(run(&mut p).await.unwrap().contains("ok"));
    }
    assert_eq!(accepts.load(Ordering::SeqCst), 2);
}

/// CONNECT proxy mock: records each request head, tunnels to `upstream`.
async fn proxy(upstream: std::net::SocketAddr) -> (u16, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s2 = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut c, _)) = l.accept().await {
            let s2 = s2.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                let mut b = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if c.read(&mut b).await.unwrap_or(0) == 0 {
                        return;
                    }
                    head.push(b[0]);
                }
                s2.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&head).into_owned());
                let Ok(mut up) = TcpStream::connect(upstream).await else {
                    return;
                };
                let _ = c
                    .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
                    .await;
                let _ = tokio::io::copy_bidirectional(&mut c, &mut up).await;
            });
        }
    });
    (port, seen)
}

#[tokio::test]
async fn http_request_goes_through_connect_proxy_with_auth() {
    let (up, accepts) = serve(vec![length_resp("")]).await;
    let (pp, seen) = proxy(up).await;
    let cfg = ProxyConfig {
        http: Some((
            "HTTP_PROXY".into(),
            format!("http://us%40r:pw@127.0.0.1:{pp}"),
        )),
        ..Default::default()
    };
    let mut p = provider("http://mock.invalid:8080/v1".into(), cfg);
    assert!(run(&mut p).await.unwrap().contains("ok"));
    assert_eq!(accepts.load(Ordering::SeqCst), 1);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].starts_with("CONNECT mock.invalid:8080 HTTP/1.1"),
        "{}",
        seen[0]
    );
    // base64("us@r:pw")
    assert!(
        seen[0].contains("Proxy-Authorization: Basic dXNAcjpwdw=="),
        "{}",
        seen[0]
    );
}

#[tokio::test]
async fn no_proxy_bypasses_the_proxy() {
    let (up, _) = serve(vec![length_resp("")]).await;
    let (pp, seen) = proxy(up).await;
    let cfg = ProxyConfig {
        http: Some(("HTTP_PROXY".into(), format!("http://127.0.0.1:{pp}"))),
        no_proxy: "mock.invalid".into(),
        ..Default::default()
    };
    let mut p = provider("http://mock.invalid:8080/v1".into(), cfg);
    // Direct connect to the unresolvable name fails; the proxy must not be asked.
    assert!(run(&mut p).await.is_err());
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn non_http_proxy_scheme_is_rejected_without_leaking_url() {
    let cfg = ProxyConfig {
        http: Some(("HTTP_PROXY".into(), "socks5://u:secret@h:1".into())),
        ..Default::default()
    };
    let mut p = provider("http://mock.invalid:8080/v1".into(), cfg);
    let err = run(&mut p).await.unwrap_err();
    assert!(
        err.contains("HTTP_PROXY") && !err.contains("secret"),
        "{err}"
    );
}
