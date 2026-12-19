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

Freeze the RPC tool-visibility and `tool_search` discovery baseline (scripted mock SSE, no live model accuracy claims):

```bash
cargo test --locked --test achl_baseline baseline_visibility -- --nocapture
```

---

## 6. Cross-agent overhead (mock LLM)

Compares agent **overhead** (not model quality) of `rust-lightweight-agent` with Claude Code, Codex CLI, opencode and pi. Every agent talks to a local mock LLM on `127.0.0.1` (dummy key `sk-mock-000`, 0 ms think time), runs the same task (`Read target.py and tell me the name of the first function.`) with its **default tool set and system prompt**, and answers after one scripted `read` tool call. Runner: [cross-agent.mjs](cross-agent.mjs) · raw data: [results-cross-agent.json](results-cross-agent.json) · `node benchmarks/cross-agent.mjs [--runs 5] [--only ours,claude,...]` (needs pi installed in a side folder, see `--pi-dir`).

Host: Windows 11, Intel Core Ultra 5 245K (14 cores), 63.5 GiB RAM, Node v24.14.0. n = 5 per agent after one uncounted warm-up, agents interleaved per iteration.

| Agent | Version | Install MB | Cold --version med/p95 ms | Task wall med/p95 ms | OK | Clean | Peak tree MiB (med/max) | LLM reqs | 1st req body B | System B | Tools | Tools JSON B | ~Overhead tok/req |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| rust-lightweight-agent | 0.1.0 | 11.5 | 18.9 / 23 | 36.5 / 39.1 | 5/5 | yes | 0 / 16.9 | 2 | 10073 | 2138 | 9 | 7670 | 2452 |
| Claude Code | 2.1.331 | 387 | 36 / 42.4 | 537.4 / 601.6 | 5/5 | yes | 213.9 / 216.9 | 2 | 53086 | 7169 | 14 | 35357 | 10632 |
| Codex CLI | 0.170.0 | 494.6 | 71 / 77.6 | 859.3 / 907.3 | 5/5 | no (SKILL.md, C:/Users/doana) | 186.8 / 187.3 | 2 | 55693 | 34833 | 9 | 18444 | 13319 |
| opencode | 1.18.27 | 513.8 | 437.2 / 483 | 2053.3 / 2127.8 | 5/5 | no (<available_skills>) | 571.1 / 581.1 | 3 | 31425 | 9568 | 10 | 21471 | 7760 |
| pi | 0.73.1 | 143.6 | 1480.2 / 1594.8 | 1814.2 / 1968.3 | 5/5 | yes | 144.9 / 148.7 | 2 | 5605 | 2323 | 4 | 2953 | 1319 |

"Overhead tok/req" = (system prompt bytes + tools JSON bytes) / 4, per request, a rough estimate. "1st req" is the first request that declares tools. OK = exit 0, stdout contains `mod_entry`, and the mock served the final answer after a tool result.

