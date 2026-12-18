//! Background shells (D-72): `run_in_background`, `shell_output`, `shell_kill`.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{
    MAX_SPILL_BYTES, OUTPUT_FILE_SEQ, ProcJob, ResolvedShell, ShellKind, ShellSessionEnv,
    exit_code_and_signal, progress_cut, sanitize_binary_output, spawn_shell, terminate,
};
use crate::agent::types::{AgentToolResult, Block, Fields};
use crate::tools::truncate::spill_dir;

/// Live (not yet exited) background shells per harness.
const MAX_LIVE: usize = 8;
/// Finished shells nobody read keep their output; past this many entries the oldest finished
/// ones are forgotten so the store stays bounded (at most this many x 1 MiB of tails).
const MAX_KEPT: usize = 24;
/// Unread output kept in memory per shell; older bytes only live in the spill file.
const TAIL_CAP: usize = 1 << 20;
const MAX_WAIT_MS: u64 = 30_000;
/// After exit, how long to wait for the pipe readers to drain before reporting.
const SETTLE: Duration = Duration::from_millis(300);

/// Output not yet read by `shell_output`, plus the spill file once it outgrows `TAIL_CAP`.
struct Out {
    tail: Vec<u8>,
    /// Bytes were dropped from `tail` since the last read; they are in the spill file.
    dropped: bool,
    spill: Option<(fs::File, PathBuf)>,
    spilled: u64,
    readers_done: u8,
    dir: PathBuf,
    kind: ShellKind,
}

impl Out {
    fn push(&mut self, chunk: &[u8]) {
        let spilling = self.spill.is_some();
        self.tail.extend_from_slice(chunk);
        if !spilling && self.tail.len() > TAIL_CAP {
            self.open_spill(); // writes the whole tail, chunk included
        } else if spilling {
            self.write_spill(chunk);
        }
        if self.tail.len() > TAIL_CAP {
            self.tail.drain(..self.tail.len() - TAIL_CAP);
            self.dropped = true;
        }
    }

    fn open_spill(&mut self) {
        let prefix = match self.kind {
            ShellKind::Bash => "agent-bash-bg",
            ShellKind::PowerShell => "agent-powershell-bg",
        };
        let seq = OUTPUT_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = crate::tools::path::clean_path(
            self.dir
                .join(format!("{prefix}-{}-{seq}.log", std::process::id())),
        );
        if let Ok(file) = fs::create_dir_all(&self.dir).and_then(|()| fs::File::create(&path)) {
            self.spill = Some((file, path));
            let tail = std::mem::take(&mut self.tail);
            self.write_spill(&tail);
            self.tail = tail;
        }
    }

    // ponytail: once MAX_SPILL_BYTES is written the file stops growing (no marker line).
    fn write_spill(&mut self, bytes: &[u8]) {
        if let Some((file, _)) = self.spill.as_mut()
            && self.spilled + bytes.len() as u64 <= MAX_SPILL_BYTES
        {
            let _ = file.write_all(bytes);
            self.spilled += bytes.len() as u64;
        }
    }
}

fn spawn_reader<R: Read + Send + 'static>(pipe: Option<R>, out: Arc<Mutex<Out>>) {
    std::thread::spawn(move || {
        if let Some(mut r) = pipe {
            let mut chunk = [0u8; 8192];
            while let Ok(n) = r.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                out.lock().unwrap().push(&chunk[..n]);
            }
        }
        out.lock().unwrap().readers_done += 1;
    });
}

struct Proc {
    child: Child,
    job: Option<ProcJob>,
    exit: Option<i32>,
    exited_at: Option<Instant>,
    killed: bool,
}

impl Proc {
    fn refresh(&mut self) {
        if self.exit.is_none()
            && let Ok(Some(status)) = self.child.try_wait()
        {
            self.exit = Some(exit_code_and_signal(status).0);
            self.exited_at = Some(Instant::now());
        }
    }

    fn status(&self) -> String {
        match (self.exit, self.killed) {
            (None, _) => "running".into(),
            (Some(_), true) => "killed".into(),
            (Some(code), false) => format!("exited (code {code})"),
        }
    }
}

