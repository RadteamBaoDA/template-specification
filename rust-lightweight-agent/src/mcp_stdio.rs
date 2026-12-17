//! Async stdio transport for MCP: one writer task, one reader task, requests matched by id.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::Child;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::mcp_client::{McpServerNotification, unwrap_jsonrpc_result};
use crate::tools::shell::scrubbed_env;

const MAX_LINE: usize = 16 * 1024 * 1024;
const STDERR_RING: usize = 8 * 1024;
const MAX_DIAGNOSTICS: usize = 100;

#[derive(Clone)]
pub struct ClientCtx {
    pub server: String,
    pub root_uri: String,
    pub notif_tx: broadcast::Sender<McpServerNotification>,
    pub tools_changed: Arc<AtomicBool>,
}

type Reply = oneshot::Sender<Result<Value, String>>;

#[derive(Default)]
struct State {
    pending: HashMap<u64, Reply>,
    closed: bool,
    stderr: VecDeque<u8>,
    /// The ring dropped bytes: its head may start inside a secret.
    stderr_truncated: bool,
    /// Configured env values (>= 8 chars) scrubbed from stderr text before it is reported.
    secrets: Vec<String>,
    diagnostics: Vec<String>,
}

impl State {
    fn push_stderr(&mut self, bytes: &[u8]) {
        self.stderr.extend(bytes);
        let excess = self.stderr.len().saturating_sub(STDERR_RING);
        if excess > 0 {
            self.stderr_truncated = true;
            self.stderr.drain(..excess);
        }
    }
}

struct PendingGuard<'a> {
    rpc: &'a StdioRpc,
    id: u64,
    armed: bool,
}

impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.rpc.cancel_pending(self.id, "aborted");
        }
    }
}

#[cfg(windows)]
mod job {
    //! Job Object with KILL_ON_JOB_CLOSE: dropping the handle kills the whole MCP process tree.
    use std::ffi::c_void;
    use std::os::windows::io::RawHandle;

    #[repr(C)]
    #[derive(Default)]
    #[allow(dead_code)]
    struct BasicLimit {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    #[allow(dead_code)]
    struct ExtendedLimit {
        basic: BasicLimit,
        io_counters: [u64; 6],
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(a: *mut c_void, n: *const u16) -> *mut c_void;
        fn SetInformationJobObject(
            j: *mut c_void,
            class: i32,
            info: *const c_void,
            len: u32,
        ) -> i32;
        fn AssignProcessToJobObject(j: *mut c_void, p: *mut c_void) -> i32;
        fn CloseHandle(h: *mut c_void) -> i32;
    }

    pub struct KillOnClose(*mut c_void);

    // SAFETY: a job handle is an opaque kernel handle, usable from any thread.
    unsafe impl Send for KillOnClose {}
    // SAFETY: as above; the handle is only closed in `Drop`.
    unsafe impl Sync for KillOnClose {}

    impl Drop for KillOnClose {
        fn drop(&mut self) {
            // SAFETY: the handle came from CreateJobObjectW and is closed exactly once here.
            unsafe { CloseHandle(self.0) };
        }
    }

    impl KillOnClose {
        pub fn assign(process: RawHandle) -> Option<Self> {
            // SAFETY: plain Win32 calls; `process` is a live child handle owned by the caller and
            // `info` outlives the call with the size passed.
            unsafe {
                let h = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
                if h.is_null() {
                    return None;
                }
                let job = Self(h); // closes on every early return below
                let mut info = ExtendedLimit::default();
                info.basic.limit_flags = 0x2000; // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                if SetInformationJobObject(
                    h,
                    9, // JobObjectExtendedLimitInformation
                    (&raw const info).cast(),
                    size_of::<ExtendedLimit>() as u32,
                ) == 0
                    || AssignProcessToJobObject(h, process.cast()) == 0
                {
                    return None;
                }
                Some(job)
            }
        }
    }
}

