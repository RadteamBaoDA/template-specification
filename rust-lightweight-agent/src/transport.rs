//! Authenticated loopback/private-network WSS client with token rotation and bounded frames.

use std::{
    fs,
    net::IpAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use rustls::{ClientConfig, RootCertStore, pki_types::CertificateDer};
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior};
use tokio_tungstenite::{
    Connector, WebSocketStream, connect_async_tls_with_config,
    tungstenite::{
        Error as WsError, Message,
        client::IntoClientRequest,
        http::{HeaderValue, Uri},
        protocol::WebSocketConfig,
    },
};
use tokio_util::sync::CancellationToken;

use crate::wire::{Fault, MAX_FRAME_BYTES};

pub const SUBPROTOCOL: &str = "cw.batch.v1";
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(15);
pub const LOSS_DEADLINE: Duration = Duration::from_secs(45);
const BACKOFF_SECS: [u64; 6] = [1, 2, 4, 8, 16, 30];

#[derive(Clone, Debug)]
pub struct Config {
    pub url: String,
    pub allocation_id: String,
    pub generation: u64,
    pub token_file: PathBuf,
    pub ca_file: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Inbound {
    Connected,
    Data(Vec<u8>),
    Disconnected,
}

pub async fn run(
    config: Config,
    cancel: CancellationToken,
    incoming: mpsc::Sender<Inbound>,
    mut outgoing: mpsc::Receiver<Vec<u8>>,
) -> Result<(), Fault> {
    validate_config(&config)?;
    let mut token = read_bootstrap_token(&config.token_file)?;
    let tls = build_tls_config(&config.ca_file)?;

    let mut attempt = 0usize;
    let mut disconnected_since: Option<Instant> = None;

    loop {
        if cancel.is_cancelled() {
            return Err(Fault::Cancelled);
        }

        let (mut ws, rotated) = match connect_once(&config, &token, tls.clone(), &cancel).await {
            Ok(connected) => {
                attempt = 0;
                connected
            }
            Err(ConnectError::Fatal(fault)) => return Err(fault),
            Err(ConnectError::Transient) => {
                let start = *disconnected_since.get_or_insert_with(Instant::now);
                let elapsed = start.elapsed();
                if elapsed >= LOSS_DEADLINE {
                    return Err(Fault::Transport);
                }
                let delay = Duration::from_secs(BACKOFF_SECS[attempt.min(BACKOFF_SECS.len() - 1)])
                    .min(LOSS_DEADLINE - elapsed);
                attempt += 1;
                if !wait_backoff(delay, &cancel, &mut outgoing).await {
                    return Err(Fault::Cancelled);
                }
                continue;
            }
        };
        token = rotated;

        while outgoing.try_recv().is_ok() {}
        if !send_inbound(&incoming, Inbound::Connected, &cancel).await {
            let _ = ws.close(None).await;
            return Err(Fault::Cancelled);
        }

        match drive_connection(&mut ws, &cancel, &incoming, &mut outgoing).await {
            ConnectionExit::Clean => return Ok(()),
            ConnectionExit::Fatal(fault) => return Err(fault),
            ConnectionExit::Disconnected => {
                if !send_inbound(&incoming, Inbound::Disconnected, &cancel).await {
                    return Err(Fault::Cancelled);
                }
                disconnected_since = Some(Instant::now());
            }
        }
    }
}

enum ConnectError {
    Fatal(Fault),
    Transient,
}

enum ConnectionExit {
    Clean,
    Disconnected,
    Fatal(Fault),
}

async fn wait_backoff(
    delay: Duration,
    cancel: &CancellationToken,
    outgoing: &mut mpsc::Receiver<Vec<u8>>,
) -> bool {
    let sleep = tokio::time::sleep(delay);
    tokio::pin!(sleep);
    loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => return false,
            _ = &mut sleep => return true,
            msg = outgoing.recv() => {
                if msg.is_none() {
                    return false;
                }
            }
        }
    }
}