Methodology:
- **Mock server** (in-process): OpenAI Chat Completions (ours, opencode, pi), OpenAI Responses (Codex, `wire_api="responses"`), Anthropic Messages (Claude Code). On a request with tools and no tool result it emits one tool call chosen from the declared tools (read tool if present, else the shell tool) built from the tool's JSON schema; once a tool result is present it answers `The first function is mod_entry.`; requests without tools (e.g. opencode's title request) get short text. Other probes (models, count_tokens) get a minimal JSON reply.
- **Memory**: one long-lived `powershell.exe` sampler (C# Toolhelp32 snapshot for parent pids + `Process.WorkingSet64`, about every 50-100 ms). Peak = max over samples of the summed WorkingSet64 of the root process and all its descendants (tree membership accumulates across samples, so orphans stay counted). Short runs get few samples (ours: median 3), so ours is a lower-bound-ish figure.
- **Wall time**: spawn to process exit. Node-based CLIs (Codex, pi) are launched as `node <entry.js>` directly, not through the `.cmd` shim.
- **Install MB**: ours = exe; Claude Code = resolved native exe; Codex/opencode = global npm package dir incl. platform binary; pi = its `node_modules` (plus Node itself, not counted).
- **Isolation**: each CLI gets temp config/state dirs (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, opencode `XDG_*` + `OPENCODE_CONFIG`, `PI_CODING_AGENT_DIR`, ours `--agent-dir`), `HOME/USERPROFILE/APPDATA/LOCALAPPDATA` pointed at temp dirs, and an allow-listed environment (no real API keys).

Caveats:
- Mock server, 0 ms think time: wall time is pure agent overhead and will not reflect real latency; 1 tool turn only.
- As-shipped defaults: tool sets and system prompts differ (Claude Code ships 14 tools, pi 4, ours 9), so per-request overhead reflects each product's default, not an equal feature set.
- Node-based CLIs include Node start-up (pi's 1.6 s cold `--version` is mostly Node module load).
- Traffic that could not be disabled: Codex opened a connection to `20.6.7.17:443`, and opencode to `20.6.7.17:443` and GitHub (`185.199.x.x:443`), despite autoupdate/models-fetch being disabled (observed with a netstat poll; payload unknown). Claude Code, pi and ours showed no non-loopback TCP. No real LLM API was contacted (all LLM requests hit the mock).
- opencode was configured with the `@ai-sdk/openai-compatible` provider and worked; whether it fetched anything at runtime is unknown (its GitHub connections above may be that). opencode makes a third (tool-less) request for session title.
- Ours finishes in about 40 ms, so its peak-memory figure rests on only 3 samples.
- Workspaces and per-CLI config/state/home dirs live under `D:/xbench-<timestamp>` (outside the user profile), so ancestor-directory skill/instruction discovery cannot pick up the operator's personal files. Every request was checked for `<available_skills>`, `SKILL.md` and `C:/Users/doana`: rust-lightweight-agent, Claude Code and pi are clean. Codex CLI (`SKILL.md`, `C:/Users/doana`) and opencode (`<available_skills>`) still sent matching text in their messages, so their System B and overhead figures are not profile-free and not directly comparable. Cause not yet traced (likely the CLIs resolving the profile without `USERPROFILE`; unverified).

---

## 7. ACHL Milestone B–C Evaluation & Contract Suites (Local Evidence)

Synthetic, deterministic, and raw-input contract verification for `SPEC-ACHL-001` T10, T11, T11a, and T12–T15. None of the local commands below produce official benchmark scores, live provider qualification, or production release readiness.

```bash
# T10: 5 families x positive/negative pairs (no macros, no external traffic)
node --test benchmarks/achl/checks.test.mjs

# T11a + T12–T15: Must fail closed when ACHL_CONTRACT_DRIVER is unset:
node --test benchmarks/achl/routes.test.mjs benchmarks/achl/study.test.mjs \
  benchmarks/achl/qualification.test.mjs benchmarks/achl/rollout.test.mjs
cargo test --locked --test achl_lifecycle

# Local mock driver (NOT_FOR_RELEASE; computes decisions from raw domain inputs,
# emits status="mocked", never "live-qualified"):
ACHL_CONTRACT_DRIVER="$(pwd)/benchmarks/achl/mock-contract-driver.mjs" \
  node --test benchmarks/achl/checks.test.mjs \
              benchmarks/achl/routes.test.mjs \
              benchmarks/achl/study.test.mjs \
              benchmarks/achl/qualification.test.mjs \
              benchmarks/achl/rollout.test.mjs

ACHL_CONTRACT_DRIVER="$(pwd)/benchmarks/achl/mock-contract-driver.mjs" \
  cargo test --locked --test achl_lifecycle

# Release-gate mode (fails closed on any mock-* revision or missing expected revision):
ACHL_CONTRACT_DRIVER="/abs/path/to/product-driver" \
ACHL_EXPECTED_DRIVER_REVISION="<pinned-product-rev>" \
ACHL_REQUIRE_REAL_DRIVER=1 \
  node --test benchmarks/achl/checks.test.mjs \
              benchmarks/achl/routes.test.mjs \
              benchmarks/achl/study.test.mjs \
              benchmarks/achl/qualification.test.mjs \
              benchmarks/achl/rollout.test.mjs
```

- **T11 Writable Experiment Fork:** `.worktrees/harness2-achl-fork` (branch `feat/achl-rust-agent`, based on pinned Harness² `6868817518876de8fd170c6a8354daca273b6191`, commit `6a489e4`). Read-only `harness2/` remains untouched. Run `python -m unittest discover -s tests -p test_rust_agent.py -v` inside the fork (`9/9` passing locally, including a live compiled `rust-lightweight-agent.exe` RPC round-trip).
- **Open External Gates:**
  1. **Supported Linux Python 3.12 & Docker WorkBuddy:** Run `harness2-demo --output runs/achl-smoke --k 2` with a fresh output root, `python -m unittest discover -s tests` (resolving Windows-only proposer failures on Linux), and Docker WorkBuddy runner image execution in `.worktrees/harness2-achl-fork`.
  2. **Live BE Proxy & Official Per-Family Benchmarks:** Live Chat Completions proxy adapter/policy mapping and billed-spend reconciliation for all 25 solver × workload cells (AC-24..28), plus official per-family metrics (JobBench, LAB, WorkBuddy office/web/code: assigned, attempted, delivered, graded, ungraded, paired delta, CI, token usage, p95 latency, peak memory, regression count).
  3. **Disposable Staging Rehearsal & NFR Proof:** End-to-end `baseline → scoped canary → rollback` rehearsal in a disposable staging environment with real RBAC, monitoring, feature-disable sign-off, and single-region p95 < 100 ms cached resolution / policy validation measurement (NFR-01..04).

