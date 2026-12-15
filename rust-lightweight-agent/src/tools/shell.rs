//! Sandboxed bash and PowerShell command execution tools
//! (MIT, see third_party/earendil/LICENSE).

use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::agent::text::{
    DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES, TruncationLimit, TruncationOptions, truncate_tail,
};
use crate::agent::types::{AgentToolResult, Block, Fields};
use crate::tools::path::{WorkspaceRoot, clean_path};

const MAX_TIMEOUT_SECONDS: f64 = 2_147_483.647;
const SHELL_COMMAND_ENV_VAR: &str = "AGENT_BASH_COMMAND";
const WINDOWS_ENV_COMMAND_RUNNER: &str = ": \"${AGENT_BASH_COMMAND?agent: the command was not passed in AGENT_BASH_COMMAND}\"; eval -- \"unset AGENT_BASH_COMMAND; $AGENT_BASH_COMMAND\"";
const UTF8_OUTPUT_PREFIX: &str =
    "try { [Console]::OutputEncoding=[System.Text.Encoding]::UTF8 } catch {}\n";
const WINDOWS_POWERSHELL_EXIT_SUFFIX: &str = "\n;\nif ($?) { exit 0 }\nif (($LASTEXITCODE -eq 0) -and (\"$($Error[0].FullyQualifiedErrorId)\" -like \"NativeCommandError*\")) { exit 0 }\nexit 1";
const POWERSHELL_ARGS: &[&str] = &[
    "-NoProfile",
    "-NonInteractive",
    "-ExecutionPolicy",
    "Bypass",
    "-Command",
];

