# Agent loop gaps — implementation plan

**Goal:** close the five agent-loop findings left by `2026-12-17-agentic-readiness.md` (D-54 list): instruction-file loading, `continue` after a failed turn, skill `allowed-tools` / `model`, date and git info in the system prompt, summarizer usage.

**Scope (owner, 2026-12-18):** agent loop only. No changes to CI, the WSS protocol, MCP or mock-ui. The one RPC addition is a `continue` command branch (D-61).

**Global constraints:** no new crates; tests pass on Windows (`cargo test --release --locked`) and on Linux (WSL `rla-linux`); `cargo clippy --release --all-targets -- -D warnings` and `cargo fmt --check` clean; release binary ≤ 13,631,488 B. One commit per task, pushed to `main`.

## Decisions

- **D-58** Instruction files (`AGENTS.md`, `CLAUDE.md`, ...) found in the workspace and its ancestors are project resources: they count in `collect_trust_gated_project_resources` and are dropped when the workspace is untrusted. The `--agent-dir` file is user-level and always loads.
- **D-59** The ancestor walk for instruction files stops at the git root; with no git repository only the working directory is read. (author's call)
- **D-60** Each instruction file is capped at 64 KiB (`MAX_CONTEXT_FILE_BYTES = 65_536`); longer files are cut at a char boundary, a line `[truncated: {path} is {n} bytes, limit 65536]` is appended and a diagnostic is recorded. (author's call)
- **D-61** `continue`: when the last message is an assistant message with stop reason `error` or `aborted`, it is removed from history and the run continues from the message before it. Any other last assistant message keeps today's error. Exposed as RPC command `continue` (shared by `--rpc` and `wss-serve`). (owner)
- **D-62** Skill `allowed-tools` pre-approves tools only for a run started by the user with `/skill:name`, and only until that run ends. Plain tool names (normalized with `normalize_agent_tool`, MCP names as `mcp__server__tool`) become temporary tool grants. `Bash(cmd:*)` / `PowerShell(cmd:*)` become temporary command rules built with `command_rule`, so only listed leaf actions get a prefix. A bare `Bash` / `PowerShell` (all shell) is ignored with a diagnostic. A skill the model reads by itself grants nothing. Only skills from the agent's own skills dir (`--agent-dir/skills`, else `~/.agent/skills`, source `agent`) grant; project, `~/.agents/skills`, `~/.claude/skills` and `--skill` skills grant nothing (D-66, owner). Shell entries with metacharacters are ignored. (owner)
- **D-63** Skill `model`: for a run started with `/skill:name`, the run uses that model when the provider catalog lists it, then the previous model is restored, also on error or abort. `inherit` keeps the current model; an unlisted id keeps it and records a diagnostic. (owner)
- **D-64** System prompt environment adds `Date: YYYY-MM-DD` (UTC) and `Git branch: {name}` (read from `.git/HEAD`, no process). When the workspace is explicitly trusted (trust store or override such as `--trust`; the default `always` does not count, because repo config can make `git status` run programs) it also adds `git status --short --branch` output, run with `-c core.fsmonitor=false`, at most 40 lines, killed after 2 s; failure omits the section. (owner)
- **D-65** The compaction summarizer's provider usage is added to the session usage totals, whether or not its summary is used.

## Tasks

1. **Instruction files** (D-58, D-59, D-60) — `src/agent/instructions.rs`, `src/agent/trust.rs`, `src/harness.rs`.
2. **Summarizer usage** (D-65) — `src/harness.rs` `compact_with_provider`.
3. **Date and git in the system prompt** (D-64) — `src/agent/prompt.rs`, `src/harness.rs`.
4. **Continue after a failed turn** (D-61) — `src/harness.rs`, RPC dispatch in `src/wss_stream.rs`.
5. **Skill `allowed-tools` and `model`** (D-62, D-63) — `src/agent/skills.rs`, `src/agent/interactions.rs`, `src/harness.rs`.

Each task: failing test first, implementation, full suite, review, commit, push.
