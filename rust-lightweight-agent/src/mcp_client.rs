//! MCP (Model Context Protocol) JSON-RPC 2.0 client supporting stdio & Streamable HTTP/SSE transports.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::broadcast;
use tokio_tungstenite::tungstenite::http::Uri;
use tokio_util::sync::CancellationToken;

use crate::agent::types::{AgentToolResult, Block};
use crate::mcp_stdio::{ClientCtx, StdioRpc};
use crate::tools::shell::is_secret_env_name;
use crate::tools::truncate::{Keep, truncate_output};

pub use crate::skills::manifest::{
    MAX_REMOTE_RESOURCE_BYTES, RemoteResourceEntry, RemoteResourceKey, RemoteSkillCache,
    parse_remote_skill_manifest, remote_skill_namespace, validate_remote_manifest,
    validate_remote_resource_path, verify_resource,
};

const DEFAULT_CONNECT_TIMEOUT_MS: u64 = 30_000;
const DEFAULT_REQUEST_TIMEOUT_MS: u64 = 60_000;
const PROTOCOL_VERSION: &str = "2025-11-25";
const SUPPORTED_PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_LIST_PAGES: usize = 1000;
const MAX_SKILL_LIST_PAGES: usize = 100;
const MAX_SKILL_DESC_LEN: usize = 1024;
const MAX_SKILL_RESOURCES: usize = 256;
const MAX_SKILL_LIST_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const MAX_SKILL_GET_RESPONSE_BYTES: usize = 512 * 1024;
const MAX_TOOL_NAME: usize = 64;

/// Validated SEP-2640 remote MCP skill metadata discovered from a trusted server.
/// Never carries file bytes; resources are fetched lazily only after digest verification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSkillInfo {
    pub server: String,
    pub name: String,
    pub namespace: String,
    pub description: String,
    pub uri: String,
    pub version: String,
    pub manifest: RemoteResourceEntry,
    pub resources: Vec<RemoteResourceEntry>,
}

impl RemoteSkillInfo {
    /// Projects remote skill metadata into a `Skill` entry with `source = "remote:<server>"`.
    /// Does not grant permissions or touch the local filesystem.
    pub fn to_skill(&self) -> Result<crate::agent::skills::Skill, String> {
        let ns = remote_skill_namespace(&self.server, &self.name)?;
        let mut metadata = BTreeMap::new();
        metadata.insert("remoteServer".to_owned(), self.server.clone());
        metadata.insert("remoteSkill".to_owned(), self.name.clone());
        metadata.insert("remoteUri".to_owned(), self.uri.clone());
        metadata.insert("remoteVersion".to_owned(), self.version.clone());
        metadata.insert("remoteDigest".to_owned(), self.manifest.sha256.clone());
        metadata.insert("remoteSize".to_owned(), self.manifest.size.to_string());
        Ok(crate::agent::skills::Skill {
            name: ns,
            description: self.description.clone(),
            file_path: PathBuf::from("SKILL.md"),
            base_dir: PathBuf::new(),
            source: format!("remote:{}", self.server),
            disable_model_invocation: false,
            license: None,
            compatibility: None,
            metadata,
            allowed_tools: Vec::new(),
            model: None,
        })
    }
}

/// Filters `servers` to only those permitted by `check_remote_allowed`.
/// Untrusted or denied servers are excluded before any MCP request is sent.
pub fn filter_trusted_skill_servers<'a>(
    servers: &'a [String],
    mcp_enabled: bool,
    restricted: bool,
    trusted_servers: &[String],
) -> Vec<&'a str> {
    servers
        .iter()
        .map(String::as_str)
        .filter(|server| {
            crate::skills::runtime::check_remote_allowed(
                mcp_enabled,
                restricted,
                server,
                trusted_servers,
            )
            .is_ok()
        })
        .collect()
}

/// Parses and validates a single SEP-2640 remote skill JSON entry.
/// - Binds `server` strictly from the authenticated connection key (ignores payload `"server"`).
/// - Ignores any server-supplied `"approved"` / `"trusted"` field; sets `approved = local_approved`.
/// - Rejects `"dynamic"` resources, missing `SKILL.md` manifest, malformed URIs, invalid digests,
///   traversal paths, duplicate resources, and oversized entries.
pub fn parse_remote_skill_object(
    server: &str,
    raw: &Value,
    max_bytes: u64,
    local_approved: bool,
) -> Result<RemoteSkillInfo, String> {
    let server = crate::skills::manifest::validate_remote_ident("remote server", server)?;
    let obj = raw
        .as_object()
        .ok_or_else(|| "Remote skill entry must be a JSON object".to_owned())?;
    let skill_uri = obj
        .get("uri")
        .and_then(Value::as_str)
        .ok_or_else(|| "Remote skill entry is missing 'uri'".to_owned())?;
    crate::skills::manifest::validate_remote_skill_uri(skill_uri)?;
    let base_uri = skill_uri
        .strip_suffix("/SKILL.md")
        .ok_or_else(|| "Remote skill URI must end with '/SKILL.md'".to_owned())?;
    let base_prefix = format!("{base_uri}/");

    let fm = obj
        .get("frontmatter")
        .and_then(Value::as_object)
        .ok_or_else(|| "Remote skill entry is missing 'frontmatter' object".to_owned())?;
    let skill_name = fm
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "Remote skill frontmatter is missing 'name'".to_owned())?;
    let skill_name = crate::skills::manifest::validate_remote_ident("remote skill", skill_name)?;
    let description = fm
        .get("description")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .ok_or_else(|| "Remote skill frontmatter is missing non-empty 'description'".to_owned())?;
    if description.len() > MAX_SKILL_DESC_LEN {
        return Err(format!(
            "Remote skill description exceeds maximum length ({MAX_SKILL_DESC_LEN})"
        ));
    }

    let raw_resources = obj
        .get("resources")
        .ok_or_else(|| "Remote skill entry is missing 'resources'".to_owned())?;
    if raw_resources.as_str() == Some("dynamic") {
        return Err(format!(
            "Remote skill {server}/{skill_name} uses unsupported 'dynamic' resources"
        ));
    }
    let res_arr = raw_resources
        .as_array()
        .ok_or_else(|| "Remote skill 'resources' must be an array".to_owned())?;
    if res_arr.is_empty() {
        return Err("Remote skill 'resources' must list at least SKILL.md".into());
    }
    if res_arr.len() > MAX_SKILL_RESOURCES {
        return Err(format!(
            "Remote skill 'resources' exceeds limit ({MAX_SKILL_RESOURCES})"
        ));
    }

    let mut seen_uris = HashSet::new();
    let mut parsed_items: Vec<(String, String, u64, String, Option<String>)> =
        Vec::with_capacity(res_arr.len());
    let mut manifest_sha: Option<String> = None;
    for item in res_arr {
        let robj = item
            .as_object()
            .ok_or_else(|| "Remote skill resource item must be an object".to_owned())?;
        let ruri = robj
            .get("uri")
            .and_then(Value::as_str)
            .ok_or_else(|| "Remote skill resource is missing 'uri'".to_owned())?;
        crate::skills::manifest::validate_remote_skill_uri(ruri)?;
        let rel = ruri
            .strip_prefix(&base_prefix)
            .ok_or_else(|| "Remote skill resource URI escapes skill root".to_owned())?;
        let rel = validate_remote_resource_path(rel)?;
        if !seen_uris.insert(ruri.to_owned()) {
            return Err(format!("Duplicate remote skill resource URI {ruri:?}"));
        }
        let digest_raw = robj
            .get("digest")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("Remote skill resource {rel:?} is missing 'digest'"))?;
        let sha256 = crate::skills::manifest::parse_remote_skill_digest(digest_raw)?;
        let size = match robj.get("size") {
            None | Some(Value::Null) => 0u64,
            Some(v) => v
                .as_u64()
                .ok_or_else(|| format!("Invalid 'size' for remote skill resource {rel:?}"))?,
        };
        if size > max_bytes {
            return Err(format!(
                "Remote skill resource {server}/{skill_name}/{rel} exceeds size limit ({size} > {max_bytes} bytes)"
            ));
        }
        let mime_type = robj
            .get("mimeType")
            .or_else(|| robj.get("mime_type"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        if rel == "SKILL.md" && ruri == skill_uri {
            manifest_sha = Some(sha256.clone());
        }
        parsed_items.push((rel, ruri.to_owned(), size, sha256, mime_type));
    }

    let manifest_sha = manifest_sha
        .ok_or_else(|| "Remote skill is missing a listed SKILL.md manifest resource".to_owned())?;
    let version = format!("sha256:{}", &manifest_sha[..16]);

    // Explicitly ignore any server-supplied `approved` or `trusted` fields.
    let mut resources = Vec::with_capacity(parsed_items.len());
    for (resource, uri, size, sha256, mime_type) in parsed_items {
        resources.push(RemoteResourceEntry {
            server: server.clone(),
            skill: skill_name.clone(),
            resource,
            uri,
            version: version.clone(),
            size,
            sha256,
            approved: local_approved,
            mime_type,
        });
    }
    validate_remote_manifest(&resources, max_bytes)?;
    let manifest = resources
        .iter()
        .find(|e| e.resource == "SKILL.md" && e.uri == skill_uri)
        .cloned()
        .ok_or_else(|| "Remote skill is missing a listed SKILL.md manifest resource".to_owned())?;
    let namespace = remote_skill_namespace(&server, &skill_name)?;

    Ok(RemoteSkillInfo {
        server,
        name: skill_name,
        namespace,
        description: description.to_owned(),
        uri: skill_uri.to_owned(),
        version,
        manifest,
        resources,
    })
}

fn default_true() -> bool {
    true
}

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
    /// Milliseconds. Connect timeout `timeout.unwrap_or(30_000)`, request timeout `timeout.unwrap_or(60_000)`.
    #[serde(default)]
    pub timeout: Option<u64>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Stdio only; relative paths resolve against the workspace.
    #[serde(default)]
    pub cwd: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerStatus {
    pub name: String,
    pub transport: String,
    pub target: String,
    pub connected: bool,
    /// `connected` | `failed` | `disabled`.
    pub status: String,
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
    #[serde(default)]
    timeout: Option<u64>,
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default)]
    cwd: Option<PathBuf>,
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
            timeout: entry.timeout,
            enabled: entry.enabled,
            cwd: entry.cwd,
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

