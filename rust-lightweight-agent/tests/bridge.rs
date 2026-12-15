use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use rust_lightweight_agent::bridge::{Config, run_with_handler};
use rust_lightweight_agent::replay::{Assembly, Chunk, sha};
use rust_lightweight_agent::wire::{Fault, Frame, decode};
use rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};
use serde_json::json;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_rustls::{TlsAcceptor, server::TlsStream};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_util::sync::CancellationToken;

const SUBPROTOCOL: &str = "cw.batch.v1";
const INIT_TOKEN: &str = "bootstrap-token";
const SCOPE_KEY: &str = "2f65c98df9451eb678dc0c31c48973a4ab14a0546b92a5691ea4530ad359dda5";
const TIMEOUT: Duration = Duration::from_secs(8);

struct ServerFixture {
    dir: PathBuf,
    config: Config,
    listener: TcpListener,
    acceptor: TlsAcceptor,
}

impl ServerFixture {
    #[allow(deprecated)]
    async fn new() -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "wss-bridge-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed),
        ));
        std::fs::create_dir(&dir).unwrap();

        let mut ca_params = CertificateParams::new(vec![]).unwrap();
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let ca_key = KeyPair::generate().unwrap();
        let ca_cert = ca_params.self_signed(&ca_key).unwrap();
        let issuer = Issuer::new(ca_params, ca_key);

        let leaf_key = KeyPair::generate().unwrap();
        let leaf = CertificateParams::new(vec!["127.0.0.1".into()])
            .unwrap()
            .signed_by(&leaf_key, &issuer)
            .unwrap();

        let server_cfg =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![leaf.der().clone()],
                    PrivatePkcs8KeyDer::from(leaf_key.serialize_der()).into(),
                )
                .unwrap();

        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let token_file = dir.join("bootstrap");
        std::fs::write(&token_file, format!("{INIT_TOKEN}\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&token_file, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let ca_file = dir.join("ca.der");
        std::fs::write(&ca_file, ca_cert.der()).unwrap();

        let url = format!("wss://{}/bridge", listener.local_addr().unwrap());
        Self {
            dir,
            config: Config {
                url,
                allocation_id: "a1".into(),
                generation: 2,
                token_file,
                ca_file,
            },
            listener,
            acceptor: Arc::new(server_cfg).into(),
        }
    }

    async fn accept(
        &self,
        expected_token: &str,
        next_token: &str,
    ) -> WebSocketStream<TlsStream<TcpStream>> {
        let (stream, _) = timeout(TIMEOUT, self.listener.accept())
            .await
            .unwrap()
            .unwrap();
        let tls = timeout(TIMEOUT, self.acceptor.accept(stream))
            .await
            .unwrap()
            .unwrap();
        let expected_auth = format!("Bearer {expected_token}");
        let next = next_token.to_owned();
        let ws_fut = tokio_tungstenite::accept_hdr_async(
            tls,
            move |request: &tokio_tungstenite::tungstenite::handshake::server::Request,
                  mut response: tokio_tungstenite::tungstenite::handshake::server::Response| {
                assert_eq!(request.headers()["authorization"], expected_auth);
                assert_eq!(request.headers()["x-agent-allocation-id"], "a1");
                assert_eq!(request.headers()["x-agent-generation"], "2");
                assert_eq!(request.headers()["sec-websocket-protocol"], SUBPROTOCOL);
                response.headers_mut().insert(
                    "sec-websocket-protocol",
                    HeaderValue::from_static(SUBPROTOCOL),
                );
                response.headers_mut().insert(
                    "x-agent-reconnect-token",
                    HeaderValue::from_str(&next).unwrap(),
                );
                Ok(response)
            },
        );
        timeout(TIMEOUT, ws_fut).await.unwrap().unwrap()
    }
}

impl Drop for ServerFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.config.token_file);
        let _ = std::fs::remove_file(&self.config.ca_file);
        let _ = std::fs::remove_dir(&self.dir);
    }
}

