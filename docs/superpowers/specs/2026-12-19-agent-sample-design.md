# Local Rust agent application and E2E evaluation

| Field | Value |
|---|---|
| Document ID | SPEC-ASAMPLE-001 |
| Version | 0.7 |
| Date | 2026-12-19 |
| Audience | Application, runtime and evaluation engineers |
| Language | English (normative) |
| Status | Draft for owner review |
| Change note | v0.7 covers AS-01–08, terminal validation, safe interaction retry, cleanup evidence and dedicated sandbox networking. |
| Change note | v0.6 hardens the Docker Desktop/Linux sandbox firewall (INPUT chain, DNS rule, IPv6 refusal, teardown), adds the `AGENT_MGMT_PROBE_EXTRA` provisioning probe targets and sets `restart: "no"` on firewall-dependent services (D-6). |
| Change note | v0.5 clarifies that AR-2 also lets the operator-side e2e runner mount the Docker socket, and adds a sandbox egress firewall on the default bridge (deploy). |
| Change note | v0.4 moves wss-serve to container port 8080 (D-5) and clarifies that AR-2 covers agent sandboxes, not the OpenSandbox server. |
| Change note | v0.3 adopts Node.js and Express for the API, SSE and model proxy. The sample E2E launcher uses TypeScript. |
| Change note | v0.2 adds design alternatives, data ownership, wire examples and recovery rules. |
| Change note | v0.1 defines the local application, E2E gates and deferred benchmark boundary. |

## 0. Conventions

