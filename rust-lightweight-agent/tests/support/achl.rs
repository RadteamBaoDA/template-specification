use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader as StdBufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

pub const BIN: &str = env!("CARGO_BIN_EXE_rust-lightweight-agent");

pub struct TempDir {
    pub path: PathBuf,
}

impl TempDir {
    pub fn new(prefix: &str) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "achl-test-{prefix}-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self { path: dir }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Clone, Debug)]
pub struct RecordedRequest {
    pub path: String,
    pub headers: BTreeMap<String, String>,
    pub body: Value,
}

pub struct RecordingMockSseServer {
    pub base_url: String,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
}

impl RecordingMockSseServer {
    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.requests.lock().unwrap().clone()
    }
}

/// Spawns a local HTTP SSE mock server returning scripted OpenAI-compatible SSE turns.
/// Uses a dedicated OS thread with its own Tokio current_thread runtime so synchronous
/// callers (like `RpcFixture::recv_until_agent_end`) never starve the server under `#[tokio::test]`.
pub async fn spawn_recording_mock_sse_server(
    turns: Vec<(Duration, Vec<Value>)>,
) -> RecordingMockSseServer {
    let std_listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = std_listener.local_addr().unwrap();
    std_listener.set_nonblocking(true).unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let req_sink = requests.clone();

    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("mock sse runtime");
        rt.block_on(async move {
            let listener = TcpListener::from_std(std_listener).unwrap();
            for (delay, chunks) in turns {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut reader = BufReader::new(&mut socket);
                let mut request_line = String::new();
                let _ = reader.read_line(&mut request_line).await;
                let path = request_line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .to_owned();
                let mut headers = BTreeMap::new();
                let mut content_len = 0usize;
                loop {
                    let mut line = String::new();
                    let n = reader.read_line(&mut line).await.unwrap_or(0);
                    if n == 0 || line == "\r\n" || line == "\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        let key = k.trim().to_ascii_lowercase();
                        let val = v.trim().to_owned();
                        if key == "content-length" {
                            content_len = val.parse().unwrap_or(0);
                        }
                        headers.insert(key, val);
                    }
                }
                let mut body_bytes = vec![0u8; content_len];
                let _ = reader.read_exact(&mut body_bytes).await;
                let body = serde_json::from_slice(&body_bytes).unwrap_or(Value::Null);
                req_sink.lock().unwrap().push(RecordedRequest {
                    path,
                    headers,
                    body,
                });

                let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
                if socket.write_all(header.as_bytes()).await.is_err() {
                    continue;
                }
                for chunk in chunks {
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                    let data = format!("data: {chunk}\n\n");
                    let frame = format!("{:x}\r\n{}\r\n", data.len(), data);
                    if socket.write_all(frame.as_bytes()).await.is_err() {
                        break;
                    }
                }
                let done = "data: [DONE]\n\n";
                let done_frame = format!("{:x}\r\n{}\r\n0\r\n\r\n", done.len(), done);
                let _ = socket.write_all(done_frame.as_bytes()).await;
                let _ = socket.flush().await;
                let _ = socket.shutdown().await;
            }
        });
    });

    RecordingMockSseServer {
        base_url: format!("http://{addr}"),
        requests,
    }
}

pub struct RpcFixture {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout_rx: mpsc::Receiver<String>,
    stderr_buf: Arc<Mutex<String>>,
    _home: TempDir,
}

impl RpcFixture {
    pub fn send_json(&mut self, value: Value) {
        let stdin = self.stdin.as_mut().expect("stdin already closed");
        let line = serde_json::to_string(&value).unwrap();
        writeln!(stdin, "{line}").expect("write rpc line");
        stdin.flush().expect("flush rpc stdin");
    }

    pub fn close_stdin(&mut self) {
        self.stdin.take();
    }

    pub fn recv_json(&mut self, timeout: Duration) -> Option<Value> {
        let line = self.stdout_rx.recv_timeout(timeout).ok()?;
        serde_json::from_str(&line).ok()
    }

    pub fn recv_response(&mut self, id: &str, timeout: Duration) -> Value {
        let deadline = Instant::now() + timeout;
        loop {
            let rem = deadline
                .checked_duration_since(Instant::now())
                .expect("timed out waiting for rpc response");
            let msg = self.recv_json(rem).unwrap_or_else(|| {
                panic!(
                    "rpc stream closed before response id={id}; stderr={}",
                    self.stderr()
                )
            });
            if msg["type"] == "response" && msg["id"].as_str() == Some(id) {
                return msg;
            }
        }
    }