async fn send_inbound(
    incoming: &mpsc::Sender<Inbound>,
    item: Inbound,
    cancel: &CancellationToken,
) -> bool {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => false,
        res = incoming.send(item) => res.is_ok(),
    }
}

async fn connect_once(
    config: &Config,
    token: &str,
    tls: Arc<ClientConfig>,
    cancel: &CancellationToken,
) -> Result<
    (
        WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
        String,
    ),
    ConnectError,
> {
    let mut request = config
        .url
        .as_str()
        .into_client_request()
        .map_err(|_| ConnectError::Fatal(Fault::Denied))?;
    let auth = HeaderValue::from_str(&format!("Bearer {token}"))
        .map_err(|_| ConnectError::Fatal(Fault::Denied))?;
    let alloc = HeaderValue::from_str(&config.allocation_id)
        .map_err(|_| ConnectError::Fatal(Fault::Denied))?;
    let generation = HeaderValue::from_str(&config.generation.to_string())
        .map_err(|_| ConnectError::Fatal(Fault::Denied))?;

    let headers = request.headers_mut();
    headers.insert("authorization", auth);
    headers.insert("x-agent-allocation-id", alloc);
    headers.insert("x-agent-generation", generation);
    headers.insert(
        "sec-websocket-protocol",
        HeaderValue::from_static(SUBPROTOCOL),
    );

    let mut ws_config = WebSocketConfig::default();
    ws_config.max_message_size = Some(MAX_FRAME_BYTES);
    ws_config.max_frame_size = Some(MAX_FRAME_BYTES);

    let connect_fut = connect_async_tls_with_config(
        request,
        Some(ws_config),
        false,
        Some(Connector::Rustls(tls)),
    );

    let outcome = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(ConnectError::Fatal(Fault::Cancelled)),
        res = connect_fut => res,
    };

    let (ws, response) = match outcome {
        Ok(pair) => pair,
        Err(WsError::Tls(_)) => return Err(ConnectError::Fatal(Fault::Denied)),
        Err(WsError::Io(ref err))
            if err
                .get_ref()
                .is_some_and(|inner| inner.is::<rustls::Error>()) =>
        {
            return Err(ConnectError::Fatal(Fault::Denied));
        }
        Err(WsError::Http(resp)) if matches!(resp.status().as_u16(), 401 | 403) => {
            return Err(ConnectError::Fatal(Fault::Denied));
        }
        Err(WsError::Url(_) | WsError::HttpFormat(_)) => {
            return Err(ConnectError::Fatal(Fault::Denied));
        }
        Err(_) => return Err(ConnectError::Transient),
    };

    let proto = response
        .headers()
        .get("sec-websocket-protocol")
        .and_then(|v| v.to_str().ok());
    if proto != Some(SUBPROTOCOL) {
        return Err(ConnectError::Fatal(Fault::Denied));
    }
    let rotated = response
        .headers()
        .get("x-agent-reconnect-token")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != token)
        .ok_or(ConnectError::Fatal(Fault::Denied))?
        .to_owned();

    Ok((ws, rotated))
}

