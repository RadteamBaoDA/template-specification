# Benchmark & Comparison: `rust-lightweight-agent` vs TypeScript/Node.js Reference Baseline (`v1.10.0`)

Empirical benchmark and architectural comparison between:
- **`rust-lightweight-agent`**: release native Rust binary ([Cargo.toml](../Cargo.toml), [ARCHITECTURE.md](../ARCHITECTURE.md))
- **TypeScript/Node.js reference baseline (`v1.10.0`)**: upstream coding agent running on Node.js 24 (`source-resolver.ts` over TypeScript sources, JSONL RPC mode)

Raw dataset: [results-latest.json](results-latest.json) (TS reference columns; Rust columns were re-measured after the tool/MCP parity work, rust-only run, see section 3 note) · Runner script: [run-benchmark.mjs](run-benchmark.mjs)

---

## 1. Environment & Methodology

- **Host & OS**: Windows `10.0.26300` (`win32`), `Intel(R) Core(TM) Ultra 5 245K` (14 cores), `63.5 GiB` RAM, Node.js `v24.14.0`
- **Invocation parity**:
  - **`rust-lightweight-agent`**: `rust-lightweight-agent.exe run --rpc --no-mcp --no-skills --no-instructions --tools read,edit,write,grep,find,ls`
  - **TypeScript/Node.js reference (`v1.10.0`)**: Node.js 24 with `--mode rpc --no-session --no-extensions --no-mcp --no-themes --no-skills --no-prompt-templates --no-context-files --offline --tools read,edit,write,grep,find,ls`

> [!NOTE]
> In the reference checkout, `packages/coding-agent/dist` was not pre-built, so the reference runtime executed directly from `.ts` source via `source-resolver.ts`. Consequently, **cold CLI startup** on the reference runtime includes Node.js ESM/TS resolution overhead, whereas **W1–W4 steady-state RPC workloads** (measured after warmup inside a persistent process) compare warm V8 vs native Rust execution directly.

- **Local Mock SSE Server**: In-process HTTP `127.0.0.1:0` OpenAI-compatible Chat Completions SSE server (`0 ms` synthetic think-time) operating over a temporary workspace of **200 Python files** (`src/mod_001.py` .. `src/mod_200.py`) plus `target.py` (~500 lines).

---

## 2. Footprint, Cold Startup & Memory Usage

| Metric | `rust-lightweight-agent` | TS/Node.js Reference (`v1.10.0`) | Delta |
| :--- | ---: | ---: | ---: |
| Runtime binary size | **11.33 MiB** (`11,880,448 B`) | **87.15 MiB** (`91,380,224 B` Node) | **7.7x smaller** |
| External runtime packages | **0 B** (self-contained binary) | **626.76 MiB** (`43,522` files in `node_modules`) | **~63x smaller** total footprint |
| Direct Rust dependencies (`Cargo.toml`) | 14 crates (`dev`: 1) | Monorepo + npm dependency graph | — |
| Core source size | **51** `.rs` files (**21,780 LOC**) | **504** `.ts` files (**115,949 LOC**) | **5.3x fewer LOC** |
| Cold `--version` (median / p95 / max, n=5) | **5.67 ms** / 8.26 ms / 8.26 ms | **1,281.24 ms** / 1,367.01 ms / 1,367.01 ms | **226x faster** |
| Cold `--help` (median / p95 / max, n=5) | **5.64 ms** / 6.95 ms / 6.95 ms | **1,350.10 ms** / 1,380.05 ms / 1,380.05 ms | **239x faster** |
| RPC Ready (`spawn` -> `get_state` OK) | **9.17 ms** | **1,324.45 ms** | **144x faster** |
| Idle Memory (`WorkingSet` / `Private`) | **7.23 MiB** / **1.35 MiB** | **145.17 MiB** / **183.18 MiB** | **20.1x WS** (**135.7x Private**) lower |
| Peak Memory after W1–W4 (`WorkingSet` / `Private`) | **13.88 MiB** / **6.22 MiB** | **209.27 MiB** / **289.68 MiB** | **15.1x WS** (**46.6x Private**) lower |

