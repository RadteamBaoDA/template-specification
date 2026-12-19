# Rust agent sandbox and benchmark sample

> Historical proposal. Use the [current design](../docs/superpowers/specs/2026-12-19-agent-sample-design.md) and [implementation plan](../docs/superpowers/plans/2026-12-19-agent-sample.md) for all implementation decisions.

Proposed for local evaluation, 2026-12-19. This is an implementation note. SPEC-AGSBX-001 remains unchanged. All choices below beyond the request are author's calls.

## Intent and approaches

Exercise the same agent path from an interactive browser and a repeatable benchmark. Make startup, model output, tool activity, user decisions and failures observable. Use the existing Rust binary inside a fresh OpenSandbox sandbox. Keep new implementation and tests in sample-code. Leave reference checkouts and the removed mock UI untouched.

Use Node.js 24 LTS, Express 5, TypeScript, the OpenSandbox JavaScript SDK, SQLite and React/Vite. The application and E2E launcher use npm. The upstream Harness² CLI keeps its own Python environment for the deferred benchmark phase.

## Local boundary

Single operator, one backend worker, one active sandbox at a time (FR-SBX-03). Each independent send starts a new run and sandbox. Replies to pending questions stay in the current run. Reject a competing send with 409 until stop completes. History is a transcript, with no filesystem resume across runs. This demonstration substitutes Rust for OpenCode and omits enterprise identity, S3 snapshots, RAG integrations, distributed scheduling and HA. Only run trusted fixtures on a local development runtime. Shared or untrusted workloads require the isolation and external egress controls in SPEC-AGSBX-001 §6.5.

Bind management to loopback. Require a random operator secret (HttpOnly same-site session for browser, bearer for CLI), validate Host and Origin, disable cross-origin access. Expose only the scoped proxy on the sandbox network. Do not mount the Docker socket or host worktree into agent containers. Provide documented Linux Docker/OpenSandbox startup, readiness checks and teardown. Fail visibly if dependencies are unavailable. Never silently execute locally.

## Provider management

GET/POST /api/providers and PATCH/DELETE /api/providers/{id} manage name, OpenAI-compatible chat completions base URL, model and optional API key. Limit origins to an operator-configured allowlist, require HTTPS outside explicitly trusted local endpoints, reject credentials in URLs and redirects. Store keys encrypted with a backend-only master key outside SQLite. Return only key presence. Omitted key retains it, explicit clear removes it. Confirm deletion, reject edits/deletion during active use, preserve historical model labels.

The run pins a provider and model. Give Rust the internal proxy URL and a 256-bit temporary bearer only (AR-1, FR-LLM-02). Store its hash, scope to the live sandbox, expire at TTL and revoke on termination. Proxy only chat completions, enforce model, replace authorization, stream upstream chunks, strip unrelated headers and sanitize errors. Never persist credentials, raw transport frames or reasoning text. Record reported token usage, leaving missing counts unknown.

Changing a provider base URL requires an explicit replacement key or clear action. Never forward an existing key to a changed endpoint.

## Execution and UI

1. POST /api/agent/sessions with providerId and message reserves the slot atomically and returns a session ID immediately. Store ordered public events in SQLite with a session-local sequence. Begin streaming before provisioning.
2. Create a TTL-bound OpenSandbox instance using a Linux image based on rust-lightweight-agent/Dockerfile.sandbox. Override its help command. Start wss-serve with dedicated ephemeral TLS material and auth token, locked permissions and a writable isolated workspace. Connect via the SDK-resolved endpoint with certificate verification. Keep transport credentials separate from proxy credentials. Use delta mode and prompt. Bound startup time and run duration.
3. Map Rust message deltas, tool start/update/end, plans, subagents, usage and interaction requests to sanitized events. Reconcile message_end against accumulated text. On transport interruption use resumeToken and afterSeq, deduplicate and fail explicitly on a replay gap. POST matching interaction responses once, deny expired requests. Stop requests abort the agent and trigger cleanup even when provisioning.
4. GET /api/agent/sessions/{id}/events?after={seq} replays then tails SSE without gaps. Reconnect by sequence, deduplicate in the UI. Browser disconnect does not kill the run. On success, error, timeout or cancellation revoke access, delete sandbox and report cleanup outcome. Track failed deletions for retry and reconcile stale sessions on restart before admitting new work.

Keep the slot blocked after a failed deletion until OpenSandbox confirms absence or expiry. Show the retry state in the UI.

Browser layout

    History       | Provider / model selector          | Sandbox status
    New run       | User message                       | Elapsed time
    Past runs     | Streaming answer and tool cards    | Plan / usage
    Providers     | Permission / question controls     | Event timeline
                  | Composer                  Send/Stop |

Collapse side panels on mobile. Render untrusted content as text. Keep keyboard controls, visible focus, accessible status and scroll position when reading earlier output. Provider screen includes add, edit, clear key, delete and empty/error states.

## Measurement and evidence

- App E2E drives the same HTTP/SSE routes with Rust and OpenSandbox. Start with small original legal, office and coding fixtures with deterministic checks on answers and tool results. Keep expected results outside the sandbox. Record per-task runtime, first text latency, usage, tool outcomes, cancellation/errors and cleanup in JSON plus a readable summary. Label these smoke checks separately from official scores. Test doubles are explicit and excluded from live results.
- Official comparison uses the local google-research/harness2 checkout (6868817), isolated Linux environment and upstream credentials. Provide setup, check, dry-run, run, judge and report commands for lab, jb and wb. Require office/web/code subset for wb and review its license before download. Derive supported arguments from one manifest, keeping benchmark, executor, subset, k, mode and seed consistent. Preserve selected task IDs and upstream logs. Start with LAB antitrust-competition, one task, k=1, parallel. Allow sequential. Dry-run never invokes judge or report. Require explicit live invocation for chargeable calls. Report judge failures as unscored. Upstream OpenCode/Codex scores measure their own executor. A custom Harness² Rust substrate is outside this first sample.
- Verify provider CRUD and secret redaction, token isolation, event replay, tool approval, abort and cleanup failures with automated tests. Exercise browser send, reconnect, interaction and deletion. Report separately whether a real sandbox, provider and official judge completed. Missing dependencies or credentials must yield actionable diagnostics and no fabricated scores.

For unattended Rust runs, grant allow_once only to exact fixture-declared operations and arguments in the isolated workspace. Deny unexpected requests, cancel unanswered questions and report a blocked task. Never enable global bypass.

Also offer a Rust replay of one installed LAB task using its prompt and source documents through the app path. Keep rubrics private, collect deliverables before deletion and report task completion separately from grading. Do not claim Harness² recursion or official quality scores for replay.

## Implementation discretion

Choose component styling, test runner, SDK pins validated against the deployed server and internal module layout during implementation. Document exact launch commands, prerequisite versions and evidence in the sample README. No commits without owner approval.
