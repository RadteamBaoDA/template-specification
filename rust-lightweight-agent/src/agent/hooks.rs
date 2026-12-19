//! Hooks, Claude Code compatible subset (D-73): commands run on `PreToolUse`, `PostToolUse`,
//! `UserPromptSubmit` and `Stop`, configured under `"hooks"` in `settings.json`.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use regex::Regex;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::agent::frontmatter::strip_bom;
use crate::agent::types::{Block, Fields};
use crate::tools::shell::{ShellSessionEnv, run_hook_command};

const DEFAULT_TIMEOUT_SECS: u64 = 60;
const MAX_TIMEOUT_SECS: u64 = 600;
/// Most times a `Stop` hook may send the run back to the model per prompt.
pub const MAX_STOP_CONTINUATIONS: usize = 3;
pub const PROJECT_IGNORED: &str = "project hooks ignored: workspace not explicitly trusted";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HookEvent {
    PreToolUse,
    PostToolUse,
    UserPromptSubmit,
    Stop,
}

impl HookEvent {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "PreToolUse" => Self::PreToolUse,
            "PostToolUse" => Self::PostToolUse,
            "UserPromptSubmit" => Self::UserPromptSubmit,
            "Stop" => Self::Stop,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::PreToolUse => "PreToolUse",
            Self::PostToolUse => "PostToolUse",
            Self::UserPromptSubmit => "UserPromptSubmit",
            Self::Stop => "Stop",
        }
    }
}

struct Entry {
    event: HookEvent,
    /// `None` = every tool.
    matcher: Option<Regex>,
    command: String,
    timeout: Duration,
    /// User-level hooks may pre-approve tool calls; project hooks may not.
    user: bool,
}

/// What the hooks of one event decided.
#[derive(Debug, Default)]
pub struct Verdict {
    /// A hook blocked (exit 2 or `decision: block`); the message for the model/client.
    pub block: Option<String>,
    /// A user-level `PreToolUse` hook answered `permissionDecision: allow`.
    pub allow: bool,
    /// `UserPromptSubmit`: context from stdout / `additionalContext`.
    pub context: String,
}

pub struct Hooks {
    entries: Vec<Entry>,
    cwd: PathBuf,
    shell_env: ShellSessionEnv,
    session_id: String,
    /// Non-blocking failures, drained into the harness diagnostics.
    warnings: Mutex<Vec<String>>,
}

/// Claude Code's name for one of our tools.
fn claude_code_name(name: &str) -> &str {
    match name {
        "bash" => "Bash",
        "read" => "Read",
        "edit" => "Edit",
        "write" => "Write",
        "grep" => "Grep",
        "find" => "Glob",
        "ls" => "LS",
        "web_fetch" => "WebFetch",
        "task" => "Task",
        other => other,
    }
}

impl Hooks {
    pub fn empty() -> Self {
        Self {
            entries: Vec::new(),
            cwd: PathBuf::new(),
            shell_env: ShellSessionEnv::default(),
            session_id: String::new(),
            warnings: Mutex::new(Vec::new()),
        }
    }