static OUTPUT_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellKind {
    Bash,
    PowerShell,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShellSessionEnv {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub reasoning_level: Option<String>,
    pub output_dir: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShellInput {
    pub command: String,
    pub timeout: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommandTransport {
    Argv,
    Stdin,
    Env,
}

#[derive(Clone, Debug)]
struct ResolvedShell {
    program: PathBuf,
    args: Vec<String>,
    transport: CommandTransport,
}

pub fn validate_input(args: &Fields) -> Result<ShellInput, String> {
    let input: ShellInput = serde_json::from_value(Value::Object(args.clone()))
        .map_err(|err| format!("Invalid shell arguments: {err}"))?;
    if input.command.trim().is_empty() {
        return Err("command must not be empty".into());
    }
    let _ = resolve_timeout(input.timeout)?;
    Ok(input)
}

pub fn schema(kind: ShellKind) -> Value {
    let desc = match kind {
        ShellKind::Bash => "Bash command to execute",
        ShellKind::PowerShell => "PowerShell command to execute",
    };
    json!({
        "type": "object",
        "properties": {
            "command": { "type": "string", "description": desc },
            "timeout": { "type": "number", "description": "Timeout in seconds (optional, no default timeout)" }
        },
        "required": ["command"],
        "additionalProperties": false
    })
}

pub fn snippet(kind: ShellKind) -> &'static str {
    match kind {
        ShellKind::Bash => "Execute bash commands (ls, grep, find, etc.)",
        ShellKind::PowerShell => "Execute PowerShell commands",
    }
}

pub fn guidelines(_kind: ShellKind) -> Vec<String> {
    vec![
        "You can inspect AGENT_* environment variables for current model and session details."
            .into(),
    ]
}

pub fn description(kind: ShellKind) -> String {
    let shell_name = match kind {
        ShellKind::Bash => "bash",
        ShellKind::PowerShell => "PowerShell",
    };
    format!(
        "Execute a {shell_name} command in the current working directory. Returns stdout and stderr. Output is truncated to last {DEFAULT_MAX_LINES} lines or {}KB (whichever is hit first). If truncated, full output is saved to a temp file. Optionally provide a timeout in seconds.",
        DEFAULT_MAX_BYTES / 1024
    )
}

pub async fn execute(
    kind: ShellKind,
    workspace: &WorkspaceRoot,
    session_env: &ShellSessionEnv,
    args: &Fields,
    cancel: &CancellationToken,
) -> Result<AgentToolResult, String> {
    execute_with_progress(kind, workspace, session_env, args, cancel, None).await
}

pub async fn execute_with_progress(
    kind: ShellKind,
    workspace: &WorkspaceRoot,
    session_env: &ShellSessionEnv,
    args: &Fields,
    cancel: &CancellationToken,
    progress_tx: Option<mpsc::UnboundedSender<Value>>,
) -> Result<AgentToolResult, String> {
    let input = validate_input(args)?;
    let timeout_duration = resolve_timeout(input.timeout)?;
    let root = workspace.root().to_path_buf();
    if !root.is_dir() {
        let name = match kind {
            ShellKind::Bash => "bash",
            ShellKind::PowerShell => "PowerShell",
        };
        return Err(format!(
            "Working directory does not exist: {}\nCannot execute {name} commands.",
            root.display()
        ));
    }

    let resolved = match kind {
        ShellKind::Bash => resolve_bash_config()?,
        ShellKind::PowerShell => resolve_powershell_config()?,
    };

    let command = input.command;
    let timeout_secs_raw = input.timeout;
    let cancel_token = cancel.clone();
    let session_env_clone = session_env.clone();

    let (exit_code, combined, wall_time_seconds, abort_or_timeout) =
        tokio::task::spawn_blocking(move || {
            let started = Instant::now();
            let mut cmd = Command::new(&resolved.program);
            cmd.current_dir(&root)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                cmd.process_group(0);
            }

            // Clean AGENT_* vars then expose active session metadata
            cmd.env_remove("AGENT_SESSION_ID")
                .env_remove("AGENT_SESSION_FILE")
                .env_remove("AGENT_PROVIDER")
                .env_remove("AGENT_MODEL")
                .env_remove("AGENT_REASONING_LEVEL");
            if let Some(ref provider) = session_env_clone.provider {
                cmd.env("AGENT_PROVIDER", provider);
            }
            if let Some(ref model) = session_env_clone.model {
                cmd.env("AGENT_MODEL", model);
            }
            if let Some(ref level) = session_env_clone.reasoning_level {
                cmd.env("AGENT_REASONING_LEVEL", level);
            }

            let effective_command = match kind {
                ShellKind::Bash => command,
                ShellKind::PowerShell => {
                    if std::env::var_os("POWERSHELL_TELEMETRY_OPTOUT").is_none() {
                        cmd.env("POWERSHELL_TELEMETRY_OPTOUT", "1");
                    }
                    let is_win_ps = resolved
                        .program
                        .file_name()
                        .and_then(OsStr::to_str)
                        .is_some_and(|n| n.eq_ignore_ascii_case("powershell.exe"));
                    let suffix = if is_win_ps && !command.ends_with('`') {
                        WINDOWS_POWERSHELL_EXIT_SUFFIX
                    } else {
                        ""
                    };
                    format!("{UTF8_OUTPUT_PREFIX}{command}{suffix}")
                }
            };

            cmd.args(&resolved.args);
            match resolved.transport {
                CommandTransport::Argv => {
                    cmd.arg(&effective_command);
                    cmd.stdin(Stdio::null());
                }
                CommandTransport::Env => {
                    cmd.env(SHELL_COMMAND_ENV_VAR, &effective_command);
                    cmd.stdin(Stdio::null());
                }
                CommandTransport::Stdin => {
                    cmd.stdin(Stdio::piped());
                }
            }

            let mut child = cmd
                .spawn()
                .map_err(|err| format!("Failed to spawn shell: {err}"))?;
            let child_pid = child.id();

            if resolved.transport == CommandTransport::Stdin
                && let Some(mut stdin_pipe) = child.stdin.take()
            {
                let _ = stdin_pipe.write_all(effective_command.as_bytes());
            }

            let mut stdout_pipe = child.stdout.take();
            let mut stderr_pipe = child.stderr.take();
            let live_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
            let out_buf_ref = live_buf.clone();
            let out_handle = std::thread::spawn(move || {
                let mut chunk = [0u8; 4096];
                if let Some(ref mut r) = stdout_pipe {
                    loop {
                        match r.read(&mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                out_buf_ref.lock().unwrap().extend_from_slice(&chunk[..n]);
                            }
                        }
                    }
                }
            });
            let err_buf_ref = live_buf.clone();
            let err_handle = std::thread::spawn(move || {
                let mut chunk = [0u8; 4096];
                if let Some(ref mut r) = stderr_pipe {
                    loop {
                        match r.read(&mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                err_buf_ref.lock().unwrap().extend_from_slice(&chunk[..n]);
                            }
                        }
                    }
                }
            });

            let mut interrupted: Option<String> = None;
            let mut last_emitted_len = 0usize;
            let mut last_emit_at = Instant::now();
            let status = loop {
                if cancel_token.is_cancelled() {
                    kill_process_tree(child_pid);
                    let _ = child.kill();
                    let _ = child.wait();
                    interrupted = Some("Command aborted".to_owned());
                    break None;
                }
                if let Some(limit) = timeout_duration
                    && started.elapsed() >= limit
                {
                    kill_process_tree(child_pid);
                    let _ = child.kill();
                    let _ = child.wait();
                    let secs_label = timeout_secs_raw
                        .map(|v| format!("{v}"))
                        .unwrap_or_else(|| format!("{:.1}", limit.as_secs_f64()));
                    interrupted = Some(format!("Command timed out after {secs_label} seconds"));
                    break None;
                }
                if let Some(ref tx) = progress_tx
                    && last_emit_at.elapsed() >= Duration::from_millis(120)
                {
                    let snap = {
                        let guard = live_buf.lock().unwrap();
                        if guard.len() > last_emitted_len {
                            last_emitted_len = guard.len();
                            Some((
                                sanitize_binary_output(&String::from_utf8_lossy(&guard)),
                                guard.len(),
                            ))
                        } else {
                            None
                        }
                    };
                    if let Some((raw_snap, bytes)) = snap {
                        let tail = truncate_tail(
                            &raw_snap,
                            TruncationOptions {
                                max_lines: DEFAULT_MAX_LINES,
                                max_bytes: DEFAULT_MAX_BYTES,
                            },
                        );
                        let _ = tx.send(json!({
                            "content": [{"type": "text", "text": tail.content}],
                            "details": {"streaming": true, "bytes": bytes},
                        }));
                        last_emit_at = Instant::now();
                    }
                }
                match child.try_wait() {
                    Ok(Some(status)) => break Some(status),
                    Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                    Err(err) => return Err(format!("Shell wait error: {err}")),
                }
            };

            let _ = out_handle.join();
            let _ = err_handle.join();
            let combined = String::from_utf8_lossy(&live_buf.lock().unwrap()).into_owned();
            if let Some(ref tx) = progress_tx {
                let guard = live_buf.lock().unwrap();
                if guard.len() > last_emitted_len {
                    let clean = sanitize_binary_output(&String::from_utf8_lossy(&guard));
                    let tail = truncate_tail(
                        &clean,
                        TruncationOptions {
                            max_lines: DEFAULT_MAX_LINES,
                            max_bytes: DEFAULT_MAX_BYTES,
                        },
                    );
                    let _ = tx.send(json!({
                        "content": [{"type": "text", "text": tail.content}],
                        "details": {"streaming": false, "bytes": guard.len()},
                    }));
                }
            }
            let code = status.and_then(|s| s.code()).unwrap_or(1);
            let wall_time_seconds = (started.elapsed().as_secs_f64() * 10.0).round() / 10.0;
            Ok((
                code,
                sanitize_binary_output(&combined),
                wall_time_seconds,
                interrupted,
            ))
        })
        .await
        .map_err(|err| format!("Shell task failed: {err}"))??;

    let truncated = truncate_tail(
        &combined,
        TruncationOptions {
            max_lines: DEFAULT_MAX_LINES,
            max_bytes: DEFAULT_MAX_BYTES,
        },
    );

    let full_output_path = if truncated.truncated {
        save_full_output(kind, session_env.output_dir.as_deref(), &combined)?
    } else {
        None
    };

    let empty_default = if abort_or_timeout.is_some() {
        ""
    } else {
        "(no output)"
    };
    let mut text = if truncated.content.is_empty() {
        empty_default.to_owned()
    } else {
        truncated.content.clone()
    };

    if truncated.truncated {
        let start_line = truncated.total_lines.saturating_sub(truncated.output_lines) + 1;
        let end_line = truncated.total_lines;
        let path_note = match &full_output_path {
            Some(p) => format!("Full output: {}", p.to_string_lossy().replace('\\', "/")),
            None => "Could not save the full output".to_owned(),
        };
        let suffix = if truncated.last_line_partial {
            format!(
                "[Showing last {} of line {start_line}. {path_note}]",
                format_size(truncated.output_bytes)
            )
        } else if truncated.truncated_by == Some(TruncationLimit::Lines) {
            format!(
                "[Showing lines {start_line}-{end_line} of {}. {path_note}]",
                truncated.total_lines
            )
        } else {
            format!(
                "[Showing lines {start_line}-{end_line} of {} ({} limit). {path_note}]",
                truncated.total_lines,
                format_size(DEFAULT_MAX_BYTES)
            )
        };
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(&suffix);
    }

    if let Some(status_msg) = abort_or_timeout {
        return Err(append_status(&text, &status_msg));
    }

    if exit_code != 0 {
        return Err(append_status(
            &text,
            &format!("Command exited with code {exit_code}"),
        ));
    }

    let mut details = Map::new();
    details.insert("exitCode".into(), json!(exit_code));
    details.insert("truncated".into(), json!(truncated.truncated));
    details.insert("wallTimeSeconds".into(), json!(wall_time_seconds));
    if let Some(ref p) = full_output_path {
        details.insert(
            "fullOutputPath".into(),
            json!(p.to_string_lossy().replace('\\', "/")),
        );
    }

    Ok(AgentToolResult {
        content: vec![Block::Text {
            text,
            metadata: Fields::new(),
        }],
        details: Value::Object(details),
        terminate: None,
        metadata: Fields::new(),
    })
}