pub struct StdioRpc {
    server: String,
    tx: mpsc::Sender<String>,
    state: Arc<Mutex<State>>,
    next_id: AtomicU64,
    _child: Option<Child>,
    #[cfg(windows)]
    _job: Option<job::KillOnClose>,
}

#[cfg(unix)]
impl Drop for StdioRpc {
    fn drop(&mut self) {
        // The child leads its own process group (spawn); kill the group only while the leader
        // is alive, so the pgid cannot have been reused.
        if let Some(child) = self._child.as_mut()
            && matches!(child.try_wait(), Ok(None))
            && let Some(pid) = child.id()
        {
            unsafe extern "C" {
                fn kill(pid: i32, sig: i32) -> i32;
            }
            // SAFETY: plain libc call with a pgid we created via process_group(0).
            unsafe { kill(-(pid as i32), 9) };
        }
    }
}

/// Redact stderr text before it reaches status/diagnostics (R-10): configured env values and
/// the token after `Bearer`. All spans are found on the original text, merged, then replaced once.
pub fn redact_stderr(text: &str, secrets: &[String]) -> String {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for s in secrets.iter().filter(|s| s.len() >= 8) {
        spans.extend(
            text.match_indices(s.as_str())
                .map(|(i, m)| (i, i + m.len())),
        );
    }
    let lower = text.to_ascii_lowercase(); // ASCII-only lowering keeps byte offsets aligned
    let mut at = 0;
    while let Some(i) = lower[at..].find("bearer") {
        let after = at + i + "bearer".len();
        at = after;
        // Skip only blanks: a newline before any token means nothing is redacted for this hit.
        let rest = &text[after..];
        let blanks = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let tok = after + blanks;
        if blanks == 0 || matches!(text[tok..].chars().next(), None | Some('\n' | '\r')) {
            continue;
        }
        let end = text[tok..]
            .find(char::is_whitespace)
            .map_or(text.len(), |e| tok + e);
        spans.push((tok, end));
        at = end;
    }
    spans.sort_unstable();
    let (mut out, mut pos) = (String::new(), 0);
    let mut iter = spans.into_iter().peekable();
    while let Some((start, mut end)) = iter.next() {
        while let Some(&(s2, e2)) = iter.peek()
            && s2 <= end
        {
            end = end.max(e2);
            iter.next();
        }
        out.push_str(&text[pos..start]);
        out.push_str("[REDACTED]");
        pos = end;
    }
    out.push_str(&text[pos..]);
    out
}

fn stderr_text(state: &State) -> String {
    let raw =
        String::from_utf8_lossy(&state.stderr.iter().copied().collect::<Vec<_>>()).into_owned();
    // A ring cut can start inside a secret: drop the partial first line.
    let raw = if state.stderr_truncated {
        match raw.split_once('\n') {
            Some((_, rest)) => rest.to_owned(),
            None => return "[stderr truncated]".to_owned(),
        }
    } else {
        raw
    };
    redact_stderr(&raw, &state.secrets)
}

