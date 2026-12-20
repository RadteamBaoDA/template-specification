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
    /// Session-approved shell command rules (D-51): `{tool, kind: "prefix"|"exact", value}`.
    pub allowed_commands: Vec<AllowedCommand>,
    pub denied_tools: Vec<String>,
    pub pending_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowedCommand {
    pub tool: String,
    pub kind: String,
    pub value: String,
}

/// What a session approval of a shell command grants (D-51).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandRule {
    /// Two-token prefix such as `git status`.
    Prefix(String),
    /// The exact trimmed command string.
    Exact(String),
}

fn is_shell_tool(tool: &str) -> bool {
    matches!(tool, "bash" | "powershell")
}

/// Characters that can chain, redirect, expand or escape; also control chars and `%`/`^` (cmd.exe).
pub(crate) fn has_unsafe_char(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c,
            ';' | '&' | '|' | '`' | '>' | '<' | '"' | '\'' | '\\' | '$' | '%' | '^' | '(' | ')'
        ) || (c.is_control() && c != '\t')
    })
}

/// (program, subcommand) pairs that name one leaf action, so a two-token prefix grants
/// what the user saw (`git status`, `cargo test`). Everything else is approved by exact
/// command only: operand-style programs (`rm build` must not allow `rm build -rf /`),
/// wrappers and interpreters (`sudo`, `env`, `sh`), and command groups or subcommands
/// that run caller-chosen code (`git submodule foreach`, `docker compose run`, `npm run`).
const PREFIX_ACTIONS: &[(&str, &[&str])] = &[
    (
        "git",
        &[
            "status",
            "diff",
            "log",
            "show",
            "blame",
            "add",
            "fetch",
            "ls-files",
            "rev-parse",
        ],
    ),
    (
        "cargo",
        &[
            "build", "check", "test", "clippy", "fmt", "doc", "tree", "metadata",
        ],
    ),
    ("go", &["build", "test", "vet"]),
    ("npm", &["test", "ls"]),
    ("pnpm", &["test", "ls"]),
    ("yarn", &["test"]),
    ("dotnet", &["build", "test"]),
    ("kubectl", &["get", "describe"]),
    ("docker", &["ps", "images"]),
    ("helm", &["list"]),
    ("terraform", &["plan", "validate"]),
];

/// Tokens a prefix rule may cover: plain operands only. Option tokens are out because a
/// flag can redirect output, load config or run a program (`git log --output=f`). Any
/// character outside this set is out because the shell may expand it into an option
/// after this check (`{--output=f,x}`, `*`, `~`, `!`).
fn plain_operands(toks: &[&str]) -> bool {
    toks.iter().all(|t| {
        !t.starts_with('-')
            && t.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._/:@+=-".contains(c))
    })
}

fn is_prefix_action(prog: &str, sub: &str) -> bool {
    let base = prog.rsplit('/').next().unwrap_or(prog).to_ascii_lowercase();
    let base = base.strip_suffix(".exe").unwrap_or(&base);
    PREFIX_ACTIONS
        .iter()
        .any(|(p, subs)| *p == base && subs.contains(&sub))
}

/// Rule stored when the user approves `cmd` for the session (D-51). Stricter than the
/// decision: only listed leaf actions get a prefix; env assignments and quoting
/// force `Exact`.
pub fn command_rule(cmd: &str) -> CommandRule {
    let t = cmd.trim();
    let toks: Vec<&str> = t.split_ascii_whitespace().collect();
    if has_unsafe_char(t)
        || toks.len() < 2
        || !plain_operands(&toks)
        || toks[0].contains('=')
        || !is_prefix_action(toks[0], toks[1])
    {
        CommandRule::Exact(t.to_string())
    } else {
        CommandRule::Prefix(format!("{} {}", toks[0], toks[1]))
    }
}

fn rule_matches(rule: &CommandRule, cmd: &str) -> bool {
    let t = cmd.trim();
    match rule {
        CommandRule::Exact(s) => t == s,
        CommandRule::Prefix(p) => {
            !has_unsafe_char(t)
                && t.strip_prefix(p.as_str()).is_some_and(|rest| {
                    (rest.is_empty() || rest.starts_with(|c: char| c.is_ascii_whitespace()))
                        && plain_operands(&rest.split_ascii_whitespace().collect::<Vec<_>>())
                })
        }
    }
}

/// Text shown to the user for what "allow for session" grants.
pub fn session_scope_label(cmd: &str) -> String {
    match command_rule(cmd) {
        CommandRule::Prefix(p) => format!("{p} \u{2026}"),
        CommandRule::Exact(s) => s,
    }
}

