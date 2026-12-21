//! Live WSS streaming server & headless JSONL RPC session runner.

use std::collections::{BTreeMap, VecDeque};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use base64::prelude::*;
use futures_util::{SinkExt, StreamExt};
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{Notify, Semaphore, mpsc, oneshot};
use tokio::time::Instant;
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::http::{HeaderValue, Response, StatusCode};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_util::sync::CancellationToken;

use crate::agent::interactions::{
    InteractionBroker, InteractionRequest, InteractionResponse, PermissionMode, build_trust_request,
};
use crate::agent::trust::{DefaultProjectTrust, ProjectTrustStore};
use crate::agent::types::AgentEvent;
use crate::harness::{Harness, HarnessConfig, HarnessStateSnapshot};
use crate::mcp_client::McpManager;
use crate::provider::{ApiProtocol, ModelProvider, ModelSpec};
use crate::session::drain_unacked_inbox_for_replay;
use crate::wire::Fault;

pub const AGENT_WSS_SUBPROTOCOL: &str = "cw.agent.v1";

/// Lines the forwarder may queue ahead of the socket writer before it waits (D-74).
const OUT_QUEUE_CAP: usize = 1024;

/// Ordered line queue to the socket/stdout writer. One queue keeps responses and events in
/// order. Small, rare lines (`send`) never wait; turn traffic uses `wait_capacity` first, so
/// a slow client stalls the forwarder instead of growing the queue.
#[derive(Clone)]
pub struct LineTx {
    tx: mpsc::UnboundedSender<String>,
    queued: Arc<AtomicUsize>,
    drained: Arc<Notify>,
}

pub struct LineRx {
    rx: mpsc::UnboundedReceiver<String>,
    queued: Arc<AtomicUsize>,
    drained: Arc<Notify>,
}

pub fn line_channel() -> (LineTx, LineRx) {
    let (tx, rx) = mpsc::unbounded_channel();
    let queued = Arc::new(AtomicUsize::new(0));
    let drained = Arc::new(Notify::new());
    (
        LineTx {
            tx,
            queued: queued.clone(),
            drained: drained.clone(),
        },
        LineRx {
            rx,
            queued,
            drained,
        },
    )
}

impl LineRx {
    pub async fn recv(&mut self) -> Option<String> {
        let line = self.rx.recv().await;
        if line.is_some() && self.queued.fetch_sub(1, Ordering::SeqCst) == OUT_QUEUE_CAP {
            self.drained.notify_waiters();
        }
        line
    }
}

impl Drop for LineRx {
    fn drop(&mut self) {
        self.drained.notify_waiters();
    }
}

impl LineTx {
    /// Resolves once the queue is below its cap, or the writer is gone.
    async fn wait_capacity(&self) {
        loop {
            let notified = self.drained.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.queued.load(Ordering::SeqCst) < OUT_QUEUE_CAP || self.tx.is_closed() {
                return;
            }
            notified.await;
        }
    }
}

/// Where RPC lines go: the writer queue, or the active turn's ordered interaction queue.
pub trait LineSink {
    fn send(&self, line: String) -> Result<(), mpsc::error::SendError<String>>;
}

impl LineTx {
    /// Queue a line without waiting (responses, interaction lines).
    pub fn send(&self, line: String) -> Result<(), mpsc::error::SendError<String>> {
        self.queued.fetch_add(1, Ordering::SeqCst);
        self.tx.send(line).inspect_err(|_| {
            self.queued.fetch_sub(1, Ordering::SeqCst);
        })
    }
}

impl LineSink for LineTx {
    fn send(&self, line: String) -> Result<(), mpsc::error::SendError<String>> {
        LineTx::send(self, line)
    }
}

impl LineSink for mpsc::UnboundedSender<String> {
    fn send(&self, line: String) -> Result<(), mpsc::error::SendError<String>> {
        mpsc::UnboundedSender::send(self, line)
    }
}

/// An output item the forwarder holds until the writer has room.
enum Queued {
    Event(AgentEvent),
    /// Consecutive `message_update`s of one message: the newest whole event and the in-order
    /// deltas without `partial`, same-type neighbours merged.
    Update {
        newest: AgentEvent,
        deltas: Vec<Value>,
    },
    Line(String),
}

/// Queue `ev`, folding it into a directly preceding `message_update` run.
fn queue_event(pending: &mut VecDeque<Queued>, ev: AgentEvent) {
    let AgentEvent::MessageUpdate {
        assistant_message_event: orig,
        ..
    } = &ev
    else {
        pending.push_back(Queued::Event(ev));
        return;
    };
    let mut d = orig.clone();
    if let Some(o) = d.as_object_mut() {
        o.remove("partial");
    }
    if let Some(Queued::Update { newest, deltas }) = pending.back_mut() {
        *newest = ev;
        merge_delta(deltas, d);
    } else {
        pending.push_back(Queued::Update {
            newest: ev,
            deltas: vec![d],
        });
    }
}

/// Appends `d`, concatenating into the last delta when both are the same append-only kind.
fn merge_delta(deltas: &mut Vec<Value>, d: Value) {
    if let Some(last) = deltas.last_mut()
        && matches!(
            d["type"].as_str(),
            Some("text_delta" | "thinking_delta" | "toolcall_delta")
        )
        && last["type"] == d["type"]
        && last["contentIndex"] == d["contentIndex"]
        && let (Some(a), Some(b)) = (last["delta"].as_str(), d["delta"].as_str())
    {
        last["delta"] = Value::String(format!("{a}{b}"));
        return;
    }
    deltas.push(d);
}

/// Next output line. A `message_update` run yields one line per merged delta, so clients that
/// append deltas still see every character. Delta mode sends the delta alone; full mode sends
/// it with the newest `message` snapshot (and its `partial`), so a coalesced run never loses
/// text and the snapshot is always current (D-74).
fn pop_line(pending: &mut VecDeque<Queued>, delta_mode: bool) -> Option<String> {
    let (newest, mut deltas) = match pending.pop_front()? {
        Queued::Event(ev) => return Some(json!({ "type": "event", "event": ev }).to_string()),
        Queued::Line(line) => return Some(line),
        Queued::Update { newest, deltas } => (newest, deltas),
    };
    let mut d = deltas.remove(0);
    let event = if delta_mode {
        json!({"type": "message_update", "assistantMessageEvent": d})
    } else {
        let mut ev = serde_json::to_value(&newest).unwrap_or(Value::Null);
        if let Some(partial) = ev["assistantMessageEvent"].get("partial").cloned() {
            d["partial"] = partial;
        }
        ev["assistantMessageEvent"] = d;
        ev
    };
    if !deltas.is_empty() {
        pending.push_front(Queued::Update { newest, deltas });
    }
    Some(json!({"type": "event", "event": event}).to_string())
}

/// Turn output forwarder (D-74). Events are written before interaction lines that arrived
/// after them; while the writer is full it keeps reading, so queued updates coalesce.
async fn forward_turn(
    mut ev_rx: mpsc::UnboundedReceiver<AgentEvent>,
    mut lines_rx: mpsc::UnboundedReceiver<String>,
    out: LineTx,
    cancelled: CancellationToken,
    delta_mode: Arc<AtomicBool>,
) -> Option<String> {
    let mut end = None;
    let mut pending: VecDeque<Queued> = VecDeque::new();
    let (mut events_open, mut lines_open) = (true, true);
    // `agent_end` is withheld (D-14); updates after cancel are dropped.
    let mut take = |ev: AgentEvent, pending: &mut VecDeque<Queued>| {
        if cancelled.is_cancelled()
            && matches!(
                ev,
                AgentEvent::MessageUpdate { .. } | AgentEvent::ToolExecutionUpdate { .. }
            )
        {
            return;
        }
        if matches!(ev, AgentEvent::AgentEnd { .. }) {
            end = Some(json!({ "type": "event", "event": ev }).to_string());
        } else {
            queue_event(pending, ev);
        }
    };
    while events_open || lines_open || !pending.is_empty() {
        tokio::select! {
            biased;
            ev = ev_rx.recv(), if events_open => match ev {
                Some(ev) => {
                    take(ev, &mut pending);
                    while let Ok(ev) = ev_rx.try_recv() {
                        take(ev, &mut pending);
                    }
                }
                None => events_open = false,
            },
            line = lines_rx.recv(), if lines_open => match line {
                Some(line) => pending.push_back(Queued::Line(line)),
                None => lines_open = false,
            },
            _ = out.wait_capacity(), if !pending.is_empty() => {
                if let Some(line) = pop_line(&mut pending, delta_mode.load(Ordering::Relaxed))
                    && out.send(line).is_err()
                {
                    break;
                }
            }
        }
    }
    drop(take);
    end
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RpcCommand {
    Prompt {
        id: Option<String>,
        message: String,
    },
    Steer {
        id: Option<String>,
        message: String,
    },
    FollowUp {
        id: Option<String>,
        message: String,
    },
    /// D-61: retry after a turn that ended in error or abort.
    Continue {
        id: Option<String>,
    },
    Abort {
        id: Option<String>,
    },
    GetState {
        id: Option<String>,
    },
    GetMessages {
        id: Option<String>,
    },
    GetCommands {
        id: Option<String>,
    },
    GetPlan {
        id: Option<String>,
    },
    GetAvailableModels {
        id: Option<String>,
    },
    GetContextBreakdown {
        id: Option<String>,
    },
    SetAutoCompactThreshold {
        id: Option<String>,
        threshold: Option<u64>,
    },
    GetCacheStats {
        id: Option<String>,
    },
    GetProjectTrust {
        id: Option<String>,
    },
    SetProjectTrust {
        id: Option<String>,
        trusted: bool,
        #[serde(default)]
        remember: bool,
    },
    GetMcpResources {
        id: Option<String>,
    },
    ReadMcpResource {
        id: Option<String>,
        server: String,
        uri: String,
    },
    GetMcpPrompt {
        id: Option<String>,
        server: String,
        name: String,
        #[serde(default)]
        arguments: BTreeMap<String, String>,
    },
    DrainMcpNotifications {
        id: Option<String>,
    },
    GetMcpStatus {
        id: Option<String>,
    },
    SetModel {
        id: Option<String>,
        #[serde(alias = "modelId")]
        model_id: String,
        #[serde(default)]
        provider: Option<String>,
        #[serde(default, alias = "baseUrl")]
        base_url: Option<String>,
        #[serde(default, alias = "apiKeyEnv")]
        api_key_env: Option<String>,
        #[serde(default, alias = "apiProtocol")]
        api_protocol: Option<ApiProtocol>,
        #[serde(default, alias = "contextWindow")]
        context_window: Option<u64>,
        #[serde(default, alias = "maxTokens")]
        max_tokens: Option<u32>,
    },
    SetThinkingLevel {
        id: Option<String>,
        level: String,
    },
    Compact {
        id: Option<String>,
        #[serde(default, alias = "customInstructions")]
        custom_instructions: Option<String>,
    },
    SetAutoCompaction {
        id: Option<String>,
        enabled: bool,
    },
    SetAutoRetry {
        id: Option<String>,
        enabled: bool,
    },
    SaveSession {
        id: Option<String>,
        path: Option<String>,
    },
    LoadSession {
        id: Option<String>,
        path: String,
    },
    ClearPermissionGrants {
        id: Option<String>,
    },
    GetPendingInteractions {
        id: Option<String>,
    },
    GetPermissionState {
        id: Option<String>,
    },
    InteractionResponse {
        id: Option<String>,
        #[serde(alias = "requestId")]
        request_id: String,
        #[serde(default)]
        decision: String,
        #[serde(default)]
        selected: Vec<String>,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        remember: bool,
    },
    SetPermissionMode {
        id: Option<String>,
        mode: String,
    },
    Reset {
        id: Option<String>,
    },
    /// D-74: `full` (default) or `delta` `message_update` payloads.
    SetEventMode {
        id: Option<String>,
        mode: String,
    },
    /// D-75: first command of a connection; reattaches a detached session.
    Resume {
        id: Option<String>,
        #[serde(alias = "resumeToken")]
        resume_token: String,
        #[serde(default, alias = "afterSeq")]
        after_seq: u64,
    },
    Shutdown {
        id: Option<String>,
    },
}

const PERMISSIONS_LOCKED: &str = "permissions are locked by the server operator";

#[derive(Clone)]
pub struct WssServerConfig {
    pub listen: SocketAddr,
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
    /// `(client name, bearer token)` pairs (D-76); see `parse_token_file`.
    pub clients: Vec<(String, String)>,
    /// `DIR/<name>` is each client's workspace (D-76).
    pub client_workspaces: Option<PathBuf>,
    /// Whitespace-split argv template; `{client}` is replaced per client (D-76).
    pub client_wrapper: Vec<String>,
    pub harness: HarnessConfig,
    pub limits: WssLimits,
}

/// Client name of a single bare token.
pub const DEFAULT_CLIENT: &str = "default";
const MIN_CLIENT_TOKEN: usize = 16;

/// D-76. One bare token line (no whitespace) is the old single shared token, client
/// `default`. Otherwise every non-comment line is `name token`. Errors name the line
/// number and never echo a token.
pub fn parse_token_file(text: &str) -> Result<Vec<(String, String)>, String> {
    let lines: Vec<(usize, &str)> = text
        .lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim()))
        .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'))
        .collect();
    if let [(_, only)] = lines.as_slice()
        && !only.contains(char::is_whitespace)
    {
        return Ok(vec![(DEFAULT_CLIENT.to_owned(), (*only).to_owned())]);
    }
    let mut out: Vec<(String, String)> = Vec::new();
    for (n, line) in lines {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [name, token] = fields.as_slice() else {
            return Err(format!("token file line {n}: expected `name token`"));
        };
        if !(1..=32).contains(&name.len())
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err(format!(
                "token file line {n}: client name must match [A-Za-z0-9_-]{{1,32}}"
            ));
        }
        if token.len() < MIN_CLIENT_TOKEN {
            return Err(format!(
                "token file line {n}: token shorter than {MIN_CLIENT_TOKEN} characters"
            ));
        }
        if out.iter().any(|(m, _)| m == name) {
            return Err(format!("token file line {n}: duplicate client name"));
        }
        if out.iter().any(|(_, t)| t == token) {
            return Err(format!("token file line {n}: token already used"));
        }
        out.push(((*name).to_owned(), (*token).to_owned()));
    }
    if out.is_empty() {
        return Err("token file has no tokens".to_owned());
    }
    Ok(out)
}

