# Pi loop traces

The capture test `packages/agent/test/rust-port-traces.test.ts` in the Pi checkout calls the pinned `runAgentLoop` and `runAgentLoopContinue` with a fake streaming provider. It records Pi events at the event sink and snapshots the transcript passed to the provider. The fixture producer runs with Node `24.14.0`, npm `11.9.0` and Vitest `4.1.12`. [Pi commit 87b0587](https://github.com/earendil-works/pi/tree/87b058778aeab63f9a21e2419f2758cb829127d2) · [Pinned upstream tests](https://github.com/earendil-works/pi/blob/87b058778aeab63f9a21e2419f2758cb829127d2/packages/agent/test/agent-loop.test.ts)

Each `.jsonl` uses UTF-8 and LF and contains two records.

| Record | Fields |
| --- | --- |
| `input` | `schema`, `sourceCommit`, `case` and upstream test `anchorLines` identify the trace. `run` selects the prompt or continuation entry point. `messages` contains prompts and `contextMessages` the existing transcript. `responses` contains the provider's terminal message and its full ordered stream events. `abort: true` aborts the signal just before that response emits. `model`, `tools`, `toolDeclarations` and `hooks` describe the mock model, tool behavior, model-visible tool declarations and callbacks. |
| `expected` | `events` contains the full ordered `AgentEvent` objects and `messages` contains the returned messages. `requests` contains each full provider transcript and `requestCount` counts those requests. `hooks` contains callback names in invocation order. `toolExecutionIds` contains IDs whose executable tool body ran. `sequence` interleaves `event:<type>`, `hook:<name>`, `request:<one-based index>` and `execute:<tool call ID>`. Tool hook names include the call ID. |

The capture sets each timestamp and measured duration to `0` wherever the field exists. JSON serialization omits undefined properties. Each tool ID is fixed in the scripted input and reused across the provider response, events, hooks and results. Ordering, partial snapshots, messages, tool arguments, tool results, usage, costs, error strings and stop reasons are kept.

`echo` accepts a required `value` string. It returns text `echoed: <value>`, details `{value}` and usage with input 1, output 2, cache read 3, cache write 4 and total 10. The usage cost values are 0.1, 0.2, 0.3, 0.4 and total 1. `abort` uses the same schema, forces sequential execution, aborts the signal from its body and throws `interrupted`.

`convertToLlm` passes standard Pi message roles through. `transform: true` keeps the last two messages for that request. `finish` selects unconditional `end`, `continue` on its first invocation only, or `observe` without a decision. `queue: true` installs an empty steering queue, a follow-up queue that returns the user message `queued` on its first poll, and a next-turn preparation callback that returns undefined. `prepareRequest: true` copies the current request context and appends the user message `prepared` to the replacement transcript. `beforeTool: "deny"` blocks with `Blocked by policy` and asks Pi to terminate. `afterTool: "terminate"` marks the outcome as terminating. `afterTool: "patch-usage"` replaces tool usage with input 5, output 6, cache read 7, cache write 8 and total 26. The replacement cost values are 0.5, 0.6, 0.7, 0.8 and total 2.6.

## Reproduce

Run the check from `packages/agent` in the pinned Pi checkout after installing its locked dependencies.

```powershell
npm.cmd exec -- vitest run test/agent-loop.test.ts test/rust-port-traces.test.ts
```

The fixture test defaults to the sibling `rust-lightweight-agent` checkout. Set `PI_RUST_FIXTURE_DIR` to use another copy. Capture is opt-in through `PI_RUST_FIXTURE_CAPTURE=1`. Set `PI_RUST_FIXTURE_DIR` to a fresh directory for each independent capture, then compare SHA-256 hashes against `SHA256SUMS`. Both capture runs produced the same hashes for every fixture. The fixture check rejects missing, empty, and altered records, requires the pinned HEAD and checks tracked source under `packages/agent/src`, `packages/ai/src` and `packages/schema/src` for changes against HEAD.
