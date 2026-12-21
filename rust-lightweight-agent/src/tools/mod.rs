//! Code inspection, editing, planning, MCP resource, and shell execution tools.

pub mod ask_user;
pub(crate) mod business;
#[cfg(feature = "documents")]
pub(crate) mod documents;
#[cfg(feature = "documents")]
pub use documents::pdf_child_main;
pub mod edit;
pub mod file_mutation_queue;
pub mod file_times;
pub mod find;
pub mod grep;
pub mod ls;
pub mod path;
pub mod plan;
pub mod read;
pub mod shell;
pub mod truncate;
pub mod web_fetch;
pub mod write;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::agent::types::{AgentToolResult, Block, Fields, ToolCall};
use crate::mcp_client::McpManager;
use crate::tools::file_times::FileTimes;
use crate::tools::path::WorkspaceRoot;

pub const DEFAULT_CODING_TOOLS: &[&str] = &[
    "read",
    "bash",
    "shell_output",
    "shell_kill",
    "edit",
    "write",
    "grep",
    "find",
    "ls",
    "update_plan",
    "ask_user",
    "web_fetch",
];
pub const READ_ONLY_TOOLS: &[&str] = &["read", "grep", "find", "ls", "update_plan", "ask_user"];

/// Intersects parent grants and child requested grants over canonical operation IDs.
/// Normalizes case and agent tool aliases (`multiedit -> edit`, `glob -> find`,
/// `todowrite -> update_plan`, `webfetch -> web_fetch`), preserves `mcp__*` IDs,
/// drops unknown names, and always strips `delegate_agent`.
pub fn child_grants(
    parent: &BTreeSet<String>,
    requested: &BTreeSet<String>,
) -> BTreeSet<String> {
    let parent_canon: BTreeSet<String> = parent
        .iter()
        .filter_map(|raw| crate::agent::subagents::normalize_agent_tool(raw))
        .filter(|name| name != "delegate_agent")
        .collect();
    requested
        .iter()
        .filter_map(|raw| crate::agent::subagents::normalize_agent_tool(raw))
        .filter(|name| name != "delegate_agent" && parent_canon.contains(name))
        .collect()
}
pub const ALL_TOOL_NAMES: &[&str] = &[
    "skill_search",
    "skill_load",
    "skill_list_resources",
    "skill_read_reference",
    "skill_copy_template",
    "skill_check_dependencies",
    "skill_run_script",
    "skill_validate_output",
    "calculator",
    "csv_aggregate",
    "json_schema",
    "citation_check",
    "html_extract",
    #[cfg(feature = "documents")]
    "xlsx_read",
    #[cfg(feature = "documents")]
    "xlsx_write",
    #[cfg(feature = "documents")]
    "docx_read",
    #[cfg(feature = "documents")]
    "docx_write",
    #[cfg(feature = "documents")]
    "pdf_extract",
    #[cfg(feature = "documents")]
    "document_inspect",
    #[cfg(feature = "documents")]
    "document_render",
    #[cfg(feature = "documents")]
    "vision_extract",
    #[cfg(feature = "documents")]
    "vision_analyze",
    #[cfg(feature = "documents")]
    "chart_extract",
    #[cfg(feature = "documents")]
    "spreadsheet_recalculate",
    #[cfg(feature = "documents")]
    "spreadsheet_validate",
    "read",
    "bash",
    "powershell",
    "shell_output",
    "shell_kill",
    "edit",
    "write",
    "grep",
    "find",
    "ls",
    "update_plan",
    "ask_user",
    "tool_search",
    "delegate_agent",
    "list_mcp_resources",
    "list_mcp_resource_templates",
    "read_mcp_resource",
    "web_fetch",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolOrigin {
    System,
    Mcp { server: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolMetadata {
    pub name: String,
    pub description: String,
    pub parameters: Value,
    pub prompt_snippet: String,
    pub prompt_guidelines: Vec<String>,
    pub read_only: bool,
    pub origin: ToolOrigin,
}

const FORBIDDEN_ACHL_TOOLS: &[&str] = &[
    "web_fetch",
    "bash",
    "powershell",
    "sh",
    "cmd",
    "shell",
    "shell_output",
    "shell_kill",
    "delegate_agent",
];

fn canonicalize_json(val: &Value) -> Value {
    match val {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = serde_json::Map::with_capacity(map.len());
            for k in keys {
                out.insert(k.clone(), canonicalize_json(&map[k]));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonicalize_json).collect()),
        other => other.clone(),
    }
}

/// Deterministic SHA-256 hex digest of a JSON schema with recursively sorted object keys.
pub fn canonical_schema_sha256(schema: &Value) -> String {
    let canon = canonicalize_json(schema);
    let bytes = serde_json::to_vec(&canon).unwrap_or_default();
    Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Deterministic SHA-256 hex digest of an MCP tool's model-visible contract
/// (`description` + normalized `inputSchema`), blocking description rug-pull mutations.
pub fn canonical_mcp_tool_sha256(description: &str, input_schema: &Value) -> String {
    canonical_schema_sha256(&json!({
        "description": description,
        "inputSchema": input_schema,
    }))
}

/// Immutable ACHL tool visibility and pinned MCP schema policy attached to `ToolRegistry`.
#[derive(Clone, Debug)]
pub struct AchlToolPolicy {
    required_active: BTreeSet<String>,
    allowed_deferred: BTreeSet<String>,
    pinned_mcp_schemas: BTreeMap<String, String>,
    check_entrypoints: BTreeMap<String, Vec<String>>,
}

impl AchlToolPolicy {
    pub fn new(
        allowed_tools: Vec<String>,
        active_tools: Vec<String>,
        deferred_tools: Vec<String>,
        pinned_mcp_schemas: BTreeMap<String, String>,
        check_entrypoints: BTreeMap<String, Vec<String>>,
    ) -> Result<Self, String> {
        let mut allowed_canonical = BTreeSet::new();
        for name in allowed_tools {
            let trimmed = name.trim();
            if trimmed.is_empty() || trimmed.contains('*') {
                return Err(format!(
                    "ACHL tool policy rejects wildcard or empty tool {name:?}"
                ));
            }
            let lower = trimmed.to_ascii_lowercase();
            if lower.starts_with("skill_") || FORBIDDEN_ACHL_TOOLS.contains(&lower.as_str()) {
                return Err(format!("ACHL tool policy forbids tool/alias {name:?}"));
            }
            if trimmed.starts_with("mcp__") {
                let Some(digest) = pinned_mcp_schemas.get(trimmed) else {
                    return Err(format!(
                        "ACHL tool policy rejects unpinned MCP tool {name:?}: missing schema digest"
                    ));
                };
                if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(format!(
                        "ACHL tool policy rejects invalid schema digest for MCP tool {name:?}"
                    ));
                }
            }
            allowed_canonical.insert(trimmed.to_owned());
        }
        let mut required_active = BTreeSet::new();
        for name in active_tools {
            if !allowed_canonical.contains(name.as_str()) {
                return Err(format!(
                    "ACHL active tool {name:?} is outside allowed tools"
                ));
            }
            required_active.insert(name);
        }
        let mut allowed_deferred = BTreeSet::new();
        for name in deferred_tools {
            if !allowed_canonical.contains(name.as_str()) || required_active.contains(name.as_str())
            {
                return Err(format!("ACHL deferred tool {name:?} conflicts with policy"));
            }
            allowed_deferred.insert(name);
        }
        Ok(Self {
            required_active,
            allowed_deferred,
            pinned_mcp_schemas,
            check_entrypoints,
        })
    }

    pub fn allows_tool(&self, name: &str) -> bool {
        self.required_active.contains(name)
            || self.allowed_deferred.contains(name)
            || (name == "tool_search" && !self.allowed_deferred.is_empty())
    }

    pub fn allows_deferred(&self, name: &str) -> bool {
        self.allowed_deferred.contains(name)
    }

    pub fn pinned_schema(&self, name: &str) -> Option<&str> {
        self.pinned_mcp_schemas.get(name).map(String::as_str)
    }

    pub fn resolve_check_entrypoint(&self, id: &str) -> Result<&[String], String> {
        self.check_entrypoints
            .get(id)
            .map(Vec::as_slice)
            .ok_or_else(|| format!("policy_denied: unknown check entrypoint {id:?}"))
    }
}

#[derive(Clone, Debug)]
pub struct ToolRegistry {
    pub(crate) skills: Arc<Vec<crate::agent::skills::Skill>>,
    pub(crate) remote_skill_policy: crate::skills::runtime::RemoteSkillPolicy,
    pub(crate) remote_skills: Arc<BTreeMap<String, crate::mcp_client::RemoteSkillInfo>>,
    remote_skill_cache: Arc<tokio::sync::Mutex<crate::mcp_client::RemoteSkillCache>>,
    workspace: WorkspaceRoot,
    tools: BTreeMap<String, ToolMetadata>,
    order: Vec<String>,
    read_only_mode: bool,
    session_env: shell::ShellSessionEnv,
    plan: plan::SharedPlan,
    deferred: Arc<Mutex<BTreeSet<String>>>,
    mcp: Option<Arc<McpManager>>,
    mcp_remote: BTreeMap<String, (String, String)>,
    /// D-33: `None` = every MCP tool; `Some` = only names matching a pattern (exact or trailing `*`).
    mcp_allow: Option<Vec<String>>,
    /// ACHL immutable capability ceiling & pinned MCP schemas (`None` = standard mode).
    achl_policy: Option<AchlToolPolicy>,
    mutation_queue: file_mutation_queue::FileMutationQueue,
    file_times: FileTimes,
    /// Test-only escape hatch (D-71): lets `web_fetch` reach loopback/private hosts. Not reachable from the CLI or model.
    web_fetch_allow_private: bool,
    /// D-72: background shells of this registry; killed when the last clone is dropped.
    background: Arc<shell::BackgroundShells>,
}

impl ToolRegistry {
    /// Drops every built-in tool: an agent whose `tools:` names MCP tools only.
    pub fn clear_builtin_tools(&mut self) {
        self.tools.clear();
        self.order.clear();
    }

    pub fn coding(
        workspace: WorkspaceRoot,
        selected: &[String],
        read_only_mode: bool,
    ) -> Result<Self, String> {
        let mut tools = BTreeMap::new();
        let mut order = Vec::new();
        let mut requested: Vec<String> = if selected.is_empty() {
            let defaults = if read_only_mode {
                READ_ONLY_TOOLS
            } else {
                DEFAULT_CODING_TOOLS
            };
            defaults.iter().map(|s| (*s).to_owned()).collect()
        } else {
            selected.to_vec()
        };
        // shell_output/shell_kill go with the shell tools: added when one is selected, else dropped.
        let has_shell = requested.iter().any(|t| t == "bash" || t == "powershell");
        requested.retain(|t| has_shell || !matches!(t.as_str(), "shell_output" | "shell_kill"));
        for name in ["shell_output", "shell_kill"] {
            if has_shell && !requested.iter().any(|t| t == name) {
                requested.push(name.into());
            }
        }

        for name in requested {
            let meta = builtin_metadata(&name)?;
            if read_only_mode && !meta.read_only {
                continue;
            }
            if let std::collections::btree_map::Entry::Vacant(slot) = tools.entry(name.clone()) {
                order.push(name);
                slot.insert(meta);
            }
        }

        Ok(Self {
            skills: Default::default(),
            remote_skill_policy: crate::skills::runtime::RemoteSkillPolicy::disabled(),
            remote_skills: Default::default(),
            remote_skill_cache: Arc::new(tokio::sync::Mutex::new(
                crate::mcp_client::RemoteSkillCache::new(Vec::new()),
            )),
            workspace,
            tools,
            order,
            read_only_mode,
            session_env: shell::ShellSessionEnv::default(),
            plan: Arc::new(Mutex::new(plan::CodingPlanState::default())),
            deferred: Arc::new(Mutex::new(BTreeSet::new())),
            mcp: None,
            mcp_remote: BTreeMap::new(),
            mcp_allow: None,
            achl_policy: None,
            mutation_queue: file_mutation_queue::FileMutationQueue::new(),
            file_times: FileTimes::default(),
            web_fetch_allow_private: false,
            background: Arc::default(),
        })
    }

    pub fn with_web_fetch_allow_private(mut self, allow: bool) -> Self {
        self.web_fetch_allow_private = allow;
        self
    }

    pub fn with_shell_env(mut self, session_env: shell::ShellSessionEnv) -> Self {
        self.session_env = session_env;
        self
    }

    /// Read/edit guard state; share it with subagent registries so they see the parent's reads.
    pub fn file_times(&self) -> FileTimes {
        self.file_times.clone()
    }

    pub fn with_file_times(mut self, file_times: FileTimes) -> Self {
        self.file_times = file_times;
        self
    }

    pub fn with_deferred_tools(mut self, names: impl IntoIterator<Item = String>) -> Self {
        let mut added_any = false;
        {
            let mut guard = self.deferred.lock().unwrap();
            for name in names {
                let trimmed = name.trim();
                if !trimmed.is_empty()
                    && trimmed != "tool_search"
                    && self.tools.contains_key(trimmed)
                {
                    guard.insert(trimmed.to_owned());
                    added_any = true;
                }
            }
        }
        if added_any {
            self.ensure_tool_search();
        }
        self
    }

    /// Limit MCP tools to names equal to a pattern or prefixed by a pattern's text before a trailing `*`.
    /// Set before `attach_mcp`. Resource tools are not auto-added under an allowlist.
    pub fn with_mcp_allowlist(mut self, patterns: Vec<String>) -> Self {
        self.mcp_allow = Some(patterns);
        self
    }

    /// Attach an immutable ACHL tool ceiling and pinned MCP schema policy.
    pub fn with_achl_policy(mut self, policy: AchlToolPolicy) -> Self {
        self.order.retain(|name| policy.allows_tool(name));
        // Retain metadata for known but denied names so validation returns policy_denied.
        // Only ordered entries are exposed to the model.
        if !policy.allowed_deferred.is_empty() {
            self.ensure_tool_search();
        }
        self.achl_policy = Some(policy);
        self
    }

    pub fn achl_policy(&self) -> Option<&AchlToolPolicy> {
        self.achl_policy.as_ref()
    }

    /// Returns `Err("unsupported_capability")` if any required active tool is missing or deferred.
    pub fn check_achl_required_capabilities(&self) -> Result<(), &'static str> {
        let Some(ref policy) = self.achl_policy else {
            return Ok(());
        };
        let def = self.deferred.lock().unwrap();
        for req in &policy.required_active {
            if !self.tools.contains_key(req) || def.contains(req) {
                return Err("unsupported_capability");
            }
        }
        Ok(())
    }

    fn mcp_allowed(&self, name: &str) -> bool {
        if let Some(ref policy) = self.achl_policy
            && !policy.allows_tool(name)
        {
            return false;
        }
        self.mcp_allow.as_ref().is_none_or(|ps| {
            ps.iter().any(|p| match p.strip_suffix('*') {
                Some(prefix) => name.starts_with(prefix),
                None => p == name,
            })
        })
    }

    pub fn attach_mcp(&mut self, manager: Arc<McpManager>) {
        if self.mcp_allow.is_none()
            && self.achl_policy.is_none()
            && (!manager.resources().is_empty() || !manager.resource_templates().is_empty())
        {
            for rtool in [
                "list_mcp_resources",
                "list_mcp_resource_templates",
                "read_mcp_resource",
            ] {
                if !self.tools.contains_key(rtool)
                    && let Ok(meta) = builtin_metadata(rtool)
                {
                    self.order.push(rtool.into());
                    self.tools.insert(rtool.into(), meta);
                }
            }
        }
        self.mcp = Some(manager);
        self.sync_mcp_tools();
        self.sync_remote_skills();
    }

    pub(crate) fn set_remote_skill_policy(
        &mut self,
        policy: crate::skills::runtime::RemoteSkillPolicy,
    ) {
        self.remote_skill_policy = policy;
        self.sync_remote_skills();
    }

    pub(crate) fn remote_skill_policy(&self) -> &crate::skills::runtime::RemoteSkillPolicy {
        &self.remote_skill_policy
    }

    /// Merges authorized remote skill metadata from the attached `McpManager` into
    /// `self.skills` without fetching file bytes. Local skills always win on collision;
    /// ambiguous case-insensitive collisions among remote skills are rejected.
    pub(crate) fn sync_remote_skills(&mut self) {
        let mut merged: Vec<crate::agent::skills::Skill> = self
            .skills
            .iter()
            .filter(|s| !crate::skills::manifest::is_remote_skill(s))
            .cloned()
            .collect();
        let local_names: BTreeSet<String> = merged
            .iter()
            .map(|s| s.name.to_ascii_lowercase())
            .collect();
        let mut remote_map: BTreeMap<String, crate::mcp_client::RemoteSkillInfo> = BTreeMap::new();
        if let Some(ref mgr) = self.mcp {
            let candidates = mgr.remote_skills_for_policy(&self.remote_skill_policy);
            let mut counts: BTreeMap<String, usize> = BTreeMap::new();
            let mut validated = Vec::new();
            for info in candidates {
                let Ok(ns) =
                    crate::skills::manifest::remote_skill_namespace(&info.server, &info.name)
                else {
                    continue;
                };
                let ns_key = ns.to_ascii_lowercase();
                if local_names.contains(&ns_key) {
                    continue;
                }
                *counts.entry(ns_key.clone()).or_insert(0) += 1;
                validated.push((ns_key, info));
            }
            for (ns_key, info) in validated {
                if counts.get(&ns_key).copied() != Some(1) {
                    continue;
                }
                if let Ok(skill) = info.to_skill() {
                    merged.push(skill);
                    remote_map.insert(ns_key, info);
                }
            }
        }
        self.skills = Arc::new(merged);
        let mut remote_cache =
            crate::mcp_client::RemoteSkillCache::new(self.remote_skill_policy.trusted_servers.clone());
        let entries: Vec<_> = remote_map
            .values()
            .flat_map(|info| info.resources.iter().cloned())
            .collect();
        if let Err(err) = remote_cache.register_manifest(entries) {
            // Discovery already validates these manifests. Fail closed if internal
            // state nevertheless diverges instead of letting the tool fetch by URI.
            remote_map.clear();
            self.skills = Arc::new(
                self.skills
                    .iter()
                    .filter(|skill| !crate::skills::manifest::is_remote_skill(skill))
                    .cloned()
                    .collect(),
            );
            let _ = err;
        }
        self.remote_skill_cache = Arc::new(tokio::sync::Mutex::new(remote_cache));
        self.remote_skills = Arc::new(remote_map);
    }

    /// Rebuild the `ToolOrigin::Mcp` entries from the manager. Tools that still exist keep
    /// their position and deferred/active state; vanished ones are dropped; new ones are added.
    pub fn sync_mcp_tools(&mut self) {
        let Some(manager) = self.mcp.clone() else {
            return;
        };
        if self.read_only_mode {
            return;
        }
        let infos = manager.tools();
        let valid_infos: Vec<_> = infos
            .into_iter()
            .filter(|info| {
                if !self.mcp_allowed(&info.qualified_name) {
                    return false;
                }
                if let Some(ref policy) = self.achl_policy {
                    let Some(expected) = policy.pinned_schema(&info.qualified_name) else {
                        return false;
                    };
                    if !canonical_mcp_tool_sha256(&info.description, &info.input_schema)
                        .eq_ignore_ascii_case(expected)
                    {
                        return false;
                    }
                }
                true
            })
            .collect();
        let stale: Vec<String> = self
            .mcp_remote
            .keys()
            .filter(|n| !valid_infos.iter().any(|i| &i.qualified_name == *n))
            .cloned()
            .collect();
        for name in &stale {
            self.tools.remove(name);
            self.mcp_remote.remove(name);
            self.deferred.lock().unwrap().remove(name);
        }
        self.order.retain(|n| !stale.contains(n));
        let mut any_deferred = false;
        for info in &valid_infos {
            let known = self.mcp_remote.contains_key(&info.qualified_name);
            if !known && self.tools.contains_key(&info.qualified_name) {
                continue;
            }
            let meta = ToolMetadata {
                name: info.qualified_name.clone(),
                description: info.description.clone(),
                parameters: info.input_schema.clone(),
                prompt_snippet: format!("MCP tool ({})", info.server),
                prompt_guidelines: Vec::new(),
                read_only: false,
                origin: ToolOrigin::Mcp {
                    server: info.server.clone(),
                },
            };
            self.tools.insert(info.qualified_name.clone(), meta);
            self.mcp_remote.insert(
                info.qualified_name.clone(),
                (info.server.clone(), info.remote_name.clone()),
            );
            if known {
                continue;
            }
            self.order.push(info.qualified_name.clone());
            let should_defer = match self.achl_policy {
                Some(ref policy) => policy.allows_deferred(&info.qualified_name),
                None => info.initially_deferred,
            };
            if should_defer {
                self.deferred
                    .lock()
                    .unwrap()
                    .insert(info.qualified_name.clone());
                any_deferred = true;
            }
        }
        if any_deferred {
            self.ensure_tool_search();
        }
    }

    pub fn enable_delegate_agent(&mut self) {
        if self.read_only_mode || self.tools.contains_key("delegate_agent") {
            return;
        }
        if let Ok(meta) = builtin_metadata("delegate_agent") {
            self.order.push("delegate_agent".into());
            self.tools.insert("delegate_agent".into(), meta);
        }
    }

    fn ensure_tool_search(&mut self) {
        if self.tools.contains_key("tool_search") {
            return;
        }
        if let Ok(meta) = builtin_metadata("tool_search") {
            self.order.push("tool_search".into());
            self.tools.insert("tool_search".into(), meta);
        }
    }

    pub fn set_shell_model(&mut self, provider: &str, model: &str, reasoning_level: &str) {
        self.session_env.provider = Some(provider.to_owned());
        self.session_env.model = Some(model.to_owned());
        self.session_env.reasoning_level = Some(reasoning_level.to_owned());
    }

    pub fn plan_handle(&self) -> plan::SharedPlan {
        self.plan.clone()
    }

    pub fn plan_snapshot(&self) -> plan::CodingPlanState {
        self.plan.lock().unwrap().clone()
    }

    pub fn set_plan_state(&self, state: plan::CodingPlanState) {
        *self.plan.lock().unwrap() = state;
    }

    pub fn workspace(&self) -> &WorkspaceRoot {
        &self.workspace
    }

    pub fn read_only_mode(&self) -> bool {
        self.read_only_mode
    }

    pub(crate) fn is_skill_script_tool(name: &str) -> bool {
        matches!(
            name,
            "skill_run_script" | "skill_check_dependencies" | "skill_validate_output"
        )
    }

    /// Computes this registry's effective grants (active + deferred), respecting
    /// `read_only_mode`, `mcp_allow`, `achl_policy`, `command_wrapper`, and broker
    /// denied tools. Never includes `delegate_agent`.
    pub fn effective_grants(&self, denied_tools: &BTreeSet<String>) -> BTreeSet<String> {
        let has_wrapper = !self.session_env.command_wrapper.is_empty();
        let mut grants = BTreeSet::new();
        for name in &self.order {
            if name == "delegate_agent" || denied_tools.contains(name) {
                continue;
            }
            let Some(meta) = self.tools.get(name) else {
                continue;
            };
            if self.read_only_mode && !meta.read_only {
                continue;
            }
            if has_wrapper && Self::is_skill_script_tool(name) {
                continue;
            }
            if let Some(ref policy) = self.achl_policy
                && !policy.allows_tool(name)
            {
                continue;
            }
            if matches!(meta.origin, ToolOrigin::Mcp { .. }) && !self.mcp_allowed(name) {
                continue;
            }
            grants.insert(name.clone());
        }
        grants
    }

    /// Restricts tools, MCP bindings, and deferred entries to `allowed` (keeping
    /// `tool_search` only when permitted and at least one allowed deferred tool exists).
    pub(crate) fn restrict_to_grants(
        &mut self,
        allowed: &BTreeSet<String>,
        allow_tool_search: bool,
    ) {
        let keep_search = allow_tool_search
            && self
                .deferred
                .lock()
                .unwrap()
                .iter()
                .any(|name| name != "delegate_agent" && allowed.contains(name));
        let keep = |name: &str| {
            name != "delegate_agent"
                && (allowed.contains(name) || (keep_search && name == "tool_search"))
        };
        self.order.retain(|name| keep(name));
        self.tools.retain(|name, _| keep(name));
        self.mcp_remote.retain(|name, _| keep(name));
        self.deferred.lock().unwrap().retain(|name| keep(name));
    }

    /// Defer only already visible tools. Never alter the assignment allowlist.
    pub(crate) fn for_task(&self, names: &[String]) -> Self {
        let mut scoped = self.clone();
        scoped.deferred = Arc::new(Mutex::new(self.deferred.lock().unwrap().clone()));
        scoped.with_deferred_tools(names.iter().cloned())
    }

    pub fn selected_names(&self) -> Vec<String> {
        let def = self.deferred.lock().unwrap();
        self.order
            .iter()
            .filter(|name| !def.contains(name.as_str()))
            .cloned()
            .collect()
    }

    pub fn deferred_names(&self) -> Vec<String> {
        self.deferred.lock().unwrap().iter().cloned().collect()
    }

    pub fn activate_tools(&self, names: &[String]) -> Vec<String> {
        let mut def = self.deferred.lock().unwrap();
        let mut activated = Vec::new();
        for name in names {
            if def.remove(name.as_str()) {
                activated.push(name.clone());
            }
        }
        activated
    }

    pub fn has_tool(&self, name: &str) -> bool {
        self.tools.contains_key(name)
    }

    pub fn is_tool_read_only(&self, name: &str) -> bool {
        self.tools.get(name).is_some_and(|m| m.read_only)
    }

    pub fn tool_is_sequential(&self, name: &str) -> bool {
        matches!(
            name,
            "skill_validate_output"
                | "skill_run_script"
                | "skill_copy_template"
                | "vision_analyze"
                | "vision_extract"
                | "chart_extract"
                | "bash"
                | "powershell"
                | "update_plan"
                | "ask_user"
                | "tool_search"
                | "delegate_agent"
        )
    }

    pub fn declarations(&self) -> Vec<Value> {
        let def = self.deferred.lock().unwrap();
        let listing = deferred_listing(&self.order, &def);
        self.order
            .iter()
            .filter(|name| !def.contains(name.as_str()))
            .filter_map(|name| self.tools.get(name))
            .map(|meta| {
                let mut decl = tool_declaration_json(meta);
                if let (Some(text), "tool_search") = (&listing, meta.name.as_str()) {
                    decl["description"] = json!(format!("{}{text}", meta.description));
                }
                decl
            })
            .collect()
    }

    pub fn active_tool_schemas(&self) -> Vec<(ToolOrigin, String, Value)> {
        let def = self.deferred.lock().unwrap();
        self.order
            .iter()
            .filter(|name| !def.contains(name.as_str()))
            .filter_map(|name| self.tools.get(name))
            .map(|m| (m.origin.clone(), m.name.clone(), tool_declaration_json(m)))
            .collect()
    }

    pub fn deferred_tool_schemas(&self) -> Vec<(ToolOrigin, String, Value)> {
        let def = self.deferred.lock().unwrap();
        self.order
            .iter()
            .filter(|name| def.contains(name.as_str()))
            .filter_map(|name| self.tools.get(name))
            .map(|m| (m.origin.clone(), m.name.clone(), tool_declaration_json(m)))
            .collect()
    }

    pub fn snippets(&self) -> BTreeMap<String, String> {
        self.tools
            .iter()
            .map(|(k, v)| (k.clone(), v.prompt_snippet.clone()))
            .collect()
    }

    pub fn guidelines(&self) -> BTreeMap<String, Vec<String>> {
        self.tools
            .iter()
            .map(|(k, v)| (k.clone(), v.prompt_guidelines.clone()))
            .collect()
    }

    pub fn metadata_list(&self) -> Vec<ToolMetadata> {
        self.order
            .iter()
            .filter_map(|name| self.tools.get(name).cloned())
            .collect()
    }

    pub fn prepare_arguments(&self, call: &ToolCall) -> Result<Fields, String> {
        let call = &*self.repaired(call);
        let mut args = call.arguments.clone();
        let is_builtin = self
            .tools
            .get(&call.name)
            .is_some_and(|m| m.origin == ToolOrigin::System);
        if is_builtin {
            normalize_common_args(&call.name, &mut args);
        }
        match call.name.as_str() {
            "edit" => Ok(edit::prepare_arguments(&args)),
            _ => Ok(args),
        }
    }

    /// Case-insensitive tool-name repair (`Read` -> `read`).
    fn repaired<'a>(&self, call: &'a ToolCall) -> std::borrow::Cow<'a, ToolCall> {
        if !self.tools.contains_key(&call.name) {
            let lower = call.name.to_lowercase();
            if self.tools.contains_key(&lower) {
                let mut fixed = call.clone();
                fixed.name = lower;
                return std::borrow::Cow::Owned(fixed);
            }
        }
        std::borrow::Cow::Borrowed(call)
    }

    /// Canonical (lowercase) name when `name` is a case variant of a registered tool.
    pub fn canonical_name(&self, name: &str) -> Option<String> {
        let lower = name.to_lowercase();
        (!self.tools.contains_key(name) && self.tools.contains_key(&lower)).then_some(lower)
    }

    fn not_found(&self, name: &str) -> String {
        let names: Vec<&str> = self.order.iter().map(String::as_str).collect();
        format!(
            "Tool {name} not found. Available tools: {}",
            names.join(", ")
        )
    }

    fn check_tool_policy(&self, prepared: &ToolCall) -> Result<(), String> {
        if let Some(ref policy) = self.achl_policy {
            if !policy.allows_tool(&prepared.name) {
                return Err(format!(
                    "policy_denied: tool '{}' is not allowed",
                    prepared.name
                ));
            }
            if self.deferred.lock().unwrap().contains(&prepared.name) {
                return Err(format!(
                    "policy_denied: deferred tool '{}' is not active; discover it with tool_search first",
                    prepared.name
                ));
            }
        }
        Ok(())
    }

    pub fn validate_arguments(&self, prepared: &ToolCall) -> Result<Fields, String> {
        self.check_tool_policy(prepared)?;
        let prepared = &*self.repaired(prepared);
        let Some(meta) = self.tools.get(&prepared.name) else {
            return Err(self.not_found(&prepared.name));
        };
        if self.read_only_mode && !meta.read_only {
            return Err(format!(
                "Tool {} is disabled in read-only mode",
                prepared.name
            ));
        }
        let val = Value::Object(prepared.arguments.clone());
        let checked: Result<(), String> = (|| {
            match prepared.name.as_str() {
                "read" => {
                    let _: read::ReadInput =
                        serde_json::from_value(val).map_err(|e| e.to_string())?;
                }
                "edit" => {
                    let input: edit::EditInput =
                        serde_json::from_value(val).map_err(|e| e.to_string())?;
                    if input.edits.is_empty() {
                        return Err("edit requires at least one replacement".into());
                    }
                }
                "write" => {
                    let _: write::WriteInput =
                        serde_json::from_value(val).map_err(|e| e.to_string())?;
                }
                "grep" => {
                    let input: grep::GrepInput =
                        serde_json::from_value(val).map_err(|e| e.to_string())?;
                    if input.pattern.is_empty() {
                        return Err("grep pattern must not be empty".into());
                    }
                }
                "find" => {
                    let input: find::FindInput =
                        serde_json::from_value(val).map_err(|e| e.to_string())?;
                    if input.pattern.trim().is_empty() {
                        return Err("find pattern must not be empty".into());
                    }
                }
                "ls" => {
                    let _: ls::LsInput = serde_json::from_value(val).map_err(|e| e.to_string())?;
                }
                "bash" | "powershell" => {
                    let _ = shell::validate_input(&prepared.arguments)?;
                }
                "shell_output" | "shell_kill" => {
                    let wait = prepared.arguments.get("wait_ms");
                    if !matches!(wait, None | Some(Value::Number(_))) {
                        return Err("wait_ms must be an integer".into());
                    }
                    if prepared.name == "shell_kill" && wait.is_some() {
                        return Err("shell_kill takes only shell_id".into());
                    }
                    if !prepared
                        .arguments
                        .get("shell_id")
                        .is_some_and(Value::is_string)
                    {
                        return Err("shell_id is required".into());
                    }
                }
                "update_plan" => {
                    let _ = plan::validate_input(&prepared.arguments)?;
                }
                "ask_user" => {
                    let _ = ask_user::validate_input(&prepared.arguments)?;
                }
                "web_fetch" => {
                    let _ = web_fetch::validate_input(&prepared.arguments)?;
                }
                "tool_search" => {
                    let _: ToolSearchInput =
                        serde_json::from_value(val).map_err(|e| e.to_string())?;
                }
                "delegate_agent" => {
                    let input: DelegateAgentInput =
                        serde_json::from_value(val).map_err(|e| e.to_string())?;
                    if input.agent.trim().is_empty() || input.task.trim().is_empty() {
                        return Err("delegate_agent requires non-empty agent and task".into());
                    }
                    if let Some(ref id) = input.job_id
                        && id.trim().is_empty()
                    {
                        return Err("delegate_agent job_id must not be empty".into());
                    }
                }
                "list_mcp_resources" | "list_mcp_resource_templates" => {
                    let _: McpListServerInput =
                        serde_json::from_value(val).map_err(|e| e.to_string())?;
                }
                "read_mcp_resource" => {
                    let input: McpReadResourceInput =
                        serde_json::from_value(val).map_err(|e| e.to_string())?;
                    if input.uri.trim().is_empty() {
                        return Err("read_mcp_resource requires non-empty uri".into());
                    }
                }
                other if other.starts_with("skill_") || business::supports(other) => {
                    business::validate(meta, &val)?
                }
                other if self.mcp_remote.contains_key(other) => {}
                other => return Err(format!("Unknown tool {other}")),
            }
            Ok(())
        })();
        checked.map_err(|detail| {
            format!(
                "The {} tool was called with invalid arguments: {detail}.\nPlease rewrite the input so it satisfies the expected schema.",
                prepared.name
            )
        })?;
        Ok(prepared.arguments.clone())
    }

    fn queued_path(
        &self,
        raw: Option<&Value>,
        resolve: fn(&WorkspaceRoot, &str) -> Result<PathBuf, String>,
    ) -> Option<PathBuf> {
        let raw = raw?.as_str()?;
        resolve(&self.workspace, raw).ok()
    }

    pub async fn execute(
        &self,
        call: &ToolCall,
        args: &Fields,
        cancel: &CancellationToken,
    ) -> Result<AgentToolResult, String> {
        self.execute_with_progress(call, args, cancel, None).await
    }

    pub async fn execute_with_progress(
        &self,
        call: &ToolCall,
        args: &Fields,
        cancel: &CancellationToken,
        progress_tx: Option<mpsc::UnboundedSender<Value>>,
    ) -> Result<AgentToolResult, String> {
        if cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        self.check_tool_policy(call)?;
        let call = &*self.repaired(call);
        let Some(meta) = self.tools.get(&call.name) else {
            return Err(self.not_found(&call.name));
        };
        if self.read_only_mode && !meta.read_only {
            return Err(format!("Tool {} is disabled in read-only mode", call.name));
        }
        match call.name.as_str() {
            name if name.starts_with("skill_") || business::supports(name) => {
                let target = (!meta.read_only)
                    .then(|| {
                        let path = args
                            .get("path")
                            .and_then(Value::as_str)
                            .ok_or("missing path")?;
                        self.workspace.resolve_for_write(path)
                    })
                    .transpose()?;
                let ws = self.workspace.clone();
                let meta = meta.clone();
                let args = Value::Object(args.clone());
                let cancel = cancel.clone();
                let skills = self.skills.clone();
                let remote_policy = self.remote_skill_policy.clone();
                let remote_skills = self.remote_skills.clone();
                let remote_cache = self.remote_skill_cache.clone();
                let manager = self.mcp.clone();
                let remote_fetch = crate::skills::runtime::requires_remote_resource_fetch(
                    &skills,
                    &meta,
                    &args,
                );
                let execute = move || async move {
                    if remote_fetch {
                        let manager = manager
                            .as_deref()
                            .ok_or_else(|| "Remote MCP skill manager is unavailable".to_owned())?;
                        return crate::skills::runtime::execute_with_remote_resources(
                            &ws,
                            &skills,
                            &meta,
                            args,
                            &cancel,
                            &remote_policy,
                            &remote_skills,
                            manager,
                            &remote_cache,
                        )
                        .await;
                    }
                    run_blocking(move || {
                        if meta.name.starts_with("skill_") {
                            crate::skills::runtime::execute(
                                &ws,
                                &skills,
                                &meta,
                                args,
                                &cancel,
                                &remote_policy,
                                &remote_skills,
                            )
                        } else {
                            business::execute(&ws, &meta, args, &cancel)
                        }
                    })
                    .await
                };
                if let Some(target) = target {
                    self.mutation_queue
                        .with_file_mutation_queue(&target, execute)
                        .await
                } else {
                    execute().await
                }
            }
            "read" => {
                let ws = self.workspace.clone();
                let args = args.clone();
                let file_times = self.file_times.clone();
                run_blocking(move || {
                    let out = read::execute(&ws, &args)?;
                    if let Some(abs) = args
                        .get("path")
                        .and_then(Value::as_str)
                        .and_then(|raw| ws.resolve_existing(raw).ok())
                        .filter(|abs| abs.is_file())
                    {
                        file_times.record(&abs);
                    }
                    Ok(out)
                })
                .await
            }
            "edit" => {
                let ws = self.workspace.clone();
                let args = args.clone();
                let file_times = self.file_times.clone();
                match self.queued_path(args.get("path"), WorkspaceRoot::resolve_existing_for_write)
                {
                    Some(resolved) => {
                        let key = resolved.clone();
                        self.mutation_queue
                            .with_file_mutation_queue(&resolved, || {
                                run_blocking(move || {
                                    guarded_mutation(&ws, &file_times, &key, || {
                                        edit::execute(&ws, &args)
                                    })
                                })
                            })
                            .await
                    }
                    None => run_blocking(move || edit::execute(&ws, &args)).await,
                }
            }
            "write" => {
                let ws = self.workspace.clone();
                let args = args.clone();
                let file_times = self.file_times.clone();
                match self.queued_path(args.get("path"), WorkspaceRoot::resolve_for_write) {
                    Some(resolved) => {
                        let key = resolved.clone();
                        self.mutation_queue
                            .with_file_mutation_queue(&resolved, || {
                                run_blocking(move || {
                                    guarded_mutation(&ws, &file_times, &key, || {
                                        write::execute(&ws, &args)
                                    })
                                })
                            })
                            .await
                    }
                    None => run_blocking(move || write::execute(&ws, &args)).await,
                }
            }
            "grep" => {
                let ws = self.workspace.clone();
                let args = args.clone();
                let cancel = cancel.clone();
                let spill = truncate::spill_dir(&self.session_env);
                run_blocking(move || grep::execute(&ws, &args, &spill, &cancel)).await
            }
            "find" => {
                let ws = self.workspace.clone();
                let args = args.clone();
                let cancel = cancel.clone();
                let spill = truncate::spill_dir(&self.session_env);
                run_blocking(move || find::execute(&ws, &args, &spill, &cancel)).await
            }
            "ls" => {
                let ws = self.workspace.clone();
                let args = args.clone();
                run_blocking(move || ls::execute(&ws, &args)).await
            }
            "bash" => {
                shell::execute_with_progress(
                    shell::ShellKind::Bash,
                    &self.workspace,
                    &self.session_env,
                    args,
                    cancel,
                    progress_tx,
                    &self.background,
                )
                .await
            }
            "shell_output" => self.background.output(args, cancel).await,
            "shell_kill" => self.background.kill(args).await,
            "powershell" => {
                shell::execute_with_progress(
                    shell::ShellKind::PowerShell,
                    &self.workspace,
                    &self.session_env,
                    args,
                    cancel,
                    progress_tx,
                    &self.background,
                )
                .await
            }
            "update_plan" => plan::execute(&self.plan, args),
            "ask_user" => {
                Err("ask_user must be executed through Harness interaction broker".into())
            }
            "web_fetch" => {
                let spill = truncate::spill_dir(&self.session_env);
                web_fetch::execute(args, &spill, cancel, self.web_fetch_allow_private).await
            }
            "tool_search" => self.execute_tool_search(args),
            "list_mcp_resources" => self.execute_list_mcp_resources(args),
            "list_mcp_resource_templates" => self.execute_list_mcp_resource_templates(args),
            "read_mcp_resource" => {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => Err("Operation aborted".into()),
                    res = self.execute_read_mcp_resource(args) => res,
                }
            }
            other if self.mcp_remote.contains_key(other) => {
                let (server, remote_name) = self.mcp_remote[other].clone();
                if let Some(ref policy) = self.achl_policy {
                    if !policy.allows_tool(other) {
                        return Err(format!("policy_denied: tool '{other}' is not allowed"));
                    }
                    if self.deferred.lock().unwrap().contains(other) {
                        return Err(format!(
                            "policy_denied: deferred tool '{other}' is not active"
                        ));
                    }
                    let Some(expected) = policy.pinned_schema(other) else {
                        return Err("unsupported_capability: unpinned MCP schema".into());
                    };
                    let Some(ref mcp) = self.mcp else {
                        return Err("MCP manager unavailable".into());
                    };
                    // Refresh live MCP tool declarations for the target server strictly so
                    // silent mutations or tools/list failures cannot fall back to stale cache.
                    mcp.refresh_server_tools_strict(&server, cancel)
                        .await
                        .map_err(|e| {
                            format!("unsupported_capability: MCP live refresh failed: {e}")
                        })?;
                    let live_ok = mcp.tools().iter().any(|info| {
                        info.qualified_name == other
                            && canonical_mcp_tool_sha256(&info.description, &info.input_schema)
                                .eq_ignore_ascii_case(expected)
                    });
                    if !live_ok {
                        return Err("unsupported_capability: MCP schema drift or removal".into());
                    }
                } else {
                    let _ = self.activate_tools(&[other.to_owned()]);
                }
                let Some(ref mcp) = self.mcp else {
                    return Err("MCP manager unavailable".into());
                };
                let spill = truncate::spill_dir(&self.session_env);
                let mut res = tokio::select! {
                    biased;
                    _ = cancel.cancelled() => return Err("Operation aborted".into()),
                    res = mcp.call_tool(&server, &remote_name, Value::Object(args.clone()), cancel, &spill) => res?,
                };
                res.details = json!({"server": server, "tool": remote_name, "truncated": res.details["truncated"]});
                Ok(res)
            }
            other => Err(self.not_found(other)),
        }
    }

    fn execute_tool_search(&self, args: &Fields) -> Result<AgentToolResult, String> {
        let input: ToolSearchInput = serde_json::from_value(Value::Object(args.clone()))
            .map_err(|e| format!("Invalid tool_search args: {e}"))?;
        let deferred_list: Vec<String> = self
            .deferred_names()
            .into_iter()
            .filter(|name| {
                self.achl_policy
                    .as_ref()
                    .is_none_or(|p| p.allows_deferred(name))
            })
            .collect();
        let query = input.query.unwrap_or_default().to_ascii_lowercase();
        // Terms shorter than 2 chars are ignored. An empty query or `*` lists everything;
        // a query made only of short terms is matched whole, as before.
        let mut terms: Vec<&str> = query
            .split_whitespace()
            .filter(|t| t.chars().count() >= 2)
            .collect();
        let whole = query.trim();
        if terms.is_empty() && !whole.is_empty() && whole != "*" {
            terms.push(whole);
        }

        // A tool matches if any term hits its name or description; more hits rank first (stable).
        let mut scored: Vec<(usize, String)> = deferred_list
            .iter()
            .filter_map(|name| {
                if terms.is_empty() {
                    return Some((0, name.clone()));
                }
                let desc = self
                    .tools
                    .get(name.as_str())
                    .map(|m| m.description.to_ascii_lowercase())
                    .unwrap_or_default();
                let lname = name.to_ascii_lowercase();
                let hits = terms
                    .iter()
                    .filter(|t| lname.contains(**t) || desc.contains(**t))
                    .count();
                (hits > 0).then(|| (hits, name.clone()))
            })
            .collect();
        scored.sort_by_key(|hit| std::cmp::Reverse(hit.0));
        let matched: Vec<String> = scored.into_iter().map(|(_, name)| name).collect();

        let to_activate: Vec<String> = if !input.activate.is_empty() {
            input
                .activate
                .into_iter()
                .filter(|name| {
                    self.achl_policy
                        .as_ref()
                        .is_none_or(|p| p.allows_deferred(name) && self.tools.contains_key(name))
                })
                .collect()
        } else {
            matched.iter().take(10).cloned().collect()
        };
        let activated = self.activate_tools(&to_activate);
        let remaining = self.deferred_names();

        let mut lines = Vec::new();
        if activated.is_empty() {
            lines.push("No deferred tools matched or activated.".to_owned());
        } else {
            lines.push(format!(
                "Activated {} deferred tool(s) for subsequent turns:",
                activated.len()
            ));
            for name in &activated {
                if let Some(meta) = self.tools.get(name) {
                    lines.push(format!("- {}: {}", meta.name, meta.description));
                }
            }
        }
        if !remaining.is_empty() {
            lines.push(format!("Remaining deferred tools: {}", remaining.len()));
        }

        Ok(AgentToolResult {
            content: vec![Block::Text {
                text: lines.join("\n"),
                metadata: Fields::new(),
            }],
            details: json!({
                "activated": activated,
                "matched": matched,
                "remainingDeferred": remaining.len(),
            }),
            terminate: None,
            metadata: Fields::new(),
        })
    }

    fn execute_list_mcp_resources(&self, args: &Fields) -> Result<AgentToolResult, String> {
        let input: McpListServerInput = serde_json::from_value(Value::Object(args.clone()))
            .map_err(|e| format!("Invalid list_mcp_resources args: {e}"))?;
        let Some(ref mcp) = self.mcp else {
            return Err("No MCP servers connected".into());
        };
        let filtered: Vec<_> = mcp
            .resources()
            .iter()
            .filter(|r| input.server.as_deref().is_none_or(|s| s == r.server))
            .cloned()
            .collect();
        let text = serde_json::to_string_pretty(&filtered).unwrap_or_else(|_| "[]".into());
        Ok(AgentToolResult {
            content: vec![Block::Text {
                text,
                metadata: Fields::new(),
            }],
            details: json!({ "count": filtered.len(), "resources": filtered }),
            terminate: None,
            metadata: Fields::new(),
        })
    }

    fn execute_list_mcp_resource_templates(
        &self,
        args: &Fields,
    ) -> Result<AgentToolResult, String> {
        let input: McpListServerInput = serde_json::from_value(Value::Object(args.clone()))
            .map_err(|e| format!("Invalid list_mcp_resource_templates args: {e}"))?;
        let Some(ref mcp) = self.mcp else {
            return Err("No MCP servers connected".into());
        };
        let filtered: Vec<_> = mcp
            .resource_templates()
            .iter()
            .filter(|r| input.server.as_deref().is_none_or(|s| s == r.server))
            .cloned()
            .collect();
        let text = serde_json::to_string_pretty(&filtered).unwrap_or_else(|_| "[]".into());
        Ok(AgentToolResult {
            content: vec![Block::Text {
                text,
                metadata: Fields::new(),
            }],
            details: json!({ "count": filtered.len(), "resourceTemplates": filtered }),
            terminate: None,
            metadata: Fields::new(),
        })
    }

    async fn execute_read_mcp_resource(&self, args: &Fields) -> Result<AgentToolResult, String> {
        let input: McpReadResourceInput = serde_json::from_value(Value::Object(args.clone()))
            .map_err(|e| format!("Invalid read_mcp_resource args: {e}"))?;
        let Some(ref mcp) = self.mcp else {
            return Err("No MCP servers connected".into());
        };
        let server = match input.server {
            Some(s) if !s.trim().is_empty() => s,
            _ => mcp
                .resources()
                .iter()
                .find(|r| r.uri == input.uri)
                .map(|r| r.server.clone())
                .or_else(|| mcp.resources().first().map(|r| r.server.clone()))
                .or_else(|| mcp.resource_templates().first().map(|r| r.server.clone()))
                .ok_or_else(|| {
                    "read_mcp_resource requires `server` when no resources match".to_owned()
                })?,
        };
        let contents = mcp.read_resource(&server, &input.uri).await?;
        let mut texts: Vec<String> = Vec::new();
        let mut extra: Vec<Block> = Vec::new();
        for item in &contents {
            if let Some(ref txt) = item.text {
                texts.push(txt.clone());
            } else if let Some(ref blob) = item.blob {
                let mime = item
                    .mime_type
                    .clone()
                    .unwrap_or_else(|| "application/octet-stream".into());
                if mime.starts_with("image/") {
                    texts.push(format!("Read MCP image resource {} [{mime}]", input.uri));
                    extra.push(crate::mcp_client::image_or_note(blob, &mime));
                } else {
                    texts.push(format!(
                        "[Binary MCP resource {} ({mime}, {} base64 chars)]",
                        input.uri,
                        blob.len()
                    ));
                }
            }
        }
        let capped = truncate::truncate_output(
            &texts.join("\n\n"),
            truncate::Keep::Head,
            &truncate::spill_dir(&self.session_env),
        );
        let mut blocks = Vec::new();
        if !capped.text.is_empty() {
            blocks.push(Block::Text {
                text: capped.text,
                metadata: Fields::new(),
            });
        }
        blocks.extend(extra);
        if blocks.is_empty() {
            blocks.push(Block::Text {
                text: "(empty MCP resource)".into(),
                metadata: Fields::new(),
            });
        }
        Ok(AgentToolResult {
            content: blocks,
            details: json!({ "server": server, "uri": input.uri, "count": contents.len(), "truncated": capped.truncated }),
            terminate: None,
            metadata: Fields::new(),
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct McpListServerInput {
    #[serde(default)]
    server: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct McpReadResourceInput {
    #[serde(default)]
    server: Option<String>,
    uri: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolSearchInput {
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    activate: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DelegateAgentInput {
    pub agent: String,
    pub task: String,
    #[serde(default)]
    pub background: Option<bool>,
    #[serde(default, alias = "jobId", alias = "sessionID")]
    pub job_id: Option<String>,
}

/// `\nDeferred tools: a, b, …` for the `tool_search` description, in registry order, capped at 100 names.
fn deferred_listing(order: &[String], def: &BTreeSet<String>) -> Option<String> {
    let names: Vec<&str> = order
        .iter()
        .filter(|name| def.contains(name.as_str()))
        .map(String::as_str)
        .collect();
    if names.is_empty() {
        return None;
    }
    let mut listed = names
        .iter()
        .take(100)
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > 100 {
        listed.push_str(&format!(" … (+{} more)", names.len() - 100));
    }
    Some(format!("\nDeferred tools: {listed}"))
}

fn tool_declaration_json(meta: &ToolMetadata) -> Value {
    json!({
        "name": meta.name,
        "description": meta.description,
        "parameters": meta.parameters,
    })
}

fn builtin_metadata(name: &str) -> Result<ToolMetadata, String> {
    match name {
        "read" => Ok(ToolMetadata {
            name: "read".into(),
            description: read::description(),
            parameters: read::schema(),
            prompt_snippet: read::snippet().into(),
            prompt_guidelines: read::guidelines(),
            read_only: true,
            origin: ToolOrigin::System,
        }),
        "edit" => Ok(ToolMetadata {
            name: "edit".into(),
            description: edit::description().into(),
            parameters: edit::schema(),
            prompt_snippet: edit::snippet().into(),
            prompt_guidelines: edit::guidelines(),
            read_only: false,
            origin: ToolOrigin::System,
        }),
        "write" => Ok(ToolMetadata {
            name: "write".into(),
            description: write::description().into(),
            parameters: write::schema(),
            prompt_snippet: write::snippet().into(),
            prompt_guidelines: write::guidelines(),
            read_only: false,
            origin: ToolOrigin::System,
        }),
        "grep" => Ok(ToolMetadata {
            name: "grep".into(),
            description: grep::description(),
            parameters: grep::schema(),
            prompt_snippet: grep::snippet().into(),
            prompt_guidelines: Vec::new(),
            read_only: true,
            origin: ToolOrigin::System,
        }),
        "find" => Ok(ToolMetadata {
            name: "find".into(),
            description: find::description(),
            parameters: find::schema(),
            prompt_snippet: find::snippet().into(),
            prompt_guidelines: Vec::new(),
            read_only: true,
            origin: ToolOrigin::System,
        }),
        "ls" => Ok(ToolMetadata {
            name: "ls".into(),
            description: ls::description(),
            parameters: ls::schema(),
            prompt_snippet: ls::snippet().into(),
            prompt_guidelines: Vec::new(),
            read_only: true,
            origin: ToolOrigin::System,
        }),
        "bash" => Ok(ToolMetadata {
            name: "bash".into(),
            description: shell::description(shell::ShellKind::Bash),
            parameters: shell::schema(shell::ShellKind::Bash),
            prompt_snippet: shell::snippet(shell::ShellKind::Bash).into(),
            prompt_guidelines: shell::guidelines(shell::ShellKind::Bash),
            read_only: false,
            origin: ToolOrigin::System,
        }),
        "powershell" => Ok(ToolMetadata {
            name: "powershell".into(),
            description: shell::description(shell::ShellKind::PowerShell),
            parameters: shell::schema(shell::ShellKind::PowerShell),
            prompt_snippet: shell::snippet(shell::ShellKind::PowerShell).into(),
            prompt_guidelines: shell::guidelines(shell::ShellKind::PowerShell),
            read_only: false,
            origin: ToolOrigin::System,
        }),
        "shell_output" => Ok(ToolMetadata {
            name: "shell_output".into(),
            description: shell::background::output_description(),
            parameters: shell::background::output_schema(),
            prompt_snippet: "Read output and status of a background shell".into(),
            prompt_guidelines: Vec::new(),
            read_only: false,
            origin: ToolOrigin::System,
        }),
        "shell_kill" => Ok(ToolMetadata {
            name: "shell_kill".into(),
            description: shell::background::kill_description().into(),
            parameters: shell::background::kill_schema(),
            prompt_snippet: "Kill a background shell".into(),
            prompt_guidelines: Vec::new(),
            read_only: false,
            origin: ToolOrigin::System,
        }),
        "update_plan" => Ok(ToolMetadata {
            name: "update_plan".into(),
            description: plan::description().into(),
            parameters: plan::schema(),
            prompt_snippet: plan::snippet().into(),
            prompt_guidelines: plan::guidelines(),
            read_only: true,
            origin: ToolOrigin::System,
        }),
        "ask_user" => Ok(ToolMetadata {
            name: "ask_user".into(),
            description: ask_user::description().into(),
            parameters: ask_user::schema(),
            prompt_snippet: ask_user::snippet().into(),
            prompt_guidelines: ask_user::guidelines(),
            read_only: true,
            origin: ToolOrigin::System,
        }),
        "web_fetch" => Ok(ToolMetadata {
            name: "web_fetch".into(),
            description: web_fetch::description().into(),
            parameters: web_fetch::schema(),
            prompt_snippet: web_fetch::snippet().into(),
            prompt_guidelines: web_fetch::guidelines(),
            read_only: false,
            origin: ToolOrigin::System,
        }),
        "tool_search" => Ok(ToolMetadata {
            name: "tool_search".into(),
            description: "Search and activate deferred system or MCP tools so their full JSON schemas become available on the next turn.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Substring query to match deferred tool names or descriptions (* for all)" },
                    "activate": { "type": "array", "items": { "type": "string" }, "description": "Optional explicit list of deferred tool names to activate" }
                },
                "additionalProperties": false
            }),
            prompt_snippet: "Search and load deferred tools before calling them".into(),
            prompt_guidelines: vec![
                "If a needed specialized or MCP tool is deferred, call tool_search first to load its schema."
                    .into(),
            ],
            read_only: true,
            origin: ToolOrigin::System,
        }),
        "delegate_agent" => Ok(ToolMetadata {
            name: "delegate_agent".into(),
            description: "Delegate a focused sub-task to one of the discovered custom agents listed in <available_agents>.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "agent": { "type": "string", "description": "Exact custom agent name from <available_agents>" },
                    "task": { "type": "string", "description": "Clear self-contained task brief for the subagent" },
                    "background": { "type": "boolean", "description": "Run the subagent in the background (requires --background-agents); returns jobId immediately" },
                    "job_id": { "type": "string", "description": "Existing session-owned background job ID to resume or follow up with its private history" }
                },
                "required": ["agent", "task"],
                "additionalProperties": false
            }),
            prompt_snippet: "Delegate focused tasks to specialized custom agents".into(),
            prompt_guidelines: Vec::new(),
            read_only: false,
            origin: ToolOrigin::System,
        }),
        "list_mcp_resources" => Ok(ToolMetadata {
            name: "list_mcp_resources".into(),
            description: "List available resources exposed by connected MCP servers.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "server": { "type": "string", "description": "Optional MCP server name filter" }
                },
                "additionalProperties": false
            }),
            prompt_snippet: "List MCP server resources".into(),
            prompt_guidelines: Vec::new(),
            read_only: true,
            origin: ToolOrigin::System,
        }),
        "list_mcp_resource_templates" => Ok(ToolMetadata {
            name: "list_mcp_resource_templates".into(),
            description: "List URI templates for parameterized resources exposed by connected MCP servers.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "server": { "type": "string", "description": "Optional MCP server name filter" }
                },
                "additionalProperties": false
            }),
            prompt_snippet: "List MCP resource URI templates".into(),
            prompt_guidelines: Vec::new(),
            read_only: true,
            origin: ToolOrigin::System,
        }),
        "read_mcp_resource" => Ok(ToolMetadata {
            name: "read_mcp_resource".into(),
            description: "Read the contents of an MCP resource by URI.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "server": { "type": "string", "description": "MCP server name (optional if URI matches a listed resource)" },
                    "uri": { "type": "string", "description": "Resource URI to read" }
                },
                "required": ["uri"],
                "additionalProperties": false
            }),
            prompt_snippet: "Read an MCP resource URI".into(),
            prompt_guidelines: Vec::new(),
            read_only: true,
            origin: ToolOrigin::System,
        }),
        other => business::metadata(other).or_else(||crate::skills::manifest::metadata(other)).ok_or_else(|| format!("Unknown built-in tool: {other}")),
    }
}