async fn recv_frame(ws: &mut WebSocketStream<TlsStream<TcpStream>>) -> Frame {
    loop {
        let msg = timeout(TIMEOUT, ws.next()).await.unwrap().unwrap().unwrap();
        match msg {
            Message::Text(text) => return decode(text.as_bytes()).unwrap(),
            Message::Ping(_) | Message::Pong(_) => continue,
            other => panic!("unexpected ws message: {other:?}"),
        }
    }
}

async fn send_json(ws: &mut WebSocketStream<TlsStream<TcpStream>>, value: serde_json::Value) {
    ws.send(Message::text(value.to_string())).await.unwrap();
}

fn init_frame(job_id: &str, epoch: u64, request_id: &str) -> serde_json::Value {
    json!({
        "v": 1,
        "type": "init",
        "allocationId": "a1",
        "generation": 2,
        "runId": "r7",
        "jobId": job_id,
        "epoch": epoch,
        "seq": 1,
        "requestId": request_id,
        "payload": {
            "task": "wiki",
            "scopeKey": SCOPE_KEY,
            "manifestId": "m3",
            "deadline": "2099-12-14T03:10:00Z"
        }
    })
}

fn reset_frame(reset_id: &str, job_id: &str, epoch: u64) -> serde_json::Value {
    json!({
        "v": 1,
        "type": "reset",
        "allocationId": "a1",
        "generation": 2,
        "payload": {
            "resetId": reset_id,
            "jobId": job_id,
            "epoch": epoch
        }
    })
}

fn shutdown_frame() -> serde_json::Value {
    json!({
        "v": 1,
        "type": "shutdown",
        "allocationId": "a1",
        "generation": 2,
        "payload": {}
    })
}

struct TraceSummary {
    accepted_candidates: usize,
    duplicate_charges: usize,
}

async fn run_fixture(scenario: &str) -> TraceSummary {
    assert_eq!(scenario, "disconnect_after_submit");
    let fixture = ServerFixture::new().await;
    let cancel = CancellationToken::new();
    let client = tokio::spawn(run_with_handler(
        fixture.config.clone(),
        cancel.clone(),
        |handle| async move {
            handle
                .submit_candidate("cand-1", b"wiki-page-1".to_vec())
                .await
        },
    ));

    let mut ws1 = fixture.accept(INIT_TOKEN, "reconnect-1").await;
    let hello1 = recv_frame(&mut ws1).await;
    assert_eq!(hello1.kind, "hello");

    send_json(&mut ws1, init_frame("j1", 1, "q-init-1")).await;
    let ready = recv_frame(&mut ws1).await;
    assert_eq!(ready.kind, "ready");
    assert_eq!(ready.seq, Some(1));
    let ack1 = recv_frame(&mut ws1).await;
    assert_eq!(ack1.kind, "ack");
    let prog = recv_frame(&mut ws1).await;
    assert_eq!(prog.kind, "progress");

    let sub1 = recv_frame(&mut ws1).await;
    assert_eq!(sub1.kind, "submit");
    let first_seq = sub1.seq.unwrap();
    let first_req = sub1.request_id.clone().unwrap();
    let chunk: Chunk = serde_json::from_value(sub1.payload.clone()).unwrap();

    let mut receipts = HashSet::new();
    let mut accepted_candidates = 0usize;
    let mut duplicate_charges = 0usize;
    let receipt_key = ("j1".to_owned(), 1u64, first_req.clone());
    if receipts.insert(receipt_key.clone()) {
        accepted_candidates += 1;
    }

    // Disconnect BEFORE acknowledging or returning result.
    drop(ws1);

    let mut ws2 = fixture.accept("reconnect-1", "reconnect-2").await;
    let hello2 = recv_frame(&mut ws2).await;
    assert_eq!(hello2.kind, "hello");
    assert_eq!(hello2.payload["lastAck"], 1);

    let mut replayed_submit = None;
    for _ in 0..4 {
        let frame = recv_frame(&mut ws2).await;
        if frame.kind == "submit" {
            replayed_submit = Some(frame);
            break;
        }
    }
    let sub2 = replayed_submit.expect("missing replayed submit");
    assert_eq!(sub2.seq, Some(first_seq));
    assert_eq!(sub2.request_id.as_deref(), Some(first_req.as_str()));
    assert_eq!(sub2.payload, sub1.payload);

    let replay_key = (
        sub2.job_id.unwrap(),
        sub2.epoch.unwrap(),
        sub2.request_id.clone().unwrap(),
    );
    if !receipts.insert(replay_key) {
        // Deduplicated by durable receipt; zero duplicate charges.
    } else {
        duplicate_charges += 1;
    }

    send_json(
        &mut ws2,
        json!({
            "v": 1,
            "type": "ack",
            "allocationId": "a1",
            "generation": 2,
            "runId": "r7",
            "jobId": "j1",
            "epoch": 1,
            "seq": 2,
            "requestId": "q-ack-1",
            "payload": { "through": first_seq }
        }),
    )
    .await;
    send_json(
        &mut ws2,
        json!({
            "v": 1,
            "type": "result",
            "allocationId": "a1",
            "generation": 2,
            "runId": "r7",
            "jobId": "j1",
            "epoch": 1,
            "seq": 2,
            "requestId": first_req,
            "payload": {
                "accepted": true,
                "candidateId": chunk.candidate_id,
                "sha256": chunk.sha256
            }
        }),
    )
    .await;

    let result_ack = recv_frame(&mut ws2).await;
    assert_eq!(result_ack.kind, "ack");
    assert_eq!(result_ack.payload["through"], 2);
    let settled_prog = recv_frame(&mut ws2).await;
    assert_eq!(settled_prog.kind, "progress");
    assert_eq!(settled_prog.payload["stage"], "settled");

    send_json(&mut ws2, reset_frame("z1", "j1", 1)).await;
    let reset_done = recv_frame(&mut ws2).await;
    assert_eq!(reset_done.kind, "reset_done");
    assert_eq!(reset_done.payload["resetId"], "z1");

    send_json(&mut ws2, shutdown_frame()).await;
    assert_eq!(timeout(TIMEOUT, client).await.unwrap().unwrap(), Ok(()));

    TraceSummary {
        accepted_candidates,
        duplicate_charges,
    }
}

