//! Stateful coding-agent harness (turn loop, tools, skills, MCP, and session management).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use futures_util::future::join_all;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::adaptive::activity::AdaptiveActivity;
pub use crate::adaptive::metrics::{SharedBudget, reserve};
use crate::agent::cache_stats::{CacheStatsSummary, compute_cache_stats};
use crate::agent::events::EventStream;
use crate::agent::hooks::{HookEvent, Hooks, MAX_STOP_CONTINUATIONS};
use crate::agent::instructions::{ContextFile, MAX_CONTEXT_FILE_BYTES, load_project_context_files};
use crate::agent::interactions::{
    InteractionBroker, PermissionDecision, PermissionMode, PermissionStateSnapshot,
    build_permission_request,
};
use crate::agent::jobs::{JobCompletion, JobManager, JobRecord, JobState};
use crate::agent::prompt::{
    BuildSystemPromptOptions, PromptTemplate, SystemPromptModel, build_system_prompt,
    build_system_prompt_state, collect_env_extra, expand_prompt_template,
    load_prompt_templates_with_diagnostics,
};
use crate::agent::skills::{
    DiagnosticKind, MAX_SKILL_DESCRIPTIONS_CHARS, ResourceDiagnostic, Skill, expand_skill_command,
    load_skills, skills_over_budget,
};
use crate::agent::subagents::{
    CustomAgent, load_custom_agents_with_diagnostics, normalize_agent_tool,
};
use crate::agent::tools::{ToolBlock, ToolExecutionMode, ToolResultPatch, Tools};
use crate::agent::trust::{DefaultProjectTrust, ProjectTrustDecisionInfo, resolve_project_trust};
use crate::agent::turn::{Agent, Decision, run_agent_loop, run_agent_loop_continue};
use crate::agent::types::{
    AgentContext, AgentEvent, AgentToolResult, Block, Fields, Message, StopReason, ToolCall,
    UserContent,
};
use crate::agent::usage::{Usage, UsageTotals, add_usage_to_totals, create_usage_totals};
use crate::mcp_client::{
    McpManager, McpPromptInfo, McpResourceInfo, McpResourceTemplateInfo, McpServerConfig,
    McpServerNotification, McpServerStatus, discover_mcp_configs,
};
use crate::provider::{ModelProvider, ModelSpec, ProviderRequest, is_context_overflow};
use crate::session::{
    CompactionResult, ContextBreakdown, ContextCategoryBreakdown, ContextItemDetail, InboxJournal,
    Recovery, SessionHeader, SessionJournal, SessionLock, ToolJournalEntry, ToolJournalKey,
    apply_compaction_summary, canonical_args_sha256, compact_messages, estimate_context_tokens,
    estimate_json_tokens, estimate_text_tokens, format_messages_for_summarizer, load_session,
    select_compaction_split,
};
use crate::tools::ask_user;
use crate::tools::path::{WorkspaceRoot, clean_path};
use crate::tools::plan::CodingPlanState;
use crate::tools::shell::ShellSessionEnv;
use crate::tools::truncate::{Keep, spill_dir, truncate_output};
use crate::tools::{DelegateAgentInput, ToolOrigin, ToolRegistry};

static SHELL_OUT_SERIAL: AtomicU64 = AtomicU64::new(0);
static SESSION_ID_SERIAL: AtomicU64 = AtomicU64::new(0);

fn session_id_for_config(session_path: Option<&Path>) -> String {
    session_path
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| {
            format!(
                "session-{}-{}",
                std::process::id(),
                SESSION_ID_SERIAL.fetch_add(1, Ordering::Relaxed)
            )
        })
}

