//! Sandboxed bash and PowerShell command execution tools
//! (MIT, see third_party/earendil/LICENSE).

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc as std_mpsc};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::agent::text::{DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES, TruncationOptions, truncate_tail};
use crate::agent::types::{AgentToolResult, Block, Fields};
use crate::tools::path::{WorkspaceRoot, clean_path};
use crate::tools::truncate::{Keep, spill_dir, tail_notice, truncate_output};

const DEFAULT_TIMEOUT_SECONDS: f64 = 120.0;
const MAX_TIMEOUT_SECONDS: f64 = 600.0;
/// Env var names containing any of these (case-insensitive) are hidden from child processes.
const SECRET_WORDS: [&str; 6] = ["KEY", "SECRET", "TOKEN", "PASSWORD", "PASSWD", "CREDENTIAL"];
const READER_JOIN_GRACE: Duration = Duration::from_secs(2);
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

/// Upper bound on bytes written to a command's spill file (D-44).
pub const MAX_SPILL_BYTES: u64 = 32 << 20;

pub mod background;
pub use background::BackgroundShells;

/// Handle that kills a Windows process tree (D-69); nothing on Unix (process groups).
#[cfg(windows)]
type ProcJob = crate::winjob::Job;
#[cfg(not(windows))]
type ProcJob = ();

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
    /// Secret-looking env var names that child processes may still inherit.
    pub shell_env_passthrough: Vec<String>,
    /// D-76: argv prefix in front of the shell program (`--client-wrapper`).
    pub command_wrapper: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShellInput {
    pub command: String,
    pub timeout: Option<f64>,
    pub workdir: Option<String>,
    /// D-72: return at once with a shell id; `timeout` is ignored.
    pub run_in_background: Option<bool>,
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

/// Whole `_`-separated tokens that mark a name secret (substring match would hit PATH, AUTHOR).
const SECRET_TOKENS: [&str; 4] = ["PAT", "AUTH", "COOKIE", "PRIVATE"];

/// True when an env var name looks like it holds a secret (D-16).
pub fn is_secret_env_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    SECRET_WORDS.iter().any(|w| upper.contains(w))
        || upper.split('_').any(|t| SECRET_TOKENS.contains(&t))
}

/// Process env minus secret-looking names (see `is_secret_env_name`), unless listed in `passthrough`.
pub fn scrubbed_env(passthrough: &[String]) -> Vec<(OsString, OsString)> {
    std::env::vars_os()
        .filter(|(name, _)| {
            let name = name.to_string_lossy();
            !is_secret_env_name(&name) || passthrough.iter().any(|p| p.eq_ignore_ascii_case(&name))
        })
        .collect()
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
            "timeout": { "type": "number", "description": format!("Timeout in seconds (optional, default {DEFAULT_TIMEOUT_SECONDS}, max {MAX_TIMEOUT_SECONDS})") },
            "workdir": { "type": "string", "description": "Directory to run the command in (default: the workspace root). Use this instead of `cd`." },
            "run_in_background": { "type": "boolean", "description": "Start the command and return a shell_id at once (timeout is ignored). Read its output with shell_output and stop it with shell_kill." }
        },
        "required": ["command"],
        "additionalProperties": false
    })
}

pub fn snippet(kind: ShellKind) -> &'static str {
    match kind {
        ShellKind::Bash => "Execute bash commands (builds, tests, git, etc.)",
        ShellKind::PowerShell => "Execute PowerShell commands",
    }
}

pub fn guidelines(_kind: ShellKind) -> Vec<String> {
    let background = "For long-running processes (dev servers, watchers) set `run_in_background: true`, then read the output with `shell_output` and stop it with `shell_kill`; at most 8 run at once.";
    vec![
        "You can inspect AGENT_* environment variables for current model and session details."
            .into(),
        background.into(),
    ]
}