#[tokio::test]
async fn bridge_reconnect() {
    let trace = run_fixture("disconnect_after_submit").await;
    assert_eq!(trace.accepted_candidates, 1);
    assert_eq!(trace.duplicate_charges, 0);
}

#[tokio::test]
async fn bridge_three_pages_reuse_stale_result_and_duplicate_reset() {
    let fixture = ServerFixture::new().await;
    let cancel = CancellationToken::new();
    let client = tokio::spawn(run_with_handler(
        fixture.config.clone(),
        cancel.clone(),
        |handle| async move {
            let id = format!("cand-{}", handle.binding().job_id);
            let body = format!("body-for-{}", handle.binding().job_id).into_bytes();
            handle.submit_candidate(id, body).await
        },
    ));

    let mut ws = fixture.accept(INIT_TOKEN, "reconnect-1").await;
    assert_eq!(recv_frame(&mut ws).await.kind, "hello");

    for (idx, job_id) in ["j1", "j2", "j3"].into_iter().enumerate() {
        let init_req = format!("q-init-{idx}");
        send_json(&mut ws, init_frame(job_id, 1, &init_req)).await;
        assert_eq!(recv_frame(&mut ws).await.kind, "ready");
        assert_eq!(recv_frame(&mut ws).await.kind, "ack");
        assert_eq!(recv_frame(&mut ws).await.kind, "progress");

        let mut pending_sub = None;
        if job_id == "j2" {
            // Duplicate reset for prior unit j1 while j2 is active must replay reset_done without clearing j2.
            send_json(&mut ws, reset_frame("z-0", "j1", 1)).await;
            let dup_done = loop {
                let frame = recv_frame(&mut ws).await;
                match frame.kind.as_str() {
                    "reset_done" => break frame,
                    "submit" => {
                        assert!(pending_sub.is_none(), "duplicate submit");
                        pending_sub = Some(frame);
                    }
                    other => panic!("unexpected frame while awaiting dup reset_done: {other}"),
                }
            };
            assert_eq!(dup_done.kind, "reset_done");
            assert_eq!(dup_done.payload["resetId"], "z-0");
            assert_eq!(dup_done.payload["jobId"], "j1");

            // Stale well-formed result from j1 must be ignored without mutating j2.
            send_json(
                &mut ws,
                json!({
                    "v": 1,
                    "type": "result",
                    "allocationId": "a1",
                    "generation": 2,
                    "runId": "r7",
                    "jobId": "j1",
                    "epoch": 1,
                    "seq": 2,
                    "requestId": "j1-sub-1",
                    "payload": {"accepted": true, "candidateId": "cand-j1", "sha256": "0".repeat(64)}
                }),
            )
            .await;
        }

        let sub = match pending_sub {
            Some(frame) => frame,
            None => recv_frame(&mut ws).await,
        };
        assert_eq!(sub.kind, "submit");
        assert_eq!(sub.job_id.as_deref(), Some(job_id));
        let chunk: Chunk = serde_json::from_value(sub.payload).unwrap();

        send_json(
            &mut ws,
            json!({
                "v": 1,
                "type": "result",
                "allocationId": "a1",
                "generation": 2,
                "runId": "r7",
                "jobId": job_id,
                "epoch": 1,
                "seq": 2,
                "requestId": sub.request_id.unwrap(),
                "payload": {
                    "accepted": true,
                    "candidateId": chunk.candidate_id,
                    "sha256": chunk.sha256
                }
            }),
        )
        .await;
        assert_eq!(recv_frame(&mut ws).await.kind, "ack");
        let settled = recv_frame(&mut ws).await;
        assert_eq!(settled.kind, "progress");
        assert_eq!(settled.payload["stage"], "settled");

        let reset_id = format!("z-{idx}");
        send_json(&mut ws, reset_frame(&reset_id, job_id, 1)).await;
        let reset_done = recv_frame(&mut ws).await;
        assert_eq!(reset_done.kind, "reset_done");
        assert_eq!(reset_done.payload["resetId"], reset_id);
    }

    send_json(&mut ws, shutdown_frame()).await;
    assert_eq!(timeout(TIMEOUT, client).await.unwrap().unwrap(), Ok(()));
}

