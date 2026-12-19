# Agent core module architecture map

Core agent loop, tool execution, prompt assembly, context management, and parity verification. MIT-licensed third-party notice retained at [third_party/earendil/LICENSE](third_party/earendil/LICENSE).

| Functional area | Rust modules (`src/`) | Integration tests (`tests/`) |
|---|---|---|
| Domain message & event types | `agent::types` (`Message`, `AgentContext`, `AgentEvent`, `AgentToolResult`) | `message_types`, `trace_manifest` |
| Bounded event stream | `agent::events` (`event_stream`, `EventSink`, `EventStream`) | `event_stream` |
| Agent turn & tool continuation loop | `agent::turn` (`run_agent_loop`, `run_agent_loop_continue`, `run_loop`, `declare_tool_changes`) | `turn_loop`, `trace_manifest` |
| Assistant response streaming bridge | `agent::stream` (`stream_assistant_response`) | `turn_loop` |
| Tool batch execution & mutation queue | `agent::tools` (`ToolExecutionMode`, `execute_sequential`, `execute_parallel`), `tools::file_mutation_queue` | `tool_loop_unit`, `tool_execution`, `harness_e2e` |
| Token usage & prompt cache telemetry | `agent::usage` (`UsageTotals`), `agent::cache_stats` (`compute_cache_stats`, Anthropic `cache_control`, `prompt-caching-2024-07-31`) | `context`, `skills_instructions`, `harness_e2e` |
| Workspace project trust gate | `agent::trust` (`DefaultProjectTrust`, `ProjectTrustStore`, `resolve_project_trust`) | `skills_instructions` |
| Bounded truncation & replacement | `agent::text` (`truncate_head`, `truncate_tail`, `normalize_to_lf`, `apply_replacements_to_original`) | `artifact` |
| Frontmatter & BOM handling | `agent::frontmatter` (`strip_bom`, `split_bom`, `parse_frontmatter`, `strip_frontmatter`) | `skills_instructions` |
| Instructions discovery (`AGENTS.md` / `CLAUDE.md`) | `agent::instructions` (`load_context_file_from_dir`, `load_project_context_files`) | `skills_instructions`, `harness_e2e`, `cli_wss_e2e` |
| Skills & custom subagent discovery | `agent::skills`, `agent::subagents` (`SkillDiscoveryMode`, `find_git_repo_root`, `load_skills`, `load_custom_agents`) | `skills_instructions`, `harness_e2e`, `cli_wss_e2e` |
| Prompt templates & system sections | `agent::prompt` (`parse_command_args`, `substitute_args`, `load_prompt_templates`, `build_system_prompt`, `build_system_prompt_sections`) | `skills_instructions`, `harness_e2e`, `cli_wss_e2e` |
| Fuzzy diff & unified patch | `agent::diff` (`normalize_for_fuzzy_match`, `apply_edits_to_original_content`, `build_unified_diff`) | `skills_instructions`, `code_tools` |
| Coding tools, image read & MCP client | `tools::{mod,path,read,edit,write,grep,find,ls,plan,shell,file_mutation_queue,truncate,file_times}`, `mcp_client`, `mcp_stdio` (`tool_search`, `delegate_agent`, MCP stdio/HTTP/SSE push `mcp__*`, `list_mcp_resources`, `list_mcp_resource_templates`, `read_mcp_resource`, MCP `prompts/*`, image `read` base64 blocks, `update_plan` DAG) | `code_tools`, `harness_e2e`, `cli_wss_e2e` |
| Tool output limits & stale-file guard | `tools::truncate` (`truncate_output`, `tail_notice`, spill files: 2000 lines / 51,200 B), `tools::file_times` (read-before-edit mtime check) | `tool_parity`, `code_tools` |
| MCP stdio transport | `mcp_stdio` (child process, request/response correlation, fails pending calls when the server exits; `mcp_client` owns config, negotiation, pagination, `list_changed`) | `mcp_parity` |
| Stateful harness, providers, sessions & transport | `harness` (`Harness`, `ContextBreakdown`, `QueueHandle`), `provider` (OpenAI+Anthropic SSE, retry, `ModelSpec` hot-swap), `session` (LLM compaction & JSONL persistence), `wss_stream` (`serve_wss`, `drive_rpc_session`), `cli` | `harness_e2e`, `cli_wss_e2e` |
| ACHL opt-in disposable profile & policy guard | `achl` (`AchlAssignment`, `AchlPackage`, `AchlToolPolicy`, `canonical_mcp_tool_sha256`, `fit_achl_request`, `AchlRunBudget`, `AchlRunMetrics`) | `achl_baseline`, `achl_package`, `achl_rpc`, `achl_provider`, `achl_prompt`, `achl_projection`, `achl_review_fixes`, `achl_lifecycle` |

## Boundaries

The bounded Rust event stream has one receiver. End without a terminal result returns a typed error instead of waiting indefinitely. The core takes standard domain messages only; provider-specific fields remain JSON. Live access to models and tools belongs to the host. `agent::turn::run_agent_loop` preserves strict sequential execution as the trait default (verified by `trace_manifest`, `turn_loop`, and `tool_execution`), while `Harness` enables parallel concurrency-safe tool batching with per-path `FileMutationQueue` serialization by default (`--tool-execution sequential` disables). Before-tool hooks receive immutable validated arguments; the host validates after transforming and before executing. No terminal UI or JavaScript extension runtime ships in the core.

ACHL disposable execution (`src/achl.rs`) is strictly opt-in via `--achl-assignment` and `--achl-package` on `run --rpc`; `src/wire.rs::Init` is unchanged so non-ACHL clients and transports see no wire-format changes. In ACHL mode, the private RPC command allowlist filters incoming commands before enqueue; `AchlToolPolicy::allows_tool` is the single source of truth across registration, `tool_search`, validation, and pre-dispatch (failing closed on MCP refresh errors or `canonical_mcp_tool_sha256` schema drift); `auto_compaction` and `Stop` hooks are disabled; and `AchlRunMetrics` exposes only bounded numeric counters and status enums (never raw prompt, file, or tool payloads). Host BE proxy routing, lifecycle coordination, study aggregation, qualification evaluation, and rollout/UI control planes live outside the Rust binary and are verified against `benchmarks/achl/*` and `tests/achl_lifecycle.rs` via `ACHL_CONTRACT_DRIVER`.

## Verification

Run `cargo test --locked --test trace_manifest -- --nocapture` to verify the pinned loop trace dataset (`tests/fixtures/loop_traces/SHA256SUMS` and `tests/fixtures/loop_traces/parity.txt`) against the Rust runtime.