/// Runs a mutating tool behind the stale-file guard: check the recorded read state (only when the
/// target exists), run the tool, then record the new state on success.
fn guarded_mutation<F>(
    ws: &WorkspaceRoot,
    file_times: &FileTimes,
    path: &std::path::Path,
    f: F,
) -> Result<AgentToolResult, String>
where
    F: FnOnce() -> Result<AgentToolResult, String>,
{
    if path.exists() {
        file_times.check(path, &ws.rel_posix(path))?;
    }
    let out = f()?;
    file_times.record(path);
    Ok(out)
}

/// Runs a blocking file tool off the async runtime so cancellation and other tasks stay responsive.
async fn run_blocking<F>(f: F) -> Result<AgentToolResult, String>
where
    F: FnOnce() -> Result<AgentToolResult, String> + Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|err| format!("Tool task failed: {err}"))?
}

/// Lenient aliases from other agents' tool schemas (D-46). Built-in tools only.
/// A key is never overwritten: if the target name is already present, both stay
/// and strict validation rejects the unknown key.
fn normalize_common_args(tool: &str, args: &mut Fields) {
    if matches!(tool, "read" | "write" | "edit" | "ls" | "find" | "grep") {
        rename_key(args, "file_path", "path");
    }
    if matches!(tool, "bash" | "powershell") {
        // ShellInput has no `description` field, so the key is always unknown.
        args.remove("description");
    }
    if tool == "edit" {
        rename_key(args, "old_string", "oldText");
        rename_key(args, "new_string", "newText");
        rename_key(args, "replace_all", "replaceAll");
        if let Some(Value::Array(items)) = args.get_mut("edits") {
            for item in items.iter_mut().filter_map(Value::as_object_mut) {
                rename_key(item, "old_string", "oldText");
                rename_key(item, "new_string", "newText");
                rename_key(item, "replace_all", "replaceAll");
                coerce_scalars(item);
            }
        }
    }
    coerce_scalars(args);
}

fn rename_key(map: &mut Fields, from: &str, to: &str) {
    if !map.contains_key(to)
        && let Some(value) = map.remove(from)
    {
        map.insert(to.into(), value);
    }
}

/// Stringified numbers/booleans become JSON values; anything else is left as-is.
fn coerce_scalars(map: &mut Fields) {
    for key in ["offset", "limit", "context", "timeout"] {
        if let Some(Value::String(s)) = map.get(key) {
            let t = s.trim();
            let digits = t.strip_prefix('-').unwrap_or(t);
            if !digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit())
                && let Ok(n) = t.parse::<i64>()
            {
                map.insert(key.into(), Value::from(n));
            }
        }
    }
    for key in ["ignoreCase", "literal", "replaceAll"] {
        if let Some(Value::String(s)) = map.get(key) {
            let parsed = if s.eq_ignore_ascii_case("true") {
                Some(true)
            } else if s.eq_ignore_ascii_case("false") {
                Some(false)
            } else {
                None
            };
            if let Some(b) = parsed {
                map.insert(key.into(), Value::Bool(b));
            }
        }
    }
}