/// Per-client harness config (D-76): own sessions dir, workspace and command wrapper.
/// A lone `default` client keeps the unchanged shared layout.
fn client_harness_cfg(
    config: &WssServerConfig,
    name: &str,
    seq: u64,
) -> Result<HarnessConfig, String> {
    let mut cfg = config.harness.clone();
    let mut base = config.harness.session_path.clone();
    if !(config.clients.len() == 1 && name == DEFAULT_CLIENT) {
        let dir = config
            .harness
            .base_sessions_dir()
            .ok_or("no sessions directory available")?
            .join(name);
        std::fs::create_dir_all(&dir).map_err(|e| format!("create sessions dir: {e}"))?;
        base = base.and_then(|b| Some(dir.join(b.file_name()?)));
        cfg.sessions_dir = Some(dir);
    }
    cfg.session_path = base.map(|b| connection_session_path(&b, seq));
    if let Some(root) = &config.client_workspaces {
        cfg.cwd = root.join(name);
        std::fs::create_dir_all(&cfg.cwd).map_err(|e| format!("create workspace: {e}"))?;
    }
    cfg.command_wrapper = config
        .client_wrapper
        .iter()
        .map(|a| a.replace("{client}", name))
        .collect();
    Ok(cfg)
}

/// Server-side resource limits (D-7).
#[derive(Clone, Debug)]
pub struct WssLimits {
    /// Concurrent authenticated sessions; the upgrade is rejected with 503 when full.
    pub max_connections: usize,
    /// Concurrent pre-auth handshakes (TLS + upgrade); extra TCP connections are
    /// dropped before TLS.
    pub max_pending_handshakes: usize,
    /// TLS accept plus WebSocket upgrade.
    pub handshake_timeout: Duration,
    /// Reset by any inbound or outbound frame; only fires while no prompt turn runs (D-20).
    pub idle_timeout: Duration,
    /// Server ping period; the peer is dropped after 2 x this with no inbound frame (D-20).
    pub ping_interval: Duration,
    /// A permission / ask_user prompt unanswered this long resolves as denied (D-20).
    pub interaction_timeout: Duration,
    /// A session whose socket dropped stays alive this long for `resume`; zero tears it down
    /// at disconnect (D-75).
    pub resume_grace: Duration,
    pub max_message_size: usize,
    pub max_frame_size: usize,
}

impl Default for WssLimits {
    fn default() -> Self {
        Self {
            max_connections: 8,
            max_pending_handshakes: 32,
            handshake_timeout: Duration::from_secs(10),
            idle_timeout: Duration::from_secs(15 * 60),
            ping_interval: Duration::from_secs(30),
            interaction_timeout: Duration::from_secs(120 * 60),
            resume_grace: Duration::from_secs(120),
            max_message_size: 8 << 20,
            max_frame_size: 8 << 20,
        }
    }
}

pub fn load_cert_or_key_der(path: &Path) -> Result<Vec<u8>, String> {
    let raw =
        std::fs::read(path).map_err(|err| format!("Failed to read {}: {err}", path.display()))?;
    if let Ok(text) = std::str::from_utf8(&raw)
        && text.contains("-----BEGIN ")
    {
        return decode_pem_first_block(text);
    }
    Ok(raw)
}

fn decode_pem_first_block(pem: &str) -> Result<Vec<u8>, String> {
    decode_pem_blocks(pem)?
        .into_iter()
        .next()
        .map(|(_, der)| der)
        .ok_or_else(|| "PEM file contained no encoded block".to_owned())
}

/// Every PEM block as `(label, DER)`, in file order.
fn decode_pem_blocks(pem: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut blocks = Vec::new();
    let mut current: Option<(String, String)> = None;
    let finish = |label: String, b64: String, out: &mut Vec<(String, Vec<u8>)>| {
        if b64.is_empty() {
            return Err("PEM file contained no encoded block".to_owned());
        }
        let der = BASE64_STANDARD
            .decode(b64.as_bytes())
            .map_err(|err| format!("Invalid PEM base64: {err}"))?;
        out.push((label, der));
        Ok(())
    };
    for line in pem.trim_start_matches('\u{feff}').lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("-----BEGIN ") {
            let label = rest.trim_end_matches('-').to_owned();
            current = Some((label, String::new()));
        } else if trimmed.starts_with("-----END ") {
            if let Some((label, b64)) = current.take() {
                finish(label, b64, &mut blocks)?;
            }
        } else if let Some((_, b64)) = current.as_mut() {
            b64.push_str(trimmed);
        }
    }
    if let Some((label, b64)) = current {
        finish(label, b64, &mut blocks)?;
    }
    Ok(blocks)
}

/// CA trust anchors from `path` (D-27): a PEM file yields every `CERTIFICATE`
/// block; anything else is one raw DER certificate.
pub fn load_ca_certs(path: &Path) -> Result<Vec<CertificateDer<'static>>, String> {
    let raw = std::fs::read(path)
        .map_err(|err| format!("Failed to read CA file {}: {err}", path.display()))?;
    // Text containing a PEM header anywhere (openssl output may put attribute lines first).
    let is_pem = std::str::from_utf8(&raw).is_ok_and(|t| t.contains("-----BEGIN "));
    if !is_pem {
        return Ok(vec![CertificateDer::from(raw)]);
    }
    let text = String::from_utf8_lossy(&raw);
    let certs: Vec<_> = decode_pem_blocks(&text)
        .map_err(|err| format!("CA file {}: {err}", path.display()))?
        .into_iter()
        .filter(|(label, _)| label == "CERTIFICATE")
        .map(|(_, der)| CertificateDer::from(der))
        .collect();
    if certs.is_empty() {
        return Err(format!(
            "CA file {} has PEM blocks but no CERTIFICATE block",
            path.display()
        ));
    }
    Ok(certs)
}

#[allow(deprecated)]
fn build_server_tls(cert_der: Vec<u8>, key_der: Vec<u8>) -> Result<TlsAcceptor, Fault> {
    let cert = CertificateDer::from(cert_der);
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der));
    let server_cfg =
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|_| Fault::Denied)?
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .map_err(|_| Fault::Denied)?;
    Ok(TlsAcceptor::from(Arc::new(server_cfg)))
}

/// `dirname(base)/<stem>-<unix_ms>-<seq>-<32 hex>.jsonl` (D-19). The name always passes
/// `Harness::resolve_rpc_session_path`, so a client can `load_session` it. The random part
/// makes the name a capability: every client holds the same token, so only a client that
/// was told the name (its own `sessionFile`) can load or overwrite that history (D-67).
fn connection_session_path(base: &Path, seq: u64) -> PathBuf {
    let mut stem: String = base
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("session")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    if !stem.starts_with(|c: char| c.is_ascii_alphanumeric()) {
        stem.insert(0, 's');
    }
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    base.with_file_name(format!("{stem}-{ms}-{seq}-{}.jsonl", random_hex128()))
}