    pub fn recv_until_agent_end(&mut self, timeout: Duration) -> Vec<Value> {
        let deadline = Instant::now() + timeout;
        let mut out = Vec::new();
        loop {
            let rem = deadline
                .checked_duration_since(Instant::now())
                .expect("timed out waiting for agent_end");
            let msg = self.recv_json(rem).unwrap_or_else(|| {
                panic!(
                    "rpc stream closed before agent_end; events={out:?}; stderr={}",
                    self.stderr()
                )
            });
            let done = msg["type"] == "event" && msg["event"]["type"] == "agent_end";
            out.push(msg);
            if done {
                return out;
            }
        }
    }

    pub fn stderr(&self) -> String {
        self.stderr_buf.lock().unwrap().clone()
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
    }

    pub fn close_and_wait(mut self) -> ExitStatus {
        drop(self.stdin.take());
        self.child.wait().expect("wait child")
    }
}

impl Drop for RpcFixture {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn spawn_agent_fixture(args: &[&str]) -> RpcFixture {
    let ws = TempDir::new("achl-fixture-ws");
    spawn_agent_fixture_in(&ws.path, &[], args)
}

pub fn spawn_agent_fixture_in(cwd: &Path, extra_env: &[(&str, &str)], args: &[&str]) -> RpcFixture {
    let home = TempDir::new("achl-fixture-home");
    let mut cmd = Command::new(BIN);
    cmd.args(args)
        .current_dir(cwd)
        .env("HOME", &home.path)
        .env("USERPROFILE", &home.path)
        .env_remove("OPENAI_API_KEY")
        .env_remove("OPENAI_BASE_URL")
        .env_remove("AGENT_API_URL")
        .env_remove("AGENT_MODEL")
        .env_remove("AGENT_PROVIDER")
        .env_remove("AGENT_API_PROTOCOL")
        .env_remove("AGENT_BYPASS_PERMISSIONS")
        .env_remove("AGENT_PERMISSION_MODE")
        .env_remove("AGENT_TRUST_PROJECT")
        .env_remove("AGENT_PROJECT_TRUST")
        .env_remove("AGENT_MCP_SERVERS_JSON")
        .env_remove("AGENT_MODELS_JSON")
        .env_remove("AGENT_DEFER_TOOLS")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    for (k, v) in extra_env {
        cmd.env(k, v);
    }

    let mut child = cmd.spawn().expect("spawn rust-lightweight-agent fixture");
    let stdin = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");

    let (stdout_tx, stdout_rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in StdBufReader::new(stdout).lines().map_while(Result::ok) {
            if stdout_tx.send(line).is_err() {
                break;
            }
        }
    });

    let stderr_buf = Arc::new(Mutex::new(String::new()));
    let stderr_sink = stderr_buf.clone();
    std::thread::spawn(move || {
        for line in StdBufReader::new(stderr).lines().map_while(Result::ok) {
            let mut guard = stderr_sink.lock().unwrap();
            guard.push_str(&line);
            guard.push('\n');
        }
    });