```mermaid
xychart-beta
    title "Memory Footprint RSS (MiB - lower is better)"
    x-axis ["Idle WorkingSet", "Idle Private", "Peak WorkingSet", "Peak Private"]
    y-axis "MiB" 0 --> 300
    bar [7.23, 1.35, 13.88, 6.22]
    bar [145.17, 183.18, 209.27, 289.68]
```
*(Bar 1: `rust-lightweight-agent` · Bar 2: TS/Node.js Reference `v1.10.0`)*

---

## 3. Steady-State Warm RPC Workload Performance

| Workload | `rust-lightweight-agent` (Median / Mean / P95) | TS/Node.js Reference (`v1.10.0`) (Median / Mean / P95) | Notes |
| :--- | ---: | ---: | :--- |
| **W1: SSE Stream** (20 text deltas, 10 runs) | **1.27 ms** / 1.29 ms / 1.57 ms | **4.12 ms** / 4.13 ms / 5.23 ms | Rust **3.24x faster** |
| **W2: Multi-turn Code Loop** (`read` ~500 lines -> `edit` 2 hunks -> `read`, 5 runs) | **19.70 ms** / 20.27 ms / 25.03 ms | **17.72 ms** / 17.88 ms / 19.83 ms | Near parity; Node uses HTTP keep-alive while Rust opens a fresh TCP connection per turn (`Connection: close`) |
| **W3: 6-Tool Parallel Batch** (`4x read` + `2x write` + disk verification, 5 runs) | **6.39 ms** / 6.43 ms / 6.97 ms | **10.09 ms** / 13.37 ms / 27.41 ms | Rust **1.58x faster** median, **3.9x tighter** P95 tail latency |
| **W4: 200-File `grep` + `find` (offline)** (5 runs) | **~16–30 ms** (bimodal; `PASS`, matched `mod_025.py`) | `11.71 ms` (`FAIL`, `isError: true`) | Reference requires external `rg` & `fd` binaries; Rust runs built-in in-process search |
| **Pinned Loop Trace Parity** (`cargo test --release --locked --test trace_manifest`) | **0.01s** (`14/14` SHA-256 pairs matched) | — | Deterministic harness/event stream parity |

> [!NOTE]
> Rust columns re-measured 2026-12-16 on the tool/MCP parity branch (`node benchmarks/run-benchmark.mjs`, rust-only, `--baseline-cmd` omitted); TS reference columns are carried over from the original run. The release binary grew to `11,880,448 B` (limit `12,215,808 B`) from the `ignore`/`globset` crates and the new tools. W3 median stayed within +3% (`6.28-6.74 ms` over 5 runs). W4 median is bimodal on this host (`~16 ms` or `~30 ms` per run, min `15.6 ms` every run, vs the earlier `20.66 ms`): the five runs gave `16.85`, `31.14`, `30.36`, `29.70`, `16.16 ms`; the table shows the range and the chart uses the median of the five run medians (29.70 ms).

```mermaid
xychart-beta
    title "Warm Steady-State Median Latency (ms - lower is better)"
    x-axis ["W1 Stream-20", "W2 Code-Loop", "W3 Batch-6", "W4 Search-200 (Rust only)"]
    y-axis "ms" 0 --> 35
    bar [1.27, 19.70, 6.39, 29.70]
    bar [4.12, 17.72, 10.09, 0]
```
*(Reference W4 bar is omitted/`0` because `grep` and `find` errored offline without external `rg`/`fd`.)*

W4 bar is the median of the five run medians (29.70 ms); the table shows the bimodal range (~16–30 ms).

### Engineering Takeaways