/// 128 random bits as hex, from the OS RNG rustls already uses for TLS.
#[allow(deprecated)] // same ring provider as the TLS setup above
fn random_hex128() -> String {
    let mut buf = [0u8; 16];
    if rustls::crypto::ring::default_provider()
        .secure_random
        .fill(&mut buf)
        .is_err()
    {
        // TLS cannot work without the OS RNG either; SipHash keyed from it per thread
        // still keeps the name unpredictable.
        use std::hash::{BuildHasher as _, Hasher as _};
        for (i, chunk) in buf.chunks_mut(8).enumerate() {
            let mut h = std::hash::RandomState::new().build_hasher();
            h.write_usize(i);
            chunk.copy_from_slice(&h.finish().to_le_bytes());
        }
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// Constant-time byte comparison (length is not secret).
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// D-21: how long a cancelled server waits for connection tasks (session save included).
const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);

pub async fn serve_wss<F, P>(
    config: WssServerConfig,
    make_provider: F,
    cancel: CancellationToken,
    bound_addr_tx: Option<oneshot::Sender<SocketAddr>>,
) -> Result<(), Fault>
where
    F: Fn() -> Result<P, String> + Send + Sync + 'static,
    P: ModelProvider + 'static,
{
    if config.clients.is_empty() || config.clients.iter().any(|(_, t)| t.trim().is_empty()) {
        return Err(Fault::Denied);
    }
    // Fail fast on a bad harness config; Harness::new spawns nothing.
    Harness::new(config.harness.clone()).map_err(|_| Fault::Invalid)?;
    let acceptor = build_server_tls(config.cert_der.clone(), config.key_der.clone())?;
    let config = Arc::new(config);
    let listener = TcpListener::bind(config.listen)
        .await
        .map_err(|_| Fault::Transport)?;
    let local_addr = listener.local_addr().map_err(|_| Fault::Transport)?;
    if let Some(tx) = bound_addr_tx {
        let _ = tx.send(local_addr);
    }

    let make_provider = Arc::new(make_provider);
    let slots = Arc::new(Semaphore::new(config.limits.max_connections));
    let pending = Arc::new(Semaphore::new(config.limits.max_pending_handshakes));
    let registry: Registry = Arc::default();
    let limits = config.limits.clone();
    let mut conn_seq: u64 = 0;
    let mut conns = tokio::task::JoinSet::<()>::new();
    loop {
        while conns.try_join_next().is_some() {}
        let accepted = tokio::select! {
            biased;
            _ = cancel.cancelled() => break,
            res = listener.accept() => res,
        };
        let (tcp, _) = match accepted {
            Ok(pair) => pair,
            Err(_) => continue,
        };
        // Over the pre-auth cap: drop the TCP stream before any TLS work.
        let Ok(pending_permit) = pending.clone().try_acquire_owned() else {
            continue;
        };
        let slots = slots.clone();
        let limits = limits.clone();

        // Nothing (provider, harness, MCP children) is built before the client authenticates.
        let make_provider = make_provider.clone();
        // D-19: each connection gets its own session file, never the shared `--session` one
        // (built after auth, once the client is known).
        let seq = conn_seq;
        conn_seq += 1;
        let acceptor = acceptor.clone();
        let auth_headers: Vec<(String, String)> = config
            .clients
            .iter()
            .map(|(n, t)| (n.clone(), format!("Bearer {}", t.trim())))
            .collect();
        let config = config.clone();
        let conn_cancel = cancel.child_token();

        let registry = registry.clone();
        conns.spawn(async move {
            let ws_cfg = WebSocketConfig::default()
                .max_message_size(Some(limits.max_message_size))
                .max_frame_size(Some(limits.max_frame_size));
            let client_slot = Arc::new(std::sync::Mutex::new(None::<String>));
            let client_set = client_slot.clone();
            // The session permit is taken in the upgrade callback, after the token check.
            let session_permit = Arc::new(std::sync::Mutex::new(None));
            let permit_slot = session_permit.clone();
            let slots_late = slots.clone();
            let registry_check = registry.clone();
            let handshake = async {
                let tls = acceptor.accept(tcp).await.map_err(|_| ())?;
                tokio_tungstenite::accept_hdr_async_with_config(
                tls,
                move |req: &tokio_tungstenite::tungstenite::handshake::server::Request,
                      mut resp: tokio_tungstenite::tungstenite::handshake::server::Response| {
                    // Every token is compared; the match is kept, not returned early.
                    let got = req
                        .headers()
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    let mut who = None;
                    for (name, header) in &auth_headers {
                        if ct_eq(got.as_bytes(), header.as_bytes()) {
                            who = Some(name.clone());
                        }
                    }
                    let authorized = who.is_some();
                    *client_set.lock().unwrap() = who;
                    if !authorized {
                        let reject = Response::builder()
                            .status(StatusCode::UNAUTHORIZED)
                            .body(Some("unauthorized".into()))
                            .unwrap();
                        return Err(reject);
                    }
                    match slots.try_acquire_owned() {
                        Ok(p) => *permit_slot.lock().unwrap() = Some(p),
                        // Full of detached sessions: a reconnect must still get in to resume
                        // one (D-75); without a permit it may only resume.
                        Err(_) if !registry_check.lock().unwrap().is_empty() => {}
                        Err(_) => {
                            let reject = Response::builder()
                                .status(StatusCode::SERVICE_UNAVAILABLE)
                                .body(Some("too many sessions".into()))
                                .unwrap();
                            return Err(reject);
                        }
                    }
                    let wants_subproto = req
                        .headers()
                        .get("sec-websocket-protocol")
                        .and_then(|v| v.to_str().ok())
                        .is_some_and(|list| {
                            list.split(',')
                                .any(|item| item.trim() == AGENT_WSS_SUBPROTOCOL)
                        });
                    if wants_subproto {
                        resp.headers_mut().insert(
                            "sec-websocket-protocol",
                            HeaderValue::from_static(AGENT_WSS_SUBPROTOCOL),
                        );
                    }
                    Ok(resp)
                },
                Some(ws_cfg),
            )
            .await
            .map_err(|_| ())
            };
            let handshake_res = tokio::time::timeout(limits.handshake_timeout, handshake).await;
            let mut permit = session_permit.lock().unwrap().take();
            // A connection let in without a session slot (resume-only) keeps its pre-auth
            // permit until its first frame is handled, so such connections stay capped.
            let resume_only_permit = permit.is_none().then_some(pending_permit);
            let Ok(Ok(ws)) = handshake_res else {
                return;
            };
            let Some(client) = client_slot.lock().unwrap().take() else {
                return;
            };
            let grace = limits.resume_grace;
            let close_bound = limits.idle_timeout.min(Duration::from_secs(5));
            let (mut ws_write, mut ws_read) = ws.split();

            // With reattach on, the first frame decides: `resume` attaches to a detached
            // session, anything else starts a new one (and is handled once it is up).
            let mut stash = None;
            if !grace.is_zero() {
                let wait = if permit.is_some() {
                    FIRST_FRAME_WAIT
                } else {
                    limits.handshake_timeout
                };
                if let Ok(first) = tokio::time::timeout(wait, ws_read.next()).await {
                    if let Some(Ok(WsMessage::Text(text))) = &first
                        && let Ok(RpcCommand::Resume {
                            id,
                            resume_token,
                            after_seq,
                        }) = parse_rpc_command(text)
                    {
                        let found =
                            find_and_attach(&registry, &client, &resume_token, after_seq).await;
                        let Some((entry, attached, kick, epoch)) = found else {
                            let mut obj = json!({
                                "type": "response", "command": "resume", "success": false,
                                "error": "unknown or expired resume token",
                            });
                            if let Some(id) = id {
                                obj["id"] = Value::String(id);
                            }
                            let _ = tokio::time::timeout(
                                close_bound,
                                ws_write.send(WsMessage::text(obj.to_string())),
                            )
                            .await;
                            let _ = tokio::time::timeout(close_bound, ws_write.close()).await;
                            return;
                        };
                        // The detached session already holds its own slot.
                        drop((permit, resume_only_permit));
                        let mut obj = match attached.gap {
                            None => json!({
                                "type": "response", "command": "resume", "success": true,
                                "data": {"seq": attached.seq},
                            }),
                            Some(oldest) => json!({
                                "type": "response", "command": "resume", "success": false,
                                "error": "resume_gap",
                                "data": {"seq": attached.seq, "oldestSeq": oldest},
                            }),
                        };
                        if let Some(id) = id {
                            obj["id"] = Value::String(id);
                        }
                        let mut replay = vec![obj.to_string()];
                        replay.extend(attached.replay);
                        socket_loop(
                            &mut ws_write,
                            &mut ws_read,
                            None,
                            replay,
                            attached.live,
                            &entry,
                            &limits,
                            kick,
                        )
                        .await;
                        spawn_grace_timer(entry, epoch, grace);
                        drop((ws_write, ws_read));
                        return;
                    }
                    stash = Some(first);
                }
            }
            drop(resume_only_permit);
            // A new session needs its own slot (none was free at upgrade when `permit` is None).
            let Some(permit) = permit
                .take()
                .or_else(|| slots_late.try_acquire_owned().ok())
            else {
                let _ = tokio::time::timeout(close_bound, ws_write.close()).await;
                return;
            };

            // A build failure closes only this connection, but is logged for the operator.
            let provider = match make_provider() {
                Ok(p) => p,
                Err(err) => {
                    eprintln!("wss-serve: session init failed: {err}");
                    let _ = tokio::time::timeout(close_bound, ws_write.close()).await;
                    return;
                }
            };
            let harness_cfg = match client_harness_cfg(&config, &client, seq) {
                Ok(c) => c,
                Err(err) => {
                    eprintln!("wss-serve: session init failed: {err}");
                    let _ = tokio::time::timeout(close_bound, ws_write.close()).await;
                    return;
                }
            };
            let harness = match Harness::new(harness_cfg) {
                Ok(h) => h,
                Err(err) => {
                    eprintln!("wss-serve: session init failed: {err:?}");
                    let _ = tokio::time::timeout(close_bound, ws_write.close()).await;
                    return;
                }
            };
            let (cmd_tx, cmd_rx) = mpsc::channel::<RpcCommand>(32);
            let (out_tx, out_rx) = line_channel();
            let (attach_tx, attach_rx) = mpsc::channel::<Attach>(4);

            harness
                .interaction_broker()
                .set_timeout(Some(limits.interaction_timeout));
            let busy = Arc::new(AtomicBool::new(false));
            let token = random_hex128();
            let entry = Arc::new(SessionEntry {
                owner: client.clone(),
                token: token.clone(),
                cmd_tx,
                out_tx: out_tx.clone(),
                busy: busy.clone(),
                attach_tx,
                kick: std::sync::Mutex::new(CancellationToken::new()),
                epoch: std::sync::atomic::AtomicU64::new(0),
                cancel: conn_cancel.clone(),
            });
            tokio::spawn(pump(out_rx, attach_rx));
            let _ = out_tx.send(
                json!({"type": "event", "event": {"type": "session_started", "resumeToken": token}})
                    .to_string(),
            );
            let session_task = tokio::spawn(drive_rpc_session_observed(
                harness,
                provider,
                cmd_rx,
                out_tx,
                conn_cancel.clone(),
                busy,
            ));
            if !grace.is_zero() {
                registry.lock().unwrap().push(entry.clone());
            }
            if let Some((attached, kick, epoch)) = attach(&entry, 0).await {
                socket_loop(
                    &mut ws_write,
                    &mut ws_read,
                    stash,
                    attached.replay,
                    attached.live,
                    &entry,
                    &limits,
                    kick,
                )
                .await;
                if grace.is_zero() {
                    conn_cancel.cancel();
                } else {
                    spawn_grace_timer(entry.clone(), epoch, grace);
                }
                drop((ws_write, ws_read));
            } else {
                conn_cancel.cancel();
            }
            let _ = session_task.await;
            registry.lock().unwrap().retain(|e| !Arc::ptr_eq(e, &entry));
            entry.cancel.cancel();
            drop(permit);
        });
    }

    // D-21: cancelled connections finish their session save, bounded by SHUTDOWN_GRACE.
    let _ = tokio::time::timeout(SHUTDOWN_GRACE, async {
        while conns.join_next().await.is_some() {}
    })
    .await;
    Ok(())
}

// ---- D-75 reattach: seq, replay ring, detached sessions ----

const RING_LINES: usize = 2000;
const RING_BYTES: usize = 8 << 20;
/// Lines the pump may queue ahead of the attached socket before it waits (keeps D-74 pressure).
const LIVE_QUEUE: usize = 64;
/// How long a new connection waits for its first frame before starting a session; a
/// resuming client sends `resume` straight after the upgrade.
const FIRST_FRAME_WAIT: Duration = Duration::from_millis(250);
const RESUME_FIRST: &str = "resume must be the first command on a connection";

/// The last lines of a session with their `seq`, bounded by count and total bytes.
struct Ring {
    lines: VecDeque<(u64, String)>,
    bytes: usize,
    next_seq: u64,
    max_lines: usize,
    max_bytes: usize,
}

impl Ring {
    fn new(max_lines: usize, max_bytes: usize) -> Self {
        Self {
            lines: VecDeque::new(),
            bytes: 0,
            next_seq: 1,
            max_lines,
            max_bytes,
        }
    }

    /// Stamps `"seq":n` into the JSON object `line`, stores it, and returns the stamped line.
    /// The newest line is always kept, even if it alone exceeds the byte bound.
    fn push(&mut self, line: String) -> String {
        let seq = self.next_seq;
        self.next_seq += 1;
        let line = match line.strip_prefix('{') {
            Some(rest) if rest.starts_with('}') => format!("{{\"seq\":{seq}{rest}"),
            Some(rest) => format!("{{\"seq\":{seq},{rest}"),
            None => line,
        };
        self.bytes += line.len();
        self.lines.push_back((seq, line.clone()));
        while self.lines.len() > 1
            && (self.lines.len() > self.max_lines || self.bytes > self.max_bytes)
        {
            if let Some((_, old)) = self.lines.pop_front() {
                self.bytes -= old.len();
            }
        }
        line
    }

    fn last_seq(&self) -> u64 {
        self.next_seq - 1
    }

    /// Lines with `seq > after`, plus `Some(oldest kept seq)` when some of them were dropped.
    fn since(&self, after: u64) -> (Vec<String>, Option<u64>) {
        let oldest = self.lines.front().map_or(self.next_seq, |l| l.0);
        let gap = (oldest > after.saturating_add(1)).then_some(oldest);
        let lines = self
            .lines
            .iter()
            .filter(|l| l.0 > after)
            .map(|l| l.1.clone())
            .collect();
        (lines, gap)
    }
}

struct Attach {
    after: u64,
    reply: oneshot::Sender<Attached>,
}

struct Attached {
    /// Newest seq at attach time.
    seq: u64,
    gap: Option<u64>,
    replay: Vec<String>,
    live: mpsc::Receiver<String>,
}

fn attach_to(ring: &Ring, sink: &mut Option<mpsc::Sender<String>>, a: Attach) {
    let (tx, live) = mpsc::channel(LIVE_QUEUE);
    let (replay, gap) = ring.since(a.after);
    let attached = Attached {
        seq: ring.last_seq(),
        gap,
        replay,
        live,
    };
    if a.reply.send(attached).is_ok() {
        *sink = Some(tx);
    }
}

/// Owns the session's output: stamps and records every line, and hands it to the attached
/// socket if there is one. Detached, a line goes to the ring only, so the forwarder never
/// stalls; attached, a slow socket makes this wait, which backs up `LineTx` (D-74). A new
/// attach snapshots the ring and swaps the sink in one step, so replay and live never overlap.
async fn pump(mut out_rx: LineRx, mut attach_rx: mpsc::Receiver<Attach>) {
    let mut ring = Ring::new(RING_LINES, RING_BYTES);
    let mut sink: Option<mpsc::Sender<String>> = None;
    loop {
        tokio::select! {
            biased;
            Some(a) = attach_rx.recv() => attach_to(&ring, &mut sink, a),
            line = out_rx.recv() => {
                let Some(line) = line else { break };
                let line = ring.push(line);
                let Some(tx) = sink.clone() else { continue };
                tokio::select! {
                    biased;
                    // The line is in the ring, so the new socket's replay covers it.
                    Some(a) = attach_rx.recv() => attach_to(&ring, &mut sink, a),
                    sent = tx.send(line) => if sent.is_err() { sink = None },
                }
            }
        }
    }
}

/// A live session. Present in the registry only while `--resume-grace-secs` > 0.
struct SessionEntry {
    owner: String,
    /// The resume capability.
    token: String,
    cmd_tx: mpsc::Sender<RpcCommand>,
    out_tx: LineTx,
    busy: Arc<AtomicBool>,
    attach_tx: mpsc::Sender<Attach>,
    /// Closes the currently attached socket when a newer one attaches.
    kick: std::sync::Mutex<CancellationToken>,
    /// Bumped per attach; a grace timer only fires if no attach happened since it started.
    epoch: std::sync::atomic::AtomicU64,
    /// Tears the session down.
    cancel: CancellationToken,
}

type Registry = Arc<std::sync::Mutex<Vec<Arc<SessionEntry>>>>;

/// Attaches a socket: returns the replay/live feed, the token that kicks this socket when
/// a newer one attaches, and this attach's epoch.
async fn attach(entry: &SessionEntry, after: u64) -> Option<(Attached, CancellationToken, u64)> {
    let (reply, rx) = oneshot::channel();
    entry.attach_tx.send(Attach { after, reply }).await.ok()?;
    let attached = rx.await.ok()?;
    let kick = CancellationToken::new();
    std::mem::replace(&mut *entry.kick.lock().unwrap(), kick.clone()).cancel();
    let epoch = entry.epoch.fetch_add(1, Ordering::SeqCst) + 1;
    Some((attached, kick, epoch))
}

/// The session `token` resumes, if it belongs to `owner`. Tokens are compared in constant time.
async fn find_and_attach(
    registry: &Registry,
    owner: &str,
    token: &str,
    after: u64,
) -> Option<(Arc<SessionEntry>, Attached, CancellationToken, u64)> {
    let entry = registry
        .lock()
        .unwrap()
        .iter()
        .find(|e| e.owner == owner && ct_eq(e.token.as_bytes(), token.as_bytes()))
        .cloned()?;
    let (attached, kick, epoch) = attach(&entry, after).await?;
    Some((entry, attached, kick, epoch))
}

/// Tears the session down after `grace` unless a socket attached since `epoch`.
fn spawn_grace_timer(entry: Arc<SessionEntry>, epoch: u64, grace: Duration) {
    tokio::spawn(async move {
        tokio::select! {
            _ = tokio::time::sleep(grace) => {
                if entry.epoch.load(Ordering::SeqCst) == epoch {
                    entry.cancel.cancel();
                }
            }
            _ = entry.cancel.cancelled() => {}
        }
    });
}

type WsSink = futures_util::stream::SplitSink<
    tokio_tungstenite::WebSocketStream<tokio_rustls::server::TlsStream<tokio::net::TcpStream>>,
    WsMessage,
>;
type WsStream = futures_util::stream::SplitStream<
    tokio_tungstenite::WebSocketStream<tokio_rustls::server::TlsStream<tokio::net::TcpStream>>,
>;

/// One socket attached to a session: writes `replay` then live lines, forwards commands.
/// Returns when the socket ends (closed, timed out, kicked) or the session is cancelled;
/// the caller decides whether the session outlives it.
#[allow(clippy::too_many_arguments)]
async fn socket_loop(
    ws_write: &mut WsSink,
    ws_read: &mut WsStream,
    first: Option<Option<Result<WsMessage, tokio_tungstenite::tungstenite::Error>>>,
    replay: Vec<String>,
    mut live: mpsc::Receiver<String>,
    entry: &SessionEntry,
    limits: &WssLimits,
    kick: CancellationToken,
) {
    let io_bound = limits.idle_timeout;
    let close_bound = limits.idle_timeout.min(Duration::from_secs(5));
    let mut first = first;
    for line in replay {
        if !matches!(
            tokio::time::timeout(io_bound, ws_write.send(WsMessage::text(line))).await,
            Ok(Ok(()))
        ) {
            return;
        }
    }
    let idle_sleep = tokio::time::sleep(limits.idle_timeout);
    tokio::pin!(idle_sleep);
    let mut last_inbound = Instant::now();
    let mut ping =
        tokio::time::interval_at(Instant::now() + limits.ping_interval, limits.ping_interval);
    loop {
        tokio::select! {
            biased;
            _ = entry.cancel.cancelled() => {
                let _ = tokio::time::timeout(close_bound, ws_write.close()).await;
                break;
            }
            _ = kick.cancelled() => {
                let _ = tokio::time::timeout(close_bound, ws_write.close()).await;
                break;
            }
            _ = &mut idle_sleep => {
                if entry.busy.load(Ordering::Relaxed) {
                    idle_sleep.as_mut().reset(Instant::now() + limits.idle_timeout);
                    continue;
                }
                let _ = tokio::time::timeout(close_bound, ws_write.close()).await;
                break;
            }
            _ = ping.tick() => {
                if last_inbound.elapsed() > 2 * limits.ping_interval {
                    let _ = tokio::time::timeout(close_bound, ws_write.close()).await;
                    break;
                }
                if !matches!(
                    tokio::time::timeout(io_bound, ws_write.send(WsMessage::Ping(vec![].into()))).await,
                    Ok(Ok(()))
                ) {
                    break;
                }
            }
            out_line = live.recv() => {
                idle_sleep.as_mut().reset(Instant::now() + limits.idle_timeout);
                match out_line {
                    Some(line) => {
                        if !matches!(
                            tokio::time::timeout(io_bound, ws_write.send(WsMessage::text(line))).await,
                            Ok(Ok(()))
                        ) {
                            break;
                        }
                    }
                    None => {
                        let _ = tokio::time::timeout(close_bound, ws_write.close()).await;
                        break;
                    }
                }
            }
            inbound = async {
                match first.take() {
                    Some(m) => m,
                    None => ws_read.next().await,
                }
            } => {
                last_inbound = Instant::now();
                idle_sleep.as_mut().reset(Instant::now() + limits.idle_timeout);
                match inbound {
                    Some(Ok(WsMessage::Text(text))) => {
                        match parse_rpc_command(&text) {
                            Ok(cmd) => {
                                if !matches!(
                                    tokio::time::timeout(io_bound, entry.cmd_tx.send(cmd)).await,
                                    Ok(Ok(()))
                                ) {
                                    break;
                                }
                            }
                            Err(line) => {
                                let _ = entry.out_tx.send(line);
                            }
                        }
                    }
                    Some(Ok(WsMessage::Binary(_))) => {
                        send_err(&entry.out_tx, None, "parse", "Binary frames are not supported; send RPC commands as text frames");
                    }
                    Some(Ok(WsMessage::Ping(payload))) => {
                        if !matches!(
                            tokio::time::timeout(io_bound, ws_write.send(WsMessage::Pong(payload))).await,
                            Ok(Ok(()))
                        ) {
                            break;
                        }
                    }
                    Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }
    let _ = tokio::time::timeout(close_bound, ws_write.close()).await;
}

struct ActiveTurn<P: ModelProvider> {
    prompt_id: Option<String>,
    cancel: CancellationToken,
    done_rx: oneshot::Receiver<(Harness, P, Result<(), String>)>,
    /// Forwards events; withholds `agent_end` and returns its line (D-14).
    forwarder: tokio::task::JoinHandle<Option<String>>,
    /// Interaction lines (requests, cancellations) raised during the turn, written by the
    /// forwarder after every event sent before them, so a prompt never precedes its
    /// `tool_execution_start` and a cancellation never precedes its prompt.
    lines: mpsc::UnboundedSender<String>,
}

/// A background MCP connect; dropping it aborts the connect (stdio children are `kill_on_drop`).
struct PendingMcp(tokio::task::JoinHandle<McpManager>);

impl Drop for PendingMcp {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn start_mcp(harness: &Harness) -> Option<PendingMcp> {
    harness.mcp_connect_task().map(PendingMcp)
}

async fn await_mcp(p: &mut Option<PendingMcp>) -> Result<McpManager, tokio::task::JoinError> {
    match p {
        Some(p) => (&mut p.0).await,
        None => std::future::pending().await,
    }
}

/// Attach a finished connect to `harness` and emit `mcp_ready` (D-15). A failed connect
/// leaves a non-ACHL session running without MCP; returns the error so ACHL mode can fail closed.
fn attach_ready(
    harness: &mut Harness,
    res: Result<McpManager, tokio::task::JoinError>,
    out_tx: &impl LineSink,
) -> Result<(), String> {
    let mut extra = Vec::new();
    let mut attach_err = None;
    match res {
        Ok(mgr) => {
            if let Err(err) = harness.attach_mcp(mgr) {
                extra.push(format!("mcp attach failed: {err}"));
                attach_err = Some(err);
            }
        }
        Err(err) => {
            let msg = format!("mcp connect failed: {err}");
            extra.push(msg.clone());
            attach_err = Some(msg);
        }
    }
    let mut diagnostics = harness.mcp_diagnostics().to_vec();
    diagnostics.extend(extra);
    let _ = out_tx.send(
        json!({
            "type": "event",
            "event": {
                "type": "mcp_ready",
                "servers": harness.mcp_servers(),
                "diagnostics": diagnostics,
            }
        })
        .to_string(),
    );
    match attach_err {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

const MCP_WAIT_REPLAY_CAP: usize = 64;

#[allow(clippy::large_enum_variant)] // transient, never stored
enum McpWait {
    Ready(Result<McpManager, tokio::task::JoinError>),
    /// `abort` arrived: the waiting prompt is dropped and the abort already answered.
    Aborted,
    /// Session cancelled or command channel closed.
    Closed,
}

/// Next command: replayed ones first, then the channel.
async fn next_cmd(
    replay: &mut VecDeque<RpcCommand>,
    cmd_rx: &mut mpsc::Receiver<RpcCommand>,
) -> Option<RpcCommand> {
    match replay.pop_front() {
        Some(c) => Some(c),
        None => cmd_rx.recv().await,
    }
}

/// Wait for the pending MCP connect while a prompt is parked on it. `abort` and `get_state`
/// are answered immediately; other commands are queued in `replay` (capped) and handled
/// once the wait ends. In ACHL mode only `abort`, `get_state`, and `get_context_breakdown`
/// are accepted; any second `prompt` or forbidden command is rejected immediately.
#[allow(clippy::too_many_arguments)]
async fn wait_mcp_ready(
    pending: &mut Option<PendingMcp>,
    cmd_rx: &mut mpsc::Receiver<RpcCommand>,
    replay: &mut VecDeque<RpcCommand>,
    cancel: &CancellationToken,
    out_tx: &impl LineSink,
    snapshot: &HarnessStateSnapshot,
    interactions: &InteractionBroker,
    achl_mode: bool,
) -> McpWait {
    loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => return McpWait::Closed,
            res = await_mcp(pending) => {
                *pending = None;
                return McpWait::Ready(res);
            }
            cmd = cmd_rx.recv() => match cmd {
                None => return McpWait::Closed,
                Some(RpcCommand::Abort { id }) => {
                    send_ok(out_tx, id, "abort", Value::Null);
                    if achl_mode { *pending=None; }
                    return McpWait::Aborted;
                }
                Some(RpcCommand::Shutdown { id }) if !achl_mode => {
                    send_ok(out_tx, id, "shutdown", Value::Null);
                    return McpWait::Closed;
                }
                Some(RpcCommand::GetState { id }) => {
                    let mut snap = snapshot.clone();
                    snap.is_streaming = false;
                    apply_live_permissions(&mut snap, interactions);
                    send_ok(out_tx, id, "get_state", serde_json::to_value(snap).unwrap());
                }
                Some(RpcCommand::GetContextBreakdown { id }) if achl_mode => {
                    send_ok(
                        out_tx,
                        id,
                        "get_context_breakdown",
                        serde_json::to_value(&snapshot.context).unwrap(),
                    );
                }
                Some(RpcCommand::Prompt { id, .. }) if achl_mode => {
                    send_err(out_tx, id, "prompt", "Agent is already waiting for MCP connect");
                }
                Some(other) if achl_mode => {
                    send_err(out_tx, rpc_cmd_id(&other), rpc_cmd_name(&other), "command denied in ACHL mode");
                }
                Some(other) if replay.len() < MCP_WAIT_REPLAY_CAP => replay.push_back(other),
                Some(_) => send_err(out_tx, None, "rpc", "busy: waiting for MCP connect"),
            }
        }
    }
}

/// `wait_mcp_ready` plus `attach_ready` on success: the one place a parked prompt waits.
#[allow(clippy::too_many_arguments)]
async fn wait_and_attach(
    harness: &mut Harness,
    pending: &mut Option<PendingMcp>,
    cmd_rx: &mut mpsc::Receiver<RpcCommand>,
    replay: &mut VecDeque<RpcCommand>,
    cancel: &CancellationToken,
    out_tx: &impl LineSink,
    snapshot: &HarnessStateSnapshot,
    interactions: &InteractionBroker,
    achl_mode: bool,
    mcp_attach_error: &mut Option<String>,
) -> Option<McpWait> {
    match wait_mcp_ready(
        pending,
        cmd_rx,
        replay,
        cancel,
        out_tx,
        snapshot,
        interactions,
        achl_mode,
    )
    .await
    {
        McpWait::Ready(res) => {
            if let Err(err) = attach_ready(harness, res, out_tx)
                && achl_mode
            {
                *mcp_attach_error = Some(err);
            }
            None
        }
        other => Some(other),
    }
}

pub fn rpc_cmd_name(cmd: &RpcCommand) -> &'static str {
    match cmd {
        RpcCommand::Prompt { .. } => "prompt",
        RpcCommand::Steer { .. } => "steer",
        RpcCommand::FollowUp { .. } => "follow_up",
        RpcCommand::Continue { .. } => "continue",
        RpcCommand::Abort { .. } => "abort",
        RpcCommand::GetState { .. } => "get_state",
        RpcCommand::GetMessages { .. } => "get_messages",
        RpcCommand::GetCommands { .. } => "get_commands",
        RpcCommand::GetPlan { .. } => "get_plan",
        RpcCommand::GetAvailableModels { .. } => "get_available_models",
        RpcCommand::GetContextBreakdown { .. } => "get_context_breakdown",
        RpcCommand::SetAutoCompactThreshold { .. } => "set_auto_compact_threshold",
        RpcCommand::GetCacheStats { .. } => "get_cache_stats",
        RpcCommand::GetProjectTrust { .. } => "get_project_trust",
        RpcCommand::SetProjectTrust { .. } => "set_project_trust",
        RpcCommand::GetMcpResources { .. } => "get_mcp_resources",
        RpcCommand::ReadMcpResource { .. } => "read_mcp_resource",
        RpcCommand::GetMcpPrompt { .. } => "get_mcp_prompt",
        RpcCommand::DrainMcpNotifications { .. } => "drain_mcp_notifications",
        RpcCommand::GetMcpStatus { .. } => "get_mcp_status",
        RpcCommand::SetModel { .. } => "set_model",
        RpcCommand::SetThinkingLevel { .. } => "set_thinking_level",
        RpcCommand::Compact { .. } => "compact",
        RpcCommand::SetAutoCompaction { .. } => "set_auto_compaction",
        RpcCommand::SetAutoRetry { .. } => "set_auto_retry",
        RpcCommand::SaveSession { .. } => "save_session",
        RpcCommand::LoadSession { .. } => "load_session",
        RpcCommand::ClearPermissionGrants { .. } => "clear_permission_grants",
        RpcCommand::GetPendingInteractions { .. } => "get_pending_interactions",
        RpcCommand::GetPermissionState { .. } => "get_permission_state",
        RpcCommand::InteractionResponse { .. } => "interaction_response",
        RpcCommand::SetPermissionMode { .. } => "set_permission_mode",
        RpcCommand::Reset { .. } => "reset",
        RpcCommand::SetEventMode { .. } => "set_event_mode",
        RpcCommand::Resume { .. } => "resume",
        RpcCommand::Shutdown { .. } => "shutdown",
    }
}

pub fn rpc_cmd_id(cmd: &RpcCommand) -> Option<String> {
    match cmd {
        RpcCommand::Prompt { id, .. }
        | RpcCommand::Steer { id, .. }
        | RpcCommand::FollowUp { id, .. }
        | RpcCommand::Continue { id }
        | RpcCommand::Abort { id }
        | RpcCommand::GetState { id }
        | RpcCommand::GetMessages { id }
        | RpcCommand::GetCommands { id }
        | RpcCommand::GetPlan { id }
        | RpcCommand::GetAvailableModels { id }
        | RpcCommand::GetContextBreakdown { id }
        | RpcCommand::SetAutoCompactThreshold { id, .. }
        | RpcCommand::GetCacheStats { id }
        | RpcCommand::GetProjectTrust { id }
        | RpcCommand::SetProjectTrust { id, .. }
        | RpcCommand::GetMcpResources { id }
        | RpcCommand::ReadMcpResource { id, .. }
        | RpcCommand::GetMcpPrompt { id, .. }
        | RpcCommand::DrainMcpNotifications { id }
        | RpcCommand::GetMcpStatus { id }
        | RpcCommand::SetModel { id, .. }
        | RpcCommand::SetThinkingLevel { id, .. }
        | RpcCommand::Compact { id, .. }
        | RpcCommand::SetAutoCompaction { id, .. }
        | RpcCommand::SetAutoRetry { id, .. }
        | RpcCommand::SaveSession { id, .. }
        | RpcCommand::LoadSession { id, .. }
        | RpcCommand::ClearPermissionGrants { id }
        | RpcCommand::GetPendingInteractions { id }
        | RpcCommand::GetPermissionState { id }
        | RpcCommand::InteractionResponse { id, .. }
        | RpcCommand::SetPermissionMode { id, .. }
        | RpcCommand::Reset { id }
        | RpcCommand::SetEventMode { id, .. }
        | RpcCommand::Resume { id, .. }
        | RpcCommand::Shutdown { id } => id.clone(),
    }
}

pub fn is_achl_allowed_command(cmd: &RpcCommand) -> bool {
    matches!(
        cmd,
        RpcCommand::Prompt { .. }
            | RpcCommand::GetState { .. }
            | RpcCommand::GetContextBreakdown { .. }
            | RpcCommand::Abort { .. }
    )
}

pub async fn drive_rpc_session<P: ModelProvider + 'static>(
    harness: Harness,
    provider: P,
    cmd_rx: mpsc::Receiver<RpcCommand>,
    out_tx: LineTx,
    cancel: CancellationToken,
) {
    drive_rpc_session_observed(
        harness,
        provider,
        cmd_rx,
        out_tx,
        cancel,
        Arc::new(AtomicBool::new(false)),
    )
    .await
}

/// `busy` is true exactly while a prompt turn is active (read by the idle timer, D-20).
pub async fn drive_rpc_session_observed<P: ModelProvider + 'static>(
    harness: Harness,
    provider: P,
    mut cmd_rx: mpsc::Receiver<RpcCommand>,
    out_tx: LineTx,
    cancel: CancellationToken,
    busy: Arc<AtomicBool>,
) {
    let interactions = harness.interaction_broker();
    let mut interaction_rx = interactions.attach_outbound();
    let queues = harness.queue_handle();
    let plan_handle = harness.registry().plan_handle();
    let available_models = provider.available_models();
    let mut cached_snapshot = harness.state_snapshot();
    let mut cached_commands = harness.commands();
    let mut cached_mcp_tools = harness
        .mcp_manager()
        .map(|m| m.tools().to_vec())
        .unwrap_or_default();
    let mut mcp_pending = start_mcp(&harness);
    let mut replay: VecDeque<RpcCommand> = VecDeque::new();
    let mut idle = Some((harness, provider));
    let mut active: Option<ActiveTurn<P>> = None;
    let mut trust_prompted = false;
    let delta_mode = Arc::new(AtomicBool::new(false));
    let mut pending_trust: Option<(InteractionRequest, String)> = None;
    let permissions_locked = idle
        .as_ref()
        .is_some_and(|(h, _)| h.config().lock_permissions);
    let achl_mode = idle
        .as_ref()
        .is_some_and(|(h, _)| h.config().achl.is_some());
    let mut seen_prompt_ids = std::collections::BTreeSet::<String>::new();
    let mut replayed_inbox_ids = std::collections::BTreeSet::<String>::new();
    if let Some((h, _)) = idle.as_ref()
        && h.config().session_path.is_some()
    {
        for acked_id in h.session_inbox().acked_ids() {
            seen_prompt_ids.insert(acked_id);
        }
        let mut inbox_snapshot = h.session_inbox().clone();
        for entry in drain_unacked_inbox_for_replay(&mut inbox_snapshot, &mut replayed_inbox_ids) {
            if let Some(msg) = entry
                .payload
                .as_ref()
                .and_then(|v| v.get("message"))
                .and_then(Value::as_str)
            {
                replay.push_back(RpcCommand::Prompt {
                    id: Some(entry.id),
                    message: msg.to_owned(),
                });
            }
        }
    }
    let mut mcp_attach_error: Option<String> = None;

    macro_rules! refresh_caches {
        ($h:expr) => {
            cached_snapshot = $h.state_snapshot();
            cached_commands = $h.commands();
            cached_mcp_tools = $h
                .mcp_manager()
                .map(|m| m.tools().to_vec())
                .unwrap_or_default();
        };
    }

    loop {
        busy.store(active.is_some(), Ordering::Relaxed);
        if let Some(mut turn) = active.take() {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    cancel_all_interactions(&interactions, &out_tx, &turn.cancel);
                    let _ = turn.done_rx.await;
                    break;
                }
                Some(req) = interaction_rx.recv() => {
                    emit_interaction_request(&turn.lines, &req);
                    active = Some(turn);
                }
                res = &mut turn.done_rx => {
                    while let Ok(req) = interaction_rx.try_recv() {
                        emit_interaction_request(&turn.lines, &req);
                    }
                    drop(turn.lines);
                    let turn_prompt_id = turn.prompt_id.clone();
                    if let Ok((mut h, p, run_res)) = res {
                        let end = turn.forwarder.await.ok().flatten();
                        if h.config().session_path.is_some()
                            && let Some(ref pid) = turn_prompt_id
                        {
                            let _ = h.ack_inbox_command(pid);
                        }
                        cached_snapshot = h.state_snapshot();
                        idle = Some((h, p));
                        if let Err(err) = run_res {
                            let mut err_env = json!({
                                "type": "event",
                                "event": {
                                    "type": "turn_error",
                                    "error": err,
                                }
                            });
                            if achl_mode && let Some(ref pid) = turn_prompt_id {
                                err_env["promptId"] = Value::String(pid.clone());
                            }
                            let _ = out_tx.send(err_env.to_string());
                        }
                        if let Some(end) = end {
                            if achl_mode && let Some(ref pid) = turn_prompt_id {
                                if let Ok(mut parsed) = serde_json::from_str::<Value>(&end) {
                                    parsed["promptId"] = Value::String(pid.clone());
                                    let _ = out_tx.send(parsed.to_string());
                                } else {
                                    let _ = out_tx.send(end);
                                }
                            } else {
                                let _ = out_tx.send(end);
                            }
                        }
                    } else {
                        if achl_mode {
                            let mut err_env = json!({
                                "type": "event",
                                "event": {
                                    "type": "turn_error",
                                    "error": "turn worker terminated unexpectedly",
                                }
                            });
                            if let Some(ref pid) = turn_prompt_id {
                                err_env["promptId"] = Value::String(pid.clone());
                            }
                            let _ = out_tx.send(err_env.to_string());
                        }
                        break;
                    }
                }
                cmd = next_cmd(&mut replay, &mut cmd_rx) => {
                    let Some(cmd) = cmd else {
                        cancel_all_interactions(&interactions, &out_tx, &turn.cancel);
                        let _ = turn.done_rx.await;
                        break;
                    };
                    match cmd {
                        ref c if achl_mode && !is_achl_allowed_command(c) => {
                            send_err(
                                &out_tx,
                                rpc_cmd_id(c),
                                rpc_cmd_name(c),
                                "command denied in ACHL mode",
                            );
                        }
                        RpcCommand::Abort { id } => {
                            cancel_all_interactions(&interactions, &turn.lines, &turn.cancel);
                            send_ok(&turn.lines, id, "abort", json!({"aborted": true}));
                        }
                        RpcCommand::SetEventMode { id, mode } => {
                            match mode.as_str() {
                                "full" | "delta" => {
                                    delta_mode.store(mode == "delta", Ordering::Relaxed);
                                    send_ok(&turn.lines, id, "set_event_mode", json!({"mode": mode}));
                                }
                                _ => send_err(&turn.lines, id, "set_event_mode", "mode must be \"full\" or \"delta\""),
                            }
                        }
                        RpcCommand::Steer { id, message } => {
                            queues.steer(message);
                            send_ok(&out_tx, id, "steer", json!({"disposition": "queued"}));
                        }
                        RpcCommand::FollowUp { id, message } => {
                            queues.follow_up(message);
                            send_ok(&out_tx, id, "follow_up", json!({"disposition": "queued"}));
                        }
                        RpcCommand::GetState { id } => {
                            let mut snap = cached_snapshot.clone();
                            snap.is_streaming = true;
                            let (s_cnt, f_cnt) = queues.counts();
                            snap.pending_steering = s_cnt;
                            snap.pending_follow_up = f_cnt;
                            apply_live_permissions(&mut snap, &interactions);
                            send_ok(&out_tx, id, "get_state", serde_json::to_value(snap).unwrap());
                        }
                        RpcCommand::GetCommands { id } => {
                            send_ok(
                                &out_tx,
                                id,
                                "get_commands",
                                json!({"commands": cached_commands}),
                            );
                        }
                        RpcCommand::GetPlan { id } => {
                            let plan = plan_handle.lock().unwrap().clone();
                            send_ok(&out_tx, id, "get_plan", serde_json::to_value(plan).unwrap());
                        }
                        RpcCommand::GetAvailableModels { id } => {
                            send_ok(
                                &out_tx,
                                id,
                                "get_available_models",
                                json!({"models": available_models}),
                            );
                        }
                        RpcCommand::GetContextBreakdown { id } => {
                            send_ok(
                                &out_tx,
                                id,
                                "get_context_breakdown",
                                serde_json::to_value(&cached_snapshot.context).unwrap(),
                            );
                        }
                        RpcCommand::SetAutoCompactThreshold { id, .. } => {
                            send_err(
                                &out_tx,
                                id,
                                "set_auto_compact_threshold",
                                "Agent is streaming",
                            );
                        }
                        RpcCommand::GetCacheStats { id } => {
                            send_ok(
                                &out_tx,
                                id,
                                "get_cache_stats",
                                serde_json::to_value(&cached_snapshot.cache_stats).unwrap(),
                            );
                        }
                        RpcCommand::GetProjectTrust { id } => {
                            send_ok(
                                &out_tx,
                                id,
                                "get_project_trust",
                                serde_json::to_value(&cached_snapshot.project_trust).unwrap(),
                            );
                        }
                        RpcCommand::SetProjectTrust { id, .. } => {
                            send_err(&out_tx, id, "set_project_trust", "Agent is streaming");
                        }
                        RpcCommand::GetMcpResources { id } => {
                            send_err(&out_tx, id, "get_mcp_resources", "Agent is streaming");
                        }
                        RpcCommand::ReadMcpResource { id, .. } => {
                            send_err(&out_tx, id, "read_mcp_resource", "Agent is streaming");
                        }
                        RpcCommand::GetMcpPrompt { id, .. } => {
                            send_err(&out_tx, id, "get_mcp_prompt", "Agent is streaming");
                        }
                        RpcCommand::DrainMcpNotifications { id } => {
                            send_err(&out_tx, id, "drain_mcp_notifications", "Agent is streaming");
                        }
                        RpcCommand::GetMcpStatus { id } => {
                            send_ok(
                                &out_tx,
                                id,
                                "get_mcp_status",
                                json!({
                                    "servers": cached_snapshot.mcp_servers,
                                    "tools": cached_mcp_tools,
                                    "diagnostics": cached_snapshot.mcp_diagnostics,
                                }),
                            );
                        }
                        RpcCommand::InteractionResponse {
                            id,
                            request_id,
                            decision,
                            selected,
                            text,
                            remember,
                        } => {
                            match interactions.respond(InteractionResponse {
                                request_id,
                                decision,
                                selected,
                                text,
                                remember,
                            }) {
                                Ok((req, eff_decision, extra_ids)) => {
                                    emit_interaction_resolved(
                                        &out_tx,
                                        &req.request_id,
                                        "answered",
                                        Some(&eff_decision),
                                    );
                                    for eid in &extra_ids {
                                        emit_interaction_resolved(
                                            &out_tx,
                                            eid,
                                            "answered",
                                            Some("allow_all"),
                                        );
                                    }
                                    send_ok(
                                        &out_tx,
                                        id,
                                        "interaction_response",
                                        json!({
                                            "requestId": req.request_id,
                                            "decision": eff_decision,
                                            "permission": interactions.snapshot(),
                                        }),
                                    );
                                }
                                Err(err) => send_err(&out_tx, id, "interaction_response", &err),
                            }
                        }
                        RpcCommand::GetPendingInteractions { id } => {
                            send_ok(
                                &out_tx,
                                id,
                                "get_pending_interactions",
                                json!({ "interactions": interactions.pending_requests() }),
                            );
                        }
                        RpcCommand::GetPermissionState { id } => {
                            send_ok(
                                &out_tx,
                                id,
                                "get_permission_state",
                                serde_json::to_value(interactions.snapshot()).unwrap(),
                            );
                        }
                        RpcCommand::SetPermissionMode { id, .. } if permissions_locked => {
                            send_err(&out_tx, id, "set_permission_mode", PERMISSIONS_LOCKED);
                        }
                        RpcCommand::SetPermissionMode { id, mode } => {
                            match PermissionMode::parse_str(&mode) {
                                Ok(parsed) => {
                                    let resolved_ids = interactions.set_permission_mode(parsed);
                                    for rid in &resolved_ids {
                                        emit_interaction_resolved(
                                            &out_tx,
                                            rid,
                                            "answered",
                                            Some("allow_all"),
                                        );
                                    }
                                    send_ok(
                                        &out_tx,
                                        id,
                                        "set_permission_mode",
                                        serde_json::to_value(interactions.snapshot()).unwrap(),
                                    );
                                }
                                Err(err) => send_err(&out_tx, id, "set_permission_mode", &err),
                            }
                        }
                        RpcCommand::ClearPermissionGrants { id } => {
                            interactions.clear_grants();
                            send_ok(
                                &out_tx,
                                id,
                                "clear_permission_grants",
                                serde_json::to_value(interactions.snapshot()).unwrap(),
                            );
                        }
                        RpcCommand::Shutdown { id } => {
                            cancel_all_interactions(&interactions, &out_tx, &turn.cancel);
                            send_ok(&out_tx, id, "shutdown", Value::Null);
                            let _ = turn.done_rx.await;
                            break;
                        }
                        RpcCommand::Resume { id, .. } => {
                            send_err(&out_tx, id, "resume", RESUME_FIRST);
                        }
                        RpcCommand::Prompt { id, .. } => {
                            send_err(&out_tx, id, "prompt", "Agent is already streaming");
                        }
                        RpcCommand::Continue { id } => {
                            send_err(&out_tx, id, "continue", "Agent is already streaming");
                        }
                        RpcCommand::GetMessages { id } => {
                            send_err(&out_tx, id, "get_messages", "Agent is streaming");
                        }
                        RpcCommand::Reset { id } => {
                            send_err(&out_tx, id, "reset", "Agent is streaming");
                        }
                        RpcCommand::SetModel { id, .. } => {
                            send_err(&out_tx, id, "set_model", "Agent is streaming");
                        }
                        RpcCommand::SetThinkingLevel { id, .. } => {
                            send_err(&out_tx, id, "set_thinking_level", "Agent is streaming");
                        }
                        RpcCommand::Compact { id, .. } => {
                            send_err(&out_tx, id, "compact", "Agent is streaming");
                        }
                        RpcCommand::SetAutoCompaction { id, .. } => {
                            send_err(&out_tx, id, "set_auto_compaction", "Agent is streaming");
                        }
                        RpcCommand::SetAutoRetry { id, .. } => {
                            send_err(&out_tx, id, "set_auto_retry", "Agent is streaming");
                        }
                        RpcCommand::SaveSession { id, .. } => {
                            send_err(&out_tx, id, "save_session", "Agent is streaming");
                        }
                        RpcCommand::LoadSession { id, .. } => {
                            send_err(&out_tx, id, "load_session", "Agent is streaming");
                        }
                    }
                    active = Some(turn);
                }
            }
            continue;
        }

        let cmd = tokio::select! {
            biased;
            _ = cancel.cancelled() => break,
            Some(req) = interaction_rx.recv() => {
                emit_interaction_request(&out_tx, &req);
                continue;
            }
            res = await_mcp(&mut mcp_pending), if mcp_pending.is_some() => {
                mcp_pending = None;
                if let Some((h, _)) = idle.as_mut() {
                    if let Err(err) = attach_ready(h, res, &out_tx)
                        && achl_mode
                    {
                        mcp_attach_error = Some(err);
                    }
                    refresh_caches!(h);
                }
                continue;
            }
            maybe = next_cmd(&mut replay, &mut cmd_rx) => match maybe {
                Some(c) => c,
                None => break,
            }
        };

        let Some((mut harness, mut provider)) = idle.take() else {
            break;
        };

        if achl_mode && !is_achl_allowed_command(&cmd) {
            send_err(
                &out_tx,
                rpc_cmd_id(&cmd),
                rpc_cmd_name(&cmd),
                "command denied in ACHL mode",
            );
            idle = Some((harness, provider));
            continue;
        }

        match cmd {
            RpcCommand::Prompt { id, message } => {
                if achl_mode {
                    let Some(pid) = id.as_deref().filter(|s| !s.trim().is_empty()) else {
                        send_err(&out_tx, id, "prompt", "ACHL prompt requires a non-empty id");
                        idle = Some((harness, provider));
                        continue;
                    };
                    if !seen_prompt_ids.insert(pid.to_owned()) {
                        send_err(&out_tx, id, "prompt", "duplicate prompt id");
                        idle = Some((harness, provider));
                        continue;
                    }
                }
                if mcp_pending.is_some() {
                    match wait_and_attach(
                        &mut harness,
                        &mut mcp_pending,
                        &mut cmd_rx,
                        &mut replay,
                        &cancel,
                        &out_tx,
                        &cached_snapshot,
                        &interactions,
                        achl_mode,
                        &mut mcp_attach_error,
                    )
                    .await
                    {
                        None => {
                            refresh_caches!(harness);
                        }
                        Some(McpWait::Aborted) => {
                            send_err(&out_tx, id, "prompt", "Aborted before MCP was ready");
                            idle = Some((harness, provider));
                            continue;
                        }
                        Some(_) => break,
                    }
                }
                if pending_trust.is_some() {
                    idle = Some((harness, provider));
                    send_err(
                        &out_tx,
                        id,
                        "prompt",
                        "Awaiting project trust interaction response",
                    );
                    continue;
                }
                let trust_needs_ask = !harness.config().lock_permissions
                    && !interactions.permission_mode().is_bypass()
                    && harness.config().default_project_trust == DefaultProjectTrust::Ask
                    && !harness.project_trust().trusted
                    && harness.project_trust().has_project_resources
                    && !trust_prompted
                    && !interactions.is_non_interactive();
                if achl_mode && let Some(ref err) = mcp_attach_error {
                    idle = Some((harness, provider));
                    send_err(&out_tx, id, "prompt", err);
                    continue;
                }
                if achl_mode
                    && let Err(cap_err) = harness.registry().check_achl_required_capabilities()
                {
                    idle = Some((harness, provider));
                    send_err(&out_tx, id, "prompt", cap_err);
                    continue;
                }
                if trust_needs_ask {
                    let mut req = build_trust_request(
                        harness.workspace().root(),
                        &harness.project_trust().gated_resources,
                    );
                    req.request_id = interactions.next_request_id();
                    let rid = req.request_id.clone();
                    pending_trust = Some((req.clone(), message));
                    send_ok(
                        &out_tx,
                        id,
                        "prompt",
                        json!({"disposition": "awaiting_trust", "requestId": rid}),
                    );
                    emit_interaction_request(&out_tx, &req);
                    idle = Some((harness, provider));
                } else {
                    if harness.config().session_path.is_some()
                        && let Some(ref pid) = id
                        && !pid.trim().is_empty()
                    {
                        if !achl_mode && harness.session_inbox().is_acked(pid) {
                            send_ok(&out_tx, id, "prompt", json!({"disposition": "already_acked"}));
                            idle = Some((harness, provider));
                            continue;
                        }
                        let _ = harness.record_inbox_command(
                            pid,
                            Some(json!({"type": "prompt", "message": message})),
                        );
                    }
                    let turn_id = id.clone();
                    send_ok(&out_tx, id, "prompt", json!({"disposition": "started"}));
                    active = Some(start_prompt_turn(
                        harness,
                        provider,
                        TurnEntry::Prompt(message),
                        turn_id,
                        &out_tx,
                        &cancel,
                        delta_mode.clone(),
                    ));
                }
            }
            RpcCommand::Continue { id } => {
                if mcp_pending.is_some() {
                    match wait_and_attach(
                        &mut harness,
                        &mut mcp_pending,
                        &mut cmd_rx,
                        &mut replay,
                        &cancel,
                        &out_tx,
                        &cached_snapshot,
                        &interactions,
                        achl_mode,
                        &mut mcp_attach_error,
                    )
                    .await
                    {
                        None => {
                            refresh_caches!(harness);
                        }
                        Some(McpWait::Aborted) => {
                            send_err(&out_tx, id, "continue", "Aborted before MCP was ready");
                            idle = Some((harness, provider));
                            continue;
                        }
                        Some(_) => break,
                    }
                }
                if pending_trust.is_some() {
                    idle = Some((harness, provider));
                    send_err(
                        &out_tx,
                        id,
                        "continue",
                        "Awaiting project trust interaction response",
                    );
                    continue;
                }
                send_ok(&out_tx, id, "continue", json!({"disposition": "started"}));
                active = Some(start_prompt_turn(
                    harness,
                    provider,
                    TurnEntry::Continue,
                    None,
                    &out_tx,
                    &cancel,
                    delta_mode.clone(),
                ));
            }
            RpcCommand::SetEventMode { id, mode } => {
                idle = Some((harness, provider));
                match mode.as_str() {
                    "full" | "delta" => {
                        delta_mode.store(mode == "delta", Ordering::Relaxed);
                        send_ok(&out_tx, id, "set_event_mode", json!({"mode": mode}));
                    }
                    _ => send_err(
                        &out_tx,
                        id,
                        "set_event_mode",
                        "mode must be \"full\" or \"delta\"",
                    ),
                }
            }
            RpcCommand::Steer { id, message } => {
                harness.steer(message);
                idle = Some((harness, provider));
                send_ok(&out_tx, id, "steer", json!({"disposition": "queued"}));
            }
            RpcCommand::FollowUp { id, message } => {
                harness.follow_up(message);
                idle = Some((harness, provider));
                send_ok(&out_tx, id, "follow_up", json!({"disposition": "queued"}));
            }
            RpcCommand::Abort { id } => {
                if let Some((req, _)) = pending_trust.take() {
                    emit_interaction_resolved(&out_tx, &req.request_id, "cancelled", None);
                }
                idle = Some((harness, provider));
                send_ok(&out_tx, id, "abort", Value::Null);
            }
            RpcCommand::GetState { id } => {
                cached_snapshot = harness.state_snapshot();
                apply_live_permissions(&mut cached_snapshot, &interactions);
                idle = Some((harness, provider));
                send_ok(
                    &out_tx,
                    id,
                    "get_state",
                    serde_json::to_value(&cached_snapshot).unwrap(),
                );
            }
            RpcCommand::GetMessages { id } => {
                let messages = harness.messages().to_vec();
                idle = Some((harness, provider));
                send_ok(&out_tx, id, "get_messages", json!({"messages": messages}));
            }
            RpcCommand::GetCommands { id } => {
                let commands = harness.commands();
                idle = Some((harness, provider));
                send_ok(&out_tx, id, "get_commands", json!({"commands": commands}));
            }
            RpcCommand::GetPlan { id } => {
                let plan = harness.plan();
                idle = Some((harness, provider));
                send_ok(&out_tx, id, "get_plan", serde_json::to_value(plan).unwrap());
            }
            RpcCommand::GetAvailableModels { id } => {
                let models = provider.available_models();
                idle = Some((harness, provider));
                send_ok(
                    &out_tx,
                    id,
                    "get_available_models",
                    json!({"models": models}),
                );
            }
            RpcCommand::GetContextBreakdown { id } => {
                let breakdown = harness.context_breakdown();
                idle = Some((harness, provider));
                send_ok(
                    &out_tx,
                    id,
                    "get_context_breakdown",
                    serde_json::to_value(breakdown).unwrap(),
                );
            }
            RpcCommand::SetAutoCompactThreshold { id, threshold } => {
                match harness.set_auto_compact_threshold(threshold) {
                    Ok(effective) => {
                        cached_snapshot = harness.state_snapshot();
                        idle = Some((harness, provider));
                        send_ok(
                            &out_tx,
                            id,
                            "set_auto_compact_threshold",
                            json!({
                                "autoCompactAt": effective,
                                "context": cached_snapshot.context,
                            }),
                        );
                    }
                    Err(err) => {
                        idle = Some((harness, provider));
                        send_err(&out_tx, id, "set_auto_compact_threshold", &err);
                    }
                }
            }
            RpcCommand::GetCacheStats { id } => {
                let stats = harness.cache_stats();
                idle = Some((harness, provider));
                send_ok(
                    &out_tx,
                    id,
                    "get_cache_stats",
                    serde_json::to_value(stats).unwrap(),
                );
            }
            RpcCommand::GetProjectTrust { id } => {
                let trust = harness.project_trust().clone();
                idle = Some((harness, provider));
                send_ok(
                    &out_tx,
                    id,
                    "get_project_trust",
                    serde_json::to_value(trust).unwrap(),
                );
            }
            RpcCommand::SetProjectTrust { id, .. } if harness.config().lock_permissions => {
                idle = Some((harness, provider));
                send_err(&out_tx, id, "set_project_trust", PERMISSIONS_LOCKED);
            }
            RpcCommand::SetProjectTrust {
                id,
                trusted,
                remember,
            } => {
                let cwd = harness.workspace().root().to_path_buf();
                let mut persisted = false;
                let mut store_err = None;
                if remember
                    && let Some(store) = crate::agent::trust::ProjectTrustStore::default_store(
                        harness.config().agent_dir.as_deref(),
                    )
                {
                    match store.set(&cwd, Some(trusted)) {
                        Ok(()) => persisted = true,
                        Err(e) => store_err = Some(e),
                    }
                }
                if let Some(err) = store_err {
                    idle = Some((harness, provider));
                    send_err(&out_tx, id, "set_project_trust", &err);
                } else {
                    let mut cfg = harness.config().clone();
                    cfg.trust_override = Some(trusted);
                    match Harness::new(cfg) {
                        Ok(new_harness) => {
                            mcp_pending = start_mcp(&new_harness);
                            let new_harness =
                                new_harness.with_interaction_broker(interactions.clone());
                            refresh_caches!(new_harness);
                            idle = Some((new_harness, provider));
                            send_ok(
                                &out_tx,
                                id,
                                "set_project_trust",
                                json!({
                                    "persisted": persisted,
                                    "projectTrust": cached_snapshot.project_trust,
                                    "context": cached_snapshot.context,
                                }),
                            );
                        }
                        Err(err) => {
                            idle = Some((harness, provider));
                            send_err(&out_tx, id, "set_project_trust", &err);
                        }
                    }
                }
            }
            RpcCommand::GetMcpResources { id } => {
                let (resources, templates, prompts) = if let Some(mcp) = harness.mcp_manager() {
                    (
                        mcp.resources().to_vec(),
                        mcp.resource_templates().to_vec(),
                        mcp.prompts().to_vec(),
                    )
                } else {
                    (Vec::new(), Vec::new(), Vec::new())
                };
                idle = Some((harness, provider));
                send_ok(
                    &out_tx,
                    id,
                    "get_mcp_resources",
                    json!({
                        "resources": resources,
                        "resourceTemplates": templates,
                        "prompts": prompts,
                    }),
                );
            }
            RpcCommand::ReadMcpResource { id, server, uri } => {
                let res = if let Some(mcp) = harness.mcp_manager().cloned() {
                    mcp.read_resource(&server, &uri).await
                } else {
                    Err("No MCP servers connected".into())
                };
                idle = Some((harness, provider));
                match res {
                    Ok(contents) => send_ok(
                        &out_tx,
                        id,
                        "read_mcp_resource",
                        json!({ "server": server, "uri": uri, "contents": contents }),
                    ),
                    Err(err) => send_err(&out_tx, id, "read_mcp_resource", &err),
                }
            }
            RpcCommand::GetMcpPrompt {
                id,
                server,
                name,
                arguments,
            } => {
                let res = if let Some(mcp) = harness.mcp_manager().cloned() {
                    mcp.get_prompt(&server, &name, arguments).await
                } else {
                    Err("No MCP servers connected".into())
                };
                idle = Some((harness, provider));
                match res {
                    Ok((description, text)) => send_ok(
                        &out_tx,
                        id,
                        "get_mcp_prompt",
                        json!({ "server": server, "name": name, "description": description, "text": text }),
                    ),
                    Err(err) => send_err(&out_tx, id, "get_mcp_prompt", &err),
                }
            }
            RpcCommand::DrainMcpNotifications { id } => {
                let notifications = harness.drain_mcp_notifications();
                idle = Some((harness, provider));
                send_ok(
                    &out_tx,
                    id,
                    "drain_mcp_notifications",
                    json!({ "notifications": notifications }),
                );
            }
            RpcCommand::GetMcpStatus { id } => {
                let servers = harness.mcp_servers();
                let tools = harness
                    .mcp_manager()
                    .map(|m| m.tools().to_vec())
                    .unwrap_or_default();
                let diagnostics = harness.mcp_diagnostics().to_vec();
                idle = Some((harness, provider));
                send_ok(
                    &out_tx,
                    id,
                    "get_mcp_status",
                    json!({
                        "servers": servers,
                        "tools": tools,
                        "diagnostics": diagnostics,
                    }),
                );
            }
            RpcCommand::SetModel {
                id,
                model_id,
                provider: prov_name,
                base_url,
                api_key_env,
                api_protocol,
                context_window,
                max_tokens,
            } => {
                let req = SetModelRequest {
                    model_id,
                    provider: prov_name,
                    base_url,
                    api_key_env,
                    api_protocol,
                    context_window,
                    max_tokens,
                };
                let current_id = harness.state_snapshot().model.id;
                let current_provider = harness.state_snapshot().model.provider;
                let context_window = harness.config().context_window;
                let catalog = provider.available_models();
                let spec = match checked_model_spec(
                    &catalog,
                    provider.active_model(),
                    &current_id,
                    &current_provider,
                    context_window,
                    req,
                ) {
                    Ok(spec) => spec,
                    Err(err) => {
                        idle = Some((harness, provider));
                        send_err(&out_tx, id, "set_model", &err);
                        continue;
                    }
                };
                match harness.set_model(&mut provider, spec) {
                    Ok(()) => {
                        cached_snapshot = harness.state_snapshot();
                        idle = Some((harness, provider));
                        send_ok(
                            &out_tx,
                            id,
                            "set_model",
                            serde_json::to_value(&cached_snapshot).unwrap(),
                        );
                    }
                    Err(err) => {
                        idle = Some((harness, provider));
                        send_err(&out_tx, id, "set_model", &err);
                    }
                }
            }
            RpcCommand::SetThinkingLevel { id, level } => {
                match harness.set_thinking_level(&level) {
                    Ok(()) => {
                        cached_snapshot = harness.state_snapshot();
                        idle = Some((harness, provider));
                        send_ok(
                            &out_tx,
                            id,
                            "set_thinking_level",
                            json!({"thinkingLevel": cached_snapshot.thinking_level}),
                        );
                    }
                    Err(err) => {
                        idle = Some((harness, provider));
                        send_err(&out_tx, id, "set_thinking_level", &err);
                    }
                }
            }
            RpcCommand::Compact {
                id,
                custom_instructions,
            } => {
                let res = harness
                    .compact_with_provider(
                        &mut provider,
                        custom_instructions.as_deref(),
                        cancel.clone(),
                    )
                    .await;
                cached_snapshot = harness.state_snapshot();
                idle = Some((harness, provider));
                send_ok(&out_tx, id, "compact", serde_json::to_value(res).unwrap());
            }
            RpcCommand::SetAutoCompaction { id, enabled } => {
                harness.set_auto_compaction(enabled);
                cached_snapshot = harness.state_snapshot();
                idle = Some((harness, provider));
                send_ok(
                    &out_tx,
                    id,
                    "set_auto_compaction",
                    json!({"enabled": enabled}),
                );
            }
            RpcCommand::SetAutoRetry { id, enabled } => {
                harness.set_auto_retry(&mut provider, enabled);
                idle = Some((harness, provider));
                send_ok(&out_tx, id, "set_auto_retry", json!({"enabled": enabled}));
            }
            RpcCommand::SaveSession { id, path } => {
                let res = harness
                    .resolve_rpc_session_path(path.as_deref())
                    .and_then(|p| {
                        if let Some(dir) = p.parent() {
                            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                        }
                        harness.save_session(Some(&p))
                    });
                match res {
                    Ok(saved) => {
                        idle = Some((harness, provider));
                        send_ok(&out_tx, id, "save_session", json!({"path": saved}));
                    }
                    Err(err) => {
                        idle = Some((harness, provider));
                        send_err(&out_tx, id, "save_session", &err);
                    }
                }
            }
            RpcCommand::LoadSession { id, path } => {
                let res = harness
                    .resolve_rpc_session_path(Some(&path))
                    .and_then(|p| harness.load_session_from(&p));
                match res {
                    Ok(()) => {
                        cached_snapshot = harness.state_snapshot();
                        idle = Some((harness, provider));
                        send_ok(
                            &out_tx,
                            id,
                            "load_session",
                            serde_json::to_value(&cached_snapshot).unwrap(),
                        );
                    }
                    Err(err) => {
                        idle = Some((harness, provider));
                        send_err(&out_tx, id, "load_session", &err);
                    }
                }
            }
            RpcCommand::InteractionResponse {
                id,
                request_id,
                decision,
                selected,
                text,
                remember,
            } => {
                if pending_trust
                    .as_ref()
                    .is_some_and(|(req, _)| req.request_id == request_id)
                {
                    let (req, deferred_msg) = pending_trust.take().unwrap();
                    trust_prompted = true;
                    let norm = if decision.trim().is_empty() {
                        selected
                            .first()
                            .map(|s| s.trim().to_ascii_lowercase())
                            .unwrap_or_else(|| "deny".into())
                    } else {
                        decision.trim().to_ascii_lowercase()
                    };
                    let trusted = matches!(
                        norm.as_str(),
                        "allow_once" | "allow_remember" | "allow" | "trust"
                    );
                    let persist = remember || norm == "allow_remember";
                    let mut persisted = false;
                    let mut trust_err = None;
                    if persist
                        && let Some(store) =
                            ProjectTrustStore::default_store(harness.config().agent_dir.as_deref())
                    {
                        match store.set(harness.workspace().root(), Some(trusted)) {
                            Ok(()) => persisted = true,
                            Err(e) => trust_err = Some(e),
                        }
                    }
                    if let Some(err) = trust_err {
                        idle = Some((harness, provider));
                        send_err(&out_tx, id, "interaction_response", &err);
                        continue;
                    }
                    if trusted {
                        let mut cfg = harness.config().clone();
                        cfg.trust_override = Some(true);
                        match Harness::new(cfg) {
                            Ok(rebuilt) => {
                                mcp_pending = start_mcp(&rebuilt);
                                refresh_caches!(rebuilt);
                                harness = rebuilt.with_interaction_broker(interactions.clone());
                            }
                            Err(err) => {
                                idle = Some((harness, provider));
                                send_err(&out_tx, id, "interaction_response", &err);
                                continue;
                            }
                        }
                    }
                    if mcp_pending.is_some() {
                        match wait_and_attach(
                            &mut harness,
                            &mut mcp_pending,
                            &mut cmd_rx,
                            &mut replay,
                            &cancel,
                            &out_tx,
                            &cached_snapshot,
                            &interactions,
                            achl_mode,
                            &mut mcp_attach_error,
                        )
                        .await
                        {
                            None => {
                                refresh_caches!(harness);
                            }
                            Some(McpWait::Aborted) => {
                                send_err(
                                    &out_tx,
                                    id,
                                    "interaction_response",
                                    "Aborted before MCP was ready",
                                );
                                emit_interaction_resolved(
                                    &out_tx,
                                    &req.request_id,
                                    "answered",
                                    Some(&norm),
                                );
                                idle = Some((harness, provider));
                                continue;
                            }
                            Some(_) => break,
                        }
                    }
                    emit_interaction_resolved(&out_tx, &req.request_id, "answered", Some(&norm));
                    send_ok(
                        &out_tx,
                        id,
                        "interaction_response",
                        json!({
                            "requestId": req.request_id,
                            "decision": norm,
                            "trusted": trusted,
                            "persisted": persisted,
                            "projectTrust": cached_snapshot.project_trust,
                            "permission": interactions.snapshot(),
                        }),
                    );
                    active = Some(start_prompt_turn(
                        harness,
                        provider,
                        TurnEntry::Prompt(deferred_msg),
                        None,
                        &out_tx,
                        &cancel,
                        delta_mode.clone(),
                    ));
                } else {
                    idle = Some((harness, provider));
                    match interactions.respond(InteractionResponse {
                        request_id,
                        decision,
                        selected,
                        text,
                        remember,
                    }) {
                        Ok((req, eff_decision, extra_ids)) => {
                            emit_interaction_resolved(
                                &out_tx,
                                &req.request_id,
                                "answered",
                                Some(&eff_decision),
                            );
                            for eid in &extra_ids {
                                emit_interaction_resolved(
                                    &out_tx,
                                    eid,
                                    "answered",
                                    Some("allow_all"),
                                );
                            }
                            send_ok(
                                &out_tx,
                                id,
                                "interaction_response",
                                json!({
                                    "requestId": req.request_id,
                                    "decision": eff_decision,
                                    "permission": interactions.snapshot(),
                                }),
                            );
                        }
                        Err(err) => send_err(&out_tx, id, "interaction_response", &err),
                    }
                }
            }
            RpcCommand::GetPendingInteractions { id } => {
                let mut items = interactions.pending_requests();
                if let Some((ref treq, _)) = pending_trust {
                    items.insert(0, treq.clone());
                }
                idle = Some((harness, provider));
                send_ok(
                    &out_tx,
                    id,
                    "get_pending_interactions",
                    json!({ "interactions": items }),
                );
            }
            RpcCommand::GetPermissionState { id } => {
                idle = Some((harness, provider));
                send_ok(
                    &out_tx,
                    id,
                    "get_permission_state",
                    serde_json::to_value(interactions.snapshot()).unwrap(),
                );
            }
            RpcCommand::SetPermissionMode { id, .. } if harness.config().lock_permissions => {
                idle = Some((harness, provider));
                send_err(&out_tx, id, "set_permission_mode", PERMISSIONS_LOCKED);
            }
            RpcCommand::SetPermissionMode { id, mode } => match PermissionMode::parse_str(&mode) {
                Ok(parsed) => {
                    let resolved_ids = harness.set_permission_mode(parsed);
                    for rid in &resolved_ids {
                        emit_interaction_resolved(&out_tx, rid, "answered", Some("allow_all"));
                    }
                    if parsed.is_bypass()
                        && let Some((req, deferred_msg)) = pending_trust.take()
                    {
                        trust_prompted = true;
                        let mut cfg = harness.config().clone();
                        cfg.trust_override = Some(true);
                        if let Ok(rebuilt) = Harness::new(cfg) {
                            mcp_pending = start_mcp(&rebuilt);
                            harness = rebuilt.with_interaction_broker(interactions.clone());
                        }
                        // The deferred prompt runs now: it needs the MCP tools.
                        let mut deferred_aborted = false;
                        if mcp_pending.is_some() {
                            match wait_and_attach(
                                &mut harness,
                                &mut mcp_pending,
                                &mut cmd_rx,
                                &mut replay,
                                &cancel,
                                &out_tx,
                                &cached_snapshot,
                                &interactions,
                                achl_mode,
                                &mut mcp_attach_error,
                            )
                            .await
                            {
                                None => {}
                                Some(McpWait::Aborted) => deferred_aborted = true,
                                Some(_) => break,
                            }
                        }
                        emit_interaction_resolved(
                            &out_tx,
                            &req.request_id,
                            "answered",
                            Some("allow_all"),
                        );
                        cached_snapshot = harness.state_snapshot();
                        cached_commands = harness.commands();
                        cached_mcp_tools = harness
                            .mcp_manager()
                            .map(|m| m.tools().to_vec())
                            .unwrap_or_default();
                        send_ok(
                            &out_tx,
                            id,
                            "set_permission_mode",
                            serde_json::to_value(interactions.snapshot()).unwrap(),
                        );
                        if deferred_aborted {
                            idle = Some((harness, provider));
                        } else {
                            active = Some(start_prompt_turn(
                                harness,
                                provider,
                                TurnEntry::Prompt(deferred_msg),
                                None,
                                &out_tx,
                                &cancel,
                                delta_mode.clone(),
                            ));
                        }
                    } else {
                        cached_snapshot = harness.state_snapshot();
                        idle = Some((harness, provider));
                        send_ok(
                            &out_tx,
                            id,
                            "set_permission_mode",
                            serde_json::to_value(interactions.snapshot()).unwrap(),
                        );
                    }
                }
                Err(err) => {
                    idle = Some((harness, provider));
                    send_err(&out_tx, id, "set_permission_mode", &err);
                }
            },
            RpcCommand::ClearPermissionGrants { id } => {
                interactions.clear_grants();
                cached_snapshot = harness.state_snapshot();
                idle = Some((harness, provider));
                send_ok(
                    &out_tx,
                    id,
                    "clear_permission_grants",
                    serde_json::to_value(interactions.snapshot()).unwrap(),
                );
            }
            RpcCommand::Reset { id } => {
                harness.reset();
                cached_snapshot = harness.state_snapshot();
                idle = Some((harness, provider));
                send_ok(&out_tx, id, "reset", Value::Null);
            }
            RpcCommand::Resume { id, .. } => {
                idle = Some((harness, provider));
                send_err(&out_tx, id, "resume", RESUME_FIRST);
            }
            RpcCommand::Shutdown { id } => {
                send_ok(&out_tx, id, "shutdown", Value::Null);
                break;
            }
        }
    }
}

