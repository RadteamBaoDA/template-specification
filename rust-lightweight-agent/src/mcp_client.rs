//! MCP (Model Context Protocol) JSON-RPC 2.0 client supporting stdio & Streamable HTTP/SSE transports.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader as StdBufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use rustls::{ClientConfig, RootCertStore, pki_types::ServerName};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::broadcast;
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::http::Uri;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum McpTransportConfig {
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
    },
    Http {
        url: String,
        #[serde(default)]
        headers: BTreeMap<String, String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerConfig {
    pub name: String,
    #[serde(flatten)]
    pub transport: McpTransportConfig,
    #[serde(default)]
    pub instructions: Option<String>,
    #[serde(default, alias = "defer_tools")]
    pub defer_tools: bool,
    #[serde(default, alias = "active_tools")]
    pub active_tools: Vec<String>,
    #[serde(default, alias = "sse_url")]
    pub sse_url: Option<String>,
    #[serde(default, alias = "enable_sse_push")]
    pub enable_sse_push: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerStatus {
    pub name: String,
    pub transport: String,
    pub target: String,
    pub connected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub tools: Vec<String>,
    pub remote_tools: Vec<String>,
    pub resources_count: usize,
    pub prompts_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolInfo {
    pub qualified_name: String,
    pub server: String,
    pub remote_name: String,
    pub description: String,
    pub input_schema: Value,
    pub initially_deferred: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpResourceInfo {
    pub server: String,
    pub uri: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpResourceTemplateInfo {
    pub server: String,
    pub uri_template: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpPromptArgument {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpPromptInfo {
    pub server: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<McpPromptArgument>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpResourceContent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerNotification {
    pub server: String,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Deserialize)]
struct McpServersFileObject {
    #[serde(rename = "mcpServers")]
    mcp_servers: BTreeMap<String, McpServerEntryRaw>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct McpServerEntryRaw {
    #[serde(flatten)]
    transport: McpTransportConfig,
    #[serde(default)]
    instructions: Option<String>,
    #[serde(default, alias = "defer_tools")]
    defer_tools: bool,
    #[serde(default, alias = "active_tools")]
    active_tools: Vec<String>,
    #[serde(default, alias = "sse_url")]
    sse_url: Option<String>,
    #[serde(default, alias = "enable_sse_push")]
    enable_sse_push: bool,
    #[serde(default)]
    disabled: bool,
}

pub fn parse_mcp_servers_json_or_file(raw: &str) -> Result<Vec<McpServerConfig>, String> {
    let trimmed = raw.trim();
    let content = if trimmed.starts_with('[') || trimmed.starts_with('{') {
        trimmed.to_owned()
    } else {
        std::fs::read_to_string(trimmed)
            .map_err(|err| format!("Failed to read MCP config {trimmed:?}: {err}"))?
    };
    parse_mcp_servers_str(&content)
}

pub fn parse_mcp_servers_str(content: &str) -> Result<Vec<McpServerConfig>, String> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('[') {
        return serde_json::from_str::<Vec<McpServerConfig>>(trimmed)
            .map_err(|err| format!("Invalid MCP servers JSON array: {err}"));
    }
    let obj: McpServersFileObject = serde_json::from_str(trimmed)
        .map_err(|err| format!("Invalid MCP servers JSON object: {err}"))?;
    let mut out = Vec::new();
    for (name, entry) in obj.mcp_servers {
        if entry.disabled {
            continue;
        }
        out.push(McpServerConfig {
            name,
            transport: entry.transport,
            instructions: entry.instructions,
            defer_tools: entry.defer_tools,
            active_tools: entry.active_tools,
            sse_url: entry.sse_url,
            enable_sse_push: entry.enable_sse_push,
        });
    }
    Ok(out)
}

pub fn discover_mcp_configs(
    cwd: &Path,
    explicit: &[McpServerConfig],
) -> (Vec<McpServerConfig>, Vec<String>) {
    let mut by_name: BTreeMap<String, McpServerConfig> = BTreeMap::new();
    let mut diagnostics = Vec::new();

    for candidate in [cwd.join(".mcp.json"), cwd.join(".agent").join("mcp.json")] {
        if !candidate.is_file() {
            continue;
        }
        match std::fs::read_to_string(&candidate)
            .and_then(|s| parse_mcp_servers_str(&s).map_err(std::io::Error::other))
        {
            Ok(list) => {
                for cfg in list {
                    by_name.insert(cfg.name.clone(), cfg);
                }
            }
            Err(err) => {
                diagnostics.push(format!(
                    "Ignoring invalid MCP config {}: {err}",
                    candidate.display()
                ));
            }
        }
    }

    for cfg in explicit {
        by_name.insert(cfg.name.clone(), cfg.clone());
    }

    (by_name.into_values().collect(), diagnostics)
}

struct StdioConn {
    child: Child,
    stdin: ChildStdin,
    stdout: StdBufReader<ChildStdout>,
}

impl Drop for StdioConn {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

enum ServerConn {
    Stdio(Mutex<StdioConn>),
    Http {
        url: String,
        headers: BTreeMap<String, String>,
        session_id: Mutex<Option<String>>,
        sse_url: Option<String>,
        enable_sse_push: bool,
    },
}

pub struct McpManager {
    servers: HashMap<String, Arc<ServerConn>>,
    server_statuses: Vec<McpServerStatus>,
    tools: Vec<McpToolInfo>,
    resources: Vec<McpResourceInfo>,
    resource_templates: Vec<McpResourceTemplateInfo>,
    prompts: Vec<McpPromptInfo>,
    instructions: Vec<(String, String)>,
    diagnostics: Vec<String>,
    notifications: Arc<Mutex<Vec<McpServerNotification>>>,
    notif_tx: broadcast::Sender<McpServerNotification>,
    next_id: AtomicU64,
}

impl Default for McpManager {
    fn default() -> Self {
        let (notif_tx, _) = broadcast::channel(128);
        Self {
            servers: HashMap::new(),
            server_statuses: Vec::new(),
            tools: Vec::new(),
            resources: Vec::new(),
            resource_templates: Vec::new(),
            prompts: Vec::new(),
            instructions: Vec::new(),
            diagnostics: Vec::new(),
            notifications: Arc::new(Mutex::new(Vec::new())),
            notif_tx,
            next_id: AtomicU64::new(1),
        }
    }
}

impl std::fmt::Debug for McpManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpManager")
            .field("servers", &self.servers.keys().collect::<Vec<_>>())
            .field("tools", &self.tools.len())
            .field("resources", &self.resources.len())
            .field("prompts", &self.prompts.len())
            .finish()
    }
}

impl McpManager {
    pub fn connect_sync(
        cwd: &Path,
        configs: &[McpServerConfig],
        initial_diags: Vec<String>,
    ) -> Self {
        let mut mgr = Self {
            diagnostics: initial_diags,
            ..Self::default()
        };

        for cfg in configs {
            let (transport, target) = match &cfg.transport {
                McpTransportConfig::Stdio { command, args, .. } => {
                    let tgt = if args.is_empty() {
                        command.clone()
                    } else {
                        format!("{command} {}", args.join(" "))
                    };
                    ("stdio".to_owned(), tgt)
                }
                McpTransportConfig::Http { url, .. } => ("http".to_owned(), url.clone()),
            };
            let tool_start = mgr.tools.len();
            let res_start = mgr.resources.len();
            let prompt_start = mgr.prompts.len();
            let instr_start = mgr.instructions.len();
            match mgr.connect_one(cwd, cfg) {
                Ok(()) => {
                    let added_tools: Vec<String> = mgr.tools[tool_start..]
                        .iter()
                        .map(|t| t.qualified_name.clone())
                        .collect();
                    let added_remote: Vec<String> = mgr.tools[tool_start..]
                        .iter()
                        .map(|t| t.remote_name.clone())
                        .collect();
                    let instr = mgr.instructions[instr_start..]
                        .first()
                        .map(|(_, s)| s.clone());
                    mgr.server_statuses.push(McpServerStatus {
                        name: cfg.name.clone(),
                        transport,
                        target,
                        connected: true,
                        error: None,
                        tools: added_tools,
                        remote_tools: added_remote,
                        resources_count: mgr.resources.len().saturating_sub(res_start),
                        prompts_count: mgr.prompts.len().saturating_sub(prompt_start),
                        instructions: instr,
                    });
                }
                Err(err) => {
                    mgr.diagnostics.push(format!(
                        "MCP server {:?} failed to connect: {err}",
                        cfg.name
                    ));
                    mgr.server_statuses.push(McpServerStatus {
                        name: cfg.name.clone(),
                        transport,
                        target,
                        connected: false,
                        error: Some(err),
                        tools: Vec::new(),
                        remote_tools: Vec::new(),
                        resources_count: 0,
                        prompts_count: 0,
                        instructions: None,
                    });
                }
            }
        }

        mgr
    }

    fn next_req_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    fn record_notification(&self, server: &str, method: String, params: Value) {
        let notif = McpServerNotification {
            server: server.to_owned(),
            method,
            params,
        };
        self.notifications.lock().unwrap().push(notif.clone());
        let _ = self.notif_tx.send(notif);
    }

    fn connect_one(&mut self, cwd: &Path, cfg: &McpServerConfig) -> Result<(), String> {
        let conn = match &cfg.transport {
            McpTransportConfig::Stdio { command, args, env } => {
                let mut cmd = Command::new(command);
                cmd.args(args)
                    .current_dir(cwd)
                    .envs(env)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null());
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x0800_0000);
                }
                let mut child = cmd
                    .spawn()
                    .map_err(|err| format!("spawn {command:?} failed: {err}"))?;
                let stdin = child
                    .stdin
                    .take()
                    .ok_or_else(|| "MCP child missing stdin pipe".to_owned())?;
                let stdout = StdBufReader::new(
                    child
                        .stdout
                        .take()
                        .ok_or_else(|| "MCP child missing stdout pipe".to_owned())?,
                );
                Arc::new(ServerConn::Stdio(Mutex::new(StdioConn {
                    child,
                    stdin,
                    stdout,
                })))
            }
            McpTransportConfig::Http { url, headers } => Arc::new(ServerConn::Http {
                url: url.clone(),
                headers: headers.clone(),
                session_id: Mutex::new(None),
                sse_url: cfg.sse_url.clone(),
                enable_sse_push: cfg.enable_sse_push,
            }),
        };

        // 1. initialize
        let init_req = json!({
            "jsonrpc": "2.0",
            "id": self.next_req_id(),
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {
                    "name": "rust-lightweight-agent",
                    "version": env!("CARGO_PKG_VERSION"),
                }
            }
        });
        let init_resp = rpc_roundtrip_sync(
            &cfg.name,
            &conn,
            &init_req,
            &self.notifications,
            &self.notif_tx,
        )?;

        let server_instr = init_resp
            .get("instructions")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| {
                cfg.instructions
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
            });
        if let Some(instr) = server_instr {
            self.instructions.push((cfg.name.clone(), instr));
        }

        // Notify initialized
        let notif = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
            "params": {}
        });
        let _ = rpc_notify_sync(&conn, &notif);

        // 2. tools/list
        let list_req = json!({
            "jsonrpc": "2.0",
            "id": self.next_req_id(),
            "method": "tools/list",
            "params": {}
        });
        let list_resp = rpc_roundtrip_sync(
            &cfg.name,
            &conn,
            &list_req,
            &self.notifications,
            &self.notif_tx,
        )?;
        if let Some(arr) = list_resp.get("tools").and_then(Value::as_array) {
            let safe_server = sanitize_ident(&cfg.name);
            for raw_tool in arr {
                let Some(remote_name) = raw_tool.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let description = raw_tool
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("MCP tool")
                    .to_owned();
                let input_schema = raw_tool
                    .get("inputSchema")
                    .cloned()
                    .unwrap_or_else(|| json!({"type": "object", "properties": {}}));
                let qualified_name = format!("mcp__{safe_server}__{}", sanitize_ident(remote_name));
                let explicitly_active = cfg
                    .active_tools
                    .iter()
                    .any(|t| t == remote_name || t == &qualified_name);
                let initially_deferred = cfg.defer_tools && !explicitly_active;
                self.tools.push(McpToolInfo {
                    qualified_name,
                    server: cfg.name.clone(),
                    remote_name: remote_name.to_owned(),
                    description,
                    input_schema,
                    initially_deferred,
                });
            }
        }

        // 3. Best-effort resources/list, resources/templates/list, prompts/list
        let res_req = json!({
            "jsonrpc": "2.0",
            "id": self.next_req_id(),
            "method": "resources/list",
            "params": {}
        });
        if let Ok(res_resp) = rpc_roundtrip_sync(
            &cfg.name,
            &conn,
            &res_req,
            &self.notifications,
            &self.notif_tx,
        ) && let Some(arr) = res_resp.get("resources").and_then(Value::as_array)
        {
            for raw in arr {
                let Some(uri) = raw.get("uri").and_then(Value::as_str) else {
                    continue;
                };
                let name = raw
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(uri)
                    .to_owned();
                self.resources.push(McpResourceInfo {
                    server: cfg.name.clone(),
                    uri: uri.to_owned(),
                    name,
                    description: raw
                        .get("description")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                    mime_type: raw
                        .get("mimeType")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                });
            }
        }

        let tpl_req = json!({
            "jsonrpc": "2.0",
            "id": self.next_req_id(),
            "method": "resources/templates/list",
            "params": {}
        });
        if let Ok(tpl_resp) = rpc_roundtrip_sync(
            &cfg.name,
            &conn,
            &tpl_req,
            &self.notifications,
            &self.notif_tx,
        ) && let Some(arr) = tpl_resp.get("resourceTemplates").and_then(Value::as_array)
        {
            for raw in arr {
                let Some(uri_template) = raw.get("uriTemplate").and_then(Value::as_str) else {
                    continue;
                };
                let name = raw
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(uri_template)
                    .to_owned();
                self.resource_templates.push(McpResourceTemplateInfo {
                    server: cfg.name.clone(),
                    uri_template: uri_template.to_owned(),
                    name,
                    description: raw
                        .get("description")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                    mime_type: raw
                        .get("mimeType")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                });
            }
        }

        let prompt_req = json!({
            "jsonrpc": "2.0",
            "id": self.next_req_id(),
            "method": "prompts/list",
            "params": {}
        });
        if let Ok(prompt_resp) = rpc_roundtrip_sync(
            &cfg.name,
            &conn,
            &prompt_req,
            &self.notifications,
            &self.notif_tx,
        ) && let Some(arr) = prompt_resp.get("prompts").and_then(Value::as_array)
        {
            for raw in arr {
                let Some(name) = raw.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let arguments = raw
                    .get("arguments")
                    .and_then(Value::as_array)
                    .map(|list| {
                        list.iter()
                            .filter_map(|a| {
                                let arg_name = a.get("name").and_then(Value::as_str)?;
                                Some(McpPromptArgument {
                                    name: arg_name.to_owned(),
                                    description: a
                                        .get("description")
                                        .and_then(Value::as_str)
                                        .map(ToOwned::to_owned),
                                    required: a
                                        .get("required")
                                        .and_then(Value::as_bool)
                                        .unwrap_or(false),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                self.prompts.push(McpPromptInfo {
                    server: cfg.name.clone(),
                    name: name.to_owned(),
                    description: raw
                        .get("description")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                    arguments,
                });
            }
        }

        self.servers.insert(cfg.name.clone(), conn);
        Ok(())
    }

    pub fn tools(&self) -> &[McpToolInfo] {
        &self.tools
    }

    pub fn server_statuses(&self) -> &[McpServerStatus] {
        &self.server_statuses
    }

    pub fn resources(&self) -> &[McpResourceInfo] {
        &self.resources
    }

    pub fn resource_templates(&self) -> &[McpResourceTemplateInfo] {
        &self.resource_templates
    }

    pub fn prompts(&self) -> &[McpPromptInfo] {
        &self.prompts
    }

    pub fn instructions(&self) -> &[(String, String)] {
        &self.instructions
    }

    pub fn diagnostics(&self) -> &[String] {
        &self.diagnostics
    }

    pub fn drain_notifications(&self) -> Vec<McpServerNotification> {
        std::mem::take(&mut *self.notifications.lock().unwrap())
    }

    pub fn subscribe_notifications(&self) -> broadcast::Receiver<McpServerNotification> {
        self.notif_tx.subscribe()
    }

    pub fn start_sse_listeners(&self, cancel: CancellationToken) {
        for (server, conn) in &self.servers {
            let ServerConn::Http {
                url,
                headers,
                session_id,
                sse_url,
                enable_sse_push,
            } = conn.as_ref()
            else {
                continue;
            };
            if !*enable_sse_push && sse_url.is_none() {
                continue;
            }
            let target_url = sse_url.clone().unwrap_or_else(|| url.clone());
            let mut req_headers = headers.clone();
            if let Some(sid) = session_id.lock().unwrap().clone() {
                req_headers.entry("Mcp-Session-Id".into()).or_insert(sid);
            }
            let server_name = server.clone();
            let notif_store = self.notifications.clone();
            let notif_tx = self.notif_tx.clone();
            let cancel_child = cancel.clone();
            tokio::spawn(async move {
                let _ = run_http_sse_push_loop(
                    &server_name,
                    &target_url,
                    &req_headers,
                    &notif_store,
                    &notif_tx,
                    &cancel_child,
                )
                .await;
            });
        }
    }

    async fn rpc_call(&self, server: &str, method: &str, params: Value) -> Result<Value, String> {
        let Some(conn) = self.servers.get(server).cloned() else {
            return Err(format!("MCP server {server:?} is not connected"));
        };
        let req = json!({
            "jsonrpc": "2.0",
            "id": self.next_req_id(),
            "method": method,
            "params": params,
        });
        match conn.as_ref() {
            ServerConn::Stdio(_) => {
                let server_name = server.to_owned();
                let c = conn.clone();
                let notifs = self.notifications.clone();
                let tx = self.notif_tx.clone();
                tokio::task::spawn_blocking(move || {
                    rpc_roundtrip_sync(&server_name, &c, &req, &notifs, &tx)
                })
                .await
                .map_err(|e| format!("MCP task error: {e}"))?
            }
            ServerConn::Http {
                url,
                headers,
                session_id,
                ..
            } => {
                let sid = session_id.lock().unwrap().clone();
                let (val, new_sid) = rpc_http_async(
                    server,
                    url,
                    headers,
                    sid.as_deref(),
                    &req,
                    Some(&self.notifications),
                    Some(&self.notif_tx),
                )
                .await?;
                if let Some(s) = new_sid {
                    *session_id.lock().unwrap() = Some(s);
                }
                Ok(val)
            }
        }
    }

    pub async fn call_tool(
        &self,
        server: &str,
        remote_name: &str,
        arguments: Value,
    ) -> Result<(String, bool), String> {
        let result = self
            .rpc_call(
                server,
                "tools/call",
                json!({
                    "name": remote_name,
                    "arguments": arguments,
                }),
            )
            .await?;

        let is_error = result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let text = if let Some(arr) = result.get("content").and_then(Value::as_array) {
            let parts: Vec<String> = arr
                .iter()
                .filter_map(|blk| {
                    blk.get("text")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                        .or_else(|| Some(blk.to_string()))
                })
                .collect();
            if parts.is_empty() {
                result.to_string()
            } else {
                parts.join("\n")
            }
        } else {
            result.to_string()
        };
        Ok((text, is_error))
    }

    pub async fn read_resource(
        &self,
        server: &str,
        uri: &str,
    ) -> Result<Vec<McpResourceContent>, String> {
        let result = self
            .rpc_call(server, "resources/read", json!({ "uri": uri }))
            .await?;
        let contents = result
            .get("contents")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut out = Vec::with_capacity(contents.len());
        for item in contents {
            out.push(McpResourceContent {
                uri: item
                    .get("uri")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                mime_type: item
                    .get("mimeType")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                text: item
                    .get("text")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                blob: item
                    .get("blob")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
            });
        }
        Ok(out)
    }

    pub async fn get_prompt(
        &self,
        server: &str,
        name: &str,
        arguments: BTreeMap<String, String>,
    ) -> Result<(Option<String>, String), String> {
        let result = self
            .rpc_call(
                server,
                "prompts/get",
                json!({
                    "name": name,
                    "arguments": arguments,
                }),
            )
            .await?;
        let description = result
            .get("description")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let mut parts = Vec::new();
        if let Some(msgs) = result.get("messages").and_then(Value::as_array) {
            for msg in msgs {
                if let Some(text) = msg.pointer("/content/text").and_then(Value::as_str) {
                    parts.push(text.to_owned());
                } else if let Some(arr) = msg.get("content").and_then(Value::as_array) {
                    for blk in arr {
                        if let Some(text) = blk.get("text").and_then(Value::as_str) {
                            parts.push(text.to_owned());
                        }
                    }
                } else if let Some(s) = msg.get("content").and_then(Value::as_str) {
                    parts.push(s.to_owned());
                }
            }
        }
        Ok((description, parts.join("\n\n")))
    }

    pub fn push_notification_for_test(&self, server: &str, method: &str, params: Value) {
        self.record_notification(server, method.to_owned(), params);
    }
}

fn sanitize_ident(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn rpc_notify_sync(conn: &ServerConn, notif: &Value) -> Result<(), String> {
    if let ServerConn::Stdio(lock) = conn {
        let mut guard = lock.lock().unwrap();
        let line = format!("{notif}\n");
        guard
            .stdin
            .write_all(line.as_bytes())
            .and_then(|()| guard.stdin.flush())
            .map_err(|e| format!("MCP stdio notify error: {e}"))?;
    }
    Ok(())
}

fn push_notif_to_sinks(
    server: &str,
    val: &Value,
    notifs: &Arc<Mutex<Vec<McpServerNotification>>>,
    tx: &broadcast::Sender<McpServerNotification>,
) {
    if let Some(method) = val.get("method").and_then(Value::as_str)
        && val.get("id").is_none()
    {
        let notif = McpServerNotification {
            server: server.to_owned(),
            method: method.to_owned(),
            params: val.get("params").cloned().unwrap_or(Value::Null),
        };
        notifs.lock().unwrap().push(notif.clone());
        let _ = tx.send(notif);
    }
}

fn rpc_roundtrip_sync(
    server: &str,
    conn: &ServerConn,
    req: &Value,
    notifs: &Arc<Mutex<Vec<McpServerNotification>>>,
    tx: &broadcast::Sender<McpServerNotification>,
) -> Result<Value, String> {
    match conn {
        ServerConn::Stdio(lock) => {
            let mut guard = lock.lock().unwrap();
            let line = format!("{req}\n");
            guard
                .stdin
                .write_all(line.as_bytes())
                .and_then(|()| guard.stdin.flush())
                .map_err(|e| format!("MCP stdio write error: {e}"))?;

            let req_id = req.get("id");
            for _ in 0..64 {
                let mut resp_line = String::new();
                let n = guard
                    .stdout
                    .read_line(&mut resp_line)
                    .map_err(|e| format!("MCP stdio read error: {e}"))?;
                if n == 0 {
                    return Err("MCP stdio server closed pipe unexpectedly".into());
                }
                let trimmed = resp_line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                if val.get("method").is_some() && val.get("id").is_none() {
                    push_notif_to_sinks(server, &val, notifs, tx);
                    continue;
                }
                if req_id.is_some() && val.get("id") != req_id {
                    continue;
                }
                return unwrap_jsonrpc_result(&val);
            }
            Err("MCP stdio server did not return matching JSON-RPC response".into())
        }
        ServerConn::Http {
            url,
            headers,
            session_id,
            ..
        } => {
            let server_owned = server.to_owned();
            let url = url.clone();
            let headers = headers.clone();
            let sid = session_id.lock().unwrap().clone();
            let req = req.clone();
            let notifs = notifs.clone();
            let tx = tx.clone();
            let (val, new_sid) = std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| format!("MCP HTTP runtime error: {e}"))?;
                rt.block_on(rpc_http_async(
                    &server_owned,
                    &url,
                    &headers,
                    sid.as_deref(),
                    &req,
                    Some(&notifs),
                    Some(&tx),
                ))
            })
            .join()
            .map_err(|_| "MCP HTTP worker panicked".to_owned())??;
            if let Some(s) = new_sid {
                *session_id.lock().unwrap() = Some(s);
            }
            Ok(val)
        }
    }
}

fn unwrap_jsonrpc_result(val: &Value) -> Result<Value, String> {
    if let Some(err) = val.get("error") {
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Unknown MCP error");
        return Err(format!("MCP JSON-RPC error: {msg}"));
    }
    Ok(val.get("result").cloned().unwrap_or(Value::Null))
}

trait McpAsyncRw: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> McpAsyncRw for T {}

#[allow(deprecated)]
async fn open_http_stream(url: &str) -> Result<(String, u16, String, Box<dyn McpAsyncRw>), String> {
    let uri: Uri = url
        .trim()
        .parse()
        .map_err(|e| format!("Invalid MCP HTTP URL {url:?}: {e}"))?;
    let is_tls = match uri.scheme_str() {
        Some("https") => true,
        Some("http") => false,
        other => return Err(format!("Unsupported MCP URL scheme: {other:?}")),
    };
    let host = uri
        .host()
        .ok_or_else(|| "MCP URL missing host".to_owned())?
        .to_owned();
    let port = uri.port_u16().unwrap_or(if is_tls { 443 } else { 80 });
    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/")
        .to_owned();

    let tcp = TcpStream::connect((host.as_str(), port))
        .await
        .map_err(|e| format!("MCP HTTP connect error: {e}"))?;

    let stream: Box<dyn McpAsyncRw> = if is_tls {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let cfg =
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|e| e.to_string())?
                .with_root_certificates(roots)
                .with_no_client_auth();
        let connector = TlsConnector::from(Arc::new(cfg));
        let server_name =
            ServerName::try_from(host.clone()).map_err(|_| format!("Invalid TLS host {host}"))?;
        let tls = connector
            .connect(server_name, tcp)
            .await
            .map_err(|e| format!("MCP TLS error: {e}"))?;
        Box::new(tls)
    } else {
        Box::new(tcp)
    };
    Ok((host, port, path_and_query, stream))
}

async fn rpc_http_async(
    server: &str,
    url: &str,
    headers: &BTreeMap<String, String>,
    session_id: Option<&str>,
    req: &Value,
    notifs: Option<&Arc<Mutex<Vec<McpServerNotification>>>>,
    notif_tx: Option<&broadcast::Sender<McpServerNotification>>,
) -> Result<(Value, Option<String>), String> {
    let (host, port, path_and_query, mut stream) = open_http_stream(url).await?;
    let body = serde_json::to_string(req).map_err(|e| e.to_string())?;

    let mut raw_req = format!(
        "POST {path_and_query} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    if let Some(sid) = session_id {
        raw_req.push_str(&format!("Mcp-Session-Id: {sid}\r\n"));
    }
    for (k, v) in headers {
        let ck: String = k.chars().filter(|&c| c != '\r' && c != '\n').collect();
        let cv: String = v.chars().filter(|&c| c != '\r' && c != '\n').collect();
        if !ck.trim().is_empty() {
            raw_req.push_str(&format!("{}: {}\r\n", ck.trim(), cv.trim()));
        }
    }
    raw_req.push_str("\r\n");
    raw_req.push_str(&body);
    stream
        .write_all(raw_req.as_bytes())
        .await
        .map_err(|e| format!("MCP HTTP write error: {e}"))?;

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    let _ = reader
        .read_line(&mut status_line)
        .await
        .map_err(|e| format!("MCP HTTP status read error: {e}"))?;
    let status_code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    let mut chunked = false;
    let mut content_len: Option<usize> = None;
    let mut new_session_id = None;
    loop {
        let mut hline = String::new();
        let n = reader
            .read_line(&mut hline)
            .await
            .map_err(|e| format!("MCP HTTP header read error: {e}"))?;
        if n == 0 || hline == "\r\n" || hline == "\n" {
            break;
        }
        if let Some((k, v)) = hline.split_once(':') {
            if k.trim().eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            } else if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().ok();
            } else if k.trim().eq_ignore_ascii_case("mcp-session-id") {
                let s = v.trim();
                if !s.is_empty() {
                    new_session_id = Some(s.to_owned());
                }
            }
        }
    }

    let mut resp_bytes = Vec::new();
    if chunked {
        loop {
            let mut size_line = String::new();
            if reader.read_line(&mut size_line).await.unwrap_or(0) == 0 {
                break;
            }
            let hex_part = size_line.split(';').next().unwrap_or("").trim();
            let Ok(sz) = usize::from_str_radix(hex_part, 16) else {
                break;
            };
            if sz == 0 {
                break;
            }
            let mut buf = vec![0u8; sz];
            reader
                .read_exact(&mut buf)
                .await
                .map_err(|e| format!("MCP chunk read error: {e}"))?;
            resp_bytes.extend_from_slice(&buf);
            let mut crlf = [0u8; 2];
            let _ = reader.read_exact(&mut crlf).await;
        }
    } else if let Some(len) = content_len {
        resp_bytes.resize(len, 0);
        reader
            .read_exact(&mut resp_bytes)
            .await
            .map_err(|e| format!("MCP body read error: {e}"))?;
    } else {
        reader
            .read_to_end(&mut resp_bytes)
            .await
            .map_err(|e| format!("MCP body read error: {e}"))?;
    }

    let text = String::from_utf8_lossy(&resp_bytes);
    if !(200..300).contains(&status_code) {
        return Err(format!("MCP HTTP {status_code}: {}", text.trim()));
    }

    if text.trim_start().starts_with('{') {
        let parsed: Value = serde_json::from_str(text.trim())
            .map_err(|e| format!("Invalid MCP JSON response: {e}"))?;
        return Ok((unwrap_jsonrpc_result(&parsed)?, new_session_id));
    }

    let req_id = req.get("id");
    let mut matched: Option<Value> = None;
    for data in text
        .lines()
        .filter_map(|l| l.trim().strip_prefix("data:"))
        .map(str::trim)
        .filter(|s| s.starts_with('{'))
    {
        if let Ok(val) = serde_json::from_str::<Value>(data) {
            if val.get("method").is_some() && val.get("id").is_none() {
                if let (Some(ns), Some(tx)) = (notifs, notif_tx) {
                    push_notif_to_sinks(server, &val, ns, tx);
                }
            } else if req_id.is_none() || val.get("id") == req_id {
                matched = Some(val);
            }
        }
    }
    let parsed = matched.ok_or_else(|| "Missing JSON-RPC response in MCP SSE stream".to_owned())?;
    Ok((unwrap_jsonrpc_result(&parsed)?, new_session_id))
}