    RpcFixture {
        child,
        stdin: Some(stdin),
        stdout_rx,
        stderr_buf,
        _home: home,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckVerdict {
    Pass,
    Fail,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BridgeOutcome {
    Pending,
    Verified(String),
    Incomplete(&'static str),
    Failed(&'static str),
}

#[derive(Clone, Debug)]
pub struct SnapshotRef {
    pub digest: String,
    pub files: BTreeMap<String, Vec<u8>>,
}

/// Immutable out-of-sandbox snapshot store preserving originals across repair attempts.
pub struct SnapshotStore {
    root: PathBuf,
}

impl SnapshotStore {
    pub fn new(root: PathBuf) -> Self {
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    pub fn save_immutable(&self, files: &BTreeMap<String, Vec<u8>>) -> SnapshotRef {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        for (name, bytes) in files {
            hasher.update(name.as_bytes());
            hasher.update(b"\0");
            hasher.update(&(bytes.len() as u64).to_le_bytes());
            hasher.update(bytes);
        }
        let digest: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let snap_dir = self.root.join(&digest);
        fs::create_dir_all(&snap_dir).unwrap();
        for (name, bytes) in files {
            let p = snap_dir.join(name);
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(p, bytes).unwrap();
        }
        SnapshotRef {
            digest,
            files: files.clone(),
        }
    }

    pub fn make_writable_copy(&self, snap: &SnapshotRef, dest: PathBuf) -> PathBuf {
        fs::create_dir_all(&dest).unwrap();
        for (name, bytes) in &snap.files {
            let target = dest.join(name);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(target, bytes).unwrap();
        }
        dest
    }

    pub fn read_file(&self, snap: &SnapshotRef, name: &str) -> Option<Vec<u8>> {
        fs::read(self.root.join(&snap.digest).join(name)).ok()
    }
}

/// Test-only fake isolated checker enforcing upload, scan, and exact mandatory check-ID contracts.
pub struct FakeChecker {
    required_checks: Vec<String>,
}

impl FakeChecker {
    pub fn new(required_checks: Vec<String>) -> Self {
        Self { required_checks }
    }

    pub fn verify_snapshot<F>(
        &mut self,
        snap: &SnapshotRef,
        upload_complete: bool,
        scan_passed: bool,
        eval: &mut F,
    ) -> BridgeOutcome
    where
        F: FnMut(&BTreeMap<String, Vec<u8>>) -> Vec<(String, CheckVerdict)>,
    {
        if !upload_complete {
            return BridgeOutcome::Failed("upload_interrupted");
        }
        if !scan_passed {
            return BridgeOutcome::Failed("scan_failed");
        }
        let results = eval(&snap.files);
        let mut seen = std::collections::BTreeSet::new();
        for (id, _) in &results {
            if !self.required_checks.contains(id) || !seen.insert(id.clone()) {
                return BridgeOutcome::Failed("invalid_verdict");
            }
        }
        if seen.len() != self.required_checks.len() {
            return BridgeOutcome::Failed("invalid_verdict");
        }
        for (_, verdict) in results {
            match verdict {
                CheckVerdict::Pass => {}
                CheckVerdict::Fail => return BridgeOutcome::Incomplete("check_failed"),
                CheckVerdict::Unavailable => return BridgeOutcome::Incomplete("check_unavailable"),
            }
        }
        BridgeOutcome::Verified(snap.digest.clone())
    }
}

/// Test-only trusted bridge separating RPC ACK from terminal receipt and correlated repair IDs.
pub struct FakeTrustedBridge {
    active_attempt_id: String,
    acked: bool,
    terminal_seen: bool,
    repairs_started: usize,
    seen_snapshots: std::collections::BTreeSet<String>,
    _required_checks: Vec<String>,
}

impl FakeTrustedBridge {
    pub fn new(binding: &str, required_checks: Vec<String>) -> Self {
        Self {
            active_attempt_id: format!("{binding}:primary"),
            acked: false,
            terminal_seen: false,
            repairs_started: 0,
            seen_snapshots: std::collections::BTreeSet::new(),
            _required_checks: required_checks,
        }
    }

    pub fn observe_rpc_ack(&mut self, attempt_id: &str, ok: bool) -> BridgeOutcome {
        if attempt_id != self.active_attempt_id {
            return BridgeOutcome::Failed("stale_attempt");
        }
        self.acked = ok;
        if ok {
            BridgeOutcome::Pending
        } else {
            BridgeOutcome::Failed("ack_rejected")
        }
    }

    pub fn finalize_without_terminal(&self) -> BridgeOutcome {
        if !self.terminal_seen {
            BridgeOutcome::Failed("missing_terminal")
        } else {
            BridgeOutcome::Pending
        }
    }

    pub fn observe_terminal(
        &mut self,
        attempt_id: &str,
        stop_reason: &str,
        max_turns_reached: bool,
        snapshot_id: Option<&str>,
    ) -> BridgeOutcome {
        if attempt_id != self.active_attempt_id {
            return BridgeOutcome::Failed("stale_attempt");
        }
        if !self.acked {
            return BridgeOutcome::Failed("unacked_terminal");
        }
        if self.terminal_seen {
            return BridgeOutcome::Failed("duplicate_terminal");
        }
        self.terminal_seen = true;
        if max_turns_reached {
            return BridgeOutcome::Incomplete("max_turns_reached");
        }
        if stop_reason != "stop" {
            return BridgeOutcome::Incomplete("non_terminal_stop");
        }
        match snapshot_id {
            Some(id) => {
                if !self.seen_snapshots.insert(id.to_owned()) {
                    return BridgeOutcome::Failed("duplicate_snapshot");
                }
                BridgeOutcome::Verified(id.to_owned())
            }
            None => BridgeOutcome::Failed("missing_snapshot"),
        }
    }

    pub fn start_repair(&mut self, repair_attempt_id: &str) {
        assert!(self.repairs_started == 0, "at most one repair is permitted");
        assert_ne!(
            repair_attempt_id, self.active_attempt_id,
            "repair must use a distinct host ID"
        );
        self.repairs_started += 1;
        self.active_attempt_id = repair_attempt_id.to_owned();
        self.acked = false;
        self.terminal_seen = false;
    }

    pub fn accept_event_for(&self, attempt_id: &str) -> bool {
        attempt_id == self.active_attempt_id
    }
}
