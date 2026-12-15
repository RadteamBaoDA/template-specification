//! Live WSS streaming server & headless JSONL RPC session runner.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use base64::prelude::*;
use futures_util::{SinkExt, StreamExt};
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::http::{HeaderValue, Response, StatusCode};
use tokio_util::sync::CancellationToken;

use crate::agent::types::AgentEvent;
use crate::harness::{Harness, HarnessConfig};
use crate::provider::{ApiProtocol, ModelProvider, ModelSpec};
use crate::wire::Fault;

pub const AGENT_WSS_SUBPROTOCOL: &str = "cw.agent.v1";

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
    Reset {
        id: Option<String>,
    },
    Shutdown {
        id: Option<String>,
    },
}

#[derive(Clone)]
pub struct WssServerConfig {
    pub listen: SocketAddr,
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
    pub token: String,
    pub harness: HarnessConfig,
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
    let mut in_block = false;
    let mut b64 = String::new();
    for line in pem.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("-----BEGIN ") {
            in_block = true;
            continue;
        }
        if trimmed.starts_with("-----END ") {
            break;
        }
        if in_block {
            b64.push_str(trimmed);
        }
    }
    if b64.is_empty() {
        return Err("PEM file contained no encoded block".into());
    }
    BASE64_STANDARD
        .decode(b64.as_bytes())
        .map_err(|err| format!("Invalid PEM base64: {err}"))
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