fn append_status(text: &str, status: &str) -> String {
    if text.is_empty() {
        status.to_owned()
    } else {
        format!("{text}\n\n{status}")
    }
}

fn resolve_timeout(timeout: Option<f64>) -> Result<Option<Duration>, String> {
    let Some(secs) = timeout else {
        return Ok(None);
    };
    if !secs.is_finite() || secs <= 0.0 {
        return Err("Invalid timeout: must be a finite number of seconds".into());
    }
    if secs > MAX_TIMEOUT_SECONDS {
        return Err(format!(
            "Invalid timeout: maximum is {MAX_TIMEOUT_SECONDS} seconds"
        ));
    }
    Ok(Some(Duration::from_secs_f64(secs)))
}

fn save_full_output(
    kind: ShellKind,
    output_dir: Option<&Path>,
    content: &str,
) -> Result<Option<PathBuf>, String> {
    let dir = output_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(std::env::temp_dir);
    if fs::create_dir_all(&dir).is_err() {
        return Ok(None);
    }
    let prefix = match kind {
        ShellKind::Bash => "agent-bash",
        ShellKind::PowerShell => "agent-powershell",
    };
    let seq = OUTPUT_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = clean_path(dir.join(format!("{prefix}-{}-{seq}.log", std::process::id())));
    match fs::write(&path, content.as_bytes()) {
        Ok(()) => Ok(Some(path)),
        Err(_) => Ok(None),
    }
}