MUST, SHOULD and MAY follow RFC 2119. This sample implements a subset of SPEC-AGSBX-001. Its local decisions do not amend that document. All numerical defaults and decisions marked below are **(author's call)**. Paths are repository-relative.

## 1. Purpose and scope

A developer can configure a model, send a prompt, follow the Rust agent and answer its requests without accessing the container. The same API supports reproducible E2E checks. Deliver in order: design and plan, application and E2E, then a separately initiated benchmark. A green E2E result makes no claim about model quality.

| ID | Boundary |
|---|---|
| AR-1 | A provider key MUST never reach a sandbox, browser response, event, URL or log. |
| AR-2 | Failure to create a sandbox MUST NOT trigger host execution. No host workspace or Docker socket mounts in agent sandboxes; the OpenSandbox server and the operator-side e2e runner necessarily mount the Docker socket (`sample-code/deploy/docker-compose.yml`) **(author's call)**. |
| AR-3 | Tests MUST NOT launch benchmark setup, downloads, paid model calls or grading. |
| AR-4 | No production tenancy, HA, RAG, workspace restoration, learning loop or shared untrusted execution. Require SPEC-AGSBX-001 §6.5 isolation and egress before any such deployment. |

### Approaches

| Approach | Benefit | Cost |
|---|---|---|
| Node.js and Express with React | Shared TypeScript contracts, one npm toolchain and the OpenSandbox JavaScript SDK | Requires explicit stream cancellation and backpressure handling |
| Python backend with React | Shares evaluation tooling with Harness² | Adds a second application toolchain and separate browser types |
| Rust backend with React | Shares runtime types if coupled to agent internals | Adds build and integration work and ties the sample to a changing checkout |

D-1 selects Node.js and Express for the first local application. The implementation belongs entirely under `sample-code/`. The Rust repository supplies an executable through its public protocol. Neither its source nor its implementation plans are deliverables.

## 2. Architecture and state

```mermaid
sequenceDiagram
    participant UI as Browser
    participant BE as Node.js + Express
    participant OS as OpenSandbox
    participant A as Rust agent
    participant P as Scoped proxy
    participant L as Provider
    UI->>BE: POST session
    BE-->>UI: 202 id
    UI->>BE: GET events after cursor
    BE->>OS: create with TTL and run label
    OS->>A: boot isolated workspace
    BE->>A: verified WSS, delta mode, prompt
    A->>P: temporary bearer and model
    P->>L: upstream authorization
    L-->>P: streamed chunks
    P-->>A: streamed chunks
    loop Until terminal
        A-->>BE: ordered agent frames
        BE-->>UI: persisted SSE events
        opt Pending interaction
            UI->>BE: matching response
            BE->>A: interaction_response
        end
    end
    BE->>BE: revoke proxy access
    BE->>OS: delete and verify
    BE-->>UI: terminal result and cleanup
```

A single Node.js process with two Express applications owns SQLite, an authenticated loopback UI/API and a separate proxy listener reachable from the sandbox. The browser never connects to OpenSandbox or Rust. Each independent send creates a fresh sandbox. A reply to an interaction stays in its existing run. History preserves messages and model labels only as a transcript, with no implicit context on the next send.

### Runtime boundary

Use Node.js 24 LTS and Express 5 with TypeScript. The management app serves the React build after API routing. The proxy app exposes only the model endpoint. Bind them to separate HTTP servers in the same process. Use the OpenSandbox JavaScript SDK for lifecycle operations and `ws` for verified agent connections. Use `node:sqlite` for short local transactions. Never hold a transaction across network I/O.

Flush SSE headers immediately. When a write returns false, wait for drain or disconnect before reading another page. Detaching the browser releases only its subscription. On the proxy, abort the upstream fetch on downstream disconnect or revocation. Stream the response without compression middleware or whole-body buffering. After response headers have been sent, terminate a broken stream without appending an error document.

### Data ownership and crash recovery

| SQLite record | Identity and invariant |
|---|---|
| providers | UUID, name, base URL, model and encrypted key. Public projections exclude ciphertext. |
| sessions | UUID, historical provider ID and label, prompt, status, outcome, cleanup, created time, deadline and nullable sandbox ID. Preserve history after a provider is removed. |
| active_slot | Exactly one row while reserved, enforced by a fixed primary key. Release in the transaction that persists the terminal event. |
| events | Primary key (sessionId, seq). Allocate seq and write payload in one transaction. |
| pending interactions | Unique (sessionId, requestId). Atomically claim before sending. An uncertain send fails the run without retrying the decision. |

Keep bearer digests, live sockets, TLS material and Rust resume tokens in process memory. Restart invalidates all grants. Persist the session UUID as the intended sandbox label before issuing create. On restart mark interrupted sessions failed, reconcile the label and clean up before releasing the slot. An empty immediate lookup after an ambiguous create is inconclusive. Block new sends until authoritative absence or confirmed expiry. Show an actionable cleanup error if the server is unreachable.

## 3. Provider and security requirements

| ID | Contract |
|---|---|
| FR-PRV-01 | GET /api/providers lists id, name, baseUrl, model, hasKey. POST accepts name, baseUrl, model and optional apiKey, returns 201. PATCH /api/providers/{id} updates supplied fields. DELETE returns 204. Unknown IDs return 404. In-use edits/deletes return 409. |
| FR-PRV-02 | MUST trim nonempty names and models, match exact configured base URLs, reject userinfo, query, fragment and redirects. Require HTTPS except explicitly trusted local endpoints. Omitted key preserves it, null clears it. A changed baseUrl requires explicit replacement or clearing. Encrypt keys with a master key outside SQLite. Validation errors MUST omit input values. |
| FR-PRV-03 | Require a random operator credential for management. Exchange it at POST /api/login for an HttpOnly SameSite=Strict cookie or use CLI bearer auth. Validate Host and browser Origin. Prohibit cross-origin access. Keep the proxy listener separate from all management routes. |
| FR-PRV-04 | Proxy only POST /v1/chat/completions. Bind a random 256-bit bearer by digest to one active run, sandbox, model and expiry. Reject wrong model, revoked or expired access. Replace auth, forward streamed content without buffering, suppress upstream errors and sensitive headers. Revoke on stop, timeout, failure and completion. |

## 4. Session and event contracts

| ID | Contract |
|---|---|
| FR-RUN-01 | POST /api/agent/sessions accepts providerId and a nonblank message. Atomically pin provider and reserve the sole slot before returning 202 with id. A competing send returns 409. GET collection returns newest first. GET /{id} under this collection returns status, prompt, model label and cleanup state. |
| FR-RUN-02 | Create via OpenSandbox with a unique session label, 20-minute TTL, 90-second startup deadline and 15-minute total deadline. Override the sandbox image help command, start wss-serve on 8080 with ephemeral TLS, separate auth token, locked ask mode and isolated /workspace. Verify TLS against run-specific trust material. |
| FR-RUN-03 | Transition starting → running ↔ waiting → cleaning → completed, failed or cancelled. Any active state may enter cleaning. POST /{id}/stop is idempotent. Abort, revoke and clean up even if create returns late. Never repeat an ambiguous create. Retry failed deletion, show cleanup pending and hold the slot until confirmed absent or expired. On restart reconcile by label before admission. |
| FR-RUN-04 | POST /{id}/interactions accepts requestId, decision and optional text/selected. Validate against the pending kind and offered choices. Forward once. Reject duplicate, stale or foreign replies with 409. Deny or cancel unanswered requests at deadline. |
| FR-EVT-01 | GET /{id}/events?after=N MUST replay then tail SSE. Each frame has id equal to seq and JSON {seq,type,data}. Persist public events before delivery with unique (sessionId,seq), starting at 1. Use the higher of after and Last-Event-ID. A closed browser does not stop a run. End after terminal delivery. |
| FR-EVT-02 | Agent seq and browser seq are independent. Capture session_started privately. Send set_event_mode delta then prompt. Resume WSS with resumeToken and afterSeq as the first frame. Discard duplicates, fail on resume_gap or rejected resume. Never resend a prompt after ambiguous delivery. Prompt acknowledgement is not completion. |
| FR-EVT-03 | Emit run.status, message.delta, message.completed, tool.started, tool.updated, tool.finished, interaction.requested, interaction.resolved, plan.updated, subagent.updated, usage.updated and run.finished as applicable. Map assistant text by message and content index, replace with final snapshot. Correlate tools by toolCallId. Derive plan and subagent updates from supported tool payloads. Hide reasoning, internal tokens and raw frames. Missing usage stays unknown. |

### Wire examples and failure semantics

The following are separate HTTP bodies and one SSE event, in order. Paths for stop, interactions and events are relative to /api/agent/sessions. Management responses use 401 for missing authentication, 403 for failed origin checks, 404 for unknown resources, 409 for state conflicts and 422 for invalid fields.

```http
POST /api/agent/sessions
Content-Type: application/json

{"providerId":"4e7a70a9-c5f2-4b10-94a8-94130b30b223","message":"Create hello.txt"}

HTTP/1.1 202 Accepted
Content-Type: application/json

{"id":"9d8112d0-1600-4ecf-b5bb-72cb8db70c04"}
```

```text
id: 7
data: {"seq":7,"type":"interaction.requested","data":{"requestId":"p1","kind":"permission","decisions":["allow_once","deny"],"summary":"Write hello.txt"}}

```

```json
{"requestId":"p1","decision":"allow_once"}
```

| Public event | Required data |
|---|---|
| run.status | status and cleanup, optional sanitized errorCode |
| message.delta / message.completed | messageId, contentIndex and delta / authoritative text for that index |
| tool.started / tool.updated / tool.finished | toolCallId, name and sanitized summary, plus isError on finish |
| interaction.requested / interaction.resolved | requestId and kind, plus summary, decisions and optional choices on request |
| plan.updated / subagent.updated | stable id, status and summary derived from actual tool output |
| usage.updated | cumulative inputTokens and outputTokens, nullable when missing |
| run.finished | outcome, cleanup, elapsedMs and nullable errorCode |

Use 202 for accepted stop and interaction requests, 200 for repeated stop after termination. On a missing browser sequence, stop applying later events and reopen from the last contiguous cursor. Close after the single run.finished. A Rust replay gap terminates the run with agent_replay_gap. A provider error terminates with provider_failed. A deadline produces timeout. Each outcome still enters cleanup.

### Review corrections (AS-01 through AS-07)

- An agent_end requires a final assistant stop for success. Map length to failed/output_truncated, terminal toolUse to failed/unfinished_tool_turn, explicit exhausted budgets to failed/budget_exhausted and missing final answers to failed/missing_final_answer. A prior toolUse followed by stop is normal. Explicit Stop wins over terminal classification.
- A 409 agent_reconnecting proves no send occurred. Restore the reply controls for manual retry. Never replay an uncertain delivery. Cancel pending and claimed interactions in the terminal transaction and suppress stale controls during replay.
- A question submission requires at least one allowed choice or nonblank text when permitted. Reject duplicate or foreign IDs, multiple choices for single select and forbidden text.
- Update elapsed time while active. Coalesce identical progress snapshots. Display byte counts, duration, exit code and bounded test-count previews where available. Exclude file bodies and arbitrary stdout from tool events.
- The E2E launcher must check the complete scenario set, unique session and sandbox IDs, expected terminal outcomes, sufficient scripted calls, confirmed cleanup and zero remaining sandboxes. Any unmet condition fails the run.

## 5. Browser

| ID | Acceptance surface |
|---|---|
| UI-01 | Providers screen supports add, masked key replacement, explicit clear, edit, confirmed delete, empty, busy and error states. Disable sending without a provider. |
| UI-02 | Chat includes run history, model picker, composer, Send/Stop, streamed answer, expandable tool results, permission and question controls, plan, usage, elapsed time and sandbox timeline. Show cleanup separately from outcome. |
| UI-03 | Ignore repeated seq, reconnect from last applied seq, rebuild history on reload. Preserve manual scroll. Render untrusted text literally. Support keyboard focus, accessible status announcements and collapsible panels on narrow screens. |

### Screen flow

```text
History          | Model picker                    | Sandbox status
New run         | Prompt and streaming answer     | Timeline and elapsed time
Previous runs   | Tool details and pending reply  | Plan and token counts
Providers       | Composer              Send/Stop | Cleanup result
```

An empty provider list links to the provider form. After saving, return to the composer with the new provider selected. During a run, lock the picker and focus any pending response. Selecting history only attaches to the transcript. On narrow screens expose history and timeline through named toggles.

## 6. Evaluation boundary

| ID | Contract |
|---|---|
| FR-E2E-01 | Default automated tests use deterministic fixtures. Provide an explicit live-infrastructure E2E using real OpenSandbox and Rust with a local scripted OpenAI-compatible provider. Exercise browser CRUD, permission, tool, streamed reply, reconnect, cancellation and deletion. Report test doubles and unavailable services explicitly. |
| FR-E2E-02 | Future app benchmark uses the same session API for legal, office and code fixtures. Record task ID, runtime, first text latency, usage, tool results, errors and cleanup. Only approve exact fixture-authorized operations once. Block unexpected questions. Keep expected answers private. |
| FR-E2E-03 | Future LAB replay exposes only task prompt and documents, collects declared deliverables before cleanup and excludes criteria. Record separately from official grading. |
| FR-E2E-04 | Future official runner supports lab, jb and wb, requiring wb subset office, web or code. Preserve executor, subset, k, mode and seed across run, judge and report. Default preview targets one LAB antitrust-competition task, k=1, parallel. Allow sequential. Never judge preview or score failed judges. |

## 7. Reuse map and nonfunctional constraints

| Source | Treatment | Impact |
|---|---|---|
| SPEC-AGSBX-001 FR-SBX-03, FR-LLM-02, FR-EVT-01/05 | REUSE | One slot, scoped bearer and ordered replay |
| SPEC-AGSBX-001 bridge, persistence and runtime | CHANGE | Direct verified WSS, SQLite replay including deltas and Rust replacing OpenCode |
| rust-lightweight-agent | REUSE | Existing binary, Dockerfile and RPC contract |
| sample-code | NEW | Provider UI, proxy, lifecycle, browser and tests |

NFR-01. Replay MUST read bounded pages of 200 events and send a heartbeat at least every 15 seconds while idle. Never queue unbounded data per browser.

NFR-02. Record run ID, stage, elapsed time and sanitized failure code. Exclude credentials, raw model payloads and private WSS metadata from logs. Test fixtures MUST use disposable storage.

## 8. Delivery and acceptance

Deliver provider security, runtime, UI and E2E in that dependency order. Benchmark execution is deferred.

| ID | Given | When | Then |
|---|---|---|---|
| AC-01 | A saved key | Model changes then URL changes without a key decision | Model persists, URL change fails, key remains private |
| AC-02 | An active run | A second send or in-use delete arrives | Both return 409 and only one sandbox exists |
| AC-03 | A partial answer | Browser reconnects over a repeated event | Text appears once and matches final snapshot |
| AC-04 | A tool permission | Operator approves twice | One response reaches Rust and stale reply returns 409 |
| AC-05 | A slow create | Stop precedes sandbox readiness | No prompt starts, late sandbox is deleted and token fails |
| AC-06 | Delete failed | Backend restarts | Slot remains busy until reconciliation confirms absence |
| AC-07 | Real sandbox and scripted provider | Browser completes tool round trip | Tool result, text, usage and verified cleanup appear without paid calls |
| AC-08 | Missing Docker or OpenSandbox | Live E2E starts | Explicit preflight failure, no fallback and no benchmark |

## 9. Risks, decisions and open points

D-1 **(owner decision)**. The backend uses Node.js and Express. **(author's call)** Use TypeScript, Node.js 24 LTS, Express 5, SQLite, React and Vite. The app and its E2E launcher use npm. The upstream Harness² CLI retains its separate Python environment for later evaluation.

D-2 **(author's call)**. Restrict the local sample to trusted fixtures. Container isolation, endpoint reachability and Windows Docker networking require live validation.

D-3 **(author's call)**. Target one Linux Docker host. Supply a sample server configuration and launch instructions for an operator-installed OpenSandbox server. The backend runs on the host and connects directly to the SDK-resolved WSS address. Use a per-run CA and a certificate with a matching DNS or IP subject alternative name. Restrict the proxy listener to the sandbox bridge and expose management only on loopback. Verify traffic in both directions using a disposable probe before AC-07. Windows Docker Desktop is an optional compatibility check.

D-4 **(author's call)**. The proxy authenticates possession of the short-lived bearer and verifies the associated live session, sandbox ID, expiry and model in backend state. The sandbox ID is server-owned metadata. No client-supplied ID can select a binding. The token alone cannot prove the identity of a network peer. Trusted local fixtures are the limit of this design.

D-5 **(author's call)**. `wss-serve` listens on container port 8080 (was 8443). OpenSandbox 1.3.1 Docker bridge mode maps only 8080 (plus execd 44772) as raw host ports; other ports are returned as an HTTP `/proxy/N` path, unusable for raw TLS [ref: OpenSandbox release-1.3.1 server/opensandbox_server/services/docker/networking.py `_resolve_host_mapped_endpoint`, services/docker/docker_service.py:835].

D-6 **(author's call)**. Compose reserves agent-sample-sandbox on br-agent-sample (172.28.249.0/24). Restrict host access to the bridge proxy at 172.28.249.1:8788 and established replies. Drop new forwarded traffic and IPv6 on that interface. Apply IPv4 changes atomically. Preserve other bridges. Management remains on loopback. Probe AGENT_MGMT_PROBE_EXTRA routes during provisioning. Require firewall setup before the server starts and manual restart after Docker restarts. Remove rules only after sandbox teardown. Docker embedded DNS is outside the HTTP proxy contract.

Q-1. Server and SDK 1.3.1 verified on Docker Desktop. Native Linux remains **(unverified)**. An empty label lookup plus elapsed TTL cannot prove absence after ambiguous create. Persist a recovered ID before verified deletion. Keep admission blocked without authoritative confirmation. See sample-code/README.md §8 for offline operator reconciliation.

Q-2. Confirm dataset licensing, model budget and judge credentials during the later benchmark phase. Upstream OpenCode/Codex scores cannot establish Rust quality.

## 10. Left to the builder

Choose internal component boundaries, test runner and compatible dependency patches. Record lockfiles, startup, cleanup and evidence in sample-code/README.md. Keep reference checkouts unchanged.

## 11. Reference map

- [OpenSandbox JavaScript SDK 1.3.1](https://www.npmjs.com/package/@alibaba-group/opensandbox/v/1.3.1) [ref: published README, Sandbox.create, getEndpoint, kill and close]. Tested against OpenSandbox server release-1.3.1.

- SPEC-AGSBX-001 [ref: specification/agentic-sandbox/2026-12-07-agentic-sandbox-design.en.md §§6,9,10].
- Local Rust checkout at 266ef36 [ref: rust-lightweight-agent/src/wss_stream.rs, src/agent/types.rs, Dockerfile.sandbox]. Rebuild the image on wire changes.
- Harness² 6868817518876de8fd170c6a8354daca273b6191 [ref: harness2/benchmarks/lab.py, harness2/cli/_common.py, docs/BENCHMARKS.md] relative to the upstream checkout.
