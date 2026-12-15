# rust-lightweight-agent

Lightweight, self-contained Rust coding and autonomous execution agent runtime designed for sandboxed execution, CLI/RPC scripting, and WSS streaming. Ships as a single static-friendly binary (~9.9 MiB release build) with pure-Rust built-in coding tools, dynamic LLM provider configuration, project skills/instructions loading, context management with auto-compaction, MCP client integration, and fail-closed Docker bridge/sandbox support.

## Highlights

- **Single lightweight binary**: `10,384,896` bytes (`9.9 MiB`) release binary, built with Rust edition 2024 and 13 direct `[dependencies]` (`base64`, `futures-util`, `regex`, `rustls`, `serde`, `serde_json`, `sha2`, `time`, `tokio`, `tokio-rustls`, `tokio-tungstenite`, `tokio-util`, `webpki-roots`).
- **Fast cold start & tiny memory footprint**: `6.39 ms` median cold CLI (`--version`), `9.62 ms` JSONL-RPC ready time, `6.41 MiB` idle Working Set (`1.23 MiB` private RSS), and `11.05 MiB` peak Working Set under workload (see [benchmarks/BENCHMARK.md](benchmarks/BENCHMARK.md)).
- **Pure-Rust built-in toolset**: works completely offline without external `rg` or `fd` binaries, supporting sequential or parallel batch tool execution (`read`, `write`, `edit`, `bash`, `grep`, `find`, `ls`, plus deferred tool loading and MCP tool bridging).
- **Context & harness management**: token accounting, context breakdown (`inspect`), auto-compaction (`--auto-compact-at`, `--autocompact-buffer`), Anthropic cache retention controls, and replayable loop trace verification (`tests/fixtures/loop_traces/`).
- **Dynamic models, skills & subagents**: configure models via CLI flags, environment variables, or `--models-json` / `AGENT_MODELS_JSON`; load workspace skills/instructions and subagents from `.agent/` and `.agents/`.
- **Transports**: interactive `chat`, single-shot `run` (`--format` / `--rpc` JSONL mode), `wss-serve` WebSocket TLS streaming server, and distroless `bridge` mode.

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
| `trust status \| allow \| deny \| reset` | Manage project trust policy for workspace configs, hooks, and MCP servers |
| `chat` | Interactive terminal agent session |
| `run` | Execute a single prompt or start persistent JSONL-RPC mode (`--rpc` / `--format`) |
| `wss-serve` | Start WebSocket TLS streaming server (`--listen`, `--tls-cert`, `--tls-key`, `--token-file`) |
| `bridge` | Run allocation-scoped bridge transport (`--url`, `--allocation-id`, `--generation`, `--ca-file`) |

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
| `--tool-execution` | `AGENT_TOOL_EXECUTION` | Tool execution policy (sequential / parallel batching) |
| `--trust`, `--untrusted`, `--project-trust` | `AGENT_TRUST_PROJECT`, `AGENT_PROJECT_TRUST` | Project trust override |
| `--permission-mode`, `--bypass-permissions`, `--dangerously-skip-permissions` | `AGENT_PERMISSION_MODE`, `AGENT_BYPASS_PERMISSIONS` | Sandbox permission mode (`bypass` default, `auto-edit`, `ask`, `ask-all`) |
| `--non-interactive` | `AGENT_NON_INTERACTIVE` | Never wait on FE question/permission prompts |
| `--no-auto-compaction`, `--auto-compact-at`, `--autocompact-buffer` | `AGENT_AUTO_COMPACT_AT`, `AGENT_AUTOCOMPACT_BUFFER` | Context auto-compaction controls |
| `--session`, `--max-turns` | — | Session persistence file and turn limit |

### Shell Tool Runtime Environment

When executing shell commands (`bash` tool), the runtime exports:

- `AGENT_BASH_COMMAND`
- `AGENT_SESSION_ID`
- `AGENT_SESSION_FILE`
- `AGENT_PROVIDER`
- `AGENT_MODEL`
- `AGENT_REASONING_LEVEL`
- `AGENT_SHELL_PATH`

## Workspace Directory Convention

Workspace-local configuration uses `.agent/` and `.agents/`:

- `.agent/mcp.json` — project MCP server definitions
- `.agent/` & `.agents/` — project skills, agent definitions (e.g. `security-reviewer`, `test-writer`), and workspace instructions
- `~/.agent` — user-level agent home directory (overridable with `--agent-dir`)