pub async fn serve_wss<F, P>(
    config: WssServerConfig,
    mut make_provider: F,
    cancel: CancellationToken,
    bound_addr_tx: Option<oneshot::Sender<SocketAddr>>,
) -> Result<(), Fault>
where
    F: FnMut() -> Result<P, String> + Send,
    P: ModelProvider + 'static,
{
    if config.token.trim().is_empty() {
        return Err(Fault::Denied);
    }
    let acceptor = build_server_tls(config.cert_der.clone(), config.key_der.clone())?;
    let listener = TcpListener::bind(config.listen)
        .await
        .map_err(|_| Fault::Transport)?;
    let local_addr = listener.local_addr().map_err(|_| Fault::Transport)?;
    if let Some(tx) = bound_addr_tx {
        let _ = tx.send(local_addr);
    }

    loop {
        let accepted = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Ok(()),
            res = listener.accept() => res,
        };
        let (tcp, _) = match accepted {
            Ok(pair) => pair,
            Err(_) => continue,
        };

        let provider = match make_provider() {
            Ok(p) => p,
            Err(_) => return Err(Fault::Invalid),
        };
        let harness = match Harness::new(config.harness.clone()) {
            Ok(h) => h,
            Err(_) => return Err(Fault::Invalid),
        };

        let acceptor = acceptor.clone();
        let expected_token = config.token.trim().to_owned();
        let conn_cancel = cancel.child_token();

        tokio::spawn(async move {
            let Ok(tls) = acceptor.accept(tcp).await else {
                return;
            };
            let auth_header = format!("Bearer {expected_token}");
            let ws_res = tokio_tungstenite::accept_hdr_async(
                tls,
                move |req: &tokio_tungstenite::tungstenite::handshake::server::Request,
                      mut resp: tokio_tungstenite::tungstenite::handshake::server::Response| {
                    let authorized = req
                        .headers()
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        == Some(auth_header.as_str());
                    if !authorized {
                        let reject = Response::builder()
                            .status(StatusCode::UNAUTHORIZED)
                            .body(Some("unauthorized".into()))
                            .unwrap();
                        return Err(reject);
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
            )
            .await;

            let Ok(ws) = ws_res else {
                return;
            };
            let (mut ws_write, mut ws_read) = ws.split();
            let (cmd_tx, cmd_rx) = mpsc::channel::<RpcCommand>(32);
            let (out_tx, mut out_rx) = mpsc::unbounded_channel::<String>();

            let rpc_cancel = conn_cancel.clone();
            let session_task = tokio::spawn(drive_rpc_session(
                harness,
                provider,
                cmd_rx,
                out_tx.clone(),
                rpc_cancel,
            ));

            loop {
                tokio::select! {
                    biased;
                    _ = conn_cancel.cancelled() => {
                        let _ = ws_write.close().await;
                        break;
                    }
                    out_line = out_rx.recv() => {
                        match out_line {
                            Some(line) => {
                                if ws_write.send(WsMessage::text(line)).await.is_err() {
                                    conn_cancel.cancel();
                                    break;
                                }
                            }
                            None => {
                                let _ = ws_write.close().await;
                                break;
                            }
                        }
                    }
                    inbound = ws_read.next() => {
                        match inbound {
                            Some(Ok(WsMessage::Text(text))) => {
                                match serde_json::from_str::<RpcCommand>(&text) {
                                    Ok(cmd) => {
                                        if cmd_tx.send(cmd).await.is_err() {
                                            break;
                                        }
                                    }
                                    Err(err) => {
                                        let _ = out_tx.send(
                                            json!({
                                                "type": "response",
                                                "command": "parse",
                                                "success": false,
                                                "error": format!("Invalid RPC command: {err}"),
                                            })
                                            .to_string(),
                                        );
                                    }
                                }
                            }
                            Some(Ok(WsMessage::Ping(payload))) => {
                                if ws_write.send(WsMessage::Pong(payload)).await.is_err() {
                                    conn_cancel.cancel();
                                    break;
                                }
                            }
                            Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => {
                                conn_cancel.cancel();
                                break;
                            }
                            _ => {}
                        }
                    }
                }
            }

            drop(cmd_tx);
            let _ = session_task.await;
        });
    }
}

struct ActiveTurn<P: ModelProvider> {
    cancel: CancellationToken,
    done_rx: oneshot::Receiver<(Harness, P, Result<(), String>)>,
}

pub async fn drive_rpc_session<P: ModelProvider + 'static>(
    harness: Harness,
    provider: P,
    mut cmd_rx: mpsc::Receiver<RpcCommand>,
    out_tx: mpsc::UnboundedSender<String>,
    cancel: CancellationToken,
) {
    let queues = harness.queue_handle();
    let plan_handle = harness.registry().plan_handle();
    let available_models = provider.available_models();
    let mut cached_snapshot = harness.state_snapshot();
    let cached_commands = harness.commands();
    let mut idle = Some((harness, provider));
    let mut active: Option<ActiveTurn<P>> = None;

    loop {
        if let Some(mut turn) = active.take() {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    turn.cancel.cancel();
                    let _ = turn.done_rx.await;
                    break;
                }
                res = &mut turn.done_rx => {
                    if let Ok((h, p, run_res)) = res {
                        cached_snapshot = h.state_snapshot();
                        idle = Some((h, p));
                        if let Err(err) = run_res {
                            let _ = out_tx.send(
                                json!({
                                    "type": "event",
                                    "event": {
                                        "type": "turn_error",
                                        "error": err,
                                    }
                                })
                                .to_string(),
                            );
                        }
                    } else {
                        break;
                    }
                }
                cmd = cmd_rx.recv() => {
                    let Some(cmd) = cmd else {
                        turn.cancel.cancel();
                        let _ = turn.done_rx.await;
                        break;
                    };
                    match cmd {
                        RpcCommand::Abort { id } => {
                            turn.cancel.cancel();
                            send_ok(&out_tx, id, "abort", Value::Null);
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
                        RpcCommand::Shutdown { id } => {
                            turn.cancel.cancel();
                            send_ok(&out_tx, id, "shutdown", Value::Null);
                            let _ = turn.done_rx.await;
                            break;
                        }
                        RpcCommand::Prompt { id, .. } => {
                            send_err(&out_tx, id, "prompt", "Agent is already streaming");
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
            maybe = cmd_rx.recv() => match maybe {
                Some(c) => c,
                None => break,
            }
        };

        let Some((mut harness, mut provider)) = idle.take() else {
            break;
        };

        match cmd {
            RpcCommand::Prompt { id, message } => {
                send_ok(&out_tx, id, "prompt", json!({"disposition": "started"}));
                let turn_cancel = cancel.child_token();
                let (done_tx, done_rx) = oneshot::channel();
                let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<AgentEvent>();
                let out_forward = out_tx.clone();
                tokio::spawn(async move {
                    while let Some(ev) = ev_rx.recv().await {
                        let line = json!({ "type": "event", "event": ev }).to_string();
                        if out_forward.send(line).is_err() {
                            break;
                        }
                    }
                });

                let tc = turn_cancel.clone();
                tokio::task::spawn_blocking(move || {
                    let res = match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(rt) => rt
                            .block_on(harness.prompt(&message, &mut provider, Some(ev_tx), tc))
                            .map(|_| ()),
                        Err(err) => Err(format!("runtime error: {err}")),
                    };
                    let _ = done_tx.send((harness, provider, res));
                });

                active = Some(ActiveTurn {
                    cancel: turn_cancel,
                    done_rx,
                });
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
                idle = Some((harness, provider));
                send_ok(&out_tx, id, "abort", Value::Null);
            }
            RpcCommand::GetState { id } => {
                cached_snapshot = harness.state_snapshot();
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
                            cached_snapshot = new_harness.state_snapshot();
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
                let matched = provider
                    .available_models()
                    .into_iter()
                    .find(|m| m.id == model_id);
                let mut spec = matched.unwrap_or_else(|| ModelSpec {
                    id: model_id.clone(),
                    name: model_id.clone(),
                    provider: harness.state_snapshot().model.provider,
                    base_url: None,
                    api_key_env: None,
                    api_protocol: ApiProtocol::default(),
                    context_window: harness.config().context_window,
                    max_tokens: None,
                    reasoning: false,
                    cost_input_per_m: 0.0,
                    cost_output_per_m: 0.0,
                    cost_cache_read_per_m: 0.0,
                    cost_cache_write_per_m: 0.0,
                    cache_retention: None,
                });
                if let Some(p) = prov_name {
                    spec.provider = p;
                }
                if base_url.is_some() {
                    spec.base_url = base_url;
                }
                if api_key_env.is_some() {
                    spec.api_key_env = api_key_env;
                }
                if let Some(proto) = api_protocol {
                    spec.api_protocol = proto;
                }
                if let Some(cw) = context_window {
                    spec.context_window = cw;
                }
                if max_tokens.is_some() {
                    spec.max_tokens = max_tokens;
                }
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
                let p = path.map(std::path::PathBuf::from);
                match harness.save_session(p.as_deref()) {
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
                match harness.load_session_from(Path::new(&path)) {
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
            RpcCommand::Reset { id } => {
                harness.reset();
                cached_snapshot = harness.state_snapshot();
                idle = Some((harness, provider));
                send_ok(&out_tx, id, "reset", Value::Null);
            }
            RpcCommand::Shutdown { id } => {
                send_ok(&out_tx, id, "shutdown", Value::Null);
                break;
            }
        }
    }
}

fn send_ok(tx: &mpsc::UnboundedSender<String>, id: Option<String>, command: &str, data: Value) {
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

fn send_err(tx: &mpsc::UnboundedSender<String>, id: Option<String>, command: &str, error: &str) {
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