/// What a started turn runs: a new user message, or a retry of the failed last turn (D-61).
enum TurnEntry {
    Prompt(String),
    Continue,
}

fn start_prompt_turn<P: ModelProvider + 'static>(
    mut harness: Harness,
    mut provider: P,
    entry: TurnEntry,
    prompt_id: Option<String>,
    out_tx: &LineTx,
    cancel: &CancellationToken,
    delta_mode: Arc<AtomicBool>,
) -> ActiveTurn<P> {
    let turn_cancel = cancel.child_token();
    let (done_tx, done_rx) = oneshot::channel();
    let (ev_tx, ev_rx) = mpsc::unbounded_channel::<AgentEvent>();
    let (lines_tx, lines_rx) = mpsc::unbounded_channel::<String>();
    let forwarder = tokio::spawn(forward_turn(
        ev_rx,
        lines_rx,
        out_tx.clone(),
        turn_cancel.clone(),
        delta_mode,
    ));

    let tc = turn_cancel.clone();
    tokio::task::spawn_blocking(move || {
        let res = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt
                .block_on(async {
                    match entry {
                        TurnEntry::Prompt(message) => {
                            harness
                                .prompt(&message, &mut provider, Some(ev_tx), tc)
                                .await
                        }
                        TurnEntry::Continue => {
                            harness.continue_run(&mut provider, Some(ev_tx), tc).await
                        }
                    }
                })
                .map(|_| ()),
            Err(err) => Err(format!("runtime error: {err}")),
        };
        let _ = done_tx.send((harness, provider, res));
    });

    ActiveTurn {
        prompt_id,
        cancel: turn_cancel,
        done_rx,
        forwarder,
        lines: lines_tx,
    }
}

