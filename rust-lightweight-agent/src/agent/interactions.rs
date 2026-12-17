//! Unified permission policy and frontend interaction broker (permissions, questions, confirmations, trust).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::agent::types::{Fields, ToolCall};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    #[default]
    Bypass,
    AutoEdit,
    Ask,
    AskAll,
}

impl PermissionMode {
    pub fn parse_str(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "bypass"
            | "bypass-permissions"
            | "bypass_permissions"
            | "bypass-all"
            | "bypass_all"
            | "dangerously-skip-permissions"
            | "sandbox"
            | "yolo" => Ok(Self::Bypass),
            "auto-edit" | "auto_edit" | "accept-edits" | "accept_edits" => Ok(Self::AutoEdit),
            "ask" | "confirm" | "default" | "interactive" => Ok(Self::Ask),
            "ask-all" | "ask_all" | "strict" => Ok(Self::AskAll),
            other => Err(format!(
                "Invalid permission mode {other:?} (expected bypass, auto-edit, ask, or ask-all)"
            )),
        }
    }

    pub fn is_bypass(self) -> bool {
        matches!(self, Self::Bypass)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractionKind {
    Permission,
    Question,
    Confirm,
    Trust,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractionRisk {
    Low,
    Medium,
    High,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InteractionOption {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InteractionRequest {
    pub request_id: String,
    pub kind: InteractionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    pub title: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<InteractionRisk>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub payload: Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<InteractionOption>,
    pub allow_free_text: bool,
    pub multi_select: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value: Option<String>,
    pub created_at_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InteractionResponse {
    pub request_id: String,
    #[serde(default)]
    pub decision: String,
    #[serde(default)]
    pub selected: Vec<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub remember: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PermissionDecision {
    Allow,
    Ask,
    Deny(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionStateSnapshot {
    pub mode: PermissionMode,
    pub bypass_permissions: bool,
    pub non_interactive: bool,
    pub allowed_tools: Vec<String>,
    pub denied_tools: Vec<String>,
    pub pending_count: usize,
}

struct BrokerInner {
    mode: PermissionMode,
    non_interactive: bool,
    locked: bool,
    allowed_tools: BTreeSet<String>,
    denied_tools: BTreeSet<String>,
    outbound_tx: Option<mpsc::UnboundedSender<InteractionRequest>>,
    timeout: Option<Duration>,
    pending: BTreeMap<String, (InteractionRequest, oneshot::Sender<InteractionResponse>)>,
}

#[derive(Clone)]
pub struct InteractionBroker {
    inner: Arc<Mutex<BrokerInner>>,
    seq: Arc<AtomicU64>,
}

impl InteractionBroker {
    pub fn new(mode: PermissionMode, non_interactive: bool) -> Self {
        Self {
            inner: Arc::new(Mutex::new(BrokerInner {
                mode,
                non_interactive,
                locked: false,
                allowed_tools: BTreeSet::new(),
                denied_tools: BTreeSet::new(),
                outbound_tx: None,
                timeout: None,
                pending: BTreeMap::new(),
            })),
            seq: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn attach_outbound(&self) -> mpsc::UnboundedReceiver<InteractionRequest> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.inner.lock().unwrap().outbound_tx = Some(tx);
        rx
    }

    /// Unanswered requests older than this fail with `No answer within {n} min` (D-20); `None` waits forever.
    pub fn set_timeout(&self, timeout: Option<Duration>) {
        self.inner.lock().unwrap().timeout = timeout;
    }

    pub fn has_responder(&self) -> bool {
        let guard = self.inner.lock().unwrap();
        guard.outbound_tx.as_ref().is_some_and(|tx| !tx.is_closed())
    }

    pub fn permission_mode(&self) -> PermissionMode {
        self.inner.lock().unwrap().mode
    }

    pub fn is_non_interactive(&self) -> bool {
        self.inner.lock().unwrap().non_interactive
    }

    /// Updates the active permission mode. When switching to `Bypass`, resolves all currently
    /// waiting `Permission` requests and returns their `request_id`s.
    pub fn set_permission_mode(&self, mode: PermissionMode) -> Vec<String> {
        let mut guard = self.inner.lock().unwrap();
        guard.mode = mode;
        if mode == PermissionMode::Bypass {
            resolve_pending_permissions_locked(&mut guard)
        } else {
            Vec::new()
        }
    }

    /// Operator ceiling: when locked, the prompt never offers `allow_all` and `respond`
    /// downgrades `allow_all`/`bypass` to `allow_once`, so a client cannot reach Bypass.
    pub fn set_locked(&self, locked: bool) {
        self.inner.lock().unwrap().locked = locked;
    }

    pub fn clear_grants(&self) {
        let mut guard = self.inner.lock().unwrap();
        guard.allowed_tools.clear();
        guard.denied_tools.clear();
    }

    pub fn snapshot(&self) -> PermissionStateSnapshot {
        let guard = self.inner.lock().unwrap();
        PermissionStateSnapshot {
            mode: guard.mode,
            bypass_permissions: guard.mode.is_bypass(),
            non_interactive: guard.non_interactive,
            allowed_tools: guard.allowed_tools.iter().cloned().collect(),
            denied_tools: guard.denied_tools.iter().cloned().collect(),
            pending_count: guard.pending.len(),
        }
    }

    pub fn pending_requests(&self) -> Vec<InteractionRequest> {
        self.inner
            .lock()
            .unwrap()
            .pending
            .values()
            .map(|(req, _)| req.clone())
            .collect()
    }

    pub fn next_request_id(&self) -> String {
        let id = self.seq.fetch_add(1, Ordering::Relaxed);
        format!("int-{id}")
    }

    pub fn evaluate_tool(&self, tool_name: &str, is_read_only: bool) -> PermissionDecision {
        if matches!(tool_name, "ask_user" | "update_plan") {
            return PermissionDecision::Allow;
        }
        let guard = self.inner.lock().unwrap();
        match guard.mode {
            PermissionMode::Bypass => PermissionDecision::Allow,
            PermissionMode::AutoEdit => {
                if guard.denied_tools.contains(tool_name) {
                    PermissionDecision::Deny(format!(
                        "Permission denied for tool '{tool_name}' for this session."
                    ))
                } else if guard.allowed_tools.contains(tool_name)
                    || is_read_only
                    || matches!(tool_name, "edit" | "write")
                {
                    PermissionDecision::Allow
                } else {
                    PermissionDecision::Ask
                }
            }
            PermissionMode::Ask => {
                if guard.denied_tools.contains(tool_name) {
                    PermissionDecision::Deny(format!(
                        "Permission denied for tool '{tool_name}' for this session."
                    ))
                } else if guard.allowed_tools.contains(tool_name) || is_read_only {
                    PermissionDecision::Allow
                } else {
                    PermissionDecision::Ask
                }
            }
            PermissionMode::AskAll => {
                if guard.denied_tools.contains(tool_name) {
                    PermissionDecision::Deny(format!(
                        "Permission denied for tool '{tool_name}' for this session."
                    ))
                } else if guard.allowed_tools.contains(tool_name) {
                    PermissionDecision::Allow
                } else {
                    PermissionDecision::Ask
                }
            }
        }
    }

    pub async fn request(
        &self,
        mut req: InteractionRequest,
        cancel: &CancellationToken,
    ) -> Result<InteractionResponse, String> {
        if req.request_id.trim().is_empty() {
            req.request_id = self.next_request_id();
        }
        if req.created_at_ms == 0 {
            req.created_at_ms = now_unix_ms();
        }

        let (tx, rx) = oneshot::channel();
        let request_id = req.request_id.clone();

        {
            let mut guard = self.inner.lock().unwrap();
            let Some(outbound) = guard.outbound_tx.clone() else {
                return Err("No interactive frontend connected".into());
            };
            if outbound.is_closed() {
                return Err("Interactive frontend channel is closed".into());
            }
            if guard.locked {
                req.options.retain(|o| o.id != "allow_all");
            }
            guard.pending.insert(request_id.clone(), (req.clone(), tx));
            if outbound.send(req).is_err() {
                guard.pending.remove(&request_id);
                return Err("Failed to dispatch interaction request to frontend".into());
            }
        }

        let timeout = self.inner.lock().unwrap().timeout;
        let expired = async {
            match timeout {
                Some(d) => tokio::time::sleep(d).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                self.inner.lock().unwrap().pending.remove(&request_id);
                Err("Interaction aborted".into())
            }
            _ = expired => {
                self.inner.lock().unwrap().pending.remove(&request_id);
                Err(format!("No answer within {} min", timeout.unwrap_or_default().as_secs() / 60))
            }
            res = rx => match res {
                Ok(resp) => Ok(resp),
                Err(_) => Err("Interaction cancelled".into()),
            }
        }
    }

    pub fn respond(
        &self,
        resp: InteractionResponse,
    ) -> Result<(InteractionRequest, String, Vec<String>), String> {
        let mut guard = self.inner.lock().unwrap();
        let Some((req, tx)) = guard.pending.remove(&resp.request_id) else {
            return Err(format!(
                "No pending interaction found with requestId {:?}",
                resp.request_id
            ));
        };

        let mut normalized = normalize_decision(&req, &resp);
        if guard.locked
            && req.kind == InteractionKind::Permission
            && matches!(normalized.as_str(), "allow_all" | "bypass")
        {
            normalized = "allow_once".into();
        }
        let mut extra_resolved = Vec::new();
        if req.kind == InteractionKind::Permission {
            match normalized.as_str() {
                "allow_session" => {
                    if let Some(ref tool) = req.tool_name {
                        guard.denied_tools.remove(tool);
                        guard.allowed_tools.insert(tool.clone());
                    }
                }
                "allow_all" | "bypass" => {
                    guard.mode = PermissionMode::Bypass;
                    guard.denied_tools.clear();
                    extra_resolved = resolve_pending_permissions_locked(&mut guard);
                }
                "deny_session" => {
                    if let Some(ref tool) = req.tool_name {
                        guard.allowed_tools.remove(tool);
                        guard.denied_tools.insert(tool.clone());
                    }
                }
                _ => {}
            }
        }

        let mut normalized_resp = resp;
        normalized_resp.decision = normalized.clone();
        let _ = tx.send(normalized_resp);
        Ok((req, normalized, extra_resolved))
    }

    pub fn cancel_all(&self) -> Vec<String> {
        let mut guard = self.inner.lock().unwrap();
        let ids: Vec<String> = guard.pending.keys().cloned().collect();
        guard.pending.clear();
        ids
    }
}

fn resolve_pending_permissions_locked(guard: &mut BrokerInner) -> Vec<String> {
    let ids: Vec<String> = guard
        .pending
        .iter()
        .filter(|(_, (req, _))| req.kind == InteractionKind::Permission)
        .map(|(id, _)| id.clone())
        .collect();
    for id in &ids {
        if let Some((_, tx)) = guard.pending.remove(id) {
            let _ = tx.send(InteractionResponse {
                request_id: id.clone(),
                decision: "allow_all".into(),
                selected: vec!["allow_all".into()],
                text: None,
                remember: false,
            });
        }
    }
    ids
}

fn normalize_decision(req: &InteractionRequest, resp: &InteractionResponse) -> String {
    let raw = resp.decision.trim().to_ascii_lowercase();
    if !raw.is_empty() {
        return raw;
    }
    if let Some(first) = resp.selected.first() {
        return first.trim().to_ascii_lowercase();
    }
    match req.kind {
        InteractionKind::Permission => "deny".into(),
        InteractionKind::Trust => "deny".into(),
        InteractionKind::Confirm => "confirm".into(),
        InteractionKind::Question => "submit".into(),
    }
}

pub fn build_permission_request(tool_call: &ToolCall, args: &Fields) -> InteractionRequest {
    let risk = match tool_call.name.as_str() {
        "bash" | "powershell" | "delegate_agent" => InteractionRisk::High,
        "edit" | "write" => InteractionRisk::Medium,
        name if name.starts_with("mcp__") => InteractionRisk::Medium,
        _ => InteractionRisk::Low,
    };

    let (description, payload) = match tool_call.name.as_str() {
        "bash" | "powershell" => {
            let cmd = args
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("<command>");
            (
                format!("Run shell command:\n{cmd}"),
                json!({ "command": cmd, "args": args }),
            )
        }
        "edit" | "write" | "read" => {
            let path = args.get("path").and_then(Value::as_str).unwrap_or("<path>");
            (
                format!("{} target path: {path}", tool_call.name),
                json!({ "path": path, "args": args }),
            )
        }
        "delegate_agent" => {
            let agent = args
                .get("agent")
                .and_then(Value::as_str)
                .unwrap_or("<agent>");
            let task = args.get("task").and_then(Value::as_str).unwrap_or("");
            (
                format!("Delegate subagent '{agent}': {task}"),
                json!({ "agent": agent, "task": task, "args": args }),
            )
        }
        _ => {
            let preview = serde_json::to_string(args).unwrap_or_else(|_| "{}".into());
            (
                format!("Execute tool '{}' with args: {preview}", tool_call.name),
                json!({ "args": args }),
            )
        }
    };

    InteractionRequest {
        request_id: String::new(),
        kind: InteractionKind::Permission,
        tool_call_id: Some(tool_call.id.clone()),
        tool_name: Some(tool_call.name.clone()),
        title: format!("Allow {}?", tool_call.name),
        description,
        risk: Some(risk),
        payload,
        options: vec![
            InteractionOption {
                id: "allow_once".into(),
                label: "Allow once".into(),
                description: Some("Approve this single tool call".into()),
                style: Some("primary".into()),
            },
            InteractionOption {
                id: "allow_session".into(),
                label: format!("Always allow '{}' this session", tool_call.name),
                description: Some("Auto-approve future calls to this tool".into()),
                style: Some("default".into()),
            },
            InteractionOption {
                id: "allow_all".into(),
                label: "Bypass all permissions".into(),
                description: Some("Switch session to sandbox bypass mode".into()),
                style: Some("warning".into()),
            },
            InteractionOption {
                id: "deny".into(),
                label: "Deny".into(),
                description: Some("Reject this tool call and report back to the agent".into()),
                style: Some("danger".into()),
            },
        ],
        allow_free_text: true,
        multi_select: false,
        default_value: None,
        created_at_ms: now_unix_ms(),
    }
}

pub fn build_trust_request(cwd: &Path, gated_resources: &[String]) -> InteractionRequest {
    let preview = if gated_resources.is_empty() {
        cwd.display().to_string()
    } else {
        gated_resources.join("\n")
    };
    InteractionRequest {
        request_id: String::new(),
        kind: InteractionKind::Trust,
        tool_call_id: None,
        tool_name: None,
        title: "Trust workspace project configuration?".into(),
        description: format!(
            "Workspace {} contains project-local skills, agents, or MCP configs:\n{}",
            cwd.display(),
            preview
        ),
        risk: Some(InteractionRisk::Medium),
        payload: json!({
            "cwd": cwd,
            "gatedResources": gated_resources,
        }),
        options: vec![
            InteractionOption {
                id: "allow_once".into(),
                label: "Trust once".into(),
                description: Some("Load project resources for this session only".into()),
                style: Some("primary".into()),
            },
            InteractionOption {
                id: "allow_remember".into(),
                label: "Trust & remember".into(),
                description: Some("Save trust decision in trust.json".into()),
                style: Some("default".into()),
            },
            InteractionOption {
                id: "deny".into(),
                label: "Keep untrusted".into(),
                description: Some(
                    "Skip project-local MCP servers, skills, and custom agents".into(),
                ),
                style: Some("danger".into()),
            },
        ],
        allow_free_text: false,
        multi_select: false,
        default_value: None,
        created_at_ms: now_unix_ms(),
    }
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn locked_broker_never_reaches_bypass() {
        let broker = InteractionBroker::new(PermissionMode::Ask, false);
        broker.set_locked(true);
        let mut rx = broker.attach_outbound();
        let call = ToolCall {
            id: "c1".into(),
            name: "bash".into(),
            arguments: Fields::default(),
            metadata: Fields::default(),
        };
        for decision in ["allow_all", "bypass"] {
            let cancel = CancellationToken::new();
            let req = build_permission_request(&call, &call.arguments);
            let (resp, seen) = tokio::join!(broker.request(req, &cancel), async {
                let sent = rx.recv().await.unwrap();
                assert!(sent.options.iter().all(|o| o.id != "allow_all"));
                broker
                    .respond(InteractionResponse {
                        request_id: sent.request_id.clone(),
                        decision: decision.into(),
                        selected: vec![],
                        text: None,
                        remember: false,
                    })
                    .unwrap()
            });
            assert_eq!(seen.1, "allow_once");
            assert_eq!(resp.unwrap().decision, "allow_once");
            assert_eq!(broker.permission_mode(), PermissionMode::Ask);
        }
    }
}