/// `dir/command(+ext)` lookup on `path`; `None` when `command` has a path separator.
/// Tries `command` as-is first when it already ends in a `pathext` extension, then each ext.
pub fn resolve_on_path(command: &str, path: &OsStr, pathext: &str) -> Option<PathBuf> {
    if command.contains('/') || command.contains('\\') {
        return None;
    }
    let exts: Vec<&str> = pathext.split(';').filter(|e| !e.is_empty()).collect();
    let lower = command.to_ascii_lowercase();
    let has_ext = exts
        .iter()
        .any(|e| lower.ends_with(&e.to_ascii_lowercase()));
    for dir in std::env::split_paths(path) {
        if has_ext && dir.join(command).is_file() {
            return Some(dir.join(command));
        }
        for e in &exts {
            let cand = dir.join(format!("{command}{e}"));
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn closed_msg(server: &str, state: &State) -> String {
    let tail = stderr_text(state).trim().to_owned();
    if tail.is_empty() {
        format!("MCP server {server} closed the connection")
    } else {
        format!("MCP server {server} closed the connection: {tail}")
    }
}

/// Mark closed and fail every pending request with the closed message.
fn close(server: &str, state: &Mutex<State>) {
    let mut g = state.lock().unwrap();
    g.closed = true;
    let msg = closed_msg(server, &g);
    for (_, reply) in g.pending.drain() {
        let _ = reply.send(Err(msg.clone()));
    }
}

impl StdioRpc {
    pub fn spawn(
        command: &str,
        args: &[String],
        env: &BTreeMap<String, String>,
        cwd: &Path,
        passthrough: &[String],
        ctx: ClientCtx,
    ) -> Result<Self, String> {
        #[cfg(windows)]
        let program: std::ffi::OsString = {
            // Windows CreateProcess won't run `.cmd` shims (npx, uvx...) by bare name.
            let find = |k: &str| {
                env.iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(k))
                    .map(|(_, v)| std::ffi::OsString::from(v))
                    .or_else(|| std::env::var_os(k))
            };
            let pathext = find("PATHEXT")
                .map(|v| v.to_string_lossy().into_owned())
                .unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".into());
            find("PATH")
                .and_then(|p| resolve_on_path(command, &p, &pathext))
                .map(PathBuf::into_os_string)
                .unwrap_or_else(|| command.into())
        };
        #[cfg(not(windows))]
        let program = command;
        // Passthrough values are taken from the exact entries given to the child (S-2).
        let inherited = scrubbed_env(passthrough);
        let secrets: Vec<String> = env
            .values()
            .cloned()
            .chain(
                inherited
                    .iter()
                    .filter(|(n, _)| {
                        let n = n.to_string_lossy();
                        passthrough.iter().any(|p| p.eq_ignore_ascii_case(&n))
                    })
                    .map(|(_, v)| v.to_string_lossy().into_owned()),
            )
            .filter(|v| v.len() >= 8)
            .collect();
        let mut cmd = tokio::process::Command::new(program);
        cmd.args(args)
            .current_dir(cwd)
            .env_clear()
            .envs(inherited)
            .envs(env)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);
        #[cfg(unix)]
        cmd.process_group(0);
        let mut child = cmd
            .spawn()
            .map_err(|err| format!("spawn {command:?} failed: {err}"))?;
        let stdin = child.stdin.take().ok_or("MCP child missing stdin pipe")?;
        let stdout = child.stdout.take().ok_or("MCP child missing stdout pipe")?;
        let stderr = child.stderr.take().ok_or("MCP child missing stderr pipe")?;
        // Secrets are registered before the reader tasks start (S-1).
        let mut rpc = Self::build(stdout, stdin, ctx, secrets);
        let state = rpc.state.clone();
        tokio::spawn(async move {
            let mut stderr = stderr;
            let mut buf = [0u8; 1024];
            while let Ok(n) = stderr.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                let mut g = state.lock().unwrap();
                g.push_stderr(&buf[..n]);
            }
        });
        // ponytail: a grandchild started before AssignProcessToJobObject escapes; CREATE_SUSPENDED needs the thread handle std does not expose
        #[cfg(windows)]
        {
            rpc._job = child.raw_handle().and_then(job::KillOnClose::assign);
        }
        rpc._child = Some(child);
        Ok(rpc)
    }

    pub fn from_io<R, W>(reader: R, writer: W, ctx: ClientCtx) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Self::build(reader, writer, ctx, Vec::new())
    }

    fn build<R, W>(reader: R, mut writer: W, ctx: ClientCtx, secrets: Vec<String>) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (tx, mut rx) = mpsc::channel::<String>(64);
        let state = Arc::new(Mutex::new(State {
            secrets,
            ..State::default()
        }));

        let (st, wname) = (state.clone(), ctx.server.clone());
        tokio::spawn(async move {
            while let Some(line) = rx.recv().await {
                let ok = writer.write_all(line.as_bytes()).await.is_ok()
                    && writer.write_all(b"\n").await.is_ok()
                    && writer.flush().await.is_ok();
                if !ok {
                    close(&wname, &st);
                    break;
                }
            }
        });

        let server = ctx.server.clone();
        let (st, reply_tx, name) = (state.clone(), tx.downgrade(), server.clone());
        tokio::spawn(async move {
            read_loop(reader, &ctx, &st, &reply_tx).await;
            close(&name, &st);
        });

        Self {
            server,
            tx,
            state,
            next_id: AtomicU64::new(1),
            _child: None,
            #[cfg(windows)]
            _job: None,
        }
    }

    pub async fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (otx, orx) = oneshot::channel();
        {
            let mut g = self.state.lock().unwrap();
            if g.closed {
                return Err(closed_msg(&self.server, &g));
            }
            g.pending.insert(id, otx);
        }
        // Dropping this future mid-flight (registry abort) still cancels the request.
        let mut guard = PendingGuard {
            rpc: self,
            id,
            armed: true,
        };
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let mut sent = false;
        let reason = {
            let send = self.tx.send(line.to_string());
            tokio::pin!(send);
            let deadline = tokio::time::sleep(timeout);
            tokio::pin!(deadline);
            tokio::pin!(orx);
            loop {
                tokio::select! {
                    r = &mut send, if !sent => {
                        if r.is_err() {
                            self.state.lock().unwrap().pending.remove(&id);
                            guard.armed = false;
                            return Err(closed_msg(&self.server, &self.state.lock().unwrap()));
                        }
                        sent = true;
                    }
                    r = &mut orx => {
                        guard.armed = false;
                        return r.unwrap_or_else(|_| Err(closed_msg(&self.server, &self.state.lock().unwrap())));
                    }
                    () = &mut deadline => break "timeout",
                    () = cancel.cancelled() => break "aborted",
                }
            }
        };
        guard.armed = false;
        self.cancel_pending(id, reason);
        Err(if reason == "timeout" {
            format!(
                "MCP request {method} to {} timed out after {} ms",
                self.server,
                timeout.as_millis()
            )
        } else {
            "Operation aborted".to_owned()
        })
    }

    fn cancel_pending(&self, id: u64, reason: &str) {
        self.state.lock().unwrap().pending.remove(&id);
        let note = json!({
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": {"requestId": id, "reason": reason},
        });
        let _ = self.tx.try_send(note.to_string());
    }

    pub async fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        let line = json!({"jsonrpc": "2.0", "method": method, "params": params});
        self.tx
            .send(line.to_string())
            .await
            .map_err(|_| closed_msg(&self.server, &self.state.lock().unwrap()))
    }

    pub fn is_closed(&self) -> bool {
        self.state.lock().unwrap().closed
    }

    pub fn stderr_tail(&self) -> String {
        stderr_text(&self.state.lock().unwrap())
    }

    pub fn diagnostics(&self) -> Vec<String> {
        self.state.lock().unwrap().diagnostics.clone()
    }
}