fn sanitize_binary_output(input: &str) -> String {
    input
        .chars()
        .filter(|&c| {
            let code = c as u32;
            !((code <= 0x08)
                || code == 0x0B
                || code == 0x0C
                || (0x0E..=0x1F).contains(&code)
                || (0xFFF9..=0xFFFB).contains(&code))
        })
        .collect()
}

fn format_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes}B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1}KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1}MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn bash_config_for_path(shell: PathBuf) -> ResolvedShell {
    if is_legacy_wsl_bash_path(&shell) {
        return ResolvedShell {
            program: shell,
            args: vec!["-s".into()],
            transport: CommandTransport::Stdin,
        };
    }
    if cfg!(windows) && is_windows_bash_path(&shell) {
        return ResolvedShell {
            program: shell,
            args: vec!["-c".into(), WINDOWS_ENV_COMMAND_RUNNER.into()],
            transport: CommandTransport::Env,
        };
    }
    ResolvedShell {
        program: shell,
        args: vec!["-c".into()],
        transport: CommandTransport::Argv,
    }
}

fn is_legacy_wsl_bash_path(path: &Path) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let normalized = path
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    if let Some(system_root) = std::env::var_os("SystemRoot") {
        let root_str = system_root.to_string_lossy().replace('/', "\\");
        let trimmed = root_str.trim_end_matches('\\').to_ascii_lowercase();
        return normalized == format!(r"{trimmed}\system32\bash.exe")
            || normalized == format!(r"{trimmed}\sysnative\bash.exe");
    }
    normalized.ends_with(r"\windows\system32\bash.exe")
        || normalized.ends_with(r"\windows\sysnative\bash.exe")
}

fn is_windows_bash_path(path: &Path) -> bool {
    let lower = path
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    let segments: Vec<&str> = lower.split('\\').filter(|s| !s.is_empty()).collect();
    let Some(&name) = segments.last() else {
        return false;
    };
    (name == "bash.exe" || name == "bash") && !segments.contains(&"windowsapps")
}