enum ServerConn {
    Stdio {
        rpc: Box<StdioRpc>,
        timeout: Duration,
        tools_changed: Arc<AtomicBool>,
    },
    Http {
        timeout: Duration,
        url: String,
        headers: BTreeMap<String, String>,
        session_id: Mutex<Option<String>>,
        /// Negotiated by `initialize`; sent as `MCP-Protocol-Version` on later requests.
        protocol_version: Mutex<Option<String>>,
        sse_url: Option<String>,
        enable_sse_push: bool,
        tools_changed: Arc<AtomicBool>,
        /// Workspace root answered to server `roots/list` requests.
        root_uri: String,
    },
}

impl ServerConn {
    fn tools_changed(&self) -> &Arc<AtomicBool> {
        match self {
            ServerConn::Stdio { tools_changed, .. } | ServerConn::Http { tools_changed, .. } => {
                tools_changed
            }
        }
    }
}

/// How to respawn a stdio server: the expanded config, as first connected.
struct Respawn {
    cfg: McpServerConfig,
    cwd: PathBuf,
    passthrough: Vec<String>,
}

/// Crashed stdio servers are restarted at most this often per manager lifetime.
const MAX_STDIO_RESTARTS: u32 = 3;

/// A server's current connection; a crashed stdio one is swapped for a fresh process.
struct Slot {
    conn: RwLock<Arc<ServerConn>>,
    respawn: Option<Respawn>,
    restarts: AtomicU32,
    /// Bumped on every disconnect / reconnect so lazy remote skill caches invalidate immediately.
    generation: AtomicU64,
    /// Set when an HTTP transport call disconnects mid-flight; next call reconnects once.
    failed: AtomicBool,
    /// Whether the server advertised `capabilities.skills` during `initialize`.
    has_skills: bool,
    /// Serializes restarts and reconnects so concurrent callers never spawn two processes or handshakes.
    restart_lock: tokio::sync::Mutex<()>,
}

impl Slot {
    fn current(&self) -> Arc<ServerConn> {
        self.conn.read().unwrap().clone()
    }

    fn is_dead(conn: &ServerConn) -> bool {
        matches!(conn, ServerConn::Stdio { rpc, .. } if rpc.is_closed())
    }

    fn can_restart(&self) -> bool {
        self.respawn.is_some() && self.restarts.load(Ordering::SeqCst) < MAX_STDIO_RESTARTS
    }
}

struct Loaded {
    conn: Arc<ServerConn>,
    respawn: Option<Respawn>,
    tools: Vec<McpToolInfo>,
    resources: Vec<McpResourceInfo>,
    resource_templates: Vec<McpResourceTemplateInfo>,
    prompts: Vec<McpPromptInfo>,
    instructions: Option<String>,
    has_skills: bool,
    diagnostics: Vec<String>,
}

pub struct McpManager {
    servers: HashMap<String, Slot>,
    server_statuses: Vec<McpServerStatus>,
    /// Behind locks: `refresh_changed_tools` updates them through a shared `Arc<McpManager>`.
    tools: RwLock<Vec<McpToolInfo>>,
    resources: Vec<McpResourceInfo>,
    resource_templates: Vec<McpResourceTemplateInfo>,
    prompts: Vec<McpPromptInfo>,
    instructions: Vec<(String, String)>,
    diagnostics: RwLock<Vec<String>>,
    /// Per server `(defer_tools, active_tools)`, needed to classify tools on refresh.
    tool_cfg: HashMap<String, (bool, Vec<String>)>,
    /// Host-enforced policy controlling remote MCP skill discovery and access.
    remote_skill_policy: RwLock<crate::skills::runtime::RemoteSkillPolicy>,
    /// Validated remote skill metadata discovered from trusted servers (no file bytes).
    remote_skills: RwLock<Vec<RemoteSkillInfo>>,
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
            tools: RwLock::new(Vec::new()),
            resources: Vec::new(),
            resource_templates: Vec::new(),
            prompts: Vec::new(),
            instructions: Vec::new(),
            diagnostics: RwLock::new(Vec::new()),
            tool_cfg: HashMap::new(),
            remote_skill_policy: RwLock::new(crate::skills::runtime::RemoteSkillPolicy::disabled()),
            remote_skills: RwLock::new(Vec::new()),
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
            .field("tools", &self.tools.read().unwrap().len())
            .field("resources", &self.resources.len())
            .field("prompts", &self.prompts.len())
            .finish()
    }
}

