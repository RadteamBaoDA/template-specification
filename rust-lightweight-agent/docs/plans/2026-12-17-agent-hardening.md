# Agent Hardening Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Close the security, resilience and correctness gaps found after the opencode-parity + MCP work, so `rust-lightweight-agent` is safe to expose over WSS and robust in long agentic runs, without growing the binary or the dependency list.

**Architecture:** Fix every gap where all callers route through: the mock-ui request gate (one `authorize()` for HTTP and WS), `WorkspaceRoot::resolve_for_write` for the jail, `open_sse_stream_with_retry`/`pump_sse_body` for provider resilience, `Harness::run_with_loop` for history salvage, `session::save_session`/`load_session` for crash safety, `drive_rpc_session` for event ordering and background MCP attach, `McpManager`/`StdioRpc` for MCP launch and status. Remote-only policy (safe defaults, limits) lives in `parse_wss_serve` / `serve_wss`, so local `run`/`chat` keep their current behaviour.

**Tech Stack:** Rust 2024, tokio `current_thread`, tokio-tungstenite 0.30, rustls 0.23, serde_json (all present). mock-ui: Node 24 built-ins only (`node:http`, `node:crypto`, `node:fs`, `node:test`).

**Spec:** No separate spec. Requirements = the review findings A–F of 2026-12-17 (restated in the Scope Map below) + `README.md` / `ARCHITECTURE.md` of this crate. Base: `main` @ `5f32956`, branch `feat/agent-hardening`.

## Global Constraints

- No new runtime dependencies. Every task uses std, tokio (`sync`, `time`, `fs`, `process` already enabled), tokio-tungstenite config, or Node built-ins. A task that believes it needs a crate stops and asks.
- Release binary (`cargo build --release --locked`) ≤ **12,215,808 bytes** (now 11,854,848). Check after Tasks 5, 9, 15 and at the end: `wc -c < target/release/rust-lightweight-agent.exe` (Linux: no `.exe`).
- `cargo clippy --release --all-targets -- -D warnings` clean after every task.
- `cargo test --release --locked --no-fail-fast` green after every task; `--test trace_manifest` stays 14/14.
- tokio `current_thread` runtime only; no `rt-multi-thread`, no `block_in_place`.
- Windows dev host (Git Bash). Unix-only code and tests under `#[cfg(unix)]`, kept simple; Windows-only under `#[cfg(windows)]`. Symlink tests are `#[cfg(unix)]`.
- mock-ui has no `package.json`: Node built-ins only; tests run with `node --test mock-ui/server.test.mjs`. Do not read `mock-ui/.env` (secrets); `mock-ui/.env.example` may be edited.
- Model-facing tool names/params and RPC command names stay unchanged. RPC changes are additive except where a task says a field is now rejected (Tasks 4, 7).
- All commands below run from `rust-lightweight-agent/`.
- Commit per task: `fix(<area>): …` / `feat(<area>): …` / `test: …`, ending with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. **Client sends `prompt` immediately after connecting while MCP servers are still starting** — the prompt must run with MCP tools present (it waits for the pending connect, bounded by the MCP connect timeout), and `get_state`/`abort` sent before it answer immediately. Test: Task 15 `rpc_prompt_waits_for_pending_mcp_connect`.
2. **Provider fails on turn N after tools already edited files on turns 1..N-1** — the user/assistant/tool-result history of the completed turns is kept and saved, so `continue` works. Test: Task 11 `harness_keeps_completed_turns_when_provider_fails_mid_run`.
3. **Process killed while saving a session** — the old or the new file is intact, never a half file; a truncated final line (older writer, full disk) still loads. Tests: Task 13 `save_session_replaces_atomically_without_temp_leftovers`, `load_session_tolerates_truncated_last_line`.
4. **A page on another localhost port (same-site, different origin) opens a WebSocket to mock-ui** — rejected by the Origin allowlist even though it is same-site. Test: Task 1 `ws_rejects_other_localhost_origin`.
5. **Windows workspace path with spaces/non-ASCII or a `\\?\` prefix** — MCP `roots/list` URI is a valid percent-encoded `file:///C:/…`. Test: Task 17 `file_uri_percent_encodes_and_strips_verbatim_prefix`.

## Decisions

