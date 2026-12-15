# Pi to Rust source map

Upstream [earendil-works/pi](https://github.com/earendil-works/pi/tree/87b058778aeab63f9a21e2419f2758cb829127d2) at 87b058778aeab63f9a21e2419f2758cb829127d2. Translated portions retain [Pi's MIT notice](third_party/pi/LICENSE). All paths below are relative to packages/ in that revision.

| Source | Target in src/pi | Tests |
|---|---|---|
| agent/src/types.ts:374–end and ai/src/types.ts:521–645 | types.rs, Message, AgentContext, AgentEvent, AgentToolResult | pi_types, pi_manifest |
| ai/src/utils/event-stream.ts:26–96 | events.rs, event_stream, EventSink, EventStream | pi_events |
| agent/src/agent-loop.ts:111–383 and ai/src/utils/transcript.ts:58–67,123–166 | turn.rs, run_agent_loop, run_agent_loop_continue, run_loop, declare_tool_changes | pi_turn |
| agent/src/agent-loop.ts:390–485 | stream.rs, stream_assistant_response | pi_turn |
| agent/src/agent-loop.ts:488–683,684–end | tools.rs, ToolExecutionMode, execute_sequential, execute_parallel, preparation, execution and finalization helpers | pi_tool_unit, pi_tools, harness_e2e |
| coding-agent/src/core/usage-totals.ts | usage.rs, create_usage_totals, add_usage_to_totals, combine_usage | context |
| coding-agent/src/core/cache-stats.ts and ai/src/api/anthropic-messages.ts | cache_stats.rs, compute_cache_stats, provider.rs (`CacheRetention`, Anthropic `cache_control`, `prompt-caching-2024-07-31`) | pi_skills_instructions, harness_e2e |
| coding-agent/src/core/project-trust.ts and core/trust-manager.ts | trust.rs, DefaultProjectTrust, ProjectTrustStore, resolve_project_trust | pi_skills_instructions |
| coding-agent/src/core/tools/truncate.ts and coding-agent/src/core/tools/edit-diff.ts | text.rs, truncate_head, truncate_tail, truncate_line, slice_head, slice_tail, normalize_to_lf, apply_replacements_to_original | artifact |
| coding-agent/src/utils/frontmatter.ts and utils/text.ts | frontmatter.rs, strip_bom, split_bom, parse_frontmatter, strip_frontmatter | pi_skills_instructions |
| coding-agent/src/core/resource-loader.ts:214–310 | instructions.rs, load_context_file_from_dir, load_project_context_files | pi_skills_instructions, harness_e2e, cli_wss_e2e |
| coding-agent/src/core/skills.ts and core/package-manager.ts:455–558, 2690–2818 | skills.rs, agents.rs, SkillDiscoveryMode, find_git_repo_root, collect_ancestor_agents_skill_dirs, load_skills, load_custom_agents | pi_skills_instructions, harness_e2e, cli_wss_e2e |
| coding-agent/src/core/prompt-templates.ts and core/system-prompt.ts | prompt.rs, parse_command_args, substitute_args, load_prompt_templates, expand_prompt_template, build_system_prompt_sections, build_system_prompt, diff_system_prompt_sections | pi_skills_instructions, harness_e2e, cli_wss_e2e |
| coding-agent/src/core/tools/edit-diff.ts (fuzzy + unified diff) | diff.rs, normalize_for_fuzzy_match, apply_edits_to_original_content, build_unified_diff | pi_skills_instructions, code_tools |
| coding-agent/src/core/tools/{read,edit,write,grep,find,ls,bash,powershell,file-mutation-queue}.ts, utils/mime.ts, utils/shell.ts, core/mcp-servers.ts | src/tools/{mod,path,read,edit,write,grep,find,ls,plan,shell,file_mutation_queue}.rs, src/mcp_client.rs, ToolRegistry (`tool_search`, `delegate_agent`, MCP stdio/HTTP/SSE push `mcp__*`, `list_mcp_resources`, `list_mcp_resource_templates`, `read_mcp_resource`, MCP `prompts/*`, image `read` base64 blocks), `update_plan` DAG | code_tools, harness_e2e, cli_wss_e2e |
| agent/src/agent.ts and coding-agent/src/modes/rpc/rpc-types.ts and core/compaction/ + core/session-manager.ts | src/{harness,provider,session,wss_stream,cli}.rs, Harness (`ContextBreakdown` calibrated on `usage.input`), QueueHandle, OpenAiCompatibleProvider (OpenAI+Anthropic SSE, retry, ModelSpec hot-swap), LLM Compaction & JSONL sessions, serve_wss, drive_rpc_session, CLI | harness_e2e, cli_wss_e2e |

## Boundaries

The bounded Rust event stream has one receiver. End without a terminal result returns a typed error instead of waiting indefinitely. The core takes standard Pi messages only. Provider-specific fields remain JSON. Live access to models and tools belongs to the host. `pi::turn::run_agent_loop` preserves Pi's exact sequential execution default (tested by `pi_manifest`/`pi_turn`/`pi_tools`), while `Harness` enables parallel concurrency-safe tool batching with per-path `FileMutationQueue` serialization by default (`--tool-execution sequential` disables). Before hooks receive immutable validated arguments. The host must validate after transforming and before executing. The test adapter checks the echo fixture schema only. Tool hooks and turn hooks expose a reduced context surface, including the current transcript but excluding Pi's mutable provider settings, extension-defined messages and independent newMessages snapshot. No UI/TUI or TypeScript extension VM ships in the core.

## Reproduction

Use the [capture guide](tests/fixtures/pi/README.md). Run `cargo test --locked --test pi_manifest -- --nocapture`. The manifest test requires the pinned dataset, checks each raw file SHA-256, then compares the complete normalized expected and actual JSON values. [Hash pairs](tests/fixtures/pi/parity.txt) record case, Pi output and Rust output after serializing both through serde_json under the same lockfile. No production provider or deployment is tested by these cases.