async fn drive_connection(
    ws: &mut WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    cancel: &CancellationToken,
    incoming: &mpsc::Sender<Inbound>,
    outgoing: &mut mpsc::Receiver<Vec<u8>>,
) -> ConnectionExit {
    let mut heartbeat = tokio::time::interval(HEARTBEAT_INTERVAL);
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    heartbeat.tick().await;
    let mut last_activity = Instant::now();

    loop {
        let deadline = tokio::time::sleep_until(last_activity + LOSS_DEADLINE);
        tokio::select! {
            biased;
            _ = cancel.cancelled() => return ConnectionExit::Fatal(Fault::Cancelled),
            _ = deadline => return ConnectionExit::Disconnected,
            _ = heartbeat.tick() => {
                if ws.send(Message::Ping(Vec::new().into())).await.is_err() {
                    return ConnectionExit::Disconnected;
                }
            }
            inbound = ws.next() => {
                match inbound {
                    Some(Ok(Message::Ping(payload))) => {
                        last_activity = Instant::now();
                        if ws.send(Message::Pong(payload)).await.is_err() {
                            return ConnectionExit::Disconnected;
                        }
                    }
                    Some(Ok(Message::Pong(_))) => {
                        last_activity = Instant::now();
                    }
                    Some(Ok(Message::Text(text))) => {
                        last_activity = Instant::now();
                        let bytes = text.as_bytes();
                        if bytes.len() > MAX_FRAME_BYTES {
                            return ConnectionExit::Fatal(Fault::Limit);
                        }
                        if !send_inbound(incoming, Inbound::Data(bytes.to_vec()), cancel).await {
                            return ConnectionExit::Fatal(Fault::Cancelled);
                        }
                    }
                    Some(Ok(Message::Binary(bytes))) => {
                        if bytes.len() > MAX_FRAME_BYTES {
                            return ConnectionExit::Fatal(Fault::Limit);
                        }
                        return ConnectionExit::Fatal(Fault::Invalid);
                    }
                    Some(Ok(Message::Close(_))) | None => return ConnectionExit::Disconnected,
                    Some(Ok(Message::Frame(_))) => {}
                    Some(Err(WsError::Capacity(_))) => return ConnectionExit::Fatal(Fault::Limit),
                    Some(Err(_)) => return ConnectionExit::Disconnected,
                }
            }
            outbound = outgoing.recv() => {
                match outbound {
                    Some(bytes) => {
                        if bytes.len() > MAX_FRAME_BYTES {
                            return ConnectionExit::Fatal(Fault::Limit);
                        }
                        let Ok(text) = String::from_utf8(bytes) else {
                            return ConnectionExit::Fatal(Fault::Invalid);
                        };
                        if ws.send(Message::Text(text.into())).await.is_err() {
                            return ConnectionExit::Disconnected;
                        }
                    }
                    None => {
                        let _ = ws.close(None).await;
                        return ConnectionExit::Clean;
                    }
                }
            }
        }
    }
}

fn validate_config(config: &Config) -> Result<(), Fault> {
    if config.allocation_id.trim().is_empty() || config.generation == 0 {
        return Err(Fault::Denied);
    }
    let uri: Uri = config.url.parse().map_err(|_| Fault::Denied)?;
    if uri.scheme_str() != Some("wss") {
        return Err(Fault::Denied);
    }
    let authority = uri.authority().ok_or(Fault::Denied)?;
    if authority.as_str().contains('@') {
        return Err(Fault::Denied);
    }
    let host = uri.host().ok_or(Fault::Denied)?;
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let ip: IpAddr = bare.parse().map_err(|_| Fault::Denied)?;
    let allowed = match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private(),
        IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
    };
    if !allowed {
        return Err(Fault::Denied);
    }
    if uri.path().is_empty() {
        return Err(Fault::Denied);
    }
    Ok(())
}

fn read_bootstrap_token(path: &Path) -> Result<String, Fault> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = fs::metadata(path).map_err(|_| Fault::Denied)?;
        if (meta.permissions().mode() & 0o077) != 0 {
            return Err(Fault::Denied);
        }
    }
    let token = fs::read_to_string(path).map_err(|_| Fault::Denied)?;
    let trimmed = token.trim().to_owned();
    if trimmed.is_empty() {
        return Err(Fault::Denied);
    }
    Ok(trimmed)
}

#[allow(deprecated)]
fn build_tls_config(ca_file: &Path) -> Result<Arc<ClientConfig>, Fault> {
    use rustls::crypto::ring::default_provider;
    let raw = fs::read(ca_file).map_err(|_| Fault::Denied)?;
    if raw.is_empty() {
        return Err(Fault::Denied);
    }
    let mut roots = RootCertStore::empty();
    let cert = CertificateDer::from(raw);
    roots.add(cert).map_err(|_| Fault::Denied)?;
    let config = ClientConfig::builder_with_provider(Arc::new(default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|_| Fault::Denied)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}