- **D-1** mock-ui token: 32 random bytes hex, generated per `createSandboxServer()` call, exposed as `srv.token`; required as `Authorization: Bearer <t>` (HTTP), `?token=<t>` (WS — browsers cannot set WS headers), and as bearer/`x-api-key` on `/mock-llm/*`. Compared with `crypto.timingSafeEqual`. (author's call)
- **D-2** mock-ui `/` embeds the token in `<meta name="mock-ui-token">`. On a loopback bind `/` is served freely (cross-origin pages cannot read it; the Host check stops DNS rebinding); on a non-loopback bind `/` itself requires `?token=` and the startup log prints the full URL. (author's call)
- **D-3** mock-ui default bind `127.0.0.1`; docker/opensandbox modes that need `host.docker.internal` on Linux set `BIND_HOST=0.0.0.0` explicitly (documented in `.env.example`). The Host-header allowlist applies only on loopback binds. Extra origins via `MOCK_UI_ALLOWED_ORIGINS` (comma list). (author's call)
- **D-4** mock-ui request bodies use a strict key allowlist; unknown keys → 400. `uvxCmd`, `graphifyPackage`, `workspacesDir` are server config only. `repoUrl` must be `https://`; branch `^[A-Za-z0-9][A-Za-z0-9._/-]{0,199}$` without `..`; `git clone … -- <url> <dir>`. (author's call)
- **D-5** Remote-safe defaults are applied in `parse_wss_serve` (CLI), not in `HarnessConfig::default()`: permission `ask`, project trust `ask`, and `--bypass-permissions` no longer implies trust for `wss-serve`. Explicit flags/env (`--permission-mode`, `AGENT_PERMISSION_MODE`, `--project-trust`, `AGENT_PROJECT_TRUST`, `--trust`) still win. Local `run`/`chat` unchanged. (author's call: library callers and existing tests keep explicit control)
- **D-6** `set_model`: client `baseUrl` / `apiKeyEnv` are accepted only when absent or equal to the catalog entry for that model id; otherwise error `baseUrl and apiKeyEnv are server-configured`. Model ids not in the catalog keep the current base URL and key. (author's call)
- **D-7** WSS limits defaults: `max_connections` 8, `handshake_timeout` 10 s (TLS + WS upgrade), `idle_timeout` 15 min (no inbound or outbound frame), `max_message_size` = `max_frame_size` = 8 MiB. Flags `--max-connections`, `--idle-timeout-secs`. Over-limit TCP connections are dropped before TLS. (author's call)
- **D-8** Provider timeouts: new `connect_timeout` (TCP + TLS, default 15 s, env `AGENT_CONNECT_TIMEOUT_SECS`); existing `timeout` (120 s) now also bounds the wait for response headers; new `stream_idle_timeout` (gap between body reads, default 300 s, env `AGENT_STREAM_IDLE_TIMEOUT_SECS`). (author's call)
- **D-9** Retry: statuses 408, 429, 500, 502, 503, 504, 529 and transport errors before the body; `retry-after-ms` then `retry-after` (delta-seconds); a hint above 60 s returns the error without retrying; otherwise wait `max(hint, 400 ms · 2^min(n,3))`; no jitter (single client). No retry once SSE events were emitted. (author's call)
- **D-10** Thinking signature stored as `Block::Thinking` metadata key `thinkingSignature` (pi field name); `redacted_thinking` stored as `Block::Thinking { thinking: "", metadata: {"redactedData": <data>} }`. Replayed to Anthropic only when the request has thinking enabled and the block is signed or redacted. One thinking block per message (ceiling: interleaved-thinking beta). (author's call)
- **D-11** On provider `Err`, the harness keeps the longest prefix of the run's emitted messages in which every assistant `ToolCall` has its `ToolResult`. (author's call)
- **D-12** Mid-run compaction: a mechanism exists (`session::compact_messages`, `Harness::compact*`, pre-run auto-compaction at `src/harness.rs:1091-1099`), so mid-run compaction is implemented in `HarnessLoopHost::prepare_next_turn` with the deterministic summarizer (no extra model call inside the loop); after the run the harness re-compacts its own history so persisted and next-run context agree. (author's call)
- **D-13** Sessions: atomic rewrite (temp file in the same dir + `sync_all` + `rename`, plus parent-dir fsync on Unix), not append-only. RPC `save_session`/`load_session` `path` is a bare file name under the sessions dir (`dirname(--session)` else `<agent_dir | ~/.agent>/sessions`). (author's call)
- **D-14** `agent_end` is withheld by the event forwarder and emitted by `drive_rpc_session` after the harness is back in `idle` and `cached_snapshot` is refreshed.
- **D-15** Background MCP: `drive_rpc_session` owns a `JoinHandle<McpManager>`; it attaches as soon as ready while idle; a `prompt` that arrives first awaits it (select with the session cancel). An event `{"type":"mcp_ready","servers":[…],"diagnostics":[…]}` is emitted on attach. (author's call)
- **D-16** Secret env: keep the substring list, add whole-token matches (`_`-separated) for `PAT`, `AUTH`, `COOKIE`, `PRIVATE`. `SESSION` is **not** added. (author's call)
- **D-17** Windows stdio MCP: resolve a bare command through `PATH` × `PATHEXT` in-process and spawn the full path; Rust std (≥1.77.2; toolchain is 1.100) escapes `.cmd`/`.bat` args or refuses unsafe ones, so no `cmd /C` string building. (author's call)

## Anti-goals (declined)

- **AR-1** Append-only session journal — atomic rewrite fixes crash safety with less code; ceiling: O(history) write per save, revisit if sessions exceed ~10 MB.
- **AR-2** Retrying after SSE events were emitted (incl. mid-stream Anthropic `overloaded_error` events) — the UI already rendered partial output; the error surfaces and `continue` resumes. HTTP 529 before the body *is* retried.
- **AR-3** HTTP-date `Retry-After` — needs a date parser; falls back to backoff.
- **AR-4** `SESSION` as a secret word — would hide `DBUS_SESSION_BUS_ADDRESS` / `XDG_SESSION_*` that desktop tooling needs.
- **AR-5** Changing `HarnessConfig::default()` permission/trust — see D-5.
- **AR-6** TLS for the mock-ui dev server — loopback by default + token is enough for a dev harness.

## Scope Map

| Item | Task |
|---|---|
| A mock-ui bind/token/Origin/WS hijack | 1 |
| A mock-ui arg injection, `workspacesDir`, rm outside root | 2 |
| E bypass + auto-trust defaults for WSS | 3 |
| E `set_model` base_url exfil | 4 |
| E WSS conn/frame/handshake/idle limits | 5 |
| E dangling-symlink write escape | 6 |
| E session path confinement | 7 |
| B connect + idle-stream timeouts | 8 |
| B retries, `Retry-After`, overloaded | 9 |
| B thinking `signature_delta` | 10 |
| B keep history on provider `Err` | 11 |
| B mid-run compaction (mechanism exists) | 12 |
| C atomic session + tolerant load | 13 |
| D `agent_end` / `get_state` race, flaky test | 14 |
| F MCP background attach, `stream()` cancel re-check | 15 |
| F `server_statuses` stale tools, stdio diagnostics lost | 16 |
| F `*_PAT` env filter, Windows `npx`/`.cmd`, stdio `cwd`, `file_uri` | 17 |
| F ProductAdapter `canonical_tool_name` | 18 |

---

## Tasks

### Task 1: mock-ui request gate — loopback bind, per-start token, Origin/Host allowlist

**Files:**
- Modify: `mock-ui/server.mjs:81` (`HOST` default), `:1313-1338` (`createSandboxServer` state + token), `:1825-1921` (HTTP handler), `:1923-1953` (`upgrade` handler), `:1958-1965` (`listen` result), `:2010-2030` (startup log)
- Modify: `mock-ui/index.html:392` (WS URL), fetch call sites `:815`, `:822`, `:833`, `:869`, `:906`, `:973`
- Modify: `mock-ui/e2e-test.mjs`, `mock-ui/e2e-interactions.mjs`, `mock-ui/e2e-graphify-mcp.mjs` (send `srv.token`; `TestWsClient` adds `?token=`)
- Modify: `mock-ui/.env.example` (`BIND_HOST=127.0.0.1` + comment on docker), `README.md` mock-ui paragraph (`:154`)
- Create: `mock-ui/server.test.mjs`

**Interfaces:**
- Produces: `createSandboxServer(opts)` return value gains `token: string`; `listen()` resolves `{ port, host }` with `host` defaulting to `"127.0.0.1"`.
- Produces (module-private): `function authorize(req, url, { token, port, loopback, allowedOrigins }) -> { ok: true } | { ok: false, status: 401|403, error: string }` — the only gate, called first in the HTTP handler and in `upgrade`.
- Produces: `startSandbox` passes the UI token as `OPENAI_API_KEY` whenever the effective `apiUrl` is the built-in mock (`defaultMockBase`, `server.mjs:1495-1498`), so the agent authenticates to `/mock-llm/*` (D-1). `state.token` (the agent's `SANDBOX_TOKEN`) is unrelated and unchanged.

- [ ] **Step 1: Write the failing tests** in `mock-ui/server.test.mjs` (`node:test` + `node:assert/strict`; each test starts `createSandboxServer({ port: 0, sandboxMode: "local" })` and closes it in `finally`):

```js
test("binds loopback by default", async () => { const { host } = await srv.listen(); assert.equal(host, "127.0.0.1"); });
test("api requires token", async () => {
  assert.equal((await fetch(`${base}/api/status`)).status, 401);
  assert.equal((await fetch(`${base}/api/status`, auth)).status, 200);           // auth = { headers: { Authorization: `Bearer ${srv.token}` } }
});
test("token compare rejects wrong token of equal length", ...)                   // 401
test("rejects foreign Origin even with token", ...)                              // Origin: http://evil.example -> 403
test("rejects foreign Host (DNS rebinding)", ...)                                // raw http.request with Host: evil.example:<port> -> 403
test("mock-llm requires token as bearer or x-api-key", ...)                      // POST /mock-llm/v1/chat/completions: none -> 401; Bearer -> 200; x-api-key -> 200 on /mock-llm/v1/messages
test("index embeds token meta on loopback bind", ...)                            // GET / -> 200, body includes `content="${srv.token}"`
test("ws upgrade needs token and allowed origin", ...)                           // raw upgrade via net.connect: no token -> "HTTP/1.1 401"; ?token=ok + Origin http://127.0.0.1:<port> -> "HTTP/1.1 101"
test("ws_rejects_other_localhost_origin", ...)                                   // ?token=ok + Origin http://localhost:9999 -> "HTTP/1.1 403"
test("non-loopback bind requires token for index", ...)                          // createSandboxServer({ port: 0, bindHost: "0.0.0.0" }): GET / -> 401; GET /?token=… -> 200
```

- [ ] **Step 2: Run to verify failure**

Run: `node --test mock-ui/server.test.mjs`
Expected: FAIL (`srv.token` undefined, `/api/status` returns 200 without token).

- [ ] **Step 3: Implement the gate in `mock-ui/server.mjs`**

`HOST = process.env.BIND_HOST ?? "127.0.0.1"`. Token per D-1 (`crypto.randomBytes(32).toString("hex")`), `timingSafeEqual` on equal-length buffers. Allowed origins: `http://127.0.0.1:<port>`, `http://localhost:<port>`, `http://[::1]:<port>` plus `MOCK_UI_ALLOWED_ORIGINS`; a missing `Origin` is allowed (non-browser clients) but any present Origin must match. Host allowlist (same three hosts with `:<port>`) only when `bindHost` is loopback. Token sources: `Authorization: Bearer`, `x-api-key` (mock-llm only), `?token=` (WS and `/` only). `/` serves `index.html` with `<meta name="mock-ui-token" content="…">` injected before `</head>`. Rejected upgrades write `HTTP/1.1 <status> …\r\n\r\n` and destroy the socket. In `index.html`: read the meta once; one `api(url, opts)` wrapper adds the bearer header and replaces the six `fetch(` calls; WS URL gets `?token=${encodeURIComponent(TOKEN)}`. Startup log prints `http://<host>:<port>/` (loopback) or `…/?token=<t>` (non-loopback). e2e scripts pass `srv.token`.

- [ ] **Step 4: Run to verify pass**

Run: `node --test mock-ui/server.test.mjs` → all PASS. Run: `node mock-ui/e2e-test.mjs` only if Docker is available (it uses `bindHost: "0.0.0.0"` explicitly); otherwise `node mock-ui/e2e-interactions.mjs` (local mode) → exits 0.

- [ ] **Step 5: Commit**

```bash
git add mock-ui/server.mjs mock-ui/index.html mock-ui/e2e-*.mjs mock-ui/server.test.mjs mock-ui/.env.example README.md
git commit -m "fix(mock-ui): loopback bind, per-start token and origin/host allowlist on http and ws"
```

### Task 2: mock-ui input validation — no client-controlled executables, confined workspaces

**Files:**
- Modify: `mock-ui/server.mjs:89-104` (`execFileAsync`), `:106-111` (`repoSlugFromUrl`), `:133-209` (`prepareRepoWorkspace`), `:1425-1490` (`startSandbox` repo branch), `:1840-1851` (`/api/repo/prepare`), `:1858-1863` (`/api/sandbox/start`), `:1878-1892` (`/api/workspace/file`)
- Test: `mock-ui/server.test.mjs`

**Interfaces:**
- Consumes: Task 1 gate (tests send the token).
- Produces (exported for tests): `validateRepoRequest(body: object) -> { repoUrl: string, branch: string, indexWithGraphify: boolean, forceReindex: boolean }` (throws `Error` with `.status = 400`); `confinedChild(rootDir: string, name: string) -> string` (absolute path, throws 400 when `name` is not `^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$` or the realpath of its parent is not `rootDir`'s realpath).
- Changes: `prepareRepoWorkspace({ repoUrl, branch, indexWithGraphify, forceReindex })` — `workspacesDir`, `uvxCmd`, `graphifyPackage` parameters removed; always `getRuntimeConfig()` values.

- [ ] **Step 1: Write the failing tests**

```js
test("validateRepoRequest rejects option and non-https urls", () => {
  for (const repoUrl of ["--upload-pack=touch /tmp/x", "file:///etc", "ext::sh -c id", "git@github.com:a/b", "https://"])
    assert.throws(() => validateRepoRequest({ repoUrl }), { status: 400 });
});
test("validateRepoRequest rejects bad branch", () => {
  for (const branch of ["-x", "a..b", "a b", "x;rm"]) assert.throws(() => validateRepoRequest({ repoUrl: "https://h/o/r", branch }), { status: 400 });
});
test("validateRepoRequest rejects unknown keys", () => {
  for (const k of ["uvxCmd", "graphifyPackage", "workspacesDir"]) assert.throws(() => validateRepoRequest({ repoUrl: "https://h/o/r", [k]: "x" }), /unknown field/);
});
test("confinedChild refuses traversal", () => {
  for (const n of ["..", ".", "../x", "a/b", ".git"]) assert.throws(() => confinedChild(root, n), { status: 400 });
  assert.equal(confinedChild(root, "o-r"), path.join(fs.realpathSync(root), "o-r"));
});
test("POST /api/repo/prepare with injected url returns 400 and spawns nothing", ...)   // body { repoUrl: "--upload-pack=x" } -> 400
test("POST /api/sandbox/start rejects unknown keys", ...)                              // body { workspacesDir: "/" } -> 400
test("workspace file read refuses symlink escape", { skip: process.platform === "win32" }, ...) // symlink ws/link -> /etc/hosts -> 403
```

- [ ] **Step 2: Run to verify failure**

Run: `node --test mock-ui/server.test.mjs` → FAIL (`validateRepoRequest` is not exported).

- [ ] **Step 3: Implement**

Rules per D-4. `repoSlugFromUrl` result goes through `confinedChild(rootDir, slug)` before any `fs.rmSync`/clone. Clone args: `["clone", "--depth", "1", ...(branch ? ["--branch", branch] : []), "--", repoUrl, repoDir]`. Graphify index/serve args use only `cfg.graphifyUvxCmd`/`cfg.graphifyPackage`. `execFile` keeps `shell: false` (default; add an explicit `shell: false` so a future `opts` cannot flip it). `/api/sandbox/start` key allowlist = the keys `index.html:833-860` and the e2e scripts send (`mode, workspaceSource, repoUrl, branch, indexWithGraphify, forceReindex, apiProtocol, apiUrl, apiKey, modelId, provider, thinkingLevel, temperature, maxTokens, contextWindow, modelsJson, permissionMode, projectTrust, deferTools, nonInteractive, noMcp, maxTurns`). `/api/workspace/file`: `fs.realpathSync` both base and target, compare with `path.relative` (no `..`, not absolute).

- [ ] **Step 4: Run to verify pass**

Run: `node --test mock-ui/server.test.mjs` → PASS.

- [ ] **Step 5: Commit**

```bash
git add mock-ui/server.mjs mock-ui/server.test.mjs
git commit -m "fix(mock-ui): validate repo requests, drop client-controlled executables, confine workspace paths"
```

### Task 3: wss-serve remote-safe permission and trust defaults

**Files:**
- Modify: `src/cli.rs:600-680` (`parse_common` env handling), `:886-898` (flags), `:914-916` (bypass ⇒ trust), `:1140-1188` (`parse_wss_serve`), help text `:127-129`
- Modify: `README.md:83`, `README.md:158`
- Test: `tests/cli_wss_e2e.rs`

**Interfaces:**
- Produces: `CommonOptions` gains `permission_explicit: bool`, `trust_explicit: bool` (set when the flag or env var supplied the value; `--trust`/`--untrusted`/`AGENT_TRUST_PROJECT` count as trust-explicit). `parse_common` no longer sets `trust_override` from bypass itself; it returns `explicit_bypass: bool` and each subcommand applies the old rule except `wss-serve`.
- Produces: `pub fn parse_args(args: &[String]) -> Result<Command, String>` is the existing entry (`cli.rs:~185`); tests read `Command::WssServe { harness, .. }`.

- [ ] **Step 1: Write the failing tests** (pure parsing; set no env vars, use a token/cert path that need not exist because parsing does not read them)

```rust
#[test]
fn wss_serve_defaults_to_ask_and_untrusted_workspace() {
    let Command::WssServe { harness, .. } = parse_args(&args("wss-serve --api-url http://x --tls-cert c --tls-key k --token-file t")).unwrap() else { panic!() };
    assert_eq!(harness.permission_mode, PermissionMode::Ask);
    assert_eq!(harness.default_project_trust, DefaultProjectTrust::Ask);
    assert_eq!(harness.trust_override, None);
}
#[test]
fn wss_serve_bypass_flag_does_not_auto_trust() {
    // "--bypass-permissions" -> permission_mode Bypass, trust_override None
}
#[test]
fn wss_serve_explicit_trust_and_mode_win() {
    // "--permission-mode auto-edit --trust" -> AutoEdit, trust_override Some(true)
}
#[test]
fn run_keeps_bypass_and_auto_trust_defaults() {
    // "run --api-url http://x hi" -> Bypass; "run --bypass-permissions" -> trust_override Some(true)
}
```

Env-dependent parsing: these tests must not run with `AGENT_PERMISSION_MODE`/`AGENT_PROJECT_TRUST` set; guard with `assert!(std::env::var_os("AGENT_PERMISSION_MODE").is_none())` at the top of each.

- [ ] **Step 2: Run to verify failure**

Run: `cargo test --release --locked --test cli_wss_e2e wss_serve_` → FAIL (mode is `Bypass`).

- [ ] **Step 3: Implement** per D-5 in `parse_wss_serve`: `if !common.permission_explicit { harness.permission_mode = PermissionMode::Ask }`, `if !common.trust_explicit { harness.default_project_trust = DefaultProjectTrust::Ask }`; do not apply bypass ⇒ trust. Help text: `(default: bypass; wss-serve: ask)` and same for trust.

- [ ] **Step 4: Run to verify pass**

Run: `cargo test --release --locked --test cli_wss_e2e && cargo test --release --locked --test interactions_permissions` → PASS (the RPC permission tests build `HarnessConfig` directly and are unaffected).

- [ ] **Step 5: Commit**

```bash
git add src/cli.rs README.md tests/cli_wss_e2e.rs
git commit -m "fix(wss): default remote sessions to ask mode and untrusted workspace"
```

### Task 4: `set_model` cannot redirect the provider or read arbitrary env keys

**Files:**
- Modify: `src/wss_stream.rs:1045-1108` (`RpcCommand::SetModel` handler)
- Test: `tests/interactions_permissions.rs` (WSS RPC tests over `serve_wss`; reuse `build_ephemeral_tls` `:207` and `spawn_mock_sse_server` `:69`). The chat `/model` path (`src/cli.rs:1545-1580`) is local and stays unchanged.

**Interfaces:**
- Produces: `fn checked_model_spec(catalog: &[ModelSpec], current: &ModelSpec, req: SetModelRequest) -> Result<ModelSpec, String>` in `src/wss_stream.rs` (private), where `SetModelRequest` holds the `SetModel` fields minus `id`. Error text exactly `baseUrl and apiKeyEnv are server-configured`.

- [ ] **Step 1: Write the failing tests**

```rust
#[tokio::test]
async fn set_model_rejects_client_base_url() {
    // RPC {"type":"set_model","modelId":"mock","baseUrl":"https://evil.example"} -> success:false, error == "baseUrl and apiKeyEnv are server-configured"
    // then get_state -> model unchanged
}
#[tokio::test]
async fn set_model_rejects_client_api_key_env() { /* "apiKeyEnv":"AWS_SECRET_ACCESS_KEY" -> same error */ }
#[tokio::test]
async fn set_model_accepts_catalog_values() { /* baseUrl equal to catalog entry -> success:true */ }
```

- [ ] **Step 2: Run** `cargo test --release --locked --test interactions_permissions set_model_` → FAIL.

- [ ] **Step 3: Implement** D-6 in `checked_model_spec`; the handler calls it before `harness.set_model`. `provider`, `apiProtocol`, `contextWindow`, `maxTokens` overrides keep today's behaviour.

- [ ] **Step 4: Run** the same command → PASS.

- [ ] **Step 5: Commit**

```bash
git add src/wss_stream.rs tests/interactions_permissions.rs
git commit -m "fix(rpc): set_model takes base url and key env from server config only"
```

### Task 5: WSS connection, frame, handshake and idle limits

**Files:**
- Modify: `src/wss_stream.rs:181-188` (`WssServerConfig`), `:244-432` (`serve_wss` accept loop + per-connection task)
- Modify: `src/cli.rs:1140-1188` (`--max-connections`, `--idle-timeout-secs`), help text
- Modify: every `WssServerConfig { … }` literal in `tests/cli_wss_e2e.rs` and `tests/interactions_permissions.rs` gains `limits: WssLimits::default()` (`grep -n "WssServerConfig {" tests/*.rs`)
- Test: `tests/cli_wss_e2e.rs`

**Interfaces:**
- Produces:

```rust
#[derive(Clone, Debug)]
pub struct WssLimits {
    pub max_connections: usize,       // 8
    pub handshake_timeout: Duration,  // 10 s, TLS accept + WS upgrade
    pub idle_timeout: Duration,       // 15 min, reset by any inbound or outbound frame
    pub max_message_size: usize,      // 8 MiB
    pub max_frame_size: usize,        // 8 MiB
}
impl Default for WssLimits { … }
pub struct WssServerConfig { …, pub limits: WssLimits }
```

- [ ] **Step 1: Write the failing tests** (reuse the rustls client setup of `wss_stream_e2e_skills_tools_and_live_deltas`, `tests/cli_wss_e2e.rs:356-430`)

```rust
#[tokio::test]
async fn wss_rejects_connections_over_limit() {
    // limits.max_connections = 1; conn1 authenticates; conn2 connect -> Err within 2 s;
    // drop conn1, sleep 100 ms; conn3 -> Ok
}
#[tokio::test]
async fn wss_handshake_timeout_drops_silent_client() {
    // limits.handshake_timeout = 200 ms; raw TcpStream sends nothing; read -> Ok(0) within 1 s
}
#[tokio::test]
async fn wss_idle_timeout_closes_session() {
    // limits.idle_timeout = 300 ms; authenticated, silent; next() -> Close frame or None within 2 s
}
#[tokio::test]
async fn wss_rejects_oversize_message() {
    // limits.max_message_size = 1024; send 2048-byte text -> stream ends (Close 1009 or Err) within 2 s
}
```

- [ ] **Step 2: Run** `cargo test --release --locked --test cli_wss_e2e wss_` → FAIL (no `limits` field).

- [ ] **Step 3: Implement**

`Arc<tokio::sync::Semaphore>`; `try_acquire_owned()` right after `accept()`; on `Err` drop the TCP stream; the permit moves into the connection task. `tokio::time::timeout(limits.handshake_timeout, async { tls accept; accept_hdr_async_with_config(tls, cb, Some(cfg)) })`. `cfg` from `WebSocketConfig::default()` with `max_message_size`/`max_frame_size` set (builder methods or fields, whichever tungstenite 0.30 exposes). Idle: one `tokio::time::Sleep` pinned in the connection loop, `reset(Instant::now() + idle)` on every inbound frame and every outbound line; on fire → `conn_cancel.cancel()` and close. CLI flags map onto `WssLimits`.

- [ ] **Step 4: Run** `cargo test --release --locked --test cli_wss_e2e` → PASS. Check binary size.

- [ ] **Step 5: Commit**

```bash
git add src/wss_stream.rs src/cli.rs tests/cli_wss_e2e.rs
git commit -m "feat(wss): connection cap, handshake/idle timeouts and frame size limits"
```

### Task 6: Workspace jail refuses writes through dangling or escaping symlinks

**Files:**
- Modify: `src/tools/path.rs:82-101` (`resolve_for_write`)
- Test: `tests/tool_parity.rs` (next to the existing `#[cfg(unix)]` cases at `:684`, `:791`)

**Interfaces:**
- Produces: unchanged signature `pub fn resolve_for_write(&self, raw: &str) -> Result<PathBuf, String>`; new error text `Access denied: {path} is a symlink whose target cannot be resolved` for dangling links. All writers (`write`, `edit` new-file path, plan files, spill) route through it.

- [ ] **Step 1: Write the failing tests**

```rust
#[cfg(unix)]
#[test]
fn write_refuses_dangling_symlink_to_outside() {
    // ws/link -> <outside>/new.txt (does not exist); write {path:"link"} -> Err containing "symlink";
    // assert !outside/new.txt exists
}
#[cfg(unix)]
#[test]
fn write_refuses_dangling_dir_symlink_component() {
    // ws/d -> <outside>/missing_dir ; write {path:"d/x.txt"} -> Err; outside/missing_dir not created
}
#[cfg(unix)]
#[test]
fn write_through_inside_symlink_still_works() {
    // ws/l -> ws/real.txt (exists) ; write {path:"l"} -> Ok, real.txt updated
}
```

- [ ] **Step 2: Run** `cargo test --release --locked --test tool_parity write_` → the two refuse tests FAIL (file created outside).

- [ ] **Step 3: Implement** — walk up with `fs::symlink_metadata(probe).is_err()` instead of `probe.exists()` (lstat, does not follow); at the first existing component call `fs::canonicalize`; a canonicalize error on an existing-by-lstat path means a dangling link → the new error; the canonical ancestor must pass `ensure_inside`. Add `// ponytail: check-then-write TOCTOU remains; openat2/O_NOFOLLOW if the sandbox shares the workspace with hostile processes`.

- [ ] **Step 4: Run** `cargo test --release --locked --test tool_parity && cargo test --release --locked --test code_tools` → PASS.

- [ ] **Step 5: Commit**

```bash
git add src/tools/path.rs tests/tool_parity.rs
git commit -m "fix(tools): refuse writes through dangling or escaping symlinks"
```

### Task 7: RPC session file names stay inside the sessions directory

**Files:**
- Modify: `src/harness.rs:816-843` (add resolver next to `save_session` / `load_session_from`)
- Modify: `src/wss_stream.rs:1159-1189` (`SaveSession` / `LoadSession` handlers)
- Test: `tests/harness_e2e.rs`

**Interfaces:**
- Produces: `impl Harness { pub fn sessions_dir(&self) -> Option<PathBuf>; pub fn resolve_rpc_session_path(&self, name: Option<&str>) -> Result<PathBuf, String> }`.
  `None` → `config.session_path` (operator-chosen) or `Err("No session path configured")`. `Some(n)` → `n` must match `^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$`, contain no `..`; result `sessions_dir()/n`; if the file exists, its canonical path must start with the canonical `sessions_dir()`. Error text `Invalid session name {n:?}: use a bare file name`.
- `Harness::save_session(Option<&Path>)` / `load_session_from(&Path)` stay for CLI/library callers; only the RPC handlers switch to the resolver.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn rpc_session_names_are_confined() {
    // harness with session_path = tmp/sessions/main.jsonl
    for bad in ["..", "../x", "/etc/passwd", r"C:\x", "a/b", ".hidden", ""] {
        assert!(harness.resolve_rpc_session_path(Some(bad)).is_err(), "{bad}");
    }
    assert_eq!(harness.resolve_rpc_session_path(Some("s1.jsonl")).unwrap(), tmp.join("sessions").join("s1.jsonl"));
    assert_eq!(harness.resolve_rpc_session_path(None).unwrap(), tmp.join("sessions/main.jsonl"));
}
#[cfg(unix)]
#[test]
fn rpc_session_symlink_out_of_dir_refused() { /* sessions/evil -> /etc/hosts ; Some("evil") -> Err */ }
```

- [ ] **Step 2: Run** `cargo test --release --locked --test harness_e2e rpc_session_` → FAIL (method missing).

- [ ] **Step 3: Implement** per the interface; `sessions_dir()` = `session_path.parent()` else `agent_dir.or(home/.agent)/sessions` (reuse the home lookup used by `ProjectTrustStore::default_store`, `src/agent/trust.rs:125-131`). RPC handlers call the resolver and return its error via `send_err`.

- [ ] **Step 4: Run** `cargo test --release --locked --test harness_e2e && cargo test --release --locked --test cli_wss_e2e` → PASS.

- [ ] **Step 5: Commit**

```bash
git add src/harness.rs src/wss_stream.rs tests/harness_e2e.rs
git commit -m "fix(rpc): confine save_session/load_session to the sessions directory"
```

### Task 8: Provider connect, response-header and idle-stream timeouts

**Files:**
- Modify: `src/provider.rs:142-163` (`OpenAiCompatibleConfig`), `:164-187` (`new`), `:244-253` (env parsing next to `AGENT_TIMEOUT_SECS`), `:600-646` (`try_open_once`), `:649-700` (`connect_and_send` connect + TLS), `:757-840` (`pump_sse_body`, `read_line_cancellable`, `read_exact_cancellable`)
- Modify: `README.md` env table (two new env vars)
- Create: `tests/provider_resilience.rs`

**Interfaces:**
- Produces: `OpenAiCompatibleConfig { …, pub connect_timeout: Duration /* 15 s */, pub stream_idle_timeout: Duration /* 300 s */ }`; env `AGENT_CONNECT_TIMEOUT_SECS`, `AGENT_STREAM_IDLE_TIMEOUT_SECS` (integer ≥1, same error style as `AGENT_TIMEOUT_SECS`).
- Changes: `read_line_cancellable` / `read_exact_cancellable` gain `limit: Duration`; timeout error texts exactly `Provider response timed out after {n}s` (headers) and `Provider stream idle for {n}s` (body). Header timeout is retryable `(true, …)`; idle timeout ends the stream with the existing `error` event path (`provider.rs:398-423`).

- [ ] **Step 1: Write the failing tests** in `tests/provider_resilience.rs` (one raw `TcpListener` mock per test; helper `fn provider(base: String, f: impl FnOnce(&mut OpenAiCompatibleConfig)) -> OpenAiCompatibleProvider`; drain with `while rx.recv().await.is_some() {}` then `rx.result().await`)

```rust
#[tokio::test]
async fn header_wait_times_out() {
    // server reads request, never writes; cfg.timeout = 300 ms, max_retries = 0
    // provider.stream(...) -> Err containing "Provider response timed out"; elapsed < 1500 ms
}
#[tokio::test]
async fn idle_stream_times_out() {
    // server sends 200 headers + one OpenAI delta chunk, then stalls; stream_idle_timeout = 300 ms
    // final message stop_reason == StopReason::Error, metadata["errorMessage"] contains "idle"; elapsed < 1500 ms
}
#[tokio::test]
async fn slow_but_steady_stream_is_not_cut() {
    // 5 chunks 150 ms apart, stream_idle_timeout = 300 ms -> stop_reason Stop, text == concatenation
}
```

- [ ] **Step 2: Run** `cargo test --release --locked --test provider_resilience` → FAIL (fields missing; header wait hangs → guard each test with `tokio::time::timeout(5 s, …)` so failure is a timeout, not a hang).

- [ ] **Step 3: Implement** D-8: `connect_timeout` replaces `config.timeout` at the TCP connect and TLS handshake (`provider.rs:656-663`, `:690-697`); `config.timeout` wraps the status line + header reads; `stream_idle_timeout` wraps each read in `pump_sse_body`.

- [ ] **Step 4: Run** `cargo test --release --locked --test provider_resilience && cargo test --release --locked --test harness_e2e` → PASS.

- [ ] **Step 5: Commit**

```bash
git add src/provider.rs tests/provider_resilience.rs README.md
git commit -m "feat(provider): connect, response-header and idle-stream timeouts"
```

### Task 9: Provider retry policy — Retry-After, 529 overloaded, 408

**Files:**
- Modify: `src/provider.rs:542-598` (`open_sse_stream_with_retry`), `:600-646` (`try_open_once` header scan)
- Test: `tests/provider_resilience.rs`

**Interfaces:**
- Consumes: Task 8 mock helpers.
- Produces: `try_open_once` returns `(status: u16, chunked: bool, retry_after: Option<Duration>, reader)`; private `fn parse_retry_after(name: &str, value: &str) -> Option<Duration>` (`retry-after-ms` → millis, `retry-after` → integer seconds; anything else `None`); `const MAX_RETRY_AFTER: Duration = Duration::from_secs(60)`; retryable set `408 | 429 | 500 | 502 | 503 | 504 | 529`.

- [ ] **Step 1: Write the failing tests** (mock counts accepted connections)

```rust
#[tokio::test]
async fn retries_429_honoring_retry_after() {
    // resp1: 429 + "retry-after: 1"; resp2: 200 SSE "ok". max_retries 3.
    // text == "ok"; connections == 2; 1000 ms <= elapsed < 3000 ms
}
#[tokio::test]
async fn retry_after_ms_preferred() {
    // resp1: 503 + "retry-after-ms: 50" + "retry-after: 30"; resp2: 200 -> ok; elapsed < 1500 ms
}
#[tokio::test]
async fn retries_529_overloaded() { /* 529 then 200 -> ok; connections == 2 */ }
#[tokio::test]
async fn retry_after_above_cap_fails_fast() {
    // 429 + "retry-after: 120" -> Err containing "Provider HTTP 429"; connections == 1; elapsed < 1000 ms
}
#[tokio::test]
async fn non_retryable_400_fails_once() { /* 400 -> Err; connections == 1 */ }
#[tokio::test]
async fn cancel_during_retry_wait_aborts() { /* 429 retry-after: 5; cancel at 100 ms -> Err "Operation aborted" within 500 ms */ }
```

- [ ] **Step 2: Run** `cargo test --release --locked --test provider_resilience retr` → FAIL (529 not retried; retry-after ignored).

- [ ] **Step 3: Implement** D-9. Delay = `max(hint, backoff)`; hint > `MAX_RETRY_AFTER` → return the HTTP error immediately. Waiting stays in the existing cancel-aware `select!` (`provider.rs:585-590`).

- [ ] **Step 4: Run** `cargo test --release --locked --test provider_resilience` → PASS. Check binary size.

- [ ] **Step 5: Commit**

```bash
git add src/provider.rs tests/provider_resilience.rs
git commit -m "feat(provider): honor Retry-After and retry 408/529 overloaded responses"
```

### Task 10: Anthropic thinking signatures captured and replayed

**Files:**
- Modify: `src/provider.rs:903-950` (`StreamAccumulator` fields), `:1146-1210` (`content_block_start`: `thinking`, new `redacted_thinking`), `:1211-1265` (`content_block_delta`: new `signature_delta`), `:1423-1450` (`partial_message` puts metadata on `Block::Thinking`), `:1737-1758` (`build_anthropic_payload` assistant branch)
- Test: `tests/harness_e2e.rs` (Anthropic mock pattern at `:414-430`)

**Interfaces:**
- Produces: `Block::Thinking` metadata keys `thinkingSignature: String` and `redactedData: String` (D-10). `build_anthropic_payload` emits, first in the assistant content, `{"type":"thinking","thinking":…,"signature":…}` or `{"type":"redacted_thinking","data":…}` only when `thinking_level != "off"`; unsigned thinking (e.g. from OpenAI reasoning) is never sent to Anthropic.

- [ ] **Step 1: Write the failing tests**

```rust
#[tokio::test]
async fn anthropic_thinking_signature_round_trips() {
    // turn 1 SSE: message_start; content_block_start{index0,type:thinking}; thinking_delta "plan";
    //   signature_delta{"signature":"sig-abc"}; content_block_stop; tool_use read a.txt; message_delta stop_reason tool_use; message_stop
    // turn 2: text "done". thinking_level "medium".
    // assistant message in harness.messages(): Block::Thinking metadata["thinkingSignature"] == "sig-abc"
    // recorded request 2: messages[1].content[0] == {"type":"thinking","thinking":"plan","signature":"sig-abc"}
}
#[tokio::test]
async fn anthropic_redacted_thinking_round_trips() {
    // content_block_start{type:"redacted_thinking","data":"ENC"} -> request 2 content[0] == {"type":"redacted_thinking","data":"ENC"}
}
#[tokio::test]
async fn unsigned_thinking_not_sent_to_anthropic() {
    // history assistant with Block::Thinking (no signature) -> request has no "thinking" content block
}
```

- [ ] **Step 2: Run** `cargo test --release --locked --test harness_e2e anthropic_` → FAIL (thinking dropped on replay).

- [ ] **Step 3: Implement** — accumulator gains `thinking_signature: Option<String>`, `redacted: Option<String>`; `partial_message` copies them into the block metadata. `// ponytail: one thinking block per message; interleaved-thinking beta needs per-index buffers`.

- [ ] **Step 4: Run** `cargo test --release --locked --test harness_e2e && cargo test --release --locked --test trace_manifest` → PASS (14/14).

- [ ] **Step 5: Commit**

```bash
git add src/provider.rs tests/harness_e2e.rs
git commit -m "fix(provider): capture and replay Anthropic thinking signatures"
```

### Task 11: Keep completed turns when the provider fails mid-run

**Files:**
- Modify: `src/harness.rs:1137-1160` (`run_with_loop` result handling), `:1164-1191` (`HarnessLoopHost` already collects `messages_out` at `:1202-1204`)
- Test: `tests/harness_e2e.rs`

**Interfaces:**
- Produces: `pub fn complete_prefix_len(messages: &[Message]) -> usize` in `src/harness.rs` — length of the longest prefix in which every `Block::ToolCall` id of an assistant message has a later `Message::ToolResult` with that `tool_call_id` inside the prefix (D-11).
- Behaviour: on `Err`, `self.messages.extend(messages_out[..complete_prefix_len(&messages_out)])`, then save the session as today; the `Err` is still returned.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn complete_prefix_drops_unanswered_tool_call() {
    // [user, assistant{tc1}, toolResult(tc1), assistant{tc2}] -> 3 ; [user] -> 1 ; [] -> 0
}
#[tokio::test]
async fn harness_keeps_completed_turns_when_provider_fails_mid_run() {
    // mock: request 1 -> SSE tool call read a.txt; request 2 -> "HTTP/1.1 400 Bad Request" (non-retryable)
    // prompt("go") -> Err containing "400"
    // harness.messages() (after system) == [user "go", assistant{tool call read}, toolResult]
    // session file (session_path set) has the same 3 non-system messages
}
```

Add a helper `start_mock_server_raw(responses: Vec<String>)` in `tests/harness_e2e.rs` that writes each full HTTP response verbatim (the existing `start_mock_openai_server` `:43-88` only writes 200 SSE).

- [ ] **Step 2: Run** `cargo test --release --locked --test harness_e2e keeps_completed` → FAIL (`messages()` has only the system message).

- [ ] **Step 3: Implement** — take `host.messages_out` before `host` is dropped (end the borrow: `let out = std::mem::take(&mut host.messages_out);` before the `match result`).

- [ ] **Step 4: Run** `cargo test --release --locked --test harness_e2e` → PASS.

- [ ] **Step 5: Commit**

```bash
git add src/harness.rs tests/harness_e2e.rs
git commit -m "fix(harness): keep completed turns in history when the provider fails"
```

### Task 12: Mid-run auto-compaction between turns

**Files:**
- Modify: `src/harness.rs:1106-1135` (host construction: pass threshold, keep-recent, plan handle), `:1164-1191` (`HarnessLoopHost` fields), `:2030-2046` (`impl Agent for HarnessLoopHost`: add `prepare_next_turn`), `:1145-1151` (post-run re-compaction)
- Test: `tests/harness_e2e.rs`

**Interfaces:**
- Consumes: `session::compact_messages(&mut Vec<Message>, &CodingPlanState, keep_recent_tokens: u64, Option<&str>) -> CompactionResult`, `session::estimate_messages_tokens`, `Harness::effective_auto_compact_at()`, `Harness::compaction_keep_recent_tokens()`.
- Produces: `HarnessLoopHost { …, compact_at: Option<u64> /* None when auto_compaction is off */, keep_recent_tokens: u64, compacted_mid_run: bool }`; `async fn prepare_next_turn(&mut self, context: &mut AgentContext) -> Result<Vec<Message>, String>` compacts `context.messages` when `estimate_messages_tokens(&context.messages) >= compact_at`, sets `compacted_mid_run`, emits no new event type (D-12), returns `Ok(vec![])`. After `Ok`, if `compacted_mid_run`, `run_with_loop` calls `self.compact(None)` after extending history.

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn auto_compaction_runs_between_turns_of_one_run() {
    // context_window 4096, auto_compact_threshold Some(1500); 4 turns, each tool call reads a ~2 KB file, final turn text
    // recorded request 4 contains a message whose text includes "<compaction_summary" and is smaller (serde_json len) than request 3
    // after the run: harness.messages() contains a compaction summary; harness.context_breakdown().used_tokens < 1500 + keep_recent
}
#[tokio::test]
async fn no_mid_run_compaction_when_disabled() { /* auto_compaction false -> no "<compaction_summary" in any request */ }
```

- [ ] **Step 2: Run** `cargo test --release --locked --test harness_e2e compaction_` → FAIL.

- [ ] **Step 3: Implement** as in Interfaces; plan state via `self.registry.plan_handle()` snapshot (same source as `Harness::plan()`).

- [ ] **Step 4: Run** `cargo test --release --locked --test harness_e2e && cargo test --release --locked --test trace_manifest` → PASS.

- [ ] **Step 5: Commit**

```bash
git add src/harness.rs tests/harness_e2e.rs
git commit -m "feat(harness): auto-compact context between turns of a long run"
```

### Task 13: Crash-safe session files

**Files:**
- Modify: `src/session.rs:105-139` (`save_session`), `:141-168` (`load_session`)
- Create: `tests/session_store.rs`

**Interfaces:**
- Produces: unchanged signatures `save_session(&Path, &SessionHeader, &[Message], &CodingPlanState) -> Result<(), String>`, `load_session(&Path) -> Result<LoadedSession, String>`. Temp name `<file>.tmp-<pid>` in the same directory (D-13).

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn save_session_replaces_atomically_without_temp_leftovers() {
    // save twice (2 then 3 messages) -> load returns 3; read_dir(dir) has exactly 1 entry
}
#[test]
fn load_session_tolerates_truncated_last_line() {
    // header line + 1 message line + `{"recordType":"message","mess` (no trailing \n) -> Ok, messages.len() == 1
}
#[test]
fn load_session_rejects_corrupt_middle_line() {
    // header + "garbage\n" + message line -> Err containing "line 2"
}
#[test]
fn failed_save_keeps_previous_file() {
    // save ok; then make the temp path a directory (create_dir "<file>.tmp-<pid>") so the write fails -> Err; load still returns the first save
}
```

- [ ] **Step 2: Run** `cargo test --release --locked --test session_store` → `load_session_tolerates_truncated_last_line` and `failed_save_keeps_previous_file` FAIL.

- [ ] **Step 3: Implement** — write via `File::create` + `write_all` + `sync_all`, `fs::rename(tmp, path)` (replaces on Windows and Unix); on any error remove the temp file; `#[cfg(unix)]` `File::open(parent)?.sync_all()` after rename (ignore its error). Loader: a parse error on the **last** non-empty line when `raw` does not end with `\n` is skipped; any other parse error keeps today's error.

- [ ] **Step 4: Run** `cargo test --release --locked --test session_store && cargo test --release --locked --test harness_e2e` → PASS.

- [ ] **Step 5: Commit**

```bash
git add src/session.rs tests/session_store.rs
git commit -m "fix(session): atomic save and tolerate a truncated final line on load"
```

### Task 14: `agent_end` is sent only after state is idle (de-flake RPC test)

**Files:**
- Modify: `src/wss_stream.rs:430-433` (`ActiveTurn`), `:466-488` (`done_rx` arm), `:1418-1465` (`start_prompt_turn` forwarder)
- Test: `tests/cli_wss_e2e.rs:235` (`cli_rpc_mode_commands_and_streaming`) + new test

**Interfaces:**
- Produces: `struct ActiveTurn<P> { cancel, done_rx, forwarder: JoinHandle<Option<String>> }` — the forwarder skips `AgentEvent::AgentEnd`, returns its serialized line. On `done_rx`: `let end = turn.forwarder.await` → refresh `cached_snapshot` → `idle = Some(..)` → send `turn_error` (if any) → send `end` (D-14). On session cancel/close the forwarder output is dropped (the connection is going away).

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn get_state_after_agent_end_is_idle_and_current() {
    // drive_rpc_session in-process with a mock OpenAI server (usage input 30 per turn), 20 iterations:
    //   send Prompt; read lines until event.type == "agent_end"; immediately send GetState
    //   assert data.isStreaming == false; data.messageCount grows by 2 per iteration; data.usage.input == 30 * iteration
}
```

- [ ] **Step 2: Run** `cargo test --release --locked --test cli_wss_e2e get_state_after_agent_end` → FAIL (intermittently `isStreaming: true` / stale usage; 20 iterations make it fail reliably).

- [ ] **Step 3: Implement** per Interfaces.

- [ ] **Step 4: Run** `for i in $(seq 1 10); do cargo test --release --locked --test cli_wss_e2e cli_rpc_mode_commands_and_streaming || break; done` → 10/10 PASS; then the full `--test cli_wss_e2e` and `--test interactions_permissions` → PASS.

- [ ] **Step 5: Commit**

```bash
git add src/wss_stream.rs tests/cli_wss_e2e.rs
git commit -m "fix(rpc): emit agent_end after the session snapshot is idle"
```

### Task 15: MCP connects in the background of the RPC session; `stream()` re-checks cancel

**Files:**
- Modify: `src/harness.rs:516-538` (split `connect_mcp`), `:2047-2067` (`stream`: re-check after refresh)
- Modify: `src/wss_stream.rs:348-352` (drop blocking connect), `:435-460` (session start), idle `select!` `:739-750`, `Prompt` handler `:757`, rebuilds `:927`, `:1238`, `:1349`
- Modify: `src/cli.rs:277-280` (`run --rpc` no longer connects before `run_stdin_rpc`; plain `run` keeps the blocking `connect_mcp`)
- Test: `tests/mcp_parity.rs`

**Interfaces:**
- Produces in `Harness`:
  - `pub fn mcp_connect_task(&self) -> Option<tokio::task::JoinHandle<McpManager>>` — `None` when already connected or no configs; spawns `McpManager::connect` with owned clones of root, configs, diagnostics, passthrough.
  - `pub fn attach_mcp(&mut self, mgr: McpManager) -> Result<(), String>` — the second half of today's `connect_mcp` (instructions, diagnostics, `registry.attach_mcp`, `rebuild_system_message`).
  - `connect_mcp` becomes `mcp_connect_task` + await + `attach_mcp`.
- Produces in `drive_rpc_session`: `let mut mcp_pending: Option<JoinHandle<McpManager>>`; attach in an idle `select!` arm; `Prompt` awaits it first (select with `cancel`); rebuilt harnesses abort the old handle and start a new one; event `{"type":"event","event":{"type":"mcp_ready","servers":…,"diagnostics":…}}` on attach (D-15); `cached_mcp_tools`/`cached_snapshot` refreshed.
- `HarnessLoopHost::stream`: after `refresh_changed_tools` → `if self.cancel.is_cancelled() { return Err("Operation aborted".into()) }`.

- [ ] **Step 1: Write the failing tests**

```rust
#[tokio::test]
async fn rpc_get_state_answers_while_mcp_connects() {
    // HTTP MCP mock delays its initialize response by 800 ms; drive_rpc_session with that config
    // GetState answered within 200 ms of session start; later an "mcp_ready" event arrives with servers[0].connected == true
}
#[tokio::test]
async fn rpc_prompt_waits_for_pending_mcp_connect() {
    // same mock; send Prompt immediately; recorded LLM request 1 "tools" contains the MCP tool's qualified name
}
#[tokio::test]
async fn stream_rechecks_cancel_after_mcp_refresh() {
    // McpManager::connect_io whose tools/list hangs after list_changed (pattern of cancelled_refresh_returns_promptly_and_rearms_flag, :894);
    // harness.attach_mcp(mgr); counting ModelProvider; cancel at 100 ms -> prompt Err "Operation aborted"; provider calls == 0
}
```

Keep `wss_does_not_spawn_mcp_before_auth` (`tests/cli_wss_e2e.rs:1052`) green: the task is spawned only inside the authenticated connection.

- [ ] **Step 2: Run** `cargo test --release --locked --test mcp_parity -- rpc_ stream_rechecks` → FAIL (`attach_mcp` missing).

- [ ] **Step 3: Implement** per Interfaces.

- [ ] **Step 4: Run** `cargo test --release --locked --test mcp_parity && cargo test --release --locked --test cli_wss_e2e && cargo test --release --locked --test interactions_permissions && cargo test --release --locked --test code_tools` → PASS. Check binary size.

- [ ] **Step 5: Commit**

```bash
git add src/harness.rs src/wss_stream.rs src/cli.rs tests/mcp_parity.rs
git commit -m "feat(mcp): connect servers in the background of RPC sessions; re-check cancel after refresh"
```

### Task 16: MCP status shows live tools; failed stdio servers keep their stderr

**Files:**
- Modify: `src/mcp_client.rs:447-489` (`connect`: timeout moves into `connect_one`), `:684-740` (`connect_one` stdio branch), `:943-945` (`server_statuses`)
- Modify: `src/harness.rs:548-553` (`mcp_servers` uses the new return type)
- Test: `tests/mcp_parity.rs`

**Interfaces:**
- Changes: `pub fn server_statuses(&self) -> Vec<McpServerStatus>` (owned) — for `connected` servers, `tools`/`remote_tools` are rebuilt from the current `self.tools` read-lock, so a `list_changed` refresh is visible.
- Changes: stdio `connect_one` applies the connect timeout around `handshake` itself; on `Err` or timeout it appends `rpc.stderr_tail()` (trimmed, last 2 KB) as `"{err}; stderr: {tail}"` unless the error already contains it (`closed_msg`, `src/mcp_stdio.rs:62-71`). The outer timeout in `connect` stays as a backstop at `limit + 1 s`.

- [ ] **Step 1: Write the failing tests**

```rust
#[tokio::test]
async fn server_status_tools_follow_list_changed() {
    // reuse list_changed_adds_new_tool_next_turn (:818) setup; after refresh, server_statuses()[0].tools contains the new tool
}
#[cfg(unix)]
#[tokio::test]
async fn failed_stdio_handshake_reports_stderr_tail() {
    // stdio server = `sh -c 'echo boom-diag >&2; sleep 30'`, timeout 300 ms
    // diagnostics contain "timed out" and "boom-diag"; server_statuses()[0].status == "failed", error contains "boom-diag"
}
```

- [ ] **Step 2: Run** `cargo test --release --locked --test mcp_parity -- server_status_tools failed_stdio` → FAIL.

- [ ] **Step 3: Implement** per Interfaces.

- [ ] **Step 4: Run** `cargo test --release --locked --test mcp_parity && cargo test --release --locked --test interactions_permissions mcp_server_statuses` → PASS.

- [ ] **Step 5: Commit**

```bash
git add src/mcp_client.rs src/harness.rs tests/mcp_parity.rs
git commit -m "fix(mcp): live tool lists in server status; keep stderr for failed stdio servers"
```

### Task 17: Child-process launch hygiene — secret env names, Windows `.cmd` shims, stdio `cwd`, roots URI

**Files:**
- Modify: `src/tools/shell.rs:24-26` (`SECRET_WORDS`), `:81-91` (`scrubbed_env`)
- Modify: `src/mcp_stdio.rs:82-105` (`StdioRpc::spawn`: resolve program)
- Modify: `src/mcp_client.rs:702-706` (stdio `cwd`), `:1345-1352` (`file_uri`)
- Test: `tests/tool_parity.rs` (env), `tests/mcp_parity.rs` (launch, cwd, uri)

**Interfaces:**
- Produces: `pub fn is_secret_env_name(name: &str) -> bool` in `src/tools/shell.rs` (substring words as today **or** any `_`-separated token in `["PAT","AUTH","COOKIE","PRIVATE"]`, case-insensitive; D-16). `scrubbed_env` uses it.
- Produces: `pub fn resolve_on_path(command: &str, path: &OsStr, pathext: &str) -> Option<PathBuf>` in `src/mcp_stdio.rs` (pure; returns the first `dir/command+ext` that is a file, trying `command` as-is first when it already has an extension; `None` when `command` contains a path separator). `StdioRpc::spawn` uses it under `#[cfg(windows)]` with `PATH` / `PATHEXT` (default `.COM;.EXE;.BAT;.CMD`) (D-17).
- Produces: `pub fn file_uri(p: &Path) -> String` (made `pub` for tests): applies `clean_path`, `\` → `/`, percent-encodes every byte outside `A-Za-z0-9-._~/` (and the `:` of a drive letter), `C:/x` → `file:///C:/x`, UNC `//host/share` → `file://host/share`.
- Produces: stdio `cwd` rule — `Err("MCP server cwd must be a relative path inside the workspace")` when `cfg.cwd` is absolute or has a `..` component.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn secret_env_filter_word_boundaries() {
    for n in ["GITHUB_PAT", "MY_PAT_FILE", "NPM_AUTH", "SESSION_COOKIE", "GPG_PRIVATE", "OPENAI_API_KEY"] { assert!(is_secret_env_name(n), "{n}"); }
    for n in ["PATH", "PATHEXT", "GIT_AUTHOR_NAME", "DBUS_SESSION_BUS_ADDRESS", "HOME"] { assert!(!is_secret_env_name(n), "{n}"); }
}
#[test]
fn resolve_on_path_uses_pathext_order() {
    // tmp/a has npx.cmd, tmp/b has npx.exe ; PATH = a;b (std::env::join_paths) ; pathext ".EXE;.CMD"
    // -> a/npx.cmd (first dir wins, then ext order); "npx.cmd" -> a/npx.cmd ; "sub/npx" -> None ; "missing" -> None
}
#[cfg(windows)]
#[tokio::test]
async fn stdio_launches_cmd_shim() {
    // tmp/fake-mcp.cmd = `@echo ran> "%~dp0ran.txt"` ; config command "fake-mcp", PATH prepended with tmp, timeout 2 s
    // -> tmp/ran.txt exists; status "failed" with an error that is NOT "program not found" (the shim ran, then closed)
}
#[tokio::test]
async fn stdio_cwd_outside_workspace_rejected() {
    // cwd "../x" and absolute cwd -> status "failed", error contains "inside the workspace"; no child spawned
}
#[test]
fn file_uri_percent_encodes_and_strips_verbatim_prefix() {
    assert_eq!(file_uri(Path::new("/tmp/a b/ü")), "file:///tmp/a%20b/%C3%BC");
    #[cfg(windows)] {
        assert_eq!(file_uri(Path::new(r"\\?\C:\Work Space\x")), "file:///C:/Work%20Space/x");
        assert_eq!(file_uri(Path::new(r"\\?\UNC\srv\share\x")), "file://srv/share/x");
    }
}
```

- [ ] **Step 2: Run** `cargo test --release --locked --test tool_parity secret_env && cargo test --release --locked --test mcp_parity -- resolve_on_path stdio_ file_uri` → FAIL.

- [ ] **Step 3: Implement** per Interfaces.

- [ ] **Step 4: Run** `cargo test --release --locked --test tool_parity && cargo test --release --locked --test mcp_parity && cargo test --release --locked --test code_tools` → PASS.

- [ ] **Step 5: Commit**

```bash
git add src/tools/shell.rs src/mcp_stdio.rs src/mcp_client.rs tests/tool_parity.rs tests/mcp_parity.rs
git commit -m "fix(mcp): scrub *_PAT/AUTH env, launch .cmd shims on Windows, confine stdio cwd, encode roots URI"
```

### Task 18: ProductAdapter canonicalises tool-call names

**Files:**
- Modify: `src/runtime.rs:247-256` (`impl Tools for ProductAdapter`)
- Test: `tests/engine.rs` (runtime tests module, next to `runtime_skips_truncated_tool_call_and_denies_undeclared_tool` `:293`)

**Interfaces:**
- Produces: `fn canonical_tool_name(&self, name: &str) -> Option<String>` on `ProductAdapter` — same rule as `ToolRegistry::canonical_name` (`src/tools/mod.rs:410-413`): `Some(lower)` when `name` is not declared but its lowercase is; else `None`. Applied by `stream_assistant_response` (`src/agent/stream.rs:60-65`).

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn runtime_canonicalises_tool_call_case() {
    // FakeHost returns a tool call named "Search_Code" {"query":"orders"} then "submit"
    // outcome: search executed (host saw one search_code request), no Fault::Denied; recorded assistant tool call name == "search_code"
}
```

- [ ] **Step 2: Run** `cargo test --release --locked --test engine runtime_canonicalises` → FAIL (`Fault::Denied`).

- [ ] **Step 3: Implement** per Interfaces (lookup through `self.declarations`, as `has_tool` does).

- [ ] **Step 4: Run** `cargo test --release --locked --test engine` → PASS.

- [ ] **Step 5: Commit**

```bash
git add src/runtime.rs tests/engine.rs
git commit -m "fix(runtime): canonicalise tool-call names in ProductAdapter"
```

---

## Final verification

- [ ] `cargo fmt --check`
- [ ] `cargo clippy --release --all-targets -- -D warnings` → no warnings
- [ ] `cargo test --release --locked --no-fail-fast` → all green; `--test trace_manifest` 14/14
- [ ] `cargo build --release --locked && wc -c < target/release/rust-lightweight-agent.exe` → ≤ 12,215,808
- [ ] `node --test mock-ui/server.test.mjs` → all pass; `node mock-ui/e2e-interactions.mjs` → exit 0
- [ ] README/ARCHITECTURE mention: wss-serve defaults (Task 3), WSS limits flags (Task 5), provider env vars (Task 8), RPC session names (Task 7), `mcp_ready` event (Task 15), mock-ui token (Task 1)

## Self-Review

1. **Coverage:** every A–F item maps to a task in the Scope Map; mid-run compaction was checked (mechanism exists at `src/harness.rs:712-795`, used pre-run at `:1091-1099`) and is implemented (Task 12), not declined. Declined pieces are listed as AR-1..AR-6 with reasons.
2. **Step scan:** each code step names file, signature and pinned values; bodies only where the rule is not implied (none needed beyond prose rules).
3. **Type consistency:** `WssLimits` (Task 5) is used only by Task 5 and CLI; `attach_mcp`/`mcp_connect_task` (Task 15) are new names not used elsewhere; `server_statuses()` return type change (Task 16) updates its one caller `Harness::mcp_servers`; `complete_prefix_len` (Task 11) is self-contained; `file_uri`, `resolve_on_path`, `is_secret_env_name` (Task 17) are made `pub` for tests only.
4. **Review Focus:** all five lines have tests in Tasks 15, 11, 13, 1, 17.
5. **Proportion:** code blocks are test names + assertions and two struct signatures; no implementation bodies.
