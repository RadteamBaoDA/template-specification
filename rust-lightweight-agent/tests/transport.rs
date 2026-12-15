use futures_util::{SinkExt, StreamExt};
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use rust_lightweight_agent::transport::{Config, Inbound, run};
use rust_lightweight_agent::wire::{Fault, MAX_FRAME_BYTES};
use rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::{sync::Arc, time::Duration};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_rustls::{TlsAcceptor, server::TlsStream};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_util::sync::CancellationToken;

const SUBPROTOCOL: &str = "cw.batch.v1";
const INIT_TOKEN: &str = "bootstrap-token";
const TIMEOUT: Duration = Duration::from_secs(6);

struct Fixture {
    dir: PathBuf,
    config: Config,
    listener: TcpListener,
    acceptor: TlsAcceptor,
}

fn ca() -> (CertificateParams, KeyPair) {
    let mut params = CertificateParams::new(vec![]).unwrap();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    (params, KeyPair::generate().unwrap())
}

impl Fixture {
    #[allow(deprecated)]
    async fn new(trusted: bool) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "wss-transport-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed),
        ));
        std::fs::create_dir(&dir).unwrap();
        let (params, key) = ca();
        let cert = params.self_signed(&key).unwrap();
        let issuer = Issuer::new(params, key);
        let leaf_key = KeyPair::generate().unwrap();
        let leaf = CertificateParams::new(vec!["127.0.0.1".into()])
            .unwrap()
            .signed_by(&leaf_key, &issuer)
            .unwrap();
        let config =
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
        let trusted_cert = if trusted {
            cert
        } else {
            let (other, other_key) = ca();
            other.self_signed(&other_key).unwrap()
        };
        std::fs::write(&ca_file, trusted_cert.der()).unwrap();
        let url = format!("wss://{}/bridge", listener.local_addr().unwrap());
        Self {
            dir,
            config: Config {
                url,
                allocation_id: "allocation-1".into(),
                generation: 7,
                token_file,
                ca_file,
            },
            listener,
            acceptor: Arc::new(config).into(),
        }
    }

    async fn socket(
        &self,
        token: &str,
        reconnect: Option<&str>,
    ) -> WebSocketStream<TlsStream<TcpStream>> {
        let (stream, _) = timeout(TIMEOUT, self.listener.accept())
            .await
            .unwrap()
            .unwrap();
        let tls = timeout(TIMEOUT, self.acceptor.accept(stream))
            .await
            .unwrap()
            .unwrap();
        let handshake = tokio_tungstenite::accept_hdr_async(
            tls,
            |request: &tokio_tungstenite::tungstenite::handshake::server::Request,
             mut response: tokio_tungstenite::tungstenite::handshake::server::Response| {
                assert_eq!(request.uri().path(), "/bridge");
                assert_eq!(request.headers()["authorization"], format!("Bearer {token}"));
                assert_eq!(request.headers()["x-agent-allocation-id"], "allocation-1");
                assert_eq!(request.headers()["x-agent-generation"], "7");
                assert_eq!(request.headers()["sec-websocket-protocol"], SUBPROTOCOL);
                response.headers_mut().insert(
                    "sec-websocket-protocol",
                    HeaderValue::from_static(SUBPROTOCOL),
                );
                if let Some(value) = reconnect {
                    response.headers_mut().insert(
                        "x-agent-reconnect-token",
                        HeaderValue::from_str(value).unwrap(),
                    );
                }
                Ok(response)
            },
        );
        timeout(TIMEOUT, handshake).await.unwrap().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.config.token_file);
        let _ = std::fs::remove_file(&self.config.ca_file);
        let _ = std::fs::remove_dir(&self.dir);
    }
}

async fn next(incoming: &mut mpsc::Receiver<Inbound>) -> Option<Inbound> {
    timeout(TIMEOUT, incoming.recv()).await.unwrap()
}