pub fn description(kind: ShellKind) -> String {
    let shell_name = match kind {
        ShellKind::Bash => "bash",
        ShellKind::PowerShell => "PowerShell",
    };
    format!(
        "Execute a {shell_name} command on {os} and return stdout and stderr. Use the `workdir` parameter instead of `cd`. Do not use this tool to read, search or edit files: use the read, grep, find, ls, edit and write tools. Chain dependent commands with `&&`. The default timeout is {DEFAULT_TIMEOUT_SECONDS} seconds and the maximum is {MAX_TIMEOUT_SECONDS} seconds. Output is truncated to the last {DEFAULT_MAX_LINES} lines or {}KB (whichever is hit first); if truncated, the full output is saved to a file.",
        DEFAULT_MAX_BYTES / 1024,
        os = std::env::consts::OS,
    )
}

/// Captured command output: a bounded tail ring plus a spill file once output passes the cap.
struct OutState {
    ring: Vec<u8>,
    total: usize,
    spill: Option<(fs::File, PathBuf)>,
    /// Bytes written to the spill file so far (the capped quantity).
    spill_bytes: u64,
    /// Set once the cap was hit and the marker written: the file takes no further writes.
    spill_full: bool,
    spill_dir: PathBuf,
    kind: ShellKind,
    /// Bytes appended since the last progress tick (None when nobody listens).
    pending: Option<Vec<u8>>,
    /// Set once the tool has returned: late bytes from background children are discarded.
    detached: bool,
}

impl OutState {
    fn push(&mut self, chunk: &[u8]) {
        const CAP: usize = 2 * DEFAULT_MAX_BYTES;
        self.total += chunk.len();
        if self.detached {
            return;
        }
        self.ring.extend_from_slice(chunk);
        // The ring still holds all output when `total` first crosses the cap (CAP > MAX).
        if self.spill.is_none() && self.total > DEFAULT_MAX_BYTES {
            self.open_spill();
        } else if self.spill.is_some() {
            self.write_spill(chunk);
        }
        if self.ring.len() > CAP {
            self.ring.drain(..self.ring.len() - CAP);
        }
        if let Some(pending) = self.pending.as_mut() {
            pending.extend_from_slice(chunk);
            if pending.len() > CAP {
                pending.drain(..pending.len() - CAP);
            }
        }
    }

    fn open_spill(&mut self) {
        let prefix = match self.kind {
            ShellKind::Bash => "agent-bash",
            ShellKind::PowerShell => "agent-powershell",
        };
        let seq = OUTPUT_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = clean_path(
            self.spill_dir
                .join(format!("{prefix}-{}-{seq}.log", std::process::id())),
        );
        let opened = fs::create_dir_all(&self.spill_dir).and_then(|()| fs::File::create(&path));
        if let Ok(file) = opened {
            self.spill = Some((file, path));
            let ring = std::mem::take(&mut self.ring);
            self.write_spill(&ring);
            self.ring = ring;
        }
    }

    /// Appends to the spill file, stopping at `MAX_SPILL_BYTES`: the part that fits is written,
    /// then one marker line, and nothing afterwards. The pipe is still drained by the caller.
    fn write_spill(&mut self, bytes: &[u8]) {
        if self.spill_full {
            return;
        }
        let Some((file, _)) = self.spill.as_mut() else {
            return;
        };
        let room = MAX_SPILL_BYTES - self.spill_bytes;
        if (bytes.len() as u64) <= room {
            let _ = file.write_all(bytes);
            self.spill_bytes += bytes.len() as u64;
            return;
        }
        let _ = file.write_all(&bytes[..room as usize]);
        let _ = file.write_all(
            format!("\n[agent: output beyond {MAX_SPILL_BYTES} bytes not saved]\n").as_bytes(),
        );
        self.spill_bytes = MAX_SPILL_BYTES;
        self.spill_full = true;
    }
}

fn spawn_reader<R: Read + Send + 'static>(
    pipe: Option<R>,
    state: Arc<Mutex<OutState>>,
    done: std_mpsc::Sender<()>,
) {
    std::thread::spawn(move || {
        if let Some(mut r) = pipe {
            let mut chunk = [0u8; 8192];
            loop {
                match r.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => state.lock().unwrap().push(&chunk[..n]),
                }
            }
        }
        let _ = done.send(());
    });
}