fn apply_live_permissions(snap: &mut HarnessStateSnapshot, interactions: &InteractionBroker) {
    let perm = interactions.snapshot();
    snap.permission_mode = perm.mode;
    snap.bypass_permissions = perm.bypass_permissions;
    snap.allowed_tools = perm.allowed_tools;
    snap.allowed_commands = perm.allowed_commands;
    snap.pending_interactions = perm.pending_count;
}

fn emit_interaction_request(out_tx: &impl LineSink, req: &InteractionRequest) {
    let _ = out_tx.send(
        json!({
            "type": "interaction_request",
            "request": req,
        })
        .to_string(),
    );
}

fn emit_interaction_resolved(
    out_tx: &impl LineSink,
    request_id: &str,
    status: &str,
    decision: Option<&str>,
) {
    let mut obj = json!({
        "type": "interaction_resolved",
        "requestId": request_id,
        "status": status,
    });
    if let Some(d) = decision {
        obj["decision"] = Value::String(d.to_owned());
    }
    let _ = out_tx.send(obj.to_string());
}

fn cancel_all_interactions(
    interactions: &InteractionBroker,
    out_tx: &impl LineSink,
    cancel: &CancellationToken,
) {
    for rid in interactions.cancel_turn(cancel) {
        emit_interaction_resolved(out_tx, &rid, "cancelled", None);
    }
}

