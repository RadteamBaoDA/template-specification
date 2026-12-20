# rust-lightweight-agent

Lightweight, self-contained Rust coding and autonomous execution agent runtime designed for sandboxed execution, CLI/RPC scripting, and WSS streaming. Ships as a single static-friendly binary (~11.3 MiB release build) with pure-Rust built-in coding tools, dynamic LLM provider configuration, project skills/instructions loading, context management with auto-compaction, MCP client integration, and Docker sandbox support.

## Highlights

- **Single lightweight binary**: `11,880,448` bytes (`11.3 MiB`) release binary, built with Rust edition 2024 and 14 direct `[dependencies]` (`base64`, `futures-util`, `ignore`, `regex`, `rustls`, `serde`, `serde_json`, `sha2`, `time`, `tokio`, `tokio-rustls`, `tokio-tungstenite`, `tokio-util`, `webpki-roots`).
- **Fast cold start & tiny memory footprint**: `5.67 ms` median cold CLI (`--version`), `9.17 ms` JSONL-RPC ready time, `7.23 MiB` idle Working Set (`1.35 MiB` private RSS), and `13.88 MiB` peak Working Set under workload (see [benchmarks/BENCHMARK.md](benchmarks/BENCHMARK.md)).
- **Pure-Rust built-in toolset**: works completely offline without external `rg` or `fd` binaries, supporting sequential or parallel batch tool execution (`read`, `write`, `edit`, `bash`, `grep`, `find`, `ls`, plus deferred tool loading and MCP tool bridging).
- **Context & harness management**: token accounting, context breakdown (`inspect`), auto-compaction (`--auto-compact-at`, `--autocompact-buffer`), Anthropic cache retention controls, and replayable loop trace verification (`tests/fixtures/loop_traces/`).
- **Environment in the system prompt**: working directory, platform, shell, UTC date and git branch (read from `.git/HEAD`, no process); when the workspace is explicitly trusted (`--trust` or a saved trust decision, not the default) also the first 40 lines of `git status --short --branch` (2 s timeout), because repo config can make `git status` run programs. Taken once at startup so the prompt stays cache-stable. A `gitdir:` pointing at a UNC path is not followed.
- **Dynamic models, skills & subagents**: configure models via CLI flags, environment variables, or `--models-json` / `AGENT_MODELS_JSON`; load workspace skills/instructions and subagents from `.agent/`, `.agents/` and `.claude/`.
- **Transports**: interactive `chat`, single-shot `run` (`--format` / `--rpc` JSONL mode), and `wss-serve` WebSocket TLS streaming server.

## Quick Start

### Build from source

```bash
cargo build --release --locked --bin rust-lightweight-agent
```

The compiled binary is written to `target/release/rust-lightweight-agent` (or `target\release\rust-lightweight-agent.exe` on Windows).

### Verify tests and trace manifest

```bash
cargo test --locked
cargo test --release --locked --test trace_manifest -- --nocapture
cargo test --locked --test achl_baseline baseline_visibility -- --nocapture
```

### Inspect workspace configuration

```bash
./target/release/rust-lightweight-agent inspect --json
```

## CLI Subcommands & Modes