/// Expands `${NAME}` and `${NAME:-default}` (NAME = `[A-Za-z_][A-Za-z0-9_]*`) in `s`.
/// The default is literal text up to the first `}`; neither it nor an expanded value is
/// expanded again. A set-but-empty variable counts as set. Anything else stays literal.
/// `lookup` returns `Ok(None)` for unset; its `Err` is passed through unchanged.
pub fn expand_env_refs(
    s: &str,
    lookup: &dyn Fn(&str) -> Result<Option<String>, String>,
) -> Result<String, String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("${") {
        out.push_str(&rest[..i]);
        let body = &rest[i + 2..];
        let name_len = body
            .bytes()
            .enumerate()
            .take_while(|(j, b)| {
                b.is_ascii_alphabetic() || *b == b'_' || (*j > 0 && b.is_ascii_digit())
            })
            .count();
        let (name, after) = body.split_at(name_len);
        // (default, bytes consumed after the name) for a well-formed ref.
        let form = if name.is_empty() {
            None
        } else if after.starts_with('}') {
            Some((None, 1))
        } else if let Some(d) = after.strip_prefix(":-") {
            d.find('}').map(|e| (Some(&d[..e]), 2 + e + 1))
        } else {
            None
        };
        let Some((default, used)) = form else {
            out.push_str("${");
            rest = body;
            continue;
        };
        match (lookup(name)?, default) {
            (Some(v), _) => out.push_str(&v),
            (None, Some(d)) => out.push_str(d),
            (None, None) => return Err(format!("environment variable {name} is not set")),
        }
        rest = &after[used..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Replaces every expanded variable value in `text` with its `${NAME}` reference, longest
/// value first, in both plain and Debug-escaped form: an error may echo only the value
/// (not the whole config string it sat in), or print it through `{:?}`.
fn redact_expanded(mut text: String, mut seen: Vec<(String, String)>) -> String {
    seen.sort_by_key(|(v, _)| std::cmp::Reverse(v.len()));
    for (value, reference) in &seen {
        text = text.replace(value.as_str(), reference);
        let dbg = format!("{value:?}");
        let escaped = &dbg[1..dbg.len() - 1];
        if escaped != value {
            text = text.replace(escaped, reference);
        }
    }
    text
}

impl McpManager {
    pub async fn connect(
        cwd: &Path,
        configs: &[McpServerConfig],
        initial_diags: Vec<String>,
        passthrough: &[String],
    ) -> Self {
        let mut mgr = Self {
            diagnostics: RwLock::new(initial_diags),
            ..Self::default()
        };

        // Every enabled server connects in parallel; disabled ones are never touched.
        let results = futures_util::future::join_all(configs.iter().map(|cfg| {
            let mgr = &mgr;
            async move {
                if !cfg.enabled {
                    return None;
                }
                // connect_one enforces the connect timeout itself (and reads stderr on
                // failure); this outer bound is only a backstop, one second later.
                let limit =
                    Duration::from_millis(cfg.timeout.unwrap_or(DEFAULT_CONNECT_TIMEOUT_MS));
                let backstop = limit + Duration::from_secs(1);
                Some(
                    match tokio::time::timeout(backstop, mgr.connect_one(cwd, cfg, passthrough))
                        .await
                    {
                        Ok(r) => r,
                        Err(_) => Err(format!(
                            "MCP server {:?} timed out after {} ms while connecting",
                            cfg.name,
                            limit.as_millis()
                        )),
                    },
                )
            }
        }))
        .await;

        let mut seen_names: HashSet<String> = HashSet::new();
        for (cfg, result) in configs.iter().zip(results) {
            mgr.register(cfg, result, &mut seen_names);
        }

        mgr
    }

    /// Test constructor: one stdio server over caller-supplied streams.
    pub async fn connect_io<R, W>(name: &str, reader: R, writer: W, cwd: &Path) -> McpManager
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let cfg = McpServerConfig {
            name: name.to_owned(),
            transport: McpTransportConfig::Stdio {
                command: "<io>".into(),
                args: Vec::new(),
                env: BTreeMap::new(),
            },
            instructions: None,
            defer_tools: false,
            active_tools: Vec::new(),
            sse_url: None,
            enable_sse_push: false,
            timeout: None,
            enabled: true,
            cwd: None,
        };
        let mut mgr = Self::default();
        let tools_changed = Arc::new(AtomicBool::new(false));
        let ctx = ClientCtx {
            server: name.to_owned(),
            root_uri: file_uri(cwd),
            notif_tx: broadcast::channel(128).0,
            tools_changed: tools_changed.clone(),
        };
        let conn = Arc::new(ServerConn::Stdio {
            rpc: Box::new(StdioRpc::from_io(reader, writer, ctx)),
            timeout: Duration::from_millis(DEFAULT_REQUEST_TIMEOUT_MS),
            tools_changed,
        });
        let result = mgr.handshake(&cfg, conn).await;
        mgr.register(&cfg, Some(result), &mut HashSet::new());
        mgr
    }

    /// Fold one server's connect result into the manager (status, tools, resources, ...).
    fn register(
        &mut self,
        cfg: &McpServerConfig,
        result: Option<Result<Loaded, String>>,
        seen_names: &mut HashSet<String>,
    ) {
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
        let mut status = McpServerStatus {
            name: cfg.name.clone(),
            transport,
            target,
            connected: false,
            status: "disabled".into(),
            error: None,
            tools: Vec::new(),
            remote_tools: Vec::new(),
            resources_count: 0,
            prompts_count: 0,
            instructions: None,
        };
        match result {
            None => {}
            Some(Ok(mut l)) => {
                let mut diags = Vec::new();
                l.tools = dedupe_tools(l.tools, seen_names, &mut diags);
                diags.extend(l.diagnostics);
                self.diagnostics.get_mut().unwrap().extend(diags);
                status.connected = true;
                status.status = "connected".into();
                status.tools = l.tools.iter().map(|t| t.qualified_name.clone()).collect();
                status.remote_tools = l.tools.iter().map(|t| t.remote_name.clone()).collect();
                status.resources_count = l.resources.len();
                status.prompts_count = l.prompts.len();
                status.instructions = l.instructions.clone();
                if let Some(i) = l.instructions {
                    self.instructions.push((cfg.name.clone(), i));
                }
                self.tools.get_mut().unwrap().extend(l.tools);
                self.resources.extend(l.resources);
                self.resource_templates.extend(l.resource_templates);
                self.prompts.extend(l.prompts);
                self.tool_cfg.insert(
                    cfg.name.clone(),
                    (cfg.defer_tools, cfg.active_tools.clone()),
                );
                self.servers.insert(
                    cfg.name.clone(),
                    Slot {
                        conn: RwLock::new(l.conn),
                        respawn: l.respawn,
                        restarts: AtomicU32::new(0),
                        generation: AtomicU64::new(0),
                        failed: AtomicBool::new(false),
                        has_skills: l.has_skills,
                        restart_lock: Default::default(),
                    },
                );
            }
            Some(Err(err)) => {
                self.diagnostics.get_mut().unwrap().push(format!(
                    "MCP server {:?} failed to connect: {err}",
                    cfg.name
                ));
                status.status = "failed".into();
                status.error = Some(err);
            }
        }
        self.server_statuses.push(status);
    }

    /// Mark every connected server dirty and re-list its tools immediately.
    pub async fn force_refresh_tools(&self, cancel: &CancellationToken) -> bool {
        for slot in self.servers.values() {
            slot.current().tools_changed().store(true, Ordering::SeqCst);
        }
        self.refresh_changed_tools(cancel).await
    }

    /// Re-list tools for a single target server and fail closed on any error
    /// (transport, HTTP status, parse, or cancellation) without trusting stale cache.
    pub async fn refresh_server_tools_strict(
        &self,
        server: &str,
        cancel: &CancellationToken,
    ) -> Result<(), String> {
        let Some(slot) = self.servers.get(server) else {
            return Err(format!("MCP server {server:?} is not connected"));
        };
        slot.current()
            .tools_changed()
            .store(false, Ordering::SeqCst);
        let raw = tokio::select! {
            biased;
            _ = cancel.cancelled() => Err("cancelled".to_string()),
            r = async {
                let conn = self.live_conn(server).await?;
                self.list_all_conn(server, &conn, "tools/list", "tools", cancel).await
            } => r,
        };
        let raw = match raw {
            Ok(raw) => raw,
            Err(e) => {
                let conn = slot.current();
                if !Slot::is_dead(&conn) || slot.can_restart() {
                    conn.tools_changed().store(true, Ordering::SeqCst);
                }
                let msg = format!("MCP server {server:?} tools/list refresh failed: {e}");
                let mut diags = self.diagnostics.write().unwrap();
                if !diags.contains(&msg) {
                    diags.push(msg);
                }
                return Err(e);
            }
        };
        let (defer, active) = self
            .tool_cfg
            .get(server)
            .map(|(d, a)| (*d, a.as_slice()))
            .unwrap_or((false, &[]));
        let fresh = parse_tools(server, defer, active, &raw);
        let mut tools = self.tools.write().unwrap();
        let mut seen: HashSet<String> = tools
            .iter()
            .filter(|t| t.server != server)
            .map(|t| t.qualified_name.clone())
            .collect();
        let mut diags = Vec::new();
        let fresh = dedupe_tools(fresh, &mut seen, &mut diags);
        tools.retain(|t| t.server != server);
        tools.extend(fresh);
        drop(tools);
        let mut all = self.diagnostics.write().unwrap();
        for d in diags {
            if !all.contains(&d) {
                all.push(d);
            }
        }
        Ok(())
    }

    /// Re-list servers that sent tools/list_changed.
    /// Returns `true` when any server's tool list differs afterwards.
    /// Flagged servers are re-listed concurrently; `cancel` aborts them, and a failed
    /// refresh re-arms the flag (stale list kept) so the next turn retries.
    pub async fn refresh_changed_tools(&self, cancel: &CancellationToken) -> bool {
        let flagged = self
            .servers
            .iter()
            .filter(|(_, slot)| slot.current().tools_changed().swap(false, Ordering::SeqCst));
        let results = futures_util::future::join_all(flagged.map(|(server, slot)| async move {
            let r = tokio::select! {
                biased;
                _ = cancel.cancelled() => Err("cancelled".to_string()),
                r = async {
                    let conn = self.live_conn(server).await?;
                    self.list_all_conn(server, &conn, "tools/list", "tools", cancel).await
                } => r,
            };
            (server, slot, r)
        }))
        .await;
        let mut changed = false;
        for (server, slot, raw) in results {
            let raw = match raw {
                Ok(raw) => raw,
                Err(e) => {
                    // A dead stdio server that cannot be restarted never answers: do not re-arm,
                    // do not repeat the diagnostic.
                    let conn = slot.current();
                    if !Slot::is_dead(&conn) || slot.can_restart() {
                        conn.tools_changed().store(true, Ordering::SeqCst);
                    }
                    let msg = format!("MCP server {server:?} tools/list refresh failed: {e}");
                    let mut diags = self.diagnostics.write().unwrap();
                    // Re-armed live servers fail identically every turn: record identical text once.
                    if !diags.contains(&msg) {
                        diags.push(msg);
                    }
                    continue;
                }
            };
            let (defer, active) = self
                .tool_cfg
                .get(server)
                .map(|(d, a)| (*d, a.as_slice()))
                .unwrap_or((false, &[]));
            let fresh = parse_tools(server, defer, active, &raw);
            let mut tools = self.tools.write().unwrap();
            // Other servers' names stay reserved; this server's old entries are replaced.
            let mut seen: HashSet<String> = tools
                .iter()
                .filter(|t| &t.server != server)
                .map(|t| t.qualified_name.clone())
                .collect();
            let mut diags = Vec::new();
            let fresh = dedupe_tools(fresh, &mut seen, &mut diags);
            let old: Vec<&McpToolInfo> = tools.iter().filter(|t| &t.server == server).collect();
            if old.len() != fresh.len() || old.iter().zip(&fresh).any(|(o, n)| *o != n) {
                changed = true;
            }
            tools.retain(|t| &t.server != server);
            tools.extend(fresh);
            drop(tools);
            let mut all = self.diagnostics.write().unwrap();
            for d in diags {
                if !all.contains(&d) {
                    all.push(d);
                }
            }
        }
        changed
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
        push_capped(&self.notifications, notif.clone());
        let _ = self.notif_tx.send(notif);
    }

    /// Expands `${VAR}` refs (D-36) on a local copy, connects it, and maps any expanded
    /// value in the error text back to its template so a secret is never echoed.
    async fn connect_one(
        &self,
        cwd: &Path,
        cfg: &McpServerConfig,
        passthrough: &[String],
    ) -> Result<Loaded, String> {
        let mut expanded = cfg.clone();
        // Scoped: the RefCell and closures must not live across the await below.
        let (r, seen) = {
            // Every resolved value with the reference it came from, for error redaction.
            let seen: std::cell::RefCell<Vec<(String, String)>> = Default::default();
            let lookup = |k: &str| -> Result<Option<String>, String> {
                // The secret check comes before the read: a denied value is never loaded.
                if is_secret_env_name(k) && !passthrough.iter().any(|p| p.eq_ignore_ascii_case(k)) {
                    return Err(format!(
                        "{k} is a secret-looking variable; pass --shell-env {k} to use it"
                    ));
                }
                let v = std::env::var(k).ok();
                if let Some(v) = v.as_deref().filter(|v| !v.is_empty()) {
                    seen.borrow_mut().push((v.to_owned(), format!("${{{k}}}")));
                }
                Ok(v)
            };
            let ex = |v: &mut String| -> Result<(), String> {
                *v = expand_env_refs(v, &lookup)?;
                Ok(())
            };
            let r = match &mut expanded.transport {
                McpTransportConfig::Stdio { command, args, env } => ex(command)
                    .and_then(|()| args.iter_mut().try_for_each(&ex))
                    .and_then(|()| env.values_mut().try_for_each(&ex)),
                McpTransportConfig::Http { url, headers } => {
                    ex(url).and_then(|()| headers.values_mut().try_for_each(&ex))
                }
            };
            (r, seen.into_inner())
        };
        if let Err(e) = r {
            return Err(format!("MCP server {}: {e}", cfg.name));
        }
        self.connect_expanded(cwd, &expanded, passthrough)
            .await
            .map_err(|e| redact_expanded(e, seen))
    }

    async fn connect_expanded(
        &self,
        cwd: &Path,
        cfg: &McpServerConfig,
        passthrough: &[String],
    ) -> Result<Loaded, String> {
        let request_timeout =
            Duration::from_millis(cfg.timeout.unwrap_or(DEFAULT_REQUEST_TIMEOUT_MS));
        let connect_limit =
            Duration::from_millis(cfg.timeout.unwrap_or(DEFAULT_CONNECT_TIMEOUT_MS));
        let tools_changed = Arc::new(AtomicBool::new(false));
        let conn = match &cfg.transport {
            McpTransportConfig::Stdio { command, args, env } => {
                let (notif_tx, mut rx) = broadcast::channel(128);
                let ctx = ClientCtx {
                    server: cfg.name.clone(),
                    root_uri: file_uri(cwd),
                    notif_tx,
                    tools_changed: tools_changed.clone(),
                };
                let server_cwd = match &cfg.cwd {
                    Some(c)
                        if c.is_absolute()
                            || c.components().any(|p| {
                                matches!(
                                    p,
                                    std::path::Component::ParentDir
                                        | std::path::Component::Prefix(_)
                                        | std::path::Component::RootDir
                                )
                            }) =>
                    {
                        return Err(
                            "MCP server cwd must be a relative path inside the workspace".into(),
                        );
                    }
                    Some(c) => cwd.join(c),
                    None => cwd.to_path_buf(),
                };
                let rpc = StdioRpc::spawn(command, args, env, &server_cwd, passthrough, ctx)?;
                // Forward stdio notifications into the manager's store + broadcast.
                let (store, tx) = (self.notifications.clone(), self.notif_tx.clone());
                tokio::spawn(async move {
                    loop {
                        match rx.recv().await {
                            Ok(n) => {
                                push_capped(&store, n.clone());
                                let _ = tx.send(n);
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => {}
                            Err(_) => break,
                        }
                    }
                });
                Arc::new(ServerConn::Stdio {
                    rpc: Box::new(rpc),
                    timeout: request_timeout,
                    tools_changed,
                })
            }
            McpTransportConfig::Http { url, headers } => Arc::new(ServerConn::Http {
                timeout: request_timeout,
                url: url.clone(),
                headers: headers.clone(),
                session_id: Mutex::new(None),
                protocol_version: Mutex::new(None),
                sse_url: cfg.sse_url.clone(),
                enable_sse_push: cfg.enable_sse_push,
                tools_changed,
                root_uri: file_uri(cwd),
            }),
        };
        // Keep a handle to read the child's stderr after the handshake future is dropped.
        let watch = conn.clone();
        let result = match tokio::time::timeout(connect_limit, self.handshake(cfg, conn)).await {
            Ok(r) => r,
            Err(_) => Err(format!(
                "MCP server {:?} timed out after {} ms while connecting",
                cfg.name,
                connect_limit.as_millis()
            )),
        };
        match result {
            Err(err) => match watch.as_ref() {
                ServerConn::Stdio { rpc, .. } => Err(with_stderr_tail(err, &rpc.stderr_tail())),
                ServerConn::Http { .. } => Err(err),
            },
            Ok(mut l) => {
                if matches!(cfg.transport, McpTransportConfig::Stdio { .. }) {
                    l.respawn = Some(Respawn {
                        cfg: cfg.clone(),
                        cwd: cwd.to_path_buf(),
                        passthrough: passthrough.to_vec(),
                    });
                }
                Ok(l)
            }
        }
    }

    /// initialize + list tools/resources/prompts over an already-built connection.
    async fn handshake(
        &self,
        cfg: &McpServerConfig,
        conn: Arc<ServerConn>,
    ) -> Result<Loaded, String> {
        let mut loaded_resources = Vec::new();
        let mut loaded_templates = Vec::new();
        let mut loaded_prompts = Vec::new();
        let mut instructions = None;

        // 1. initialize
        let init_resp = self
            .conn_call(
                &cfg.name,
                &conn,
                "initialize",
                init_params(),
                &CancellationToken::new(),
            )
            .await?;
        let negotiated = negotiate_version(&init_resp)?;
        let caps = init_resp.get("capabilities");
        let has_resources = caps
            .and_then(|c| c.get("resources"))
            .is_some_and(Value::is_object);
        let has_prompts = caps
            .and_then(|c| c.get("prompts"))
            .is_some_and(Value::is_object);
        let has_skills = caps
            .and_then(|c| c.get("skills"))
            .is_some_and(Value::is_object);
        if let ServerConn::Http {
            protocol_version, ..
        } = conn.as_ref()
        {
            *protocol_version.lock().unwrap() = Some(negotiated);
        }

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
            instructions = Some(instr);
        }

        let _ = self.notify_initialized(&cfg.name, &conn).await;

        // 2. tools/list (paginated)
        let raw_tools = self
            .list_all_conn(
                &cfg.name,
                &conn,
                "tools/list",
                "tools",
                &CancellationToken::new(),
            )
            .await?;
        let loaded_tools = parse_tools(&cfg.name, cfg.defer_tools, &cfg.active_tools, &raw_tools);

        // 3. Best-effort, only when the server advertises the capability (D-38).
        if has_resources
            && let Ok(arr) = self
                .list_all_conn(
                    &cfg.name,
                    &conn,
                    "resources/list",
                    "resources",
                    &CancellationToken::new(),
                )
                .await
        {
            for raw in &arr {
                let Some(uri) = raw.get("uri").and_then(Value::as_str) else {
                    continue;
                };
                let name = raw
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(uri)
                    .to_owned();
                loaded_resources.push(McpResourceInfo {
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

        if has_resources
            && let Ok(arr) = self
                .list_all_conn(
                    &cfg.name,
                    &conn,
                    "resources/templates/list",
                    "resourceTemplates",
                    &CancellationToken::new(),
                )
                .await
        {
            for raw in &arr {
                let Some(uri_template) = raw.get("uriTemplate").and_then(Value::as_str) else {
                    continue;
                };
                let name = raw
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(uri_template)
                    .to_owned();
                loaded_templates.push(McpResourceTemplateInfo {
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

        if has_prompts
            && let Ok(arr) = self
                .list_all_conn(
                    &cfg.name,
                    &conn,
                    "prompts/list",
                    "prompts",
                    &CancellationToken::new(),
                )
                .await
        {
            for raw in &arr {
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
                loaded_prompts.push(McpPromptInfo {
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

        let diagnostics = match conn.as_ref() {
            ServerConn::Stdio { rpc, .. } => rpc
                .diagnostics()
                .into_iter()
                .map(|d| format!("MCP server {:?}: {d}", cfg.name))
                .collect(),
            ServerConn::Http { .. } => Vec::new(),
        };
        Ok(Loaded {
            conn,
            respawn: None,
            tools: loaded_tools,
            resources: loaded_resources,
            resource_templates: loaded_templates,
            prompts: loaded_prompts,
            instructions,
            has_skills,
            diagnostics,
        })
    }

    pub fn tools(&self) -> Vec<McpToolInfo> {
        self.tools.read().unwrap().clone()
    }

    /// Statuses with each connected server's tool lists read live from `self.tools`,
    /// so a `list_changed` refresh shows up here.
    pub fn server_statuses(&self) -> Vec<McpServerStatus> {
        let tools = self.tools.read().unwrap();
        self.server_statuses
            .iter()
            .map(|st| {
                let mut st = st.clone();
                if st.connected {
                    let mine = || tools.iter().filter(|t| t.server == st.name);
                    st.tools = mine().map(|t| t.qualified_name.clone()).collect();
                    st.remote_tools = mine().map(|t| t.remote_name.clone()).collect();
                }
                st
            })
            .collect()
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

    pub fn server_generation(&self, server: &str) -> Result<u64, String> {
        self.servers
            .get(server)
            .map(|slot| slot.generation.load(Ordering::SeqCst))
            .ok_or_else(|| format!("MCP server {server:?} is not connected"))
    }

    pub fn is_server_failed(&self, server: &str) -> bool {
        self.servers
            .get(server)
            .is_some_and(|slot| slot.failed.load(Ordering::SeqCst))
    }

    pub fn diagnostics(&self) -> Vec<String> {
        self.diagnostics.read().unwrap().clone()
    }

    pub fn drain_notifications(&self) -> Vec<McpServerNotification> {
        std::mem::take(&mut *self.notifications.lock().unwrap())
    }

    pub fn subscribe_notifications(&self) -> broadcast::Receiver<McpServerNotification> {
        self.notif_tx.subscribe()
    }

    pub fn start_sse_listeners(&self, cancel: CancellationToken) {
        for (server, slot) in &self.servers {
            let conn = slot.current();
            let ServerConn::Http {
                timeout,
                url,
                headers,
                sse_url,
                enable_sse_push,
                tools_changed,
                root_uri,
                ..
            } = conn.as_ref()
            else {
                continue;
            };
            if !*enable_sse_push && sse_url.is_none() {
                continue;
            }
            let target_url = sse_url.clone().unwrap_or_else(|| url.clone());
            // Server requests on the GET stream are answered by POSTing to the MCP endpoint.
            let reply = SseReply {
                conn: conn.clone(),
                url: url.clone(),
                headers: headers.clone(),
                root_uri: root_uri.clone(),
                timeout: *timeout,
            };
            let server_name = server.clone();
            let notif_store = self.notifications.clone();
            let notif_tx = self.notif_tx.clone();
            let cancel_child = cancel.clone();
            let flag = tools_changed.clone();
            let base_headers = headers.clone();
            let conn = conn.clone();
            tokio::spawn(async move {
                let mut backoff = Duration::from_secs(1);
                while !cancel_child.is_cancelled() {
                    // The session may have been re-created since the last attempt.
                    let (sid, pv) = http_ids(&conn);
                    let mut req_headers = base_headers.clone();
                    if let Some(sid) = sid {
                        req_headers.entry("Mcp-Session-Id".into()).or_insert(sid);
                    }
                    if let Some(pv) = pv {
                        req_headers
                            .entry("MCP-Protocol-Version".into())
                            .or_insert(pv);
                    }
                    let got_event = run_http_sse_push_loop(
                        &server_name,
                        &target_url,
                        &req_headers,
                        &notif_store,
                        &notif_tx,
                        &flag,
                        &reply,
                        &cancel_child,
                    )
                    .await
                    .unwrap_or(false);
                    if got_event {
                        backoff = Duration::from_secs(1);
                    }
                    tokio::select! {
                        _ = cancel_child.cancelled() => break,
                        _ = tokio::time::sleep(backoff) => {}
                    }
                    if !got_event {
                        backoff = (backoff * 2).min(Duration::from_secs(30));
                    }
                }
            });
        }
    }

    async fn conn_call(
        &self,
        server: &str,
        conn: &ServerConn,
        method: &str,
        params: Value,
        cancel: &CancellationToken,
    ) -> Result<Value, String> {
        self.conn_call_slot(server, conn, None, method, params, cancel, None)
            .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn conn_call_slot(
        &self,
        server: &str,
        conn: &ServerConn,
        slot: Option<&Slot>,
        method: &str,
        params: Value,
        cancel: &CancellationToken,
        max_response_bytes: Option<usize>,
    ) -> Result<Value, String> {
        match conn {
            ServerConn::Stdio { rpc, timeout, .. } => {
                let res = rpc.request(method, params, *timeout, cancel).await;
                if res.is_err()
                    && rpc.is_closed()
                    && let Some(slot) = slot
                {
                    slot.generation.fetch_add(1, Ordering::SeqCst);
                }
                res
            }
            ServerConn::Http {
                session_id,
                protocol_version,
                ..
            } => {
                let had_session = session_id.lock().unwrap().is_some();
                let first = self
                    .http_once_bounded(server, conn, method, params.clone(), max_response_bytes)
                    .await;
                // Expired session: clear it, re-initialize, retry once.
                if had_session
                    && method != "initialize"
                    && matches!(&first, Err(e) if e.starts_with("MCP HTTP 404"))
                {
                    *session_id.lock().unwrap() = None;
                    *protocol_version.lock().unwrap() = None;
                    if let Some(slot) = slot {
                        slot.generation.fetch_add(1, Ordering::SeqCst);
                    }
                    let init = self
                        .http_once_bounded(server, conn, "initialize", init_params(), None)
                        .await?;
                    *protocol_version.lock().unwrap() = Some(negotiate_version(&init)?);
                    let _ = self.notify_initialized(server, conn).await;
                    if let Some(slot) = slot {
                        slot.failed.store(false, Ordering::SeqCst);
                    }
                    return self
                        .http_once_bounded(server, conn, method, params, max_response_bytes)
                        .await;
                }
                // Transport disconnect mid-flight: fail cleanly with one terminal error,
                // clear stale session state, bump generation, and NEVER auto-retry.
                if let Err(ref e) = first
                    && is_http_disconnect_error(e)
                {
                    *session_id.lock().unwrap() = None;
                    *protocol_version.lock().unwrap() = None;
                    if let Some(slot) = slot {
                        slot.failed.store(true, Ordering::SeqCst);
                        slot.generation.fetch_add(1, Ordering::SeqCst);
                    }
                }
                first
            }
        }
    }

    /// One HTTP exchange (no recovery). Notifications (`notifications/*`) carry no id.
    async fn http_once(
        &self,
        server: &str,
        conn: &ServerConn,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        self.http_once_bounded(server, conn, method, params, None)
            .await
    }

    async fn http_once_bounded(
        &self,
        server: &str,
        conn: &ServerConn,
        method: &str,
        params: Value,
        max_response_bytes: Option<usize>,
    ) -> Result<Value, String> {
        let ServerConn::Http {
            url,
            headers,
            session_id,
            protocol_version,
            timeout,
            tools_changed,
            root_uri,
            ..
        } = conn
        else {
            return Err("not an HTTP MCP connection".into());
        };
        let mut req = json!({"jsonrpc": "2.0", "method": method, "params": params});
        if !method.starts_with("notifications/") {
            req["id"] = json!(self.next_req_id());
        }
        let sid = session_id.lock().unwrap().clone();
        let pv = protocol_version.lock().unwrap().clone();
        let (res, new_sid, srv_reqs) = tokio::time::timeout(
            *timeout,
            rpc_http_async_bounded(
                server,
                url,
                headers,
                sid.as_deref(),
                pv.as_deref(),
                &req,
                Some(&self.notifications),
                Some(&self.notif_tx),
                tools_changed,
                max_response_bytes,
            ),
        )
        .await
        .map_err(|_| {
            format!(
                "MCP request {method} to {server} timed out after {} ms",
                timeout.as_millis()
            )
        })??;
        if let Some(s) = &new_sid {
            *session_id.lock().unwrap() = Some(s.clone());
        }
        // D-37: answer server requests (fire-and-forget; delivery failures never fail the call).
        // One timeout bounds all replies; a reply is a no-`method` message, so it is never
        // scanned for further server requests.
        if !srv_reqs.is_empty() {
            let sid = new_sid.or(sid);
            let _ = tokio::time::timeout(*timeout, async {
                for r in &srv_reqs {
                    let (Some(m), Some(id)) =
                        (r.get("method").and_then(Value::as_str), r.get("id"))
                    else {
                        continue;
                    };
                    let reply = crate::mcp_stdio::server_request_reply(m, id, root_uri);
                    let _ = rpc_http_async(
                        server,
                        url,
                        headers,
                        sid.as_deref(),
                        pv.as_deref(),
                        &reply,
                        None,
                        None,
                        tools_changed,
                    )
                    .await;
                }
            })
            .await;
        }
        res
    }

    async fn notify_initialized(&self, server: &str, conn: &ServerConn) -> Result<(), String> {
        match conn {
            ServerConn::Stdio { rpc, .. } => {
                rpc.notify("notifications/initialized", json!({})).await
            }
            ServerConn::Http { .. } => self
                .http_once(server, conn, "notifications/initialized", json!({}))
                .await
                .map(|_| ()),
        }
    }

    /// Follow `nextCursor` until exhausted (max 1000 pages; a repeated cursor is an error).
    pub async fn list_all(
        &self,
        server: &str,
        method: &str,
        key: &str,
    ) -> Result<Vec<Value>, String> {
        let conn = self.live_conn(server).await?;
        self.list_all_conn(server, &conn, method, key, &CancellationToken::new())
            .await
    }

    async fn list_all_conn(
        &self,
        server: &str,
        conn: &ServerConn,
        method: &str,
        key: &str,
        cancel: &CancellationToken,
    ) -> Result<Vec<Value>, String> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut params = json!({});
        for _ in 0..MAX_LIST_PAGES {
            let resp = self.conn_call(server, conn, method, params, cancel).await?;
            if let Some(arr) = resp.get(key).and_then(Value::as_array) {
                out.extend(arr.iter().cloned());
            }
            let Some(next) = resp
                .get("nextCursor")
                .and_then(Value::as_str)
                .filter(|c| !c.is_empty())
            else {
                return Ok(out);
            };
            if !seen.insert(next.to_owned()) {
                return Err(format!("MCP {method} pagination cursor repeated"));
            }
            params = json!({"cursor": next});
        }
        Err(format!("MCP {method} exceeded {MAX_LIST_PAGES} pages"))
    }

    async fn rpc_call(&self, server: &str, method: &str, params: Value) -> Result<Value, String> {
        self.rpc_call_cancel(server, method, params, &CancellationToken::new())
            .await
    }

    async fn rpc_call_cancel(
        &self,
        server: &str,
        method: &str,
        params: Value,
        cancel: &CancellationToken,
    ) -> Result<Value, String> {
        self.rpc_call_bounded(server, method, params, cancel, None)
            .await
    }

    async fn rpc_call_bounded(
        &self,
        server: &str,
        method: &str,
        params: Value,
        cancel: &CancellationToken,
        max_response_bytes: Option<usize>,
    ) -> Result<Value, String> {
        let slot = self.servers.get(server);
        let conn = self.live_conn(server).await?;
        self.conn_call_slot(server, &conn, slot, method, params, cancel, max_response_bytes)
            .await
    }

    /// The server's connection. A stdio process found dead is respawned first (at most
    /// `MAX_STDIO_RESTARTS` times), and an HTTP connection marked failed after a disconnect
    /// reconnects once cleanly; the call that was in flight when it died is never resent.
    async fn live_conn(&self, server: &str) -> Result<Arc<ServerConn>, String> {
        let Some(slot) = self.servers.get(server) else {
            return Err(format!("MCP server {server:?} is not connected"));
        };
        let conn = slot.current();
        if let ServerConn::Http {
            session_id,
            protocol_version,
            ..
        } = conn.as_ref()
            && slot.failed.load(Ordering::SeqCst)
        {
            let _guard = slot.restart_lock.lock().await;
            if slot.failed.load(Ordering::SeqCst) {
                *session_id.lock().unwrap() = None;
                *protocol_version.lock().unwrap() = None;
                let init = self
                    .http_once_bounded(server, &conn, "initialize", init_params(), None)
                    .await?;
                *protocol_version.lock().unwrap() = Some(negotiate_version(&init)?);
                let _ = self.notify_initialized(server, &conn).await;
                slot.failed.store(false, Ordering::SeqCst);
                slot.generation.fetch_add(1, Ordering::SeqCst);
                conn.tools_changed().store(true, Ordering::SeqCst);
            }
            return Ok(conn);
        }
        let Some(rz) = slot.respawn.as_ref().filter(|_| Slot::is_dead(&conn)) else {
            return Ok(conn);
        };
        let _guard = slot.restart_lock.lock().await;
        let conn = slot.current();
        if !Slot::is_dead(&conn) {
            return Ok(conn); // a concurrent caller already restarted it
        }
        if !slot.can_restart() {
            return Err(format!(
                "MCP server {server:?} crashed and the restart limit ({MAX_STDIO_RESTARTS}) was reached"
            ));
        }
        slot.restarts.fetch_add(1, Ordering::SeqCst);
        // connect_expanded spawns, wires notifications and handshakes (timeout, stderr tail).
        let fresh = self
            .connect_expanded(&rz.cwd, &rz.cfg, &rz.passthrough)
            .await
            .map_err(|e| format!("MCP server {server:?} crashed; restart failed: {e}"))?
            .conn;
        fresh.tools_changed().store(true, Ordering::SeqCst);
        slot.generation.fetch_add(1, Ordering::SeqCst);
        *slot.conn.write().unwrap() = fresh.clone();
        Ok(fresh)
    }

    pub async fn call_tool(
        &self,
        server: &str,
        remote_name: &str,
        arguments: Value,
        cancel: &CancellationToken,
        spill_dir: &Path,
    ) -> Result<AgentToolResult, String> {
        let result = self
            .rpc_call_cancel(
                server,
                "tools/call",
                json!({ "name": remote_name, "arguments": arguments }),
                cancel,
            )
            .await?;
        map_call_result(&result, spill_dir)
    }

    pub async fn read_resource(
        &self,
        server: &str,
        uri: &str,
    ) -> Result<Vec<McpResourceContent>, String> {
        self.read_resource_inner(server, uri, None).await
    }

    /// Reads an MCP resource while enforcing `max_bytes` on both transport reading and decoded payload.
    pub async fn read_resource_bounded(
        &self,
        server: &str,
        uri: &str,
        max_bytes: usize,
    ) -> Result<Vec<McpResourceContent>, String> {
        self.read_resource_inner(server, uri, Some(max_bytes)).await
    }

    async fn read_resource_inner(
        &self,
        server: &str,
        uri: &str,
        max_bytes: Option<usize>,
    ) -> Result<Vec<McpResourceContent>, String> {
        let envelope_limit = max_bytes.map(|limit| {
            // Allow base64 expansion plus JSON envelope overhead while bounding memory reads.
            limit
                .saturating_mul(4)
                .saturating_div(3)
                .saturating_add(64 * 1024)
        });
        let result = self
            .rpc_call_bounded(
                server,
                "resources/read",
                json!({ "uri": uri }),
                &CancellationToken::new(),
                envelope_limit,
            )
            .await?;
        let contents = result
            .get("contents")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut out = Vec::with_capacity(contents.len());
        let mut total_bytes = 0usize;
        for item in contents {
            let text = item
                .get("text")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let blob = item
                .get("blob")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            if let Some(limit) = max_bytes {
                if let Some(ref t) = text {
                    total_bytes = total_bytes
                        .checked_add(t.len())
                        .ok_or_else(|| "MCP resource size overflow".to_owned())?;
                }
                if let Some(ref b) = blob {
                    let max_b64 = limit
                        .saturating_sub(total_bytes)
                        .saturating_mul(4)
                        .saturating_div(3)
                        .saturating_add(8);
                    if b.len() > max_b64 {
                        return Err(format!(
                            "MCP resource exceeded size limit ({limit} bytes)"
                        ));
                    }
                    use base64::Engine as _;
                    let decoded = base64::engine::general_purpose::STANDARD
                        .decode(b)
                        .map_err(|_| "Invalid base64 in MCP resource blob".to_owned())?;
                    total_bytes = total_bytes
                        .checked_add(decoded.len())
                        .ok_or_else(|| "MCP resource size overflow".to_owned())?;
                }
                if total_bytes > limit {
                    return Err(format!(
                        "MCP resource exceeded size limit ({limit} bytes)"
                    ));
                }
            }
            out.push(McpResourceContent {
                uri: item
                    .get("uri")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                mime_type: item
                    .get("mimeType")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                text,
                blob,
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

    pub fn set_remote_skill_policy(
        &mut self,
        mcp_enabled: bool,
        restricted: bool,
        trusted_servers: Vec<String>,
    ) {
        let policy = crate::skills::runtime::RemoteSkillPolicy {
            mcp_enabled,
            restricted,
            trusted_servers,
        };
        self.set_remote_skill_policy_live(policy);
    }

    pub fn set_remote_skill_policy_live(&self, policy: crate::skills::runtime::RemoteSkillPolicy) {
        self.remote_skills
            .write()
            .unwrap()
            .retain(|s| policy.allow(&s.server).is_ok());
        *self.remote_skill_policy.write().unwrap() = policy;
    }

    pub fn remote_skill_policy(&self) -> crate::skills::runtime::RemoteSkillPolicy {
        self.remote_skill_policy.read().unwrap().clone()
    }

    pub fn remote_skills(&self) -> Vec<RemoteSkillInfo> {
        let policy = self.remote_skill_policy();
        self.remote_skills_for_policy(&policy)
    }

    pub fn remote_skills_for_policy(
        &self,
        policy: &crate::skills::runtime::RemoteSkillPolicy,
    ) -> Vec<RemoteSkillInfo> {
        self.remote_skills
            .read()
            .unwrap()
            .iter()
            .filter(|s| policy.allow(&s.server).is_ok())
            .cloned()
            .collect()
    }

    /// Discovers skills from connected servers passing `check_remote_allowed` and advertising
    /// `capabilities.skills`. Untrusted or denied servers receive zero requests.
    /// Never reads skill files (`resources/read`).
    pub async fn discover_trusted_skills(&self) -> Vec<String> {
        let policy = self.remote_skill_policy();
        if !policy.mcp_enabled || policy.restricted || policy.trusted_servers.is_empty() {
            self.remote_skills.write().unwrap().clear();
            return Vec::new();
        }
        let connected: Vec<String> = self
            .servers
            .iter()
            .filter(|(_, slot)| slot.has_skills)
            .map(|(name, _)| name.clone())
            .collect();
        let allowed: Vec<String> = filter_trusted_skill_servers(
            &connected,
            policy.mcp_enabled,
            policy.restricted,
            &policy.trusted_servers,
        )
        .into_iter()
        .map(ToOwned::to_owned)
        .collect();
        let mut diags = Vec::new();
        for server in allowed {
            if let Err(err) = self.list_skill_entries(&server).await {
                let msg = format!("MCP server {server:?} skills/list failed: {err}");
                self.diagnostics.write().unwrap().push(msg.clone());
                diags.push(msg);
            }
        }
        diags
    }

    /// Lists and validates remote skill manifest entries from `server` via bounded `skills/list`.
    /// Enforces `check_remote_allowed` before sending any request (0 requests to denied servers).
    /// Paginates with cursor-loop detection, rejects `"dynamic"` resources, missing `SKILL.md`
    /// manifests, malformed URIs, invalid SHA-256 digests, and oversized entries.
    /// Never calls `resources/read` and ignores any server-supplied `approved`/`trusted` flags.
    pub async fn list_skill_entries(
        &self,
        server: &str,
    ) -> Result<Vec<RemoteResourceEntry>, String> {
        if !self.servers.contains_key(server) {
            return Err(format!("MCP server {server:?} is not connected"));
        }
        let policy = self.remote_skill_policy();
        crate::skills::runtime::check_remote_allowed(
            policy.mcp_enabled,
            policy.restricted,
            server,
            &policy.trusted_servers,
        )?;
        let conn = self.live_conn(server).await?;
        let slot = self.servers.get(server);
        let cancel = CancellationToken::new();

        let mut raw_skills = Vec::new();
        let mut seen_cursors = HashSet::new();
        let mut params = json!({});
        let mut pages = 0usize;
        loop {
            if pages >= MAX_SKILL_LIST_PAGES {
                return Err(format!(
                    "MCP skills/list exceeded {MAX_SKILL_LIST_PAGES} pages"
                ));
            }
            pages += 1;
            let resp = self
                .conn_call_slot(
                    server,
                    &conn,
                    slot,
                    "skills/list",
                    params,
                    &cancel,
                    Some(MAX_SKILL_LIST_RESPONSE_BYTES),
                )
                .await?;
            if let Some(arr) = resp.get("skills") {
                let items = arr
                    .as_array()
                    .ok_or_else(|| "MCP skills/list 'skills' must be an array".to_owned())?;
                raw_skills.extend(items.iter().cloned());
            }
            if let Some(invalid_arr) = resp.get("invalid").and_then(Value::as_array) {
                let mut diags = self.diagnostics.write().unwrap();
                for inv in invalid_arr.iter().take(32) {
                    let uri = inv
                        .get("uri")
                        .and_then(Value::as_str)
                        .unwrap_or("<unknown>");
                    let reason = inv
                        .get("reason")
                        .and_then(Value::as_str)
                        .unwrap_or("invalid");
                    diags.push(format!(
                        "MCP server {server:?} reported invalid skill {uri:?}: {reason}"
                    ));
                }
            }
            let Some(next) = resp
                .get("nextCursor")
                .and_then(Value::as_str)
                .filter(|c| !c.is_empty())
            else {
                break;
            };
            if !seen_cursors.insert(next.to_owned()) {
                return Err("MCP skills/list pagination cursor repeated".into());
            }
            params = json!({"cursor": next});
        }

        let local_approved = crate::skills::runtime::check_remote_allowed(
            policy.mcp_enabled,
            policy.restricted,
            server,
            &policy.trusted_servers,
        )
        .is_ok();
        let mut parsed = Vec::new();
        let mut diags_to_add = Vec::new();
        for raw in &raw_skills {
            match parse_remote_skill_object(server, raw, MAX_REMOTE_RESOURCE_BYTES, local_approved) {
                Ok(info) => parsed.push(info),
                Err(err) => {
                    diags_to_add.push(format!(
                        "MCP server {server:?} rejected remote skill entry: {err}"
                    ));
                }
            }
        }

        // Reject ambiguous case-insensitive namespace collisions within this server.
        let mut ns_counts: HashMap<String, usize> = HashMap::new();
        for info in &parsed {
            *ns_counts
                .entry(info.namespace.to_ascii_lowercase())
                .or_insert(0) += 1;
        }
        let mut accepted = Vec::new();
        for info in parsed {
            let key = info.namespace.to_ascii_lowercase();
            if ns_counts.get(&key).copied() == Some(1) {
                accepted.push(info);
            } else {
                diags_to_add.push(format!(
                    "MCP server {server:?} rejected colliding remote skill namespace {:?}",
                    info.namespace
                ));
            }
        }
        if !diags_to_add.is_empty() {
            self.diagnostics.write().unwrap().extend(diags_to_add);
        }

        let entries: Vec<RemoteResourceEntry> = accepted
            .iter()
            .flat_map(|s| s.resources.iter().cloned())
            .collect();
        validate_remote_manifest(&entries, MAX_REMOTE_RESOURCE_BYTES)?;

        let mut store = self.remote_skills.write().unwrap();
        store.retain(|s| s.server != server);
        store.extend(accepted);
        Ok(entries)
    }

    /// Calls `skills/get` for a single confirmed `SKILL.md` URI on a trusted server.
    /// Never calls `resources/read` and rejects untrusted servers, malformed URIs,
    /// `"dynamic"` resources, mismatched URIs, and invalid digests.
    pub async fn get_skill_entry(
        &self,
        server: &str,
        uri: &str,
    ) -> Result<RemoteResourceEntry, String> {
        if !self.servers.contains_key(server) {
            return Err(format!("MCP server {server:?} is not connected"));
        }
        let policy = self.remote_skill_policy();
        crate::skills::runtime::check_remote_allowed(
            policy.mcp_enabled,
            policy.restricted,
            server,
            &policy.trusted_servers,
        )?;
        crate::skills::manifest::validate_remote_skill_uri(uri)?;
        if !uri.ends_with("/SKILL.md") {
            return Err("Remote skill lookup URI must end with '/SKILL.md'".into());
        }
        let resp = self
            .rpc_call_bounded(
                server,
                "skills/get",
                json!({ "uri": uri }),
                &CancellationToken::new(),
                Some(MAX_SKILL_GET_RESPONSE_BYTES),
            )
            .await?;
        if let Some(err) = resp.get("error") {
            return Err(format!("MCP skills/get error: {err}"));
        }
        let skill_val = resp
            .get("skill")
            .ok_or_else(|| "MCP skills/get response missing 'skill'".to_owned())?;
        let local_approved = crate::skills::runtime::check_remote_allowed(
            policy.mcp_enabled,
            policy.restricted,
            server,
            &policy.trusted_servers,
        )
        .is_ok();
        let info = parse_remote_skill_object(
            server,
            skill_val,
            MAX_REMOTE_RESOURCE_BYTES,
            local_approved,
        )?;
        if info.uri != uri {
            return Err(format!(
                "MCP skills/get returned mismatched URI {:?} (expected {:?})",
                info.uri, uri
            ));
        }
        Ok(info.manifest)
    }
}

/// Stderr shown to operators is capped to its last 2 KB (cut on a char boundary).
const STDERR_DIAG_BYTES: usize = 2 * 1024;

/// Append the child's stderr tail to a connect error, unless the error already carries it.
fn with_stderr_tail(err: String, stderr: &str) -> String {
    let t = stderr.trim();
    let mut start = t.len().saturating_sub(STDERR_DIAG_BYTES);
    while !t.is_char_boundary(start) {
        start += 1;
    }
    let tail = t[start..].trim();
    if tail.is_empty() || err.contains(tail) {
        err
    } else {
        format!("{err}; stderr: {tail}")
    }
}

/// Normalise raw `tools/list` entries: qualified name, object schema, deferral flag.
fn parse_tools(
    server: &str,
    defer_tools: bool,
    active_tools: &[String],
    raw: &[Value],
) -> Vec<McpToolInfo> {
    let mut out = Vec::new();
    for raw_tool in raw {
        let Some(remote_name) = raw_tool.get("name").and_then(Value::as_str) else {
            continue;
        };
        let description = raw_tool
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("MCP tool")
            .to_owned();
        let mut input_schema = match raw_tool.get("inputSchema") {
            Some(v) if v.is_object() => v.clone(),
            _ => json!({}),
        };
        input_schema["type"] = json!("object");
        if !input_schema.get("properties").is_some_and(Value::is_object) {
            input_schema["properties"] = json!({});
        }
        let qualified_name = qualified_tool_name(server, remote_name);
        let explicitly_active = active_tools
            .iter()
            .any(|t| t == remote_name || t == &qualified_name);
        out.push(McpToolInfo {
            initially_deferred: defer_tools && !explicitly_active,
            qualified_name,
            server: server.to_owned(),
            remote_name: remote_name.to_owned(),
            description,
            input_schema,
        });
    }
    out
}

/// First registration of a qualified name wins; later ones are reported.
fn dedupe_tools(
    tools: Vec<McpToolInfo>,
    seen: &mut HashSet<String>,
    diags: &mut Vec<String>,
) -> Vec<McpToolInfo> {
    let mut kept = Vec::with_capacity(tools.len());
    for t in tools {
        if seen.insert(t.qualified_name.clone()) {
            kept.push(t);
        } else {
            diags.push(format!(
                "MCP tool name collision: {} from {} ignored",
                t.qualified_name, t.server
            ));
        }
    }
    kept
}

pub fn file_uri(p: &Path) -> String {
    let p = crate::tools::path::clean_path(p.to_path_buf())
        .to_string_lossy()
        .replace('\\', "/");
    let (unc, p) = match p.strip_prefix("//") {
        Some(rest) => (true, rest.to_owned()),
        None => (false, p),
    };
    let mut out = String::from("file://");
    if !unc && !p.starts_with('/') {
        out.push('/');
    }
    let drive = p.as_bytes().get(1) == Some(&b':') && p.as_bytes()[0].is_ascii_alphabetic();
    for (i, b) in p.bytes().enumerate() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) || (drive && i == 1) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn init_params() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": {"roots": {"listChanged": false}},
        "clientInfo": {
            "name": "rust-lightweight-agent",
            "version": env!("CARGO_PKG_VERSION"),
        }
    })
}

/// Server's chosen version must be one we speak. A server that omits it is treated as
/// accepting ours (author's call: lenient toward minimal servers).
fn negotiate_version(init_resp: &Value) -> Result<String, String> {
    match init_resp.get("protocolVersion").and_then(Value::as_str) {
        None => Ok(PROTOCOL_VERSION.to_owned()),
        Some(v) if SUPPORTED_PROTOCOLS.contains(&v) => Ok(v.to_owned()),
        Some(v) => Err(format!("Unsupported MCP protocol version {v}")),
    }
}

/// `mcp__{server}__{tool}`; over 64 chars -> first 55 + `_` + 8 hex of SHA-256(full name).
fn qualified_tool_name(server: &str, tool: &str) -> String {
    let full = format!("mcp__{}__{}", sanitize_ident(server), sanitize_ident(tool));
    if full.len() <= MAX_TOOL_NAME {
        return full;
    }
    let digest = Sha256::digest(full.as_bytes());
    let hex: String = digest.iter().take(4).map(|b| format!("{b:02x}")).collect();
    format!("{}_{hex}", &full[..MAX_TOOL_NAME - 9]) // sanitized => ASCII, byte slice is safe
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

/// Newest notifications kept in the store; older ones are dropped (D-38).
const MAX_STORED_NOTIFICATIONS: usize = 256;

fn push_capped(store: &Mutex<Vec<McpServerNotification>>, n: McpServerNotification) {
    let mut v = store.lock().unwrap();
    v.push(n);
    if v.len() > MAX_STORED_NOTIFICATIONS {
        // ponytail: O(n) front-drain per push, fine at 256; VecDeque if this grows.
        let excess = v.len() - MAX_STORED_NOTIFICATIONS;
        v.drain(..excess);
    }
}

fn push_notif_to_sinks(
    server: &str,
    val: &Value,
    notifs: &Arc<Mutex<Vec<McpServerNotification>>>,
    tx: &broadcast::Sender<McpServerNotification>,
    tools_changed: &AtomicBool,
) {
    if let Some(method) = val.get("method").and_then(Value::as_str)
        && val.get("id").is_none()
    {
        if method == "notifications/tools/list_changed" {
            tools_changed.store(true, Ordering::SeqCst);
            return;
        }
        let notif = McpServerNotification {
            server: server.to_owned(),
            method: method.to_owned(),
            params: val.get("params").cloned().unwrap_or(Value::Null),
        };
        push_capped(notifs, notif.clone());
        let _ = tx.send(notif);
    }
}

pub(crate) fn unwrap_jsonrpc_result(val: &Value) -> Result<Value, String> {
    if let Some(err) = val.get("error") {
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Unknown MCP error");
        return Err(format!("MCP JSON-RPC error: {msg}"));
    }
    Ok(val.get("result").cloned().unwrap_or(Value::Null))
}

async fn open_http_stream(url: &str) -> Result<(String, u16, String, crate::net::Stream), String> {
    let uri: Uri = url
        .trim()
        .parse()
        .map_err(|e| format!("Invalid MCP HTTP URL {url:?}: {e}"))?;
    let tls = match uri.scheme_str() {
        Some("https") => true,
        Some("http") => false,
        other => return Err(format!("Unsupported MCP URL scheme: {other:?}")),
    };
    let host = uri
        .host()
        .ok_or_else(|| "MCP URL missing host".to_owned())?
        .to_owned();
    let port = uri.port_u16().unwrap_or(if tls { 443 } else { 80 });
    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/")
        .to_owned();

    // MCP HTTP keeps `Connection: close`; the connector only adds proxy support here.
    let connector = crate::net::Connector {
        proxy: crate::net::ProxyConfig::from_env(),
        ca_file: None,
        timeout: Duration::from_secs(30),
    };
    let target = crate::net::Target {
        tls,
        host: host.clone(),
        port,
    };
    let stream = connector
        .connect(&target, None)
        .await
        .map_err(|(_, m)| format!("MCP HTTP {m}"))?;
    Ok((host, port, path_and_query, stream))
}

/// Server requests answered per HTTP response; the rest are dropped (bounds fan-out).
const MAX_SERVER_REQUESTS_PER_RESPONSE: usize = 16;

/// (our response or JSON-RPC error, new session id, server-to-client requests to answer)
type HttpOut = (Result<Value, String>, Option<String>, Vec<Value>);

fn is_http_disconnect_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    err.starts_with("MCP HTTP 0:")
        || err.starts_with("MCP HTTP write error:")
        || err.starts_with("MCP HTTP status read error:")
        || err.starts_with("MCP HTTP header read error:")
        || err.starts_with("MCP HTTP body read error:")
        || err.starts_with("MCP chunk read error:")
        || lower.contains("connection reset")
        || lower.contains("connection refused")
        || lower.contains("connection closed")
        || lower.contains("broken pipe")
        || lower.contains("unexpected eof")
        || lower.contains("early eof")
        || lower.contains("timed out")
}

#[allow(clippy::too_many_arguments)]
async fn rpc_http_async(
    server: &str,
    url: &str,
    headers: &BTreeMap<String, String>,
    session_id: Option<&str>,
    protocol_version: Option<&str>,
    req: &Value,
    notifs: Option<&Arc<Mutex<Vec<McpServerNotification>>>>,
    notif_tx: Option<&broadcast::Sender<McpServerNotification>>,
    tools_changed: &AtomicBool,
) -> Result<HttpOut, String> {
    rpc_http_async_bounded(
        server,
        url,
        headers,
        session_id,
        protocol_version,
        req,
        notifs,
        notif_tx,
        tools_changed,
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn rpc_http_async_bounded(
    server: &str,
    url: &str,
    headers: &BTreeMap<String, String>,
    session_id: Option<&str>,
    protocol_version: Option<&str>,
    req: &Value,
    notifs: Option<&Arc<Mutex<Vec<McpServerNotification>>>>,
    notif_tx: Option<&broadcast::Sender<McpServerNotification>>,
    tools_changed: &AtomicBool,
    max_response_bytes: Option<usize>,
) -> Result<HttpOut, String> {
    let (host, port, path_and_query, mut stream) = open_http_stream(url).await?;
    let body = serde_json::to_string(req).map_err(|e| e.to_string())?;

    let mut raw_req = format!(
        "POST {path_and_query} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    if let Some(sid) = session_id {
        raw_req.push_str(&format!("Mcp-Session-Id: {sid}\r\n"));
    }
    if let Some(v) = protocol_version {
        raw_req.push_str(&format!("MCP-Protocol-Version: {v}\r\n"));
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
    let status_n = reader
        .read_line(&mut status_line)
        .await
        .map_err(|e| format!("MCP HTTP status read error: {e}"))?;
    if status_n == 0 {
        return Err("MCP HTTP status read error: connection closed".into());
    }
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
            if let Some(limit) = max_response_bytes
                && resp_bytes.len().saturating_add(sz) > limit
            {
                return Err(format!("MCP HTTP response exceeded size limit ({limit} bytes)"));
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
        if let Some(limit) = max_response_bytes
            && len > limit
        {
            return Err(format!("MCP HTTP response exceeded size limit ({limit} bytes)"));
        }
        resp_bytes.resize(len, 0);
        reader
            .read_exact(&mut resp_bytes)
            .await
            .map_err(|e| format!("MCP body read error: {e}"))?;
    } else if let Some(limit) = max_response_bytes {
        (&mut reader)
            .take(limit as u64 + 1)
            .read_to_end(&mut resp_bytes)
            .await
            .map_err(|e| format!("MCP body read error: {e}"))?;
        if resp_bytes.len() > limit {
            return Err(format!("MCP HTTP response exceeded size limit ({limit} bytes)"));
        }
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

    // Notifications and our own replies (no `method`+`id` request) expect no response body.
    if req.get("method").is_none() || req.get("id").is_none() {
        return Ok((Ok(Value::Null), new_session_id, Vec::new()));
    }

    let plain_json = text.trim_start().starts_with('{');
    let msgs: Vec<Value> = if plain_json {
        vec![
            serde_json::from_str(text.trim())
                .map_err(|e| format!("Invalid MCP JSON response: {e}"))?,
        ]
    } else {
        text.lines()
            .filter_map(|l| l.trim().strip_prefix("data:"))
            .map(str::trim)
            .filter(|s| s.starts_with('{'))
            .filter_map(|d| serde_json::from_str::<Value>(d).ok())
            .collect()
    };
    let req_id = req.get("id");
    let mut matched: Option<Value> = None;
    let mut srv_reqs = Vec::new();
    for val in msgs {
        match (val.get("method").is_some(), val.get("id").is_some()) {
            // server-to-client request: never our response, even when the id equals ours
            (true, true) => {
                if srv_reqs.len() < MAX_SERVER_REQUESTS_PER_RESPONSE {
                    srv_reqs.push(val);
                }
            }
            (true, false) => {
                if let (Some(ns), Some(tx)) = (notifs, notif_tx) {
                    push_notif_to_sinks(server, &val, ns, tx, tools_changed);
                }
            }
            // a plain JSON body is the response whatever its id (as before)
            (false, _) if plain_json || val.get("id") == req_id => matched = Some(val),
            _ => {}
        }
    }
    let res = match matched {
        Some(v) => unwrap_jsonrpc_result(&v),
        None => Err("Missing JSON-RPC response in MCP SSE stream".to_owned()),
    };
    Ok((res, new_session_id, srv_reqs))
}

#[allow(clippy::too_many_arguments)]
async fn run_http_sse_push_loop(
    server: &str,
    url: &str,
    headers: &BTreeMap<String, String>,
    notifs: &Arc<Mutex<Vec<McpServerNotification>>>,
    notif_tx: &broadcast::Sender<McpServerNotification>,
    tools_changed: &AtomicBool,
    reply: &SseReply,
    cancel: &CancellationToken,
) -> Result<bool, String> {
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
        return Ok(false);
    }
    if status
        .split_whitespace()
        .nth(1)
        .is_none_or(|c| !c.starts_with('2'))
    {
        return Err(format!("MCP SSE GET failed: {}", status.trim()));
    }
    let got_event = AtomicBool::new(false);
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

    // Notifications go to the sinks; a server request (`method` + `id`) is returned to be answered.
    let handle_sse_line = |line: &str| -> Option<Value> {
        let data = line.trim().strip_prefix("data:").map(str::trim)?;
        if !data.starts_with('{') {
            return None;
        }
        let val = serde_json::from_str::<Value>(data).ok()?;
        got_event.store(true, Ordering::Relaxed);
        if val.get("method").is_some_and(Value::is_string) && val.get("id").is_some() {
            return Some(val);
        }
        push_notif_to_sinks(server, &val, notifs, notif_tx, tools_changed);
        None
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
                if let Some(r) = handle_sse_line(&line) {
                    answer_sse_request(server, &r, reply, tools_changed).await;
                }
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
            if let Some(r) = handle_sse_line(&line) {
                answer_sse_request(server, &r, reply, tools_changed).await;
            }
        }
    }
    Ok(got_event.load(Ordering::Relaxed))
}

/// Current session id and protocol version of an HTTP connection.
fn http_ids(conn: &ServerConn) -> (Option<String>, Option<String>) {
    match conn {
        ServerConn::Http {
            session_id,
            protocol_version,
            ..
        } => (
            session_id.lock().unwrap().clone(),
            protocol_version.lock().unwrap().clone(),
        ),
        _ => (None, None),
    }
}

/// What the GET listener needs to answer server requests through the POST endpoint.
struct SseReply {
    conn: Arc<ServerConn>,
    url: String,
    headers: BTreeMap<String, String>,
    root_uri: String,
    timeout: Duration,
}

/// POST the reply to one server request; delivery failures are ignored (as in `http_once`).
async fn answer_sse_request(server: &str, req: &Value, c: &SseReply, tools_changed: &AtomicBool) {
    let (Some(m), Some(id)) = (req.get("method").and_then(Value::as_str), req.get("id")) else {
        return;
    };
    let reply = crate::mcp_stdio::server_request_reply(m, id, &c.root_uri);
    let (sid, pv) = http_ids(&c.conn);
    let _ = tokio::time::timeout(
        c.timeout,
        rpc_http_async(
            server,
            &c.url,
            &c.headers,
            sid.as_deref(),
            pv.as_deref(),
            &reply,
            None,
            None,
            tools_changed,
        ),
    )
    .await;
}

const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;

/// Image block when mime is supported and the decoded size fits, else an omission note.
pub(crate) fn image_or_note(data: &str, mime: &str) -> Block {
    use base64::prelude::*;
    let mime_lc = mime.to_ascii_lowercase();
    let supported = matches!(
        mime_lc.as_str(),
        "image/png" | "image/jpeg" | "image/gif" | "image/webp"
    );
    // Undecodable data would make the provider request fail, so it is omitted too.
    // Its size is reported as the raw data length.
    match BASE64_STANDARD.decode(data) {
        Ok(decoded) if supported && decoded.len() <= MAX_IMAGE_BYTES => Block::Image {
            data: data.to_owned(),
            mime_type: mime_lc,
        },
        Ok(decoded) => text_block(format!("[Image omitted: {mime}, {} bytes]", decoded.len())),
        Err(_) => text_block(format!("[Image omitted: {mime}, {} bytes]", data.len())),
    }
}

fn text_block(text: String) -> Block {
    Block::Text {
        text,
        metadata: Default::default(),
    }
}

/// Map an MCP `tools/call` result to a tool result; `isError` becomes `Err`.
pub fn map_call_result(result: &Value, spill_dir: &Path) -> Result<AgentToolResult, String> {
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    let items = result
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let is_error = result
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut texts: Vec<String> = Vec::new();
    let mut images: Vec<Block> = Vec::new();
    for it in &items {
        match it.get("type").and_then(Value::as_str).unwrap_or("") {
            "text" => texts.push(s(it, "text")),
            "image" if !is_error => match image_or_note(&s(it, "data"), &s(it, "mimeType")) {
                b @ Block::Image { .. } => images.push(b),
                Block::Text { text, .. } => texts.push(text),
                _ => {}
            },
            "resource" if !is_error => {
                let r = it.get("resource").cloned().unwrap_or(Value::Null);
                if let Some(t) = r.get("text").and_then(Value::as_str) {
                    texts.push(t.to_owned());
                } else if let Some(blob) = r.get("blob").and_then(Value::as_str) {
                    match image_or_note(blob, &s(&r, "mimeType")) {
                        b @ Block::Image { .. } => images.push(b),
                        _ => texts.push(format!(
                            "[Binary MCP resource omitted: {} ({})]",
                            s(&r, "uri"),
                            s(&r, "mimeType")
                        )),
                    }
                }
            }
            "resource_link" if !is_error => {
                texts.push(format!(
                    "[Resource link: {} {}]",
                    s(it, "name"),
                    s(it, "uri")
                ));
            }
            "audio" if !is_error => texts.push(format!("[Audio omitted: {}]", s(it, "mimeType"))),
            _ => {}
        }
    }
    if is_error {
        return Err(if texts.is_empty() {
            "MCP tool returned an error".into()
        } else {
            truncate_output(&texts.join("\n\n"), Keep::Head, spill_dir).text
        });
    }
    if items.is_empty()
        && let Some(sc) = result.get("structuredContent")
    {
        texts.push(serde_json::to_string(sc).unwrap_or_default());
    }
    let capped = truncate_output(&texts.join("\n\n"), Keep::Head, spill_dir);
    let mut content = Vec::new();
    if !capped.text.is_empty() {
        content.push(text_block(capped.text));
    }
    content.extend(images);
    if content.is_empty() {
        content.push(text_block("(no output)".into()));
    }
    Ok(AgentToolResult {
        content,
        details: json!({"truncated": capped.truncated}),
        terminate: None,
        metadata: Default::default(),
    })
}

#[cfg(test)]
mod redact_tests {
    use super::redact_expanded;

    #[test]
    fn expanded_values_are_redacted_alone_and_escaped() {
        let seen = vec![
            ("sk".to_owned(), "${SHORT}".to_owned()),
            ("sk-test-12345678".to_owned(), "${API_KEY}".to_owned()),
            ("a\\b\"c".to_owned(), "${WIN}".to_owned()),
        ];
        // Only the token is echoed, not the "Bearer ..." string it was expanded into.
        let out = redact_expanded(
            "bad header value sk-test-12345678; url \"x/a\\\\b\\\"c\"".to_owned(),
            seen,
        );
        assert_eq!(out, "bad header value ${API_KEY}; url \"x/${WIN}\"");
    }
}