#[tokio::test]
async fn rotates_credentials_on_loopback_tls_reconnect() {
    let fixture = Fixture::new(true).await;
    let (incoming, mut events) = mpsc::channel(4);
    let (outgoing, send) = mpsc::channel(4);
    let cancel = CancellationToken::new();
    let client = tokio::spawn(run(fixture.config.clone(), cancel.clone(), incoming, send));

    let mut first = fixture.socket(INIT_TOKEN, Some("reconnect-1")).await;
    assert!(matches!(next(&mut events).await, Some(Inbound::Connected)));
    first.send(Message::Ping(vec![1, 2].into())).await.unwrap();
    assert_eq!(
        timeout(TIMEOUT, first.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap(),
        Message::Pong(vec![1, 2].into()),
    );
    first
        .send(Message::text("{\"kind\":\"init\"}"))
        .await
        .unwrap();
    let Some(Inbound::Data(data)) = next(&mut events).await else {
        panic!("missing init");
    };
    assert_eq!(data, br#"{"kind":"init"}"#);
    drop(first);

    assert!(matches!(
        next(&mut events).await,
        Some(Inbound::Disconnected)
    ));
    outgoing.send(b"stale queued frame".to_vec()).await.unwrap();
    let mut second = fixture.socket("reconnect-1", Some("reconnect-2")).await;
    assert!(matches!(next(&mut events).await, Some(Inbound::Connected)));
    outgoing.send(b"fresh frame".to_vec()).await.unwrap();
    assert_eq!(
        timeout(TIMEOUT, second.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap(),
        Message::text("fresh frame"),
    );
    cancel.cancel();
    assert_eq!(
        timeout(TIMEOUT, client).await.unwrap().unwrap(),
        Err(Fault::Cancelled)
    );
}

#[tokio::test]
async fn rejects_insecure_origin_before_network_or_credential_access() {
    let fixture = Fixture::new(true).await;
    for url in [
        "ws://127.0.0.1/bridge",
        "wss://8.8.8.8/bridge",
        "wss://localhost/bridge",
    ] {
        let config = Config {
            url: url.into(),
            token_file: fixture.dir.join("absent"),
            ..fixture.config.clone()
        };
        let (incoming, _events) = mpsc::channel(1);
        let (_outgoing, send) = mpsc::channel(1);
        assert_eq!(
            run(config, CancellationToken::new(), incoming, send).await,
            Err(Fault::Denied)
        );
    }
}

#[tokio::test]
async fn rejects_untrusted_certificate_before_websocket_upgrade() {
    let fixture = Fixture::new(false).await;
    let (incoming, mut events) = mpsc::channel(1);
    let (_outgoing, send) = mpsc::channel(1);
    let client = tokio::spawn(run(
        fixture.config.clone(),
        CancellationToken::new(),
        incoming,
        send,
    ));
    let (tcp, _) = timeout(TIMEOUT, fixture.listener.accept())
        .await
        .unwrap()
        .unwrap();
    assert!(
        timeout(TIMEOUT, fixture.acceptor.accept(tcp))
            .await
            .unwrap()
            .is_err()
    );
    assert_eq!(
        timeout(TIMEOUT, client).await.unwrap().unwrap(),
        Err(Fault::Denied)
    );
    assert!(next(&mut events).await.is_none());
}

#[tokio::test]
async fn rejects_an_upgrade_that_does_not_rotate_the_token() {
    let fixture = Fixture::new(true).await;
    let (incoming, mut events) = mpsc::channel(1);
    let (_outgoing, send) = mpsc::channel(1);
    let client = tokio::spawn(run(
        fixture.config.clone(),
        CancellationToken::new(),
        incoming,
        send,
    ));
    let _socket = fixture.socket(INIT_TOKEN, Some(INIT_TOKEN)).await;
    assert_eq!(
        timeout(TIMEOUT, client).await.unwrap().unwrap(),
        Err(Fault::Denied)
    );
    assert!(next(&mut events).await.is_none());
}

#[tokio::test]
async fn cancellation_interrupts_delivery_into_a_full_queue() {
    let fixture = Fixture::new(true).await;
    let (incoming, events) = mpsc::channel(1);
    let (_outgoing, send) = mpsc::channel(1);
    let cancel = CancellationToken::new();
    let client = tokio::spawn(run(fixture.config.clone(), cancel.clone(), incoming, send));
    let mut socket = fixture.socket(INIT_TOKEN, Some("reconnect-1")).await;
    socket.send(Message::text("{}")).await.unwrap();
    timeout(TIMEOUT, async {
        while events.len() != 1 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    cancel.cancel();
    assert_eq!(
        timeout(Duration::from_millis(250), client)
            .await
            .unwrap()
            .unwrap(),
        Err(Fault::Cancelled)
    );
}

#[tokio::test]
async fn rejects_oversize_inbound_websocket_message() {
    let fixture = Fixture::new(true).await;
    let (incoming, mut events) = mpsc::channel(1);
    let (_outgoing, send) = mpsc::channel(1);
    let client = tokio::spawn(run(
        fixture.config.clone(),
        CancellationToken::new(),
        incoming,
        send,
    ));
    let mut socket = fixture.socket(INIT_TOKEN, Some("reconnect-1")).await;
    assert!(matches!(next(&mut events).await, Some(Inbound::Connected)));
    socket
        .send(Message::text("x".repeat(MAX_FRAME_BYTES + 1)))
        .await
        .unwrap();
    assert_eq!(
        timeout(TIMEOUT, client).await.unwrap().unwrap(),
        Err(Fault::Limit)
    );
    assert!(next(&mut events).await.is_none());
}

#[cfg(unix)]
#[tokio::test]
async fn rejects_group_readable_bootstrap_file() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new(true).await;
    std::fs::set_permissions(
        &fixture.config.token_file,
        std::fs::Permissions::from_mode(0o640),
    )
    .unwrap();
    let (incoming, _events) = mpsc::channel(1);
    let (_outgoing, send) = mpsc::channel(1);
    assert_eq!(
        run(
            fixture.config.clone(),
            CancellationToken::new(),
            incoming,
            send
        )
        .await,
        Err(Fault::Denied)
    );
}