| Subcommand | Purpose |
| :--- | :--- |
| `inspect` | Inspect resolved workspace instructions, skills, `.agent/mcp.json`, subagents, trust status, and context layout (`--json` supported) |
| `skills list \| validate \| show` | Discover, validate, and display skill definitions |
| `trust status \| allow \| deny \| reset` | Manage project trust policy for workspace configs and MCP servers |
| `chat` | Interactive terminal agent session |
| `run` | Execute a single prompt or start persistent JSONL-RPC mode (`--rpc` / `--format`). Exit codes: `0` ok; `1` run error, or the last reply ended with an error (`error: …` on stderr); `130` aborted; `3` stopped at `--max-turns` (`stopped: reached --max-turns N` on stderr). `--rpc` and `chat` do not use these codes: prompt errors are printed and the loop goes on |
| `wss-serve` | Start WebSocket TLS streaming server (`--listen`, `--tls-cert`, `--tls-key`, `--token-file`, `--client-workspaces DIR`, `--client-wrapper "TEMPLATE"` (per-client tokens, workspaces and process wrapper, see "Per-client isolation"), `--lock-permissions` / `AGENT_LOCK_PERMISSIONS=1` to stop clients changing permission mode or workspace trust; the prompt's bypass option is disabled when locked; `--max-connections N` (authenticated sessions, default 8; extra upgrades get HTTP 503; pre-auth handshakes are capped separately at 32) `--idle-timeout-secs N` (default 900; paused while a prompt turn runs) and `--ping-interval-secs N` (default 30; a peer silent for 2xN is dropped), `--resume-grace-secs N` (default 120; keep a session whose socket dropped so a client can `resume` it, 0 = tear down at disconnect) bound sessions and idle time; a permission or ask_user prompt unanswered for 120 min is denied) |

## Common CLI Flags & Environment Variables

### Provider, Model & Inference

| CLI Flag | Environment Variable | Purpose |
| :--- | :--- | :--- |
| `--provider` | `AGENT_PROVIDER` | Target LLM provider name |
| `--model` | `AGENT_MODEL` | Model identifier |
| `--api-protocol` | `AGENT_API_PROTOCOL` | Wire API protocol selection |
| `--api-url` | `AGENT_API_URL`, `OPENAI_BASE_URL` | Upstream API base URL |
| `--api-key-env` | — | Environment variable name holding the API key |
| `--models-json` | `AGENT_MODELS_JSON` | Dynamic model registry JSON / path |
| `--thinking` | `AGENT_THINKING_LEVEL` | Reasoning / thinking effort level |
| `--temperature` | `AGENT_TEMPERATURE` | Sampling temperature |
| `--max-tokens` | `AGENT_MAX_TOKENS` | Max output tokens per completion |
| `--context-window` | `AGENT_CONTEXT_WINDOW` | Override context window size |
| `--cache-retention` | `AGENT_CACHE_RETENTION` | Prompt cache retention policy |
| `--timeout-secs` | `AGENT_TIMEOUT_SECS` | Provider request timeout, also bounds the wait for response headers (default 120 s) |
| (env only) | `AGENT_CONNECT_TIMEOUT_SECS` | Provider TCP connect + TLS handshake timeout (default 15 s) |
| (env only) | `AGENT_STREAM_IDLE_TIMEOUT_SECS` | Max gap between streamed body reads before the turn errors (default 300 s) |

### Workspace, Tools, Security & Context

| CLI Flag | Environment Variable | Purpose |
| :--- | :--- | :--- |
| `--cwd` | — | Working directory for workspace discovery and tools |
| `--agent-dir` | — | Override user agent configuration directory (defaults to `~/.agent`) |
| `--skill-dir` | — | Additional skill search directory |
| `--no-skills`, `--no-instructions` | — | Disable skill or instruction auto-loading |
| `--system-prompt`, `--append-system-prompt` | — | Override or append system instructions |
| `--tools`, `--read-only`, `--no-shell`, `--allow-shell` | — | Restrict or select enabled tools (`ask_user` included by default) |
| `--defer-tools` | `AGENT_DEFER_TOOLS` | Enable deferred tool schema loading |
| `--agent-path` | — | Path to subagent definitions |
| `--mcp-config`, `--no-mcp` | `AGENT_MCP_SERVERS_JSON` | Configure or disable MCP servers |
| `--shell-env` | — | Let `bash` children inherit a named secret-looking env var (repeatable) |
| `--tool-execution` | `AGENT_TOOL_EXECUTION` | Tool execution policy (sequential / parallel batching) |
| `--trust`, `--untrusted`, `--project-trust` | `AGENT_TRUST_PROJECT`, `AGENT_PROJECT_TRUST` | Project trust override (`wss-serve` defaults to `ask`; bypass does not imply trust there) |
| `--permission-mode`, `--bypass-permissions`, `--dangerously-skip-permissions` | `AGENT_PERMISSION_MODE`, `AGENT_BYPASS_PERMISSIONS` | Sandbox permission mode: `bypass`, `auto-edit`, `ask`, `ask-all` (`run`/`chat` default to `bypass`; `wss-serve` defaults to `ask` with an untrusted workspace) |
| `--non-interactive` | `AGENT_NON_INTERACTIVE` | Never wait on FE question/permission prompts |
| `--no-auto-compaction`, `--auto-compact-at`, `--autocompact-buffer` | `AGENT_AUTO_COMPACT_AT`, `AGENT_AUTOCOMPACT_BUFFER` | Context auto-compaction controls |
| `--session`, `--max-turns` | — | Session persistence file and turn limit (default 200 model turns per prompt; `0` = unlimited). A run stopped by the cap sets `maxTurnsReached` in state. `wss-serve` writes one file per connection next to it (`<stem>-<unix_ms>-<n>-<32 hex random>.jsonl`); a client resumes with `load_session` and reads its own name from `sessionFile` in state. With a single shared token every client is the same, so the random part is what keeps one connection's history from being loaded or overwritten by another: keep the name private. That only isolates clients when they cannot reach the files: every client answers its own permission prompts, so run with `--no-shell`, without `--allow-outside-cwd` and with the sessions dir outside the workspace (or one server per client); `wss-serve` prints a warning at start for each of these it finds |

### Shell Tool Runtime Environment

When executing shell commands (`bash` tool), the runtime exports:

- `AGENT_BASH_COMMAND`
- `AGENT_SESSION_ID`
- `AGENT_SESSION_FILE`
- `AGENT_PROVIDER`
- `AGENT_MODEL`
- `AGENT_REASONING_LEVEL`
- `AGENT_SHELL_PATH`

Secret-looking variables are scrubbed from the child environment (see [Shell Environment Scrubbing](#shell-environment-scrubbing)).

### Built-in Tool Limits (opencode parity)

All tools bound their own output to **2000 lines / 51,200 bytes** (whole lines). When output is cut, the tool appends `The tool call succeeded but the output was truncated. Full output saved to: <file>` plus a hint to use `grep` or `read` with `offset`/`limit`; the full text is written to a spill file.

`web_fetch {url, max_bytes?}` (D-71) does a `GET` of a public `http`/`https` URL and returns readable text (HTML: script/style/head dropped, tags stripped, entities decoded; binary types give a short note). Limits: no user info in the URL, at most 5 redirects, 5 MB (`max_bytes` can only lower it), 30 s. Every hop resolves the host and is refused unless all addresses are public (no loopback, private, link-local, CGNAT, multicast, documentation or reserved ranges, including IPv4-mapped/NAT64/6to4 IPv6 forms); the socket connects to the checked address. `HTTP(S)_PROXY`/`NO_PROXY` apply (D-70); behind a proxy the check is still done locally, but the proxy resolves the name again. 4xx/5xx responses are tool errors. It asks for permission in every mode except `bypass` and is not in the read-only tool set.

| Tool | Limits and behavior |
| :--- | :--- |
| `read` | Default `limit` 2000 lines, each line capped at 2000 chars (`... (line truncated to 2000 chars)`). Binary files are refused (`Cannot read binary file: X`); non-UTF-8 text reads lossily. Images (png, jpeg, gif, webp) are returned as base64 up to **5 MiB**. |
| `edit` | Fuzzy replacers (exact, line-trimmed, whitespace-normalized, indentation-flexible, trimmed-boundary); optional `edits[].replaceAll`. Refuses oversized fuzzy matches. Bytes outside the matched span (CRLF, BOM) are preserved. Rejects files changed on disk since the last `read`. |
| `grep` | 100 matches, each line capped at 2000 chars; includes hidden files, excludes `.git`, honors `.gitignore`, skips binaries, does not follow symlinks. |
| `find` | 100 results; hidden files and dirs excluded unless the pattern names a dot segment (e.g. `.github/**`), honors `.gitignore`, always excludes `.git`. |
| `bash` | `timeout` in seconds (default **120**, max **600**); optional `workdir`; optional `run_in_background: true` returns a `shell_id` at once (`timeout` is ignored, the command runs until it exits or is killed; the permission prompt says "(background)" and rules match the command as for a foreground run); model receives the tail of the output, full output goes to a spill file after 50 KB, capped at 32 MiB (then a marker line is appended). ANSI escape sequences are stripped from output, and children get `NO_COLOR=1` and `TERM=dumb`; a command killed by a signal exits with `128 + N` and reports `Command killed by signal N`. |
| `shell_output` | `{shell_id, wait_ms?}`: output produced since the last read plus status (`running`, `exited (code N)`, `killed`). `wait_ms` (default 0, max 30000) waits for new output or exit. Only the last 1 MiB of unread output is kept in memory; older bytes are in a spill file named as `[earlier output in <path>]`. A shell that has exited and been read completely is forgotten. Needs no permission prompt. |
| `shell_kill` | `{shell_id}`: kills the shell and its process tree (Windows Job Object, Unix process group) and returns its final status and unread output. Needs no prompt (it only stops shells the harness already started). |

At most **8** background shells run at once per harness (a 9th start is refused); each subagent has its own set. At most 24 shells are remembered: past that, the oldest finished ones are forgotten (their unread output with them). All still-running background shells are killed when the harness (or subagent) ends. `shell_output` and `shell_kill` are available whenever `bash` or `powershell` is, and removed by `--no-shell`.

Model-facing parameter names are unchanged (`read{path,offset,limit}`, `grep{pattern,path,glob,ignoreCase,literal,context,limit}`, ...); only `edits[].replaceAll` and `bash.workdir` are additive.

### Shell Environment Scrubbing

`bash` children do not inherit secret-looking environment variables (names containing `KEY`, `SECRET`, `TOKEN`, `PASSWORD`, `PASSWD`, or `CREDENTIAL`, or any `_`-separated word `PAT`, `AUTH`, `COOKIE`, `PRIVATE` (so `SSH_AUTH_SOCK` is scrubbed: pass `--shell-env SSH_AUTH_SOCK` for git over SSH)). Opt specific variables back in with `--shell-env NAME` (repeatable); there is no default allowlist. The same scrubbing applies to stdio MCP servers; `--shell-env NAME` passes a variable to them too, and a server's own `env`/`environment` map is always applied.

### MCP Configuration

`.agent/mcp.json` (or `--mcp-config` / `AGENT_MCP_SERVERS_JSON`) accepts the native `{"mcpServers":{...}}` shape and the opencode shape:

```json
{"mcp": {
  "files":  {"type": "local",  "command": ["npx", "-y", "server"], "environment": {"K": "V"}, "timeout": 30000},
  "remote": {"type": "remote", "url": "https://host/mcp", "headers": {"Authorization": "Bearer ..."}, "enabled": false}
}}
```

- `timeout` (ms): connect timeout, default 30,000; per-request timeout, default 60,000.
- `enabled: false`: the server is never started and reports status `disabled`; otherwise status is `connected` or `failed`.
- `cwd`: native `mcpServers` shape (or the JSON array form) only. Working directory of a local (stdio) server, relative to the workspace. The opencode shape does not read `cwd`, so use the native shape to set it.
- `${VAR}` / `${VAR:-default}` are expanded at connect time in stdio `command`, `args` and `env` values, and HTTP `url` and header values (not keys, names or `cwd`). An unset variable without a default fails that server; a set-but-empty one expands to empty. Secret-looking names (see above) resolve only when passed with `--shell-env NAME`, otherwise the server fails with a `secret-looking variable` error, even if a default is given.
- Protocol: requests `2025-11-25`, accepts `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05`. All servers connect in parallel; list calls paginate by cursor.
- Tool names are sanitized and capped at 64 characters; `tools/list_changed` notifications refresh the tool list.
- RPC sessions connect MCP servers in the background. The `mcp_ready` event (payload `{servers, diagnostics}`) is emitted when the connect finishes, and again after `set_project_trust` or a bypass-mode rebuild; clients should re-query `get_mcp_status` / `get_mcp_resources` (and `get_commands`) on it. A `prompt` sent earlier waits for the connect; `abort` and `get_state` are answered while it waits.
- Event mode (`--rpc` and `wss-serve`): `{"type":"set_event_mode","mode":"full"|"delta"}` is accepted while idle and while a turn streams (applies from the next written event; per connection, default `full`). In `delta` mode `message_update` is `{"type":"event","event":{"type":"message_update","assistantMessageEvent":{...}}}` with no `message`, and the delta event drops its `partial` snapshot; build the text by appending `text_delta`/`thinking_delta`/`toolcall_delta` `delta` strings per `contentIndex`. `message_end` always carries the whole message. In both modes the writer coalesces: when several `message_update`s of one message are queued, consecutive same-kind deltas of the same `contentIndex` are merged into one (order preserved); in `full` mode each written update carries the merged delta plus the newest `message` snapshot, so clients that append deltas and clients that read `message` both stay correct. Output lines go through a 1024-line queue to the socket/stdout; when a slow client fills it, the turn forwarder waits (and keeps coalescing) instead of growing memory. Command responses are never dropped or delayed by it.
- Reattach (`wss-serve`, D-75): every outbound line carries a top-level `"seq"` (u64, 1-based, per session). The server's first line is `{"seq":1,"type":"event","event":{"type":"session_started","resumeToken":"<32 hex>"}}`; the token is a capability only that connection learns. When a socket closes (or a ping/idle timeout drops it) the session keeps running detached for `--resume-grace-secs` (default 120; `0` = tear down at disconnect, as before): the turn continues, pending permission/`ask_user` prompts stay pending (their 120-min timeout still applies), and output goes to a replay ring (last 2000 lines and at most 8 MiB, oldest dropped first). A detached session keeps its `--max-connections` slot; a reconnect is still let in when the slots are full so it can resume. After the grace period with no resume the session is torn down and saved like a normal disconnect. To reattach, a new connection sends `{"id":"1","type":"resume","resumeToken":"...","afterSeq":N}` as its FIRST frame (the server waits 250 ms for a first frame before starting a new session, so a client that waits for `session_started` before sending sees it after that delay). Success: `{"type":"response","command":"resume","success":true,"data":{"seq":<newest>}}`, then every ring line with `seq > N` in order, then live lines; the response itself has no `seq`. The token stays valid for later resumes. If lines after `N` were already dropped from the ring the response is `{"success":false,"error":"resume_gap","data":{"seq":..,"oldestSeq":..}}`, but the socket is still attached and replay starts at `oldestSeq`. An unknown, expired or foreign-owner token gets `{"success":false,"error":"unknown or expired resume token"}` and the connection is closed. Resuming while another socket is attached closes the older socket (the newest wins). `resume` as a non-first command is an error. Not available with `run --rpc` (no `seq`).
- **`continue` (`{"id":"1","type":"continue"}`)**: retries after a turn that ended in `error` or was `aborted`. The errored assistant message is dropped from history and the run continues from the message before it. Answers `{"disposition":"started"}` like `prompt` (it also waits for MCP connect and is rejected with `Agent is already streaming` while a turn runs). With any other last message it fails with `Cannot continue from message role: assistant`.
- Results: `isError` becomes a tool error; image content is mapped to image blocks (up to 5 MiB). `ping` and `roots/list` server requests are answered; unknown ones get `-32601`. A dying stdio server fails pending calls immediately. With `enable_sse_push` or `sse_url`, server requests arriving on the standalone GET SSE stream are answered by POSTing the reply to the MCP endpoint (the GET also sends `MCP-Protocol-Version`). A stdio server whose process exited is respawned (same config, new handshake, tools re-listed next turn) by the next call that starts after the exit; the call in flight when it died is never resent. At most 3 restarts per server per session, then calls fail with `crashed and the restart limit was reached`.

## Workspace Directory Convention

Workspace-local configuration uses `.agent/` and `.agents/`:

- `.agent/mcp.json` — project MCP server definitions
- `.agent/` & `.agents/` — project skills, agent definitions (e.g. `security-reviewer`, `test-writer`), and workspace instructions
- `~/.agent` — user-level agent home directory (overridable with `--agent-dir`)

Skills, agents and prompt templates are also discovered under `.claude/`:

| Resource | Project locations (cwd and ancestors up to the git root) | User location (not with `--agent-dir`) |
|---|---|---|
| Skills | `.agent/skills`, `.agents/skills`, then `.claude/skills` | `~/.agent/skills`, `~/.agents/skills`, then `~/.claude/skills` |
| Agents | `.agent/agents`, `.agents/agents`, then `.claude/agents` | `~/.agent/agents`, `~/.agents/agents`, then `~/.claude/agents` |
| Prompt templates | `.agent/prompts`, then `.claude/commands` (cwd only) | `--agent-dir/prompts`, then `~/.claude/commands` |

- Agent files (`delegate_agent`): `max-turns` (default 25) is clamped to the run's `--max-turns`; at the cap the agent gets one summary turn with no tools and the result is marked `budgetExhausted`. `model: inherit` or an unlisted model uses the parent model (`modelNote` in details). `tools:` is a limit: names are case-insensitive, `multiedit`/`glob`/`todowrite`/`webfetch` map to `edit`/`find`/`update_plan`/`web_fetch`, MCP tools are named `mcp__server__tool` or `mcp__server__*`, unknown names are dropped and listed in `skippedTools`, and a declared list with nothing usable fails the call instead of falling back to the default tools. A failed child is a tool error; child token usage is added to the session totals.
- Skill frontmatter `allowed-tools` and `model` apply only to a run the user starts with `/skill:name`; a skill the model reads by itself, steering/follow-up messages and `continue` grant nothing. `allowed-tools` (space/comma separated, or a list) pre-approves tools until that run ends: plain names (`Read`, `Edit`, `mcp__server__tool`; same aliases as agent `tools:`) and `Bash(git diff:*)` / `PowerShell(...)` command rules (only listed leaf actions such as `git status` or `cargo test` become prefix rules, anything else matches that exact command, and only for calls without `workdir`). Denies still win. Only skills in the agent's own skills dir (`--agent-dir/skills`, else `~/.agent/skills`; source `agent`) grant anything; project skills, `~/.agents/skills`, `~/.claude/skills` and `--skill` paths grant nothing, with a warning. Ignored with a diagnostic at load: a bare `Bash`/`PowerShell`, `Bash(*)`, commands with shell metacharacters (`; & | > < $` quotes), path-scoped forms such as `Edit(src/**)`, and unknown names. `model` switches to that id when the provider catalog lists it and restores the previous model afterwards (also on error or abort); `inherit` changes nothing; an unlisted id keeps the current model and adds a diagnostic.
- Precedence: on a name clash `.agent/` and `.agents/` win over `.claude/`. The shadowed `.claude` file is reported as a diagnostic (skills: collision; agents: `shadowed by`). A shadowed prompt template is reported as `prompt {path}: shadowed by {winner}`.
- Instruction files (`AGENTS.override.md`, `AGENTS.md`, `CLAUDE.md`) are read from the cwd up to the git root (only the cwd when there is no git repo), each capped at 64 KiB (longer files are cut with a `[truncated: ...]` line and a warning). Project instruction files follow the same untrusted-workspace gate; the user-level file in the agent dir is always read.
- Trust: `.claude/` project resources follow the same untrusted-workspace gate as `.agent/` project resources (skipped unless the workspace is trusted).
- Not read: `.claude/settings*.json` and `CLAUDE.md` (hooks are read from the agent's own `settings.json`, see Hooks).

### Hooks

A Claude Code compatible subset. Hooks are read from the `"hooks"` object of `<--agent-dir | ~/.agent>/settings.json` (user) and `<cwd>/.agent/settings.json` (project). The project file is loaded only when the workspace is explicitly trusted (`--trust` or a saved trust decision, not the default policy); otherwise a diagnostic `project hooks ignored: workspace not explicitly trusted` is added. User hooks run before project hooks.

```json
{"hooks": {
  "PreToolUse":       [{"matcher": "bash|edit", "hooks": [{"type": "command", "command": "./check.sh", "timeout": 30}]}],
  "PostToolUse":      [{"matcher": "*",         "hooks": [{"type": "command", "command": "./log.sh"}]}],
  "UserPromptSubmit": [{"hooks": [{"type": "command", "command": "./context.sh"}]}],
  "Stop":             [{"hooks": [{"type": "command", "command": "./verify.sh"}]}]
}}
```

- Events: `PreToolUse` (after argument validation, before the permission prompt), `PostToolUse` (after the tool ran), `UserPromptSubmit`, `Stop` (the run is about to end). Unknown events, types other than `command`, entries without a command and invalid regexes are ignored with a diagnostic. Loaded counts per event are in `inspect` (`hooks`).
- `matcher` is a regex that must match the whole tool name; empty or `*` matches all. It matches either our name or the Claude Code name (`bash` = `Bash`, `read` = `Read`, `edit` = `Edit`, `write` = `Write`, `grep` = `Grep`, `find` = `Glob`, `ls` = `LS`, `web_fetch` = `WebFetch`, `task` = `Task`); MCP tools are `mcp__server__tool`. Ignored for `UserPromptSubmit` and `Stop`.
- The command runs through the shell the bash tool uses (resolved bash; on Windows `cmd /C` when no bash is found) in the workspace root, with the shell session environment plus `AGENT_PROJECT_DIR`. JSON on stdin: `session_id`, `cwd`, `hook_event_name`, and `tool_name` (our name) / `tool_input` (tool events), `tool_response` (`PostToolUse`: `{"content": text, "is_error": bool}`), `prompt` (`UserPromptSubmit`), `stop_hook_active` (`Stop`, true on a re-run).
- Exit 0: ok. For `UserPromptSubmit`, non-empty stdout (or `hookSpecificOutput.additionalContext`) is added to the prompt as a `<system-reminder>` text block. Exit 2 blocks: `PreToolUse` does not run the tool (the result is a tool error with stderr, or `Blocked by hook`, and no permission request is made); `PostToolUse` appends stderr to the tool result; `UserPromptSubmit` rejects the prompt (not added to history, the run returns the error); `Stop` sends stderr to the model as a follow-up user message, at most 3 times per prompt. Any other exit code is a non-blocking warning diagnostic with stderr.
- stdout JSON (exit 0): `{"decision": "block", "reason": "..."}` acts like exit 2; for `PreToolUse`, `hookSpecificOutput.permissionDecision` is `deny` (block), `allow` (skip the permission prompt for that call; honoured only for user-level hooks, a project hook gets a warning; an explicit deny rule still applies) or `ask` (normal flow).
- Limits: hooks of one event run sequentially in config order and the first block stops the rest (Claude Code runs them in parallel). Default timeout 60 s (`timeout` in seconds, max 600); on timeout or abort the process tree is killed (process group, or a Windows Job Object) and a warning is added. stdout and stderr are each capped at 64 KiB. Hooks also apply to the tool calls of `delegate_agent` subagents (`PreToolUse`/`PostToolUse` only).

## Docker Images

One Dockerfile is included for containerized deployments:

- [`Dockerfile.sandbox`](Dockerfile.sandbox): Debian `bookworm-slim` runtime with `bash`, `ca-certificates`, `curl`, `git`, `openssl`, `procps`, `python3`, exposing port `8443` and defaulting to `wss-serve`.
  The agent spawns child processes (`bash`, stdio MCP servers); run the container under an init (`docker run --init` or tini) so orphaned background children are reaped.

Additional demo/harness scaffolding lives under `mock-ui/` (supporting `local`, `docker`, and `opensandbox` modes plus live FE interaction/permission flows via `interaction_request` / `interaction_response`). The dev server binds `127.0.0.1` by default and requires a per-start token on every route including `/` (open the `?token=` URL printed at startup; the agent gets a separate LLM key valid only on `/mock-llm/*`) plus an Origin/Host allowlist on HTTP and WebSocket.

### Frontend Interaction & Permission Protocol (`run --rpc` / `wss-serve`)

- **Permission modes**: `bypass` (default for sandboxes — skips tool confirmations and auto-trusts workspace unless `--untrusted`; `wss-serve` defaults to `ask` mode and `ask` project trust, and bypass does not auto-trust there), `auto-edit` (asks on shell/subagent/MCP), `ask` (asks on mutating/shell tools), and `ask-all`. Switchable live via `set_permission_mode`.
- **Scoped session approval**: "allow for session" on `bash`/`powershell` stores a rule for the approved command and its `workdir`, not the tool. A two-token prefix (`git status …`) is stored only for a fixed list of leaf actions (`git status|diff|log|show|add|fetch`, `cargo build|check|test|clippy|fmt`, `go build|test|vet`, `npm test`, `kubectl get|describe` and a few more; see `PREFIX_ACTIONS` in `src/agent/interactions.rs`), and only when the approved command has no option token. A prefix rule covers later commands with extra plain operands (letters, digits, `._/:@+=-`) but not options, globs or braces (`git status src` yes; `git status --short` and `git add *` ask again). Every other command is allowed exactly as approved, including any with `; & | > < $ \` quotes` or newlines and wrapper/env-prefixed commands. The prompt payload carries `allowSessionScope`; rules appear as `allowedCommands` in permission state and are cleared with the other grants.
- **FE outbound requests (`type: "interaction_request"`)**: emitted for tool permissions (`kind: "permission"`), built-in `ask_user` tool questions/confirmations (`kind: "question" | "confirm"`), and workspace trust (`kind: "trust"`).
- **FE replies (`type: "interaction_response"`)**: resolves waiting requests with `decision` (`allow_once`, `allow_session`, `allow_all`, `deny`, `submit`, `confirm`, `cancel`, `allow_remember`), optional `selected[]`, `text`, and `remember`. The runtime broadcasts `type: "interaction_resolved"` when answered or cancelled.
- **Session files (`save_session` / `load_session`)**: `path` is a bare file name matching `^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$`, ending in `.jsonl`, with no `..`, not a Windows reserved name and not a symlink. It is resolved under `dirname(--session)`, else `<--agent-dir | ~/.agent>/sessions`. `save_session` without `path` writes `--session`.

## Per-client isolation (`wss-serve`, D-76)

- **Token file**: either one bare token (no whitespace; all clients share it, client name `default`, layout unchanged) or one `name token` line per client. Blank lines and `#` comment lines are skipped. Names match `[A-Za-z0-9_-]{1,32}` and are unique; tokens are at least 16 characters and unique. Any violation stops start-up with an error naming the line number (never the token). The bearer is compared in constant time against every token.
- **Sessions**: with named clients each client's session files live in `<sessions dir>/<name>/` (sessions dir = `dirname(--session)`, else `<--agent-dir | ~/.agent>/sessions`). `save_session` / `load_session` resolve only inside that directory, and `resume` only finds that client's own detached sessions (a foreign token gets the usual unknown/expired error).
- **`--client-workspaces DIR`**: each client's workspace root (`cwd`) is `DIR/<name>`, created on first connect. Without it all clients share `--cwd`.
- **`--client-wrapper "TEMPLATE"`**: the template is split on whitespace into an argv (no shell parsing, no quoting; put anything complex in a script) and `{client}` is replaced in every element. Every shell command (foreground and background), hook command and stdio MCP server of that client is then started as `<wrapper argv> <program> <args>`; for shells `<program>` is the host path of the resolved shell. Example: `--client-wrapper "docker exec -i sbx-{client}"`. Process-group / Job Object cleanup applies to the wrapper process, so the wrapper must forward termination: `docker exec` does not kill the in-container process when the client side dies (use `--init` containers, a `timeout` wrapper inside, or `docker kill`-style cleanup).
- **What is isolated**: processes only, via the wrapper. File tools (`read`, `edit`, `write`, `grep`, `ls`, `find`), session files and the agent itself run in the server process on the host, jailed to the client's workspace. Combine the wrapper with `--client-workspaces` and keep the sessions dir outside the workspaces. With a wrapper the "shell tools are enabled" start-up warning is not printed; with several clients and no `--client-workspaces` a "share one workspace" warning is. A single shared token with a shell still warns as before.

## Adaptive workflows in the existing binary

Opt in per invocation. No supervisor, learning service or additional model call is needed to select a workflow. The usual provider settings apply.

```sh
rust-lightweight-agent run --adaptive auto --format jsonl --tools read,calculator --api-url http://127.0.0.1:8000/v1 --model local "Revenue report. Read input.txt and calculate net sales."
rust-lightweight-agent run --adaptive legal --adaptive-json --api-url http://127.0.0.1:8000/v1 --model local "Review this contract"
rust-lightweight-agent run --adaptive auto --adaptive-catalog ./approved.json --rpc --api-url http://127.0.0.1:8000/v1 --model local
```

The common flags also work in chat and on a standalone WSS server. WSS flags are set by the operator. Leave the flags out for the existing interactive defaults. Review the normal workspace trust, shell and permission settings before enabling tools. Deferral controls schema visibility only.

* `auto` weights matching phrases, uses general guidance on ties or no match and can add secondary domain hints. Pin `professional`, `legal`, `office`, `web` or `code` to set the primary workflow. Language, task complexity and confidence are heuristics.
* A trusted UTF-8 catalog (64 KiB maximum) replaces the [built-in catalog](src/harnesses.json). Keep it outside writable task directories. Use a plain workflow map as below or wrap it in `{"schema":1,"revision":"r4","profiles":{"local":{"compact":true,"maxVisible":3}},"workflows":{...}}`. Profiles match exact model IDs. Pin bytes with `--adaptive-sha256 HEX`. With `--adaptive-fallback`, only an absent file selects the built-in map. The digest check applies to the selected map.
* `tools` sets preferences. `required` must be active. `steps` are advisory. `milestones` requires successful calls to required tools in order. Compact mode reserves space for answers and observations and can defer optional schemas to tool_search. At most one lesson matches by trigger, language and optional model. Discovery and lesson selection reset per task. Conversation history can persist.
* Enable business tools explicitly via `--tools`. Available names include `calculator,csv_aggregate,json_schema,citation_check,html_extract`. Build with `cargo build --release --locked --features documents` for `xlsx_read,xlsx_write,docx_write,pdf_extract`. Writers create new documents. Reading cached spreadsheet values and embedded PDF text does not recalculate formulas or perform OCR.
* `--adaptive-json` requires one JSON object with unique keys. Answer correction allows one retry, tool-free by default. Declared artifacts must be new or changed, nonempty regular files in the workspace root (up to eight files, 8 MiB each). Add [checks](src/verification.rs) for business constraints. By default a failed artifact check stops the run. Standalone `"repair":true` requires a declared artifact and required write tool. One replacement of an unchanged agent-written draft can be checked in memory before writing and checked again on disk. Missing outputs and changed sources fail closed. Connected repair remains host-controlled.
* Consume the whole JSONL stream, including `adaptive_selection`, `adaptive_progress` and `adaptive_metrics`, and check the process exit status. Earlier text deltas may be drafts. Local checks do not establish independent worker verification.

#### Standalone task contracts and rule packs

The [business-v1 catalog](benchmarks/adaptive/business-v1.json) contains five example verification plans. The examples cover net revenue, effective contract versions, worksheet exports, before/after cart snapshots and a test summary. Select the relevant family explicitly when a contract is mandatory. In auto mode the selected family determines which workflow is active.

For a local trial, put the following data in `sales.csv` in the working directory and provide an authorized OpenAI-compatible endpoint and model.

```csv
status,amount,refund
ok,10,0
cancelled,42,0
ok,20,2
```

```sh
rust-lightweight-agent run --adaptive professional --adaptive-catalog benchmarks/adaptive/business-v1.json --tools read --format jsonl --api-url http://127.0.0.1:1234/v1 --model local "Compute net revenue from sales.csv excluding cancelled transactions and deduct refunds. Return JSON with a numeric net field."
```

The expected result is `{"net":28}`. Review the catalog before use and pin its SHA-256 when deploying. A configured workflow's rules execute locally even with semantic review off. A hybrid classifier may also propose extra rules in the existing analysis call. Proposals cannot remove checks or select additional tools. Invalid proposals record a failure code and retain local policy. Generated checks are supplementary and cannot authorize learning.

Each `verificationPlan` has version 1, up to 48 ordered operations and 1–32 assertions. Each node requires a unique ID, an allowed operator and an argument list. Inputs include `@source.sales.csv` (the observed file), `@documents` (parsed document count), `@answer`, `@answer.net`, literals and earlier results such as `$gross`. Earlier references form an acyclic graph. Only catalog assertions support a conditional `when` referencing a prior boolean node. False means skipped. Missing data, type errors, overflow and division by zero produce unknown and block completion. An explicit false assertion can trigger repair. A previously passing assertion must continue to pass. Rule evaluation has bounded storage and cannot invoke scripts or perform I/O.

[Rule operators](src/verification/rules.rs) include checked decimals, date comparisons, sets, table filters, aggregations and explicit amendment resolution. Use decimal strings for high precision. The `effective_at` operator consumes a dated array with id, entity, field, effectiveDate and optional unit, scope and supersedes. It requires a single applicable chain with explicit parent links. The task must supply the correct cutoff and scope. Automatic legal interpretation is outside this guarantee.

The optional `documents` feature adds `docx_read` for body paragraphs and table coordinates, page byte ranges in `pdf_extract`, and sheet visibility and formula metadata in `xlsx_read`. Spreadsheet values are cached and formulas are not recalculated. A DOCX with unresolved revisions or nested tables is rejected. For scans, charts and formula recalculation see [document and candidate workers](docs/adaptive-runtime.md#isolated-workers). Binary draft certification remains separate.

For response repair, `--max-candidates 1` retains the normal behavior. Values 2–3 enable extra solver requests. Use --refinement-scope answer (default), readonly or isolated. `--refinement sequential` passes the previous draft back as data and stops at the first locally valid candidate. `--refinement parallel` uses independent provider streams. A model profile can lower this ceiling via `maxCandidates`. Only the selected response enters history and goes through final verification. Only the winning proposal can reach the normal host write checks. The candidate calls are solver requests, outside the auxiliary usage limits. Discarded usage is tracked separately. These modes refine a response within one task. The Python study's `--mode` and `--k` control offline workflow refinement.

`adaptive_metrics.semantic` includes planned assertions, passed/failed/unknown/skipped counts, observed facts, indexed lines, failure categories and discarded tokens. A failed gate sets `qualityScore` to zero. Passing runs weight applicable source coverage (20), grounded claims (20), business rules (25), consistency (15), requirement coverage (10), completion (5) and candidate efficiency (5). An unmeasured score stays null. This internal score is not a calibrated probability or a benchmark grade. Metrics do not carry raw plans or evidence.

The module boundaries are documented in [the Rust runtime map](docs/adaptive-runtime.md).

#### Hybrid analysis and semantic review

These features are opt-in for the standalone Rust runtime. Existing commands use local routing and leave semantic review off. Extra calls use the operator-selected provider. Review can use a separate model on that endpoint. They can incur costs. The authenticated ACHL assignment path retains its separate authority and rejects local adaptive configuration.

```sh
rust-lightweight-agent run --adaptive auto --task-analysis hybrid --semantic-verification required --max-analysis-calls 1 --max-verification-calls 3 --max-repair-attempts 1 --tools read,calculator --format jsonl --api-url http://127.0.0.1:1234/v1 --model local "Read agreement.txt and amendment.txt. Verify the current notice period against both sources."
```

| Option | Values | Behavior |
|---|---|---|
| `--task-analysis` | `local` (default), `hybrid` or llm | LLM mode requires a validated proposal even for simple tasks. Hybrid consults the model for ambiguous, complex or multi-domain requests. A missing or invalid proposal falls back to local analysis. |
| `--semantic-verification` | `off` (default), `auto`, `required` | Auto runs local consistency checks and adds model review for high complexity, multiple domains, legal or professional work, verification tasks, named input files, configured artifacts and requested checks. Required checks each final response. A required check that cannot finish fails the run. |
| `--reviewer-model` | model ID | Select a review model on the existing endpoint. Analysis defaults to the solver model. See --analyzer-model. |
| `--max-auxiliary-tokens` | nonnegative integer | Cumulative analysis and review tokens. Checks request size conservatively in bytes and verifies usage after each response. |
| `--max-auxiliary-cost` | nonnegative USD | Cumulative reported cost or configured solver rates. A different review model needs a provider cost receipt. |
| `--max-analysis-calls` | 0–1 (default 1) | Zero keeps analysis local. |
| `--max-verification-calls` | 0–3 (default 3), up to 12 with an adversary | Shared by initial review and any correction. Zero cannot satisfy a required review. |
| `--max-repair-attempts` | 0–1 (default 1) | Shared by format, artifact and semantic corrections. |

Use --max-task-cost for a shared limit and --max-candidate-tokens for the candidate pool. The --max-auxiliary-* budgets cover auxiliary calls only. Missing required usage fails the run. A response can exceed the remaining budget before its receipt arrives. Use endpoint spending controls for hard billing limits.

The analysis and review requests have no tools, disable thinking, use a 90-second timeout per call and inherit cancellation. Counts are logical provider calls. Provider transport retries can incur additional work. The analyzer receives the task text, available catalog families and candidate capability names. The reviewer receives the task, successful eligible tool observations and the candidate answer, including eligible declared text drafts. Only enable review when the selected provider is authorized to process that data.

1. The client builds a local analysis. A hybrid proposal must match the allowed domains, intents, formats, complexity levels, capabilities and check IDs. A change of primary family clears the local confidence score. A proposal cannot override a pinned family or displace a local workflow with required tools, artifacts or an explicit response contract.
2. `adaptive_selection.taskSpec` describes the primary and secondary domains, intent, complexity, input/output formats, active capabilities and check categories. The client merges relevant secondary steps and ranks tools within the selected registry. Only the primary workflow supplies enforceable artifact and milestone contracts.
3. The client checks recognized input paths and catalog sources against successful unmodified observations. It checks file hashes around tool execution and review, requires contiguous read pages and tracks workbook sheets. PDF evidence uses embedded text. Instructions, directory listings, citation lookup results and known agent outputs cannot replace source reads. Filename inference is heuristic. Use explicit relative paths and quote names containing spaces.
4. The reviewer splits text on line breaks, semicolons and sentence boundaries. Local checks use decimal arithmetic, supported currency and scale labels, ISO dates and explicit comparisons. Scalar facts can use `notice: 30 days` or a dated version such as `2026-01-01 | notice: 60 days`. Conflicting undated values require resolution. The latest applicable dated value supersedes earlier values for the same field.
5. Each group of at most 16 claim segments must receive one verdict per segment. Support requires a source index and an exact quote with matching facts. Local checks reject detectable changes in quantities, actor order, polarity and exceptions. Computed integer JSON answers can include a checked arithmetic derivation in the review. Claims across batches are checked together for conflicting labelled values. Multi-part requests require claim-to-requirement links. Coverage must account for every request segment across the groups. A missing, malformed or duplicate verdict cannot pass. The local model can still misjudge entailment and omit nuances.
6. Repair uses a fixed error code and an affected claim or requirement index. Response repair has no tools. An artifact correction requires the workflow's explicit repair authorization, an unchanged agent-written text draft and the existing single-write checks. The corrected result must pass review within the remaining budget.

The review accepts up to 12,000 bytes of task text, 16 additional observations, 96,000 bytes of combined source text split at line boundaries into partitions of at most 32,000 bytes including the task, 16,000 bytes of answer and declared draft text, and 32 requirement segments. Each claim group is checked against each partition. A conflict in any partition blocks acceptance. Context limits and remaining call budget can lower these ceilings. Truncated observations, unverified binary drafts and excessive input fail closed. For office files, extract authorized source text and verify a text report before packaging. This path does not certify a rendered DOCX or workbook.

`adaptive_metrics.semantic` records call counts, auxiliary token usage and completeness, final claim counts, missing requirements, review status and bounded failure codes. Earlier failures remain visible after repair. The metrics exclude quotes, source content, free-form critiques and prompts. `semanticVerified` is null when no verdict was produced, false for failed review and true after all checks pass. `businessPassed` stays null for the independent grader. Local review leaves `learningEligible` false. The synthetic study refuses to promote candidates from such records. A separate reviewer model still cannot grant an independent business verdict.

Run the paired scripted smoke benchmark from the Rust directory after building the release binary. The adaptive flags apply only to the adaptive arm. The scripted reviewer uses the synthetic task rules. This measures integration, not live model performance.

```sh
python benchmarks/adaptive/run.py --business --task-analysis hybrid --semantic-verification required --output semantic-report.json
```

#### Response checks and learning signals

Set the optional workflow field `"response":"integer_answer"` to require exactly one signed integer field, for example `{"answer":-26}`. Extra keys, duplicate keys, strings, floats and empty objects fail. Use `"response":"json_object"` for arbitrary objects. An explicit catalog contract takes precedence. Without one, `--adaptive-json` recognizes the requested shape `{"answer": N}` and otherwise accepts a JSON object.

For a single recognized Python call with a named relative input, a successful complete read must match both the requested path and the returned path. The client binds the call ID to a digest of the delivered text. A different complete snapshot invalidates the evidence. This checks the observation without reopening a file. Unsupported expressions stay unverified. The evaluator only handles a small set of one-parameter integer expressions and never runs source code.

| Field in `adaptive_metrics` | Meaning |
|---|---|
| `outcome` | Runtime completion or termination reason |
| `formatPassed` | Last response matched the requested format |
| `evidenceVerified` | Result of an applicable local arithmetic or artifact check |
| `milestonesCompleted` | Number of successful ordered steps, including multiple calls in one turn |

Absent verification fields mean no verdict. A well-formed wrong number can have `formatPassed=true` and `evidenceVerified=false`. Only an independent grader can assign a business pass. Tool batches containing milestones execute sequentially. Other batches retain the configured execution mode.

For multi-document citation checks, declare `memo.json` in `artifacts` and include this entry in `checks`.

```json
{"kind":"legal_sources","file":"memo.json","documents":{"agreement.txt":["1"],"amendment.txt":["2"]}}
```

Each source uses lines such as `Page 1: Clause A: Payment is due within thirty days.`. The output's `citations` array must cover every listed source. Each entry needs `source`, `page`, `clause` and an exact `quote` of at least 12 characters. The check verifies attribution. Legal conclusions still require review.

Minimal standalone catalog for a task that must produce a file

```json
{
  "professional": {
    "signals": ["report", "báo cáo"],
    "workflow": "Read the supplied figures, reconcile totals and save the report as JSON.",
    "tools": ["read", "write"],
    "required": ["write"],
    "artifacts": ["report.json"],
    "lessons": []
  }
}
```

Run offline regression tests with `cargo test --locked --test harness_e2e adaptive_` and `cargo test --locked --test achl_prompt`. The CLI test uses a loopback scripted provider and a real workspace write.

For a synthetic smoke test, build the release binary above and run `python -B benchmarks/adaptive/run.py --business --output smoke.json` with Python 3.12+. Add `--study --k 2 --mode parallel` or `--study --k 2 --mode sequential` for offline recursion with an adjacent `../harness2` checkout and its Python dependencies. Supply both `--api-url` and `--model` to replace the scripted solver. A failed grade returns 1 after writing results. See the [comparison and live runs](docs/plans/2026-12-20-adaptive-harness2-comparison.vi.md).

For seed S, the offline selector uses S+1 for proposals and S+2 through S+4 for paired validation. It requires all three candidate answers to pass and a gain in accuracy or lower total tokens at equal accuracy. A verified nominee therefore costs six extra solver runs per family. Only the final evaluation uses S for the selected workflow. The synthetic trajectory exposes up to 32 allowlisted tool names, success flags and a terminal outcome. Separate local grading reports still contain answers. Keep those reports out of learning exports.

## ACHL Opt-in Disposable Execution Profile

ACHL (`SPEC-ACHL-001`) is an opt-in disposable execution mode activated **only** on JSONL-RPC runs:

```bash
rust-lightweight-agent run --rpc \
  --achl-assignment /path/to/assignment.json \
  --achl-package /path/to/package-dir
```

- **Connected selection.** The assignment, contract and package must agree on family. Local adaptive flags cannot override a connected launch. The trusted assignment may provide `adaptiveTriggers`, an array of exact signal IDs. The client selects compatible triggered references and the optional lesson by intersection. An empty array excludes triggered content. Omission retains the original preselected package behavior. Untagged references remain mandatory. One pinned workflow, tool ceiling and route apply throughout repair.
- **Fallback.** The host must supply a verified compatible baseline when required. Removing ACHL flags returns to standard agent behavior and loses the ACHL restrictions.
- **Strict CLI & provider boundaries:** ACHL flags are rejected outside `run --rpc`, reject conflicting CLI/environment overrides, and forbid direct vendor API keys or non-Chat-Completions direct provider protocols (all model routes go through the approved Chat Completions proxy bound in the assignment).
- **Runtime isolation controls:**
  - Immutable in-memory package validation (rejects symlinks/NTFS reparse points, path traversal, duplicate normalized paths, undeclared files, executable/shebang scripts, oversized files, and invalid UTF-8).
  - Pre-enqueue private RPC command allowlist (rejects disallowed commands, duplicate `promptId`, and prompts while required MCP servers fail or remain unattached).
  - `AchlToolPolicy` capability ceiling + `canonical_mcp_tool_sha256` drift detection across registration, `tool_search`, argument validation, and pre-dispatch (fail-closed on MCP refresh or schema drift).
  - Conservative multibyte token reservation with progressive trimming and pre-flight `capacity_exceeded` refusal (`auto_compaction` and `Stop` hooks are disabled in ACHL mode).
  - Shared immutable `AchlRunBudget` across primary and repair prompts, atomic credit reservation, deadline cancellation, and volatile repeated-failure circuit breaking.
  - Numeric-only `AchlRunMetrics` projection (no raw prompt, file, or tool payloads).
- **Local contract verification:**

```bash
# Baseline RPC tool-visibility and tool_search telemetry (scripted mock SSE)
cargo test --locked --test achl_baseline baseline_visibility -- --nocapture

# Milestone B–C deterministic & raw-input contract suites (requires ACHL_CONTRACT_DRIVER)
ACHL_CONTRACT_DRIVER="$(pwd)/benchmarks/achl/mock-contract-driver.mjs" \
  node --test benchmarks/achl/checks.test.mjs \
              benchmarks/achl/routes.test.mjs \
              benchmarks/achl/study.test.mjs \
              benchmarks/achl/qualification.test.mjs \
              benchmarks/achl/rollout.test.mjs

# Rust lifecycle / fencing / receipt contract suite
ACHL_CONTRACT_DRIVER="$(pwd)/benchmarks/achl/mock-contract-driver.mjs" \
  cargo test --locked --test achl_lifecycle
```

Set `ACHL_REQUIRE_REAL_DRIVER=1` and `ACHL_EXPECTED_DRIVER_REVISION=<rev>` when running against a real product backend driver; local `mock-contract-driver.mjs` runs are strictly `NOT_FOR_RELEASE` and never produce official benchmark scores or production readiness.

## Architecture

See [ARCHITECTURE.md](ARCHITECTURE.md) for the module map (`src/agent/*`, `src/tools/*`, `src/harness.rs`, `src/mcp_client.rs`, `src/plan.rs`, `src/wss_stream.rs`, etc.), component boundaries, and third-party notices in `third_party/earendil/`.

## Benchmark Summary

Measured on Windows 11 (`win32 10.0.26300`, Intel Core Ultra 5 245K, 14 cores, 63.5 GiB RAM, Node.js `v24.14.0`) against the TypeScript/Node.js reference baseline (v1.10.0) using a deterministic local OpenAI-compatible mock server:

| Metric | `rust-lightweight-agent` | TS/Node.js Reference (v1.10.0) | Delta |
| :--- | :--- | :--- | :--- |
| Cold CLI `--version` (median, n=5) | `5.67 ms` | `1281.24 ms` | **~226x faster** |
| Cold CLI `--help` (median, n=5) | `5.64 ms` | `1350.10 ms` | **~239x faster** |
| JSONL-RPC Ready | `9.17 ms` | `1324.45 ms` | **~144x faster** |
| Idle Memory (Working Set / Private) | `7.23 MiB` / `1.35 MiB` | `145.17 MiB` / `183.18 MiB` | **~20.1x / ~136x lower** |
| Peak Memory (Working Set / Private) | `13.88 MiB` / `6.22 MiB` | `209.27 MiB` / `289.68 MiB` | **~15.1x / ~46.6x lower** |
| Binary / Package Footprint | `11.3 MiB` single binary (`0` `node_modules`) | `87.15 MiB` Node + `626.76 MiB` `node_modules` (`43,522` files) | **~63x smaller** |
| W1 Stream 20 chunks (median, n=10) | `1.27 ms` | `4.12 ms` | **~3.24x faster** |
| W2 Multi-turn Code Loop (median, n=5) | `19.70 ms` | `17.72 ms` | ~1.11x slower (`Connection: close` per turn vs Node HTTP keep-alive) |
| W3 Parallel Batch 6x `read` (median, n=5) | `6.39 ms` | `10.09 ms` | **~1.58x faster** |
| W4 Search 200 files offline (`grep`+`find`, n=5) | `~16–30 ms` (bimodal, `PASS`) | `11.71 ms` (`FAIL`: external `rg`/`fd` missing offline) | **Offline-ready in-process** |

Full methodology, charts, percentiles, and feature parity matrix: [benchmarks/BENCHMARK.md](benchmarks/BENCHMARK.md).

Run the standalone benchmark suite yourself:

```bash
node benchmarks/run-benchmark.mjs --skip-write
```