/// How much of `buf` a streaming progress tick may emit: an escape sequence or UTF-8 char
/// still being written at the end is held back for the next tick, so `strip_ansi` never sees
/// half of one (the rest would leak as text). A held-back tail longer than 4 KiB is emitted
/// anyway; `strip_ansi` drops an unterminated sequence.
fn progress_cut(buf: &[u8]) -> usize {
    let mut cut = buf.len();
    if let Some(esc) = buf.iter().rposition(|&b| b == 0x1b)
        && buf.len() - esc <= 4096
    {
        let rest = &buf[esc + 1..];
        let complete = match rest.first() {
            None => false,
            Some(b'[') => rest[1..].iter().any(|b| (0x40..=0x7e).contains(b)),
            Some(b']') => rest[1..].contains(&0x07) || rest[1..].windows(2).any(|w| w == b"\x1b\\"),
            Some(_) => true,
        };
        if !complete {
            cut = esc;
        }
    }
    match std::str::from_utf8(&buf[..cut]) {
        Err(e) if e.error_len().is_none() => e.valid_up_to(),
        _ => cut,
    }
}

fn progress_event(delta: &[u8], total: usize, streaming: bool) -> Value {
    let text = sanitize_binary_output(&String::from_utf8_lossy(delta));
    let tail = truncate_tail(
        &text,
        TruncationOptions {
            max_lines: DEFAULT_MAX_LINES,
            max_bytes: DEFAULT_MAX_BYTES,
        },
    );
    json!({
        "content": [{"type": "text", "text": tail.content}],
        "details": {"streaming": streaming, "bytes": total},
    })
}

/// Spawns the shell for `command` in its own process group (Unix) or Job Object (Windows).
/// The job has KILL_ON_JOB_CLOSE only when `kill_on_close` (background shells, D-69/D-72); a
/// foreground job is only terminated on abort/timeout, so a daemon left by a finished
/// command survives, as on Unix.
#[allow(clippy::too_many_arguments)]
fn spawn_shell(
    kind: ShellKind,
    resolved: &ResolvedShell,
    command: String,
    cwd: &Path,
    session_env: &ShellSessionEnv,
    kill_on_close: bool,
    stdin_data: Option<&str>,
    extra_env: &[(&str, &OsStr)],
) -> Result<(Child, Option<ProcJob>), String> {
    let mut cmd = match session_env.command_wrapper.split_first() {
        Some((prog, rest)) => {
            let mut c = Command::new(prog);
            c.args(rest).arg(&resolved.program);
            c
        }
        None => Command::new(&resolved.program),
    };
    cmd.current_dir(cwd)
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

    // Secret-scrubbed env, then clean AGENT_* vars and expose active session metadata.
    cmd.env_clear();
    cmd.envs(scrubbed_env(&session_env.shell_env_passthrough));
    cmd.env_remove("AGENT_SESSION_ID")
        .env_remove("AGENT_SESSION_FILE")
        .env_remove("AGENT_PROVIDER")
        .env_remove("AGENT_MODEL")
        .env_remove("AGENT_REASONING_LEVEL");
    if let Some(ref provider) = session_env.provider {
        cmd.env("AGENT_PROVIDER", provider);
    }
    if let Some(ref model) = session_env.model {
        cmd.env("AGENT_MODEL", model);
    }
    if let Some(ref level) = session_env.reasoning_level {
        cmd.env("AGENT_REASONING_LEVEL", level);
    }
    // Plain output for tools that check these (D-47). No session option covers these
    // names, so they are set after the scrubbed env and win over an inherited value.
    cmd.env("NO_COLOR", "1").env("TERM", "dumb");
    for (name, value) in extra_env {
        cmd.env(name, value);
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
            cmd.stdin(if stdin_data.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            });
        }
        CommandTransport::Env => {
            cmd.env(SHELL_COMMAND_ENV_VAR, &effective_command);
            cmd.stdin(if stdin_data.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            });
        }
        CommandTransport::Stdin => {
            cmd.stdin(Stdio::piped());
        }
    }

    let mut child = cmd
        .spawn()
        .map_err(|err| format!("Failed to spawn shell: {err}"))?;

    if resolved.transport == CommandTransport::Stdin
        && let Some(mut stdin_pipe) = child.stdin.take()
    {
        let _ = stdin_pipe.write_all(effective_command.as_bytes());
    }
    // Hook input: written off-thread so a large payload cannot block on a full pipe.
    if resolved.transport != CommandTransport::Stdin
        && let (Some(data), Some(mut pipe)) = (stdin_data, child.stdin.take())
    {
        let data = data.to_owned();
        std::thread::spawn(move || {
            let _ = pipe.write_all(data.as_bytes());
        });
    }

    #[cfg(windows)]
    let job = {
        use std::os::windows::io::AsRawHandle;
        crate::winjob::Job::with_process(child.as_raw_handle(), kill_on_close)
    };
    #[cfg(not(windows))]
    let job = {
        let _ = kill_on_close;
        None
    };
    Ok((child, job))
}