struct Shell {
    #[cfg(unix)]
    pid: u32,
    proc: Mutex<Proc>,
    out: Arc<Mutex<Out>>,
}

impl Shell {
    fn running(&self) -> bool {
        let mut p = self.proc.lock().unwrap();
        p.refresh();
        p.exit.is_none()
    }

    /// (has unread output, exited and its output fully collected)
    fn snapshot(&self) -> (bool, bool) {
        let mut p = self.proc.lock().unwrap();
        p.refresh();
        let out = self.out.lock().unwrap();
        let settled = p
            .exited_at
            .is_some_and(|t| out.readers_done >= 2 || t.elapsed() >= SETTLE);
        (!out.tail.is_empty(), settled)
    }

    /// Output since the last read plus the status line.
    fn take(&self) -> (String, bool) {
        let mut p = self.proc.lock().unwrap();
        p.refresh();
        let mut out = self.out.lock().unwrap();
        let cut = if p.exit.is_some() {
            out.tail.len()
        } else {
            progress_cut(&out.tail)
        };
        let bytes: Vec<u8> = out.tail.drain(..cut).collect();
        let mut text = String::new();
        if let Some((_, path)) = out.spill.as_ref().filter(|_| out.dropped) {
            text.push_str(&format!("[earlier output in {}]\n", path.display()));
        }
        out.dropped = false;
        let body = sanitize_binary_output(&String::from_utf8_lossy(&bytes));
        text.push_str(if body.is_empty() {
            "(no new output)"
        } else {
            &body
        });
        text.push_str(&format!("\n\nStatus: {}", p.status()));
        let done = p.exit.is_some() && out.tail.is_empty();
        (text, done)
    }
}

/// Background shells of one `ToolRegistry`; every still-running one is killed on drop.
#[derive(Default)]
pub struct BackgroundShells {
    shells: Mutex<BTreeMap<String, Arc<Shell>>>,
    seq: AtomicU64,
}

impl fmt::Debug for BackgroundShells {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BackgroundShells").finish_non_exhaustive()
    }
}

impl Drop for BackgroundShells {
    fn drop(&mut self) {
        for shell in self.shells.get_mut().unwrap().values() {
            let mut p = shell.proc.lock().unwrap();
            p.refresh();
            if p.exit.is_some() {
                continue;
            }
            #[cfg(unix)]
            {
                super::signal_group(shell.pid, "-KILL");
                let _ = p.child.kill();
                let _ = p.child.wait();
            }
            #[cfg(not(unix))]
            {
                let p = &mut *p;
                terminate(&mut p.child, p.job.as_ref());
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OutputInput {
    shell_id: String,
    wait_ms: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KillInput {
    shell_id: String,
}

fn text_result(text: String, details: Value) -> AgentToolResult {
    AgentToolResult {
        content: vec![Block::Text {
            text,
            metadata: Fields::new(),
        }],
        details,
        terminate: None,
        metadata: Fields::new(),
    }
}

pub fn output_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "shell_id": { "type": "string", "description": "Id returned by a bash/powershell call with run_in_background" },
            "wait_ms": { "type": "integer", "description": format!("Wait up to this many milliseconds for new output or exit (default 0, max {MAX_WAIT_MS})") }
        },
        "required": ["shell_id"],
        "additionalProperties": false
    })
}

pub fn kill_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "shell_id": { "type": "string", "description": "Id returned by a bash/powershell call with run_in_background" }
        },
        "required": ["shell_id"],
        "additionalProperties": false
    })
}

pub fn output_description() -> String {
    "Read the output a background shell produced since the last read, and its status (`running`, `exited (code N)` or `killed`). `wait_ms` waits for new output or exit. At most 1 MiB of unread output is kept in memory; if more was produced the older part is in a file named in the result. A shell that has exited and been read completely is forgotten.".into()
}

pub fn kill_description() -> &'static str {
    "Kill a background shell and its child processes, and return its final status and any unread output."
}