    /// Reads `<user_dir>/settings.json` and, only when `project_ok`, `<cwd>/.agent/settings.json`.
    /// Returns the hooks and load diagnostics.
    pub fn load(
        user_dir: Option<&Path>,
        cwd: &Path,
        project_ok: bool,
        shell_env: ShellSessionEnv,
        session_id: String,
    ) -> (Self, Vec<String>) {
        let mut entries = Vec::new();
        let mut diags = Vec::new();
        if let Some(dir) = user_dir {
            load_file(&dir.join("settings.json"), true, &mut entries, &mut diags);
        }
        let project = cwd.join(".agent").join("settings.json");
        if project_ok {
            load_file(&project, false, &mut entries, &mut diags);
        } else if file_has_hooks(&project) {
            diags.push(PROJECT_IGNORED.to_owned());
        }
        let hooks = Self {
            entries,
            cwd: cwd.to_path_buf(),
            shell_env,
            session_id,
            warnings: Mutex::new(Vec::new()),
        };
        (hooks, diags)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn has(&self, event: HookEvent) -> bool {
        self.entries.iter().any(|e| e.event == event)
    }

    /// Number of hook commands per event name.
    pub fn counts(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for e in &self.entries {
            *out.entry(e.event.name().to_owned()).or_insert(0) += 1;
        }
        out
    }

    pub fn take_warnings(&self) -> Vec<String> {
        std::mem::take(&mut *self.warnings.lock().unwrap())
    }

    fn warn(&self, message: String) {
        self.warnings.lock().unwrap().push(message);
    }

    /// Runs the hooks of `event` in config order (sequentially); stops at the first block.
    /// `tool` is the tool name for the tool events (matcher input). `extra` holds the
    /// event-specific stdin fields.
    pub async fn run(
        &self,
        event: HookEvent,
        tool: Option<&str>,
        extra: Fields,
        cancel: &CancellationToken,
    ) -> Verdict {
        let mut verdict = Verdict::default();
        let mut payload = Fields::new();
        payload.insert("session_id".into(), self.session_id.clone().into());
        payload.insert("cwd".into(), self.cwd.to_string_lossy().into_owned().into());
        payload.insert("hook_event_name".into(), event.name().into());
        if let Some(tool) = tool {
            payload.insert("tool_name".into(), tool.into());
        }
        payload.extend(extra);
        let stdin = Value::Object(payload).to_string();
        let project_dir = OsString::from(&self.cwd);
        let mut contexts: Vec<String> = Vec::new();
        for entry in self.entries.iter().filter(|e| e.event == event) {
            if let (Some(re), Some(tool)) = (&entry.matcher, tool)
                && !(re.is_match(tool) || re.is_match(claude_code_name(tool)))
            {
                continue;
            }
            if cancel.is_cancelled() {
                break;
            }
            let run = run_hook_command(
                &entry.command,
                &self.cwd,
                &self.shell_env,
                &[("AGENT_PROJECT_DIR", project_dir.as_os_str())],
                stdin.clone(),
                entry.timeout,
                cancel,
            )
            .await;
            let label = format!("{} hook `{}`", event.name(), entry.command);
            let run = match run {
                Ok(r) => r,
                Err(e) => {
                    self.warn(format!("{label} failed to start: {e}"));
                    continue;
                }
            };
            if run.cancelled {
                break;
            }
            if run.timed_out {
                self.warn(format!(
                    "{label} timed out after {} s and was killed",
                    entry.timeout.as_secs()
                ));
                continue;
            }
            match run.code {
                Some(0) => {
                    let out = run.stdout.trim();
                    match serde_json::from_str::<Value>(out) {
                        Ok(Value::Object(obj)) => {
                            let specific = &obj["hookSpecificOutput"];
                            let reason = |v: &Value| {
                                v["reason"]
                                    .as_str()
                                    .or(v["permissionDecisionReason"].as_str())
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or("Blocked by hook")
                                    .to_owned()
                            };
                            if obj.get("decision").and_then(Value::as_str) == Some("block") {
                                verdict.block = Some(reason(&Value::Object(obj.clone())));
                                break;
                            }
                            match specific["permissionDecision"].as_str() {
                                Some("deny") => {
                                    verdict.block = Some(reason(specific));
                                    break;
                                }
                                Some("allow") if entry.user => verdict.allow = true,
                                Some("allow") => self.warn(format!(
                                    "{label}: permissionDecision allow ignored (project hooks cannot approve tools)"
                                )),
                                _ => {}
                            }
                            if let Some(c) = specific["additionalContext"].as_str() {
                                contexts.push(c.to_owned());
                            }
                        }
                        _ if !out.is_empty() => contexts.push(out.to_owned()),
                        _ => {}
                    }
                }
                Some(2) => {
                    let err = run.stderr.trim();
                    verdict.block = Some(if err.is_empty() {
                        "Blocked by hook".to_owned()
                    } else {
                        err.to_owned()
                    });
                    break;
                }
                code => {
                    let err = run.stderr.trim();
                    self.warn(format!(
                        "{label} exited with {}{}",
                        code.map_or("a signal".to_owned(), |c| c.to_string()),
                        if err.is_empty() {
                            String::new()
                        } else {
                            format!(": {err}")
                        }
                    ));
                }
            }
        }
        verdict.context = contexts.join("\n");
        verdict
    }

    pub async fn pre_tool(&self, name: &str, args: &Fields, cancel: &CancellationToken) -> Verdict {
        let extra = Fields::from_iter([("tool_input".to_owned(), Value::Object(args.clone()))]);
        self.run(HookEvent::PreToolUse, Some(name), extra, cancel)
            .await
    }

    /// `Some(stderr)` when a hook asked for the message to be appended to the tool result.
    pub async fn post_tool(
        &self,
        name: &str,
        args: &Fields,
        content: &[Block],
        is_error: bool,
        cancel: &CancellationToken,
    ) -> Option<String> {
        if !self.has(HookEvent::PostToolUse) {
            return None;
        }
        let text = content
            .iter()
            .filter_map(|b| match b {
                Block::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        let extra = Fields::from_iter([
            ("tool_input".to_owned(), Value::Object(args.clone())),
            (
                "tool_response".to_owned(),
                json!({"content": text, "is_error": is_error}),
            ),
        ]);
        self.run(HookEvent::PostToolUse, Some(name), extra, cancel)
            .await
            .block
    }
}

fn file_has_hooks(path: &Path) -> bool {
    read_settings(path)
        .and_then(|v| v.get("hooks").cloned())
        .is_some_and(|h| h.as_object().is_some_and(|o| !o.is_empty()))
}

fn read_settings(path: &Path) -> Option<Value> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(strip_bom(&raw)).ok()
}

fn load_file(path: &Path, user: bool, entries: &mut Vec<Entry>, diags: &mut Vec<String>) {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return;
    };
    let shown = path.to_string_lossy().replace('\\', "/");
    let root: Value = match serde_json::from_str(strip_bom(&raw)) {
        Ok(v) => v,
        Err(e) => {
            diags.push(format!("hooks: {shown}: invalid JSON: {e}"));
            return;
        }
    };
    let Some(hooks) = root.get("hooks") else {
        return;
    };
    let Some(hooks) = hooks.as_object() else {
        diags.push(format!("hooks: {shown}: \"hooks\" must be an object"));
        return;
    };
    for (name, groups) in hooks {
        let Some(event) = HookEvent::parse(name) else {
            diags.push(format!("hooks: {shown}: unknown event {name} ignored"));
            continue;
        };
        let Some(groups) = groups.as_array() else {
            diags.push(format!("hooks: {shown}: {name} must be an array"));
            continue;
        };
        for group in groups {
            let matcher = match group.get("matcher").and_then(Value::as_str) {
                None | Some("" | "*") => None,
                Some(pat) => match Regex::new(&format!("^(?:{pat})$")) {
                    Ok(re) => Some(re),
                    Err(e) => {
                        diags.push(format!(
                            "hooks: {shown}: {name}: invalid matcher {pat:?} ({e}); entry ignored"
                        ));
                        continue;
                    }
                },
            };
            let list = group
                .get("hooks")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            for hook in list {
                let kind = hook
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("command");
                if kind != "command" {
                    diags.push(format!(
                        "hooks: {shown}: {name}: unsupported hook type {kind:?} ignored"
                    ));
                    continue;
                }
                let Some(command) = hook
                    .get("command")
                    .and_then(Value::as_str)
                    .filter(|c| !c.trim().is_empty())
                else {
                    diags.push(format!(
                        "hooks: {shown}: {name}: hook without command ignored"
                    ));
                    continue;
                };
                let secs = hook
                    .get("timeout")
                    .and_then(Value::as_u64)
                    .unwrap_or(DEFAULT_TIMEOUT_SECS)
                    .clamp(1, MAX_TIMEOUT_SECS);
                entries.push(Entry {
                    event,
                    matcher: matcher.clone(),
                    command: command.to_owned(),
                    timeout: Duration::from_secs(secs),
                    user,
                });
            }
        }
    }
}