## Docker Images

Two Dockerfiles are included for containerized deployments:

- [`Dockerfile.sandbox`](Dockerfile.sandbox): Debian `bookworm-slim` runtime with `bash`, `ca-certificates`, `curl`, `git`, `openssl`, `procps`, `python3`, exposing port `8443` and defaulting to `wss-serve`.
- [`Dockerfile`](Dockerfile): Distroless fail-closed `bridge` runtime image with third-party notices at `/usr/share/licenses/earendil/LICENSE`.

Additional demo/harness scaffolding lives under `mock-ui/` (supporting `local`, `docker`, and `opensandbox` modes plus live FE interaction/permission flows via `interaction_request` / `interaction_response`).

### Frontend Interaction & Permission Protocol (`run --rpc` / `wss-serve`)

- **Permission modes**: `bypass` (default for sandboxes — skips tool confirmations and auto-trusts workspace unless `--untrusted`), `auto-edit` (asks on shell/subagent/MCP), `ask` (asks on mutating/shell tools), and `ask-all`. Switchable live via `set_permission_mode`.
- **FE outbound requests (`type: "interaction_request"`)**: emitted for tool permissions (`kind: "permission"`), built-in `ask_user` tool questions/confirmations (`kind: "question" | "confirm"`), and workspace trust (`kind: "trust"`).
- **FE replies (`type: "interaction_response"`)**: resolves waiting requests with `decision` (`allow_once`, `allow_session`, `allow_all`, `deny`, `submit`, `confirm`, `cancel`, `allow_remember`), optional `selected[]`, `text`, and `remember`. The runtime broadcasts `type: "interaction_resolved"` when answered or cancelled.

## Architecture

See [ARCHITECTURE.md](ARCHITECTURE.md) for the module map (`src/agent/*`, `src/tools/*`, `src/harness.rs`, `src/context.rs`, `src/mcp_client.rs`, `src/plan.rs`, `src/policy.rs`, `src/wss_stream.rs`, etc.), component boundaries, and third-party notices in `third_party/earendil/`.

## Benchmark Summary

Measured on Windows 11 (`win32 10.0.26300`, Intel Core Ultra 5 245K, 14 cores, 63.5 GiB RAM, Node.js `v24.14.0`) against the TypeScript/Node.js reference baseline (v1.10.0) using a deterministic local OpenAI-compatible mock server:

| Metric | `rust-lightweight-agent` | TS/Node.js Reference (v1.10.0) | Delta |
| :--- | :--- | :--- | :--- |
| Cold CLI `--version` (median, n=5) | `6.39 ms` | `1281.24 ms` | **~200x faster** |
| Cold CLI `--help` (median, n=5) | `6.98 ms` | `1350.10 ms` | **~193x faster** |
| JSONL-RPC Ready | `9.62 ms` | `1324.45 ms` | **~138x faster** |
| Idle Memory (Working Set / Private) | `6.41 MiB` / `1.23 MiB` | `145.17 MiB` / `183.18 MiB` | **~22.6x / ~149x lower** |
| Peak Memory (Working Set / Private) | `11.05 MiB` / `4.41 MiB` | `209.27 MiB` / `289.68 MiB` | **~18.9x / ~65.7x lower** |
| Binary / Package Footprint | `9.9 MiB` single binary (`0` `node_modules`) | `87.15 MiB` Node + `626.76 MiB` `node_modules` (`43,522` files) | **~72x smaller** |
| W1 Stream 20 chunks (median, n=10) | `1.52 ms` | `4.12 ms` | **~2.71x faster** |
| W2 Multi-turn Code Loop (median, n=5) | `19.83 ms` | `17.72 ms` | ~1.12x slower (`Connection: close` per turn vs Node HTTP keep-alive) |
| W3 Parallel Batch 6x `read` (median, n=5) | `6.57 ms` | `10.09 ms` | **~1.54x faster** |
| W4 Search 200 files offline (`grep`+`find`, median, n=5) | `20.66 ms` (`PASS`) | `11.71 ms` (`FAIL`: external `rg`/`fd` missing offline) | **Offline-ready in-process** |

Full methodology, charts, percentiles, and feature parity matrix: [benchmarks/BENCHMARK.md](benchmarks/BENCHMARK.md).

Run the standalone benchmark suite yourself:

```bash
node benchmarks/run-benchmark.mjs --skip-write
```
