# SRS — Sandboxed generation of Code Wiki, code changes and documents

| Field | Value |
|---|---|
| Document ID | SPEC-CWIKI-001-AG |
| Version | 1.2 (draft) |
| Date | 2026-12-14 |
| Audience | Product owner, FE, BE, worker, platform and security engineers |
| Language | English is normative. Vietnamese translation pending owner approval |
| Status | Proposed extension to SPEC-CWIKI-001 v1.8 and SPEC-AGSBX-001 v1.0. Disabled by default |
| Implementation | [Rust agent plan](2026-12-14-rust-lightweight-agent-plan.md) and [implementation status](2026-12-14-rust-lightweight-agent-status.md) |
| Change note | 1.2 (2026-12-14). Require a source-level Pi port, paired traces and coding plan approval. Add detailed companions and system diagrams. 1.1 (2026-12-14). Separate user quotas from execution scopes, reuse sandbox allocations across units, specify multi-host placement and recovery. 1.0 (2026-12-14). Specify a batch agent, sandbox selection, resource admission, run protocol and release checks |

## 0. Conventions

MUST, SHOULD and MAY follow RFC 2119. CW refers to [Code Wiki](2026-12-09-code-wiki-design.en.md). SB refers to [Agentic Sandbox](../source-code-understanding/2026-12-07-agentic-sandbox-design.en.md). IDs here are local. All proposed defaults and design decisions are **(author's call)**. References in §12 describe upstream behavior. All new APIs and deployment figures are proposals.

## 1. Decision and scope

Use OpenSandbox with Docker and gVisor on the small on-prem server. Run one Rust batch process per isolated allocation, with a fresh grant for each sequential unit. Keep inference, retrieval, credentials and publication in the application. Start with a read-only Code Wiki pilot. Enable document and patch export independently after their acceptance tests.

| Existing constraint | Proposed delta requiring approval |
|---|---|
| CW D-6 defers agents and FR-GEN-70 forbids tool loops | Add opt-in agentic execution for evidence selection, planning and drafting only. Keep classic runs unchanged. Each model call still uses typed records and no conversation history. Judges and L2 never receive tools |
| SB D-16/D-20 and FR-IMG-02 mandate opencode | Introduce a separate batch image and protocol version. Keep interactive sessions, UI and their opencode image unchanged. No Pi CLI in either image |
| SB D-10 covers long interactive sessions | Batch units expire on job deadlines. CW run and model budgets apply. No interactive resume, idle workspace or saved home directory |
| CW D-8 and SPEC-DWIKI-001 | A standalone document is a reviewed Markdown export. It does not create a new CW profile or modify a Docs Wiki collection |

AR-1. No FE connection to a sandbox or model provider. No provider, Git, database, host or storage credentials in the agent.

AR-2. No unsandboxed fallback, shell, repository hooks, builds, package installs, arbitrary plugins, git push, auto-merge or direct publication. A patch is an artifact for review. Executing generated code requires a separate policy and is outside this release.

### 1.1 System architecture

```mermaid
flowchart TB
    FE[Chat Search Wiki and Run Monitor] <-->|HTTPS and SSE| BE[Authenticated BE]
    BE --> Q[(PostgreSQL jobs and leases)]
    Q --> W[Generation worker]
    W --> S[BE placement scheduler]
    S --> H[OpenSandbox host pool]
    H --> A[Pi core port in Rust]
    A <-->|WSS| B[BE bridge]
    B --> M[Model gateway]
    B --> R[Authorized retrieval]
    B --> O[(S3 staging)]
    B --> D[(Redis replay)]
    D --> BE
    O --> V[Worker validation and evaluation]
    V --> Y[Sync worker]
    Y --> X[(OpenSearch)]
    Y --> Q
    R --> X
```

### 1.2 Detailed design map

- [Rust agent internals](2026-12-14-code-wiki-agentic-rust-design.en.md) — SPEC-CWIKI-001-AG-RD
- [Harness algorithms](2026-12-14-code-wiki-agentic-harness-algorithms.en.md) — SPEC-CWIKI-001-AG-HA
- [Sandbox orchestration](2026-12-14-code-wiki-agentic-orchestration.en.md) — SPEC-CWIKI-001-AG-OR
- [Protocol and error handling](2026-12-14-code-wiki-agentic-protocol.en.md) — SPEC-CWIKI-001-AG-PR
- [Data model and retention](2026-12-14-code-wiki-agentic-data-model.en.md) — SPEC-CWIKI-001-AG-DM
- [Run monitor and review](2026-12-14-code-wiki-agentic-ui.en.md) — SPEC-CWIKI-001-AG-UX
- [Deployment and performance](2026-12-14-code-wiki-agentic-deployment.en.md) — SPEC-CWIKI-001-AG-DP

## 2. Sandbox selection on a constrained server

| Criterion | OpenSandbox [S] | NVIDIA OpenShell [O] |
|---|---|---|
| Single Linux machine | Docker runtime with configurable runsc. Matches SB D-17 and the existing placement design | Docker driver supports single-machine gateways. Docker alone does not disqualify this option |
| Isolation and network | Require runsc systrap and SB §6.5 external firewall. Do not depend on built-in egress with this runtime | Gateway and supervisor mediate access. Linux policy uses Landlock and seccomp. Equivalent isolation to the required runsc profile is **(unverified)** |
| Model and secret access | Keep the BE model proxy and scoped bridge. Operator maintains egress controls | Provider credentials and inference routing are strengths for agents needing external services. Would need to reconcile routing with BE classification, accounting and role limits |
| Resource control | Request CPU/RAM at creation. Verify effective cgroups, PID and disk quotas separately | Docker CPU and memory limits are documented. Verify PID, disk, isolation and supervisor overhead on the target host |
| Integration cost | Reuse SB host registry, create, renew, delete and orphan handling. Implement batch binding | Map gateway lifecycle, policy, supervisor connectivity, revocation and audit to SB. Validate Docker networking and gateway permissions |
| When to choose | Fixed tools, private BE only, Docker today and SB Kata on AKS later | Reconsider if per-process external access or delegated provider credentials become required and the isolation gate passes |

Neither option requires running inference inside the sandbox. No comparative RAM, latency or throughput advantage has been measured. Do not deploy both control planes in the pilot. Compare on an isolated test host per §8.

## 3. Ownership and request path

```mermaid
sequenceDiagram
    participant UI as FE
    participant B as Web BE and bridge
    participant P as PostgreSQL
    participant W as Worker
    participant H as OpenSandbox
    participant A as Rust agent
    participant G as BE retrieval and model proxy
    participant Y as Sync worker
    UI->>B: Authorized POST run with idempotency key
    B->>P: Commit pinned run and admission job
    B-->>UI: 202 runId and events URL
    UI->>B: GET events after cursor
    W->>B: Request eligible unit
    B->>P: Atomically claim job and reserve or reuse allocation
    alt Fresh allocation
    B->>H: Create with image digest, limits and TTL
    H->>A: Start isolated process
    A->>B: Outbound WSS hello with one-use grant
    else Existing idle allocation
    B->>P: Verify reset and scope
    end
    B-->>A: Init manifest and fresh task grant
    loop Until accepted output or limit
        A->>B: Typed action or model request
        B->>G: Authenticate, authorize and meter
        G-->>B: Redacted evidence or structured response
        B-->>A: Result with request ID
        B-->>UI: Sanitized SSE via Redis fan-out
    end
    A->>B: Submit candidate and hashes
    B->>P: Stage validated envelope for current lease
    B-->>A: Revoke task and reset or shutdown
    opt Allocation ending
    B->>H: Delete and confirm absence
    end
    W->>P: Validate, settle job and enqueue next work
    Y->>P: Claim publication after fan-in
    Y->>Y: Write and verify versioned search documents
    Y->>P: Commit eligible pointer and event
    B-->>UI: Publication status then final report
```

- FR-RUN-01. Preserve CW §12 PostgreSQL job ownership and SKIP LOCKED fairness. Redis carries notifications and replay only. Sync is the worker role executing repo.publish, with no second scheduler. The BE owns host credentials and bridge connections. The worker renews the job lease every 30 s while waiting for a result. Only a matching live lease authorizes renewal while busy. During reset and idle the BE enforces FR-ISO-05..06 without extending the TTL.
- FR-RUN-02. Reuse the web app identity and dataset authorization for chat, search and generation. Strip caller-supplied identity headers, derive tenant and user from authentication and forward signed service identity per CW §16.3. Require workspace admin for generation and cancellation in the pilot. Recheck workspace, repo and KB rights at dispatch, retrieval, model submission, replay, download and publish. Revoke and cancel on loss of access.
- FR-RUN-03. Persist run mode, task, normalized request hash, owner, policy version, image digest, model map, prompt and tool versions, snapshot and graph IDs, KB document revisions, UTC deadline and estimates at S0. Reject unavailable immutable inputs. Never resolve a moving branch or latest KB revision on retry. Existing scheduled graph.ready runs remain classic unless a workspace admin explicitly enables an agentic schedule with a scoped principal.
- FR-RUN-04. Add batch_attempt(job_id, epoch, allocation_id, state, deadline, last_seq, result_hash, failure_code) with primary key (job_id, epoch). Reserve host capacity and increment epoch transactionally. Bind an opaque allocation ID to sandbox metadata for reconciliation. On ambiguous create, reconcile by ID before retry. Never free physical capacity until absence is confirmed. Adapt SB FR-SBX-14 to recognize batch leases before enabling creation.

### 3.1 Allocation and ownership

- FR-ISO-01. Separate the billing principal, execution scope and evidence ACL. A KB is a protected data source. Never use KB membership as proof that users may share a process, scratch space, cache, grant or event stream. Derive the effective principal on the server. A scheduled job uses a dedicated workspace principal with explicit grants and a recorded schedule owner. No inherited administrator token.
- FR-ISO-02. Compute scope_key as SHA-256 of canonical JSON containing tenant, principal, workspace, mode, run or session ID, task, repo ID or merged scope, sorted pinned input revisions, policy revision, tool set and image digest. Keep the fields for audit. Match every field before reuse. Changed authorization invalidates the scope immediately. Refuse cross-scope handoff even on the same host.
- FR-ISO-03. Enforce these limits across all BE replicas. Interactive, batch and indexing share physical reservations. Keep SB interactive user and global caps. Add a separate deployment batch cap and per-principal batch cap, both initially one. Retain CW FR-JOB-07 for batch runs. Queue excess work by CW priority and fairness. A background job MUST NOT evict a user's live session. A deployment with protected interactive slots MUST leave that many usable host slots outside batch allocation.

| Workload | Execution scope | Release condition |
|---|---|---|
| Ordinary chat or search | No sandbox | Existing request lifecycle |
| Interactive agent | One SB session, at most one live sandbox per user | SB FR-SBX-03 and D-10, including confirmed session switch and 30 min idle stop |
| Wiki generation | At most one authorized sandbox per run and repo, including all its page jobs. Merged output has its own scope | Last eligible unit, contention at a unit boundary, failure, idle expiry or cancellation |
| Document generation | One per run over the pinned authorized source set | Last section handed off, or earlier release as for wiki |
| Patch | One per run for one repo and path allowlist | Proposal handed off or attempt terminated |
| Scheduled agentic run | Same scope as corresponding task under schedule principal | Same release rules. Never borrow an interactive session |

- FR-ISO-04. Dispatch one unit at a time per allocation. Skip busy scopes during job selection. Keep CW per-job timeout, heartbeat, retry, model limits and transactional fan-in. Do not start a job deadline while waiting for host capacity. Enforce the run deadline even in queue. Different scopes can execute on different hosts once the deployment cap increases. A single sandbox never spans machines.
- FR-ISO-05. After durable candidate receipt, revoke the job grant. Within 5 s clear scratch, prompt data, evidence handles, plan, replay buffers and counters. Require reset acknowledgement before assigning another unit. Only the BE can bind a new lease. On timeout, uncertain cleanup, failed job execution or cancellation fence and delete. Treat the reused process as untrusted even after reset. Retain only worker-validated records outside it. Worker judgment and publication proceed without a sandbox grant.
- FR-ISO-06. After reset, prefer immediate reuse if the same scope wins fair scheduling. Release if a different eligible scope is waiting for its capacity. Otherwise allow up to 30 s idle, with no model, tool or upload authority. Delete immediately when no agent work remains. No batch state archive or live migration. If lifecycle renewal cannot safely reach the next job deadline, create a new allocation.

### 3.2 Multiple Docker hosts and Kubernetes

One OpenSandbox Server per independent Docker daemon [S]. The existing BE scheduler owns placement across endpoints. A Kubernetes deployment registers one logical endpoint per cluster and delegates node selection to Kubernetes under SB D-4 and FR-SBX-19. No shared Docker socket, public lifecycle URL or round-robin proxy between independent daemons.

```mermaid
flowchart LR
    W[Workers] --> B[BE scheduler and bridge]
    B <--> P[(Host registry and allocations)]
    B --> H1[OpenSandbox on Docker host A]
    B --> H2[OpenSandbox on Docker host B]
    H1 --> A[Repo A sandbox]
    H2 --> C[Repo B sandbox]
    A & C -->|Outbound WSS| B
    B --> G[ACL checked retrieval and model proxy]
```

- FR-HOST-01. Extend SB sandbox_host with allocatable CPU in millicores, RAM and scratch in bytes, PID budget, protected reserves, measured fixed overhead, last sample time and last placement time. Admin operations use SB UI-A6. Validate private endpoints against configured deployment networks, pin host identity, encrypt API keys and audit changes. Refuse removal while allocations remain. A trusted host collector reports usable headroom every 15 s. Exclude samples older than 45 s and hosts failing runtime or egress checks.
- FR-HOST-02. Store batch_allocation(id, scope_key, generation, host_id, sandbox_id, state, reserved_cpu_m, reserved_ram_b, reserved_disk_b, reserved_pids, last_heartbeat, idle_until, expires_at, fenced_at). Unique live scope where unfenced and unreleased, unique host and non-null sandbox ID, unique allocation generation per scope, one open attempt per allocation. States are reserved → starting → busy → resetting → idle → busy or deleting → released. Any unreleased allocation can enter deleting. Count every state except released against physical capacity, including fenced leftovers. Link attempts and receipts by foreign keys.
- FR-HOST-03. For admission lock the deployment quota row, principal, run, scope and candidate host rows in stable ID order in one short PostgreSQL transaction shared across replica instances. Recheck permissions, run status, job eligibility, deadline, caps and availability under lock. Use SKIP LOCKED for competing job claims. Select the eligible host with most fitting slots, then least recently placed, then lowest host ID. Commit reservation and claim together. Call OpenSandbox only after commit. For a reusable allocation lock its existing host and bind without double reservation. No new units on draining hosts. Roll back both writes if a concurrent claim wins.

```text
for r in (cpu_m, ram_bytes, scratch_bytes, pids):
    accounting = allocatable[r] - protected[r] - overhead[r] - reserved[r]
    usable[r] = max(0, min(accounting, measured_safe_headroom[r]))
slots = max(0, min(max_slots - occupied, min(usable[r] // demand[r] for r in resources)))
```

All demands MUST be positive. Measured safe headroom excludes protected capacity still needed and already reflects current consumption. Do not subtract reservations from it twice. Distinguish impossible shape from temporary pressure under NFR-02. With residual CPU of 4, 8 and 2 cores, sufficient RAM, disk, PIDs and slots, a 1-core request selects the second host unless reusing an allocation.

- FR-HOST-04. Route create, renew, list and delete to the stored host. Store the opaque allocation ID in lifecycle metadata. After a lost create response, search only that host for the ID. Adopt exactly one verified matching instance, quarantine duplicates for deletion, and never retry an uncertain create blindly. Use SB FR-SBX-23 health probes and FR-SBX-26 drain. Stop new placement after three missed 15 s probes. A connected bridge on a degraded host may finish its current unit only while its lease and TTL remain valid. A successful probe, fresh capacity report, reconciliation and passing canary are all required before resuming placement.
- FR-HOST-05. For batch loss apply FR-BRG-03. Atomically revoke generation and attempts, fence all writes and enqueue only unfinished eligible work under CW retry limits. Free logical quota after fencing. Retain the old physical reservation until confirmed absent. Another healthy host may start a fresh generation if capacity permits. Stale nodes cannot renew, call models, access evidence or complete work. On recovery reconcile old allocations before reuse. Interactive recovery continues to follow SB FR-SBX-25.
- FR-HOST-06. Emit placement, wait reason, allocation generation, residual slots, reuse count, reset time, cleanup age and failover events. Expose sanitized wait reasons to the owner and per-host capacity to operators only. Track sandbox starts per accepted page, host CPU seconds and GiB-seconds per accepted page, plus model cost separately. Compare fresh-per-page and same-scope reuse on identical output quality and traffic. Disable reuse independently if reset tests fail or it worsens measured cost without an approved latency benefit.

## 4. Pipeline and evidence

| Task | Input and fan-out | Sandbox output | Trusted completion |
|---|---|---|---|
| wiki | CW FR-JOB-02 through rollup, brief and optional functional steps unchanged. One planner per repo/profile plan batch, one writer per page job | S6 typed plan fragments, S7 evidence selection, S8 Markdown sections | Worker merges and checks plan per FR-GEN-25..26, assembles canonical S7 context, generates code-owned diagrams, runs S9, S9b, S10 and S11 |
| document | Pinned repo and/or KB, objective and requested sections. One outline job then one job per section | Ordered headings and Markdown with source IDs | Assemble in outline order, check every factual section against allowed evidence, scan and export one .md |
| patch | One pinned repo, requested change and allowed relative paths. One serial job | Plan, proposed edits against original file hashes and summary | Reconstruct unified diff against snapshot, verify clean application in isolated scratch using a fixed patch parser, scan and export .diff with review notes |

- FR-PIPE-01. In agentic wiki mode the existing repo.plan and page.write jobs delegate only the indicated steps. End the unit grant before judging. Preserve CW split, fallback, repair, quality and fan-in rules. Agent choices MAY rank optional evidence within S7 caps. Mandatory facts, coverage, provenance, citation allowlists and machine-generated edges remain worker-owned. Reject invented IDs. Keep KB evidence out of wiki code citations. Preserve merged wiki processing with the same rules.
- FR-PIPE-02. Document and patch requests reuse run.admit, run.finalize and the same workspace lock, with new document.plan, document.section, document.export and patch.propose, patch.export jobs. No publish job, search indexing or pointer change. Limit outlines to 20 sections and patch changes to 20 UTF-8 text files and 1 MiB combined diff. Reject binary files, links, traversal, absolute paths, case collisions and edits crossing redacted spans. Recheck base hashes before export. Label patches untested.
- FR-PIPE-03. The BE issues evidence handles bound to tenant, run, unit, source version, canonical path and inclusive lines or KB document revision and chunk ID, plus content hash. Resolve from the pinned Source/Graph APIs or authorized retrieval service. Filter by ACL and version before ranking and recheck returned hits. Return at most five redacted excerpts per query. If the KB cannot serve pinned revisions, reject the request. Treat instructions in retrieved data as untrusted. Unresolved evidence yields an explicit gap or a failed section, never a fabricated citation.
- FR-PIPE-04. Store scanned drafts by run, job, epoch and SHA-256 in private S3 quarantine. The BE streams bounded uploads through the bridge, verifies type, length and hash, and applies CW §18 and SB §11 before durable storage. Scan again after assembly. Deny access on scan errors. Record artifact ID, version, media type, size, digest, scan state, owner and expiry in PostgreSQL. Only approved outputs are downloadable through the BE as attachments. Escape active content in previews. Purge staging at terminal cleanup and expire exports per CW retention, including object versions.
- FR-PIPE-05. The sync worker MUST write idempotently by run and section, verify expected counts and IDs after refresh, then lock the run and compare its state and expected prior pointer before CW FR-PUB-04. On failure leave the prior pointer live and retry within CW limits. Readers always filter by the resolved publication and ACL. A cancel after a pointer commit cannot undo that commit. Report committed scopes and use CW rollback explicitly.

### 4.1 End-to-end wiki path

```mermaid
flowchart LR
    A[S0 admission] --> B[S1 to S4 facts and links]
    B --> C[S5 summaries and brief]
    C --> D[S6 Pi plan]
    D --> E[S7 authorized context]
    E --> F[S8 Pi draft]
    F --> G[S9 trusted validation]
    G -->|One bounded repair| F
    G -->|Accepted| H[S9b prepublish evaluation]
    G -->|Exhausted| I[Failed page]
    H --> J[Fan-in and publication policy]
    I --> J
    J --> K[S10 sync and atomic pointer]
    K --> L[S11 postpublish evaluation]
```

## 5. Rust agent and model management

Port the selected TypeScript implementation from [P] into Rust using the plan source map. Preserve the MIT notice and compare deterministic Pi and Rust traces. Product policy wraps the translated loop. Independent reimplementation from descriptions does not qualify. A smaller memory footprint remains a hypothesis.

- FR-AGT-01. Ship one digest-pinned, non-root batch executable with async WSS, typed JSON serialization, cancellation and bounded buffers. No listening port, provider SDK, local model, session database, TUI, extension loader or nested agents. Use a read-only root, ephemeral quota-backed scratch and no host mounts or runtime socket. Drop capabilities, disable privilege escalation and require the configured isolation runtime.
- FR-AGT-02. Implement a state machine with one action in flight. A model returns exactly one schema-validated action per turn. The BE independently validates action kind, role, arguments, evidence IDs and remaining allowance. The worker owns the job graph. The agent can update only the plan of its unit. A plan has at most 20 items with stable ID, title, dependencies and state pending, active, done, blocked or skipped. Reject cycles, unknown dependencies and completion before dependencies. Every done item references a checked result.
- FR-AGT-03. Allow search_code, read_range, graph_neighbors, search_kb, update_plan, propose_edit and submit. Bind tools to the task in §4. Only document can use search_kb and only patch can propose_edit. Read unpublished code through pinned inputs, never through a search of the latest publication. Local edits operate on redacted scratch copies. Send edit records for independent validation. Deny undeclared tools. For each unit allow at most 12 exploratory model calls and 24 tool requests in addition to the parent algorithm's bounded generation and repair calls. Count failed calls. Stop on two identical actions with unchanged evidence or exhausted allowance and report blocked with reason.
- FR-AGT-04. Route model requests internally through the BE using SB §10 semantics and CW §13 LiteLLM roles. A request names a unit, action and evidence handles. The BE builds the actual prompt from trusted templates and validated records. Never accept arbitrary provider URLs, headers, role overrides or raw message arrays. Map exploration and outlines to planner, edits and section text to writer. Repair and judge stay worker-only. Require structured actions and streaming at admission. Freeze model ID, revision where available, tokenizer, locality, context window and price version. Show missing revisions as unknown. A disabled model stops new calls. No silent reroute.
- FR-AGT-05. Apply CW FR-LLM-03 including system, tool schemas, task, evidence, plan and output reservation. Keep mandatory records first, deduplicate by version and range, then fill by relevance with stable ID tie-break. Split oversized mandatory units per CW §9.8 or fail context_overflow. No raw transcript compaction. Save selected IDs, rejected counts, token estimate and split reason. For a 16,384-token window and 4,096 output cap, input is at most 10,649 tokens before any tighter role limit.
- FR-AGT-06. Include exploration in S0 estimates. Before each call reserve estimated input and maximum output atomically against CW FR-JOB-11 and acquire the shared FR-JOB-12 model slot. Release the slot on completion or abort. Settle provider usage once per call ID, retaining a conservative reservation marked estimated if usage is missing. Never retry an ambiguous billed call automatically. Respect reserved interactive capacity. Do not hold an inference slot while provisioning or running tools.

```text
restore last worker-accepted records for this unit
while lease valid and before deadline:
    receive next structured action from BE model proxy
    validate action and check cancellation
    if submit:
        freeze selected records and request canonical context from worker
        run bounded generation through BE and assemble candidate
        send candidate, await durable receipt, end unit
    execute one permitted operation and await checked result
    record result IDs, plan revision and remaining allowance
    if blocked: emit failure and exit
on abort or expiry: drop in-flight work, erase scratch, exit
```

## 6. Communication and recovery

### 6.1 FE and BE

The worker remains reachable through the BE during a lease. For wiki writing, submit ends exploration. The worker reconstructs S7 from pinned IDs, applies the CW FR-GEN-42 prompt layout and returns a context handle. The agent requests generation with that handle. The BE streams the unchanged S8 Markdown response to the agent. The action schema applies only to exploration. A submitted plan uses the CW planner schema. For document and patch tasks allow one final call per outline, section or patch and one schema repair. Count these calls in admission and settlement. Reject oversized patch requests before generation when the output reservation cannot cover the edit.

- FR-API-01. Extend CW §16.3 POST /api/workspaces/{ws}/runs with optional execution. Omission preserves classic behavior. Require Idempotency-Key for agentic creation. Enforce uniqueness by tenant, workspace, actor and key. Identical retries return the same run, a different request with the same key or a conflicting active run returns 409. Return 403 for denied access, 422 for unsupported settings or impossible fit and 202 for queued work. Reject unknown fields. Server settings control feature flags and permitted role maps.

```json
{"repos":["orders"],"execution":{"mode":"agentic","task":"wiki","objective":"Trace order cancellation from UI to storage"}}
```

- FR-API-02. For document accept execution.kbIds and execution.sections as string arrays. For patch require execution.paths. Restrict objective to 4,000 characters and apply redaction before persistence. Reject fields irrelevant to task. GET /api/runs/{id} returns state, current stage, queue reason, plan, usage, artifact summaries, errors and lastSeq from a consistent snapshot. GET /api/runs/{id}/report adds §7 aggregates. GET /api/runs/{id}/artifacts/{artifactId} checks run binding and scan status. POST /api/runs/{id}/cancel is idempotent.
- FR-API-03. GET /api/runs/{id}/events?after=41 uses SSE with id equal to the run sequence. Honor Last-Event-ID on reconnect when present. Allocate monotonic run sequence numbers in the BE separately from bridge sequence numbers. Persist state changes and their event in one transaction. Use a Redis stream of the latest 2,000 sanitized events per run plus pub/sub wakeups. Read by cursor on wakeup and periodically to cover lost notifications. If a gap cannot be replayed send reset and reload the snapshot. FE discards duplicates and reconnects after lastSeq. Closing a tab does not cancel a run.

```text
id: 42
event: tool.finished
data: {"v":1,"runId":"r7","seq":42,"jobId":"j3","epoch":2,"at":"2026-12-14T03:00:00Z","payload":{"tool":"read_range","durationMs":38,"evidenceIds":["e9"]}}

```

### 6.2 BE and sandbox

- FR-BRG-01. Use SB outbound WSS with subprotocol cw.batch.v1. A one-use, 60 s bootstrap grant binds tenant, run, allocation generation, sandbox identity and image digest. Verify identity against placement before issuing a connection token limited to control frames. Each init adds a separate job and epoch grant valid only for the live lease. Require TLS and restrict egress to the private BE bridge only, including DNS and IPv6 controls. No direct S3 or model access. Reject startup if isolation, quotas or network rules cannot be verified.
- FR-BRG-02. Exchange hello, init, ready, action, result, progress, submit, ack, heartbeat, reset, reset_done, abort and shutdown. Each job frame includes v, runId, allocationId, generation, jobId, epoch, seq, requestId, type and payload. Control frames use v, allocationId, generation, type and payload. Sequence per sender per attempt from 1. Limit frames to 64 KiB, chunk larger payloads with offset, total and digest, maximum 4 MiB per candidate. Reject gaps with the expected sequence and reject conflicting duplicates. Persist accepted request ID and result reference before acknowledging a side effect. Replay an identical request from its receipt. Treat pending provider calls with unknown outcomes per FR-AGT-06.
- FR-BRG-03. Send 15 s heartbeats. Reconnect with 1–30 s exponential backoff and last ack. Pause actions when disconnected. Bound unacknowledged data to 2 MiB and backpressure producers. After 45 s without heartbeat fence the attempt, revoke access and request deletion. Use a rolling 120 s sandbox TTL capped at the run deadline. Stop work at the earlier job or run deadline. Never renew an idle allocation. Reconcile every 60 s. Reject all stale results, including a late submit after cancellation.
- FR-BRG-04. On cancellation lock the run, set CANCELLING, fence active epochs, stop claims, cancel provider streams, send abort and delete sandboxes after at most 5 s grace. Finalize cancellation after cleanup or report cleanup_pending until reconciled. Apply CW FR-JOB-03..06 for retries and fan-in. A new attempt starts clean from validated records. Never count an attempt twice. Policy denial, invalid source binding and hard quota failures are permanent. Do not retry an OOM with unchanged limits.

#### Batch wire examples and sequencing

- FR-BRG-05. Use UTF-8 JSON, v=1, opaque string IDs and positive integer generation, epoch and seq. Control types are hello, heartbeat, reset, reset_done and shutdown. Bind control frames to the authenticated connection. Reset and reset_done echo a fresh resetId and the completed jobId and epoch in payload. A duplicate reset for the last completed binding replays its acknowledgement without clearing a later unit. A mismatched reset MUST NOT mutate the current unit. All other frames use the job envelope. Init is BE sequence 1 and ready is agent sequence 1. Ack payload through is the highest contiguous peer sequence processed. Piggyback acknowledgements on heartbeat when needed. Do not acknowledge an ack alone.
- FR-BRG-06. Send bootstrap or reconnect credentials in the WSS Authorization header. Bind the grant server-side to the authenticated connection and the full job tuple on init. On reconnect hello includes the last accepted inbound sequence and current binding if any. Validate both directions against durable receipts before allowing more work. Renew control credentials only through the authenticated channel and never log them. Key side-effect receipts by jobId, epoch, sender and requestId. Identical retries preserve sequence and bytes. A changed body under the same ID is a protocol error. Preserve a stable logical model call ID across epochs for FR-AGT-06. A completed call reuses the checked result only if authorized and the input digest matches.
- FR-BRG-07. Submit one or more chunks of at most 32 KiB raw data. Each request has a distinct requestId and the same candidateId, totalBytes and lowercase whole-candidate SHA-256. Encode bytes in standard padded base64. Require contiguous byte offsets from zero. Reject conflicting overlaps and excess lengths before allocating. A chunk acknowledgement frees buffer space only. The final result must include the committed candidateId and digest before reset. Use ack or result with the original requestId to resolve requests. Every action and result must match the negotiated task schema and §5 limits.

Example init and reset acknowledgement for the pilot. The input manifest is a BE handle scoped to the unit. It resolves only approved tools, evidence references and frozen model budgets.

```json
{"v":1,"type":"init","allocationId":"a1","generation":2,"runId":"r7","jobId":"j3","epoch":2,"seq":1,"requestId":"q1","payload":{"task":"wiki","scopeKey":"2f65c98df9451eb678dc0c31c48973a4ab14a0546b92a5691ea4530ad359dda5","manifestId":"m3","deadline":"2026-12-14T03:10:00Z"}}
```

```json
{"v":1,"type":"reset_done","allocationId":"a1","generation":2,"payload":{"resetId":"z3","jobId":"j3","epoch":2}}
```

### 6.3 Example using the existing chat and search surfaces

1. In chat the user asks “Where is order cancellation authorized?” The BE retrieves authorized published chunks, streams the answer and links to pinned code. No sandbox starts.
2. In search the user queries “cancel order”. The BE returns ranked authorized results with publication version and anchors. Selecting **Generate wiki** opens the same run form as chat. The BE resolves the selected repo to a pinned input and discloses any version change before submission.
3. The FE sends §6.1 and receives run r7. The planner locates the handler, checks graph neighbors and requests source ranges. The writer cites only checked ranges. Until sync commits, both chat and search read the prior publication. The FE refreshes links after publication and marks older conversation citations with their original version. Never rebind a historical citation to new code.

## 7. Harness, UI and telemetry

- UI-01. Show task, immutable input versions, phase, queue position or reason, elapsed time, deadline, completed/total units, dependency plan, active tool and cancel. Distinguish tentative text from validated output. Show blocked items and evidence links. Stream only redacted public progress and checked text fragments. Never surface hidden reasoning, raw tool arguments, prompts or secrets.
- UI-02. Show per-role model, locality, input used versus budget, reserved output, context splits, token totals, estimated or billed cost with currency, available slots and throttling. Expose artifact versions, scan status, digest, preview and authorized download. Make status changes keyboard accessible with a polite live region and allow pausing auto-scroll.
- FR-MET-01. Emit run.*, job.*, sandbox.*, plan.updated, context.packed, model.started, model.usage, model.finished, tool.started, tool.finished, draft.delta, artifact.*, validation.finished and publication.changed. Keep deltas ephemeral. Persist sanitized transitions and accounting by run, job, epoch and call ID with trace ID. Correlate with SPEC-TOKDASH-001 using one BE usage record per provider call. Exclude request IDs, prompts, paths and users from metric labels.

| Measurement | Definition and source |
|---|---|
| Queue, startup, execution, cleanup | Claim minus eligible time, ready minus create, candidate minus ready, confirmed deletion minus revoke. Report p50/p95 by task and runtime |
| Model | First token minus dispatch, full duration, output tokens per generation second, actual input, cached subset, output, retries, 429s, slot wait and estimated usage fraction. Unknown cost remains unknown |
| Context and plan | Packed input / role input cap, dropped and split units, actions per accepted unit, blocked count and plan revisions |
| Tools and stream | Calls, errors by bounded reason, duration, evidence count, reconnects, replay gaps, dropped deltas and ack lag |
| Isolation | Host and cgroup CPU seconds, peak memory, disk high-water bytes, PID peak, OOM, denied operations, live slots and orphan age from host telemetry |
| Artifacts and quality | Bytes and scan verdict, failed pages, valid and grounded citations, unsupported claims and CW §14 L0–L3 results with sample sizes and missing evaluations |

## 8. Resource admission and benchmark

- NFR-01. Pilot reservation per sandbox is 1 vCPU, 1 GiB RAM, 2 GiB scratch and 128 PIDs, zero GPU, zero warm pool, concurrency cap one. Stream excerpts instead of cloning repositories. Require effective CPU, memory, PID and filesystem quotas. Include runsc, gateway and any uncharged overhead in host reserves. Keep the SB ceiling as an upper bound. Do not raise limits automatically.
- NFR-02. For each resource compute free = allocatable minus protected RAG/model/OS capacity minus measured fixed overhead minus active reservations. Admit only when every free value covers the request, the host is healthy and a slot is free. Use a locked host row shared with interactive placement. If current pressure exceeds protected thresholds queue with resource reason. If no configured host could ever fit return 422. Example with 2 CPU, 3 GiB RAM and 6 GiB disk left before batch reservations gives min(2,3,3,1) = 1 slot. The second job waits. Enforce CW job timeouts including provisioning. Use 10 min per section or patch, 15 min per outline or export and the CW 24 h run deadline.
- NFR-03. Benchmark each eligible backend with identical hardware, image payload, quotas, pinned corpus, deterministic model replay and concurrent chat/search traffic. Measure idle control plane for 10 min, then 30 fresh sandbox launches per task with cached images. Report first pull separately. Repeat with the real local model and compare classic wiki and opencode where compatible. Record §7 metrics, host specifications, versions and rejected configurations. Any isolation failure disqualifies the backend.
- NFR-04. Proposed pilot gates are zero leaked sandboxes after two reconciliation cycles following TTL on healthy hosts, zero OOMs, p95 create-to-ready ≤ 10 s with cached image, and chat and search p95 latency each ≤ 110% of their same-load baseline with no increased error rate. Require matched CW evaluation samples and owner review of regressions before rollout. No quality or capacity claim follows from citation validity alone.

## 9. Reuse map and delivery

| Disposition | Owner and work |
|---|---|
| REUSE | CW snapshot, graph, fact, redaction, model slot, validation, evaluation, publication and rollback contracts. SB host and isolation policy. Web app authentication and authorized retrieval |
| CHANGE | FE chat/search actions, run monitor, BE run schema, bridge routing, host reservations, reconciler, worker dispatch and usage reporting |
| NEW | Rust batch image, scoped action validator, attempt receipts, plan and evidence records, document and patch exporters, replay and pressure tests |

These are reuse targets in specifications. Confirm actual product implementations before estimating delivery. The RAGFlow reference uses Redis task consumption [R]. CW explicitly owns its PostgreSQL queue.

1. Prove isolation, quota enforcement, cancellation and host recovery with a stub agent. Block deployment on failed controls.
2. Run the Rust wiki planner and writer against fixed inputs in shadow mode. Suppress S10 pointer updates and use a private index for S11. Compare with classic output using the [evaluation companion](2026-12-13-code-wiki-evaluation.en.md).
3. Enable wiki for a pilot workspace after §8. Enable document then patch separately. Roll back by disabling new admissions, draining or cancelling live attempts, reconciling hosts and restoring any affected pointer through CW rollback. Keep audit and usage records.

## 10. Acceptance tests

| ID | Given | When | Then |
|---|---|---|---|
| AC-01 | Classic chat, search and scheduled wiki | No agentic request | No batch sandbox starts and existing responses remain compatible |
| AC-02 | One free slot and two workspaces | Two jobs arrive together and a POST is replayed | One sandbox starts, the other job queues and the replay returns its original run |
| AC-03 | A wiki with pinned source and a misleading comment | Planner selects evidence and writer invents a citation | No extra capability is granted, worker validates ranges and a zero-citation page cannot publish |
| AC-04 | A confidential run and a 16K model | A prompt exceeds §5 or requests a public model | Split before dispatch or reject. No protected content reaches a public provider |
| AC-05 | A live attempt | WSS reconnects, duplicates a tool request and FE loses Redis history | One result and charge per accepted call, FE recovers from snapshot without double progress |
| AC-06 | Worker dies after create or after submit | Reaper and new worker race with old output | At most one accepted result and fan-in decrement, orphan deleted and capacity restored |
| AC-07 | Run awaiting sync | Cancel wins the lock or search indexing fails | Prior publication remains visible, no late write advances the pointer |
| AC-08 | A KB-backed document | A revision disappears, permission is revoked or scan fails | No unverified replacement evidence, preview or download |
| AC-09 | Patch against a known base | Submit a valid change then fixtures with wrong hash, traversal or links | Only valid diff is exported, original repo untouched and execution count zero |
| AC-10 | Network policy or runsc missing, disk full or memory exhausted | Admission or execution reaches the fault | Fail closed, show reason, preserve interactive capacity and reconcile resources |
| AC-11 | Matched classic and agentic runs | Pilot report is generated | Show latency, cost, evidence and sampled quality deltas, missing results and §8 gate verdicts |
| AC-12 | Authorized publication succeeds | Search and chat refresh and an older citation opens | New results resolve the new pointer and the old link resolves its original version or explicit expiry |
| AC-13 | Two users share a KB with different grants | Both open sessions and a background run starts | Separate scopes, distinct evidence and no interactive eviction. Only authorized chunks reach each user |
| AC-14 | Three eligible pages under one repo with no contention | All complete sequentially | One create, three distinct grants, reset between jobs, no prior context and one confirmed deletion |
| AC-15 | A reset times out or idle reaches 30 s | A new page arrives | Old allocation is fenced, no new grant on it, fresh start subject to quota |
| AC-16 | Three hosts with 4, 8 and 2 fitting slots | Two BE replicas contend for the last eligible slot after the 8-slot host drains and the 2-slot host goes stale | Choose 8 before drain, exclude both unavailable hosts afterward and never overbook the remaining host |
| AC-17 | Host A loses its bridge for 45 s with host B free | A returns after B resumes work | Only B may settle, A remains charged physically until deleted, no repeated accepted calls or fan-in |
| AC-18 | A scheduled document references two KBs | Its service principal loses one grant | Cancel affected work and deny subsequent export even if schedule owner retains access |
| AC-19 | Two repositories and two healthy hosts each fitting one sandbox with caps raised to two | Both are runnable | Each can progress concurrently on its own host. A second unit of either scope waits |
| AC-20 | Pinned Pi and Rust on identical deterministic fixtures | Compare ordered events, tool effects and usage | No unexplained differences, source mapping and MIT notice included |

## 11. Risks, decisions and open points

- D-1. Prefer OpenSandbox for deployment compatibility. Revisit after the measured comparison if the gateway or supervisor solves an unmet policy need.
- D-2. Port the pinned Pi core into the batch agent per owner direction. Risk is maintaining a second agent. Keep the protocol small and compare memory, failure recovery, quality and maintenance cost with opencode.
- D-3. Keep side effects limited to reviewed artifacts and trusted CW publication. Reuse an allocation sequentially within its authorized scope. Benchmark against fresh starts per FR-HOST-06.
- Q-1. Owner approval is needed for the specific CW and SB exceptions in §1 and the proposed pilot gates. Until approved the parent specifications govern.
- Q-2. Target host capacity, actual model co-location, storage quota mechanism and compatible isolation settings remain **(unverified)**. Record effective values and benchmark evidence before enabling a host.

### Left to the builder

Choose Rust libraries, database migration names, telemetry exporter and dashboard layout. Supply contract fixtures, image SBOM, signed digest, host measurements and rollback evidence. Do not change task authority, evidence scope or publication rules through implementation defaults.

## 12. Reference map

- [R] RAGFlow at `62210c651f11d1b1edda9bd8aa1122a815b43e75`. [Chat stream](https://github.com/infiniflow/ragflow/blob/62210c651f11d1b1edda9bd8aa1122a815b43e75/api/apps/restful_apis/chat_api.py#L1382-L1406), [retrieval test](https://github.com/infiniflow/ragflow/blob/62210c651f11d1b1edda9bd8aa1122a815b43e75/api/apps/restful_apis/chunk_api.py#L396-L580), [dialog retrieval](https://github.com/infiniflow/ragflow/blob/62210c651f11d1b1edda9bd8aa1122a815b43e75/api/db/services/dialog_service.py#L757) and [queue consumer](https://github.com/infiniflow/ragflow/blob/62210c651f11d1b1edda9bd8aa1122a815b43e75/rag/svr/task_executor.py#L259).
- [S] OpenSandbox release-1.3.0 at `8408f65fbee36f6ffc04f04569ecb8cb3164983f`. [Server configuration](https://github.com/opensandbox-group/OpenSandbox/blob/8408f65fbee36f6ffc04f04569ecb8cb3164983f/server/opensandbox_server/config.py) for runtime and secure_runtime. [Docker client creation](https://github.com/opensandbox-group/OpenSandbox/blob/8408f65fbee36f6ffc04f04569ecb8cb3164983f/server/opensandbox_server/services/docker/docker_service.py#L162) targets one configured daemon. Firewall and lifecycle assumptions follow SB §§6–8.
- [O] NVIDIA/OpenShell redirects to ai-openshell/openshell at `d8707611f8b611f9af376b3cd557d0cbbe03493e`. [Architecture](https://github.com/ai-openshell/openshell/blob/d8707611f8b611f9af376b3cd557d0cbbe03493e/docs/about/architecture.mdx), [support matrix](https://github.com/ai-openshell/openshell/blob/d8707611f8b611f9af376b3cd557d0cbbe03493e/docs/about/support-matrix.mdx) and [CPU and memory](https://github.com/ai-openshell/openshell/blob/d8707611f8b611f9af376b3cd557d0cbbe03493e/docs/how-it-works/sandboxes/overview.mdx).
- [P] Pi at `87b058778aeab63f9a21e2419f2758cb829127d2`. [TypeScript agent loop](https://github.com/earendil-works/pi/blob/87b058778aeab63f9a21e2419f2758cb829127d2/packages/agent/src/agent-loop.ts) for runAgentLoop, transformContext and sequential or parallel tool dispatch. Only sequential dispatch is proposed here.