async fn read_loop<R: AsyncRead + Unpin>(
    reader: R,
    ctx: &ClientCtx,
    state: &Mutex<State>,
    reply_tx: &mpsc::WeakSender<String>,
) {
    let mut reader = BufReader::new(reader);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let n = match (&mut reader)
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut buf)
            .await
        {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        if n > MAX_LINE {
            diag(state, "MCP line exceeded 16 MiB; closing connection".into());
            return;
        }
        let text = String::from_utf8_lossy(&buf);
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(text) else {
            let red = redact_stderr(text, &state.lock().unwrap().secrets);
            diag(
                state,
                format!(
                    "non-JSON line: {}",
                    red.chars().take(200).collect::<String>()
                ),
            );
            continue;
        };
        dispatch(val, ctx, state, reply_tx);
    }
}

fn diag(state: &Mutex<State>, msg: String) {
    let mut g = state.lock().unwrap();
    if g.diagnostics.len() < MAX_DIAGNOSTICS {
        g.diagnostics.push(msg);
    }
}

/// Reply to a server-to-client request (shared by stdio and HTTP): ping, roots/list, else -32601.
pub(crate) fn server_request_reply(method: &str, id: &Value, root_uri: &str) -> Value {
    match method {
        "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
        "roots/list" => json!({"jsonrpc": "2.0", "id": id, "result": {
            "roots": [{"uri": root_uri, "name": "workspace"}]}}),
        _ => json!({"jsonrpc": "2.0", "id": id, "error": {
            "code": -32601, "message": "Method not found"}}),
    }
}