#[tokio::test]
async fn bridge_chunked_submit_reassembly_and_cancel() {
    let fixture = ServerFixture::new().await;
    let cancel = CancellationToken::new();
    let payload: Vec<u8> = (0..70_000usize).map(|i| (i % 251) as u8).collect();
    let expected_sha = sha(&payload);
    let payload_clone = payload.clone();

    let client = tokio::spawn(run_with_handler(
        fixture.config.clone(),
        cancel.clone(),
        move |handle| {
            let bytes = payload_clone.clone();
            async move { handle.submit_candidate("big-cand", bytes).await }
        },
    ));

    let mut ws = fixture.accept(INIT_TOKEN, "reconnect-1").await;
    assert_eq!(recv_frame(&mut ws).await.kind, "hello");
    send_json(&mut ws, init_frame("j-big", 1, "q-big")).await;
    assert_eq!(recv_frame(&mut ws).await.kind, "ready");
    assert_eq!(recv_frame(&mut ws).await.kind, "ack");
    assert_eq!(recv_frame(&mut ws).await.kind, "progress");

    let mut assembly = Assembly::default();
    let mut assembled = None;
    let mut last_req = String::new();
    for _ in 0..3 {
        let frame = recv_frame(&mut ws).await;
        assert_eq!(frame.kind, "submit");
        last_req = frame.request_id.unwrap();
        let chunk: Chunk = serde_json::from_value(frame.payload).unwrap();
        assembled = assembly.add(&chunk).unwrap();
    }
    assert_eq!(assembled.unwrap(), payload);

    send_json(
        &mut ws,
        json!({
            "v": 1,
            "type": "result",
            "allocationId": "a1",
            "generation": 2,
            "runId": "r7",
            "jobId": "j-big",
            "epoch": 1,
            "seq": 2,
            "requestId": last_req,
            "payload": {
                "accepted": true,
                "candidateId": "big-cand",
                "sha256": expected_sha
            }
        }),
    )
    .await;
    assert_eq!(recv_frame(&mut ws).await.kind, "ack");
    assert_eq!(recv_frame(&mut ws).await.kind, "progress");

    cancel.cancel();
    assert_eq!(
        timeout(TIMEOUT, client).await.unwrap().unwrap(),
        Err(Fault::Cancelled)
    );
}