pub async fn execute_with_progress(
    kind: ShellKind,
    workspace: &WorkspaceRoot,
    session_env: &ShellSessionEnv,
    args: &Fields,
    cancel: &CancellationToken,
    progress_tx: Option<mpsc::UnboundedSender<Value>>,
    shells: &BackgroundShells,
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
    let cwd = match input.workdir.as_deref() {
        Some(raw) => {
            let dir = workspace.resolve_existing(raw)?;
            if !dir.is_dir() {
                return Err(format!("workdir is not a directory: {raw}"));
            }
            dir
        }
        None => root,
    };

    let resolved = match kind {
        ShellKind::Bash => resolve_bash_config()?,
        ShellKind::PowerShell => resolve_powershell_config()?,
    };

    if input.run_in_background == Some(true) {
        return shells.start(kind, &resolved, input.command, &cwd, session_env);
    }

    let command = input.command;
    let timeout_secs_label = input.timeout.unwrap_or(DEFAULT_TIMEOUT_SECONDS);
    let cancel_token = cancel.clone();
    let session_env_clone = session_env.clone();
    let out_dir = spill_dir(session_env);
    let out_dir_for_fallback = out_dir.clone();

    let (exit_code, signal, state, wall_time_seconds, interrupted) =
        tokio::task::spawn_blocking(move || {
            let started = Instant::now();
            let (mut child, job) = spawn_shell(
                kind,
                &resolved,
                command,
                &cwd,
                &session_env_clone,
                false,
                None,
                &[],
            )?;

            let state = Arc::new(Mutex::new(OutState {
                ring: Vec::new(),
                total: 0,
                spill: None,
                spill_bytes: 0,
                spill_full: false,
                spill_dir: out_dir,
                kind,
                pending: progress_tx.as_ref().map(|_| Vec::new()),
                detached: false,
            }));
            let (done_tx, done_rx) = std_mpsc::channel();
            spawn_reader(child.stdout.take(), state.clone(), done_tx.clone());
            spawn_reader(child.stderr.take(), state.clone(), done_tx);

            let mut interrupted: Option<Interrupt> = None;
            let mut last_emit_at = Instant::now();
            let status = loop {
                if cancel_token.is_cancelled() {
                    terminate(&mut child, job.as_ref());
                    interrupted = Some(Interrupt::Aborted);
                    break None;
                }
                if let Some(limit) = timeout_duration
                    && started.elapsed() >= limit
                {
                    terminate(&mut child, job.as_ref());
                    interrupted = Some(Interrupt::TimedOut);
                    break None;
                }
                if let Some(ref tx) = progress_tx
                    && last_emit_at.elapsed() >= Duration::from_millis(120)
                {
                    let delta = {
                        let mut guard = state.lock().unwrap();
                        let total = guard.total;
                        guard
                            .pending
                            .as_mut()
                            .map(|p| p.drain(..progress_cut(p)).collect::<Vec<u8>>())
                            .filter(|d| !d.is_empty())
                            .map(|d| (d, total))
                    };
                    if let Some((delta, total)) = delta {
                        let _ = tx.send(progress_event(&delta, total, true));
                        last_emit_at = Instant::now();
                    }
                }
                match child.try_wait() {
                    Ok(Some(status)) => break Some(status),
                    Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                    Err(err) => return Err(format!("Shell wait error: {err}")),
                }
            };

            // Background children can keep the pipes open: give the readers a short grace
            // period, then detach them and report what was captured.
            let deadline = Instant::now() + READER_JOIN_GRACE;
            for _ in 0..2 {
                if done_rx
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .is_err()
                {
                    break;
                }
            }
            state.lock().unwrap().detached = true;
            if let Some(ref tx) = progress_tx {
                let mut guard = state.lock().unwrap();
                let total = guard.total;
                if let Some(p) = guard.pending.as_mut().filter(|p| !p.is_empty()) {
                    let delta = std::mem::take(p);
                    let _ = tx.send(progress_event(&delta, total, false));
                }
            }
            // `status` is None only when the agent itself killed the child (timeout/abort), and
            // those return before the exit code is read, so a signal here is an external one.
            let (code, signal) = match status {
                Some(s) => exit_code_and_signal(s),
                None => (1, None),
            };
            let wall_time_seconds = (started.elapsed().as_secs_f64() * 10.0).round() / 10.0;
            Ok((code, signal, state, wall_time_seconds, interrupted))
        })
        .await
        .map_err(|err| format!("Shell task failed: {err}"))??;

    if interrupted == Some(Interrupt::Aborted) {
        return Err("User aborted the command".into());
    }

    let (ring, spilled) = {
        let guard = state.lock().unwrap();
        (
            sanitize_binary_output(&String::from_utf8_lossy(&guard.ring)),
            guard.spill.as_ref().map(|(_, p)| p.clone()),
        )
    };
    let (body, truncated, full_output_path) = match spilled {
        Some(path) => {
            let tail = truncate_tail(&ring, TruncationOptions::default());
            (
                format!("{}{}", tail_notice(&path), tail.content),
                true,
                Some(path),
            )
        }
        None => {
            let t = truncate_output(&ring, Keep::Tail, &out_dir_for_fallback);
            (t.text, t.truncated, t.spilled)
        }
    };
    let mut text = if body.is_empty() {
        "(no output)".to_owned()
    } else {
        body
    };
    if let Some(sig) = signal {
        text = format!("Command killed by signal {sig}\n{text}");
    }

    if interrupted == Some(Interrupt::TimedOut) {
        text.push_str(&format!(
            "\n\n<shell_metadata>\nshell tool terminated command after exceeding timeout {timeout_secs_label} s. If this command is expected to take longer and is not waiting for interactive input, retry with a larger timeout value.\n</shell_metadata>"
        ));
        return Err(text);
    }

    text.push_str(&format!("\n\nExit code: {exit_code}"));
    if exit_code != 0 {
        return Err(text);
    }

    let mut details = Map::new();
    details.insert("exitCode".into(), json!(exit_code));
    details.insert("truncated".into(), json!(truncated));
    details.insert("wallTimeSeconds".into(), json!(wall_time_seconds));
    if let Some(ref p) = full_output_path {
        details.insert("fullOutputPath".into(), json!(p.display().to_string()));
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

/// Result of one hook command (D-73). `code` is `None` when it was killed or died by signal.
pub struct HookRun {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub cancelled: bool,
}

/// Cap on each captured hook stream (D-73).
const HOOK_STREAM_CAP: usize = 64 << 10;

/// Runs a hook `command` through the platform shell the bash tool uses (resolved bash; on
/// Windows without one, `cmd /C`) with `stdin_json` on stdin. The tree is killed on timeout
/// or cancel (process group / Job with KILL_ON_JOB_CLOSE).
pub async fn run_hook_command(
    command: &str,
    cwd: &Path,
    session_env: &ShellSessionEnv,
    extra_env: &[(&str, &OsStr)],
    stdin_json: String,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Result<HookRun, String> {
    let resolved = match resolve_bash_config() {
        Ok(r) => r,
        Err(_) if cfg!(windows) => ResolvedShell {
            program: PathBuf::from("cmd.exe"),
            args: vec!["/C".into()],
            transport: CommandTransport::Argv,
        },
        Err(e) => return Err(e),
    };
    let command = command.to_owned();
    let cwd = cwd.to_path_buf();
    let session_env = session_env.clone();
    let extra: Vec<(String, OsString)> = extra_env
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    let cancel = cancel.clone();
    tokio::task::spawn_blocking(move || {
        let extra_refs: Vec<(&str, &OsStr)> = extra
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_os_str()))
            .collect();
        let (mut child, job) = spawn_shell(
            ShellKind::Bash,
            &resolved,
            command,
            &cwd,
            &session_env,
            true,
            Some(&stdin_json),
            &extra_refs,
        )?;
        let read = |pipe: Option<Box<dyn Read + Send>>| {
            let buf = Arc::new(Mutex::new(Vec::<u8>::new()));
            let (done_tx, done_rx) = std_mpsc::channel();
            let b = buf.clone();
            std::thread::spawn(move || {
                if let Some(mut r) = pipe {
                    let mut chunk = [0u8; 8192];
                    while let Ok(n) = r.read(&mut chunk) {
                        if n == 0 {
                            break;
                        }
                        let mut g = b.lock().unwrap();
                        let room = HOOK_STREAM_CAP.saturating_sub(g.len());
                        g.extend_from_slice(&chunk[..n.min(room)]);
                    }
                }
                let _ = done_tx.send(());
            });
            (buf, done_rx)
        };
        let (out, out_done) = read(child.stdout.take().map(|p| Box::new(p) as _));
        let (err, err_done) = read(child.stderr.take().map(|p| Box::new(p) as _));
        let started = Instant::now();
        let (mut timed_out, mut cancelled) = (false, false);
        let status = loop {
            if cancel.is_cancelled() {
                terminate(&mut child, job.as_ref());
                cancelled = true;
                break None;
            }
            if started.elapsed() >= timeout {
                terminate(&mut child, job.as_ref());
                timed_out = true;
                break None;
            }
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(err) => return Err(format!("Hook wait error: {err}")),
            }
        };
        // A daemon started by the hook can hold the pipes open: bounded wait, then report.
        let deadline = Instant::now() + READER_JOIN_GRACE;
        for done in [&out_done, &err_done] {
            let _ = done.recv_timeout(deadline.saturating_duration_since(Instant::now()));
        }
        let text =
            |b: &Arc<Mutex<Vec<u8>>>| String::from_utf8_lossy(&b.lock().unwrap()).into_owned();
        Ok(HookRun {
            code: status.and_then(|s| s.code()),
            stdout: text(&out),
            stderr: text(&err),
            timed_out,
            cancelled,
        })
    })
    .await
    .map_err(|e| format!("Hook task failed: {e}"))?
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Interrupt {
    Aborted,
    TimedOut,
}

fn resolve_timeout(timeout: Option<f64>) -> Result<Option<Duration>, String> {
    let secs = timeout.unwrap_or(DEFAULT_TIMEOUT_SECONDS);
    if !secs.is_finite() || !(1.0..=MAX_TIMEOUT_SECONDS).contains(&secs) {
        return Err("timeout must be between 1 and 600 seconds".into());
    }
    Ok(Some(Duration::from_secs_f64(secs)))
}

/// Exit code for a finished child. A child killed by a signal (Unix only) gets `128 + N`.
fn exit_code_and_signal(status: ExitStatus) -> (i32, Option<i32>) {
    if let Some(code) = status.code() {
        return (code, None);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return (128 + sig, Some(sig));
        }
    }
    (1, None)
}