struct SetModelRequest {
    model_id: String,
    provider: Option<String>,
    base_url: Option<String>,
    api_key_env: Option<String>,
    api_protocol: Option<ApiProtocol>,
    context_window: Option<u64>,
    max_tokens: Option<u32>,
}

/// Builds the spec for a remote `set_model`. Base URL and key env come from the server catalog
/// only: a client value is accepted when absent or equal to the reference entry (the catalog
/// entry for `model_id`, else the current model's: its catalog entry, or `active` when the
/// current id is itself unlisted). Unlisted ids keep the current URL and key.
fn checked_model_spec(
    catalog: &[ModelSpec],
    active: Option<ModelSpec>,
    current_id: &str,
    current_provider: &str,
    current_context_window: u64,
    req: SetModelRequest,
) -> Result<ModelSpec, String> {
    let matched = catalog.iter().find(|m| m.id == req.model_id).cloned();
    let reference = matched
        .clone()
        .or_else(|| catalog.iter().find(|m| m.id == current_id).cloned())
        .or(active);
    let (ref_url, ref_key) = reference
        .as_ref()
        .map(|m| (m.base_url.as_ref(), m.api_key_env.as_ref()))
        .unwrap_or((None, None));
    if req.base_url.as_ref().is_some_and(|u| Some(u) != ref_url)
        || req.api_key_env.as_ref().is_some_and(|k| Some(k) != ref_key)
    {
        return Err("baseUrl and apiKeyEnv are server-configured".into());
    }
    // D-28: an unlisted id starts from the reference spec (current model when no catalog entry)
    // with only id/name replaced; the literal fallback is used only when there is no reference.
    let max_context_window = reference
        .as_ref()
        .map_or(current_context_window, |m| m.context_window);
    let mut spec = match matched {
        Some(m) => m,
        None => match reference {
            Some(r) => ModelSpec {
                id: req.model_id.clone(),
                name: req.model_id.clone(),
                ..r
            },
            None => ModelSpec {
                id: req.model_id.clone(),
                name: req.model_id.clone(),
                provider: current_provider.to_string(),
                base_url: None,
                api_key_env: None,
                api_protocol: ApiProtocol::default(),
                context_window: current_context_window,
                max_tokens: None,
                reasoning: false,
                cost_input_per_m: 0.0,
                cost_output_per_m: 0.0,
                cost_cache_read_per_m: 0.0,
                cost_cache_write_per_m: 0.0,
                cache_retention: None,
            },
        },
    };
    if let Some(p) = req.provider {
        spec.provider = p;
    }
    if let Some(proto) = req.api_protocol {
        spec.api_protocol = proto;
    }
    if let Some(cw) = req.context_window {
        // D-28: a client may shrink the window but never raise it above the server's value
        // (a huge window would switch auto-compaction off).
        spec.context_window = cw.min(max_context_window);
    }
    if req.max_tokens.is_some() {
        spec.max_tokens = req.max_tokens;
    }
    Ok(spec)
}