impl BackgroundShells {
    pub(super) fn start(
        &self,
        kind: ShellKind,
        resolved: &ResolvedShell,
        command: String,
        cwd: &Path,
        session_env: &ShellSessionEnv,
    ) -> Result<AgentToolResult, String> {
        let mut map = self.shells.lock().unwrap();
        if map.values().filter(|s| s.running()).count() >= MAX_LIVE {
            return Err(format!(
                "Too many background shells: at most {MAX_LIVE} may run at once. Stop one with shell_kill first."
            ));
        }
        if map.len() >= MAX_KEPT {
            let mut finished: Vec<(u64, String)> = map
                .iter()
                .filter(|(_, s)| !s.running())
                .map(|(id, _)| (id[2..].parse().unwrap_or(0), id.clone()))
                .collect();
            finished.sort();
            for (_, id) in finished.into_iter().take(map.len() + 1 - MAX_KEPT) {
                map.remove(&id);
            }
        }
        let (mut child, job) =
            spawn_shell(kind, resolved, command, cwd, session_env, true, None, &[])?;
        let out = Arc::new(Mutex::new(Out {
            tail: Vec::new(),
            dropped: false,
            spill: None,
            spilled: 0,
            readers_done: 0,
            dir: spill_dir(session_env),
            kind,
        }));
        spawn_reader(child.stdout.take(), out.clone());
        spawn_reader(child.stderr.take(), out.clone());
        let pid = child.id();
        let id = format!("bg{}", self.seq.fetch_add(1, Ordering::Relaxed) + 1);
        map.insert(
            id.clone(),
            Arc::new(Shell {
                #[cfg(unix)]
                pid,
                proc: Mutex::new(Proc {
                    child,
                    job,
                    exit: None,
                    exited_at: None,
                    killed: false,
                }),
                out,
            }),
        );
        Ok(text_result(
            format!(
                "Started background shell {id} (pid {pid}). Use shell_output to read its output and shell_kill to stop it."
            ),
            json!({"shellId": id, "pid": pid}),
        ))
    }

    fn get(&self, id: &str) -> Result<Arc<Shell>, String> {
        self.shells
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or_else(|| format!("Unknown shell_id {id}: it was never started, was killed, or has exited and been read."))
    }

    pub async fn output(
        &self,
        args: &Fields,
        cancel: &CancellationToken,
    ) -> Result<AgentToolResult, String> {
        let input: OutputInput = serde_json::from_value(Value::Object(args.clone()))
            .map_err(|e| format!("Invalid shell_output arguments: {e}"))?;
        let wait = input.wait_ms.unwrap_or(0);
        if wait > MAX_WAIT_MS {
            return Err(format!("wait_ms must be between 0 and {MAX_WAIT_MS}"));
        }
        let shell = self.get(&input.shell_id)?;
        let deadline = Instant::now() + Duration::from_millis(wait);
        loop {
            let (unread, settled) = shell.snapshot();
            if unread || settled || Instant::now() >= deadline {
                break;
            }
            if cancel.is_cancelled() {
                return Err("Operation aborted".into());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let (text, done) = shell.take();
        if done && shell.snapshot().1 {
            self.shells.lock().unwrap().remove(&input.shell_id);
        }
        Ok(text_result(text, json!({"shellId": input.shell_id})))
    }

    pub async fn kill(&self, args: &Fields) -> Result<AgentToolResult, String> {
        let input: KillInput = serde_json::from_value(Value::Object(args.clone()))
            .map_err(|e| format!("Invalid shell_kill arguments: {e}"))?;
        let shell = self.get(&input.shell_id)?;
        self.shells.lock().unwrap().remove(&input.shell_id);
        let text = tokio::task::spawn_blocking(move || {
            {
                let mut p = shell.proc.lock().unwrap();
                p.refresh();
                if p.exit.is_none() {
                    p.killed = true;
                    let p = &mut *p;
                    terminate(&mut p.child, p.job.as_ref());
                    p.refresh();
                }
            }
            // The pipes close with the process; give the readers a moment to drain.
            let until = Instant::now() + SETTLE;
            while shell.out.lock().unwrap().readers_done < 2 && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
            shell.take().0
        })
        .await
        .map_err(|e| format!("shell_kill task failed: {e}"))?;
        Ok(text_result(text, json!({"shellId": input.shell_id})))
    }
}