/// Removes ANSI escape sequences from `input` (D-47). Char-based, so UTF-8 stays intact.
/// CSI (`ESC [ … final`) and OSC (`ESC ] … BEL|ESC \`) are dropped whole. An unterminated one
/// is dropped to the end of input. `ESC x` with x in 0x40..=0x5F (Fe, e.g. `ESC M`) is dropped.
/// Other escapes lose only their ESC, which the control-char filter removes anyway.
fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some('[') => {
                chars.next();
                // Parameter and intermediate bytes, then one final byte. A byte outside both
                // ranges ends the sequence without being consumed (malformed; keep the text).
                while let Some(&n) = chars.peek() {
                    if ('\u{20}'..='\u{3f}').contains(&n) {
                        chars.next();
                    } else {
                        if ('\u{40}'..='\u{7e}').contains(&n) {
                            chars.next();
                        }
                        break;
                    }
                }
            }
            Some(']') => {
                chars.next();
                // Ends at BEL, or at ST (`ESC \`). A bare ESC inside ends it unconsumed.
                while let Some(&n) = chars.peek() {
                    if n == '\u{07}' {
                        chars.next();
                        break;
                    }
                    if n == '\u{1b}' {
                        let mut ahead = chars.clone();
                        ahead.next();
                        if ahead.peek() == Some(&'\\') {
                            chars.next();
                            chars.next();
                        }
                        break;
                    }
                    chars.next();
                }
            }
            Some(n) if ('\u{40}'..='\u{5f}').contains(&n) => {
                chars.next();
            }
            _ => {}
        }
    }
    out
}