1. **Container & sandbox density**: Starting in ~`10 ms` with `7.23 MiB` Working Set (`1.35 MiB` Private) enables spawning short-lived sandboxed workers cleanly inside tight memory budgets without Node.js/V8 warmup overhead.
2. **Why W2 (`Code Loop`) is ~`19.8 ms` vs `17.7 ms`**: Across 4 zero-latency loopback HTTP round-trips, TCP connection setup dominates. Node's HTTP client pools keep-alive connections across turns, whereas Rust currently dials per turn with `Connection: close`. Under real LLM inference latencies (300–2000+ ms TTFT), that ~`2 ms` TCP delta disappears.
3. **Predictable tail latency & offline autonomy**: W3 completes 6 concurrent tool operations in `6.39 ms` (`P95 = 6.97 ms` vs `27.41 ms` in V8), and W4 operates offline with zero external CLI dependencies (`ripgrep`/`fd` not required).

---

## 4. Feature & Architecture Matrix

| Area | `rust-lightweight-agent` | TS/Node.js Reference (`v1.10.0`) |
| :--- | :--- | :--- |
| **Loop & Hook Semantics** | **14/14 trace SHA-256 parity** (`execute_sequential` default) + parallel tool batching (`--tool-execution`) | Reference agent loop (parallel tool calls default) |
| **Coding Tools** | `read` (text + base64 images), `edit` (fuzzy match + diff + mutation queue), `write`, pure-Rust `grep`/`find`/`ls`, shell `bash`/`powershell` | `read` (+ image resize), `edit` (mutation queue), `write`, `grep`/`find` (via `rg`/`fd`), `ls`, shell |
| **Structured Plan & Context** | Built-in `update_plan` (`plan.rs`), detailed `ContextBreakdown` (`inspect`) | Extension / external session plugins |
| **Skills & Instructions** | `AGENTS.md`/`CLAUDE.md` discovery, Agent Skills (`.agent/` & `.agents/`), progressive disclosure, `skills list \| validate \| show` | Full support + npm/git package installer |
| **Custom Subagents** | Built-in `.agent/agents` & `.agents/agents` + delegation tool (`src/agent/subagents.rs`) | Extension / custom tools |
| **Deferred Tool Loading** | Built-in `tool_search` (`--defer-tools`, `AGENT_DEFER_TOOLS`) | Deferred MCP / code-mode extensions |
| **MCP Client** | `stdio` & `http` JSON-RPC 2.0, `Mcp-Session-Id`, server instructions, tools, resources, prompts, background HTTP SSE push (`mcp_client.rs`) | Full MCP + OAuth + extension hooks |
| **Prompt Caching & Compaction** | Anthropic `cache_control` (`--cache-retention`), `cache_stats`, usage-calibrated token accounting, auto-compaction (`--auto-compact-at`, `--autocompact-buffer`) | Full (`cache-stats`, message threads, compaction + branch summarization) |
| **Project Trust** | Built-in `trust status \| allow \| deny \| reset`, `--trust` / `--untrusted` (`policy.rs`) | Interactive TUI project trust prompt |
| **Dynamic Model Routing** | `openai-completions` & `anthropic-messages`, dynamic `--models-json` / `AGENT_MODELS_JSON`, hot-swap via RPC | 25+ provider adapters & OAuth store |
| **Transports & Sandbox Security** | CLI (`chat`, `run`, `inspect`, `skills`, `trust`), JSONL `--rpc`, TLS WSS `wss-serve`, fail-closed distroless `bridge` (`Dockerfile`), `Dockerfile.sandbox` | CLI (`text`/`json`/`rpc`), TS SDK, HTML export |
| **Interactive Terminal TUI / JS Plugins** | Intentionally omitted (delegates UI to Web FE / Mock UI over WSS or RPC) | Built-in terminal TUI, themes, JS extensions |

---

## 5. Reproducing the Benchmark

Build the release binary first, then run the portable benchmark script from the repository root:

```bash
cargo build --release --locked --bin rust-lightweight-agent
node benchmarks/run-benchmark.mjs
```

Use `--skip-write` to print results without updating `benchmarks/results-latest.json`:

```bash
node benchmarks/run-benchmark.mjs --skip-write
```

Run with an optional compatible JSONL-RPC baseline binary for side-by-side comparison:

```bash
node benchmarks/run-benchmark.mjs --skip-write \
  --baseline-cmd /path/to/baseline-cli \
  --baseline-args '["--mode","rpc","--agent-dir","{agentDir}"]'
```
