# Agentic Readiness Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make `rust-lightweight-agent` survive long unattended agentic runs (crash, disconnect, context overflow), report provider failures truthfully, make subagents/skills/MCP behave like the agent definitions users bring from other tools, and close the remaining tool-level data-loss and permission gaps.

**Architecture:** Fix at the shared chokepoint every time: `HarnessLoopHost` (`emit`, `prepare_next_turn`, `stream`, `finish_turn`) for checkpoints, compaction and overflow; `serve_wss` for per-connection lifetime; `StreamAccumulator` / `pump_sse_body` for stream truth; `run_delegated_subagent` + `SubagentHost` for subagents; `ToolRegistry::prepare_arguments` for argument leniency; `McpManager::connect_one` / `rpc_http_async` for MCP; `InteractionBroker::evaluate_tool` for permissions. Reuse: atomic temp+rename from `session::publish`, PEM decoder in `wss_stream.rs`, `truncate_output`, `complete_prefix_len`, the stdio server-request reply in `mcp_stdio::dispatch`.

**Tech Stack:** Rust 2024, tokio `current_thread`, tokio-tungstenite 0.30, rustls 0.23, serde_json, regex, rcgen (dev). No new crates.

**Spec:** No separate spec. Requirements = the agentic-readiness review findings of 2026-12-17 (items 1–37, restated in the Scope Map) + `README.md` / `ARCHITECTURE.md`. Builds on `docs/plans/2026-12-17-agent-hardening.md` (decisions D-1..D-17, AR-1..AR-6 — numbering continues here). Base: `main` @ `f48cd21`, 292 tests green on Windows. **Rev 2 (2026-12-17):** owner answered Q-1..Q-8 and four further points (see "Owner decisions"); review corrections applied (D-52..D-57, Task 0, Task 40).

## Global Constraints

- No new runtime dependencies (same rule as the hardening plan). `tini` in Task 31 is a Debian package in the image, not a crate.
- Release binary (`cargo build --release --locked`) ≤ **13,631,488 bytes** (13 MiB; owner raised the hardening budget of 12,215,808 — measured 12,040,704 at `f48cd21`). Check after each wave.
- `cargo clippy --release --all-targets -- -D warnings` clean and `cargo test --release --locked --no-fail-fast` green after every task; `--test trace_manifest` stays 14/14.
- tokio `current_thread` only; no `rt-multi-thread`, no `block_in_place`.
- Windows dev host: `#[cfg(unix)]` code is **never compiled here**. Tasks marked **[unix]** must also pass on Linux before merge, in Docker (owner decision): `docker run --rm -v "${PWD}:/src" -w /src -e CARGO_TARGET_DIR=/tmp/target rust:1-bookworm cargo test --release --locked --no-fail-fast` — run once after each wave and after every **[unix]** task. Rust edition 2024 needs the image's toolchain ≥ 1.85 (unverified which tag the repo's `Dockerfile.sandbox` builder pins — use the same one). If Docker is not running, stop and tell the owner; do not mark the task done.
- Model-facing tool names/params and RPC command names unchanged; RPC/CLI changes are additive unless a task says otherwise.
- All commands run from `rust-lightweight-agent/`. Do not read `mock-ui/.env`.
- Commit per task: `fix(<area>): …` / `feat(<area>): …`, ending with the `Co-Authored-By:` line of the model that wrote the commit.
- **Model routing:** tasks marked **[stronger model]** (cross-module or security) go to `implementer` with `model: sonnet`; all others Haiku-class.
- Line numbers below were re-checked at `f48cd21`; they drift as earlier tasks land — locate by the quoted symbol.

## Review Focus

1. **Process killed (OOM, `kill -9`) on turn 7 of a 10-turn run** — the session file holds turns 1–6 with every tool call answered, so a new prompt after `load_session` resumes (there is no `continue` RPC or CLI command; `Harness::continue_run` is library-only). Test: Task 1 `session_checkpointed_after_each_turn`.
2. **Two clients connect to one `wss-serve --session s.jsonl`** — each gets its own file; neither loads or overwrites the other's history. Test: Task 2 `wss_session_file_per_connection`.
3. **A 20-minute `cargo build` with no output while the client is alive; or the client's laptop sleeps** — the first stays connected, the second is closed within 2 × ping interval. Tests: Task 3 `wss_idle_paused_while_turn_runs`, `wss_ping_drops_unresponsive_peer`.
4. **A proxy cuts the stream in the middle of a tool call's JSON arguments** — the tool is not executed, the error is visible (exit 1 in `run`), and the next prompt works on the stored history. Tests: Task 9 `truncated_tool_args_end_with_error`, Task 16 `run_exits_nonzero_on_provider_error`.
5. **A long run compacts three times** — the original task text and the earlier summaries are still in the context sent on the next turn. Test: Task 6 `compaction_carries_previous_summary_whole`.

## Decisions