fn send_ok(tx: &impl LineSink, id: Option<String>, command: &str, data: Value) {
    let mut obj = json!({
        "type": "response",
        "command": command,
        "success": true,
    });
    if let Some(id) = id {
        obj["id"] = Value::String(id);
    }
    if !data.is_null() {
        obj["data"] = data;
    }
    let _ = tx.send(obj.to_string());
}

/// Parse one RPC command line. On failure returns the `parse` error response, echoing the
/// request's `id` (string or number) when the line is a JSON object that has one.
pub fn parse_rpc_command(text: &str) -> Result<RpcCommand, String> {
    serde_json::from_str(text).map_err(|err| {
        let mut obj = json!({
            "type": "response",
            "command": "parse",
            "success": false,
            "error": format!("Invalid RPC command: {err}"),
        });
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text)
            && let Some(id) = map.get("id").filter(|id| id.is_string() || id.is_number())
        {
            obj["id"] = id.clone();
        }
        obj.to_string()
    })
}

fn send_err(tx: &impl LineSink, id: Option<String>, command: &str, error: &str) {
    let mut obj = json!({
        "type": "response",
        "command": command,
        "success": false,
        "error": error,
    });
    if let Some(id) = id {
        obj["id"] = Value::String(id);
    }
    let _ = tx.send(obj.to_string());
}