struct BrokerInner {
    mode: PermissionMode,
    non_interactive: bool,
    locked: bool,
    allowed_tools: BTreeSet<String>,
    /// (tool, workdir, rule); a rule only matches calls with the same `workdir` argument.
    allowed_commands: Vec<(String, String, CommandRule)>,
    denied_tools: BTreeSet<String>,
    /// Grants of one user-typed `/skill:` run (D-62); never part of the session snapshot.
    run_tools: BTreeSet<String>,
    run_commands: Vec<(String, CommandRule)>,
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
                allowed_commands: Vec::new(),
                denied_tools: BTreeSet::new(),
                run_tools: BTreeSet::new(),
                run_commands: Vec::new(),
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
        guard.allowed_commands.clear();
        guard.denied_tools.clear();
        guard.run_tools.clear();
        guard.run_commands.clear();
    }

    /// Grants for the current skill run only; they count like session grants but never beat a deny.
    pub fn set_run_grants(&self, tools: BTreeSet<String>, commands: Vec<(String, CommandRule)>) {
        let mut guard = self.inner.lock().unwrap();
        guard.run_tools = tools;
        guard.run_commands = commands;
    }

    pub fn clear_run_grants(&self) {
        self.set_run_grants(BTreeSet::new(), Vec::new());
    }

    pub fn snapshot(&self) -> PermissionStateSnapshot {
        let guard = self.inner.lock().unwrap();
        PermissionStateSnapshot {
            mode: guard.mode,
            bypass_permissions: guard.mode.is_bypass(),
            non_interactive: guard.non_interactive,
            allowed_tools: guard.allowed_tools.iter().cloned().collect(),
            allowed_commands: guard
                .allowed_commands
                .iter()
                .map(|(tool, _, rule)| AllowedCommand {
                    tool: tool.clone(),
                    kind: match rule {
                        CommandRule::Prefix(_) => "prefix",
                        CommandRule::Exact(_) => "exact",
                    }
                    .into(),
                    value: match rule {
                        CommandRule::Prefix(v) | CommandRule::Exact(v) => v.clone(),
                    },
                })
                .collect(),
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

    /// `command`/`workdir` are the shell tool's arguments (None for other tools).
    pub fn evaluate_tool(
        &self,
        tool_name: &str,
        is_read_only: bool,
        command: Option<&str>,
        workdir: Option<&str>,
    ) -> PermissionDecision {
        // shell_output/shell_kill only touch shells whose command was already approved.
        if matches!(
            tool_name,
            "ask_user" | "update_plan" | "shell_output" | "shell_kill"
        ) {
            return PermissionDecision::Allow;
        }
        let guard = self.inner.lock().unwrap();
        // Shell tools are never allowed by tool name, only by a matching command rule (D-51).
        let session_allowed = if is_shell_tool(tool_name) {
            command.is_some_and(|cmd| {
                let wd = workdir.unwrap_or("");
                guard
                    .allowed_commands
                    .iter()
                    .any(|(t, w, rule)| t == tool_name && w == wd && rule_matches(rule, cmd))
                    || (wd.is_empty()
                        && guard
                            .run_commands
                            .iter()
                            .any(|(t, rule)| t == tool_name && rule_matches(rule, cmd)))
            })
        } else {
            guard.allowed_tools.contains(tool_name) || guard.run_tools.contains(tool_name)
        };
        match guard.mode {
            PermissionMode::Bypass => PermissionDecision::Allow,
            PermissionMode::AutoEdit => {
                if guard.denied_tools.contains(tool_name) {
                    PermissionDecision::Deny(format!(
                        "Permission denied for tool '{tool_name}' for this session."
                    ))
                } else if session_allowed || is_read_only || matches!(tool_name, "edit" | "write") {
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
                } else if session_allowed || is_read_only {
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
                } else if session_allowed {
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
                        if is_shell_tool(tool) {
                            // Scope to the approved command; no command => allow this call only.
                            let args = req.payload.get("args");
                            let arg = |k: &str| args.and_then(|a| a.get(k)).and_then(Value::as_str);
                            if let Some(cmd) = arg("command") {
                                let rule = command_rule(cmd);
                                let wd = arg("workdir").unwrap_or("");
                                guard.allowed_commands.push((tool.clone(), wd.into(), rule));
                            }
                        } else {
                            guard.allowed_tools.insert(tool.clone());
                        }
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
                        guard.allowed_commands.retain(|(t, _, _)| t != tool);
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

    /// Preserve resolution IDs and mark the turn cancelled before dropping any
    /// response senders. Otherwise a woken tool can start another model request.
    pub(crate) fn cancel_turn(&self, cancel: &CancellationToken) -> Vec<String> {
        let pending = std::mem::take(&mut self.inner.lock().unwrap().pending);
        cancel.cancel();
        pending.into_keys().collect()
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
            let mut payload = json!({ "command": cmd, "args": args });
            if let Some(real) = args.get("command").and_then(Value::as_str) {
                payload["allowSessionScope"] = json!(session_scope_label(real));
            }
            let bg = if args.get("run_in_background").and_then(Value::as_bool) == Some(true) {
                " (background)"
            } else {
                ""
            };
            (format!("Run shell command{bg}:\n{cmd}"), payload)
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

    let scope = payload
        .get("allowSessionScope")
        .and_then(Value::as_str)
        .map(str::to_string);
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
                label: match scope {
                    Some(ref s) => format!("Always allow '{s}' this session"),
                    None => format!("Always allow '{}' this session", tool_call.name),
                },
                description: Some(match scope {
                    Some(_) => "Auto-approve future matching shell commands".into(),
                    None => "Auto-approve future calls to this tool".into(),
                }),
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
