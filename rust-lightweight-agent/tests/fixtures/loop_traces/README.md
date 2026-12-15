# Agent loop reference traces

Pinned deterministic trace fixtures verifying `run_agent_loop` and `run_agent_loop_continue` event ordering, hook sequencing, queue draining, and usage/error handling.

Each `.jsonl` uses UTF-8 and LF and contains two records (`input` and `expected`). Raw file integrity is verified against `SHA256SUMS` and normalized parity digests against `parity.txt`.

| Record | Fields |
| --- | --- |
| `input` | `schema`, `sourceCommit`, `case`, and `anchorLines` identify the trace. `run` selects `prompt` or `continue`. `messages` contains prompts and `contextMessages` the existing transcript. `responses` contains the provider terminal message and stream events. `abort: true` aborts before emission. `model`, `tools`, `toolDeclarations`, and `hooks` describe mocks. |
| `expected` | `events` contains the full ordered `AgentEvent` objects and `messages` contains returned messages. `requests` contains each full provider transcript and `requestCount` counts requests. `hooks` records callback invocation order, `toolExecutionIds` records executed IDs, and `sequence` interleaves events, hooks, requests, and executions. |

Timestamps and measured durations are normalized to `0` in trace fixtures. `echo` returns `echoed: <value>` with `{value}` details and synthetic usage totals; `abort` forces sequential execution, triggers cancellation inside its body, and fails with `interrupted`.

`convertToLlm` preserves standard roles. `transform: true` keeps the trailing two messages. `finish` selects `end`, single `continue`, or `observe`. `queue: true` installs steering/follow-up queues. `prepareRequest: true` appends `prepared`. `beforeTool: "deny"` blocks with `Blocked by policy` and terminates. `afterTool: "terminate"` marks termination, and `afterTool: "patch-usage"` overrides usage and cost totals.