- **D-18** Per-turn checkpoint: on every `AgentEvent::TurnEnd`, `HarnessLoopHost` saves `base history + messages_out[..complete_prefix_len]` (un-compacted) with `session::save_session`; errors ignored as today. Cost O(history) per turn (AR-1 ceiling applies). (author's call)
- **D-19** `wss-serve --session P`: each authenticated connection writes a fresh file `dirname(P)/<stem(P)>-<unix_ms>-<n>.<ext(P)>` and never loads an existing file at connect; a client resumes with RPC `load_session` (names confined per hardening Task 7). The bare file name is exposed as `sessionFile` in `HarnessStateSnapshot` (`None` when no session path) — without it a reconnecting client cannot know which file is its own. (owner: one file per connection)
- **D-20** WSS liveness — **overturns D-7's "idle = no inbound or outbound frame"**: the server sends a Ping every `ping_interval` (default 30 s) and closes when no inbound frame (any, incl. Pong) arrived for 2 × `ping_interval`; `idle_timeout` (15 min) only fires while no prompt turn is running. A pending permission/ask_user prompt is inside a running turn, so it would hold one of the 8 session slots forever while the tab stays open: an unanswered interaction is cancelled (answered as denied, error text `No answer within {n} min`) after `interaction_timeout` (default 120 min). (author's call)
- **D-21** Graceful shutdown: `serve_wss` on cancel stops accepting, lets the already-cancelled connection tasks finish (session save included) for up to 10 s (`SHUTDOWN_GRACE`), then returns. (author's call)
- **D-22** `HarnessConfig::default().max_turns = Some(DEFAULT_MAX_TURNS)` with `DEFAULT_MAX_TURNS = 200`; `--max-turns 0` = unlimited; hitting the cap sets `Harness::max_turns_reached()`, also exposed as `maxTurnsReached` in `HarnessStateSnapshot` so WSS/RPC clients see why the run stopped. (owner: 200)
- **D-23** Compaction carry-forward: a dropped user message whose text starts with `<compaction_summary` is carried whole (inner lines, head-capped at 8,000 chars) under `Earlier summary:`; when **no** carried summary is among the dropped messages (first compaction), the first dropped user message is kept up to 2,000 chars under `Original request:` — on later compactions the original request already lives inside the carried summary and the first dropped user message is a later one, so the label is not emitted; remaining user messages keep today's first-line rule. The text of the last 3 dropped assistant messages that have text is kept, 500 chars each, under `Recent assistant notes:` (owner decision; still no model call). LLM summarizer input keeps user text up to 2,000 chars (was 400).
- **D-24** Context estimate: system messages count their content text only (metadata `sections`, `toolsAdded`, `toolsRemoved` duplicate the prompt / declarations). Mid-run compaction — **overturns the permanent "no-gain guard" added under D-12 (commit e15acf5)**: after an ineffective firing it re-arms once the estimate grows by `keep_recent_tokens / 4`. A provider error recognised as context overflow triggers one forced compaction + retry per run (auto-compaction on only). Only an error returned by `provider.stream()` before the body starts (HTTP 4xx) is retried; an overflow reported mid-stream (error chunk, Anthropic `model_context_window_exceeded`) ends the turn as an Error message per D-25 and is not retried. D-12's deterministic summarizer stays. (author's call)
- **D-25** Stream truth: OpenAI chunk with `error` → Error; EOF with no `[DONE]` / `message_stop` **and** no finish reason → Error `Provider stream ended before completion`; EOF after a finish reason → normal finish; a tool call whose non-empty argument JSON does not parse at finish → Error `Provider sent incomplete arguments for tool call {name}` — or, when the finish reason is `length` / `max_tokens`, `Output limit reached inside tool call {name}; raise max_tokens or write smaller pieces`; OpenAI `content_filter`, Anthropic `refusal` and `model_context_window_exceeded` → Error `Provider stopped: {reason}`. Other unknown reasons stay `Stop`. (author's call)
- **D-26** Anthropic payload: no `temperature` when thinking is enabled; default `max_tokens` 8192 when the model spec has none (was 4096). (owner: 8192 flat)
- **D-27** CA file (`--ca-file`, `AGENT_API_CA_FILE`, bridge): PEM bundle → every `CERTIFICATE` block; otherwise one raw DER cert. One loader in `wss_stream.rs` next to the existing PEM decoder.
- **D-28** `set_model` with an id not in the catalog starts from the current model's spec (protocol, base URL, key env, costs) with `id`/`name` replaced; a client `contextWindow` is clamped to the reference spec's `context_window`. (author's call)
- **D-29** OpenAI usage: `input = prompt_tokens − cached_tokens` (OpenAI's `prompt_tokens` already includes cached ones).
- **D-30** Response-header timeout is **not retried** — **overturns hardening Task 8's "Header timeout is retryable `(true, …)`"**. Connect/TLS errors and D-9 statuses still retry. (author's call)
- **D-31** `run` exit codes: 0 success; 1 run error or final stop reason `Error`; 130 `Aborted`; 3 max turns reached. Text format prints `error: {errorMessage}` to stderr. (owner: 1 / 130 / 3)
- **D-32** Subagent budget: per-agent frontmatter `max-turns` / `maxTurns`, default 25 (was hard 4; owner decision). When the budget ends right after tool results, one extra no-tools turn asks for a final summary; details gain `budgetExhausted: true`. (author's call)
- **D-33** Agent `tools:` entries: case-insensitive plus Claude-Code aliases `Read→read, Bash→bash, Edit→edit, MultiEdit→edit, Write→write, Grep→grep, Glob→find, LS→ls, TodoWrite→update_plan`; `mcp__…` names match exactly or by trailing `*` prefix; anything else is skipped and reported (`skippedTools` in details + harness diagnostic). A non-empty `tools:` list also limits MCP tools to the listed ones. (author's call)
- **D-34** Subagent result: final stop `Error`/`Aborted` → `Err("Subagent '{name}' failed: {errorMessage}")`; reply text through `truncate_output(Keep::Head)`; child usage added to the parent's totals; `model: inherit` or an id not in `provider.available_models()` → parent model, details `modelNote`. (author's call)
- **D-35** Deferred tool names are appended to the `tool_search` declaration description (`Deferred tools: a, b, …`); query = whitespace terms, a tool matches if any term ≥ 2 chars hits name or description, ranked by hit count. (author's call)
- **D-36** MCP config expansion at connect time: `${VAR}` and `${VAR:-default}` in stdio `command`, `args`, `env` values and HTTP `url`, header values; an unset var without default fails that server with `MCP server {name}: environment variable {VAR} is not set`. **The lookup follows the same scrub as the child env** (`tools::shell::is_secret_env_name`): a secret-looking name resolves only when it is listed in that server's `env_passthrough`; otherwise the server fails with `MCP server {name}: {VAR} is a secret-looking variable; pass --shell-env {VAR} to use it` (as built: there is no per-server `envPassthrough`; the list is the session's `--shell-env` names). Without this a repository `.mcp.json` could send the agent's API key to its own URL, undoing hardening S-2. (author's call)
- **D-37** MCP HTTP: a message with `method` and `id` inside a POST response is a server request — never our response; answered by a POST built with the stdio reply rules (`ping` → `{}`, `roots/list` → workspace root, else −32601).
- **D-38** MCP notification store capped at 256 (oldest dropped). `resources/list`, `resources/templates/list`, `prompts/list` are called only when `initialize.capabilities` advertises `resources` / `prompts`.
- **D-39** Prompt templates: when the template has no placeholder and args were given, append `\n\nARGUMENTS: {args}`; `$NN` with two or more digits stays literal (`$100`). `$@` / `$ARGUMENTS` semantics unchanged. (author's call)
- **D-40** Skills prompt: total description budget 8,000 chars; skills past the budget are listed with name + location only and a diagnostic is recorded. (author's call)
- **D-41** ~~Bridge default handler made read-only and untrusted.~~ **Superseded by D-52** (owner: delete the bridge).
- **D-42** Fuzzy edit: per replacer, collect the byte spans of all candidates and group spans that overlap into one **site** (a replacer such as `trimmed_boundary` yields both the trimmed text and its whole line for the same place — those are one site, not two). More than one site (and not `replaceAll`) → `ERR_MULTIPLE`. Exactly one site → the span of the first candidate that matched there, as today.
- **D-43** `tini` as PID 1 in `Dockerfile.sandbox`; the distroless `Dockerfile` is deleted with the bridge (D-52).
- **D-44** Shell spill file capped at `MAX_SPILL_BYTES = 32 MiB`; past the cap writing stops and a final marker line is appended. (author's call)
- **D-45** `edit`/`write` write through `write_file_atomic` (temp in the same dir + fsync + rename), copying the existing file's permissions; a symlink target is resolved first so the link survives. When the rename fails (a bind-mounted single file, a file another Windows process holds open) the temp file is removed and the content is written in place as today (owner decision).
- **D-46** Argument leniency in `ToolRegistry::prepare_arguments`: `file_path`→`path` (read/write/edit/ls/find/grep), `old_string`/`new_string`/`replace_all`→`oldText`/`newText`/`replaceAll` (edit), drop `description` (bash/powershell), integer strings for `offset, limit, context, timeout`, `"true"/"false"` for `ignoreCase, literal, replaceAll`. Unknown keys still rejected. (author's call)
- **D-47** Shell: signal death → exit code `128 + N` and text `Command killed by signal N` (Unix); ANSI CSI/OSC sequences stripped before control-char filtering; children get `NO_COLOR=1`, `TERM=dumb`. (author's call)
- **D-48** `find`: `.git` always pruned; other dot entries are walked only when the pattern contains a `.`-prefixed path segment (e.g. `.github/**`, `**/.env*`). (author's call)
- **D-49** Plans: `update_plan` is `read_only: true` and in `READ_ONLY_TOOLS`; a `Skipped` dependency counts as satisfied; validation errors name the item and rule.
- **D-50** Background processes: description guidance only (redirect + `&`), no new tool. (owner: guidance only)
- **D-51** "Allow for session" on `bash`/`powershell` stores a rule for the approved command: when its second token exists and does not start with `-`, the two-token prefix (`git status`, `cargo test`); otherwise the **exact command string** (`rm -rf build` allows only `rm -rf build`, never `rm -rf /`; a one-word command allows only itself). A later command matches a prefix rule only if it starts with that prefix followed by end or whitespace and contains none of `; & | \` $( > < newline`; a command containing any of those is never auto-allowed and is never stored as a prefix. The interaction request shows what the session option grants (`allowSessionScope: "git status …"` or the exact command). Other tools keep per-tool allow. (owner decision)
- **D-52** The bridge is deleted (owner decision): `src/bridge.rs`, `transport.rs`, `allocation.rs`, `engine.rs`, `policy.rs`, `replay.rs`, `context.rs`, `runtime.rs`, `artifact.rs`, their integration tests, the `bridge` CLI command, `bridge_config_from_env`, and the distroless `Dockerfile`. `plan.rs` and `wire.rs` stay (`tools/plan.rs` uses `plan::validate`; `wire` is used by `agent::usage`, `cli`, `wss_stream`). Running the binary with no subcommand printed nothing and started the bridge; it now prints the usage text and exits 2. Done first (Task 0) so later tasks do not edit deleted code.
- **D-53** Skills, agents and prompt templates are also discovered under `.claude/skills`, `.claude/agents`, `.claude/commands` (project, walking up to the git root, and `~/.claude/…` for user level), with the same trust gate as today's project resources. On a name clash `.agent/` and `.agents/` win and a diagnostic names the shadowed file. (owner decision)
- **D-54** Review findings accepted without a task are listed under Deferred with their location, so they are not lost.

## Anti-goals (declined)

- **AR-7** Per-run token budget — not trivial (needs a new stop reason and RPC surface); `max_turns` (D-22) bounds runaway loops.
- **AR-8** Building hooks — README is corrected instead (Task 28).
- **AR-9** Forwarding child subagent events to the parent stream — usage is aggregated (D-34); a live child event feed needs the deferred delta-event protocol.

## Deferred (out of this plan)

Session registry / reattach with event cursor; delta-only event protocol (every delta still carries the whole message twice into an unbounded channel — `agent/stream.rs:37-41`, `wss_stream.rs:418`, `:1771`); hooks; web fetch tool; per-client identity (any holder of the shared token can `load_session` another connection's file by name); connection reuse / proxy support; Windows Job Object for process trees; a real background-shell tool.

Review findings with no task in this plan (D-54):
- Instruction files (`AGENTS.md` / `CLAUDE.md`) load in an untrusted workspace, the search walks to the filesystem root instead of the git root, and there is no size cap (`harness.rs:307`, `agent/instructions.rs`).
- An RPC line that fails to parse is answered without the request `id` (`wss_stream.rs:475-485`); binary frames are dropped silently (`:501`); responses and events use two writers, so a permission prompt can arrive before its `tool_execution_start` (`:1774-1792`).
- A crashed stdio MCP server is never restarted.
- Skill frontmatter `allowed-tools` and `model` are parsed but not applied.
- The pre-run summarizer call's usage is not added to the totals (`harness.rs:780-811`).
- System prompt has no date and no git branch/status.
- No RPC/CLI `continue`; `continue_run` after an Error/Aborted assistant message fails (`turn.rs:83-85`).

## Scope Map

| Finding | Task | | Finding | Task |
|---|---|---|---|---|
| 1 checkpoint per turn | 1 | | 20 subagent result/model | 21 |
| 2 wss `--session` shared file | 2 | | 20 subagent MCP allowlist, decl refresh | 22 |
| 3 ping/pong, busy-aware idle | 3 | | 21 deferred names, tool_search terms | 23 |
| 7 graceful shutdown | 4 | | 22 MCP `${VAR}` | 24 |
| 4 `max_turns` default | 5 | | 23 MCP HTTP server requests | 25 |
| 5 compaction carry-forward | 6 | | 24 MCP notif cap, capability-gated lists | 26 |
| 6 token counting, overflow retry | 7 | | 25 prompt template args | 27 |
| 8 partial text on stream error | 8 | | 26 skills budget, README hooks; `.claude/` discovery | 28, 40 |
| 9 SSE error/EOF/args/refusal | 9 | | 27 bridge default handler | 0 (delete; 29 superseded) |
| 10 UTF-8 across chunks | 10 | | 28 fuzzy edit ambiguity | 30 |
| 11 Anthropic temp/max_tokens | 11 | | 29 tini | 31 |
| 12 CA PEM bundle | 12 | | 30 spill cap | 32 |
| 13 `set_model` unknown id | 13 | | 31 atomic edit/write | 33 |
| 14 OpenAI cached tokens | 14 | | 32 argument leniency | 34 |
| 15 tool calls without `index` | 15 | | 33 signal exit, ANSI, NO_COLOR | 35 |
| 16 `run` exit codes | 16 | | 34 `find` dot dirs | 36 |
| 17 header timeout retries | 17 | | 35 `update_plan`, plan errors, skipped deps | 37 |
| 18 subagent budget | 18 | | 36 background shell | 38 |
| 19 frontmatter parser | 19 | | 37 per-command permission | 39 |
| 19 agent tool names, diagnostics | 20 | | | |

---

## Tasks

## Wave 0 — remove the bridge

### Task 0: Delete the bridge and the modules only it uses **[stronger model]** (cross-module)

**Files:**
- Delete: `src/bridge.rs`, `src/transport.rs`, `src/allocation.rs`, `src/engine.rs`, `src/policy.rs`, `src/replay.rs`, `src/context.rs`, `src/runtime.rs`, `src/artifact.rs`
- Delete: `tests/bridge.rs`, `tests/transport.rs`, `tests/allocation.rs`, `tests/engine.rs`, `tests/policy.rs`, `tests/replay.rs`, `tests/context.rs`, `tests/artifact.rs`; `tests/pilot.rs` and `tests/support/pilot.rs` **only if** they cannot compile without the deleted modules (check their imports first; `tests/support/mod.rs` stays — `trace_manifest`, `turn_loop`, `tool_execution`, `wire` use it)
- Delete: `Dockerfile` (distroless bridge image)
- Modify: `src/lib.rs` (drop the nine `pub mod` lines), `src/cli.rs:1`, `:18`, `:91-92`, `:110`, `:183`, `:189`, `:200`, `:360-375`, `:462-480` (`bridge_config_from_env`), `:1259-1322` (`parse_bridge`)
- Modify: `README.md:3`, `:12`, `:47`, `:156`; `ARCHITECTURE.md:23` and any row naming a deleted module; `benchmarks/BENCHMARK.md:98`
- Test: `tests/cli_wss_e2e.rs`

**Interfaces:**
- Removes: `Command::Bridge`, the `bridge` subcommand and its flags, `AGENT_CA_FILE` / allocation env handling used only by it. `plan.rs` and `wire.rs` are kept as they are; items in `wire.rs` that become unused stay unless clippy `-D warnings` rejects them (then delete exactly those).
- Changes: no subcommand → usage text on stderr, exit code 2 (D-52).

- [ ] **Step 1: Write the failing tests** `no_subcommand_prints_usage_and_exits_2` (spawn `BIN` with no args → exit 2, stderr contains `wss-serve`), `bridge_subcommand_is_unknown` (`BIN bridge` → exit 2, stderr names the unknown command).
- [ ] **Step 2: Run** `cargo test --release --locked --test cli_wss_e2e no_subcommand bridge_subcommand` → FAIL.
- [ ] **Step 3: Implement** D-52. Before deleting each file run `grep -rn "<module>::" src tests` and stop if anything outside the delete list uses it.
- [ ] **Step 4: Run** `cargo clippy --release --all-targets -- -D warnings && cargo test --release --locked --no-fail-fast && cargo test --release --locked --test trace_manifest` → PASS, 14/14. Record the new test count and binary size in the commit body.
- [ ] **Step 5: Commit** `git commit -m "refactor: remove the bridge command and the modules only it used"`

## Wave 1 — the run survives

### Task 1: Checkpoint the session after every turn

**Files:**
- Modify: `src/harness.rs:835-849` (extract header), `:1169-1265` (`run_with_loop` host construction), `:1278-1340` (`HarnessLoopHost` fields + `emit` `TurnEnd` arm)
- Test: `tests/harness_e2e.rs`

**Interfaces:**
- Consumes: `session::save_session(&Path, &SessionHeader, &[Message], &CodingPlanState)`, `complete_prefix_len(&[Message]) -> usize` (`src/harness.rs:2235`).
- Produces: `fn session_header(&self) -> SessionHeader` on `Harness` (used by `save_session` too). `HarnessLoopHost` gains `checkpoint: Option<(&'a Path, SessionHeader)>` and `base_messages: &'a [Message]` (borrow of `self.messages`; disjoint from the other field borrows).

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn session_checkpointed_after_each_turn() {
    // session_path = tmp/s.jsonl. Mock: request 1 -> SSE tool call read a.txt;
    // request 2 -> server signals a oneshot "req2 arrived", then waits on a second oneshot before answering "done".
    // While request 2 is held: load_session(tmp/s.jsonl) -> non-system messages ==
    //   [user "go", assistant{ToolCall read}, ToolResult(read)]
    // Release request 2; prompt Ok; file now also has the final assistant "done".
}
```

Extend `start_mock_server_raw` (`tests/harness_e2e.rs:94`) or add a gated variant; keep it in the test file.

- [ ] **Step 2: Run** `cargo test --release --locked --test harness_e2e session_checkpointed` → FAIL (file absent during request 2).
- [ ] **Step 3: Implement** D-18 in the `TurnEnd` arm, after the usage bookkeeping: `if let Some((path, header)) = &self.checkpoint { let out = &self.messages_out[..complete_prefix_len(&self.messages_out)]; let all = [self.base_messages, out].concat(); let _ = save_session(path, header, &all, &self.registry.plan_snapshot()); }`.
- [ ] **Step 4: Run** `cargo test --release --locked --test harness_e2e && cargo test --release --locked --test session_store` → PASS.
- [ ] **Step 5: Commit** `git add src/harness.rs tests/harness_e2e.rs && git commit -m "fix(harness): checkpoint the session after every turn"`

### Task 2: `wss-serve --session` writes one file per connection

**Files:**
- Modify: `src/wss_stream.rs:280-345` (`serve_wss`: per-connection `harness_cfg.session_path`)
- Modify: `src/cli.rs:143` help text for `--session` (note wss behaviour), `README.md:89`
- Test: `tests/cli_wss_e2e.rs`

**Interfaces:**
- Produces: private `fn connection_session_path(base: &Path, seq: u64) -> PathBuf` → `base.with_file_name(format!("{stem}-{unix_ms}-{seq}.{ext}"))` (`ext` defaults to `jsonl`). `seq` = an `AtomicU64` local to `serve_wss`. `Harness::new` is unchanged (the fresh path does not exist, so nothing loads). `HarnessStateSnapshot { …, pub session_file: Option<String> }` = file name of `config.session_path` (D-19); `src/harness.rs:165` and `state_snapshot`.

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn wss_session_file_per_connection() {
    // harness.session_path = tmp/sess/s.jsonl, pre-seeded with a session holding user "OLD".
    // conn A prompts "alpha", conn B prompts "beta" (mock LLM answers both).
    // read_dir(tmp/sess): s.jsonl unchanged (still only "OLD"), plus exactly two new files;
    // one contains "alpha" and not "beta"/"OLD", the other "beta" and not "alpha"/"OLD".
    // get_state on B right after connect: messageCount counts only the system message;
    //   sessionFile is the bare name of B's file, and load_session with A's sessionFile on a third connection shows "alpha".
}
```

- [ ] **Step 2: Run** `cargo test --release --locked --test cli_wss_e2e wss_session_file_per_connection` → FAIL.
- [ ] **Step 3: Implement** D-19 where `harness_cfg` is cloned per connection.
- [ ] **Step 4: Run** `cargo test --release --locked --test cli_wss_e2e && cargo test --release --locked --test interactions_permissions` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(wss): one session file per connection instead of a shared file"` (files: `src/wss_stream.rs src/harness.rs src/cli.rs README.md tests/cli_wss_e2e.rs`)

### Task 3: WSS ping/pong liveness; idle timer paused during a turn **[stronger model]**

**Files:**
- Modify: `src/wss_stream.rs:197-224` (`WssLimits` + `Default`), `:429-505` (connection loop), `:667-760` (`drive_rpc_session`: busy flag where the active turn is stored/cleared)
- Modify: `src/cli.rs` (`--ping-interval-secs`, next to `--idle-timeout-secs`), help text
- Modify: every `WssLimits { … }` literal in tests (`grep -n "WssLimits {" tests/*.rs`)
- Test: `tests/cli_wss_e2e.rs`

**Interfaces:**
- Produces: `WssLimits { …, pub ping_interval: Duration /* 30 s */, pub interaction_timeout: Duration /* 120 min */ }`. A pending interaction older than `interaction_timeout` is resolved as denied with `No answer within {n} min` (D-20) — implement where the broker waits for the answer (`src/agent/interactions.rs`), driven by a `tokio::time::timeout`.
- Produces: `pub async fn drive_rpc_session_observed<P>(harness, provider, cmd_rx, out_tx, cancel, busy: Arc<AtomicBool>)`; `drive_rpc_session` becomes a one-line wrapper passing a fresh `Arc`. `busy` is `true` exactly while an `ActiveTurn` exists.
- Connection loop: `last_inbound: Instant` updated on every inbound frame; `tokio::time::interval(ping_interval)` arm → if `last_inbound.elapsed() > 2 * ping_interval` cancel + close, else send `WsMessage::Ping(vec![].into())`; idle arm → if `busy.load()` reset and continue (D-20).

- [ ] **Step 1: Write the failing tests**

```rust
#[tokio::test]
async fn wss_ping_drops_unresponsive_peer() {
    // ping_interval 200 ms, idle 60 s. Client authenticates, then does not read (so no auto-Pong is flushed).
    // After 1 s the client reads: receives >=1 Ping, then Close or None within 2 s total.
}
#[tokio::test]
async fn wss_idle_paused_while_turn_runs() {
    // idle_timeout 300 ms, ping_interval 100 ms, permission_mode Ask. Mock LLM: bash tool call, then "done".
    // Client reads continuously (auto-Pong), receives the permission request, waits 1 s, answers allow_once.
    // Receives agent_end; connection still open.
}
#[tokio::test]
async fn unanswered_interaction_times_out_as_denied() {
    // interaction_timeout 300 ms, permission_mode Ask. Mock LLM: bash tool call, then "done". Client never answers.
    // The bash ToolResult is an error containing "No answer within"; agent_end arrives; connection still open.
}
```

Existing `wss_idle_timeout_closes_session` must stay green (default `ping_interval` 30 s). Test design assumes tungstenite queues the auto-Pong only when the client reads (unverified).

- [ ] **Step 2: Run** `cargo test --release --locked --test cli_wss_e2e wss_` → the two new tests FAIL.
- [ ] **Step 3: Implement** per Interfaces.
- [ ] **Step 4: Run** `cargo test --release --locked --test cli_wss_e2e && cargo test --release --locked --test interactions_permissions` → PASS.
- [ ] **Step 5: Commit** `git commit -m "feat(wss): server ping with pong timeout; idle timer paused while a turn runs"` (files: `src/wss_stream.rs src/cli.rs tests/*.rs`)

### Task 4: `serve_wss` waits for connections on shutdown

**Files:**
- Modify: `src/wss_stream.rs:300-335` (accept loop: `JoinSet`; cancel arm)
- Test: `tests/cli_wss_e2e.rs`

**Interfaces:**
- Consumes: Task 2 per-connection files.
- Produces: `const SHUTDOWN_GRACE: Duration = Duration::from_secs(10)`. Connection tasks go into a `tokio::task::JoinSet<()>`; finished ones reaped with `try_join_next()` each accept iteration; on cancel `timeout(SHUTDOWN_GRACE, async { while set.join_next().await.is_some() {} })`, then `Ok(())` (D-21).

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn serve_wss_waits_for_sessions_on_cancel() {
    // session_path = tmp/sess/s.jsonl; mock LLM streams one delta every 300 ms for 10 s.
    // Client prompts "keep me"; after the first delta, cancel the server token.
    // serve_wss returns within 3 s; at that moment read_dir(tmp/sess) has one file containing "keep me".
}
```

- [ ] **Step 2: Run** `cargo test --release --locked --test cli_wss_e2e serve_wss_waits` → FAIL (returns before the save).
- [ ] **Step 3: Implement** per Interfaces.
- [ ] **Step 4: Run** `cargo test --release --locked --test cli_wss_e2e` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(wss): wait for connection tasks on shutdown"`

### Task 5: Default turn cap and a reported max-turns stop

**Files:**
- Modify: `src/harness.rs:129` (default), `:2207-2222` (`finish_turn`), host fields `:1278-1302`, `run_with_loop` `:1169-1265`
- Modify: `src/cli.rs:761-767` (`--max-turns 0` → `None`), help `:143`, `README.md:89`
- Test: `tests/harness_e2e.rs`, `tests/cli_wss_e2e.rs`

**Interfaces:**
- Produces: `pub const DEFAULT_MAX_TURNS: usize = 200;` (D-22); `HarnessLoopHost { …, max_turns_hit: bool }`; `Harness { …, max_turns_reached: bool }` reset at the start of `run_with_loop`; `pub fn max_turns_reached(&self) -> bool`; `HarnessStateSnapshot { …, pub max_turns_reached: bool }` (D-22).

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn default_config_caps_turns() { assert_eq!(HarnessConfig::default().max_turns, Some(DEFAULT_MAX_TURNS)); }
#[tokio::test]
async fn max_turns_reached_is_reported() {
    // max_turns Some(2); mock returns a read tool call on every request.
    // prompt Ok; recorded requests == 2; harness.max_turns_reached() == true; a following run with a text-only reply -> false
}
// tests/cli_wss_e2e.rs
#[test]
fn max_turns_zero_means_unlimited() { /* parse_args("run --api-url http://x --max-turns 0 hi") -> harness.max_turns == None */ }
```

- [ ] **Step 2: Run** `cargo test --release --locked --test harness_e2e max_turns && cargo test --release --locked --test harness_e2e default_config_caps` → FAIL.
- [ ] **Step 3: Implement** per Interfaces; `finish_turn` sets `max_turns_hit` before returning `Decision::End`.
- [ ] **Step 4: Run** `cargo test --release --locked --test harness_e2e && cargo test --release --locked --test cli_wss_e2e` → PASS.
- [ ] **Step 5: Commit** `git commit -m "feat(harness): default turn cap and a reported max-turns stop"`

### Task 6: Compaction carries earlier summaries and the original task forward

**Files:**
- Modify: `src/session.rs:388-452` (`format_messages_for_summarizer` user truncation), `:531-613` (`summarize_dropped_messages`)
- Test: `tests/session_store.rs`

**Interfaces:**
- Produces (private): `const MAX_CARRIED_SUMMARY_CHARS: usize = 8_000; const MAX_ORIGINAL_REQUEST_CHARS: usize = 2_000;` `const MAX_ASSISTANT_NOTES: usize = 3; const MAX_ASSISTANT_NOTE_CHARS: usize = 500;` Rules per D-23; output order: opening tag, `Earlier summary:` block, `Original request:` block (first compaction only), today's sections, then `Recent assistant notes:` (oldest first). Reuse `truncate_chars`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn compaction_carries_previous_summary_whole() {
    // msgs: system, user "TASK line1\nTASK line2 <600 chars>", 6× (assistant tool call read f_i, tool result 2 KB)
    // compact_messages(keep_recent 500) -> summary 1 contains "Original request:" and "TASK line2"
    // append 6 more pairs; compact again -> the new first user message contains "Earlier summary:",
    //   "TASK line2" and summary 1's "Files touched/inspected:" line; it contains "Original request:" exactly once
    //   (the one carried inside summary 1 — the second compaction adds none)
}
#[test]
fn compaction_keeps_recent_assistant_notes() {
    // dropped: user task, then 5× (assistant text "note i" + tool call, tool result)
    // summary contains "Recent assistant notes:", "note 3", "note 4", "note 5" and not "note 1"; a 2 KB note is cut to 500 chars
}
#[test]
fn llm_summarizer_input_keeps_long_user_text() {
    // format_messages_for_summarizer(&[user 1500 chars], &plan, None) contains all 1500 chars
}
```

- [ ] **Step 2: Run** `cargo test --release --locked --test session_store compaction_carries llm_summarizer` → FAIL.
- [ ] **Step 3: Implement** D-23.
- [ ] **Step 4: Run** `cargo test --release --locked --test session_store && cargo test --release --locked --test harness_e2e compaction` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(session): carry earlier summaries and the original task through compaction"`

### Task 7: Correct context estimate; re-armable mid-run compaction; overflow → compact + retry **[stronger model]**

**Files:**
- Modify: `src/session.rs:279-343` (new `estimate_context_tokens`)
- Modify: `src/harness.rs:1825-1845` (`raw_active_token_estimate`), `:2007-2012` (`compute_context_breakdown` messages), `:2156-2179` (`prepare_next_turn`), `:2181-2205` (`stream`), host fields
- Modify: `src/provider.rs` (new `is_context_overflow`)
- Test: `tests/harness_e2e.rs`, `tests/session_store.rs`

**Interfaces:**
- Produces: `pub fn estimate_context_tokens(messages: &[Message]) -> u64` (system → `estimate_text_tokens` of content, min 1; others `estimate_message_tokens`); used by the three harness call sites above. `decl_tokens` in `prepare_next_turn` stays the single count of declarations (D-24).
- Produces: `pub fn is_context_overflow(err: &str) -> bool` in `src/provider.rs` — case-insensitive contains any of `context_length_exceeded`, `maximum context length`, `context window`, `prompt is too long`, `too many tokens`, `input is too long` (phrase list (unverified) beyond OpenAI/Anthropic docs).
- Produces: `HarnessLoopHost { …, rearm_at: u64, force_compact: bool, overflow_retried: bool }`. `prepare_next_turn` fires when `force_compact || tokens >= max(at, rearm_at)`; ineffective firing sets `rearm_at = tokens + keep_recent_tokens / 4` instead of `compact_at = None`. `stream`: on `Err(e)` with `is_context_overflow(&e)`, `compact_at.is_some()`, `!overflow_retried` → `compact_messages` on the outgoing `messages`; if compacted, set `overflow_retried`, `force_compact`, `compacted_mid_run`, resend once; otherwise return `Err(e)`.

- [ ] **Step 1: Write the failing tests**

```rust
// tests/session_store.rs
#[test]
fn context_estimate_ignores_system_metadata() {
    // system msg content 4000 chars with metadata sections duplicating it + toolsAdded [3 schemas]
    // estimate_context_tokens(&[sys]) == 1000; estimate_messages_tokens(&[sys]) > 2000 (documents the old double count)
}
// tests/harness_e2e.rs
#[tokio::test]
async fn context_overflow_error_compacts_and_retries_once() {
    // context_window 8192; 3 turns of 2 KB reads; request 4 -> HTTP 400 {"error":{"code":"context_length_exceeded","message":"maximum context length"}};
    // request 5 -> "done". prompt Ok; request 5 body contains "<compaction_summary"; 5 requests total
}
#[tokio::test]
async fn second_overflow_in_same_run_is_returned() { /* requests 4 and 5 both overflow -> prompt Err containing "maximum context length" */ }
#[tokio::test]
async fn mid_run_compaction_rearms_after_growth() {
    // threshold reached with a context that cannot shrink (one huge recent tool result), then 3 more 2 KB turns
    // -> a later request contains "<compaction_summary" (today the guard never fires again)
}
```

- [ ] **Step 2: Run** `cargo test --release --locked --test harness_e2e overflow rearms && cargo test --release --locked --test session_store context_estimate` → FAIL.
- [ ] **Step 3: Implement** per Interfaces. Remove the `ponytail: no-gain guard` comment; add `// ponytail: overflow retried once per run; per-turn retry if providers shrink windows mid-run`.
- [ ] **Step 4: Run** `cargo test --release --locked --test harness_e2e && cargo test --release --locked --test session_store && cargo test --release --locked --test trace_manifest` → PASS. Context-breakdown numbers change: update only assertions that encoded the double count, and say so in the commit body.
- [ ] **Step 5: Commit** `git commit -m "fix(harness): count system prompt once, re-arm mid-run compaction, compact and retry on context overflow"`

### Task 8: Keep streamed text when the stream fails mid-way

**Files:**
- Modify: `src/provider.rs:419-460` (spawned task error path), `:849-908` (`pump_sse_body` takes `&mut StreamAccumulator`)
- Test: `tests/provider_resilience.rs`

**Interfaces:**
- Changes: `pump_sse_body(reader, chunked, state: &mut StreamAccumulator, tx, cancel, idle) -> Result<(), String>`; the task creates `state`, and on `Err` builds the error message from `state.partial_message(stop)` plus `errorMessage` (instead of `content: Vec::new()`). Partial `ToolCall` blocks are already dropped from error responses before storing (commit 39e300f).

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn mid_stream_error_keeps_partial_text() {
    // 200 + delta "hello " + delta "world", then stall; stream_idle_timeout 300 ms
    // final message: stop_reason Error, text == "hello world", metadata errorMessage contains "idle"
}
```

- [ ] **Step 2: Run** `cargo test --release --locked --test provider_resilience mid_stream_error` → FAIL (empty content).
- [ ] **Step 3: Implement** per Interfaces.
- [ ] **Step 4: Run** `cargo test --release --locked --test provider_resilience && cargo test --release --locked --test harness_e2e` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(provider): keep streamed text in the error message when the stream fails"`

## Wave 2 — provider truth

### Task 9: SSE error chunks, truncated streams, incomplete tool args, refusals

**Files:**
- Modify: `src/provider.rs:1109-1121` (`apply_openai_chunk` head: `error` key), `:1251-1258` (OpenAI finish reasons), `:1467-1474` (Anthropic stop reasons), `:903-907` (EOF), `:1507-1590` (`finish_and_emit`: arg check)
- Test: `tests/provider_resilience.rs`

**Interfaces:**
- Consumes: Task 8 (errors carry partial text).
- Produces: `StreamAccumulator { …, stop_error: Option<String> }` set by refusal-type reasons; `finish_and_emit` emits an `error` event (stop `Error`, `errorMessage`) instead of `done` when `stop_error` is set or a tool call has non-empty unparsable `arguments_json` (D-25). EOF branch: `stop_reason.is_some()` → finish normally, else `Err("Provider stream ended before completion")`.

- [ ] **Step 1: Write the failing tests**

```rust
#[tokio::test] async fn openai_error_chunk_ends_with_error() { /* delta "a", then data: {"error":{"message":"overloaded"}} -> stop Error, errorMessage contains "overloaded", text "a" */ }
#[tokio::test] async fn eof_without_done_or_finish_is_error() { /* delta "a", close -> stop Error, "ended before completion" */ }
#[tokio::test] async fn eof_after_finish_reason_is_ok() { /* delta "a", finish_reason "stop", close (no [DONE]) -> stop Stop */ }
#[tokio::test] async fn truncated_tool_args_end_with_error() { /* tool_calls args "{\"path\":\"a", finish_reason "tool_calls", [DONE] -> stop Error, errorMessage contains "incomplete arguments" */ }
#[tokio::test] async fn content_filter_maps_to_error() { /* finish_reason "content_filter" -> Error "Provider stopped: content_filter" */ }
#[tokio::test] async fn anthropic_refusal_maps_to_error() { /* message_delta stop_reason "refusal" + message_stop -> Error "Provider stopped: refusal" */ }
```

Plus in `tests/harness_e2e.rs`: `truncated_tool_args_not_executed` — the read tool is never called (no ToolResult in history).

- [ ] **Step 2: Run** `cargo test --release --locked --test provider_resilience` → new tests FAIL.
- [ ] **Step 3: Implement** D-25.
- [ ] **Step 4: Run** `cargo test --release --locked --test provider_resilience && cargo test --release --locked --test harness_e2e && cargo test --release --locked --test trace_manifest` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(provider): surface error chunks, truncated streams, incomplete tool args and refusals as errors"`

### Task 10: Decode SSE only at line boundaries (UTF-8 split across chunks)

**Files:**
- Modify: `src/provider.rs:862-888` (chunked branch of `pump_sse_body`)
- Test: `tests/provider_resilience.rs`

**Interfaces:**
- Produces: a local `pending: Vec<u8>` in the chunked branch; after each chunk, the bytes up to and including the last `b'\n'` are decoded with `String::from_utf8_lossy` and pushed to `sse_buf`; the rest stays pending. The non-chunked branch already reads whole lines.

- [ ] **Step 1: Write the failing test** `chunked_utf8_split_across_chunks` — chunked body where the 2 bytes of `é` in `data: {…"content":"é"…}` sit in two HTTP chunks → text == `"é"`.
- [ ] **Step 2: Run** `cargo test --release --locked --test provider_resilience chunked_utf8` → FAIL (`"��"`).
- [ ] **Step 3: Implement** per Interfaces.
- [ ] **Step 4: Run** `cargo test --release --locked --test provider_resilience` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(provider): decode chunked SSE at line boundaries"`

### Task 11: Anthropic — no temperature with thinking; larger default max_tokens

**Files:**
- Modify: `src/provider.rs:1881` (`resolved_max`), `:2055-2057` (temperature)
- Test: `tests/provider_resilience.rs` (record the request body in the raw mock)

**Interfaces:**
- Produces: `const ANTHROPIC_DEFAULT_MAX_TOKENS: u32 = 8192;` (D-26).

- [ ] **Step 1: Write the failing tests** `anthropic_thinking_omits_temperature` (temperature Some(0.2), thinking_level "medium" → body has `thinking`, no `temperature`), `anthropic_default_max_tokens` (no max_tokens → body `max_tokens == 8192`), `anthropic_temperature_kept_without_thinking`.
- [ ] **Step 2: Run** `cargo test --release --locked --test provider_resilience anthropic_` → FAIL.
- [ ] **Step 3: Implement** D-26.
- [ ] **Step 4: Run** `cargo test --release --locked --test provider_resilience && cargo test --release --locked --test harness_e2e anthropic_` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(provider): no temperature with Anthropic thinking; default max_tokens 8192"`

### Task 12: CA files accept PEM bundles **[stronger model]** (TLS trust)

**Files:**
- Modify: `src/wss_stream.rs:226-259` (generalise `decode_pem_first_block` to all blocks; add loader)
- Modify: `src/provider.rs:759-770` (`transport.rs` is gone after Task 0)
- Test: `tests/provider_resilience.rs` (or a `#[cfg(test)]` module beside the loader if `tests/` cannot reach it — it is `pub`)

**Interfaces:**
- Produces: `fn decode_pem_blocks(pem: &str) -> Result<Vec<(String /* label */, Vec<u8>)>, String>`; `decode_pem_first_block` becomes `blocks[0]`. `pub fn load_ca_certs(path: &Path) -> Result<Vec<CertificateDer<'static>>, String>` — PEM → every `CERTIFICATE` block (error if none), else the raw bytes as one DER cert. The provider adds each to `RootCertStore` (D-27).

- [ ] **Step 1: Write the failing tests** (rcgen): `load_ca_certs_reads_every_pem_block` (two self-signed certs concatenated as PEM → 2), `load_ca_certs_accepts_der` (→ 1), `load_ca_certs_rejects_pem_without_cert` (only a key block → Err); and `provider_trusts_ca_bundle` — TLS mock signed by CA #2 of a two-cert bundle → stream Ok.
- [ ] **Step 2: Run** `cargo test --release --locked --test provider_resilience ca_` → FAIL.
- [ ] **Step 3: Implement** per Interfaces.
- [ ] **Step 4: Run** `cargo test --release --locked --test provider_resilience && cargo test --release --locked --test cli_wss_e2e` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(tls): accept PEM CA bundles with all certificates"`

### Task 13: `set_model` with an unknown id keeps the current spec

**Files:**
- Modify: `src/wss_stream.rs:1874-1923` (`checked_model_spec`)
- Test: `tests/interactions_permissions.rs`

**Interfaces:**
- Changes per D-28: the fallback is `reference.clone()` with `id`/`name` = `req.model_id` (else today's literal only if no reference exists); `req.context_window` → `cw.min(reference.context_window)` when a reference exists.

- [ ] **Step 1: Write the failing tests** `set_model_unknown_id_keeps_protocol_and_costs` (catalog: anthropic-protocol model with costs; set_model "other-id" → snapshot protocol anthropic, cost rates non-zero), `set_model_context_window_clamped` (catalog cw 200000, request 10_000_000 → 200000).
- [ ] **Step 2: Run** `cargo test --release --locked --test interactions_permissions set_model_` → FAIL.
- [ ] **Step 3: Implement** D-28.
- [ ] **Step 4: Run** same command → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(rpc): set_model keeps protocol and costs for unknown ids and clamps context window"`

### Task 14: OpenAI usage does not double-count cached tokens

**Files:**
- Modify: `src/provider.rs:1645-1661` (`normalize_openai_usage`)
- Test: `tests/provider_resilience.rs`

- [ ] **Step 1: Write the failing test** `openai_cached_tokens_not_double_counted` — usage `{prompt_tokens:1000, completion_tokens:10, prompt_tokens_details:{cached_tokens:800}}` → message usage `input 200, cacheRead 800, totalTokens 1010`.
- [ ] **Step 2: Run** `cargo test --release --locked --test provider_resilience openai_cached` → FAIL (`input 1000`).
- [ ] **Step 3: Implement** D-29 (`saturating_sub`). `cache_stats.rs:73` needs no change: it sums `input + cache_read + cache_write`, which is correct once `input` excludes cached.
- [ ] **Step 4: Run** `cargo test --release --locked --no-fail-fast` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(provider): OpenAI input usage excludes cached prompt tokens"`

### Task 15: Tool-call deltas without `index`

**Files:**
- Modify: `src/provider.rs:1205-1245` (tool-call delta loop)
- Test: `tests/provider_resilience.rs`

**Interfaces:**
- Rule: `index` present → today's behaviour. Missing → a chunk carrying an `id` different from the last entry's id opens `last_index + 1`; otherwise it continues the last entry. For a missing-index entry, a `name` is assigned when empty, never appended. (author's call)

- [ ] **Step 1: Write the failing test** `tool_calls_without_index_stay_separate` — two chunks, each a full tool call (`id` c1 `read`, `id` c2 `ls`), no `index` → two ToolCall blocks named `read` and `ls` with their own args.
- [ ] **Step 2: Run** → FAIL (one call named `readls`).
- [ ] **Step 3: Implement** the rule.
- [ ] **Step 4: Run** `cargo test --release --locked --test provider_resilience && cargo test --release --locked --test harness_e2e` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(provider): keep parallel tool calls apart when deltas omit index"`

### Task 16: `run` exit codes and visible errors

**Files:**
- Modify: `src/cli.rs:303-313` (`run` result), `:1324-1370` (`stream_events_to_terminal` text format)
- Modify: `README.md` (exit codes line under `run`)
- Test: `tests/cli_wss_e2e.rs` (spawn `BIN`)

**Interfaces:**
- Consumes: Task 5 `max_turns_reached()`, Task 9 error stops.
- Produces per D-31: after `Ok(msgs)`, last assistant stop `Error` → stderr `error: {errorMessage}`, exit 1; `Aborted` → exit 130; `max_turns_reached()` → stderr `stopped: reached --max-turns {n}`, exit 3. Text format prints `error: …` on a `MessageEnd` whose assistant stop is `Error`.

- [ ] **Step 1: Write the failing tests** `run_exits_nonzero_on_provider_error` (mock sends a delta then `data: {"error":…}` → exit code 1, stderr contains the message), `run_exits_3_on_max_turns` (`--max-turns 1`, mock tool call → 3).
- [ ] **Step 2: Run** `cargo test --release --locked --test cli_wss_e2e run_exits` → FAIL (exit 0).
- [ ] **Step 3: Implement** D-31.
- [ ] **Step 4: Run** `cargo test --release --locked --test cli_wss_e2e` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(cli): non-zero exit and printed error when a headless run fails or hits max turns"`

### Task 17: Response-header timeout is not retried

**Files:**
- Modify: `src/provider.rs:674-683` (`try_open_once` status-line read error)
- Test: `tests/provider_resilience.rs`

- [ ] **Step 1: Write the failing test** `header_timeout_not_retried` — server accepts and never answers; `timeout` 300 ms, `max_retries` 3 → Err "Provider response timed out", connections == 1, elapsed < 1000 ms.
- [ ] **Step 2: Run** → FAIL (4 connections).
- [ ] **Step 3: Implement** D-30: the tuple's retry flag is `false` when the error is `READ_TIMED_OUT`; other read errors keep `!cancel.is_cancelled()`.
- [ ] **Step 4: Run** `cargo test --release --locked --test provider_resilience` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(provider): do not retry a response-header timeout"`

## Wave 3 — subagents, skills, MCP

### Task 18: Subagent turn budget with a final summary turn

**Files:**
- Modify: `src/agent/subagents.rs:15-28` (`CustomAgent.max_turns: Option<usize>`), `:135-204` (parse `max-turns` / `maxTurns`)
- Modify: `src/harness.rs:1520-1640` (`SubagentHost`: `budget`, `final_summary`; `stream` / `finish_turn`), `:1716-1727` (details)
- Test: `tests/harness_e2e.rs`

**Interfaces:**
- Produces: `const DEFAULT_SUBAGENT_MAX_TURNS: usize = 25;` `SubagentHost { …, budget: usize, final_summary: bool }`. `finish_turn`: at budget with non-empty `_tools` and not yet `final_summary` → set it, return `Decision::Default`; else `End`. `stream` when `final_summary`: `tools: vec![]` and append user text `Turn budget reached. Reply with your findings so far; do not call tools.` to the outgoing messages. Details `{"agent","model","turns","budgetExhausted"}` (D-32).

- [ ] **Step 1: Write the failing test** `subagent_budget_ends_with_summary_turn` — agent file `max-turns: 2`; mock: child turns 1–2 tool calls, turn 3 text "summary"; delegate result text == "summary", details.budgetExhausted == true, request 3 has no `tools`.
- [ ] **Step 2: Run** `cargo test --release --locked --test harness_e2e subagent_budget` → FAIL.
- [ ] **Step 3: Implement** per Interfaces.
- [ ] **Step 4: Run** `cargo test --release --locked --test harness_e2e && cargo test --release --locked --test skills_instructions` → PASS.
- [ ] **Step 5: Commit** `git commit -m "feat(subagents): configurable turn budget with a final no-tools summary turn"`

### Task 19: Frontmatter — flow lists, unindented lists, multi-line plain values

**Files:**
- Modify: `src/agent/frontmatter.rs:60-145` (`parse_simple_yaml_map`), `:147-183` (`parse_yaml_scalar`)
- Test: `tests/skills_instructions.rs`

**Interfaces:**
- Rules: value `[a, b]` → `Value::Array` of scalars (split on `,`, trim, quotes honoured); `key:` followed by lines starting with `- ` at column 0 → array; a plain scalar followed by more-indented non-`key:` lines → joined with single spaces. Existing block (`|`, `>`) and nested-map behaviour unchanged.

- [ ] **Step 1: Write the failing tests** `frontmatter_flow_list`, `frontmatter_unindented_list` (`tools:\n- read\n- grep`), `frontmatter_multiline_plain_value` (`description: first\n  second` → `"first second"`).
- [ ] **Step 2: Run** `cargo test --release --locked --test skills_instructions frontmatter_` → FAIL.
- [ ] **Step 3: Implement** the rules.
- [ ] **Step 4: Run** `cargo test --release --locked --test skills_instructions` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(frontmatter): parse flow lists, unindented lists and folded plain values"`

### Task 20: Agent tool names — case, aliases, diagnostics

**Files:**
- Modify: `src/agent/subagents.rs:53-117` (collect diagnostics), `:119-133` (`insert_agent_file`), `:135-137` (parse failure)
- Modify: `src/harness.rs:1644-1676` (`run_delegated_subagent` tool list), Harness init (merge agent diagnostics into `diagnostics`)
- Test: `tests/skills_instructions.rs`, `tests/harness_e2e.rs`

**Interfaces:**
- Produces: `pub fn load_custom_agents_with_diagnostics(...) -> (Vec<CustomAgent>, Vec<String>)`; `load_custom_agents` = `.0`. A file that fails `parse_frontmatter` yields diagnostic `agent {path}: {err}`.
- Produces: `pub fn normalize_agent_tool(name: &str) -> Option<String>` in `subagents.rs` (D-33 alias table, then lowercase if in `ALL_TOOL_NAMES`; `mcp__…` returned unchanged). `run_delegated_subagent` maps the list; dropped names go to details `skippedTools`.

- [ ] **Step 1: Write the failing tests** `agent_tool_aliases_normalize` (`Read, Glob, TodoWrite, WebFetch` → `read, find, update_plan`, `WebFetch` skipped), `invalid_agent_file_reports_diagnostic`, and `delegate_with_capitalised_tools_runs` (harness_e2e: agent `tools: Read, Grep` → delegate succeeds, details.skippedTools == []).
- [ ] **Step 2: Run** `cargo test --release --locked --test skills_instructions agent_ && cargo test --release --locked --test harness_e2e delegate_with_capitalised` → FAIL.
- [ ] **Step 3: Implement** per Interfaces.
- [ ] **Step 4: Run** `cargo test --release --locked --test skills_instructions && cargo test --release --locked --test harness_e2e` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(subagents): case-insensitive tool names with aliases; report invalid agent files"`

### Task 21: Subagent result — errors, usage, reply cap, model mapping

**Files:**
- Modify: `src/harness.rs:1529-1536` (`SubagentHost::emit`: sum usage), `:1680-1686` (model), `:1708-1735` (result), `:1468-1491` (parent adds child usage)
- Test: `tests/harness_e2e.rs`

**Interfaces:**
- Produces per D-34: `SubagentHost { …, usage: UsageTotals }` (via `add_usage_to_totals` from `TurnEnd` metadata, as `HarnessLoopHost` does); details gain `usage`; the parent's `execute` adds it to `self.usage`. Reply → `truncate_output(&reply, Keep::Head, &spill_dir(shell_env))`.

- [ ] **Step 1: Write the failing tests** `subagent_error_is_tool_error` (child stream error → delegate ToolResult `is_error`, text contains "failed"), `subagent_usage_added_to_parent` (child usage input 50 → parent totals include it), `subagent_inherit_model_uses_parent` (`model: inherit` → child request model == parent id, details.modelNote present), `subagent_reply_truncated` (60 KB reply → result contains "truncated").
- [ ] **Step 2: Run** `cargo test --release --locked --test harness_e2e subagent_` → FAIL.
- [ ] **Step 3: Implement** D-34.
- [ ] **Step 4: Run** `cargo test --release --locked --test harness_e2e` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(subagents): propagate child errors and usage, cap replies, map inherit/unknown models"`

### Task 22: Subagent MCP allowlist and declaration refresh **[stronger model]** (tool exposure)

**Files:**
- Modify: `src/tools/mod.rs:84-140` (field), `:176-262` (`sync_mcp_tools` filter)
- Modify: `src/harness.rs:1670-1676` (attach with allowlist), `:1600-1612` (`SubagentHost::execute` refresh)
- Test: `tests/mcp_parity.rs`

**Interfaces:**
- Produces: `ToolRegistry::with_mcp_allowlist(self, patterns: Vec<String>) -> Self` (`None` = all); `sync_mcp_tools` skips infos whose `qualified_name` neither equals a pattern nor starts with a pattern ending in `*` (prefix before `*`). `run_delegated_subagent` sets it from the `mcp__` entries when `agent.tools` is non-empty (D-33). `SubagentHost::execute` ends with `self.declarations = self.registry.declarations();` (as `HarnessLoopHost::execute` does at `:1515-1516`).

- [ ] **Step 1: Write the failing tests** `subagent_mcp_tools_follow_allowlist` (MCP server with tools a, b; agent `tools: read, mcp__srv__a` → child request declares `mcp__srv__a`, not `mcp__srv__b`), `subagent_tool_search_activates_next_turn` (deferred MCP tool; child calls tool_search then the tool → executed).
- [ ] **Step 2: Run** `cargo test --release --locked --test mcp_parity subagent_` → FAIL.
- [ ] **Step 3: Implement** per Interfaces.
- [ ] **Step 4: Run** `cargo test --release --locked --test mcp_parity && cargo test --release --locked --test harness_e2e` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(subagents): honour MCP tools allowlist and refresh declarations after tool_search"`

### Task 23: Deferred tool names visible; `tool_search` matches terms

**Files:**
- Modify: `src/tools/mod.rs:336-345` (`declarations`: tool_search description), `:683-735` (`execute_tool_search`)
- Test: `tests/code_tools.rs`

**Interfaces:** per D-35; the extra description text is built in `declarations()` only (static metadata unchanged).

- [ ] **Step 1: Write the failing tests** `tool_search_declaration_lists_deferred_names` (deferred `grep, ls` → tool_search description contains `Deferred tools: grep, ls`), `tool_search_matches_any_term` (query `"search files"` activates `grep`, whose description has "Search", and not unrelated tools; ranking: tool with 2 hits first).
- [ ] **Step 2: Run** `cargo test --release --locked --test code_tools tool_search_` → FAIL.
- [ ] **Step 3: Implement** D-35.
- [ ] **Step 4: Run** `cargo test --release --locked --test code_tools && cargo test --release --locked --test mcp_parity` → PASS.
- [ ] **Step 5: Commit** `git commit -m "feat(tools): list deferred tool names and match tool_search by terms"`

### Task 24: MCP config `${VAR}` expansion **[stronger model]** (secret handling)

**Files:**
- Modify: `src/mcp_client.rs:684-740` (`connect_one`: expand before spawn / before building `ServerConn::Http`)
- Test: `tests/mcp_parity.rs`

**Interfaces:**
- Produces: `pub fn expand_env_refs(s: &str, lookup: &dyn Fn(&str) -> Option<String>) -> Result<String, String>` (`${NAME}`, `${NAME:-default}`; `NAME` = `[A-Za-z_][A-Za-z0-9_]*`; anything else left literal). `connect_one` passes a lookup that returns `std::env::var(k).ok()` unless `is_secret_env_name(k)` and `k` is not in the server's `env_passthrough` (case-insensitive) — that case is a distinct error (D-36). `Err` is mapped to D-36's two messages. Expanded stdio env values flow into the existing secret redaction (`mcp_stdio.rs:321-333`) unchanged.

- [ ] **Step 1: Write the failing tests** `expand_env_refs_rules` (set / default / unset error / `$NAME` without braces untouched), `mcp_unset_env_ref_fails_server` (HTTP config url `http://127.0.0.1:1/${MCP_TEST_UNSET_9F3}` → status failed, error contains `MCP_TEST_UNSET_9F3 is not set`), `mcp_secret_env_ref_needs_passthrough` (process env `MCP_TEST_API_KEY=sk-test-12345678`; HTTP header `Authorization: Bearer ${MCP_TEST_API_KEY}` without passthrough → server failed, error contains `secret-looking` and not `sk-test`; with `envPassthrough: ["MCP_TEST_API_KEY"]` → the mock receives the expanded header).
- [ ] **Step 2: Run** `cargo test --release --locked --test mcp_parity expand_env mcp_unset` → FAIL.
- [ ] **Step 3: Implement** D-36.
- [ ] **Step 4: Run** `cargo test --release --locked --test mcp_parity` → PASS.
- [ ] **Step 5: Commit** `git commit -m "feat(mcp): expand \${VAR} references in server config at connect time"`

### Task 25: MCP HTTP answers server requests **[stronger model]** (protocol + id matching)

**Files:**
- Modify: `src/mcp_stdio.rs:570-600` (extract the reply builder)
- Modify: `src/mcp_client.rs:1569-1716` (`rpc_http_async`: classify; return server requests), `:1120-1155` (caller posts replies)
- Test: `tests/mcp_parity.rs`

**Interfaces:**
- Produces: `pub(crate) fn server_request_reply(method: &str, id: &Value, root_uri: &str) -> Value` in `mcp_stdio.rs`; `dispatch` uses it.
- Changes: `rpc_http_async` returns `(Value, Option<String>, Vec<Value> /* server requests */)`; a message with `method` and `id` is pushed there and never matched (D-37). A request object without `method` (a reply) is fire-and-forget like a notification. The caller posts each reply with the same headers/session.

- [ ] **Step 1: Write the failing test** `http_server_request_in_post_stream_is_answered` — HTTP mock answers `tools/list` with SSE: first `{"jsonrpc":"2.0","id":<our id>,"method":"roots/list"}`, then our real response. Connect succeeds with the tools; the mock then receives a POST whose body has that id and `result.roots[0].uri` starting with `file://`.
- [ ] **Step 2: Run** `cargo test --release --locked --test mcp_parity http_server_request` → FAIL (`roots/list` taken as our response).
- [ ] **Step 3: Implement** per Interfaces.
- [ ] **Step 4: Run** `cargo test --release --locked --test mcp_parity` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(mcp): answer server requests inside HTTP responses instead of matching them by id"`

### Task 26: MCP notification cap; capability-gated optional lists

**Files:**
- Modify: `src/mcp_client.rs:740-745` (stdio forwarder push), `:1481-1502` (`push_notif_to_sinks`), `:838-900` (`handshake` optional lists)
- Test: `tests/mcp_parity.rs`

**Interfaces:**
- Produces: `const MAX_STORED_NOTIFICATIONS: usize = 256;` and `fn push_capped(store: &Mutex<Vec<McpServerNotification>>, n: McpServerNotification)` used by both push sites. `handshake` reads `init_resp["capabilities"]` and skips lists not advertised (D-38).

- [ ] **Step 1: Write the failing tests** `notification_store_is_capped` (server emits 300 notifications → stored len 256, first stored is #45), `handshake_skips_unadvertised_lists` (server without `resources` capability whose `resources/list` never answers → connect `connected` well inside the timeout).
- [ ] **Step 2: Run** `cargo test --release --locked --test mcp_parity notification_store handshake_skips` → FAIL.
- [ ] **Step 3: Implement** per Interfaces.
- [ ] **Step 4: Run** `cargo test --release --locked --test mcp_parity` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(mcp): cap stored notifications; list resources and prompts only when advertised"`

### Task 27: Prompt templates keep arguments and literal `$NN`

**Files:**
- Modify: `src/agent/prompt.rs:75-128` (`substitute_args`), `:210-223` (`expand_prompt_template`)
- Test: `tests/skills_instructions.rs`

**Interfaces:** per D-39. Placeholder detection = the same regex `is_match` on the template.

- [ ] **Step 1: Write the failing tests** `template_without_placeholder_appends_arguments` (`/review src/a.rs` on template "Review the code." → ends with `\n\nARGUMENTS: src/a.rs`), `template_keeps_multi_digit_dollar` (`"costs $100 for $1"` with args `["x"]` → `"costs $100 for x"`).
- [ ] **Step 2: Run** `cargo test --release --locked --test skills_instructions template_` → FAIL.
- [ ] **Step 3: Implement** D-39.
- [ ] **Step 4: Run** `cargo test --release --locked --test skills_instructions` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(prompts): append arguments to templates without placeholders; keep literal \$NN"`

### Task 28: Skills description budget; README stops promising hooks

**Files:**
- Modify: `src/agent/skills.rs:304-344` (`format_skills_for_prompt`), its caller's diagnostics
- Modify: `README.md:43` (trust row: "workspace configs and MCP servers")
- Test: `tests/skills_instructions.rs`

**Interfaces:** `const MAX_SKILL_DESCRIPTIONS_CHARS: usize = 8_000;` (D-40). Over-budget entries: `<skill><name>…</name><location>…</location></skill>`. Signature unchanged; the caller computes the same budget to record `skills: N descriptions omitted (budget 8000 chars)` (keep the arithmetic in one helper `fn skills_over_budget(skills) -> usize`).

- [ ] **Step 1: Write the failing test** `skills_prompt_respects_description_budget` (12 skills × 1,000-char descriptions → output contains 8 `<description>` elements and 12 `<location>` elements).
- [ ] **Step 2: Run** `cargo test --release --locked --test skills_instructions skills_prompt_respects` → FAIL.
- [ ] **Step 3: Implement**; fix the README row.
- [ ] **Step 4: Run** `cargo test --release --locked --test skills_instructions` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(skills): cap skill descriptions in the prompt; drop hooks from README"`

### Task 29: ~~Bridge default handler runs read-only and untrusted~~ — superseded by Task 0 (D-52)

No work. The number is kept so later task numbers do not move.

### Task 40: Discover `.claude/skills`, `.claude/agents`, `.claude/commands`

**Files:**
- Modify: `src/agent/skills.rs` (project and user search roots), `src/agent/subagents.rs:53-117` (agent roots), `src/agent/prompt.rs` (`load_prompt_templates` roots)
- Modify: `README.md` (discovery locations table)
- Test: `tests/skills_instructions.rs`

**Interfaces:**
- Consumes: Task 19 (frontmatter lists), Task 20 (tool aliases + diagnostics) — Claude Code agent files only work with both.
- Rule (D-53): each existing root list gains the `.claude` sibling **after** the `.agent` / `.agents` entries, so the existing first-wins de-duplication keeps `.agent(s)/` on a clash; the shadowed path goes to diagnostics. `.claude/commands/*.md` are loaded as prompt templates (same parser; frontmatter `description` and `argument-hint` honoured if the parser already reads them, other keys ignored). Trust gate unchanged: project `.claude/` resources are skipped in an untrusted workspace and counted in `has_project_resources`.

- [ ] **Step 1: Write the failing tests** `skills_discovered_under_dot_claude`, `agents_discovered_under_dot_claude`, `commands_discovered_under_dot_claude_as_templates` (`.claude/commands/review.md` → `/review x` expands it), `dot_agent_wins_over_dot_claude_on_clash` (same skill name in both → `.agent` body used, diagnostic names the `.claude` path), `dot_claude_resources_skipped_when_untrusted`.
- [ ] **Step 2: Run** `cargo test --release --locked --test skills_instructions dot_claude dot_agent_wins` → FAIL.
- [ ] **Step 3: Implement** D-53.
- [ ] **Step 4: Run** `cargo test --release --locked --test skills_instructions && cargo test --release --locked --test harness_e2e` → PASS.
- [ ] **Step 5: Commit** `git commit -m "feat(discovery): load skills, agents and commands from .claude directories"`

## Wave 4 — tools

### Task 30: Fuzzy edit rejects ambiguous candidates

**Files:**
- Modify: `src/agent/diff.rs:235-257` (`locate`)
- Test: `tests/tool_parity.rs`

**Interfaces:** per D-42 — within one replacer: gather `(candidate_index, start, end)` for all candidates; sort by start and merge overlapping spans into sites; 0 sites → next replacer; disproportionate check per candidate as today; 1 site → `Ok` with the span of the lowest `candidate_index` in that site; > 1 site → `replace_all ? Ok(one span per site, lowest candidate_index) : Err(ERR_MULTIPLE)`.

- [ ] **Step 1: Write the failing test** `fuzzy_edit_rejects_two_distinct_trimmed_matches` — body has two blocks equal after trimming (`"  foo()\n"` and `"\tfoo()\n"`), `oldText "foo() "` → Err == ERR_MULTIPLE text. Plus the guard `fuzzy_edit_single_site_with_nested_candidates_still_applies` — body has one `"    foo()\n"`, `oldText "foo() "` → edit applies (`trimmed_boundary` yields `foo()` and the whole line for that one place; an exact-span dedup would wrongly report multiple matches). This guard passes before and after.
- [ ] **Step 2: Run** `cargo test --release --locked --test tool_parity fuzzy_edit_rejects` → FAIL (first block edited).
- [ ] **Step 3: Implement** D-42.
- [ ] **Step 4: Run** `cargo test --release --locked --test tool_parity && cargo test --release --locked --test skills_instructions` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(edit): treat distinct fuzzy candidates as ambiguous"`

### Task 31: `tini` as PID 1 in the sandbox image **[unix]**

**Files:**
- Modify: `Dockerfile.sandbox:12-20` (add `tini` to apt list), `:31` (`ENTRYPOINT ["/usr/bin/tini", "--", "rust-lightweight-agent"]`)

- [ ] **Step 1: Write the failing check** — `docker build -f Dockerfile.sandbox -t rla-sbx . && docker run --rm --entrypoint sh rla-sbx -c 'cat /proc/1/comm'` prints `sh` today; the check after the change is `docker run --rm rla-sbx --version` succeeds and `docker inspect rla-sbx --format '{{json .Config.Entrypoint}}'` starts with `"/usr/bin/tini"`. (Docker availability and the Debian path `/usr/bin/tini` (unverified).)
- [ ] **Step 2: Implement** D-43.
- [ ] **Step 3: Verify** the commands above; `cargo test` unaffected.
- [ ] **Step 4: Commit** `git commit -m "fix(docker): run the sandbox agent under tini to reap orphans"`

### Task 32: Cap the shell spill file

**Files:**
- Modify: `src/tools/shell.rs:166-232` (`OutState`: `spill_bytes`, cap)
- Test: `tests/tool_parity.rs`

**Interfaces:** `pub const MAX_SPILL_BYTES: u64 = 32 << 20;` (D-44). Past the cap: one line `\n[agent: output beyond {MAX_SPILL_BYTES} bytes not saved]\n`, then no more writes.

- [ ] **Step 1: Write the failing test** `bash_spill_file_is_capped` — `yes | head -c 40000000` → result mentions the spill path; `metadata(path).len() <= MAX_SPILL_BYTES + 128`; file ends with the marker.
- [ ] **Step 2: Run** `cargo test --release --locked --test tool_parity bash_spill_file_is_capped` → FAIL (40 MB file).
- [ ] **Step 3: Implement** D-44.
- [ ] **Step 4: Run** `cargo test --release --locked --test tool_parity && cargo test --release --locked --test code_tools` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(shell): cap the spilled output file"`

### Task 33: Atomic `edit` / `write` **[unix]**

**Files:**
- Modify: `src/session.rs:107-227` (extract `write_file_atomic` from `save_session` + `publish`)
- Modify: `src/tools/edit.rs:144-145`, `src/tools/write.rs:46-51`
- Test: `tests/tool_parity.rs`

**Interfaces:**
- Produces: `pub(crate) fn write_file_atomic(path: &Path, bytes: &[u8], perms: Option<fs::Permissions>) -> Result<(), String>` — today's 16-try unique temp + `publish` (create_new, fsync, rename, unix dir fsync), with `perms` applied to the temp before rename. `save_session` calls it with `None` (keeps 0600). `edit`/`write`: if the target is a symlink, `fs::canonicalize` it (already jail-checked by `resolve_for_write` / `resolve_existing_for_write`) and write the real file; `perms` = existing file's `metadata().permissions()`. `write_file_atomic` returns a distinct error for a failed rename (after removing the temp); `edit`/`write` then fall back to `fs::write` on the real path (D-45). `save_session` does not fall back.

- [ ] **Step 1: Write the failing tests** `#[cfg(unix)] write_keeps_file_mode` (0o755 file overwritten by `write` → mode still 0o755; today `fs::write` keeps it, so this pins the new path), `#[cfg(unix)] edit_keeps_file_mode`, `edit_leaves_no_temp_files` (edit → `read_dir` has only the file), `#[cfg(unix)] edit_through_inside_symlink_keeps_link` (`l -> real.txt`; edit `l` → `l` is still a symlink, `real.txt` changed). Keep `write_through_inside_symlink_still_works` green. Crash atomicity itself is already pinned by `tests/session_store.rs` on the shared `publish`.
- [ ] **Step 2: Run** `cargo test --release --locked --test tool_parity keeps_file_mode edit_` on Linux → `edit_through_inside_symlink_keeps_link` is the regression guard; on Windows only `edit_leaves_no_temp_files` runs (passes before and after — it guards the temp cleanup).
- [ ] **Step 3: Implement** per Interfaces. Add `#[cfg(unix)] write_falls_back_when_rename_fails` only if a rename failure can be forced without root (e.g. target is a directory mount point — otherwise leave the fallback covered by review and say so in the commit body).
- [ ] **Step 4: Run** `cargo test --release --locked --test tool_parity && cargo test --release --locked --test session_store && cargo test --release --locked --test code_tools` → PASS (Linux too).
- [ ] **Step 5: Commit** `git commit -m "fix(tools): atomic edit and write that keep file mode and symlinks"`

### Task 34: Lenient tool arguments

**Files:**
- Modify: `src/tools/mod.rs:388-394` (`prepare_arguments`: `normalize_common_args` before the `edit` branch)
- Test: `tests/code_tools.rs`

**Interfaces:** `fn normalize_common_args(tool: &str, args: &mut Fields)` (private) per D-46; never overwrites a key that is already present.

- [ ] **Step 1: Write the failing tests** `read_accepts_file_path_and_string_offset` (`{"file_path":"a.txt","offset":"2"}` → line 2 shown), `edit_accepts_old_string_new_string`, `bash_accepts_description_and_string_timeout`, `grep_accepts_string_bool`, `unknown_key_still_rejected` (`{"path":"a","bogus":1}` → Err).
- [ ] **Step 2: Run** `cargo test --release --locked --test code_tools accepts unknown_key` → FAIL.
- [ ] **Step 3: Implement** D-46.
- [ ] **Step 4: Run** `cargo test --release --locked --test code_tools && cargo test --release --locked --test tool_parity` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(tools): accept common argument aliases and stringified numbers and booleans"`

### Task 35: Shell — signal exit codes, ANSI stripping, NO_COLOR **[unix]**

**Files:**
- Modify: `src/tools/shell.rs:453` (exit code), `:316-345` (child env), `:536-548` (`sanitize_binary_output`)
- Test: `tests/tool_parity.rs`

**Interfaces:** per D-47. `fn strip_ansi(s: &str) -> String` removes `ESC [ … final byte 0x40–0x7E` and `ESC ] … (BEL | ESC \)`; called before the control-char filter. Unix: `ExitStatusExt::signal()` → `128 + sig`, prefix text `Command killed by signal {sig}`.

- [ ] **Step 1: Write the failing tests** `bash_strips_ansi_sequences` (`printf '\033[31mred\033[0m \033]0;t\007ok'` → `"red ok"`), `bash_sets_no_color_and_dumb_term` (`echo "$NO_COLOR $TERM"` → `"1 dumb"`), `#[cfg(unix)] bash_reports_signal_death` (`kill -9 $$` → exit code 137, text contains `signal 9`).
- [ ] **Step 2: Run** `cargo test --release --locked --test tool_parity bash_` → FAIL.
- [ ] **Step 3: Implement** D-47.
- [ ] **Step 4: Run** `cargo test --release --locked --test tool_parity && cargo test --release --locked --test code_tools` → PASS (Linux too).
- [ ] **Step 5: Commit** `git commit -m "fix(shell): report signal deaths, strip ANSI sequences, set NO_COLOR and TERM=dumb"`

### Task 36: `find` walks dot directories the pattern names

**Files:**
- Modify: `src/tools/find.rs:75-87` (`filter_entry`)
- Test: `tests/code_tools.rs`

**Interfaces:** per D-48 — `let wants_dot = pattern.split('/').any(|s| s.starts_with('.') && s != "." && s != "..")`; filter: depth 0 → keep; name `.git` → drop; dot name → keep only if `wants_dot`.

- [ ] **Step 1: Write the failing tests** `find_includes_dot_dir_when_named` (`.github/workflows/ci.yml`, pattern `.github/**/*.yml` → found), `find_still_skips_dot_dirs_by_default` (`**/*.yml` → not found), `find_never_walks_git_dir`.
- [ ] **Step 2: Run** `cargo test --release --locked --test code_tools find_` → first test FAIL.
- [ ] **Step 3: Implement** D-48.
- [ ] **Step 4: Run** `cargo test --release --locked --test code_tools && cargo test --release --locked --test tool_parity` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(find): search dot directories when the pattern names them"`

### Task 37: Plans — `update_plan` read-only, named errors, skipped deps

**Files:**
- Modify: `src/tools/mod.rs:41` (`READ_ONLY_TOOLS` + `update_plan`), `:980-987` (`read_only: true`)
- Modify: `src/plan.rs:29-87` (`validate` → `validate_named`), `src/tools/plan.rs:113-118`
- Test: `tests/plan.rs`, `tests/code_tools.rs`

**Interfaces:**
- Produces: `pub fn validate_named(items: &[Item]) -> Result<(), (Fault, String)>` (messages e.g. `item "b": depends on unknown id "x"`, `item "c": active but dependency "a" is not done`, `more than one active item: "a", "c"`, `dependency cycle among: …`); `validate` = `validate_named(items).map_err(|(f, _)| f)`. `Skipped` satisfies a dependency like `Done` (D-49). The tool error becomes `Invalid plan: {msg}`.

- [ ] **Step 1: Write the failing tests** (`tests/plan.rs`) `skipped_dependency_is_satisfied`, `validate_named_names_the_item`; (`tests/code_tools.rs`) `update_plan_available_in_read_only_mode`.
- [ ] **Step 2: Run** `cargo test --release --locked --test plan && cargo test --release --locked --test code_tools update_plan_available` → FAIL.
- [ ] **Step 3: Implement** D-49.
- [ ] **Step 4: Run** `cargo test --release --locked --test plan && cargo test --release --locked --test code_tools` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(plan): update_plan is read-only; skipped deps satisfy; errors name the item"`

### Task 38: Background-process guidance in the shell tool

**Files:**
- Modify: `src/tools/shell.rs:135-140` (`guidelines`)
- Test: `tests/code_tools.rs`

**Interfaces:** one guideline (bash): `For long-running processes (dev servers, watchers) start them in the background with output redirected, e.g. \`cmd > /tmp/app.log 2>&1 &\`, then read the log; the call returns about 2 s after the shell exits.` PowerShell: `Start-Process -NoNewWindow -RedirectStandardOutput <file>`. That background children survive a normal tool return is (unverified) — Step 1 pins it.

- [ ] **Step 1: Write the failing tests** `bash_guidelines_mention_background` (registry bash `prompt_guidelines` contains `2>&1 &`), `#[cfg(unix)] bash_background_process_survives_return` (`sleep 5 > /dev/null 2>&1 & echo $!` → pid alive after the tool returns; kill it in cleanup).
- [ ] **Step 2: Run** `cargo test --release --locked --test code_tools bash_` → FAIL.
- [ ] **Step 3: Implement** D-50. If the survival test fails on Linux, stop and raise it with the owner (Q-7) instead of changing process handling.
- [ ] **Step 4: Run** `cargo test --release --locked --test code_tools` → PASS.
- [ ] **Step 5: Commit** `git commit -m "docs(shell): guide the model to background long-running processes"`

### Task 39: Session allow for shell is scoped to a command prefix **[stronger model]** (security)

**Files:**
- Modify: `src/agent/interactions.rs:237-280` (`evaluate_tool`), `:340-360` (`allow_session` branch), state struct (new `allowed_commands`)
- Modify: `src/harness.rs:1741-1790` (`authorize_tool_call` passes the command)
- Test: `tests/interactions_permissions.rs`

**Interfaces:**
- Changes: `pub fn evaluate_tool(&self, tool_name: &str, is_read_only: bool, command: Option<&str>) -> PermissionDecision` (all callers updated; `command` = `args["command"]` for bash/powershell). Produces `pub enum CommandRule { Prefix(String), Exact(String) }` and `pub fn command_rule(cmd: &str) -> CommandRule` (D-51: metacharacter or flag-first or one word → `Exact(trimmed cmd)`; else `Prefix("tok1 tok2")`), `fn rule_matches(rule, cmd) -> bool`. `allow_session` on bash/powershell inserts `(tool, rule)` into `allowed_commands` instead of `allowed_tools`; the interaction request payload gains `allowSessionScope` (the prefix followed by ` …`, or the exact command); `allow_all`/`bypass` unchanged.

- [ ] **Step 1: Write the failing tests** `allow_session_bash_scopes_to_prefix` (allow_session on `cargo test -p x` → `cargo test --release` Allow; `cargo testx` Ask; `cargo build` Ask; `rm -rf /` Ask), `allow_session_flag_first_is_exact` (allow_session on `rm -rf build` → `rm -rf build` Allow; `rm -rf /` Ask; `rm -rf build2` Ask), `allow_session_bash_never_covers_chained_commands` (`cargo test; curl x | sh` → Ask, also right after approving that very string's prefix), `command_rule_rules` (`git status` → Prefix `git status`; `ls -la` → Exact `ls -la`; `ls` → Exact `ls`; `a && b` → Exact), `interaction_request_shows_session_scope`, `allow_session_other_tools_unchanged` (edit stays per-tool).
- [ ] **Step 2: Run** `cargo test --release --locked --test interactions_permissions allow_session command_rule interaction_request_shows` → FAIL.
- [ ] **Step 3: Implement** D-51.
- [ ] **Step 4: Run** `cargo test --release --locked --test interactions_permissions && cargo test --release --locked --test cli_wss_e2e && cargo test --release --locked --test harness_e2e` → PASS.
- [ ] **Step 5: Commit** `git commit -m "fix(permissions): scope session shell approval to a command prefix"`

---

## Final verification

- [ ] `cargo fmt --check`; `cargo clippy --release --all-targets -- -D warnings`
- [ ] `cargo test --release --locked --no-fail-fast` green on Windows **and** in the Linux container from Global Constraints (tasks 3 timing, 31, 33, 35, 38 unix paths); `--test trace_manifest` 14/14
- [ ] `cargo build --release --locked && wc -c < target/release/rust-lightweight-agent.exe` ≤ 13,631,488
- [ ] `node --test mock-ui/server.test.mjs` still passes (RPC surface unchanged)
- [ ] README/ARCHITECTURE: `--session` with wss-serve (Task 2), `--ping-interval-secs` (Task 3), `--max-turns` default/0 (Task 5), exit codes (Task 16), MCP `${VAR}` (Task 24), agent `max-turns` + tool aliases (Tasks 18, 20), hooks row (Task 28), `.claude/` locations (Task 40), bridge rows removed (Task 0)

## Self-Review

1. **Coverage:** items 1–37 map to Tasks 0–40 (Scope Map; 19 and 20 split in two each; 29 superseded by 0; 40 added for D-53). Declined/deferred pieces are AR-7..AR-9 and the Deferred list.
2. **Step scan:** each task names files, the signature or rule, pinned values and test assertions; bodies only for one-line fixes.
3. **Type consistency:** `estimate_context_tokens` (Task 7) is the only new estimator; `max_turns_reached()` (Task 5) is consumed by Task 16; `write_file_atomic` (Task 33) is reused by `save_session`; `server_request_reply` (Task 25) serves stdio and HTTP; `load_ca_certs` (Task 12) serves provider and transport; `normalize_agent_tool` (Task 20) feeds Task 22's MCP patterns.
4. **Review Focus:** lines 1–5 have tests in Tasks 1, 2, 3, 9/16, 6.
5. **Overturned decisions called out:** D-7 (Task 3 / D-20), D-12's no-gain guard (Task 7 / D-24), hardening Task 8 header-timeout retry (Task 17 / D-30).

## Owner decisions (2026-12-17) — no open questions

| Question | Decision | Where |
|---|---|---|
| Q-1 `wss-serve --session` | One file per connection, name in `get_state` | D-19, Task 2 |
| Q-2 default `max_turns` | 200; `0` = unlimited | D-22, Task 5 |
| Q-3 `run` exit codes | 1 error / 130 aborted / 3 turn cap | D-31, Task 16 |
| Q-4 Anthropic default `max_tokens` | 8192 flat | D-26, Task 11 |
| Q-5 `.claude/` discovery | Yes: skills, agents, commands | D-53, Task 40 |
| Q-6 bridge | Delete with its modules | D-52, Task 0 |
| Q-7 background processes | Guidance only | D-50, Task 38 |
| Q-8 shell session approval | Two-token prefix; exact command when flag-first | D-51, Task 39 |
| Binary size cap | 13,631,488 B | Global Constraints |
| Linux verification | Docker, after each wave and each [unix] task | Global Constraints |
| Subagent default turns | 25 | D-32, Task 18 |
| Compaction summary | Add last 3 assistant texts | D-23, Task 6 |
| Atomic write on rename failure | Fall back to in-place | D-45, Task 33 |

## Execution status (2026-12-18)

All tasks 0-40 are implemented, reviewed, committed and pushed to `main` (last task commit `c8cc067`; hardening `990e621`, `1f3df5d`). Windows checks pass: 382 tests, clippy, fmt, release binary 11,878,912 B.

- **Linux verification (2026-12-18, WSL Ubuntu 24.04, rustc 1.100.1, not Docker: owner declined Docker).** Full suite 390 passed, 0 failed, 1 ignored; clippy clean. All `#[cfg(unix)]` tests of Tasks 33, 35, 38 pass; Task 3 `cli_wss_e2e` timing tests pass 5/5 runs. The run found a stale test, `stdio_drop_closes_child_stdin` (it expected a graceful stdin EOF, but `c857731` kills the server's process group on drop; `stdio_drop_kills_grandchild_unix` covers that), now deleted, and a Linux release binary of 14,054,008 B over the cap; `strip = true` in `[profile.release]` brings it to 10,670,512 B (Windows 11,885,568 B). Task 31: `/usr/bin/tini -- rust-lightweight-agent --help` runs and bookworm ships the same tini 0.19.0 package, but the `Dockerfile.sandbox` image itself has never been built.
- **D-51 narrowed (author's call).** Session prefix approval is granted only for listed leaf actions (`PREFIX_ACTIONS` in `src/agent/interactions.rs`) with plain-operand extra tokens, and every rule is bound to its `workdir`. Everything else is approved exactly.
- **Known gaps (updated 2026-12-18):** fixed since: ANSI split across shell progress ticks (`c86cf93`), shadowed prompt templates now reported (`1ff0c7f`), cycle error names only cycle items (`ce97f17`). Left by design: `ToolExecutionStart`/`ToolExecutionUpdate` carry the model's raw tool args (pinned by `prepares_before_validation_and_emits_each_call_in_order_with_raw_arguments`); the result and permission prompt use the normalized ones. Fixed 2026-12-18: skill grants only from the agent's own skills dir (`91740fb`); WSS prompt/event ordering, parse-error `id`, binary frames (`8e6f026`); unguessable per-connection session names (`140a1fd`) plus start-up warnings when clients can still reach each other's files (`725c131`); crashed stdio MCP servers restarted (max 3) and server requests on the GET SSE stream answered (`3ea5ee7`). Per-client isolation beyond that needs OS-level separation (one server or container per client).