async fn run_http_sse_push_loop(
    server: &str,
    url: &str,
    headers: &BTreeMap<String, String>,
    notifs: &Arc<Mutex<Vec<McpServerNotification>>>,
    notif_tx: &broadcast::Sender<McpServerNotification>,
    cancel: &CancellationToken,
) -> Result<(), String> {
    let (host, port, path_and_query, mut stream) = open_http_stream(url).await?;
    let mut raw_req = format!(
        "GET {path_and_query} HTTP/1.1\r\nHost: {host}:{port}\r\nAccept: text/event-stream\r\nCache-Control: no-cache\r\n"
    );
    for (k, v) in headers {
        let ck: String = k.chars().filter(|&c| c != '\r' && c != '\n').collect();
        let cv: String = v.chars().filter(|&c| c != '\r' && c != '\n').collect();
        if !ck.trim().is_empty() {
            raw_req.push_str(&format!("{}: {}\r\n", ck.trim(), cv.trim()));
        }
    }
    raw_req.push_str("\r\n");
    stream
        .write_all(raw_req.as_bytes())
        .await
        .map_err(|e| e.to_string())?;

    let mut reader = BufReader::new(stream);
    let mut status = String::new();
    if reader.read_line(&mut status).await.unwrap_or(0) == 0 {
        return Ok(());
    }
    let mut chunked = false;
    loop {
        let mut hline = String::new();
        let n = reader.read_line(&mut hline).await.unwrap_or(0);
        if n == 0 || hline == "\r\n" || hline == "\n" {
            break;
        }
        if let Some((k, v)) = hline.split_once(':')
            && k.trim().eq_ignore_ascii_case("transfer-encoding")
            && v.to_ascii_lowercase().contains("chunked")
        {
            chunked = true;
        }
    }

    let handle_sse_line = |line: &str| {
        if let Some(data) = line.trim().strip_prefix("data:").map(str::trim)
            && data.starts_with('{')
            && let Ok(val) = serde_json::from_str::<Value>(data)
        {
            push_notif_to_sinks(server, &val, notifs, notif_tx);
        }
    };

    if chunked {
        let mut buf_str = String::new();
        loop {
            let mut size_line = String::new();
            let read = tokio::select! {
                biased;
                _ = cancel.cancelled() => break,
                r = reader.read_line(&mut size_line) => r.unwrap_or(0),
            };
            if read == 0 {
                break;
            }
            let hex_part = size_line.split(';').next().unwrap_or("").trim();
            let Ok(sz) = usize::from_str_radix(hex_part, 16) else {
                break;
            };
            if sz == 0 {
                break;
            }
            let mut chunk = vec![0u8; sz];
            if reader.read_exact(&mut chunk).await.is_err() {
                break;
            }
            let mut crlf = [0u8; 2];
            let _ = reader.read_exact(&mut crlf).await;
            buf_str.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(pos) = buf_str.find('\n') {
                let line = buf_str[..pos].to_owned();
                buf_str.drain(..=pos);
                handle_sse_line(&line);
            }
        }
    } else {
        loop {
            let mut line = String::new();
            let read = tokio::select! {
                biased;
                _ = cancel.cancelled() => break,
                r = reader.read_line(&mut line) => r.unwrap_or(0),
            };
            if read == 0 {
                break;
            }
            handle_sse_line(&line);
        }
    }
    Ok(())
}