fn dispatch(
    val: Value,
    ctx: &ClientCtx,
    state: &Mutex<State>,
    reply_tx: &mpsc::WeakSender<String>,
) {
    if let Some(method) = val.get("method").and_then(Value::as_str) {
        let Some(id) = val.get("id") else {
            if method == "notifications/tools/list_changed" {
                ctx.tools_changed.store(true, Ordering::SeqCst);
            } else {
                let _ = ctx.notif_tx.send(McpServerNotification {
                    server: ctx.server.clone(),
                    method: method.to_owned(),
                    params: val.get("params").cloned().unwrap_or(Value::Null),
                });
            }
            return;
        };
        let reply = server_request_reply(method, id, &ctx.root_uri);
        // ponytail: try_send drops the reply if 64 writes are queued; add backpressure if it ever matters
        // Weak sender: the reader must not keep the writer (and the child's stdin) alive.
        if let Some(tx) = reply_tx.upgrade() {
            let _ = tx.try_send(reply.to_string());
        }
        return;
    }
    let id = val.get("id").and_then(|i| {
        i.as_u64()
            .or_else(|| i.as_str().and_then(|s| s.parse().ok()))
    });
    if let Some(id) = id
        && let Some(reply) = state.lock().unwrap().pending.remove(&id)
    {
        let _ = reply.send(unwrap_jsonrpc_result(&val));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stderr_ring_cut_does_not_leak_secret_tail() {
        let secret = "SECRETSECRETSECRET".to_owned();
        let mut st = State {
            secrets: vec![secret.clone()],
            ..Default::default()
        };
        st.push_stderr(format!("{secret}\n").as_bytes());
        // Pushes the head of the ring into the middle of the secret.
        st.push_stderr(&vec![b'a'; STDERR_RING - 8]);
        st.push_stderr(b"\nend\n");
        assert!(st.stderr_truncated);
        let out = stderr_text(&st);
        assert!(!out.contains("SECRET") && !out.contains("RET"), "{out}");
        assert!(out.contains("end"), "{out}");
    }

    #[tokio::test]
    async fn non_json_stdout_diagnostic_is_redacted() {
        let (client_end, mut server_end) = tokio::io::duplex(1024);
        let (r, w) = tokio::io::split(client_end);
        let (notif_tx, _) = broadcast::channel(4);
        let rpc = StdioRpc::from_io(
            r,
            w,
            ClientCtx {
                server: "t".into(),
                root_uri: String::new(),
                notif_tx,
                tools_changed: Arc::new(AtomicBool::new(false)),
            },
        );
        rpc.state.lock().unwrap().secrets = vec!["hunter2-hunter2".into()];
        server_end
            .write_all(b"key=hunter2-hunter2 Bearer abc\n")
            .await
            .unwrap();
        for _ in 0..50 {
            if !rpc.diagnostics().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let d = rpc.diagnostics().join("\n");
        assert!(
            d.contains("[REDACTED]") && !d.contains("hunter2") && !d.contains("abc"),
            "{d}"
        );
    }
}