fn validate_background_agents_config(config: &HarnessConfig) -> Result<(), String> {
    if !config.background_agents {
        return Ok(());
    }
    if config.achl.is_some() {
        return Err("background agents are forbidden in ACHL mode".into());
    }
    if config.trust_override == Some(false) {
        return Err("background agents cannot be used with --untrusted".into());
    }
    if config.default_project_trust == DefaultProjectTrust::Never {
        return Err("background agents cannot be used when project trust is never".into());
    }
    if config.read_only {
        return Err("background agents cannot be used in read-only mode".into());
    }
    if config.lock_permissions {
        return Err("background agents cannot be used with lock_permissions".into());
    }
    if !config.command_wrapper.is_empty() {
        return Err("background agents cannot be used with command_wrapper".into());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum QueueMode {
    OneAtATime,
    All,
}

/// D-22: default cap on model turns per prompt (`--max-turns 0` = unlimited).
pub const DEFAULT_MAX_TURNS: usize = 200;

/// D-32: default model-turn budget for a delegated subagent (agent `max-turns` overrides it).
pub const DEFAULT_SUBAGENT_MAX_TURNS: usize = 25;

/// Clears the run-scoped skill grants on every exit path.
struct RunGrantsGuard(InteractionBroker);

impl Drop for RunGrantsGuard {
    fn drop(&mut self) {
        self.0.clear_run_grants();
    }
}

#[derive(Clone, Debug)]
pub struct HarnessConfig {
    pub cwd: PathBuf,
    pub agent_dir: Option<PathBuf>,
    pub skill_paths: Vec<PathBuf>,
    pub prompt_paths: Vec<PathBuf>,
    pub include_default_skills: bool,
    pub load_instructions: bool,
    pub custom_prompt: Option<String>,
    pub append_system_prompt: Option<String>,
    pub selected_tools: Vec<String>,
    pub read_only: bool,
    pub allow_outside_cwd: bool,
    pub model: SystemPromptModel,
    pub thinking_level: String,
    pub context_window: u64,
    pub auto_compaction: bool,
    pub auto_compact_threshold: Option<u64>,
    pub autocompact_buffer: Option<u64>,
    pub custom_agent_paths: Vec<PathBuf>,
    pub mcp_servers: Vec<McpServerConfig>,
    pub auto_discover_mcp: bool,
    pub trusted_skill_servers: Vec<String>,
    pub deferred_tools: Vec<String>,
    /// Opt-in flag enabling resumable background `delegate_agent` children (`--background-agents`).
    pub background_agents: bool,
    pub session_path: Option<PathBuf>,
    pub max_turns: Option<usize>,
    pub steering_mode: QueueMode,
    pub follow_up_mode: QueueMode,
    pub tool_execution_mode: ToolExecutionMode,
    pub default_project_trust: DefaultProjectTrust,
    pub trust_override: Option<bool>,
    pub permission_mode: PermissionMode,
    pub non_interactive: bool,
    /// Operator ceiling (wss-serve `--lock-permissions`): remote clients cannot change permission mode or workspace trust.
    pub lock_permissions: bool,
    pub cost_cache_read_per_m: f64,
    /// Secret-looking env var names bash children may still inherit (`--shell-env NAME`).
    pub shell_env_passthrough: Vec<String>,
    /// D-76: argv prefix put in front of every shell, hook and stdio MCP process (`wss-serve
    /// --client-wrapper`); empty = spawn directly.
    pub command_wrapper: Vec<String>,
    /// D-76: per-client sessions dir (`wss-serve` token names); overrides the default lookup.
    pub sessions_dir: Option<PathBuf>,
    /// Verified immutable ACHL disposable execution launch (`None` = standard agent behavior).
    pub achl: Option<Arc<crate::achl::VerifiedLaunch>>,
    pub adaptive: Option<crate::adaptive::Adaptive>,
}

impl HarnessConfig {
    /// Where `load_session`/`save_session` look: the per-client override, else
    /// dirname(`--session`), else `<agent-dir | ~/.agent>/sessions`.
    pub fn base_sessions_dir(&self) -> Option<PathBuf> {
        if let Some(d) = &self.sessions_dir {
            return Some(d.clone());
        }
        if let Some(parent) = self.session_path.as_deref().and_then(Path::parent) {
            let parent = if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            };
            return Some(parent.to_path_buf());
        }
        let base = self
            .agent_dir
            .clone()
            .or_else(|| crate::agent::skills::user_home_dir().map(|h| h.join(".agent")))?;
        Some(base.join("sessions"))
    }
}

impl Default for HarnessConfig {
    fn default() -> Self {
        Self {
            cwd: PathBuf::from("."),
            agent_dir: None,
            skill_paths: Vec::new(),
            prompt_paths: Vec::new(),
            include_default_skills: true,
            load_instructions: true,
            custom_prompt: None,
            append_system_prompt: None,
            selected_tools: Vec::new(),
            read_only: false,
            allow_outside_cwd: false,
            model: SystemPromptModel {
                id: "default".into(),
                name: "default".into(),
                provider: "openai-compatible".into(),
            },
            thinking_level: "off".into(),
            context_window: 128_000,
            auto_compaction: true,
            auto_compact_threshold: None,
            autocompact_buffer: None,
            custom_agent_paths: Vec::new(),
            mcp_servers: Vec::new(),
            auto_discover_mcp: true,
            trusted_skill_servers: Vec::new(),
            deferred_tools: Vec::new(),
            background_agents: false,
            session_path: None,
            max_turns: Some(DEFAULT_MAX_TURNS),
            steering_mode: QueueMode::OneAtATime,
            follow_up_mode: QueueMode::OneAtATime,
            tool_execution_mode: ToolExecutionMode::Parallel,
            default_project_trust: DefaultProjectTrust::Always,
            trust_override: None,
            permission_mode: PermissionMode::Bypass,
            non_interactive: false,
            lock_permissions: false,
            cost_cache_read_per_m: 0.0,
            shell_env_passthrough: Vec::new(),
            command_wrapper: Vec::new(),
            sessions_dir: None,
            achl: None,
            adaptive: None,
        }
    }
}

/// D-76: `command args` of every stdio MCP server becomes `<wrapper...> command args`.
fn wrap_stdio_servers(mut cfgs: Vec<McpServerConfig>, wrapper: &[String]) -> Vec<McpServerConfig> {
    use crate::mcp_client::McpTransportConfig;
    if let Some((prog, rest)) = wrapper.split_first() {
        for c in &mut cfgs {
            if let McpTransportConfig::Stdio { command, args, .. } = &mut c.transport {
                let mut a = rest.to_vec();
                a.push(std::mem::replace(command, prog.clone()));
                a.append(args);
                *args = a;
            }
        }
    }
    cfgs
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlashCommandInfo {
    pub name: String,
    pub description: String,
    pub source: String,
    pub file_path: PathBuf,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessUsageSummary {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub cost: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AchlRunMetrics {
    pub turns: u64,
    pub tool_calls: u64,
    pub invalid_calls: u64,
    #[serde(default)]
    pub retries: u64,
    pub repairs: u64,
    pub usage_known: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessStateSnapshot {
    pub model: SystemPromptModel,
    pub thinking_level: String,
    pub is_streaming: bool,
    pub auto_compaction: bool,
    pub message_count: usize,
    pub estimated_tokens: u64,
    pub context_window: u64,
    pub pending_tool_calls: Vec<String>,
    pub pending_steering: usize,
    pub pending_follow_up: usize,
    pub turns: usize,
    pub error_message: Option<String>,
    pub usage: HarnessUsageSummary,
    pub cache_stats: CacheStatsSummary,
    pub tool_execution_mode: ToolExecutionMode,
    pub project_trust: ProjectTrustDecisionInfo,
    pub permission_mode: PermissionMode,
    pub bypass_permissions: bool,
    pub allowed_tools: Vec<String>,
    pub allowed_commands: Vec<crate::agent::interactions::AllowedCommand>,
    pub pending_interactions: usize,
    pub mcp_resources_count: usize,
    pub mcp_prompts_count: usize,
    pub mcp_servers: Vec<McpServerStatus>,
    pub mcp_diagnostics: Vec<String>,
    pub plan: CodingPlanState,
    pub context: ContextBreakdown,
    /// Bare file name of `config.session_path` (D-19); `None` when no session is configured.
    pub session_file: Option<String>,
    /// D-22: the last run was stopped by the `max_turns` cap.
    pub max_turns_reached: bool,
    /// Bounded numeric/boolean counters for ACHL projection (`None` in non-ACHL mode).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub achl_metrics: Option<AchlRunMetrics>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessInspection {
    pub cwd: PathBuf,
    pub read_only: bool,
    pub instructions: Vec<PathBuf>,
    pub skills: Vec<Skill>,
    pub custom_agents: Vec<CustomAgent>,
    pub mcp_instructions: Vec<(String, String)>,
    pub mcp_resources: Vec<McpResourceInfo>,
    pub mcp_resource_templates: Vec<McpResourceTemplateInfo>,
    pub mcp_prompts: Vec<McpPromptInfo>,
    pub diagnostics: Vec<ResourceDiagnostic>,
    pub mcp_diagnostics: Vec<String>,
    pub mcp_servers: Vec<McpServerStatus>,
    pub prompt_templates: Vec<PromptTemplate>,
    pub tools: Vec<String>,
    pub deferred_tools: Vec<String>,
    pub tool_execution_mode: ToolExecutionMode,
    pub project_trust: ProjectTrustDecisionInfo,
    pub permission_mode: PermissionMode,
    pub bypass_permissions: bool,
    pub system_prompt: String,
    pub system_sections: Vec<(String, String)>,
    pub context: ContextBreakdown,
    /// Loaded hook commands per event name (D-73).
    pub hooks: std::collections::BTreeMap<String, usize>,
}

#[derive(Clone, Default)]
pub struct QueueHandle {
    inner: Arc<Mutex<(VecDeque<String>, VecDeque<String>)>>,
}

impl QueueHandle {
    pub fn steer(&self, text: impl Into<String>) {
        self.inner.lock().unwrap().0.push_back(text.into());
    }

    pub fn follow_up(&self, text: impl Into<String>) {
        self.inner.lock().unwrap().1.push_back(text.into());
    }

    pub fn clear(&self) -> (Vec<String>, Vec<String>) {
        let mut guard = self.inner.lock().unwrap();
        (guard.0.drain(..).collect(), guard.1.drain(..).collect())
    }

    pub fn counts(&self) -> (usize, usize) {
        let guard = self.inner.lock().unwrap();
        (guard.0.len(), guard.1.len())
    }

    fn drain_steering(&self, mode: QueueMode) -> Vec<Message> {
        let mut guard = self.inner.lock().unwrap();
        drain_queue(&mut guard.0, mode)
    }

    fn drain_follow_up(&self, mode: QueueMode) -> Vec<Message> {
        let mut guard = self.inner.lock().unwrap();
        drain_queue(&mut guard.1, mode)
    }
}

/// Atomically reserve one credit from a shared budget counter before spawning work.
pub fn try_reserve_credit(counter: &std::sync::atomic::AtomicUsize) -> bool {
    counter
        .try_update(Ordering::SeqCst, Ordering::SeqCst, |cur| cur.checked_sub(1))
        .is_ok()
}

/// Shared immutable ACHL attempt budget persisted across primary and repair prompts
/// within one disposable child process. Never written to disk.
#[derive(Clone, Debug)]
pub struct AchlRunBudget {
    pub remaining_turns: Arc<std::sync::atomic::AtomicUsize>,
    pub remaining_tool_calls: Arc<std::sync::atomic::AtomicUsize>,
    pub deadline_unix_secs: Option<u64>,
    pub failed_actions: Arc<Mutex<BTreeMap<(String, String), usize>>>,
    pub prompts_started: u64,
    pub max_prompts: u64,
    pub tool_calls_count: u64,
    pub invalid_calls_count: u64,
    pub retries: u64,
    pub usage_known: bool,
}

impl AchlRunBudget {
    pub fn new(turns: usize, tool_calls: Option<usize>, deadline_unix_secs: Option<u64>) -> Self {
        Self {
            remaining_turns: Arc::new(std::sync::atomic::AtomicUsize::new(turns)),
            remaining_tool_calls: Arc::new(std::sync::atomic::AtomicUsize::new(
                tool_calls.unwrap_or(usize::MAX),
            )),
            deadline_unix_secs,
            failed_actions: Arc::new(Mutex::new(BTreeMap::new())),
            prompts_started: 0,
            max_prompts: 2,
            tool_calls_count: 0,
            invalid_calls_count: 0,
            retries: 0,
            usage_known: true,
        }
    }

    pub fn reserve_request(
        &mut self,
        cancel: &CancellationToken,
        retry: bool,
    ) -> Result<(), String> {
        if cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        if self.is_expired() {
            cancel.cancel();
            return Err("deadline_expired: assignment TTL elapsed".into());
        }
        if !try_reserve_credit(&self.remaining_turns) {
            return Err("budget_exhausted: no remaining model turns".into());
        }
        if retry {
            self.retries = self.retries.saturating_add(1);
        }
        Ok(())
    }

    pub fn with_max_prompts(mut self, max_prompts: u64) -> Self {
        self.max_prompts = max_prompts;
        self
    }

    pub fn remaining_deadline(&self) -> Option<std::time::Duration> {
        let deadline = self.deadline_unix_secs?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if now >= deadline {
            Some(std::time::Duration::ZERO)
        } else {
            Some(std::time::Duration::from_secs(deadline - now))
        }
    }

    pub fn is_expired(&self) -> bool {
        let Some(deadline) = self.deadline_unix_secs else {
            return false;
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        now >= deadline
    }

    /// Record a failed tool call on unchanged inputs. Returns `true` when the 2nd identical
    /// failure is reached and the run should stop retrying that identical action.
    pub fn record_failure(&mut self, tool_name: &str, canonical_args: &str) -> bool {
        let mut guard = self.failed_actions.lock().unwrap();
        let entry = guard
            .entry((tool_name.to_owned(), canonical_args.to_owned()))
            .or_insert(0);
        *entry = entry.saturating_add(1);
        *entry >= 2
    }
}

pub struct Harness {
    config: HarnessConfig,
    workspace: WorkspaceRoot,
    shell_output_dir: PathBuf,
    shell_env: ShellSessionEnv,
    hooks: Arc<Hooks>,
    registry: ToolRegistry,
    context_files: Vec<ContextFile>,
    skills: Vec<Skill>,
    custom_agents: Vec<CustomAgent>,
    mcp_manager: Option<Arc<McpManager>>,
    mcp_configs: Vec<crate::mcp_client::McpServerConfig>,
    mcp_instructions: Vec<(String, String)>,
    mcp_diagnostics: Vec<String>,
    diagnostics: Vec<ResourceDiagnostic>,
    templates: Vec<PromptTemplate>,
    env_extra: Vec<String>,
    system_prompt: String,
    system_sections: Vec<(String, String)>,
    baseline_system: Message,
    messages: Vec<Message>,
    queues: QueueHandle,
    usage: UsageTotals,
    turns: usize,
    is_streaming: bool,
    pending_tool_calls: BTreeSet<String>,
    error_message: Option<String>,
    last_reported_input_tokens: Option<u64>,
    last_estimated_at_report: u64,
    project_trust: ProjectTrustDecisionInfo,
    interactions: InteractionBroker,
    compaction_indices: BTreeSet<usize>,
    /// D-22: the last run was cut short by `max_turns` while the model still wanted tool turns.
    max_turns_reached: bool,
    /// Shared immutable ACHL budget across primary + repair prompts (`None` in normal mode).
    achl_budget: Option<AchlRunBudget>,
    /// Shared integer-microdollar ledger attached across parent, subagents, adaptive calls, and retries.
    shared_budget: SharedBudget,
    /// Durable tool intent/result journal loaded from and persisted with the session.
    session_journal: SessionJournal,
    /// Checkpoint revision expected by this in-memory snapshot.
    session_revision: u64,
    /// Durable inbound command inbox loaded from and persisted with the session.
    session_inbox: InboxJournal,
    /// Stable session identifier used for job ownership and durable journaling.
    session_id: String,
    /// Session-scoped resumable background child job manager.
    jobs: JobManager,
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.jobs.cancel_all_now();
        let _ = std::fs::remove_dir_all(&self.shell_output_dir);
    }
}

impl Harness {
    pub fn new(mut config: HarnessConfig) -> Result<Self, String> {
        if let Some(launch) = &config.achl {
            if config.adaptive.is_some() {
                return Err("ACHL cannot use a local adaptive catalog".into());
            }
            config.session_path = None;
            config.sessions_dir = None;
            config.auto_discover_mcp = false;
            config.trusted_skill_servers.clear();
            config.mcp_servers = launch.mcp_servers().to_vec();
            config.deferred_tools = launch
                .deferred_tools()
                .iter()
                .filter(|t| !t.starts_with("mcp__"))
                .cloned()
                .collect();
            config.allow_outside_cwd = false;
            config.auto_compaction = false;
            config.lock_permissions = true;
            config.non_interactive = true;
            config.agent_dir = None;
            config.permission_mode = PermissionMode::Ask;
        }
        validate_background_agents_config(&config)?;
        let base_workspace = WorkspaceRoot::new(&config.cwd, !config.allow_outside_cwd)?;

        let (project_trust, trust_diags) = if config.achl.is_some() {
            (
                ProjectTrustDecisionInfo {
                    trusted: false,
                    source: "achl".into(),
                    has_project_resources: false,
                    gated_resources: Vec::new(),
                    store_path: None,
                },
                Vec::new(),
            )
        } else {
            resolve_project_trust(
                base_workspace.root(),
                config.agent_dir.as_deref(),
                config.trust_override,
                config.default_project_trust,
            )
        };
        let interactions = InteractionBroker::new(config.permission_mode, config.non_interactive);
        interactions.set_locked(config.lock_permissions);

        let mut context_files = if config.achl.is_none() && config.load_instructions {
            load_project_context_files(base_workspace.root(), config.agent_dir.as_deref())
        } else {
            Vec::new()
        };
        if !project_trust.trusted {
            context_files.retain(|f| !f.project);
        }
        let context_diags: Vec<ResourceDiagnostic> = context_files
            .iter()
            .filter_map(|f| {
                f.truncated_from.map(|n| ResourceDiagnostic {
                    kind: DiagnosticKind::Warning,
                    message: format!(
                        "instructions: {} is {n} bytes, truncated to {MAX_CONTEXT_FILE_BYTES}",
                        f.path.to_string_lossy().replace('\\', "/")
                    ),
                    path: f.path.clone(),
                })
            })
            .collect();

        let mut skill_res = if config.achl.is_none()
            && (config.include_default_skills || !config.skill_paths.is_empty())
        {
            load_skills(
                base_workspace.root(),
                config.agent_dir.as_deref(),
                &config.skill_paths,
                config.include_default_skills,
            )
        } else {
            Default::default()
        };
        if !project_trust.trusted {
            skill_res.skills.retain(|s| s.source != "project");
        }

        let shell_output_dir = clean_path(std::env::temp_dir().join(format!(
            "agent-out-{}-{}",
            std::process::id(),
            SHELL_OUT_SERIAL.fetch_add(1, Ordering::Relaxed)
        )));
        if config.achl.is_none() {
            let _ = std::fs::create_dir_all(&shell_output_dir);
        }

        let mut read_roots: Vec<PathBuf> = skill_res
            .skills
            .iter()
            .map(|s| s.base_dir.clone())
            .collect();
        if config.achl.is_none() {
            read_roots.push(shell_output_dir.clone());
        }
        let workspace = base_workspace.with_read_roots(read_roots);

        let shell_env = ShellSessionEnv {
            provider: Some(config.model.provider.clone()),
            model: Some(config.model.id.clone()),
            reasoning_level: Some(config.thinking_level.clone()),
            output_dir: config.achl.is_none().then_some(shell_output_dir.clone()),
            shell_env_passthrough: config.shell_env_passthrough.clone(),
            command_wrapper: config.command_wrapper.clone(),
        };
        let session_id = config
            .session_path
            .as_deref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("agent-{}-{}", std::process::id(), now_unix_ms()));
        let hooks_user_dir = config
            .agent_dir
            .clone()
            .or_else(|| crate::agent::skills::user_home_dir().map(|h| h.join(".agent")));
        let (hooks, hook_diags) = if config.achl.is_some() {
            (Hooks::empty(), Vec::new())
        } else {
            Hooks::load(
                hooks_user_dir.as_deref(),
                workspace.root(),
                project_trust.explicitly_trusted(),
                shell_env.clone(),
                session_id,
            )
        };
        let mut registry =
            ToolRegistry::coding(workspace.clone(), &config.selected_tools, config.read_only)?
                .with_shell_env(shell_env.clone());
        registry.skills = crate::skills::discovery::visible(&skill_res.skills).into();
        registry.set_remote_skill_policy(Self::build_remote_skill_policy(
            &config,
            &project_trust,
        ));
        if !config.command_wrapper.is_empty()
            && registry.selected_names().iter().any(|t| {
                matches!(
                    t.as_str(),
                    "skill_run_script" | "skill_check_dependencies" | "skill_validate_output"
                )
            })
        {
            return Err("Skill workers require a standalone host without a command wrapper".into());
        }
        if let Some(ref launch) = config.achl {
            if config.selected_tools.is_empty() {
                registry.clear_builtin_tools();
            }
            let policy = crate::tools::AchlToolPolicy::new(
                launch.allowed_tools().to_vec(),
                launch.active_tools().to_vec(),
                launch.deferred_tools().to_vec(),
                launch.mcp_tool_schemas().clone(),
                launch.check_entrypoints().clone(),
            )?;
            registry = registry.with_achl_policy(policy);
        }

        let (mut custom_agents, agent_load_diags) = if config.achl.is_some() {
            (Vec::new(), Vec::new())
        } else {
            load_custom_agents_with_diagnostics(
                workspace.root(),
                config.agent_dir.as_deref(),
                &config.custom_agent_paths,
                config.include_default_skills,
            )
        };
        if !project_trust.trusted {
            custom_agents.retain(|a| a.source != "project");
        }
        let mut agent_diags: Vec<ResourceDiagnostic> = agent_load_diags
            .into_iter()
            .map(|message| ResourceDiagnostic {
                kind: DiagnosticKind::Warning,
                message,
                path: PathBuf::new(),
            })
            .collect();
        for agent in &custom_agents {
            for tool in &agent.tools {
                if normalize_agent_tool(tool).is_none() {
                    agent_diags.push(ResourceDiagnostic {
                        kind: DiagnosticKind::Warning,
                        message: format!("agent {}: unknown tool {tool} skipped", agent.name),
                        path: agent.file_path.clone(),
                    });
                }
            }
        }
        let mut diagnostics = skill_res.diagnostics;
        for skill in &skill_res.skills {
            for message in crate::agent::skills::skill_grants(skill).1 {
                diagnostics.push(ResourceDiagnostic {
                    kind: DiagnosticKind::Warning,
                    message,
                    path: skill.file_path.clone(),
                });
            }
        }
        diagnostics.extend(context_diags);
        diagnostics.extend(hook_diags.into_iter().map(|message| ResourceDiagnostic {
            kind: DiagnosticKind::Warning,
            message,
            path: PathBuf::new(),
        }));
        let omitted = skills_over_budget(&skill_res.skills);
        if omitted > 0 {
            diagnostics.push(ResourceDiagnostic {
                kind: DiagnosticKind::Warning,
                message: format!(
                    "skills: {omitted} descriptions omitted (budget {MAX_SKILL_DESCRIPTIONS_CHARS} chars)"
                ),
                path: PathBuf::new(),
            });
        }
        diagnostics.extend(agent_diags);
        if !custom_agents.is_empty() {
            registry.enable_delegate_agent();
        }

        let (mcp_configs, mut init_mcp_diags) = if config.auto_discover_mcp && project_trust.trusted
        {
            discover_mcp_configs(workspace.root(), &config.mcp_servers)
        } else {
            (config.mcp_servers.clone(), Vec::new())
        };
        let mcp_configs = wrap_stdio_servers(mcp_configs, &config.command_wrapper);
        init_mcp_diags.extend(trust_diags);
        if !project_trust.trusted && project_trust.has_project_resources {
            init_mcp_diags.push(format!(
                "Untrusted workspace ({}): skipped project-local MCP servers, instruction files, skills, custom agents, and prompts.",
                project_trust.source
            ));
        }
        if !config.deferred_tools.is_empty() {
            registry = registry.with_deferred_tools(config.deferred_tools.clone());
        }

        let (mut templates, shadowed_templates) = if config.achl.is_some() {
            (Vec::new(), Vec::new())
        } else {
            load_prompt_templates_with_diagnostics(
                workspace.root(),
                config.agent_dir.as_deref(),
                &config.prompt_paths,
                config.include_default_skills,
            )
        };
        diagnostics.extend(
            shadowed_templates
                .into_iter()
                .map(|message| ResourceDiagnostic {
                    kind: DiagnosticKind::Warning,
                    message,
                    path: PathBuf::new(),
                }),
        );
        if !project_trust.trusted {
            let gated_prompts_dirs = [
                clean_path(workspace.root().join(".agent").join("prompts")),
                clean_path(workspace.root().join(".claude").join("commands")),
            ];
            templates.retain(|t| {
                let path = clean_path(t.file_path.clone());
                !gated_prompts_dirs.iter().any(|dir| path.starts_with(dir))
            });
        }

        // Computed once: rebuilds must not rerun git, and the prompt stays cache-stable.
        // `git status` can run repo-configured programs (clean filters), so it needs an
        // explicit trust decision, not the default that trusts every workspace.
        let env_extra = collect_env_extra(
            workspace.root(),
            project_trust.explicitly_trusted(),
            &config.command_wrapper,
        );
        let (prompt_state, system_prompt, system_sections) = if let Some(ref launch) = config.achl {
            let named =
                crate::achl::trusted_named_sections(launch).map_err(|e| e.code().to_owned())?;
            let wrapped: Vec<(String, String)> = named
                .into_iter()
                .map(|(k, v)| {
                    let tag = format!("<{k}>\n{v}\n</{k}>");
                    (k, tag)
                })
                .collect();
            let joined = wrapped
                .iter()
                .map(|(_, text)| text.as_str())
                .collect::<Vec<_>>()
                .join("\n\n");
            let state = crate::agent::prompt::SystemPromptState {
                content: joined.clone(),
                sections: Some(wrapped.clone()),
            };
            (state, joined, wrapped)
        } else {
            let prompt_opts = BuildSystemPromptOptions {
                custom_prompt: config.custom_prompt.clone(),
                force_system_prompt: None,
                selected_tools: registry.selected_names(),
                hidden_tools: Vec::new(),
                tool_snippets: registry.snippets(),
                tool_guidelines: registry.guidelines(),
                prompt_guidelines: Vec::new(),
                append_system_prompt: config.append_system_prompt.clone(),
                sections: Vec::new(),
                model: Some(config.model.clone()),
                cwd: workspace.root().to_path_buf(),
                context_files: context_files.clone(),
                skills: skill_res.skills.clone(),
                custom_agents: custom_agents.clone(),
                mcp_instructions: Vec::new(),
                env_extra: env_extra.clone(),
            };
            let state = build_system_prompt_state(&prompt_opts)?;
            let prompt = build_system_prompt(&prompt_opts)?;
            let sections = state.sections.clone().unwrap_or_default();
            (state, prompt, sections)
        };

        let mut sys_meta = Fields::new();
        if let Some(ref sections) = prompt_state.sections {
            let ordered: Vec<Value> = sections.iter().map(|(k, v)| json!([k, v])).collect();
            sys_meta.insert("sections".into(), Value::Array(ordered));
        }
        sys_meta.insert("timestamp".into(), now_unix_ms().into());
        let baseline_system = Message::System {
            content: UserContent::Text(prompt_state.content),
            metadata: sys_meta,
        };

        let achl_budget = config.achl.as_ref().map(|launch| {
            let max_prompts = 1u64.saturating_add(launch.limits().repairs.min(1) as u64);
            AchlRunBudget::new(
                launch.limits().turns,
                launch.effective_tool_call_limit(),
                Some(launch.assignment().expires_at),
            )
            .with_max_prompts(max_prompts)
        });
        let shared_budget = match config
            .adaptive
            .as_ref()
            .and_then(|cfg| cfg.options.task_limit)
        {
            Some(cap_usd) => SharedBudget::new_capped(SharedBudget::usd_to_micros(cap_usd)?),
            None => SharedBudget::new_uncapped(),
        };
        let session_id = session_id_for_config(config.session_path.as_deref());
        let jobs = JobManager::new(session_id.clone());
        let mut h = Self {
            config,
            workspace,
            shell_output_dir,
            shell_env,
            hooks: Arc::new(hooks),
            registry,
            context_files,
            skills: skill_res.skills,
            custom_agents,
            mcp_manager: None,
            mcp_configs,
            mcp_instructions: Vec::new(),
            mcp_diagnostics: init_mcp_diags,
            diagnostics,
            templates,
            env_extra,
            system_prompt,
            system_sections,
            baseline_system: baseline_system.clone(),
            messages: vec![baseline_system],
            queues: QueueHandle::default(),
            usage: create_usage_totals(),
            turns: 0,
            is_streaming: false,
            pending_tool_calls: BTreeSet::new(),
            error_message: None,
            last_reported_input_tokens: None,
            last_estimated_at_report: 0,
            project_trust,
            interactions,
            compaction_indices: BTreeSet::new(),
            max_turns_reached: false,
            achl_budget,
            shared_budget,
            session_journal: SessionJournal::default(),
            session_revision: 0,
            session_inbox: InboxJournal::default(),
            session_id,
            jobs,
        };
        if let Some(ref session_file) = h.config.session_path.clone()
            && session_file.is_file()
        {
            h.load_session_from(session_file)?;
        }
        Ok(h)
    }

    /// True when the last run stopped because `max_turns` cut it short (D-22).
    pub fn max_turns_reached(&self) -> bool {
        self.max_turns_reached
    }

    /// Shared integer-microdollar budget ledger for this harness run.
    pub fn shared_budget(&self) -> &SharedBudget {
        &self.shared_budget
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn background_job_records(&self) -> Vec<JobRecord> {
        self.jobs.snapshot()
    }

    pub fn active_background_job_count(&self) -> usize {
        self.jobs.active_count()
    }

    /// Delivers completed background job notifications once into the durable inbox.
    pub fn deliver_job_completions(&mut self) -> Result<Vec<JobCompletion>, String> {
        let delivered = self.jobs.deliver_completed_into(&mut self.session_inbox);
        if !delivered.is_empty() && self.config.session_path.is_some() {
            let _ = self.save_session(None)?;
        }
        Ok(delivered)
    }

    /// Awaits all currently running background jobs and delivers their completions once.
    pub async fn await_background_jobs(&mut self) -> Vec<JobRecord> {
        self.jobs.await_all_handles().await;
        let _ = self.deliver_job_completions();
        self.jobs.snapshot()
    }

    /// Cancels all active background jobs and awaits teardown so `active_background_job_count() == 0`.
    pub async fn cancel_and_await_background_jobs(&mut self) {
        self.jobs.cancel_and_await_all().await;
        let _ = self.deliver_job_completions();
    }

    pub fn config(&self) -> &HarnessConfig {
        &self.config
    }

    pub fn workspace(&self) -> &WorkspaceRoot {
        &self.workspace
    }

    pub fn interaction_broker(&self) -> InteractionBroker {
        self.interactions.clone()
    }

    pub fn with_interaction_broker(mut self, broker: InteractionBroker) -> Self {
        self.config.permission_mode = broker.permission_mode();
        self.config.non_interactive = broker.is_non_interactive();
        broker.set_locked(self.config.lock_permissions);
        self.interactions = broker;
        self
    }

    pub fn permission_state(&self) -> PermissionStateSnapshot {
        self.interactions.snapshot()
    }

    pub fn set_permission_mode(&mut self, mode: PermissionMode) -> Vec<String> {
        self.config.permission_mode = mode;
        self.interactions.set_permission_mode(mode)
    }

    pub fn registry(&self) -> &ToolRegistry {
        &self.registry
    }

    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    pub fn skills(&self) -> &[Skill] {
        &self.skills
    }

    pub fn instructions(&self) -> &[ContextFile] {
        &self.context_files
    }

    pub fn system_prompt(&self) -> &str {
        &self.system_prompt
    }

    pub fn usage(&self) -> &UsageTotals {
        &self.usage
    }

    pub fn custom_agents(&self) -> &[CustomAgent] {
        &self.custom_agents
    }

    /// Start connecting configured MCP servers in the background (concurrently, bounded by
    /// per-server timeouts). `None` when already connected or nothing is configured.
    /// Aborting the handle drops the connect future; stdio children are `kill_on_drop`.
    pub fn mcp_connect_task(&self) -> Option<tokio::task::JoinHandle<McpManager>> {
        if self.mcp_manager.is_some() || self.mcp_configs.is_empty() {
            return None;
        }
        let root = self.workspace.root().to_path_buf();
        let configs = self.mcp_configs.clone();
        let diagnostics = self.mcp_diagnostics.clone();
        let passthrough = self.config.shell_env_passthrough.clone();
        Some(tokio::spawn(async move {
            McpManager::connect(&root, &configs, diagnostics, &passthrough).await
        }))
    }

    fn build_remote_skill_policy(
        config: &HarnessConfig,
        project_trust: &ProjectTrustDecisionInfo,
    ) -> crate::skills::runtime::RemoteSkillPolicy {
        let restricted = config.achl.is_some()
            || !config.command_wrapper.is_empty()
            || !project_trust.trusted
            || config.trust_override == Some(false)
            || config.default_project_trust == DefaultProjectTrust::Never;
        let mcp_enabled = config.auto_discover_mcp || !config.mcp_servers.is_empty();
        crate::skills::runtime::RemoteSkillPolicy {
            mcp_enabled,
            restricted,
            trusted_servers: if restricted {
                Vec::new()
            } else {
                config.trusted_skill_servers.clone()
            },
        }
    }

    /// Adopt a connected manager: instructions, diagnostics, tools, system message.
    pub fn attach_mcp(&mut self, mgr: McpManager) -> Result<(), String> {
        let policy = Self::build_remote_skill_policy(&self.config, &self.project_trust);
        mgr.set_remote_skill_policy_live(policy.clone());
        self.registry.set_remote_skill_policy(policy);
        let mgr = Arc::new(mgr);
        if self.config.achl.is_some() {
            let statuses = mgr.server_statuses();
            for srv in &self.config.mcp_servers {
                if srv.enabled
                    && !statuses
                        .iter()
                        .any(|st| st.name == srv.name && st.connected)
                {
                    return Err(format!(
                        "unsupported_capability: MCP server '{}' failed to connect",
                        srv.name
                    ));
                }
            }
            let mut probe = self.registry.clone();
            probe.attach_mcp(mgr.clone());
            probe
                .check_achl_required_capabilities()
                .map_err(str::to_owned)?;
            self.registry = probe;
            self.mcp_instructions = mgr.instructions().to_vec();
            self.mcp_diagnostics = mgr.diagnostics().to_vec();
            self.mcp_manager = Some(mgr);
            return self.rebuild_system_message();
        }
        self.mcp_instructions = mgr.instructions().to_vec();
        self.mcp_diagnostics = mgr.diagnostics().to_vec();
        self.registry.attach_mcp(mgr.clone());
        self.mcp_manager = Some(mgr);
        self.rebuild_system_message()
    }

    /// Connect configured MCP servers and wait. No-op if already connected or nothing is
    /// configured. Bridge mode never calls this.
    pub async fn connect_mcp(&mut self) -> Result<(), String> {
        let Some(task) = self.mcp_connect_task() else {
            return Ok(());
        };
        let mgr = task.await.map_err(|e| format!("mcp connect failed: {e}"))?;
        let policy = Self::build_remote_skill_policy(&self.config, &self.project_trust);
        mgr.set_remote_skill_policy_live(policy);
        let _ = mgr.discover_trusted_skills().await;
        self.attach_mcp(mgr)
    }

    pub fn mcp_manager(&self) -> Option<&Arc<McpManager>> {
        self.mcp_manager.as_ref()
    }

    pub fn mcp_diagnostics(&self) -> &[String] {
        &self.mcp_diagnostics
    }

    pub fn mcp_servers(&self) -> Vec<McpServerStatus> {
        self.mcp_manager
            .as_ref()
            .map(|m| m.server_statuses())
            .unwrap_or_default()
    }

    pub fn project_trust(&self) -> &ProjectTrustDecisionInfo {
        &self.project_trust
    }

    pub fn cache_stats(&self) -> CacheStatsSummary {
        compute_cache_stats(
            &self.messages,
            &self.compaction_indices,
            self.config.cost_cache_read_per_m,
        )
    }

    pub fn drain_mcp_notifications(&self) -> Vec<McpServerNotification> {
        self.mcp_manager
            .as_ref()
            .map(|m| m.drain_notifications())
            .unwrap_or_default()
    }

    pub fn inspect(&self) -> HarnessInspection {
        let mut skills = self.skills.clone();
        for remote in self.registry.skills.iter() {
            if crate::skills::manifest::is_remote_skill(remote) {
                skills.push(remote.clone());
            }
        }
        HarnessInspection {
            cwd: self.workspace.root().to_path_buf(),
            read_only: self.config.read_only,
            instructions: self.context_files.iter().map(|c| c.path.clone()).collect(),
            skills,
            custom_agents: self.custom_agents.clone(),
            mcp_instructions: self.mcp_instructions.clone(),
            mcp_resources: self
                .mcp_manager
                .as_ref()
                .map(|m| m.resources().to_vec())
                .unwrap_or_default(),
            mcp_resource_templates: self
                .mcp_manager
                .as_ref()
                .map(|m| m.resource_templates().to_vec())
                .unwrap_or_default(),
            mcp_prompts: self
                .mcp_manager
                .as_ref()
                .map(|m| m.prompts().to_vec())
                .unwrap_or_default(),
            diagnostics: self.diagnostics.clone(),
            mcp_diagnostics: self.mcp_diagnostics.clone(),
            mcp_servers: self.mcp_servers(),
            prompt_templates: self.templates.clone(),
            tools: self.registry.selected_names(),
            deferred_tools: self.registry.deferred_names(),
            tool_execution_mode: self.config.tool_execution_mode,
            project_trust: self.project_trust.clone(),
            permission_mode: self.config.permission_mode,
            bypass_permissions: self.config.permission_mode.is_bypass(),
            system_prompt: self.system_prompt.clone(),
            system_sections: self.system_sections.clone(),
            context: self.context_breakdown(),
            hooks: self.hooks.counts(),
        }
    }

    pub fn plan(&self) -> CodingPlanState {
        self.registry.plan_snapshot()
    }

    pub fn set_model<P: ModelProvider>(
        &mut self,
        provider: &mut P,
        spec: ModelSpec,
    ) -> Result<(), String> {
        provider.set_model(&spec)?;
        let provider_name = if spec.provider.trim().is_empty() {
            self.config.model.provider.clone()
        } else {
            spec.provider.clone()
        };
        let display_name = if spec.name.trim().is_empty() {
            spec.id.clone()
        } else {
            spec.name.clone()
        };
        self.config.model = SystemPromptModel {
            id: spec.id,
            name: display_name,
            provider: provider_name,
        };
        self.config.context_window = spec.context_window.max(1024);
        self.config.cost_cache_read_per_m = spec.cost_cache_read_per_m;
        self.registry.set_shell_model(
            &self.config.model.provider,
            &self.config.model.id,
            &self.config.thinking_level,
        );
        self.rebuild_system_message()
    }

    pub fn set_thinking_level(&mut self, level: &str) -> Result<(), String> {
        let normalized = level.trim().to_ascii_lowercase();
        if !matches!(
            normalized.as_str(),
            "off" | "minimal" | "low" | "medium" | "high" | "xhigh"
        ) {
            return Err(format!(
                "Invalid thinking level {level:?} (expected off|minimal|low|medium|high|xhigh)"
            ));
        }
        self.config.thinking_level = normalized;
        self.registry.set_shell_model(
            &self.config.model.provider,
            &self.config.model.id,
            &self.config.thinking_level,
        );
        Ok(())
    }

    pub fn set_auto_compaction(&mut self, enabled: bool) {
        self.config.auto_compaction = enabled;
    }

    pub fn set_auto_compact_threshold(&mut self, threshold: Option<u64>) -> Result<u64, String> {
        if let Some(t) = threshold
            && t == 0
        {
            return Err("auto-compact threshold must be positive".into());
        }
        self.config.auto_compact_threshold = threshold;
        self.config.auto_compaction = true;
        Ok(self.effective_auto_compact_at())
    }

    pub fn effective_autocompact_buffer(&self) -> u64 {
        if !self.config.auto_compaction {
            return 0;
        }
        self.config
            .autocompact_buffer
            .unwrap_or_else(|| 33_000.min(self.config.context_window / 5))
    }

    pub fn effective_auto_compact_at(&self) -> u64 {
        let cw = self.config.context_window.max(1);
        let buf = self.effective_autocompact_buffer();
        self.config
            .auto_compact_threshold
            .unwrap_or_else(|| cw.saturating_sub(buf))
            .min(cw)
    }

    pub fn set_auto_retry<P: ModelProvider>(&self, provider: &mut P, enabled: bool) {
        provider.set_auto_retry(enabled);
    }

    fn compaction_keep_recent_tokens(&self) -> u64 {
        if self.config.context_window <= 4096 {
            (self.config.context_window / 3).max(1)
        } else {
            16_000.min(self.config.context_window / 2)
        }
    }

    pub fn compact(&mut self, custom_instructions: Option<&str>) -> CompactionResult {
        let plan = self.plan();
        let keep_recent = self.compaction_keep_recent_tokens();
        let res = compact_messages(&mut self.messages, &plan, keep_recent, custom_instructions);
        if res.compacted {
            let sys_offset = usize::from(matches!(
                self.messages.first(),
                Some(Message::System { .. })
            ));
            self.compaction_indices.insert(sys_offset);
            self.last_reported_input_tokens = None;
            self.last_estimated_at_report = 0;
        }
        res
    }

    pub async fn compact_with_provider<P: ModelProvider>(
        &mut self,
        provider: &mut P,
        custom_instructions: Option<&str>,
        cancel: CancellationToken,
    ) -> CompactionResult {
        let keep_recent = self.compaction_keep_recent_tokens();
        let before_tokens = estimate_context_tokens(&self.messages);
        let Some((start_idx, cut_idx)) = select_compaction_split(&self.messages, keep_recent)
        else {
            return CompactionResult {
                compacted: false,
                mode: "none".into(),
                removed_messages: 0,
                before_tokens,
                after_tokens: before_tokens,
                summary: None,
            };
        };

        let plan = self.plan();
        let prompt_text = format_messages_for_summarizer(
            &self.messages[start_idx..cut_idx],
            &plan,
            custom_instructions,
        );
        let req = ProviderRequest {
            model: self.config.model.id.clone(),
            messages: vec![make_user_message(&prompt_text)],
            tools: Vec::new(),
            thinking_level: "off".into(),
        };

        if let Ok(mut stream) = provider.stream(req, cancel).await {
            while stream.recv().await.is_some() {}
            if let Ok(Message::Assistant {
                content, metadata, ..
            }) = stream.result().await
            {
                // D-65: the summarizer call counts in the session totals, used or not.
                if let Some(raw_usage) = metadata.get("usage")
                    && let Ok(parsed) = serde_json::from_value::<Usage>(raw_usage.clone())
                {
                    let _ = add_usage_to_totals(&mut self.usage, &parsed);
                }
                let text = content
                    .iter()
                    .filter_map(|b| match b {
                        Block::Text { text, .. } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
                    .trim()
                    .to_owned();
                if text.len() >= 20 {
                    let wrapped =
                        format!("<compaction_summary mode=\"llm\">\n{text}\n</compaction_summary>");
                    let res = apply_compaction_summary(
                        &mut self.messages,
                        start_idx,
                        cut_idx,
                        wrapped,
                        "llm",
                    );
                    if res.compacted {
                        self.compaction_indices.insert(start_idx);
                        self.last_reported_input_tokens = None;
                        self.last_estimated_at_report = 0;
                    }
                    return res;
                }
            }
        }

        self.compact(custom_instructions)
    }

    pub fn context_breakdown(&self) -> ContextBreakdown {
        let mut breakdown = compute_context_breakdown(
            self.config.context_window,
            self.config.auto_compaction,
            self.effective_autocompact_buffer(),
            self.effective_auto_compact_at(),
            self.config.auto_compact_threshold,
            &self.system_sections,
            &self.registry,
            &self.context_files,
            &self.skills,
            &self.custom_agents,
            &self.mcp_instructions,
            &self.messages,
            self.last_reported_input_tokens,
            self.last_estimated_at_report,
        );
        if let Some(ref launch) = self.config.achl {
            let budget = achl_effective_budget(launch, self.config.context_window);
            let decls = self.registry.declarations();
            let used = estimate_achl_request_tokens(&self.messages, &decls, &budget);
            let reserved = budget
                .response_reserve
                .saturating_add(budget.observation_reserve)
                .saturating_add(budget.safety_reserve);
            let cw = budget.context_window.max(1);
            breakdown.used_tokens = used;
            breakdown.used_percent = ((used as f64 / cw as f64) * 1000.0).round() / 10.0;
            breakdown.autocompact_buffer = reserved;
            breakdown.free_tokens = cw.saturating_sub(used).saturating_sub(reserved);
            breakdown.free_percent =
                ((breakdown.free_tokens as f64 / cw as f64) * 1000.0).round() / 10.0;
        }
        breakdown
    }

    fn session_header(&self) -> SessionHeader {
        SessionHeader {
            version: 1,
            cwd: self.workspace.root().to_path_buf(),
            model_id: self.config.model.id.clone(),
            provider: self.config.model.provider.clone(),
            thinking_level: self.config.thinking_level.clone(),
            revision: self.session_revision,
            turn_sequence: self.session_journal.next_turn_sequence(),
        }
    }

    pub fn save_session(&mut self, path: Option<&Path>) -> Result<PathBuf, String> {
        let target = path
            .map(Path::to_path_buf)
            .or_else(|| self.config.session_path.clone())
            .ok_or_else(|| "No session path configured".to_owned())?;
        let lock = SessionLock::acquire(&target)?;
        self.save_session_locked(&lock, &target)?;
        self.config.session_path = Some(target.clone());
        Ok(target)
    }

    fn save_session_locked(&mut self, lock: &SessionLock, target: &Path) -> Result<(), String> {
        let header = self.session_header();
        self.session_revision = crate::session::save_session_with_jobs_cas(
            lock,
            target,
            self.session_revision,
            &header,
            &self.messages,
            &self.plan(),
            &self.session_journal,
            &self.session_inbox,
            &self.jobs.snapshot(),
        )?;
        Ok(())
    }

    pub fn session_journal(&self) -> &SessionJournal {
        &self.session_journal
    }

    pub fn session_inbox(&self) -> &InboxJournal {
        &self.session_inbox
    }

    pub fn pending_reconciliations(&self) -> Vec<&ToolJournalEntry> {
        self.session_journal.uncertain_intents()
    }

    pub fn record_inbox_command(
        &mut self,
        id: &str,
        payload: Option<Value>,
    ) -> Result<bool, String> {
        let inserted = self.session_inbox.record_inbound(id, payload);
        if inserted && self.config.session_path.is_some() {
            let _ = self.save_session(None)?;
        }
        Ok(inserted)
    }

    pub fn ack_inbox_command(&mut self, id: &str) -> Result<bool, String> {
        let changed = self.session_inbox.mark_acked(id);
        if changed && self.config.session_path.is_some() {
            let _ = self.save_session(None)?;
        }
        Ok(changed)
    }

    pub fn unacked_inbox_ids(&self) -> Vec<String> {
        self.session_inbox.unacked_ids()
    }

    /// Directory RPC session names resolve under: `dirname(--session)`, else
    /// `<agent_dir | ~/.agent>/sessions`.
    pub fn sessions_dir(&self) -> Option<PathBuf> {
        self.config.base_sessions_dir()
    }

    /// Resolve an RPC-supplied session name. `None` -> the operator's
    /// `--session`; `Some` must be a bare file name inside `sessions_dir()`.
    pub fn resolve_rpc_session_path(&self, name: Option<&str>) -> Result<PathBuf, String> {
        let Some(n) = name else {
            return self
                .config
                .session_path
                .clone()
                .ok_or_else(|| "No session path configured".to_owned());
        };
        let bad = || format!("Invalid session name {n:?}: use a bare file name");
        let b = n.as_bytes();
        let stem = n.split('.').next().unwrap_or("").to_ascii_uppercase();
        let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || ((stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.len() == 4
                && matches!(stem.as_bytes()[3], b'1'..=b'9'));
        if b.is_empty()
            || b.len() > 128
            || !b[0].is_ascii_alphanumeric()
            || !b
                .iter()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
            || n.contains("..")
            || !n.strip_suffix(".jsonl").is_some_and(|s| !s.is_empty())
            || reserved
        {
            return Err(bad());
        }
        let dir = self
            .sessions_dir()
            .ok_or_else(|| "No sessions directory available".to_owned())?;
        let target = dir.join(n);
        match std::fs::symlink_metadata(&target) {
            Ok(m) if m.file_type().is_symlink() => return Err(bad()),
            Ok(_) => {
                let canon_dir = std::fs::canonicalize(&dir).map_err(|e| e.to_string())?;
                let canon = std::fs::canonicalize(&target).map_err(|e| e.to_string())?;
                if !clean_path(canon).starts_with(clean_path(canon_dir)) {
                    return Err(bad());
                }
            }
            Err(_) => {}
        }
        Ok(target)
    }

    pub fn load_session_from(&mut self, path: &Path) -> Result<(), String> {
        let _lock = SessionLock::acquire(path)?;
        let loaded = load_session(path)?;
        let non_sys: Vec<Message> = loaded
            .messages
            .into_iter()
            .filter(|m| !matches!(m, Message::System { .. }))
            .collect();
        self.messages = vec![self.baseline_system.clone()];
        self.messages.extend(non_sys);
        self.registry.set_plan_state(loaded.plan);
        self.session_journal = loaded.journal;
        self.session_revision = loaded.header.as_ref().map(|h| h.revision).unwrap_or(0);
        self.session_inbox = loaded.inbox;
        self.jobs.restore_from_session(loaded.jobs);
        self.config.session_path = Some(path.to_path_buf());
        Ok(())
    }

    fn rebuild_system_message(&mut self) -> Result<(), String> {
        if let Some(ref launch) = self.config.achl {
            let named =
                crate::achl::trusted_named_sections(launch).map_err(|e| e.code().to_owned())?;
            let wrapped: Vec<(String, String)> = named
                .into_iter()
                .map(|(k, v)| {
                    let tag = format!("<{k}>\n{v}\n</{k}>");
                    (k, tag)
                })
                .collect();
            let joined = wrapped
                .iter()
                .map(|(_, text)| text.as_str())
                .collect::<Vec<_>>()
                .join("\n\n");
            let mut sys_meta = Fields::new();
            let ordered: Vec<Value> = wrapped.iter().map(|(k, v)| json!([k, v])).collect();
            sys_meta.insert("sections".into(), Value::Array(ordered));
            sys_meta.insert("timestamp".into(), now_unix_ms().into());
            let sys_msg = Message::System {
                content: UserContent::Text(joined.clone()),
                metadata: sys_meta,
            };
            self.system_prompt = joined;
            self.system_sections = wrapped;
            self.baseline_system = sys_msg.clone();
            if let Some(first) = self.messages.first_mut()
                && matches!(first, Message::System { .. })
            {
                *first = sys_msg;
            }
            return Ok(());
        }
        let prompt_opts = BuildSystemPromptOptions {
            custom_prompt: self.config.custom_prompt.clone(),
            force_system_prompt: None,
            selected_tools: self.registry.selected_names(),
            hidden_tools: Vec::new(),
            tool_snippets: self.registry.snippets(),
            tool_guidelines: self.registry.guidelines(),
            prompt_guidelines: Vec::new(),
            append_system_prompt: self.config.append_system_prompt.clone(),
            sections: Vec::new(),
            model: Some(self.config.model.clone()),
            cwd: self.workspace.root().to_path_buf(),
            context_files: self.context_files.clone(),
            skills: self.skills.clone(),
            custom_agents: self.custom_agents.clone(),
            mcp_instructions: self.mcp_instructions.clone(),
            env_extra: self.env_extra.clone(),
        };
        let prompt_state = build_system_prompt_state(&prompt_opts)?;
        self.system_prompt = build_system_prompt(&prompt_opts)?;
        self.system_sections = prompt_state.sections.clone().unwrap_or_default();
        let mut sys_meta = Fields::new();
        if let Some(ref sections) = prompt_state.sections {
            let ordered: Vec<Value> = sections.iter().map(|(k, v)| json!([k, v])).collect();
            sys_meta.insert("sections".into(), Value::Array(ordered));
        }
        sys_meta.insert("timestamp".into(), now_unix_ms().into());
        let sys_msg = Message::System {
            content: UserContent::Text(prompt_state.content),
            metadata: sys_meta,
        };
        self.baseline_system = sys_msg.clone();
        if let Some(first) = self.messages.first_mut()
            && matches!(first, Message::System { .. })
        {
            *first = sys_msg;
        }
        Ok(())
    }

    pub fn state_snapshot(&self) -> HarnessStateSnapshot {
        let (pending_steering, pending_follow_up) = self.queues.counts();
        let breakdown = self.context_breakdown();
        let perm = self.interactions.snapshot();
        HarnessStateSnapshot {
            model: self.config.model.clone(),
            thinking_level: self.config.thinking_level.clone(),
            is_streaming: self.is_streaming,
            auto_compaction: self.config.auto_compaction,
            message_count: self.messages.len(),
            estimated_tokens: breakdown.used_tokens,
            context_window: self.config.context_window,
            pending_tool_calls: self.pending_tool_calls.iter().cloned().collect(),
            pending_steering,
            pending_follow_up,
            turns: self.turns,
            error_message: self.error_message.clone(),
            usage: HarnessUsageSummary {
                input: self.usage.input,
                output: self.usage.output,
                cache_read: self.usage.cache_read,
                cache_write: self.usage.cache_write,
                cost: self.usage.cost,
            },
            cache_stats: self.cache_stats(),
            tool_execution_mode: self.config.tool_execution_mode,
            project_trust: self.project_trust.clone(),
            permission_mode: perm.mode,
            bypass_permissions: perm.bypass_permissions,
            allowed_tools: perm.allowed_tools,
            allowed_commands: perm.allowed_commands,
            pending_interactions: perm.pending_count,
            max_turns_reached: self.max_turns_reached,
            achl_metrics: self.achl_budget.as_ref().map(|b| AchlRunMetrics {
                turns: self.turns as u64,
                tool_calls: b.tool_calls_count,
                invalid_calls: b.invalid_calls_count,
                retries: b.retries,
                repairs: b.prompts_started.saturating_sub(1),
                usage_known: b.usage_known && self.turns > 0,
            }),
            mcp_resources_count: self
                .mcp_manager
                .as_ref()
                .map(|m| m.resources().len())
                .unwrap_or(0),
            mcp_prompts_count: self
                .mcp_manager
                .as_ref()
                .map(|m| m.prompts().len())
                .unwrap_or(0),
            mcp_servers: self.mcp_servers(),
            mcp_diagnostics: self.mcp_diagnostics.clone(),
            plan: self.plan(),
            context: breakdown,
            session_file: self
                .config
                .session_path
                .as_deref()
                .and_then(Path::file_name)
                .map(|n| n.to_string_lossy().into_owned()),
        }
    }

    pub fn queue_handle(&self) -> QueueHandle {
        self.queues.clone()
    }

    pub fn commands(&self) -> Vec<SlashCommandInfo> {
        let mut list = Vec::new();
        for skill in &self.skills {
            list.push(SlashCommandInfo {
                name: format!("skill:{}", skill.name),
                description: skill.description.clone(),
                source: "skill".into(),
                file_path: skill.file_path.clone(),
            });
        }
        for tpl in &self.templates {
            list.push(SlashCommandInfo {
                name: tpl.name.clone(),
                description: tpl.description.clone(),
                source: "prompt".into(),
                file_path: tpl.file_path.clone(),
            });
        }
        if let Some(ref mcp) = self.mcp_manager {
            for p in mcp.prompts() {
                list.push(SlashCommandInfo {
                    name: format!("mcp:{}:{}", p.server, p.name),
                    description: p.description.clone().unwrap_or_else(|| "MCP prompt".into()),
                    source: "mcp".into(),
                    file_path: self.workspace.root().to_path_buf(),
                });
            }
        }
        list
    }

    pub fn steer(&mut self, text: impl Into<String>) {
        self.queues.steer(text);
    }

    pub fn follow_up(&mut self, text: impl Into<String>) {
        self.queues.follow_up(text);
    }

    pub fn clear_queues(&mut self) -> (Vec<String>, Vec<String>) {
        self.queues.clear()
    }

    pub fn reset(&mut self) {
        self.messages = vec![self.baseline_system.clone()];
        self.queues.clear();
        self.registry.set_plan_state(CodingPlanState::default());
        self.usage = create_usage_totals();
        self.turns = 0;
        self.is_streaming = false;
        self.pending_tool_calls.clear();
        self.error_message = None;
        self.last_reported_input_tokens = None;
        self.last_estimated_at_report = 0;
        self.compaction_indices.clear();
    }

    pub fn expand_user_input(&self, input: &str) -> Result<String, String> {
        if let Some(expanded) = expand_skill_command(input, &self.skills)? {
            return Ok(expanded);
        }
        if let Some(expanded) = expand_prompt_template(input, &self.templates) {
            return Ok(expanded);
        }
        Ok(input.to_owned())
    }

    async fn expand_mcp_prompt_command(&self, input: &str) -> Result<Option<String>, String> {
        let trimmed = input.trim();
        let Some(rest) = trimmed.strip_prefix("/mcp:") else {
            return Ok(None);
        };
        let (head, arg_str) = match rest.split_once(char::is_whitespace) {
            Some((h, a)) => (h, a.trim()),
            None => (rest, ""),
        };
        let Some((server, prompt_name)) = head.split_once(':') else {
            return Ok(None);
        };
        let Some(ref mcp) = self.mcp_manager else {
            return Err("No MCP servers connected for /mcp prompt".into());
        };
        let mut args = BTreeMap::new();
        if !arg_str.is_empty() {
            for tok in crate::agent::prompt::parse_command_args(arg_str) {
                if let Some((k, v)) = tok.split_once('=') {
                    args.insert(k.to_owned(), v.to_owned());
                } else {
                    args.insert("input".to_owned(), tok);
                }
            }
        }
        let (desc, text) = mcp.get_prompt(server, prompt_name, args).await?;
        Ok(Some(match desc {
            Some(d) if !d.is_empty() => {
                format!("# MCP Prompt {server}:{prompt_name}\n{d}\n\n{text}")
            }
            _ => text,
        }))
    }

    pub async fn prompt<P: ModelProvider + 'static>(
        &mut self,
        input: &str,
        provider: &mut P,
        events_tx: Option<mpsc::UnboundedSender<AgentEvent>>,
        cancel: CancellationToken,
    ) -> Result<Vec<Message>, String> {
        if self.config.achl.is_some() {
            self.registry
                .check_achl_required_capabilities()
                .map_err(str::to_owned)?;
            if let Some(ref mut budget) = self.achl_budget {
                if budget.is_expired() {
                    cancel.cancel();
                    return Err("deadline_expired: assignment TTL elapsed".into());
                }
                if budget.prompts_started >= budget.max_prompts {
                    return Err("repair_limit_exceeded: max authorized prompts reached".into());
                }
                if budget.remaining_turns.load(Ordering::SeqCst) == 0 {
                    return Err("budget_exhausted: no remaining model turns".into());
                }
                budget.prompts_started = budget.prompts_started.saturating_add(1);
            }
            // ACHL: user text is literal data. No slash expansion, hooks, skill grants or model overrides.
            let prompt_msg = make_user_message(input);
            return self
                .run_with_loop(
                    LoopEntry::Prompt(vec![prompt_msg]),
                    provider,
                    events_tx,
                    cancel,
                )
                .await;
        }
        let expanded = if let Some(mcp_text) = self.expand_mcp_prompt_command(input).await? {
            mcp_text
        } else {
            self.expand_user_input(input)?
        };
        let verdict = self
            .hooks
            .run(
                HookEvent::UserPromptSubmit,
                None,
                Fields::from_iter([("prompt".to_owned(), input.into())]),
                &cancel,
            )
            .await;
        self.drain_hook_warnings();
        if let Some(reason) = verdict.block {
            return Err(format!("Prompt blocked by UserPromptSubmit hook: {reason}"));
        }
        let mut prompt_msg = make_user_message(&expanded);
        if !verdict.context.is_empty()
            && let Message::User { content, .. } = &mut prompt_msg
        {
            let text = |text: String| Block::Text {
                text,
                metadata: Fields::new(),
            };
            *content = UserContent::Blocks(vec![
                text(expanded.clone()),
                text(format!(
                    "<system-reminder>\nUserPromptSubmit hook context:\n{}\n</system-reminder>",
                    verdict.context
                )),
            ]);
        }
        // D-62/D-63: only a user-typed `/skill:name` grants tools or switches the model.
        let skill = input
            .trim()
            .strip_prefix("/skill:")
            .map(|r| r.split_whitespace().next().unwrap_or(""))
            .and_then(|n| self.skills.iter().find(|s| s.name == n))
            .cloned();
        let Some(skill) = skill else {
            return self
                .run_with_loop(
                    LoopEntry::Prompt(vec![prompt_msg]),
                    provider,
                    events_tx,
                    cancel,
                )
                .await;
        };
        // Only the agent's own skills (agent dir) may pre-approve tools (D-66); project,
        // ~/.agents, ~/.claude and --skill skills are content the agent did not install.
        if skill.source != "agent" {
            if !skill.allowed_tools.is_empty() {
                self.push_warning(format!(
                    "skill {}: allowed-tools not applied (only skills in the agent's own skills dir grant tools)",
                    skill.name
                ));
            }
        } else {
            let grants = crate::agent::skills::skill_grants(&skill).0;
            self.interactions
                .set_run_grants(grants.tools, grants.commands);
        }
        let _guard = RunGrantsGuard(self.interactions.clone());
        let previous = skill
            .model
            .as_deref()
            .and_then(|m| self.apply_skill_model(provider, &skill.name, m));
        let res = self
            .run_with_loop(
                LoopEntry::Prompt(vec![prompt_msg]),
                provider,
                events_tx,
                cancel,
            )
            .await;
        if let Some(prev) = previous {
            let prev_id = prev.id.clone();
            if let Err(err) = self.set_model(provider, prev) {
                self.push_warning(format!(
                    "skill {}: failed to restore model {prev_id}: {err}",
                    skill.name
                ));
            }
        }
        res
    }

    fn drain_hook_warnings(&mut self) {
        for warning in self.hooks.take_warnings() {
            self.push_warning(warning);
        }
    }

    fn push_warning(&mut self, message: String) {
        // Repeated skill runs must not grow the list with the same warning.
        if self.diagnostics.iter().any(|d| d.message == message) {
            return;
        }
        self.diagnostics.push(ResourceDiagnostic {
            kind: DiagnosticKind::Warning,
            message,
            path: PathBuf::new(),
        });
    }

    /// D-63: switch to the skill's catalog model; returns the spec to restore afterwards.
    fn apply_skill_model<P: ModelProvider>(
        &mut self,
        provider: &mut P,
        skill: &str,
        model: &str,
    ) -> Option<ModelSpec> {
        let model = model.trim();
        let current = self.config.model.id.clone();
        if model.eq_ignore_ascii_case("inherit") || model == current {
            return None;
        }
        let Some(target) = provider
            .available_models()
            .into_iter()
            .find(|s| s.id == model)
        else {
            self.push_warning(format!(
                "skill {skill}: model {model} not in catalog; using {current}"
            ));
            return None;
        };
        let mut prev = provider.active_model().unwrap_or_else(|| ModelSpec {
            id: current.clone(),
            name: self.config.model.name.clone(),
            provider: self.config.model.provider.clone(),
            base_url: None,
            api_key_env: None,
            api_protocol: Default::default(),
            context_window: self.config.context_window,
            max_tokens: None,
            reasoning: false,
            cost_input_per_m: 0.0,
            cost_output_per_m: 0.0,
            cost_cache_read_per_m: self.config.cost_cache_read_per_m,
            cost_cache_write_per_m: 0.0,
            cache_retention: None,
        });
        prev.id = current.clone();
        prev.name = self.config.model.name.clone();
        prev.provider = self.config.model.provider.clone();
        prev.context_window = self.config.context_window;
        prev.cost_cache_read_per_m = self.config.cost_cache_read_per_m;
        match self.set_model(provider, target) {
            Ok(()) => Some(prev),
            Err(err) => {
                self.push_warning(format!(
                    "skill {skill}: model {model} could not be set ({err}); using {current}"
                ));
                None
            }
        }
    }

    pub async fn continue_run<P: ModelProvider + 'static>(
        &mut self,
        provider: &mut P,
        events_tx: Option<mpsc::UnboundedSender<AgentEvent>>,
        cancel: CancellationToken,
    ) -> Result<Vec<Message>, String> {
        if let Some(Message::Assistant { .. }) = self.messages.last() {
            let steering = self.queues.drain_steering(self.config.steering_mode);
            if !steering.is_empty() {
                return self
                    .run_with_loop(LoopEntry::Prompt(steering), provider, events_tx, cancel)
                    .await;
            }
            let follow_ups = self.queues.drain_follow_up(self.config.follow_up_mode);
            if !follow_ups.is_empty() {
                return self
                    .run_with_loop(LoopEntry::Prompt(follow_ups), provider, events_tx, cancel)
                    .await;
            }
        }
        // D-61: a turn that ended in error or abort is retried by dropping its assistant
        // message. The session file is rewritten so the dropped message is not kept on disk.
        if matches!(
            self.messages.last(),
            Some(Message::Assistant {
                stop_reason: StopReason::Error | StopReason::Aborted,
                ..
            })
        ) {
            self.messages.pop();
            if let Some(session_file) = self.config.session_path.clone() {
                self.save_session(Some(&session_file))?;
            }
        }
        self.run_with_loop(LoopEntry::Continue, provider, events_tx, cancel)
            .await
    }

    async fn run_with_loop<P: ModelProvider + 'static>(
        &mut self,
        entry: LoopEntry,
        provider: &mut P,
        events_tx: Option<mpsc::UnboundedSender<AgentEvent>>,
        cancel: CancellationToken,
    ) -> Result<Vec<Message>, String> {
        let started_at = Instant::now();
        let run_session_lock = if let Some(path) = self.config.session_path.as_deref() {
            let lock = SessionLock::acquire(path)?;
            let persisted_revision = if path.is_file() {
                load_session(path)?.header.map(|header| header.revision).unwrap_or(0)
            } else {
                0
            };
            if persisted_revision != self.session_revision {
                return Err(format!("Session revision conflict: expected {}, found {persisted_revision}", self.session_revision));
            }
            Some(lock)
        } else {
            None
        };
        let mut activity = AdaptiveActivity::default();
        self.shared_budget = match self
            .config
            .adaptive
            .as_ref()
            .and_then(|cfg| cfg.options.task_limit)
        {
            Some(cap_usd) => {
                let cap_micros = SharedBudget::usd_to_micros(cap_usd)
                    .map_err(|e| format!("incomplete: {e}"))?;
                SharedBudget::new_capped(cap_micros)
            }
            None => SharedBudget::new_uncapped(),
        };
        let shared_budget = self.shared_budget.clone();
        let adaptive = if let Some(cfg) = &self.config.adaptive {
            cfg.options.validate()?;
            activity
                .semantic
                .check_cost(&cfg.options, true)
                .map_err(|e| format!("incomplete: {e}"))?;
            let prompts = match &entry {
                LoopEntry::Prompt(messages) => messages,
                LoopEntry::Continue => &self.messages,
            };
            let input = prompts
                .iter()
                .rev()
                .find_map(|m| match m {
                    Message::User {
                        content: UserContent::Text(t),
                        ..
                    } => Some(t.as_str()),
                    Message::User {
                        content: UserContent::Blocks(b),
                        ..
                    } => match b.first() {
                        Some(Block::Text { text, .. }) => Some(text.as_str()),
                        _ => None,
                    },
                    _ => None,
                })
                .unwrap_or_default();
            activity.semantic_enabled = cfg.options.enabled();
            if cfg.options.hybrid
                && let Some(tx) = &events_tx
            {
                let _ = tx.send(AgentEvent::AdaptiveProgress {
                    family: "general".into(),
                    stage: "analyzing".into(),
                    compact: false,
                    lesson: false,
                });
            }
            let hooked = install_capped_hook(provider, &shared_budget, "analysis");
            let mut aux = crate::adaptive::semantic::Auxiliary {
                options: &cfg.options,
                provider,
                model: &self.config.model.id,
                window: self.config.context_window,
                usage: &mut self.usage,
                cancel: &cancel,
            };
            let (analysis, checks, program) = cfg
                .analyze_task(
                    input,
                    &mut aux,
                    &self.registry.selected_names(),
                    &mut activity.semantic,
                )
                .await;
            if hooked {
                aux.provider.set_attempt_reserve_hook(None);
            }
            if cfg.options.force_llm && !activity.semantic.analysis_accepted {
                return Err(format!(
                    "incomplete: {}",
                    activity
                        .semantic
                        .failure_codes
                        .first()
                        .map_or("INVALID_TASK_SPEC", String::as_str)
                ));
            }
            if let Some(code) = activity.semantic.failure_codes.iter().find(|s| {
                matches!(
                    s.as_str(),
                    "USAGE_UNAVAILABLE" | "TOKEN_BUDGET" | "COST_BUDGET" | "USAGE_OVERFLOW"
                )
            }) {
                return Err(format!("incomplete: {code}"));
            }
            if cancel.is_cancelled() {
                return Err("Operation aborted".into());
            }
            let mut plan = cfg.compose(
                input,
                &self.config.model.id,
                self.config.context_window,
                &self.registry,
                analysis,
                checks,
            )?;
            plan.prepare_contract(input, program, &mut activity);
            Some(plan)
        } else {
            None
        };
        if self.config.auto_compaction && self.config.achl.is_none() {
            let threshold = self.effective_auto_compact_at();
            let used = self.context_breakdown().used_tokens;
            if used >= threshold {
                let _ = self
                    .compact_with_provider(provider, None, cancel.clone())
                    .await;
            }
        }
        self.is_streaming = true;
        self.error_message = None;
        self.max_turns_reached = false;
        let run_cancel = cancel.child_token();
        let deadline_task = self
            .achl_budget
            .as_ref()
            .and_then(|b| b.remaining_deadline())
            .map(|wait| {
                let tok = run_cancel.clone();
                tokio::spawn(async move {
                    if !wait.is_zero() {
                        tokio::time::sleep(wait).await;
                    }
                    tok.cancel();
                })
            });
        let sse_cancel = run_cancel.child_token();
        if let Some(ref mcp) = self.mcp_manager {
            mcp.start_sse_listeners(sse_cancel.clone());
        }
        let mut scoped_registry = adaptive
            .as_ref()
            .map(|plan| self.registry.for_task(&plan.defer));
        let mut declarations = scoped_registry
            .as_ref()
            .unwrap_or(&self.registry)
            .declarations();
        if adaptive.as_ref().is_some_and(|p| p.inline_number) {
            declarations
                .retain(|t| t["name"] == "calculator" || t["function"]["name"] == "calculator");
        }
        let context = AgentContext {
            messages: self.messages.clone(),
        };
        let baseline_raw_tokens =
            raw_active_token_estimate(&self.system_sections, &self.registry, &self.messages);
        let compact_at = self
            .config
            .auto_compaction
            .then(|| self.effective_auto_compact_at());
        let keep_recent_tokens = self.compaction_keep_recent_tokens();
        let turn_id = self.session_journal.allocate_turn_id()?;
        if let Some(path) = self.config.session_path.clone() {
            self.save_session_locked(run_session_lock.as_ref().expect("session lock acquired"), &path)?;
        }
        let checkpoint_header = self.session_header();
        let session_id = self.session_id.clone();
        self.jobs.set_owner_session_id(session_id.clone());
        let _ = self.jobs.deliver_completed_into(&mut self.session_inbox);
        let mut host = HarnessLoopHost {
            adaptive: adaptive.as_ref(),
            activity,
            repair_pending: None,
            repairing: false,
            config: &self.config,
            shell_env: &self.shell_env,
            hooks: self.hooks.clone(),
            stop_continuations: 0,
            registry: scoped_registry.as_mut().unwrap_or(&mut self.registry),
            custom_agents: &self.custom_agents,
            mcp_manager: self.mcp_manager.as_ref(),
            interactions: self.interactions.clone(),
            declarations,
            provider,
            events_tx,
            root_cancel: cancel.clone(),
            cancel: run_cancel,
            started_at,
            queues: self.queues.clone(),
            usage: &mut self.usage,
            turns: &mut self.turns,
            turn_count_this_run: 0,
            pending_tool_calls: &mut self.pending_tool_calls,
            error_message: &mut self.error_message,
            last_reported_input_tokens: &mut self.last_reported_input_tokens,
            last_estimated_at_report: &mut self.last_estimated_at_report,
            baseline_raw_tokens,
            messages_out: Vec::new(),
            new_messages: Vec::new(),
            compact_at,
            keep_recent_tokens,
            compacted_mid_run: false,
            rearm_at: 0,
            force_compact: false,
            overflow_retried: false,
            max_turns_hit: false,
            checkpoint: self
                .config
                .session_path
                .as_deref()
                .map(|path| (path, checkpoint_header)),
            base_messages: &self.messages,
            achl_budget: self.achl_budget.as_mut(),
            achl_terminate_triggered: false,
            shared_budget,
            active_attempt_id: None,
            session_id,
            session_journal: &mut self.session_journal,
            session_inbox: &mut self.session_inbox,
            session_revision: &mut self.session_revision,
            session_lock: run_session_lock.as_ref(),
            turn_id,
            jobs: self.jobs.clone(),
        };

        if let Some(plan) = &adaptive {
            host.emit(plan.progress("selected"))?;
            host.emit(AgentEvent::AdaptiveSelection {
                task_spec: plan.spec.clone(),
                analysis: plan.analysis.clone(),
                revision: plan.revision.clone(),
                steps: plan.steps.clone(),
                active: host.declarations.len(),
                deferred: host.registry.deferred_names().len(),
            })?;
        } else if let Some(launch) = self.config.achl.as_ref() {
            host.emit(AgentEvent::AdaptiveProgress {
                family: launch.manifest().family.clone(),
                stage: "assigned".into(),
                compact: self.config.context_window <= 16384,
                lesson: self.system_sections.iter().any(|(key, _)| key == "lesson"),
            })?;
        }
        let result = match entry {
            LoopEntry::Prompt(prompts) => run_agent_loop(&mut host, context, prompts).await,
            LoopEntry::Continue => run_agent_loop_continue(&mut host, context).await,
        };
        if let Some(id) = host.active_attempt_id.take() {
            host.shared_budget.retain_uncertain(&id);
        }
        if adaptive.is_some() {
            let outcome = match &result {
                _ if host.cancel.is_cancelled() => "cancelled",
                _ if host.max_turns_hit => "turn_limit",
                Err(e) if e.starts_with("capacity_exceeded") => "capacity",
                Err(e) if e.starts_with("incomplete") => "incomplete",
                Err(_) => "failed",
                Ok(msgs) => match msgs.last() {
                    Some(Message::Assistant {
                        stop_reason: StopReason::Stop,
                        ..
                    }) => "completed",
                    Some(Message::Assistant {
                        stop_reason: StopReason::Aborted,
                        ..
                    }) => "cancelled",
                    _ => "incomplete",
                },
            };
            host.emit(host.activity.metrics(
                outcome,
                host.repairing,
                host.overflow_retried,
                host.started_at,
            ))?;
        }
        if let Some(task) = deadline_task {
            task.abort();
        }
        let was_cancelled = cancel.is_cancelled() || host.cancel.is_cancelled();
        let messages_out = std::mem::take(&mut host.messages_out);
        let compacted_mid_run = host.compacted_mid_run;
        self.max_turns_reached = host.max_turns_hit;
        sse_cancel.cancel();
        drop(host);
        if adaptive.is_some() && self.mcp_manager.is_some() {
            self.registry.sync_mcp_tools();
        }
        if was_cancelled {
            self.jobs.cancel_and_await_all().await;
        }
        let _ = self.jobs.deliver_completed_into(&mut self.session_inbox);
        self.drain_hook_warnings();
        self.is_streaming = false;
        self.pending_tool_calls.clear();
        match result {
            Ok(new_msgs) => {
                self.messages.extend(new_msgs.clone());
                if compacted_mid_run {
                    // D-12: persisted history agrees with the compacted context.
                    self.compact(None);
                }
                if let Some(session_file) = self.config.session_path.clone() {
                    self.save_session_locked(run_session_lock.as_ref().expect("session lock acquired"), &session_file)?;
                }
                Ok(new_msgs)
            }
            Err(err) => {
                if let Some(ref mut budget) = self.achl_budget {
                    budget.usage_known = false;
                }
                // D-11: keep the completed prefix of this run so `continue` works.
                let keep = complete_prefix_len(&messages_out);
                self.messages.extend(messages_out.into_iter().take(keep));
                if compacted_mid_run {
                    self.compact(None);
                }
                self.error_message = Some(err.clone());
                if let Some(session_file) = self.config.session_path.clone() {
                    if let Err(save_err) = self.save_session_locked(run_session_lock.as_ref().expect("session lock acquired"), &session_file) {
                        return Err(format!("{err}; failed to save session: {save_err}"));
                    }
                }
                Err(err)
            }
        }
    }
}

enum LoopEntry {
    Prompt(Vec<Message>),
    Continue,
}

struct HarnessLoopHost<'a, P: ModelProvider + 'static> {
    adaptive: Option<&'a crate::adaptive::Plan>,
    activity: AdaptiveActivity,
    repair_pending: Option<String>,
    repairing: bool,
    config: &'a HarnessConfig,
    shell_env: &'a ShellSessionEnv,
    hooks: Arc<Hooks>,
    /// Times a `Stop` hook has sent this run back to the model.
    stop_continuations: usize,
    registry: &'a mut ToolRegistry,
    custom_agents: &'a [CustomAgent],
    mcp_manager: Option<&'a Arc<McpManager>>,
    interactions: InteractionBroker,
    declarations: Vec<Value>,
    provider: &'a mut P,
    events_tx: Option<mpsc::UnboundedSender<AgentEvent>>,
    root_cancel: CancellationToken,
    cancel: CancellationToken,
    started_at: Instant,
    queues: QueueHandle,
    usage: &'a mut UsageTotals,
    turns: &'a mut usize,
    turn_count_this_run: usize,
    pending_tool_calls: &'a mut BTreeSet<String>,
    error_message: &'a mut Option<String>,
    last_reported_input_tokens: &'a mut Option<u64>,
    last_estimated_at_report: &'a mut u64,
    baseline_raw_tokens: u64,
    messages_out: Vec<Message>,
    new_messages: Vec<Message>,
    /// `None` when auto-compaction is off.
    compact_at: Option<u64>,
    keep_recent_tokens: u64,
    compacted_mid_run: bool,
    /// After an ineffective compaction: do not fire again before the estimate reaches this (D-24).
    rearm_at: u64,
    /// Set by the overflow retry: compact the loop's own context on the next `prepare_next_turn`.
    force_compact: bool,
    overflow_retried: bool,
    /// D-22: set by `finish_turn` when the cap ends the run with tool results pending.
    max_turns_hit: bool,
    /// D-18: session file and header written after every completed turn.
    checkpoint: Option<(&'a Path, SessionHeader)>,
    /// History before this run; prefix of every checkpoint.
    base_messages: &'a [Message],
    achl_budget: Option<&'a mut AchlRunBudget>,
    achl_terminate_triggered: bool,
    shared_budget: SharedBudget,
    active_attempt_id: Option<String>,
    session_id: String,
    session_journal: &'a mut SessionJournal,
    session_inbox: &'a mut InboxJournal,
    session_revision: &'a mut u64,
    session_lock: Option<&'a SessionLock>,
    turn_id: String,
    jobs: JobManager,
}

fn save_host_checkpoint(
    path: &Path,
    header: &SessionHeader,
    lock: &SessionLock,
    revision: &mut u64,
    messages: &[Message],
    plan: &CodingPlanState,
    journal: &SessionJournal,
    inbox: &InboxJournal,
    jobs: &[JobRecord],
) -> Result<(), String> {
    let mut current_header = header.clone();
    current_header.revision = *revision;
    current_header.turn_sequence = current_header.turn_sequence.max(journal.next_turn_sequence());
    *revision = crate::session::save_session_with_jobs_cas(
        lock,
        path,
        *revision,
        &current_header,
        messages,
        plan,
        journal,
        inbox,
        jobs,
    )?;
    Ok(())
}

impl<P: ModelProvider + 'static> Tools for HarnessLoopHost<'_, P> {
    fn emit(&mut self, event: AgentEvent) -> Result<(), String> {
        let mut progress = None;
        match &event {
            AgentEvent::ToolExecutionStart {
                tool_call_id,
                tool_name,
                ..
            } => {
                if let Some(b) = self.achl_budget.as_mut()
                    && !self.registry.has_tool(tool_name)
                {
                    b.invalid_calls_count = b.invalid_calls_count.saturating_add(1);
                }
                self.pending_tool_calls.insert(tool_call_id.clone());
            }
            AgentEvent::ToolExecutionEnd {
                tool_call_id,
                is_error,
                tool_name,
                ..
            } => {
                if let Some(plan) = self.adaptive
                    && !self.repairing
                    && let Some(index) =
                        self.activity
                            .advance(&plan.milestones, tool_name, *is_error)
                {
                    progress = Some(plan.progress(&format!("milestone_{index}")));
                }
                self.activity.tool_calls += 1;
                self.activity.tool_errors += usize::from(*is_error);
                self.pending_tool_calls.remove(tool_call_id);
                if let Some(ref mut budget) = self.achl_budget {
                    budget.tool_calls_count = budget.tool_calls_count.saturating_add(1);
                }
            }
            AgentEvent::MessageEnd { message } => {
                self.messages_out.push(message.clone());
            }
            AgentEvent::TurnEnd { message, .. } => {
                *self.turns += 1;
                self.turn_count_this_run += 1;
                if let Message::Assistant { metadata, .. } = message {
                    if let Some(err) = metadata.get("errorMessage").and_then(Value::as_str) {
                        *self.error_message = Some(err.to_owned());
                    }
                    let mut saw_usage = false;
                    let attempt_id = self.active_attempt_id.take();
                    if let Some(raw_usage) = metadata.get("usage")
                        && let Ok(parsed) = serde_json::from_value::<Usage>(raw_usage.clone())
                    {
                        let incomplete =
                            raw_usage.get("usageIncomplete") == Some(&Value::Bool(true));
                        if !incomplete {
                            saw_usage = true;
                        }
                        let _ = add_usage_to_totals(self.usage, &parsed);
                        if self.adaptive.is_some() {
                            self.activity.semantic.charge(Some(&parsed), true)
                        }
                        if let Some(ref id) = attempt_id {
                            settle_usage_for_attempt(
                                &self.shared_budget,
                                id,
                                &parsed,
                                saw_usage,
                            );
                        }
                        let total_prompt = parsed.input + parsed.cache_read + parsed.cache_write;
                        if total_prompt > 0 {
                            *self.last_reported_input_tokens = Some(total_prompt);
                            let delta_msgs = estimate_context_tokens(&self.messages_out);
                            *self.last_estimated_at_report = self.baseline_raw_tokens + delta_msgs;
                        }
                    } else if let Some(ref id) = attempt_id {
                        self.shared_budget.retain_uncertain(id);
                    }
                    if let Some(plan) = self.adaptive {
                        if !saw_usage {
                            self.activity.semantic.task_cost_incomplete = true
                        }
                        self.activity
                            .semantic
                            .check_cost(&plan.options, false)
                            .map_err(|code| format!("incomplete: {code}"))?;
                    }
                    if !saw_usage && let Some(ref mut budget) = self.achl_budget {
                        budget.usage_known = false;
                    }
                }
                if let Some((path, header)) = &self.checkpoint {
                    let _ = self.jobs.deliver_completed_into(self.session_inbox);
                    let out = &self.messages_out[..complete_prefix_len(&self.messages_out)];
                    let all = [self.base_messages, out].concat();
                    save_host_checkpoint(
                        path,
                        header,
                        self.session_lock.ok_or_else(|| "Session checkpoint has no held lock".to_owned())?,
                        self.session_revision,
                        &all,
                        &self.registry.plan_snapshot(),
                        self.session_journal,
                        self.session_inbox,
                        &self.jobs.snapshot(),
                    )?;
                }
            }
            AgentEvent::AgentEnd { messages } => {
                self.new_messages = messages.clone();
            }
            _ => {}
        }
        if let Some(tx) = &self.events_tx {
            let _ = tx.send(event);
            if let Some(step) = progress {
                let _ = tx.send(step);
            }
        }
        Ok(())
    }

    fn has_tool(&self, name: &str) -> bool {
        self.registry.has_tool(name)
    }

    fn monotonic_ms(&mut self) -> f64 {
        self.started_at.elapsed().as_secs_f64() * 1000.0
    }

    fn timestamp_ms(&mut self) -> u64 {
        now_unix_ms()
    }

    fn is_aborted(&self) -> bool {
        self.cancel.is_cancelled()
    }

    fn tool_execution_mode(&self) -> ToolExecutionMode {
        self.config.tool_execution_mode
    }

    fn is_tool_sequential(&self, name: &str) -> bool {
        self.adaptive.is_some_and(|p| {
            p.milestones.iter().any(|step| step == name)
                || (p.observes_sources() && crate::verification::evidence::source_tool(name))
        }) || self.registry.tool_is_sequential(name)
    }

    fn is_tool_parallel_safe(&self, name: &str) -> bool {
        let hook_counts = self.hooks.counts();
        if hook_counts.contains_key("PreToolUse") || hook_counts.contains_key("PostToolUse") {
            return false;
        }
        !self.is_tool_sequential(name) && self.registry.is_tool_read_only(name)
    }

    fn canonical_tool_name(&self, name: &str) -> Option<String> {
        self.registry.canonical_name(name)
    }

    async fn execute_batch_parallel(
        &mut self,
        prepared: Vec<(ToolCall, Fields)>,
    ) -> Result<Vec<(ToolCall, Fields, Result<AgentToolResult, String>, u64)>, String> {
        let limit = self.max_parallel_tools().max(1);
        let semaphore = Arc::new(tokio::sync::Semaphore::new(limit));
        let futs = prepared.into_iter().map(|(call, args)| {
            let registry = self.registry.clone();
            let cancel = self.cancel.clone();
            let events_tx = self.events_tx.clone();
            let semaphore = semaphore.clone();
            let started = Instant::now();
            async move {
                let _permit = semaphore.acquire_owned().await.ok();
                let res = if call.name == "delegate_agent" {
                    Err("delegate_agent must run sequentially".to_owned())
                } else {
                    let (ptx, mut prx) = mpsc::unbounded_channel::<Value>();
                    let mut fut = std::pin::pin!(registry.execute_with_progress(
                        &call,
                        &args,
                        &cancel,
                        Some(ptx),
                    ));
                    let mut channel_open = true;
                    loop {
                        tokio::select! {
                            biased;
                            val = prx.recv(), if channel_open => match val {
                                Some(partial_result) => {
                                    if let Some(ref tx) = events_tx {
                                        let _ = tx.send(AgentEvent::ToolExecutionUpdate {
                                            tool_call_id: call.id.clone(),
                                            tool_name: call.name.clone(),
                                            args: call.arguments.clone(),
                                            partial_result,
                                        });
                                    }
                                }
                                None => channel_open = false,
                            },
                            res = &mut fut => {
                                while let Ok(partial_result) = prx.try_recv() {
                                    if let Some(ref tx) = events_tx {
                                        let _ = tx.send(AgentEvent::ToolExecutionUpdate {
                                            tool_call_id: call.id.clone(),
                                            tool_name: call.name.clone(),
                                            args: call.arguments.clone(),
                                            partial_result,
                                        });
                                    }
                                }
                                break res;
                            }
                        }
                    }
                };
                let duration_ms = (started.elapsed().as_secs_f64() * 1000.0).round() as u64;
                (call, args, res, duration_ms)
            }
        });
        let out = join_all(futs).await;
        if self.config.achl.is_some() && self.mcp_manager.is_some() {
            self.registry.sync_mcp_tools();
        }
        self.declarations = self.registry.declarations();
        Ok(out)
    }

    fn prepare_arguments(&mut self, tool_call: &ToolCall) -> Result<Fields, String> {
        self.registry.prepare_arguments(tool_call).inspect_err(|_| {
            if let Some(b) = self.achl_budget.as_mut() {
                b.invalid_calls_count = b.invalid_calls_count.saturating_add(1);
            }
        })
    }

    fn validate_arguments(&mut self, prepared: &ToolCall) -> Result<Fields, String> {
        self.registry
            .validate_arguments(prepared)
            .inspect_err(|err| {
                if !err.starts_with("policy_denied:")
                    && let Some(b) = self.achl_budget.as_mut()
                {
                    b.invalid_calls_count = b.invalid_calls_count.saturating_add(1);
                }
            })
    }

    async fn before_tool_call(
        &mut self,
        _assistant: &Message,
        _context: &AgentContext,
        tool_call: &ToolCall,
        args: &Fields,
    ) -> Result<Option<ToolBlock>, String> {
        let write_lock = self.jobs.workspace_write_lock();
        let _guard = if self.registry.is_tool_read_only(&tool_call.name) {
            None
        } else {
            Some(tokio::select! {
                biased;
                _ = self.cancel.cancelled() => return Err("Operation aborted".into()),
                guard = write_lock.lock() => guard,
            })
        };
        if self.cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        if let Some(plan) = self.adaptive {
            if self.repairing {
                let Some(draft) = &self.activity.draft else {
                    return Err("incomplete: tool calls forbidden during response repair".into());
                };
                if self.activity.attempted
                    || tool_call.name != "write"
                    || !matches!(_assistant,Message::Assistant{content,..} if content.iter().filter(|b|matches!(b,Block::ToolCall(_))).count()==1)
                {
                    return Err("incomplete: repair permits one declared write".into());
                }
                self.activity.attempted = true;
                let name = args["path"].as_str().ok_or("invalid repair target")?;
                let content = args["content"].as_str().ok_or("missing repair data")?;
                let root = self.registry.workspace().root();
                let mut candidate = plan.snapshot(root)?;
                if self
                    .activity
                    .repair_target
                    .as_deref()
                    .is_some_and(|target| target != name)
                    || &candidate != draft
                    || content.len() > 8 * 1024 * 1024
                    || !draft.get(name).is_some_and(|original| {
                        self.activity.written.get(name) == Some(&crate::achl::sha256_hex(original))
                    })
                {
                    return Err("incomplete: changed or unauthorized repair target".into());
                }
                candidate.insert(name.into(), content.as_bytes().to_vec());
                plan.verify(root, &candidate)
                    .map_err(|e| format!("incomplete: {e}"))?;
            } else {
                let key = AdaptiveActivity::key(&tool_call.name, args);
                if let Some(next) = plan.milestones.get(self.activity.milestone)
                    && next != &tool_call.name
                    && plan.milestones[self.activity.milestone + 1..].contains(&tool_call.name)
                {
                    return Err(format!("workflow requires {next} first"));
                }
                if self.activity.failures.contains(&key) {
                    self.activity.repeated += 1;
                    return Ok(Some(ToolBlock{reason:Some("An identical call failed. Change the arguments or choose a different tool.".into()),terminate:false}));
                }
            }
        }
        if self.config.achl.is_some() {
            if let Some(ref budget) = self.achl_budget
                && budget.is_expired()
            {
                self.achl_terminate_triggered = true;
                self.cancel.cancel();
                return Ok(Some(ToolBlock {
                    reason: Some("deadline_expired: assignment TTL elapsed".into()),
                    terminate: true,
                }));
            }
            let allowed = self
                .registry
                .achl_policy()
                .is_some_and(|p| p.allows_tool(&tool_call.name));
            if !allowed {
                return Ok(Some(ToolBlock {
                    reason: Some(format!(
                        "policy_denied: tool '{}' is not permitted in ACHL mode",
                        tool_call.name
                    )),
                    terminate: false,
                }));
            }
            if let Some(ref budget) = self.achl_budget
                && !try_reserve_credit(&budget.remaining_tool_calls)
            {
                return Ok(Some(ToolBlock {
                    reason: Some("budget_exhausted: no remaining tool credits".into()),
                    terminate: false,
                }));
            }
            return Ok(None);
        }
        hooked_authorize(
            &self.hooks,
            &self.interactions,
            self.registry,
            tool_call,
            args,
            &self.cancel,
        )
        .await
    }

    async fn after_tool_call(
        &mut self,
        _assistant: &Message,
        _context: &AgentContext,
        tool_call: &ToolCall,
        args: &Fields,
        result: &AgentToolResult,
        is_error: bool,
    ) -> Result<Option<ToolResultPatch>, String> {
        if self.config.achl.is_some() {
            if is_error && let Some(ref mut budget) = self.achl_budget {
                let canon_args = serde_json::to_string(args).unwrap_or_default();
                if budget.record_failure(&tool_call.name, &canon_args) {
                    self.achl_terminate_triggered = true;
                    return Ok(Some(ToolResultPatch {
                        terminate: Some(true),
                        ..Default::default()
                    }));
                }
            }
            return Ok(None);
        }
        let write_lock = self.jobs.workspace_write_lock();
        let _guard = if self.registry.is_tool_read_only(&tool_call.name) {
            None
        } else {
            Some(tokio::select! {
                biased;
                _ = self.cancel.cancelled() => return Err("Operation aborted".into()),
                guard = write_lock.lock() => guard,
            })
        };
        if self.cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        let patch =
            post_tool_patch(&self.hooks, tool_call, args, result, is_error, &self.cancel).await;
        if let Some(plan) = self.adaptive {
            let is_error = is_error || patch.as_ref().and_then(|p| p.is_error).unwrap_or(false);
            let unmodified = !is_error
                && patch
                    .as_ref()
                    .is_none_or(|p| p.content.is_none() && p.details.is_none());
            let own_output = args
                .get("path")
                .and_then(Value::as_str)
                .is_some_and(|path| {
                    self.activity.written.contains_key(path)
                        || self.activity.review.is_generated_artifact(path)
                });
            if unmodified
                && own_output
                && crate::verification::evidence::source_tool(&tool_call.name)
            {
                self.activity.review.observe_artifact_extraction(
                    self.registry.workspace(),
                    &tool_call.name,
                    args,
                    result,
                );
            } else if plan.observes_sources()
                && unmodified
                && !own_output
                && (crate::verification::evidence::source_tool(&tool_call.name)
                    || tool_call.name == "calculator")
            {
                self.activity.review.observe(
                    self.registry.workspace(),
                    &tool_call.name,
                    args,
                    result,
                );
            }
            if unmodified && !own_output && tool_call.name == "read" {
                self.activity
                    .observe_read(plan, &tool_call.id, args, result);
            }
            if is_error {
                self.activity
                    .failures
                    .insert(AdaptiveActivity::key(&tool_call.name, args));
                self.emit(plan.progress("change_strategy"))?;
            } else if unmodified
                && matches!(
                    tool_call.name.as_str(),
                    "write"
                        | "xlsx_write"
                        | "docx_write"
                        | "skill_run_script"
                        | "skill_validate_output"
                )
            {
                if let Some((path, sha256)) = self.activity.review.record_artifact(
                    self.registry.workspace(),
                    &tool_call.name,
                    args,
                    result,
                ) {
                    self.activity.written.insert(path, sha256);
                }
            }
        }
        Ok(patch)
    }

    async fn execute(
        &mut self,
        tool_call: &ToolCall,
        args: &Fields,
        on_progress: &mut dyn FnMut(&mut Self, Value),
    ) -> Result<AgentToolResult, String> {
        if tool_call.name == "ask_user" {
            return execute_ask_user_tool(&self.interactions, tool_call, args, &self.cancel).await;
        }
        if tool_call.name == "delegate_agent" {
            let input: DelegateAgentInput = serde_json::from_value(Value::Object(args.clone()))
                .map_err(|e| format!("Invalid delegate_agent args: {e}"))?;
            let Some(agent) = self
                .custom_agents
                .iter()
                .find(|a| a.name == input.agent)
                .cloned()
            else {
                return Err(format!("Custom agent {:?} not found", input.agent));
            };
            let res = Box::pin(self.execute_delegate_agent(&agent, &input)).await;
            let _ = self.jobs.deliver_completed_into(self.session_inbox);
            if let Some((path, header)) = &self.checkpoint {
                let out = &self.messages_out[..complete_prefix_len(&self.messages_out)];
                let all = [self.base_messages, out].concat();
                save_host_checkpoint(
                    path,
                    header,
                    self.session_lock.ok_or_else(|| "Session checkpoint has no held lock".to_owned())?,
                    self.session_revision,
                    &all,
                    &self.registry.plan_snapshot(),
                    self.session_journal,
                    self.session_inbox,
                    &self.jobs.snapshot(),
                )?;
            }
            return res;
        }

        // Every harness in this job manager shares the same workspace lock.  Acquire it
        // only for effectful tools, after delegation has returned above, so parent,
        // inline child, resumed child and background child cannot race workspace writes.
        // A cancelled waiter must never dispatch after it eventually reaches the lock.
        let workspace_write_lock = self.jobs.workspace_write_lock();
        let _workspace_write_guard = if self.registry.is_tool_read_only(&tool_call.name) {
            None
        } else {
            Some(tokio::select! {
                biased;
                _ = self.cancel.cancelled() => return Err("Operation aborted".into()),
                guard = workspace_write_lock.lock() => guard,
            })
        };
        if self.cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }

        if self.adaptive.is_some_and(|plan| plan.observes_sources()) {
            self.activity
                .review
                .begin(self.registry.workspace(), &tool_call.name, args);
        }
        let journal_key = if self.checkpoint.is_some() {
            let key = ToolJournalKey {
                session_id: self.session_id.clone(),
                turn_id: self.turn_id.clone(),
                call_id: tool_call.id.clone(),
                args_sha256: canonical_args_sha256(&Value::Object(args.clone())),
            };
            match self.session_journal.record_intent(&key, &tool_call.name)? {
                Recovery::Dispatch => {
                    if let Some((path, header)) = &self.checkpoint {
                        let out = &self.messages_out[..complete_prefix_len(&self.messages_out)];
                        let all = [self.base_messages, out].concat();
                        save_host_checkpoint(
                            path,
                            header,
                            self.session_lock.ok_or_else(|| "Session checkpoint has no held lock".to_owned())?,
                            self.session_revision,
                            &all,
                            &self.registry.plan_snapshot(),
                            self.session_journal,
                            self.session_inbox,
                            &self.jobs.snapshot(),
                        )?;
                    }
                }
                Recovery::Reuse => {
                    let (_, entry) = self.session_journal.recovery_for(
                        &key.session_id,
                        &key.turn_id,
                        &key.call_id,
                        &key.args_sha256,
                    )?;
                    if let Some(entry) = entry {
                        if entry.is_error {
                            let msg = entry
                                .result
                                .as_ref()
                                .and_then(Value::as_str)
                                .unwrap_or("recorded tool error")
                                .to_owned();
                            return Err(msg);
                        }
                        if let Some(ref val) = entry.result
                            && let Ok(reused) = serde_json::from_value::<AgentToolResult>(val.clone())
                        {
                            return Ok(reused);
                        }
                    }
                }
                Recovery::Reconcile => {
                    return Err(format!(
                        "reconcile_required: tool call '{}' (id {}) has uncertain prior intent; refusing automatic redispatch",
                        tool_call.name, tool_call.id
                    ));
                }
            }
            Some(key)
        } else {
            None
        };
        let registry = self.registry.clone();
        let cancel = self.cancel.clone();
        let (ptx, mut prx) = mpsc::unbounded_channel::<Value>();
        let mut fut =
            std::pin::pin!(registry.execute_with_progress(tool_call, args, &cancel, Some(ptx)));
        let mut channel_open = true;
        let res = loop {
            tokio::select! {
                biased;
                val = prx.recv(), if channel_open => match val {
                    Some(v) => on_progress(self, v),
                    None => channel_open = false,
                },
                res = &mut fut => {
                    while let Ok(v) = prx.try_recv() {
                        on_progress(self, v);
                    }
                    break res;
                }
            }
        };
        drop(_workspace_write_guard);
        if let Some(ref key) = journal_key {
            let (val, is_err) = match &res {
                Ok(ok_res) => (serde_json::to_value(ok_res).ok(), false),
                Err(err) => (Some(Value::String(err.clone())), true),
            };
            self.session_journal
                .record_result(key, &tool_call.name, val, is_err)?;
            if let Some((path, header)) = &self.checkpoint {
                let out = &self.messages_out[..complete_prefix_len(&self.messages_out)];
                let all = [self.base_messages, out].concat();
                save_host_checkpoint(
                    path,
                    header,
                    self.session_lock.ok_or_else(|| "Session checkpoint has no held lock".to_owned())?,
                    self.session_revision,
                    &all,
                    &self.registry.plan_snapshot(),
                    self.session_journal,
                    self.session_inbox,
                    &self.jobs.snapshot(),
                )?;
            }
        }
        let visual_review =
            tool_call.name == "skill_validate_output" && args.contains_key("visionPage");
        if visual_review
            || matches!(
                tool_call.name.as_str(),
                "vision_extract" | "vision_analyze" | "chart_extract"
            )
        {
            let plan = self
                .adaptive
                .filter(|p| p.options.vision.is_some())
                .ok_or("Vision requires --adaptive and --vision-model")?;
            let raw = res?;
            let hooked = install_capped_hook(self.provider, &self.shared_budget, "vision");
            let mut aux = crate::adaptive::semantic::Auxiliary {
                options: &plan.options,
                provider: self.provider,
                model: &self.config.model.id,
                window: self.config.context_window,
                usage: self.usage,
                cancel: &self.cancel,
            };
            let extracted = crate::documents::vision::extract(
                &tool_call.name,
                &raw,
                &mut aux,
                &mut self.activity.semantic,
            )
            .await
            .map_err(|code| {
                self.activity.semantic.code(code);
                code.to_owned()
            });
            if hooked {
                self.provider.set_attempt_reserve_hook(None);
            }
            return extracted;
        }
        // Refresh declared tool schemas in case `tool_search` activated deferred tools
        // or ACHL strict pre-dispatch refresh dropped a drifted MCP tool.
        if self.config.achl.is_some() && self.mcp_manager.is_some() {
            self.registry.sync_mcp_tools();
        }
        self.declarations = self.registry.declarations();
        res
    }
}

struct BorrowedProvider<'a, P>(&'a mut P);

impl<P: ModelProvider> ModelProvider for BorrowedProvider<'_, P> {
    fn stream(
        &mut self,
        request: ProviderRequest,
        cancel: CancellationToken,
    ) -> impl std::future::Future<Output = Result<EventStream<Value, Message>, String>> + Send {
        self.0.stream(request, cancel)
    }

    fn set_model(&mut self, spec: &ModelSpec) -> Result<(), String> {
        self.0.set_model(spec)
    }

    fn available_models(&self) -> Vec<ModelSpec> {
        self.0.available_models()
    }

    fn active_model(&self) -> Option<ModelSpec> {
        self.0.active_model()
    }

    fn set_auto_retry(&mut self, enabled: bool) {
        self.0.set_auto_retry(enabled);
    }

    fn set_attempt_reserve_hook(&mut self, hook: Option<crate::provider::AttemptReserveHook>) {
        self.0.set_attempt_reserve_hook(hook);
    }
}

struct SubagentHost<P: ModelProvider> {
    model: String,
    thinking_level: String,
    registry: ToolRegistry,
    hooks: Arc<Hooks>,
    interactions: InteractionBroker,
    declarations: Vec<Value>,
    provider: P,
    cancel: CancellationToken,
    started: Instant,
    turns: usize,
    /// D-32: model turns allowed before the final no-tools summary turn.
    budget: usize,
    /// D-32: the one extra no-tools summary turn has been requested.
    final_summary: bool,
    /// Provider usage of this child's turns; added to the parent's totals by the caller.
    usage: UsageTotals,
    /// Shared integer-microdollar ledger cloned from the parent harness run.
    shared_budget: SharedBudget,
    active_attempt_id: Option<String>,
    /// Serializes mutable workspace tools across concurrent background children.
    workspace_write_lock: Option<Arc<tokio::sync::Mutex<()>>>,
}

impl<P: ModelProvider> Tools for SubagentHost<P> {
    fn emit(&mut self, event: AgentEvent) -> Result<(), String> {
        if let AgentEvent::TurnEnd { message, .. } = &event {
            self.turns += 1;
            let attempt_id = self.active_attempt_id.take();
            if let Message::Assistant { metadata, .. } = message
                && let Some(raw_usage) = metadata.get("usage")
                && let Ok(parsed) = serde_json::from_value::<Usage>(raw_usage.clone())
            {
                let saw_usage = raw_usage.get("usageIncomplete") != Some(&Value::Bool(true));
                let _ = add_usage_to_totals(&mut self.usage, &parsed);
                if let Some(ref id) = attempt_id {
                    settle_usage_for_attempt(&self.shared_budget, id, &parsed, saw_usage);
                }
            } else if let Some(ref id) = attempt_id {
                self.shared_budget.retain_uncertain(id);
            }
        }
        Ok(())
    }

    fn has_tool(&self, name: &str) -> bool {
        self.registry.has_tool(name)
    }

    fn canonical_tool_name(&self, name: &str) -> Option<String> {
        self.registry.canonical_name(name)
    }

    fn monotonic_ms(&mut self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    fn timestamp_ms(&mut self) -> u64 {
        now_unix_ms()
    }

    fn is_aborted(&self) -> bool {
        self.cancel.is_cancelled()
    }

    fn prepare_arguments(&mut self, tool_call: &ToolCall) -> Result<Fields, String> {
        self.registry.prepare_arguments(tool_call)
    }

    fn validate_arguments(&mut self, prepared: &ToolCall) -> Result<Fields, String> {
        if prepared.name.eq_ignore_ascii_case("delegate_agent") {
            return Err("nested delegation is denied (max depth 1)".into());
        }
        self.registry.validate_arguments(prepared)
    }

    async fn before_tool_call(
        &mut self,
        _assistant: &Message,
        _context: &AgentContext,
        tool_call: &ToolCall,
        args: &Fields,
    ) -> Result<Option<ToolBlock>, String> {
        let write_lock = self.workspace_write_lock.clone();
        let _guard = if self.registry.is_tool_read_only(&tool_call.name) {
            None
        } else if write_lock.is_some() {
            Some(tokio::select! {
                biased;
                _ = self.cancel.cancelled() => return Err("Operation aborted".into()),
                guard = write_lock.as_ref().expect("write lock checked").lock() => guard,
            })
        } else {
            None
        };
        if self.cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        hooked_authorize(
            &self.hooks,
            &self.interactions,
            &self.registry,
            tool_call,
            args,
            &self.cancel,
        )
        .await
    }

    async fn after_tool_call(
        &mut self,
        _assistant: &Message,
        _context: &AgentContext,
        tool_call: &ToolCall,
        args: &Fields,
        result: &AgentToolResult,
        is_error: bool,
    ) -> Result<Option<ToolResultPatch>, String> {
        let write_lock = self.workspace_write_lock.clone();
        let _guard = if self.registry.is_tool_read_only(&tool_call.name) {
            None
        } else if write_lock.is_some() {
            Some(tokio::select! {
                biased;
                _ = self.cancel.cancelled() => return Err("Operation aborted".into()),
                guard = write_lock.as_ref().expect("write lock checked").lock() => guard,
            })
        } else {
            None
        };
        if self.cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        Ok(post_tool_patch(&self.hooks, tool_call, args, result, is_error, &self.cancel).await)
    }

    fn execute(
        &mut self,
        tool_call: &ToolCall,
        args: &Fields,
        _on_progress: &mut dyn FnMut(&mut Self, Value),
    ) -> impl std::future::Future<Output = Result<AgentToolResult, String>> {
        let is_nested_delegate = tool_call.name.eq_ignore_ascii_case("delegate_agent");
        let is_ask_user = tool_call.name == "ask_user";
        let interactions = self.interactions.clone();
        let registry = self.registry.clone();
        let cancel = self.cancel.clone();
        let is_read_only = self.registry.is_tool_read_only(&tool_call.name);
        let write_lock = if is_read_only {
            None
        } else {
            self.workspace_write_lock.clone()
        };
        let tool_call = tool_call.clone();
        let args = args.clone();
        let declarations_slot = &mut self.declarations;
        async move {
            if is_nested_delegate {
                return Err("nested delegation is denied (max depth 1)".into());
            }
            if is_ask_user {
                return execute_ask_user_tool(&interactions, &tool_call, &args, &cancel).await;
            }
            let _write_guard = if let Some(lock) = &write_lock {
                Some(tokio::select! {
                    biased;
                    _ = cancel.cancelled() => return Err("Operation aborted".into()),
                    guard = lock.lock() => guard,
                })
            } else {
                None
            };
            let res = registry.execute(&tool_call, &args, &cancel).await;
            drop(_write_guard);
            // `tool_search` may have activated deferred tools for the next request.
            *declarations_slot = registry.declarations();
            res
        }
    }
}

impl<P: ModelProvider> Agent for SubagentHost<P> {
    fn thinking_level(&self) -> &str {
        &self.thinking_level
    }

    fn declarations(&self) -> &[Value] {
        &self.declarations
    }

    async fn steering(&mut self) -> Result<Vec<Message>, String> {
        Ok(Vec::new())
    }

    async fn follow_up(&mut self) -> Result<Vec<Message>, String> {
        Ok(Vec::new())
    }

    async fn stream(
        &mut self,
        mut messages: Vec<Message>,
    ) -> Result<EventStream<Value, Message>, String> {
        // D-32: the summary turn is outgoing-only; the loop's context never sees this message.
        let tools = if self.final_summary {
            messages.push(make_user_message(
                "Turn budget reached. Reply with your findings so far; do not call tools.",
            ));
            vec![]
        } else {
            self.declarations.clone()
        };
        let req = ProviderRequest {
            model: self.model.clone(),
            messages,
            tools,
            thinking_level: self.thinking_level.clone(),
        };
        let attempt_id = self.shared_budget.next_attempt_id("child");
        let upper = self
            .shared_budget
            .is_capped()
            .then(|| {
                estimate_request_upper_micros(
                    provider_model_spec(&self.provider, &req.model).as_ref(),
                    &req,
                )
            })
            .flatten();
        self.shared_budget
            .reserve_attempt(&attempt_id, upper)
            .map_err(|code| format!("incomplete: {code}"))?;
        let hooked = install_retry_hook(
            &mut self.provider,
            &self.shared_budget,
            &attempt_id,
            upper,
        );
        let res = self.provider.stream(req, self.cancel.clone()).await;
        if hooked {
            self.provider.set_attempt_reserve_hook(None);
        }
        match res {
            Ok(stream) => {
                self.active_attempt_id = Some(attempt_id);
                Ok(stream)
            }
            Err(err) => {
                self.shared_budget.retain_uncertain(&attempt_id);
                Err(err)
            }
        }
    }

    async fn finish_turn(
        &mut self,
        _context: &AgentContext,
        _assistant: &Message,
        tools: &[Message],
    ) -> Result<Decision, String> {
        if self.cancel.is_cancelled() {
            return Ok(Decision::End);
        }
        if self.turns + 1 >= self.budget {
            // Budget spent with tool results pending: grant one no-tools turn for a summary.
            if !tools.is_empty() && !self.final_summary {
                self.final_summary = true;
                return Ok(Decision::Default);
            }
            return Ok(Decision::End);
        }
        Ok(Decision::Default)
    }
}

fn estimate_model_upper_micros(spec: Option<&ModelSpec>) -> Option<u64> {
    let spec = spec?;
    let max_tokens = spec.max_tokens.filter(|&t| t > 0)?;
    let in_rate = spec
        .cost_input_per_m
        .max(spec.cost_cache_read_per_m)
        .max(spec.cost_cache_write_per_m);
    let out_rate = spec.cost_output_per_m;
    if !in_rate.is_finite() || !out_rate.is_finite() || in_rate < 0.0 || out_rate < 0.0 {
        return None;
    }
    if in_rate == 0.0 && out_rate == 0.0 {
        return None;
    }
    let micros = (spec.context_window as f64) * in_rate + (max_tokens as f64) * out_rate;
    if !micros.is_finite() || micros < 0.0 || micros >= (1u128 << 64) as f64 {
        return None;
    }
    Some(micros.ceil() as u64)
}

fn estimate_request_upper_micros(spec: Option<&ModelSpec>, req: &ProviderRequest) -> Option<u64> {
    let spec = spec?;
    let max_tokens = spec.max_tokens.filter(|&t| t > 0)?;
    let in_rate = spec
        .cost_input_per_m
        .max(spec.cost_cache_read_per_m)
        .max(spec.cost_cache_write_per_m);
    let out_rate = spec.cost_output_per_m;
    if !in_rate.is_finite() || !out_rate.is_finite() || in_rate < 0.0 || out_rate < 0.0 {
        return None;
    }
    if in_rate == 0.0 && out_rate == 0.0 {
        return None;
    }
    let msg_bytes = serde_json::to_string(&req.messages)
        .map(|s| s.len() as u64)
        .unwrap_or(spec.context_window);
    let tool_bytes = serde_json::to_string(&req.tools)
        .map(|s| s.len() as u64)
        .unwrap_or(0);
    let prompt_upper = msg_bytes
        .saturating_add(tool_bytes)
        .saturating_add((req.messages.len() as u64).saturating_mul(64));
    let micros = (prompt_upper as f64) * in_rate + (max_tokens as f64) * out_rate;
    if !micros.is_finite() || micros < 0.0 || micros >= (1u128 << 64) as f64 {
        return None;
    }
    Some(micros.ceil() as u64)
}

fn provider_model_spec<P: ModelProvider>(provider: &P, model: &str) -> Option<ModelSpec> {
    provider
        .available_models()
        .into_iter()
        .find(|spec| spec.id == model)
        .or_else(|| provider.active_model().filter(|spec| spec.id == model))
}

fn install_retry_hook<P: ModelProvider>(
    provider: &mut P,
    budget: &SharedBudget,
    attempt_id: &str,
    upper: Option<u64>,
) -> bool {
    if !budget.is_capped() {
        return false;
    }
    let b = budget.clone();
    let base_id = attempt_id.to_owned();
    let reserve_base = base_id.clone();
    let complete_base = base_id;
    let reserve_budget = b.clone();
    provider.set_attempt_reserve_hook(Some(
        crate::provider::AttemptReserveHook::with_transactional_completion(
            move |_request_id, attempt, _model| {
                if attempt == 0 {
                    return Ok(());
                }
                let retry_id = format!("{reserve_base}-retry-{attempt}");
                reserve_budget.reserve_attempt(&retry_id, upper)
            },
            move |_request_id, attempt, receipt| {
                let id = if attempt == 0 {
                    complete_base.clone()
                } else {
                    format!("{complete_base}-retry-{attempt}")
                };
                settle_attempt_receipt(&b, &id, receipt);
            },
        ),
    ));
    true
}

fn install_capped_hook<P: ModelProvider>(
    provider: &mut P,
    budget: &SharedBudget,
    prefix: &'static str,
) -> bool {
    if !budget.is_capped() {
        return false;
    }
    let mut model_upper = BTreeMap::new();
    for spec in provider.available_models() {
        model_upper.insert(spec.id.clone(), estimate_model_upper_micros(Some(&spec)));
    }
    if let Some(spec) = provider.active_model() {
        model_upper
            .entry(spec.id.clone())
            .or_insert_with(|| estimate_model_upper_micros(Some(&spec)));
    }
    let b = budget.clone();
    let reserve_budget = b.clone();
    let settle_budget = b;
    let attempt_ids = Arc::new(Mutex::new(BTreeMap::<(u64, usize), VecDeque<String>>::new()));
    let reserve_ids = attempt_ids.clone();
    provider.set_attempt_reserve_hook(Some(
        crate::provider::AttemptReserveHook::with_transactional_completion(
            move |request_id, attempt, model| {
                let id = reserve_budget.next_attempt_id(&format!("{prefix}-a{attempt}"));
                let upper = model_upper.get(model).copied().flatten();
                reserve_budget.reserve_attempt(&id, upper)?;
                reserve_ids
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .entry((request_id, attempt))
                    .or_default()
                    .push_back(id);
                Ok(())
            },
            move |request_id, attempt, receipt| {
                let id = attempt_ids
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .get_mut(&(request_id, attempt))
                    .and_then(VecDeque::pop_front);
                if let Some(id) = id {
                    settle_attempt_receipt(&settle_budget, &id, receipt);
                }
            },
        ),
    ));
    true
}

fn settle_usage_for_attempt(
    budget: &SharedBudget,
    attempt_id: &str,
    usage: &Usage,
    saw_usage: bool,
) {
    let receipt = saw_usage.then_some((
        usage.cost.total,
        !budget.is_capped()
            || usage.cost.total_from_provider == Some(true)
            || usage.cost.total > 0.0,
    ));
    settle_attempt_receipt(budget, attempt_id, receipt);
}

fn settle_attempt_receipt(
    budget: &SharedBudget,
    attempt_id: &str,
    receipt: Option<(f64, bool)>,
) {
    if let Some((cost, confirmed)) = receipt
        && cost.is_finite()
        && cost >= 0.0
        && confirmed
        && let Ok(micros) = SharedBudget::usd_to_micros(cost)
    {
        let _ = budget.settle_attempt(attempt_id, micros);
    } else {
        budget.retain_uncertain(attempt_id);
    }
}

/// D-32: turn budget of a delegated run. The agent file is workspace content, so its
/// `max-turns` can lower the budget freely but never raise it above the run's own cap
/// (`DEFAULT_MAX_TURNS` when the run is unlimited).
fn subagent_budget(agent_max: Option<usize>, parent_max: Option<usize>) -> usize {
    agent_max
        .unwrap_or(DEFAULT_SUBAGENT_MAX_TURNS)
        .min(parent_max.unwrap_or(DEFAULT_MAX_TURNS))
        .max(1)
}

struct PreparedSubagent {
    registry: ToolRegistry,
    granted: BTreeSet<String>,
    skipped_tools: Vec<String>,
    visible_skills: Vec<String>,
    model: String,
    model_note: Option<String>,
    system_message: Message,
    thinking_level: String,
    budget: usize,
    spill_dir: PathBuf,
}

#[allow(clippy::too_many_arguments)]
fn prepare_subagent_runtime(
    agent: &CustomAgent,
    config: &HarnessConfig,
    shell_env: &ShellSessionEnv,
    parent_registry: &ToolRegistry,
    mcp_manager: Option<&Arc<McpManager>>,
    interactions: &InteractionBroker,
    catalog: &[ModelSpec],
    existing_granted: Option<&BTreeSet<String>>,
) -> Result<PreparedSubagent, String> {
    let denied_tools: std::collections::BTreeSet<String> = interactions
        .snapshot()
        .denied_tools
        .into_iter()
        .filter_map(|t| normalize_agent_tool(&t))
        .collect();
    let mut parent_grants = parent_registry.effective_grants(&denied_tools);
    if !config.command_wrapper.is_empty() || !shell_env.command_wrapper.is_empty() {
        parent_grants.retain(|name| !matches!(
            name.as_str(),
            "skill_run_script" | "skill_check_dependencies" | "skill_validate_output"
        ));
    }

    let mut skipped_tools: Vec<String> = Vec::new();
    let mut requested = std::collections::BTreeSet::new();
    if agent.tools_declared {
        for raw in &agent.tools {
            match normalize_agent_tool(raw) {
                Some(t) if t == "delegate_agent" => {}
                Some(t) if t.starts_with("mcp__") && t.ends_with('*') => {
                    let prefix = &t[..t.len() - 1];
                    let mut matched = false;
                    for pg in &parent_grants {
                        if pg.starts_with(prefix) {
                            requested.insert(pg.clone());
                            matched = true;
                        }
                    }
                    if !matched {
                        skipped_tools.push(raw.clone());
                    }
                }
                Some(t) => {
                    requested.insert(t);
                }
                None => skipped_tools.push(raw.clone()),
            }
        }
    } else if agent.read_only {
        for t in ["read", "grep", "find", "ls"] {
            requested.insert(t.to_owned());
        }
    } else {
        for t in ["read", "grep", "find", "ls", "bash", "edit", "write"] {
            requested.insert(t.to_owned());
        }
    }
    let mut granted = crate::tools::child_grants(&parent_grants, &requested);
    if let Some(prev) = existing_granted {
        granted = crate::tools::child_grants(&granted, prev);
    }
    for t in &requested {
        if !granted.contains(t) {
            skipped_tools.push(t.clone());
        }
    }
    // ToolRegistry::coding treats an empty list as "default tools", so an empty or
    // fully-denied grant set must fail here instead of falling back to defaults.
    if granted.is_empty() {
        return Err(format!(
            "agent {}: no usable tools (declared: {}; skipped: {})",
            agent.name,
            agent.tools.join(", "),
            skipped_tools.join(", ")
        ));
    }

    let sub_builtins: Vec<String> = granted
        .iter()
        .filter(|t| !t.starts_with("mcp__"))
        .cloned()
        .collect();
    let allowed_mcp: Vec<String> = granted
        .iter()
        .filter(|t| t.starts_with("mcp__"))
        .cloned()
        .collect();
    let mcp_only = sub_builtins.is_empty();
    let read_only = agent.read_only || config.read_only || parent_registry.read_only_mode();
    let mut sub_reg =
        ToolRegistry::coding(parent_registry.workspace().clone(), &sub_builtins, read_only)?
            .with_shell_env(shell_env.clone())
            .with_file_times(parent_registry.file_times())
            .with_mcp_allowlist(allowed_mcp);
    sub_reg.skills = parent_registry.skills.clone();
    if mcp_only {
        sub_reg.clear_builtin_tools();
    }
    if let Some(policy) = parent_registry.achl_policy().cloned() {
        sub_reg = sub_reg.with_achl_policy(policy);
    }
    if let Some(mgr) = mcp_manager {
        sub_reg.attach_mcp(mgr.clone());
    }
    let parent_deferred: std::collections::BTreeSet<String> =
        parent_registry.deferred_names().into_iter().collect();
    let inherited_deferred: Vec<String> = granted
        .iter()
        .filter(|name| parent_deferred.contains(*name))
        .cloned()
        .collect();
    if !inherited_deferred.is_empty() {
        sub_reg = sub_reg.with_deferred_tools(inherited_deferred);
    }
    let mut allowed_final = granted.clone();
    if granted.contains("bash") || granted.contains("powershell") {
        for helper in ["shell_output", "shell_kill"] {
            if parent_grants.contains(helper) {
                allowed_final.insert(helper.to_owned());
            }
        }
    }
    sub_reg.restrict_to_grants(&allowed_final, parent_grants.contains("tool_search"));
    let child_has_skill_tools = allowed_final.iter().any(|t| {
        matches!(
            t.as_str(),
            "skill_search" | "skill_load" | "skill_list_resources" | "skill_read_reference"
        )
    });
    let child_remote_policy = if child_has_skill_tools
        && config.achl.is_none()
        && config.command_wrapper.is_empty()
        && shell_env.command_wrapper.is_empty()
    {
        parent_registry.remote_skill_policy().clone()
    } else {
        crate::skills::runtime::RemoteSkillPolicy::disabled()
    };
    sub_reg.set_remote_skill_policy(child_remote_policy);
    let visible_skills: Vec<String> = sub_reg.skills.iter().map(|s| s.name.clone()).collect();

    // D-34: `inherit`, or an id the provider does not list, runs on the parent's model.
    // An empty catalog cannot validate an explicit id, so that id is kept as declared.
    let parent_model = config.model.id.clone();
    let (model, model_note) = match agent.model.as_deref() {
        None => (parent_model.clone(), None),
        Some(m) if m.trim().eq_ignore_ascii_case("inherit") => (
            parent_model.clone(),
            Some(format!("inherit → parent model '{parent_model}'")),
        ),
        Some(m) if !catalog.is_empty() && !catalog.iter().any(|s| s.id == m) => (
            parent_model.clone(),
            Some(format!("unknown model '{m}', using parent model")),
        ),
        Some(m) => (m.to_owned(), None),
    };
    let system_message = Message::System {
        content: UserContent::Text(format!(
            "You are subagent '{}': {}\n\n{}",
            agent.name, agent.description, agent.instructions
        )),
        metadata: Fields::new(),
    };
    Ok(PreparedSubagent {
        registry: sub_reg,
        granted,
        skipped_tools,
        visible_skills,
        model,
        model_note,
        system_message,
        thinking_level: config.thinking_level.clone(),
        budget: subagent_budget(agent.max_turns, config.max_turns),
        spill_dir: spill_dir(shell_env),
    })
}

fn finalize_subagent_output(
    agent_name: &str,
    out: Vec<Message>,
    spill: &Path,
) -> Result<(String, Vec<Message>), String> {
    // D-34: a child whose last turn errored or was aborted is a failed delegation.
    if let Some((stop, meta)) = out.iter().rev().find_map(|m| match m {
        Message::Assistant {
            stop_reason,
            metadata,
            ..
        } => Some((stop_reason, metadata)),
        _ => None,
    }) && matches!(stop, StopReason::Error | StopReason::Aborted)
    {
        let fallback = if *stop == StopReason::Aborted {
            "aborted"
        } else {
            "unknown error"
        };
        let msg = meta
            .get("errorMessage")
            .and_then(Value::as_str)
            .unwrap_or(fallback);
        return Err(format!("Subagent '{agent_name}' failed: {msg}"));
    }
    let reply = out
        .iter()
        .rev()
        .find_map(|m| match m {
            Message::Assistant { content, .. } => Some(
                content
                    .iter()
                    .filter_map(|b| match b {
                        Block::Text { text, .. } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            _ => None,
        })
        .unwrap_or_else(|| "(subagent returned no text)".to_owned());
    let reply = truncate_output(&reply, Keep::Head, spill).text;
    Ok((reply, out))
}

impl<P: ModelProvider + 'static> HarnessLoopHost<'_, P> {
    async fn execute_delegate_agent(
        &mut self,
        agent: &CustomAgent,
        input: &DelegateAgentInput,
    ) -> Result<AgentToolResult, String> {
        let wants_background = input.background.unwrap_or(false);
        if wants_background && !self.config.background_agents {
            return Err(
                "background agents are disabled (pass --background-agents to enable)".into(),
            );
        }

        if let Some(ref job_id) = input.job_id {
            let mut job = self.jobs.verify_owned(job_id)?;
            if job.state == JobState::Cancelled {
                return Err(format!("background job {job_id:?} is cancelled"));
            }
            if job.state.is_active() {
                if wants_background {
                    return Err(format!("background job {job_id:?} is already active"));
                }
                job = self.jobs.wait_for_job(job_id, &self.cancel).await?;
                let _ = self.jobs.deliver_completed_into(self.session_inbox);
                if job.state == JobState::Cancelled {
                    return Err(format!("background job {job_id:?} is cancelled"));
                }
            }
            let catalog = self.provider.available_models();
            let prep = prepare_subagent_runtime(
                agent,
                self.config,
                self.shell_env,
                self.registry,
                self.mcp_manager,
                &self.interactions,
                &catalog,
                Some(&job.granted_tools),
            )?;

            if wants_background {
                if job.state != JobState::Interrupted {
                    return Err(format!(
                        "background resume requires an interrupted job (got {:?})",
                        job.state
                    ));
                }
                let Some(forked) = self.provider.fork() else {
                    return Err("background agents require a provider that supports fork()".into());
                };
                let child_cancel = self.root_cancel.child_token();
                let queued = self.jobs.prepare_resume_queued(
                    job_id,
                    prep.granted.clone(),
                    child_cancel.clone(),
                )?;
                let spawn_result = self.spawn_background_child(
                    queued.id.clone(),
                    agent.name.clone(),
                    input.task.clone(),
                    job.messages,
                    prep,
                    forked,
                    child_cancel,
                );
                let payload = json!({
                    "jobId": queued.id,
                    "sessionId": queued.owner_session_id,
                    "state": spawn_result,
                    "agent": agent.name,
                });
                return Ok(AgentToolResult {
                    content: vec![Block::Text {
                        text: payload.to_string(),
                        metadata: Fields::new(),
                    }],
                    details: payload,
                    terminate: None,
                    metadata: Fields::new(),
                });
            }

            let was_interrupted = job.state == JobState::Interrupted;
            if was_interrupted {
                self.jobs
                    .begin_inline_resume(job_id, prep.granted.clone())?;
            }
            let mut ctx_messages = Vec::with_capacity(1 + job.messages.len());
            ctx_messages.push(prep.system_message.clone());
            ctx_messages.extend(job.messages.clone());
            let mut host = SubagentHost {
                model: prep.model.clone(),
                thinking_level: prep.thinking_level.clone(),
                declarations: prep.registry.declarations(),
                registry: prep.registry,
                hooks: self.hooks.clone(),
                interactions: self.interactions.clone(),
                provider: BorrowedProvider(self.provider),
                cancel: self.cancel.clone(),
                started: Instant::now(),
                turns: 0,
                budget: prep.budget,
                final_summary: false,
                usage: create_usage_totals(),
                shared_budget: self.shared_budget.clone(),
                active_attempt_id: None,
                workspace_write_lock: Some(self.jobs.workspace_write_lock()),
            };
            let outcome = Box::pin(run_agent_loop(
                &mut host,
                AgentContext {
                    messages: ctx_messages,
                },
                vec![make_user_message(&input.task)],
            ))
            .await;
            if let Some(id) = host.active_attempt_id.take() {
                host.shared_budget.retain_uncertain(&id);
            }
            let child_usage = host.usage.clone();
            self.usage.input = self.usage.input.saturating_add(child_usage.input);
            self.usage.output = self.usage.output.saturating_add(child_usage.output);
            self.usage.cache_read = self.usage.cache_read.saturating_add(child_usage.cache_read);
            self.usage.cache_write = self.usage.cache_write.saturating_add(child_usage.cache_write);
            self.usage.cost += child_usage.cost;

            let (reply, new_msgs) = match outcome
                .map_err(|e| format!("Subagent '{}' failed: {e}", agent.name))
                .and_then(|out| finalize_subagent_output(&agent.name, out, &prep.spill_dir))
            {
                Ok(ok) => ok,
                Err(err) => {
                    if was_interrupted {
                        self.jobs.finish_run(
                            job_id,
                            Vec::new(),
                            None,
                            Some(err.clone()),
                            self.cancel.is_cancelled(),
                        );
                    }
                    return Err(err);
                }
            };
            let final_state = if was_interrupted {
                self.jobs
                    .finish_run(job_id, new_msgs, Some(reply.clone()), None, false);
                let _ = self.jobs.deliver_completed_into(self.session_inbox);
                self.jobs
                    .get(job_id)
                    .map(|j| j.state)
                    .unwrap_or(JobState::Completed)
            } else {
                self.jobs.record_followup_on_completed(
                    job_id,
                    prep.granted,
                    new_msgs,
                    reply.clone(),
                )?;
                JobState::Completed
            };
            let mut details = serde_json::json!({
                "jobId": job_id,
                "sessionId": self.session_id,
                "state": final_state,
                "agent": agent.name,
                "model": prep.model,
                "turns": host.turns,
                "budgetExhausted": host.final_summary,
                "skippedTools": prep.skipped_tools,
                "visibleSkills": prep.visible_skills,
                "usage": {
                    "input": child_usage.input,
                    "output": child_usage.output,
                    "cacheRead": child_usage.cache_read,
                    "cacheWrite": child_usage.cache_write,
                    "cost": child_usage.cost,
                },
            });
            if let Some(note) = prep.model_note {
                details["modelNote"] = Value::String(note);
            }
            return Ok(AgentToolResult {
                content: vec![Block::Text {
                    text: reply,
                    metadata: Fields::new(),
                }],
                details,
                terminate: None,
                metadata: Fields::new(),
            });
        }

        if wants_background {
            let Some(forked) = self.provider.fork() else {
                return Err("background agents require a provider that supports fork()".into());
            };
            let catalog = self.provider.available_models();
            let prep = prepare_subagent_runtime(
                agent,
                self.config,
                self.shell_env,
                self.registry,
                self.mcp_manager,
                &self.interactions,
                &catalog,
                None,
            )?;
            let child_cancel = self.root_cancel.child_token();
            let queued = self.jobs.create_queued(
                agent.name.clone(),
                prep.granted.clone(),
                child_cancel.clone(),
            )?;
            let state = self.spawn_background_child(
                queued.id.clone(),
                agent.name.clone(),
                input.task.clone(),
                Vec::new(),
                prep,
                forked,
                child_cancel,
            );
            let payload = json!({
                "jobId": queued.id,
                "sessionId": queued.owner_session_id,
                "state": state,
                "agent": agent.name,
            });
            return Ok(AgentToolResult {
                content: vec![Block::Text {
                    text: payload.to_string(),
                    metadata: Fields::new(),
                }],
                details: payload,
                terminate: None,
                metadata: Fields::new(),
            });
        }

        Box::pin(run_delegated_subagent(
            agent,
            &input.task,
            self.config,
            self.shell_env,
            &self.hooks,
            self.registry,
            self.mcp_manager,
            &self.interactions,
            self.provider,
            &self.cancel,
            self.usage,
            self.shared_budget.clone(),
            self.jobs.workspace_write_lock(),
        ))
        .await
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_background_child(
        &self,
        job_id: String,
        agent_name: String,
        task: String,
        retained_messages: Vec<Message>,
        prep: PreparedSubagent,
        forked_provider: P,
        child_cancel: CancellationToken,
    ) -> &'static str {
        let jobs = self.jobs.clone();
        let hooks = self.hooks.clone();
        let interactions = self.interactions.clone();
        let shared_budget = self.shared_budget.clone();
        let write_lock = self.jobs.workspace_write_lock();
        let job_id_task = job_id.clone();
        let handle = tokio::spawn(Box::pin(async move {
            if !jobs.mark_running(&job_id_task) {
                return;
            }
            let mut ctx_messages = Vec::with_capacity(1 + retained_messages.len());
            ctx_messages.push(prep.system_message);
            ctx_messages.extend(retained_messages);
            let mut host = SubagentHost {
                model: prep.model,
                thinking_level: prep.thinking_level,
                declarations: prep.registry.declarations(),
                registry: prep.registry,
                hooks,
                interactions,
                provider: forked_provider,
                cancel: child_cancel.clone(),
                started: Instant::now(),
                turns: 0,
                budget: prep.budget,
                final_summary: false,
                usage: create_usage_totals(),
                shared_budget,
                active_attempt_id: None,
                workspace_write_lock: Some(write_lock),
            };
            let outcome = Box::pin(run_agent_loop(
                &mut host,
                AgentContext {
                    messages: ctx_messages,
                },
                vec![make_user_message(&task)],
            ))
            .await;
            if let Some(id) = host.active_attempt_id.take() {
                host.shared_budget.retain_uncertain(&id);
            }
            let cancelled = child_cancel.is_cancelled();
            match outcome
                .map_err(|e| format!("Subagent '{agent_name}' failed: {e}"))
                .and_then(|out| finalize_subagent_output(&agent_name, out, &prep.spill_dir))
            {
                Ok((reply, new_msgs)) => {
                    jobs.finish_run(&job_id_task, new_msgs, Some(reply), None, cancelled);
                }
                Err(err) => {
                    jobs.finish_run(&job_id_task, Vec::new(), None, Some(err), cancelled);
                }
            }
        }));
        self.jobs.attach_handle(&job_id, handle);
        "queued"
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_delegated_subagent<P: ModelProvider>(
    agent: &CustomAgent,
    task: &str,
    config: &HarnessConfig,
    shell_env: &ShellSessionEnv,
    hooks: &Arc<Hooks>,
    parent_registry: &ToolRegistry,
    mcp_manager: Option<&Arc<McpManager>>,
    interactions: &InteractionBroker,
    provider: &mut P,
    cancel: &CancellationToken,
    parent_usage: &mut UsageTotals,
    shared_budget: SharedBudget,
    workspace_write_lock: Arc<tokio::sync::Mutex<()>>,
) -> Result<AgentToolResult, String> {
    let catalog = provider.available_models();
    let prep = prepare_subagent_runtime(
        agent,
        config,
        shell_env,
        parent_registry,
        mcp_manager,
        interactions,
        &catalog,
        None,
    )?;
    let mut host = SubagentHost {
        model: prep.model.clone(),
        thinking_level: prep.thinking_level.clone(),
        declarations: prep.registry.declarations(),
        registry: prep.registry,
        hooks: hooks.clone(),
        interactions: interactions.clone(),
        provider: BorrowedProvider(provider),
        cancel: cancel.clone(),
        started: Instant::now(),
        turns: 0,
        budget: prep.budget,
        final_summary: false,
        usage: create_usage_totals(),
        shared_budget,
        active_attempt_id: None,
        workspace_write_lock: Some(workspace_write_lock),
    };
    // Inline workers own an ephemeral context, independent of resumable background jobs.
    let child_context_id = session_id_for_config(None);
    let ctx = AgentContext {
        messages: vec![prep.system_message],
    };
    let outcome = Box::pin(run_agent_loop(&mut host, ctx, vec![make_user_message(task)])).await;
    if let Some(id) = host.active_attempt_id.take() {
        host.shared_budget.retain_uncertain(&id);
    }
    // Child spend counts toward the session, whether the child succeeded or failed.
    let child_usage = host.usage.clone();
    parent_usage.input = parent_usage.input.saturating_add(child_usage.input);
    parent_usage.output = parent_usage.output.saturating_add(child_usage.output);
    parent_usage.cache_read = parent_usage
        .cache_read
        .saturating_add(child_usage.cache_read);
    parent_usage.cache_write = parent_usage
        .cache_write
        .saturating_add(child_usage.cache_write);
    parent_usage.cost += child_usage.cost;
    let out = outcome.map_err(|e| format!("Subagent '{}' failed: {e}", agent.name))?;
    let (reply, _out) = finalize_subagent_output(&agent.name, out, &prep.spill_dir)?;

    let mut details = serde_json::json!({
        "childContextId": child_context_id,
        "agent": agent.name,
        "model": prep.model,
        "turns": host.turns,
        "budgetExhausted": host.final_summary,
        "skippedTools": prep.skipped_tools,
        "visibleSkills": prep.visible_skills,
        "usage": {
            "input": child_usage.input,
            "output": child_usage.output,
            "cacheRead": child_usage.cache_read,
            "cacheWrite": child_usage.cache_write,
            "cost": child_usage.cost,
        },
    });
    if let Some(note) = prep.model_note {
        details["modelNote"] = Value::String(note);
    }

    Ok(AgentToolResult {
        content: vec![Block::Text {
            text: reply,
            metadata: Fields::new(),
        }],
        details,
        terminate: None,
        metadata: Fields::new(),
    })
}

/// D-73: `PreToolUse` hooks run after validation and before the permission prompt. A block
/// never reaches the prompt; a user-level `allow` skips the prompt but not a deny rule.
async fn hooked_authorize(
    hooks: &Hooks,
    interactions: &InteractionBroker,
    registry: &ToolRegistry,
    tool_call: &ToolCall,
    args: &Fields,
    cancel: &CancellationToken,
) -> Result<Option<ToolBlock>, String> {
    let verdict = hooks.pre_tool(&tool_call.name, args, cancel).await;
    if let Some(reason) = verdict.block {
        return Ok(Some(ToolBlock {
            reason: Some(reason),
            terminate: false,
        }));
    }
    authorize_tool_call(
        interactions,
        registry,
        tool_call,
        args,
        cancel,
        verdict.allow,
    )
    .await
}

/// D-73: a `PostToolUse` block appends the hook's message to the (already produced) result.
async fn post_tool_patch(
    hooks: &Hooks,
    tool_call: &ToolCall,
    args: &Fields,
    result: &AgentToolResult,
    is_error: bool,
    cancel: &CancellationToken,
) -> Option<ToolResultPatch> {
    let note = hooks
        .post_tool(&tool_call.name, args, &result.content, is_error, cancel)
        .await?;
    let mut content = result.content.clone();
    content.push(Block::Text {
        text: format!("\n\n[PostToolUse hook] {note}"),
        metadata: Fields::new(),
    });
    Some(ToolResultPatch {
        content: Some(content),
        ..Default::default()
    })
}

async fn authorize_tool_call(
    interactions: &InteractionBroker,
    registry: &ToolRegistry,
    tool_call: &ToolCall,
    args: &Fields,
    cancel: &CancellationToken,
    hook_allowed: bool,
) -> Result<Option<ToolBlock>, String> {
    let is_ro = registry.is_tool_read_only(&tool_call.name);
    let command = args.get("command").and_then(|v| v.as_str());
    let workdir = args.get("workdir").and_then(|v| v.as_str());
    match interactions.evaluate_tool(&tool_call.name, is_ro, command, workdir) {
        PermissionDecision::Allow => Ok(None),
        PermissionDecision::Deny(reason) => Ok(Some(ToolBlock {
            reason: Some(reason),
            terminate: false,
        })),
        PermissionDecision::Ask if hook_allowed => Ok(None),
        PermissionDecision::Ask => {
            if interactions.is_non_interactive() || !interactions.has_responder() {
                return Ok(Some(ToolBlock {
                    reason: Some(format!(
                        "Permission required for tool '{}' (run with --bypass-permissions / --permission-mode bypass, or connect via --rpc / wss-serve to approve interactively)",
                        tool_call.name
                    )),
                    terminate: false,
                }));
            }
            let req = build_permission_request(tool_call, args);
            match interactions.request(req, cancel).await {
                Err(err) => Ok(Some(ToolBlock {
                    reason: Some(err),
                    terminate: false,
                })),
                Ok(resp) => match resp.decision.as_str() {
                    "allow_once" | "allow_session" | "allow_all" | "bypass" | "allow" => Ok(None),
                    _ => {
                        let note = resp
                            .text
                            .filter(|t| !t.trim().is_empty())
                            .map(|t| format!(" ({t})"))
                            .unwrap_or_default();
                        Ok(Some(ToolBlock {
                            reason: Some(format!(
                                "Permission denied by user for tool '{}'{note}",
                                tool_call.name
                            )),
                            terminate: false,
                        }))
                    }
                },
            }
        }
    }
}

async fn execute_ask_user_tool(
    interactions: &InteractionBroker,
    tool_call: &ToolCall,
    args: &Fields,
    cancel: &CancellationToken,
) -> Result<AgentToolResult, String> {
    let input = ask_user::validate_input(args)?;
    if interactions.is_non_interactive() || !interactions.has_responder() {
        let mut details = serde_json::json!({
            "answered": input.default_value.is_some(),
            "fallback": true,
        });
        let text = if let Some(ref val) = input.default_value {
            details["text"] = Value::String(val.clone());
            val.clone()
        } else {
            "No interactive frontend connected (non-interactive mode); proceed using reasonable defaults."
                .to_owned()
        };
        return Ok(AgentToolResult {
            content: vec![Block::Text {
                text,
                metadata: Fields::new(),
            }],
            details,
            terminate: None,
            metadata: Fields::new(),
        });
    }
    let req = ask_user::to_interaction_request(&tool_call.id, &input);
    let resp = interactions.request(req, cancel).await?;
    ask_user::format_response(&input, &resp)
}

fn raw_active_token_estimate(
    system_sections: &[(String, String)],
    registry: &ToolRegistry,
    messages: &[Message],
) -> u64 {
    let sys_sec_toks: u64 = system_sections
        .iter()
        .map(|(_, text)| estimate_text_tokens(text))
        .sum();
    let tool_toks: u64 = registry
        .active_tool_schemas()
        .iter()
        .map(|(_, _, schema)| estimate_json_tokens(schema))
        .sum();
    let msg_toks = if messages.len() > 1 {
        estimate_context_tokens(&messages[1..])
    } else {
        0
    };
    sys_sec_toks + tool_toks + msg_toks
}

#[allow(clippy::too_many_arguments)]
fn compute_context_breakdown(
    context_window: u64,
    auto_compaction: bool,
    autocompact_buffer: u64,
    auto_compact_at: u64,
    custom_threshold: Option<u64>,
    system_sections: &[(String, String)],
    registry: &ToolRegistry,
    context_files: &[ContextFile],
    skills: &[Skill],
    custom_agents: &[CustomAgent],
    mcp_instructions: &[(String, String)],
    messages: &[Message],
    last_reported_input_tokens: Option<u64>,
    last_estimated_at_report: u64,
) -> ContextBreakdown {
    let cw = context_window.max(1);
    let pct = |tok: u64| -> f64 { ((tok as f64 / cw as f64) * 1000.0).round() / 10.0 };

    // System prompt vs dedicated prompt buckets
    let mut sys_prompt_raw = 0u64;
    let mut sys_prompt_items = Vec::new();
    for (name, text) in system_sections {
        if matches!(
            name.as_str(),
            "project_context" | "skills" | "mcp_instructions" | "custom_agents"
        ) {
            continue;
        }
        let t = estimate_text_tokens(text);
        sys_prompt_raw += t;
        sys_prompt_items.push(ContextItemDetail {
            name: name.clone(),
            tokens: t,
            detail: None,
        });
    }

    let mut mem_items = Vec::new();
    let mut mem_raw = 0u64;
    for cf in context_files {
        let t = estimate_text_tokens(&cf.content);
        mem_raw += t;
        mem_items.push(ContextItemDetail {
            name: cf.path.to_string_lossy().replace('\\', "/"),
            tokens: t,
            detail: None,
        });
    }

    let mut skill_active_items = Vec::new();
    let mut skill_active_raw = 0u64;
    let mut skill_def_items = Vec::new();
    let mut skill_def_raw = 0u64;
    for sk in skills {
        let summary_t = if sk.disable_model_invocation {
            0
        } else {
            estimate_text_tokens(&format!(
                "{} {} {}",
                sk.name,
                sk.description,
                sk.file_path.display()
            )) + 10
        };
        skill_active_raw += summary_t;
        skill_active_items.push(ContextItemDetail {
            name: sk.name.clone(),
            tokens: summary_t,
            detail: Some(sk.source.clone()),
        });
        let full_t = std::fs::metadata(&sk.file_path)
            .map(|m| m.len().div_ceil(4))
            .unwrap_or(summary_t);
        skill_def_raw += full_t;
        skill_def_items.push(ContextItemDetail {
            name: sk.name.clone(),
            tokens: full_t,
            detail: Some(sk.file_path.to_string_lossy().replace('\\', "/")),
        });
    }

    let mut mcp_instr_items = Vec::new();
    let mut mcp_instr_raw = 0u64;
    for (srv, instr) in mcp_instructions {
        let t = estimate_text_tokens(instr);
        mcp_instr_raw += t;
        mcp_instr_items.push(ContextItemDetail {
            name: srv.clone(),
            tokens: t,
            detail: None,
        });
    }

    let mut agent_items = Vec::new();
    let mut agent_raw = 0u64;
    for ag in custom_agents {
        let t = estimate_text_tokens(&format!("{} {}", ag.name, ag.description)) + 8;
        agent_raw += t;
        agent_items.push(ContextItemDetail {
            name: ag.name.clone(),
            tokens: t,
            detail: Some(ag.source.clone()),
        });
    }

    let mut sys_tools_items = Vec::new();
    let mut sys_tools_raw = 0u64;
    let mut mcp_tools_items = Vec::new();
    let mut mcp_tools_raw = 0u64;
    for (origin, name, schema) in registry.active_tool_schemas() {
        let t = estimate_json_tokens(&schema);
        match origin {
            ToolOrigin::System => {
                sys_tools_raw += t;
                sys_tools_items.push(ContextItemDetail {
                    name,
                    tokens: t,
                    detail: None,
                });
            }
            ToolOrigin::Mcp { server } => {
                mcp_tools_raw += t;
                mcp_tools_items.push(ContextItemDetail {
                    name,
                    tokens: t,
                    detail: Some(server),
                });
            }
        }
    }

    let mut sys_def_items = Vec::new();
    let mut sys_def_raw = 0u64;
    let mut mcp_def_items = Vec::new();
    let mut mcp_def_raw = 0u64;
    for (origin, name, schema) in registry.deferred_tool_schemas() {
        let t = estimate_json_tokens(&schema);
        match origin {
            ToolOrigin::System => {
                sys_def_raw += t;
                sys_def_items.push(ContextItemDetail {
                    name,
                    tokens: t,
                    detail: None,
                });
            }
            ToolOrigin::Mcp { server } => {
                mcp_def_raw += t;
                mcp_def_items.push(ContextItemDetail {
                    name,
                    tokens: t,
                    detail: Some(server),
                });
            }
        }
    }

    let msgs_slice = if messages.len() > 1 {
        &messages[1..]
    } else {
        &[]
    };
    let messages_raw = estimate_context_tokens(msgs_slice);

    let (calibrated, scale, raw_delta) = match last_reported_input_tokens {
        Some(reported) if last_estimated_at_report > 0 && reported >= 50 => {
            let ratio = (reported as f64 / last_estimated_at_report as f64).clamp(0.5, 2.5);
            let raw_total_now = raw_active_token_estimate(system_sections, registry, messages);
            let delta = raw_total_now.saturating_sub(last_estimated_at_report);
            (true, ratio, delta)
        }
        _ => (false, 1.0, 0),
    };

    let scale_val = |raw: u64| -> u64 { ((raw as f64) * scale).round() as u64 };
    let added_since_update = scale_val(raw_delta);
    let sys_prompt_tok = scale_val(sys_prompt_raw);
    let sys_tools_tok = scale_val(sys_tools_raw);
    let mcp_tools_tok = scale_val(mcp_tools_raw);
    let mem_tok = scale_val(mem_raw);
    let skill_tok = scale_val(skill_active_raw);
    let mcp_instr_tok = scale_val(mcp_instr_raw);
    let agent_tok = scale_val(agent_raw);
    let total_msgs_scaled = scale_val(messages_raw);
    let msgs_tok = total_msgs_scaled.saturating_sub(added_since_update);

    let used_tokens = sys_prompt_tok
        + sys_tools_tok
        + mcp_tools_tok
        + mem_tok
        + skill_tok
        + mcp_instr_tok
        + agent_tok
        + msgs_tok
        + added_since_update;
    let free_tokens = cw
        .saturating_sub(used_tokens)
        .saturating_sub(autocompact_buffer);

    let auto_compact_mode = if !auto_compaction {
        "off".to_owned()
    } else if custom_threshold.is_some() {
        "custom".to_owned()
    } else {
        "auto".to_owned()
    };

    ContextBreakdown {
        context_window: cw,
        used_tokens,
        used_percent: pct(used_tokens),
        free_tokens,
        free_percent: pct(free_tokens),
        autocompact_buffer,
        autocompact_buffer_percent: pct(autocompact_buffer),
        auto_compaction,
        auto_compact_at,
        auto_compact_mode,
        calibrated,
        added_since_update,
        system_prompt: ContextCategoryBreakdown {
            tokens: sys_prompt_tok,
            percent: pct(sys_prompt_tok),
            count: sys_prompt_items.len(),
            items: sys_prompt_items,
        },
        system_tools: ContextCategoryBreakdown {
            tokens: sys_tools_tok,
            percent: pct(sys_tools_tok),
            count: sys_tools_items.len(),
            items: sys_tools_items,
        },
        mcp_tools: ContextCategoryBreakdown {
            tokens: mcp_tools_tok,
            percent: pct(mcp_tools_tok),
            count: mcp_tools_items.len(),
            items: mcp_tools_items,
        },
        memory_files: ContextCategoryBreakdown {
            tokens: mem_tok,
            percent: pct(mem_tok),
            count: mem_items.len(),
            items: mem_items,
        },
        skills: ContextCategoryBreakdown {
            tokens: skill_tok,
            percent: pct(skill_tok),
            count: skill_active_items.len(),
            items: skill_active_items,
        },
        mcp_instructions: ContextCategoryBreakdown {
            tokens: mcp_instr_tok,
            percent: pct(mcp_instr_tok),
            count: mcp_instr_items.len(),
            items: mcp_instr_items,
        },
        custom_agents: ContextCategoryBreakdown {
            tokens: agent_tok,
            percent: pct(agent_tok),
            count: agent_items.len(),
            items: agent_items,
        },
        messages: ContextCategoryBreakdown {
            tokens: msgs_tok,
            percent: pct(msgs_tok),
            count: msgs_slice.len(),
            items: Vec::new(),
        },
        mcp_tools_deferred: ContextCategoryBreakdown {
            tokens: mcp_def_raw,
            percent: pct(mcp_def_raw),
            count: mcp_def_items.len(),
            items: mcp_def_items,
        },
        system_tools_deferred: ContextCategoryBreakdown {
            tokens: sys_def_raw,
            percent: pct(sys_def_raw),
            count: sys_def_items.len(),
            items: sys_def_items,
        },
        skills_deferred: ContextCategoryBreakdown {
            tokens: skill_def_raw,
            percent: pct(skill_def_raw),
            count: skill_def_items.len(),
            items: skill_def_items,
        },
    }
}

/// Conservative text token estimator for ACHL profiles (handles multibyte UTF-8 such as Vietnamese).
pub fn estimate_achl_text_tokens(text: &str, budget: &crate::achl::ContextBudgetConfig) -> u64 {
    let mut ascii_bytes = 0u64;
    let mut non_ascii_chars = 0u64;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii_bytes = ascii_bytes.saturating_add(1);
        } else {
            non_ascii_chars = non_ascii_chars.saturating_add(1);
        }
    }
    let denom = budget.ascii_chars_per_token.max(1);
    ascii_bytes
        .div_ceil(denom)
        .saturating_add(non_ascii_chars.saturating_mul(budget.non_ascii_tokens_per_char.max(1)))
}

pub fn estimate_achl_request_tokens(
    messages: &[Message],
    tools: &[Value],
    budget: &crate::achl::ContextBudgetConfig,
) -> u64 {
    let mut total = 0u64;
    for msg in messages {
        total = total.saturating_add(budget.per_message_overhead);
        let text = match msg {
            Message::System { content, metadata } => {
                crate::provider::render_system_message_text(content, metadata)
            }
            other => serde_json::to_string(other).unwrap_or_default(),
        };
        total = total.saturating_add(estimate_achl_text_tokens(&text, budget));
    }
    for tool in tools {
        total = total.saturating_add(budget.per_tool_overhead);
        let serialized = serde_json::to_string(tool).unwrap_or_default();
        total = total.saturating_add(estimate_achl_text_tokens(&serialized, budget));
    }
    total
}

#[derive(Clone, Debug, Default)]
pub struct FitReport {
    pub estimated_tokens: u64,
    pub input_budget: u64,
    pub dropped_lesson: bool,
    pub dropped_examples: bool,
    pub dropped_unused_tools: usize,
    pub compressed_observations: usize,
}

fn strip_xml_section(text: &str, tag: &str) -> (String, bool) {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let Some(start) = text.find(&open) else {
        return (text.to_owned(), false);
    };
    let Some(rel_end) = text[start..].find(&close) else {
        return (text.to_owned(), false);
    };
    let end = start + rel_end + close.len();
    let mut out = String::with_capacity(text.len());
    out.push_str(text[..start].trim_end());
    let tail = text[end..].trim_start();
    if !out.is_empty() && !tail.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str(tail);
    (out, true)
}

fn remove_system_section(msg: &mut Message, tag: &str) -> bool {
    let Message::System { content, metadata } = msg else {
        return false;
    };
    let mut removed_any = false;
    if let UserContent::Text(text) = content {
        let (next, removed) = strip_xml_section(text, tag);
        if removed {
            *text = next;
            removed_any = true;
        }
    }
    if let Some(sections) = metadata.get_mut("sections") {
        match sections {
            Value::Array(items) => {
                let before = items.len();
                items.retain(|item| item.get(0).and_then(Value::as_str) != Some(tag));
                if items.len() < before {
                    removed_any = true;
                }
            }
            Value::Object(map) => {
                if map.remove(tag).is_some() {
                    removed_any = true;
                }
            }
            _ => {}
        }
    }
    removed_any
}

fn achl_effective_budget(
    launch: &crate::achl::VerifiedLaunch,
    fallback_cw: u64,
) -> crate::achl::ContextBudgetConfig {
    launch.context_budget().cloned().unwrap_or_else(|| {
        let cw = launch.route().map_or(fallback_cw, |r| r.context_window);
        let response_reserve = launch.route().map_or(512u64, |r| u64::from(r.max_tokens));
        request_budget(cw, response_reserve)
    })
}

fn request_budget(cw: u64, response_reserve: u64) -> crate::achl::ContextBudgetConfig {
    let remaining = cw.saturating_sub(response_reserve);
    let observation_reserve = response_reserve.min(remaining / 3);
    let safety_reserve = (cw / 10)
        .max(16)
        .min(remaining.saturating_sub(observation_reserve) / 2);
    crate::achl::ContextBudgetConfig {
        context_window: cw,
        response_reserve,
        observation_reserve,
        safety_reserve,
        ascii_chars_per_token: 4,
        non_ascii_tokens_per_char: 2,
        per_message_overhead: 6,
        per_tool_overhead: 16,
    }
}

/// Progressively fit an ACHL provider request inside the reserved input budget.
/// Never drops `host_guardrails`, `task_contract`, `workflow`, or `required_tools`.
pub fn fit_achl_request(
    messages: &mut Vec<Message>,
    tools: &mut Vec<Value>,
    budget: &crate::achl::ContextBudgetConfig,
    required_tools: &BTreeSet<String>,
) -> Result<FitReport, String> {
    let input_budget = budget
        .effective_input_budget()
        .map_err(|_| "capacity_exceeded: invalid reserved context budget".to_owned())?;
    let mut report = FitReport {
        input_budget,
        ..Default::default()
    };

    report.estimated_tokens = estimate_achl_request_tokens(messages, tools, budget);
    if report.estimated_tokens <= input_budget {
        return Ok(report);
    }

    // Step A: drop optional `<lesson>` section from both content and metadata["sections"].
    if let Some(first) = messages.first_mut()
        && remove_system_section(first, "lesson")
    {
        report.dropped_lesson = true;
        report.estimated_tokens = estimate_achl_request_tokens(messages, tools, budget);
        if report.estimated_tokens <= input_budget {
            return Ok(report);
        }
    }

    // Step B: drop optional `<examples>` section from both content and metadata["sections"].
    if let Some(first) = messages.first_mut()
        && remove_system_section(first, "examples")
    {
        report.dropped_examples = true;
        report.estimated_tokens = estimate_achl_request_tokens(messages, tools, budget);
        if report.estimated_tokens <= input_budget {
            return Ok(report);
        }
    }

    // Step C: drop optional/unused activated tool declarations (never required_tools).
    let before_tools = tools.len();
    tools.retain(|decl| {
        let name = decl["name"]
            .as_str()
            .or_else(|| decl["function"]["name"].as_str())
            .unwrap_or("");
        required_tools.contains(name)
    });
    if tools.len() < before_tools {
        report.dropped_unused_tools = before_tools - tools.len();
        report.estimated_tokens = estimate_achl_request_tokens(messages, tools, budget);
        if report.estimated_tokens <= input_budget {
            return Ok(report);
        }
    }

    // Step D: compress older tool observation messages (keeping latest message & system intact).
    let last_idx = messages.len().saturating_sub(1);
    for idx in 1..last_idx {
        let mut modified = false;
        if let Message::ToolResult {
            content,
            is_error: false,
            ..
        } = &mut messages[idx]
        {
            for block in content.iter_mut() {
                if let Block::Text { text, .. } = block
                    && text.chars().count() > 80
                {
                    // Keep the tool call and its arguments as the retrieval handle.
                    // Prioritize an explicit source or unresolved finding over boilerplate.
                    let evidence = text.lines().find(|l| {
                        ["Source:", "Page ", "Finding:", "ERROR:", "TODO:"]
                            .iter()
                            .any(|tag| l.trim_start().starts_with(tag))
                    });
                    let kept: String = evidence.unwrap_or(text).chars().take(48).collect();
                    *text = format!("{kept}... [observation truncated]");
                    report.compressed_observations += 1;
                    modified = true;
                }
            }
        }
        if modified {
            report.estimated_tokens = estimate_achl_request_tokens(messages, tools, budget);
            if report.estimated_tokens <= input_budget {
                return Ok(report);
            }
        }
    }

    Err(format!(
        "capacity_exceeded: request ({} est tokens) exceeds reserved input budget ({input_budget})",
        report.estimated_tokens
    ))
}

impl<P: ModelProvider + 'static> Agent for HarnessLoopHost<'_, P> {
    fn thinking_level(&self) -> &str {
        &self.config.thinking_level
    }

    fn declarations(&self) -> &[Value] {
        &self.declarations
    }

    async fn steering(&mut self) -> Result<Vec<Message>, String> {
        if self.config.achl.is_some() || self.repairing || self.repair_pending.is_some() {
            return Ok(vec![]);
        }
        Ok(self.queues.drain_steering(self.config.steering_mode))
    }

    async fn follow_up(&mut self) -> Result<Vec<Message>, String> {
        if self.config.achl.is_some() {
            // ACHL forbids independent Stop hook continuations; repair is bridge-owned.
            return Ok(Vec::new());
        }
        if let Some(reason) = self.repair_pending.take() {
            self.repairing = true;
            let instruction = if self.activity.draft.is_some() {
                "Use one write call to correct a declared text file you just created. Reuse existing evidence. Then provide the final answer."
            } else if self.adaptive.is_some_and(|p| {
                p.options.scope != crate::execution::Scope::Answer && p.options.candidates > 1
            }) {
                "Correct the answer. You may use declared private tools on existing evidence. Never modify the main workspace."
            } else {
                "Correct the final answer only using existing evidence. No tool calls."
            };
            return Ok(vec![make_user_message(&format!(
                "Local output check failed ({reason}). {instruction}"
            ))]);
        }
        if self.repairing {
            return Ok(vec![]);
        }
        let queued = self.queues.drain_follow_up(self.config.follow_up_mode);
        // D-73: the run would end here; a blocking `Stop` hook sends it back to the model.
        if !queued.is_empty()
            || self.stop_continuations >= MAX_STOP_CONTINUATIONS
            || self.cancel.is_cancelled()
            || !self.hooks.has(HookEvent::Stop)
        {
            return Ok(queued);
        }
        let extra = Fields::from_iter([(
            "stop_hook_active".to_owned(),
            Value::Bool(self.stop_continuations > 0),
        )]);
        let verdict = self
            .hooks
            .run(HookEvent::Stop, None, extra, &self.cancel)
            .await;
        Ok(match verdict.block {
            Some(reason) => {
                self.stop_continuations += 1;
                vec![make_user_message(&reason)]
            }
            None => Vec::new(),
        })
    }

    async fn prepare_next_turn(
        &mut self,
        context: &mut AgentContext,
    ) -> Result<Vec<Message>, String> {
        // D-12: deterministic summarizer (no model call in the loop). `messages_out`
        // keeps the full run output; the harness re-compacts its history after the run.
        // ACHL mode uses `fit_achl_request` exclusively instead of naive byte-based compaction.
        if self.config.achl.is_none() {
            let decl_tokens = serde_json::to_string(&self.declarations)
                .map_or(0, |s| s.len() as u64)
                .div_ceil(4);
            if let Some(at) = self.compact_at {
                let tokens = decl_tokens + estimate_context_tokens(&context.messages);
                if self.force_compact || tokens >= at.max(self.rearm_at) {
                    self.force_compact = false;
                    let plan = self.registry.plan_snapshot();
                    let res = compact_messages(
                        &mut context.messages,
                        &plan,
                        self.keep_recent_tokens,
                        None,
                    );
                    if res.compacted {
                        self.compacted_mid_run = true;
                    }
                    // Ineffective firing: wait for growth instead of firing every turn or never again.
                    self.rearm_at = if !res.compacted || decl_tokens + res.after_tokens >= at {
                        tokens + self.keep_recent_tokens / 4
                    } else {
                        0
                    };
                }
            }
        }
        Ok(vec![])
    }

    async fn stream(
        &mut self,
        messages: Vec<Message>,
    ) -> Result<EventStream<Value, Message>, String> {
        if self.cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        // Pick up MCP `tools/list_changed` between turns, and always sync in ACHL mode so
        // tools dropped during a strict pre-dispatch refresh vanish from declarations immediately.
        if let Some(mcp) = self.mcp_manager {
            let refreshed = mcp.refresh_changed_tools(&self.cancel).await;
            if refreshed || self.config.achl.is_some() {
                self.registry.sync_mcp_tools();
                self.declarations = self.registry.declarations();
            }
        }
        if self.config.achl.is_some() {
            self.registry
                .check_achl_required_capabilities()
                .map_err(str::to_owned)?;
        }
        if self.cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        let mut req = ProviderRequest {
            model: self.config.model.id.clone(),
            messages,
            tools: self.declarations.clone(),
            thinking_level: self.config.thinking_level.clone(),
        };
        if let Some(plan) = self.adaptive {
            if plan
                .required
                .iter()
                .any(|name| !self.registry.has_tool(name))
            {
                return Err("unsupported_capability: required adaptive tool unavailable".into());
            }
            plan.apply(&mut req.messages, self.repairing, self.activity.read_value)?;
            if plan.options.documents {
                let hooked = install_capped_hook(self.provider, &self.shared_budget, "document");
                let mut aux = crate::adaptive::semantic::Auxiliary {
                    options: &plan.options,
                    provider: self.provider,
                    model: &self.config.model.id,
                    window: self.config.context_window,
                    usage: self.usage,
                    cancel: &self.cancel,
                };
                let classified = self
                    .activity
                    .review
                    .classify(&mut aux, &mut self.activity.semantic)
                    .await
                    .map_err(|code| format!("incomplete: {code}"));
                if hooked {
                    self.provider.set_attempt_reserve_hook(None);
                }
                classified?;
                if let Some(hint) = self.activity.review.role_hint() {
                    req.messages.push(make_user_message(&hint));
                }
            }
            if self.repairing {
                req.tools.retain(|t| {
                    self.activity.draft.is_some()
                        && !self.activity.attempted
                        && (t["name"] == "write" || t["function"]["name"] == "write")
                });
            }
        }
        if let Some(plan) = self.adaptive {
            self.activity
                .semantic
                .check_cost(&plan.options, true)
                .map_err(|code| format!("incomplete: {code}"))?;
        }
        let default_budget = self
            .config
            .achl
            .as_ref()
            .map(|launch| achl_effective_budget(launch, self.config.context_window))
            .or_else(|| {
                self.adaptive.map(|plan| {
                    let cw = self.config.context_window;
                    let response = self
                        .provider
                        .active_model()
                        .and_then(|m| m.max_tokens)
                        .map(u64::from)
                        .unwrap_or((cw / 4).min(4096));
                    let profile = &plan.profile;
                    let mut budget =
                        request_budget(cw, response.max(profile.response_reserve.unwrap_or(0)));
                    if let Some(n) = profile.observation_reserve {
                        budget.observation_reserve = n;
                    }
                    if let Some(n) = profile.ascii_chars_per_token {
                        budget.ascii_chars_per_token = n;
                    }
                    if let Some(n) = profile.non_ascii_tokens_per_char {
                        budget.non_ascii_tokens_per_char = n;
                    }
                    budget
                })
            });
        let mut required = BTreeSet::new();
        if let Some(budget) = default_budget.as_ref() {
            if let Some(launch) = &self.config.achl {
                required.extend(launch.active_tools().iter().cloned());
                if !launch.deferred_tools().is_empty() {
                    required.insert("tool_search".into());
                }
            } else {
                // Standalone selection already deferred optional schemas. Keep discovered tools usable.
                required.extend(self.registry.selected_names());
            }
            let fit = fit_achl_request(&mut req.messages, &mut req.tools, budget, &required)?;
            self.activity.compressed += fit.compressed_observations;
        }
        if let Some(b) = self.achl_budget.as_mut() {
            b.reserve_request(&self.cancel, false)?;
        }
        if let Some(plan) = self.adaptive
            && self.repairing
            && plan.options.candidates > 1
            && ((self.activity.draft.is_none() && req.tools.is_empty())
                || (self.activity.draft.is_some()
                    && !self.activity.attempted
                    && plan.options.scope == crate::execution::Scope::Isolated
                    && !req.tools.is_empty()))
            && let Some(budget) = default_budget.as_ref()
        {
            let hooked = install_capped_hook(self.provider, &self.shared_budget, "candidate");
            let selected = crate::adaptive::refinement::select(
                self.registry.workspace().root(),
                self.registry.has_tool("calculator"),
                plan,
                &mut self.activity,
                self.provider,
                req,
                self.usage,
                &self.cancel,
                budget,
            )
            .await;
            if hooked {
                self.provider.set_attempt_reserve_hook(None);
            }
            return selected;
        }
        let attempt_id = self.shared_budget.next_attempt_id("parent");
        let upper = self
            .shared_budget
            .is_capped()
            .then(|| {
                estimate_request_upper_micros(
                    provider_model_spec(&*self.provider, &req.model).as_ref(),
                    &req,
                )
            })
            .flatten();
        self.shared_budget
            .reserve_attempt(&attempt_id, upper)
            .map_err(|code| format!("incomplete: {code}"))?;
        let hooked = install_retry_hook(
            self.provider,
            &self.shared_budget,
            &attempt_id,
            upper,
        );
        self.activity.requests += 1;
        let first_res = self.provider.stream(req.clone(), self.cancel.clone()).await;
        if hooked {
            self.provider.set_attempt_reserve_hook(None);
        }
        let err = match first_res {
            Err(e)
                if (self.compact_at.is_some() || self.config.achl.is_some())
                    && !self.overflow_retried
                    && is_context_overflow(&e) =>
            {
                self.shared_budget.retain_uncertain(&attempt_id);
                e
            }
            Err(e) if self.config.achl.is_some() && is_context_overflow(&e) => {
                self.shared_budget.retain_uncertain(&attempt_id);
                return Err(format!("capacity_exceeded: {e}"));
            }
            Err(e) => {
                self.shared_budget.retain_uncertain(&attempt_id);
                return Err(e);
            }
            Ok(stream) => {
                self.active_attempt_id = Some(attempt_id);
                return Ok(stream);
            }
        };
        // D-24: an overflow rejected before the body started â€” compact the outgoing messages
        // (cuts never sit on a tool result, so call/result pairs stay together), resend once, and
        // have `prepare_next_turn` compact the loop's own context the same way.
        let before_overflow_tokens = default_budget
            .as_ref()
            .map(|b| estimate_achl_request_tokens(&req.messages, &req.tools, b));
        let plan = self.registry.plan_snapshot();
        let compacted =
            compact_messages(&mut req.messages, &plan, self.keep_recent_tokens, None).compacted;
        if let Some(budget) = default_budget.as_ref() {
            let fit = fit_achl_request(&mut req.messages, &mut req.tools, budget, &required)?;
            self.activity.compressed += fit.compressed_observations;
            let after_tokens = estimate_achl_request_tokens(&req.messages, &req.tools, budget);
            if let Some(before) = before_overflow_tokens
                && after_tokens >= before
                && !compacted
            {
                return Err(format!("capacity_exceeded: {err}"));
            }
        } else if !compacted {
            return Err(err);
        }
        if let Some(b) = self.achl_budget.as_mut() {
            b.reserve_request(&self.cancel, true)?;
        }
        let overflow_attempt_id = self.shared_budget.next_attempt_id("parent-overflow");
        let overflow_upper = self
            .shared_budget
            .is_capped()
            .then(|| {
                estimate_request_upper_micros(
                    provider_model_spec(&*self.provider, &req.model).as_ref(),
                    &req,
                )
            })
            .flatten();
        self.shared_budget
            .reserve_attempt(&overflow_attempt_id, overflow_upper)
            .map_err(|code| format!("incomplete: {code}"))?;
        let overflow_hooked = install_retry_hook(
            self.provider,
            &self.shared_budget,
            &overflow_attempt_id,
            overflow_upper,
        );
        self.activity.requests += 1;
        self.overflow_retried = true;
        self.force_compact = true;
        if compacted {
            self.compacted_mid_run = true;
        }
        let retry_res = self.provider.stream(req, self.cancel.clone()).await;
        if overflow_hooked {
            self.provider.set_attempt_reserve_hook(None);
        }
        match retry_res {
            Err(e) if self.config.achl.is_some() && is_context_overflow(&e) => {
                self.shared_budget.retain_uncertain(&overflow_attempt_id);
                Err(format!("capacity_exceeded: {e}"))
            }
            Err(e) => {
                self.shared_budget.retain_uncertain(&overflow_attempt_id);
                Err(e)
            }
            Ok(stream) => {
                self.active_attempt_id = Some(overflow_attempt_id);
                Ok(stream)
            }
        }
    }

    async fn finish_turn(
        &mut self,
        _context: &AgentContext,
        _assistant: &Message,
        tools: &[Message],
    ) -> Result<Decision, String> {
        if self.cancel.is_cancelled() || self.achl_terminate_triggered {
            return Ok(Decision::End);
        }
        if let Some(plan) = self.adaptive {
            let Message::Assistant {
                content,
                stop_reason,
                ..
            } = _assistant
            else {
                return Err("missing assistant response".into());
            };
            if adaptive_failure_streak(
                &_context.messages,
                self.registry,
                self.base_messages.len(),
                self.compacted_mid_run,
            ) >= 2
            {
                self.emit(plan.progress("repeated_failure"))?;
                return Err("incomplete: repeated failed action".into());
            }
            if self.repairing
                && !tools.is_empty()
                && (self.activity.draft.is_none()
                    || tools.len() != 1
                    || !matches!(&tools[0],Message::ToolResult{is_error:false,tool_name,..} if tool_name=="write"))
            {
                return Err("incomplete: unexpected tool during repair".into());
            }
            if *stop_reason == StopReason::Length {
                return Err("incomplete: response truncated".into());
            }
            if tools.is_empty() && *stop_reason == StopReason::Stop {
                if self.activity.milestone != plan.milestones.len() {
                    self.emit(plan.progress("incomplete"))?;
                    return Err("incomplete: missing workflow milestone".into());
                }
                self.emit(plan.progress("checking"))?;
                let root = self.registry.workspace().root();
                let draft = plan.snapshot(root).inspect_err(|_| {
                    if let Some(tx) = &self.events_tx {
                        let _ = tx.send(plan.progress("incomplete"));
                    }
                })?;
                self.activity.checks += 1;
                let exhausted = plan.options.repairs == 0
                    || self
                        .config
                        .max_turns
                        .is_some_and(|limit| self.turn_count_this_run + 1 >= limit);
                if let Err(err) = plan.verify(root, &draft) {
                    self.activity.evidence_verified = Some(false);
                    let can_repair = plan.repair
                        && plan.options.repairs > 0
                        && !self.repairing
                        && err != "source_changed"
                        && !self
                            .config
                            .max_turns
                            .is_some_and(|limit| self.turn_count_this_run + 3 > limit)
                        && draft.iter().any(|(name, bytes)| {
                            std::str::from_utf8(bytes).is_ok()
                                && self.activity.written.get(name)
                                    == Some(&crate::achl::sha256_hex(bytes))
                        });
                    if !can_repair {
                        self.emit(plan.progress("incomplete"))?;
                        return Err(format!("incomplete: {err}"));
                    }
                    self.activity.draft = Some(draft);
                    self.repair_pending = Some(err);
                    self.emit(plan.progress("artifact_repair"))?;
                    return Ok(Decision::Default);
                }
                if let Err(err) = self.activity.check_source(plan) {
                    self.activity.evidence_verified = Some(false);
                    self.emit(plan.progress("incomplete"))?;
                    return Err(err);
                }
                let failure = plan.check(content, self.activity.read_value).err();
                self.activity.record_validation(plan, failure);
                let failure = failure.map(|error| error.reason());
                if failure.is_none() && plan.checks_response() {
                    self.emit(plan.progress("semantic_check"))?;
                    let hooked =
                        install_capped_hook(self.provider, &self.shared_budget, "verification");
                    let mut aux = crate::adaptive::semantic::Auxiliary {
                        options: &plan.options,
                        provider: self.provider,
                        model: &self.config.model.id,
                        window: self.config.context_window,
                        usage: self.usage,
                        cancel: &self.cancel,
                    };
                    let stats = &mut self.activity.semantic;
                    let limit = plan.options.verification_calls;
                    let receipts = self.activity.review.receipts_snapshot();
                    let review = self
                        .activity
                        .review
                        .verify_with_receipts(
                            &mut aux,
                            stats,
                            self.registry.workspace(),
                            content,
                            &draft,
                            &self.activity.written,
                            &receipts,
                        )
                        .await;
                    if hooked {
                        self.provider.set_attempt_reserve_hook(None);
                    }
                    stats.semantic_verified = if plan.verify_semantics || review.is_err() {
                        Some(review.is_ok())
                    } else {
                        None
                    };
                    if let Err(problem) = review {
                        stats.code(problem.code);
                        if !self.repairing
                            && !exhausted
                            && problem.repairable()
                            && (!plan.verify_semantics
                                || stats
                                    .verification_calls
                                    .saturating_add(1 + u8::from(plan.options.adversary.is_some()))
                                    <= limit)
                            && (problem.artifact.is_none()
                                || (plan.repair
                                    && self
                                        .config
                                        .max_turns
                                        .is_none_or(|cap| self.turn_count_this_run + 3 <= cap)))
                        {
                            let mut hint = problem.hint();
                            let stage = if let Some(name) = problem.artifact {
                                hint.push_str(&format!(" Correct only {name}."));
                                self.activity.repair_target = Some(name);
                                self.activity.draft = Some(draft);
                                "artifact_repair"
                            } else {
                                "repair"
                            };
                            self.repair_pending = Some(hint);
                            self.emit(plan.progress(stage))?;
                            return Ok(Decision::Default);
                        }
                        self.emit(plan.progress("incomplete"))?;
                        return Err(format!("incomplete: {}", problem.code));
                    }
                }
                let stage = match failure {
                    None => "response_format_passed",
                    Some(_) if self.repairing || exhausted => "incomplete",
                    Some(_) => "repair",
                };
                self.emit(plan.progress(stage))?;
                if let Some(reason) = failure
                    && (self.repairing || exhausted)
                {
                    return Err(format!("incomplete: {reason}"));
                }
                self.repair_pending = failure.map(|reason| match self.activity.read_value.or(plan.verified_integer) {
                    Some(value) => format!(
                        "{reason}. Local checked evaluation of the read function returned {value}"
                    ),
                    None => reason.to_owned(),
                });
            }
        }
        if let Some(limit) = self.config.max_turns
            && self.turn_count_this_run + 1 >= limit
        {
            // Tool results pending means the model wanted another turn: the cap cut the run.
            // A natural end (no tool calls) on the same turn number is not a cap stop.
            self.max_turns_hit = !tools.is_empty();
            return Ok(Decision::End);
        }
        Ok(Decision::Default)
    }
}

fn canonical_json_value(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
            keys.sort_unstable();
            let mut out = String::from("{");
            for (i, key) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap_or_default());
                out.push(':');
                out.push_str(&canonical_json_value(&map[*key]));
            }
            out.push('}');
            out
        }
        Value::Array(items) => {
            let mut out = String::from("[");
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&canonical_json_value(item));
            }
            out.push(']');
            out
        }
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn tool_error_class(content: &[Block]) -> String {
    let text = content
        .iter()
        .find_map(|b| match b {
            Block::Text { text, .. } if !text.trim().is_empty() => Some(text.trim()),
            _ => None,
        })
        .unwrap_or("unknown_error");
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("an identical call failed") {
        "identical_call_blocked".to_owned()
    } else if lower.contains("not found")
        || lower.contains("no such file")
        || lower.contains("os error 2")
    {
        "not_found".to_owned()
    } else if lower.contains("permission denied") || lower.contains("policy_denied") {
        "permission_denied".to_owned()
    } else if lower.contains("timed out") || lower.contains("timeout") {
        "timeout".to_owned()
    } else if lower.contains("operation aborted") {
        "aborted".to_owned()
    } else {
        let first_line = lower.lines().next().unwrap_or("unknown_error").trim();
        first_line.chars().take(80).collect()
    }
}

fn adaptive_failure_streak(
    messages: &[Message],
    registry: &ToolRegistry,
    base_len: usize,
    compacted_mid_run: bool,
) -> usize {
    let start = if compacted_mid_run {
        0
    } else {
        base_len.min(messages.len())
    };
    let mut calls: BTreeMap<&str, (String, String)> = BTreeMap::new();
    let mut prev_sig: Option<String> = None;
    let mut streak = 0usize;
    let mut max_streak = 0usize;
    for msg in &messages[start..] {
        match msg {
            Message::Assistant { content, .. } => {
                for block in content {
                    if let Block::ToolCall(tc) = block {
                        let canonical_tool = registry
                            .canonical_name(&tc.name)
                            .unwrap_or_else(|| tc.name.clone());
                        let normalized_args =
                            canonical_json_value(&Value::Object(tc.arguments.clone()));
                        calls.insert(tc.id.as_str(), (canonical_tool, normalized_args));
                    }
                }
            }
            Message::ToolResult {
                tool_call_id,
                tool_name,
                content,
                is_error,
                ..
            } => {
                if !is_error {
                    streak = crate::agent::turn::failure_streak(
                        prev_sig.as_deref().map(|s| (s, streak)),
                        None,
                    );
                    prev_sig = None;
                    continue;
                }
                let (canonical_tool, normalized_args) = calls
                    .get(tool_call_id.as_str())
                    .cloned()
                    .unwrap_or_else(|| {
                        let tool = registry
                            .canonical_name(tool_name)
                            .unwrap_or_else(|| tool_name.clone());
                        (tool, "{}".to_owned())
                    });
                let err_class = tool_error_class(content);
                let sig = format!("{canonical_tool}|{normalized_args}|{err_class}");
                streak = crate::agent::turn::failure_streak(
                    prev_sig.as_deref().map(|s| (s, streak)),
                    Some(sig.as_str()),
                );
                prev_sig = Some(sig);
                max_streak = max_streak.max(streak);
            }
            _ => {}
        }
    }
    max_streak
}

fn drain_queue(queue: &mut VecDeque<String>, mode: QueueMode) -> Vec<Message> {
    match mode {
        QueueMode::All => queue.drain(..).map(|t| make_user_message(&t)).collect(),
        QueueMode::OneAtATime => queue
            .pop_front()
            .map(|t| make_user_message(&t))
            .into_iter()
            .collect(),
    }
}

/// Length of the longest prefix in which every assistant `ToolCall` has its
/// `ToolResult` inside the prefix (D-11).
pub fn complete_prefix_len(messages: &[Message]) -> usize {
    let mut pending = BTreeSet::new();
    let mut best = 0;
    for (i, m) in messages.iter().enumerate() {
        match m {
            Message::Assistant { content, .. } => {
                for b in content {
                    if let Block::ToolCall(tc) = b {
                        pending.insert(tc.id.as_str());
                    }
                }
            }
            Message::ToolResult { tool_call_id, .. } => {
                pending.remove(tool_call_id.as_str());
            }
            _ => {}
        }
        if pending.is_empty() {
            best = i + 1;
        }
    }
    best
}

fn make_user_message(text: &str) -> Message {
    let mut metadata = Fields::new();
    metadata.insert("timestamp".into(), now_unix_ms().into());
    Message::User {
        content: UserContent::Text(text.to_owned()),
        metadata,
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod subagent_budget_tests {
    use super::*;

    #[test]
    fn agent_file_cannot_exceed_the_run_cap() {
        assert_eq!(subagent_budget(None, Some(200)), 25);
        assert_eq!(subagent_budget(Some(40), Some(200)), 40);
        assert_eq!(subagent_budget(Some(1_000_000), Some(200)), 200);
        assert_eq!(subagent_budget(Some(1_000_000), None), DEFAULT_MAX_TURNS);
        assert_eq!(subagent_budget(None, Some(5)), 5);
    }
}