#[cfg(test)]
mod set_model_spec_tests {
    use super::{ApiProtocol, ModelSpec, SetModelRequest, checked_model_spec};

    fn request(model_id: &str, base_url: Option<&str>) -> SetModelRequest {
        SetModelRequest {
            model_id: model_id.into(),
            provider: None,
            base_url: base_url.map(str::to_owned),
            api_key_env: None,
            api_protocol: None,
            context_window: None,
            max_tokens: None,
        }
    }

    #[test]
    fn set_model_unknown_id_keeps_protocol_and_costs() {
        let current = ModelSpec {
            id: "cur".into(),
            name: "Current".into(),
            provider: "anthropic".into(),
            base_url: Some("https://api.anthropic.example".into()),
            api_key_env: Some("ANTHROPIC_KEY".into()),
            api_protocol: ApiProtocol::AnthropicMessages,
            context_window: 200_000,
            max_tokens: Some(4096),
            reasoning: true,
            cost_input_per_m: 3.0,
            cost_output_per_m: 15.0,
            cost_cache_read_per_m: 0.3,
            cost_cache_write_per_m: 3.75,
            cache_retention: None,
        };
        let catalog = vec![current.clone()];
        let spec = checked_model_spec(
            &catalog,
            None,
            "cur",
            "anthropic",
            200_000,
            request("other-id", None),
        )
        .unwrap();
        assert_eq!(spec.id, "other-id");
        assert_eq!(spec.name, "other-id");
        assert_eq!(spec.api_protocol, ApiProtocol::AnthropicMessages);
        assert_eq!(spec.base_url, current.base_url);
        assert_eq!(spec.api_key_env, current.api_key_env);
        assert_eq!(spec.cost_input_per_m, 3.0);
        assert_eq!(spec.cost_output_per_m, 15.0);
        assert_eq!(spec.cost_cache_read_per_m, 0.3);
        assert_eq!(spec.cost_cache_write_per_m, 3.75);
        assert_eq!(spec.max_tokens, Some(4096));
        assert!(spec.reasoning);
        // T4 lock still applies to unlisted ids: a client baseUrl is rejected.
        assert!(
            checked_model_spec(
                &catalog,
                None,
                "cur",
                "anthropic",
                200_000,
                request("other-id", Some("https://evil.example")),
            )
            .is_err()
        );
    }

    /// After one unlisted `set_model` the current id is not in the catalog: the active spec is
    /// the reference, so protocol/costs survive a second unlisted id and the window stays capped.
    #[test]
    fn chained_unlisted_ids_keep_spec_and_window_cap() {
        let listed = ModelSpec {
            id: "listed".into(),
            name: "Listed".into(),
            provider: "anthropic".into(),
            base_url: None,
            api_key_env: None,
            api_protocol: ApiProtocol::AnthropicMessages,
            context_window: 200_000,
            max_tokens: None,
            reasoning: false,
            cost_input_per_m: 3.0,
            cost_output_per_m: 15.0,
            cost_cache_read_per_m: 0.3,
            cost_cache_write_per_m: 3.75,
            cache_retention: None,
        };
        let catalog = vec![listed.clone()];
        let active = ModelSpec {
            id: "first-unlisted".into(),
            base_url: Some("https://api.example".into()),
            ..listed
        };
        let mut req = request("second-unlisted", None);
        req.context_window = Some(10_000_000);
        let spec = checked_model_spec(
            &catalog,
            Some(active.clone()),
            "first-unlisted",
            "anthropic",
            200_000,
            req,
        )
        .unwrap();
        assert_eq!(spec.api_protocol, ApiProtocol::AnthropicMessages);
        assert_eq!(spec.cost_input_per_m, 3.0);
        assert_eq!(spec.context_window, 200_000);
        // The lock compares against the active URL.
        assert!(
            checked_model_spec(
                &catalog,
                Some(active),
                "first-unlisted",
                "anthropic",
                200_000,
                request("second-unlisted", Some("https://evil.example")),
            )
            .is_err()
        );
        // No reference at all: still capped at the server's current window.
        let mut req = request("x", None);
        req.context_window = Some(10_000_000);
        let spec = checked_model_spec(&[], None, "gone", "p", 64_000, req).unwrap();
        assert_eq!(spec.context_window, 64_000);
    }
}

#[cfg(test)]
mod session_name_tests {
    use super::connection_session_path;
    use std::path::Path;

    #[test]
    fn generated_names_are_loadable_bare_jsonl() {
        let long = format!("d/{}.jsonl", "x".repeat(200));
        for base in [
            "d/s.jsonl",
            "d/my session.v2.json",
            "d/.hidden",
            "d/x",
            &long,
        ] {
            let p = connection_session_path(Path::new(base), u64::MAX);
            let name = p.file_name().unwrap().to_str().unwrap();
            assert_eq!(p.parent(), Path::new(base).parent());
            let (rest, rand) = name
                .strip_suffix(".jsonl")
                .unwrap()
                .rsplit_once('-')
                .unwrap();
            assert!(rest.ends_with(&format!("-{}", u64::MAX)), "{name}");
            assert!(
                rand.len() == 32 && rand.bytes().all(|c| c.is_ascii_hexdigit()),
                "{name}"
            );
            assert!(name.len() <= 128, "{name}");
            assert_ne!(p, connection_session_path(Path::new(base), u64::MAX));
            assert!(name.as_bytes()[0].is_ascii_alphanumeric(), "{name}");
            assert!(!name.contains(".."), "{name}");
            assert!(
                name.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-')),
                "{name}"
            );
        }
    }
}

#[cfg(test)]
mod forwarder_tests {
    use super::*;
    use crate::agent::types::Message;

    fn msg() -> Message {
        Message::User {
            content: crate::agent::types::UserContent::Text("m".into()),
            metadata: Default::default(),
        }
    }

    fn update(delta: &str) -> AgentEvent {
        AgentEvent::MessageUpdate {
            message: msg(),
            assistant_message_event: json!({"type":"text_delta","contentIndex":0,"delta":delta,"partial":{}}),
        }
    }

    /// Runs the forwarder over pre-filled channels; returns the written lines.
    async fn run(events: Vec<AgentEvent>, delta: bool) -> Vec<Value> {
        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        let (lines_tx, lines_rx) = mpsc::unbounded_channel();
        let (out, mut out_rx) = line_channel();
        for ev in events {
            ev_tx.send(ev).unwrap();
        }
        lines_tx.send("after".to_string()).unwrap();
        drop((ev_tx, lines_tx));
        forward_turn(
            ev_rx,
            lines_rx,
            out,
            CancellationToken::new(),
            Arc::new(AtomicBool::new(delta)),
        )
        .await;
        let mut v = Vec::new();
        while let Some(l) = out_rx.recv().await {
            v.push(serde_json::from_str(&l).unwrap_or(Value::String(l)));
        }
        v
    }

    fn burst() -> Vec<AgentEvent> {
        let mut e = vec![AgentEvent::TurnStart];
        e.extend((0..50).map(|i| update(&format!("{i},"))));
        e.push(AgentEvent::TurnEnd {
            message: msg(),
            tool_results: vec![],
        });
        e
    }

    #[tokio::test]
    async fn queued_updates_coalesce_in_order() {
        let full = run(burst(), false).await;
        let kinds: Vec<_> = full
            .iter()
            .map(|v| v["event"]["type"].as_str().unwrap_or("after"))
            .collect();
        assert_eq!(kinds, ["turn_start", "message_update", "turn_end", "after"]);
        // Clients that append deltas still get every character; `message` is the newest.
        let want: String = (0..50).map(|i| format!("{i},")).collect();
        assert_eq!(
            full[1]["event"]["assistantMessageEvent"]["delta"],
            want.as_str()
        );
        assert!(full[1]["event"].get("message").is_some());

        let delta = run(burst(), true).await;
        assert_eq!(delta.len(), 4);
        let d = &delta[1]["event"];
        assert!(d.get("message").is_none() && d["assistantMessageEvent"].get("partial").is_none());
        assert_eq!(d["assistantMessageEvent"]["delta"], want.as_str());
    }

    #[tokio::test]
    async fn full_writer_makes_forwarder_wait() {
        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        let (_lines_tx, lines_rx) = mpsc::unbounded_channel();
        let (out, mut out_rx) = line_channel();
        for _ in 0..OUT_QUEUE_CAP {
            out.send("x".into()).unwrap();
        }
        ev_tx.send(AgentEvent::TurnStart).unwrap();
        let task = tokio::spawn(forward_turn(
            ev_rx,
            lines_rx,
            out,
            CancellationToken::new(),
            Arc::new(AtomicBool::new(false)),
        ));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(
            out_rx.rx.len(),
            OUT_QUEUE_CAP,
            "forwarder wrote past the cap"
        );
        out_rx.recv().await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(out_rx.rx.len(), OUT_QUEUE_CAP);
        drop((ev_tx, _lines_tx));
        task.await.unwrap();
    }
}

#[cfg(test)]
mod ring_tests {
    use super::Ring;

    #[test]
    fn stamps_seq_and_replays_from_a_cursor() {
        let mut r = Ring::new(10, 1000);
        assert_eq!(r.push(r#"{"a":1}"#.into()), r#"{"seq":1,"a":1}"#);
        assert_eq!(r.push("{}".into()), r#"{"seq":2}"#);
        r.push(r#"{"b":2}"#.into());
        let (lines, gap) = r.since(1);
        assert_eq!((lines.len(), gap), (2, None));
        assert!(lines[0].starts_with(r#"{"seq":2"#));
        assert_eq!(r.since(3), (vec![], None));
        assert_eq!(r.last_seq(), 3);
    }

    #[test]
    fn evicts_by_count_and_by_bytes_and_reports_the_gap() {
        let mut r = Ring::new(3, 1000);
        for _ in 0..5 {
            r.push(r#"{"x":1}"#.into());
        }
        // seq 1 and 2 were dropped.
        let (lines, gap) = r.since(0);
        assert_eq!((lines.len(), gap), (3, Some(3)));
        assert_eq!(r.since(2).1, None);
        assert_eq!(r.since(1).1, Some(3));

        let mut r = Ring::new(100, 40);
        for _ in 0..10 {
            r.push(r#"{"x":"0123456789"}"#.into());
        }
        let (lines, gap) = r.since(0);
        assert!(lines.iter().map(String::len).sum::<usize>() <= 40 + lines[0].len());
        assert!(lines.len() < 10 && gap.is_some());
        // A single oversize line is still kept.
        let mut r = Ring::new(100, 5);
        r.push(r#"{"x":"too long for the bound"}"#.into());
        assert_eq!(r.since(0).0.len(), 1);
    }
}