fn sanitize_binary_output(input: &str) -> String {
    strip_ansi(input)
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

/// Kill the leader and its descendants: Unix TERM to the process group, KILL after 3 s;
/// Windows `TerminateJobObject`, `taskkill /T /F` when there is no job.
fn terminate(child: &mut Child, job: Option<&ProcJob>) {
    let pid = child.id();
    #[cfg(unix)]
    let _ = job;
    #[cfg(unix)]
    {
        signal_group(pid, "-TERM");
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(3) {
            if matches!(child.try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        signal_group(pid, "-KILL");
    }
    #[cfg(windows)]
    if job.is_none_or(|j| !j.terminate()) {
        let taskkill = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("System32")
            .join("taskkill.exe");
        let mut cmd = Command::new(taskkill);
        cmd.args(["/T", "/F", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
        let _ = cmd.status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(unix)]
fn signal_group(pgid: u32, signal: &str) {
    let _ = Command::new("kill")
        .args([signal, "--", &format!("-{pgid}")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(test)]
mod strip_ansi_tests {
    use super::{progress_cut, strip_ansi};

    #[test]
    fn progress_cut_holds_back_unfinished_sequences() {
        let cut = |b: &[u8]| progress_cut(b);
        assert_eq!(cut(b"abc"), 3);
        assert_eq!(cut(b"ab\x1b"), 2);
        assert_eq!(cut(b"ab\x1b[31"), 2);
        assert_eq!(cut(b"ab\x1b[31mcd"), 9);
        assert_eq!(cut(b"ab\x1b]0;title"), 2);
        assert_eq!(cut(b"ab\x1b]0;t\x07cd"), 10);
        assert_eq!(cut(b"ab\x1b]0;t\x1b\\cd"), 11);
        assert_eq!(cut("ab\u{e9}".as_bytes()), 4);
        assert_eq!(cut(&"ab\u{e9}".as_bytes()[..3]), 2);
        // Two ticks of a split sequence join into clean text.
        let all = b"red\x1b[31mX\x1b[0m done";
        let (first, rest) = all.split_at(5);
        let c = progress_cut(first);
        let mut second = first[c..].to_vec();
        second.extend_from_slice(rest);
        let joined = strip_ansi(&String::from_utf8_lossy(&first[..c]))
            + &strip_ansi(&String::from_utf8_lossy(&second));
        assert_eq!(joined, "redX done");
    }

    #[test]
    fn plain_text_unchanged() {
        assert_eq!(strip_ansi("hello, wörld\tok\n"), "hello, wörld\tok\n");
    }

    #[test]
    fn csi_sgr_removed() {
        assert_eq!(strip_ansi("\u{1b}[31mred\u{1b}[0m!"), "red!");
        assert_eq!(strip_ansi("a\u{1b}[1;38;5;208mb"), "ab");
    }

    #[test]
    fn osc_terminated_by_bel_or_st() {
        assert_eq!(strip_ansi("x\u{1b}]0;title\u{7}y"), "xy");
        assert_eq!(strip_ansi("x\u{1b}]8;;http://a\u{1b}\\y"), "xy");
    }

    #[test]
    fn unterminated_sequences_drop_to_end() {
        assert_eq!(strip_ansi("ok\u{1b}[31"), "ok");
        assert_eq!(strip_ansi("ok\u{1b}]0;never ends"), "ok");
    }

    #[test]
    fn fe_escape_dropped() {
        assert_eq!(strip_ansi("a\u{1b}Mb"), "ab");
    }

    #[test]
    fn multibyte_utf8_around_sequences_kept() {
        assert_eq!(strip_ansi("日本\u{1b}[32m語\u{1b}[0m🙂"), "日本語🙂");
        assert_eq!(strip_ansi("é\u{1b}]0;ü\u{7}ß"), "éß");
    }
}