fn resolve_bash_config() -> Result<ResolvedShell, String> {
    if let Some(custom) = std::env::var_os("AGENT_SHELL_PATH").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(&custom);
        if p.exists() {
            return Ok(bash_config_for_path(p));
        }
        return Err(format!("Custom shell path not found: {}", p.display()));
    }

    if cfg!(windows) {
        let mut searched = Vec::new();
        for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(base) = std::env::var_os(env_key) {
                let candidate = PathBuf::from(base).join("Git").join("bin").join("bash.exe");
                searched.push(candidate.clone());
                if candidate.is_file() {
                    return Ok(bash_config_for_path(candidate));
                }
            }
        }

        if let Some(git_bash) = find_git_bash_of_git_on_path() {
            return Ok(bash_config_for_path(git_bash));
        }

        let candidates = find_executables_on_path("bash.exe");
        if let Some(preferred) = candidates
            .iter()
            .find(|p| is_windows_bash_path(p) && !is_legacy_wsl_bash_path(p))
            .or_else(|| candidates.first())
        {
            return Ok(bash_config_for_path(preferred.clone()));
        }

        return Err(format!(
            "No bash shell found. Searched Git Bash in:\n{}\nand PATH.",
            searched
                .iter()
                .map(|p| format!("  {}", p.display()))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }

    let unix_bash = PathBuf::from("/bin/bash");
    if unix_bash.exists() {
        return Ok(bash_config_for_path(unix_bash));
    }
    if let Some(bash_on_path) = find_executables_on_path("bash").into_iter().next() {
        return Ok(bash_config_for_path(bash_on_path));
    }
    Ok(ResolvedShell {
        program: PathBuf::from("sh"),
        args: vec!["-c".into()],
        transport: CommandTransport::Argv,
    })
}

fn resolve_powershell_config() -> Result<ResolvedShell, String> {
    if !cfg!(windows) {
        return Err("The powershell tool is only available on Windows.".into());
    }

    let mut shell = find_executables_on_path("pwsh.exe").into_iter().next();
    if shell.is_none()
        && let Some(pf) = std::env::var_os("ProgramFiles")
    {
        let pwsh7 = PathBuf::from(pf)
            .join("PowerShell")
            .join("7")
            .join("pwsh.exe");
        if pwsh7.exists() {
            shell = Some(pwsh7);
        }
    }

    if shell.is_none() {
        shell = find_executables_on_path("powershell.exe")
            .into_iter()
            .next();
    }
    if shell.is_none()
        && let Some(sys_root) = std::env::var_os("SystemRoot")
    {
        let win_ps = PathBuf::from(sys_root)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        if win_ps.exists() {
            shell = Some(win_ps);
        }
    }

    let Some(program) = shell else {
        return Err(
            "No PowerShell executable found. Install PowerShell or add powershell.exe/pwsh.exe to PATH."
                .into(),
        );
    };
    Ok(ResolvedShell {
        program,
        args: POWERSHELL_ARGS.iter().map(|s| (*s).to_owned()).collect(),
        transport: CommandTransport::Argv,
    })
}

fn find_git_bash_of_git_on_path() -> Option<PathBuf> {
    let git = find_executables_on_path("git.exe").into_iter().next()?;
    let mut cmd = Command::new(git);
    cmd.args(["var", "GIT_SHELL_PATH"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let raw = String::from_utf8_lossy(&out.stdout)
        .trim()
        .replace('/', "\\");
    let suffix = r"\usr\bin\sh.exe";
    let lower = raw.to_ascii_lowercase();
    if !lower.ends_with(suffix) {
        return None;
    }
    let root = &raw[..raw.len() - suffix.len()];
    let bash = PathBuf::from(root).join("bin").join("bash.exe");
    bash.is_file().then_some(bash)
}

fn find_executables_on_path(executable: &str) -> Vec<PathBuf> {
    let tool = if cfg!(windows) { "where" } else { "which" };
    let mut cmd = Command::new(tool);
    cmd.arg(executable);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let Ok(out) = cmd.output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .collect()
}

fn kill_process_tree(pid: u32) {
    if cfg!(windows) {
        let taskkill = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("System32")
            .join("taskkill.exe");
        let mut cmd = Command::new(taskkill);
        cmd.args(["/F", "/T", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let _ = cmd.status();
    } else {
        let _ = Command::new("kill")
            .args(["-9", &format!("-{pid}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}
