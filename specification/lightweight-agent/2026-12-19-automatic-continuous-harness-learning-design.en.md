# SRS — Automatic Continuous Harness Learning for the Rust Lightweight Agent

| Field | Value |
|---|---|
| Document ID | SPEC-ACHL-001 |
| Version | 1.3 (draft) |
| Date | 2026-12-19 |
| Audience | Agent runtime, backend, worker, evaluation, platform, security and operations engineers |
| Language | English is normative. Vietnamese translation pending owner approval |
| Status | Owner selected approach A, D-5 and first-class local and frontier solvers. In-process adaptive execution approved. Deployment qualification pending |
| Plan | [Rust Lightweight Agent implementation plan](2026-12-19-lightweight-agent-achl-plan.md) |
| Summary | [Vietnamese implementation summary](2026-12-19-lightweight-agent-summary-report.vi.md) |
| Change note | 1.3 (2026-12-19). Add single-binary standalone and connected adaptation under D-7. Keep release authorization and learning external. 1.2 (2026-12-19). Qualify local and hosted primary solvers including OpenAI GPT, Anthropic Claude, GLM and DeepSeek. Add model-route policy and evaluation isolation. 1.1 (2026-12-19). Adopt D-5 enterprise qualification, evidence precedence, risk tiers and scoped rollout tests. 1.0 (2026-12-19). Define automatic learning from scoped counters, disposable Rust execution, offline Harness² adaptation, release controls and five-family acceptance |

## 0. Conventions

RFC 2119 keywords apply. A **run** is one user request. An **attempt** is one leased execution of it. A **rollout** is one complete evaluation attempt on a fixture. A **release** is an immutable set of prompt, skill, tool visibility and workflow choices bound to a compatible runtime. A **lesson** is a verified change with fixture evidence. A **cell** is one authorization scope × workload family × workflow template revision × qualified language × exact model profile × runtime image × policy revision. Scope is assigned by the backend (BE).

The owner chose disposable sandboxes, approach A in §1 and enterprise qualification under D-5. Other design decisions including numeric defaults are **(author's call)**. Defaults are proposed pilot settings, not measured service limits. Existing behavior is identified in §10. All ACHL requirements are proposed. [R], [H] and [S] resolve in §13.

## 1. Goal, approaches and boundaries

Improve the fraction of usable deliverables across small, local and frontier model profiles while bounding user latency, tokens, memory and maintenance cost. Preserve the existing Rust execution loop. A run can finish even if all learning workers are offline.

| Approach | What reaches the learner | Trade-off |
|---|---|---|
| A. Owner selection | Authorized numeric measurements and fixed error codes from production. Approved synthetic and benchmark material in isolated evaluation | Can detect recurring failure classes across sandboxes without retaining user work. Some failures cannot be reproduced. |
| B. Filtered examples | Also permit selected production passages | More diagnostic context, additional consent, deletion and disclosure risks. Excluded. |
| C. Evaluation only | No production signal | Simplest isolation, misses changes in real failure rates. Available as a fallback when collection is disabled. |

**D-1.** Centralize aggregation and release decisions in existing BE and worker processes. Rust consumes one pinned release per run. Keep Python Harness² and expensive model calls in evaluation infrastructure.

**AR-1.** No production prompts, documents, outputs, snippets, paths, URLs, command lines, tool arguments, error strings, traces, embeddings or content hashes may enter learning, even after redaction. No model-weight training. No sandbox may write a lesson, change a deployment or read a learning database.

**AR-2.** Never use scores, hidden criteria, private tests or reference answers as solver, editor, selector or reflector input. A rollout result from a benchmark judge is not a production check.

**AR-3.** Do not change current interactive session resume, Code Wiki batch permissions or local Rust defaults. ACHL is a separate opt-in execution profile. Honor stricter host policy and all existing access, quota, retention, cancellation and scan requirements.

## 2. System and trust boundaries

```mermaid
flowchart TB
  U[User] --> B[BE authenticates and pins release]
  P[(PostgreSQL registry and deployment)] --> B
  B --> X[One disposable sandbox with Rust client]
  X --> V[Existing artifact intake and isolated checker]
  V -->|Bounded finding for one repair| X
  V --> O[User result under existing ACL and scan]
  B --> M[BE projects allowed measurements]
  V --> M
  M --> Q[(Scoped counts and outbox)]
  Q --> W[Worker groups recurring failures]
  W -->|Choose catalog fixture by code| F[Approved synthetic or development tasks]
  F --> H[Harness² editor, probes and composer]
  H --> J[Independent held-out evaluation]
  J --> G[Release policy and canary]
  G --> P
```

**FR-SCP-01.** Derive scope from authenticated tenant, authorized workspace and applicable policy partition. Subdivide by project or principal if required by ACL. Use opaque internal keys for routing. No scope key or user identity becomes an editor feature. Never union private counts across partitions. A general release MUST originate in an independent public or licensed evaluation campaign, with no private signal, private evidence or dependency. Only distribute such releases where explicitly allowed.

**FR-SCP-02.** Recheck authorization on resolution, dispatch, evaluation, promotion and administration. A disabled scope stops collection, cancels its pending studies, removes cache entries and reverts to its eligible baseline. Never fallback to another tenant. A permission change revokes affected leases under host policy. Keep learning writes and deployment privileges separate from user, sandbox and read-only operator roles.

**FR-SCP-03.** Admit only an authenticated server-side profile. Issue a short-lived grant for one attempt, scoped input and output handles and a BE model proxy. No direct database, training-store, runtime socket or provider credentials in the sandbox. Enforce network policy outside the sandbox, including blocked benchmark mirrors during evaluation. Apply process isolation and CPU, memory, time and disk limits to checkers too. A parser must treat generated content as hostile. Never execute document macros or fetch external links on open.

**FR-SCP-04.** V1 produces local artifacts, previews and patches only. Never deploy a site, push changes, send mail, mutate a remote system or use live customer credentials. For code and web, allow the solver only reviewed build or test entrypoints selected by ID in the task policy. Run them in a disposable restricted process environment with pinned dependencies and no external writes. Independently rebuild and test the submitted snapshot in a clean isolated checker with no solver state, service credentials or outside egress. Serve preview traffic only on the checker-private network. Apply this boundary to production and evaluations. A required unsafe action returns unsupported capability.

## 3. From request to destruction

```mermaid
sequenceDiagram
  participant B as BE
  participant X as Sandbox bridge and Rust
  participant C as Isolated checker
  participant D as PostgreSQL
  participant W as Learning worker
  B->>D: Resolve and pin release, policy and budget
  B->>X: Fresh lease, task and read-only package
  X-->>B: Ordered runtime events and output handles
  B->>C: Immutable output snapshot and public checks
  C-->>B: Verdict and scoped findings
  opt Recoverable failure with remaining budget
    B->>X: One repair on a copy
    X-->>B: Revised snapshot
    B->>C: Check every mandatory condition again
    C-->>B: Revised verdict
  end
  B->>D: Commit terminal receipt and eligible numeric projection
  B->>X: Revoke grant and destroy
  B-->>W: Outbox wakeup after commit
  W->>D: Aggregate once and schedule eligible study
```

**FR-RUN-05.** Before assigning a cohort, BE resolves a versioned task template from the authenticated caller's existing workflow selection and authorized input handles. The template defines family, required deliverable types and count, permitted source set, required checks, tool ceiling and acceptance rules. The BE validates parameters against the catalog and freezes this contract alongside the assignment. A free-text classifier may suggest a template. Without an unambiguous validated binding, keep the existing unverified workflow, exclude it from adaptive assignment and never label it verified. Preserve free text only in the normal user execution path. Contract parameters and source handles never enter learning.

**FR-RUN-01.** Create one fresh sandbox per run, also fresh on any replacement attempt. Do not restore a previous conversation, scratch, project configuration or agent-state archive. A repair is part of the same run. Follow [S] FR-ART-01..02 and FR-SCAN for the authorized user result. Replace the interactive idle period and FR-SBX-12..13 state archive/restore only for this profile. Existing placement and user caps still apply. Complete the final artifact sweep before successful receipt. Never extend a lease for learning.

**FR-RUN-02.** Bind run, attempt, allocation, generation, epoch, policy revision and deployment revision on the BE. Validate current lease before every side effect. Deduplicate bridge events by binding and sequence, acknowledge only contiguous durable receipts, reject conflicting duplicates and fence stale writers. Inner RPC event IDs are not bridge acknowledgements. Count replacement costs against the same run. Accept one immutable terminal outcome per run under row lock.

**FR-RUN-03.** Commit user result metadata and, when eligible, a typed projection plus outbox row in the same database transaction. Missing optional measurements or invalid projection MUST NOT block the user result. Record a collection gap without raw payload. If the database is unavailable, do not claim success without durable receipt. Retry within the lease, then fail closed and reconcile. Revoke and request deletion immediately after receipt. Retry deletion until confirmed, retaining physical capacity accounting. Never wait for reflection or benchmark workers.

**FR-RUN-04.** On kill, expiry, cancellation or lost lease fence first, stop model calls and delete without waiting for a final upload. Preserve existing admin-kill semantics. Earlier measurements may count toward operational reliability only. Never infer success from partial output. A post-receipt infrastructure retry replays the receipt. An uncertain external side effect requires reconciliation before replay. User-visible incomplete, failed, cancelled and verified outcomes remain distinct.

## 4. Rust execution contract

### 4.1. Primary model and provider contract

**FR-MDL-01.** Every supported model family MUST be eligible as the primary production solver for professional, legal, office, web and code tasks when the exact route passes its checks. Include small and large local deployments, OpenAI GPT, Anthropic Claude, Z.ai GLM and DeepSeek in the qualification matrix. Model size, hosting location and role are independent. The same family may serve as solver, editor or judge under separate grants. Do not require a frontier teacher or a local solver.

| Profile targeted for qualification | Transport to verify at the BE boundary | Required proof before enablement |
|---|---|---|
| Local or private inference, any size | Approved self-hosted endpoint behind the BE | Exact build, template, quantization where known, tool round trip, memory and latency |
| OpenAI GPT | Chat Completions where supported or a separately validated Responses translation | Streaming tool arguments, correct call IDs, output limits and usage |
| Anthropic Claude | Messages through a qualified BE adapter | Content blocks, tool_use to tool_result correlation, stopping and cache accounting |
| Z.ai GLM | Exact approved GLM endpoint and dialect | Tool schema, streamed arguments and continuation with the configured reasoning mode |
| DeepSeek | Exact approved endpoint and dialect | Reasoning-mode constraints, tool continuation and accounting for the selected revision |

The table describes targets. [R] src/provider.rs::ApiProtocol currently offers OpenaiCompletions and AnthropicMessages. The [S] FR-LLM-01 BE proxy exposes Chat Completions. Keep that sandbox-facing contract for v1. Translate other upstream protocols at the trusted BE only after conformance tests. Do not assume native Responses, universal OpenAI compatibility or direct sandbox access. A missing lossless translation for a required feature blocks that route.

**FR-MDL-02.** Resolve an authorized profile ID from explicit user selection or the configured workflow default before assignment. Bind upstream provider, region, route revision, exact model ID and reported revision, adapter version, capability revision, serving settings and pricing revision to the evaluation record. A managed service may withhold engine, quantization or tokenizer details. Record unavailable fields as provider-managed, use a versioned conservative bound for token estimates and invalidate qualification on observed model or capability drift. Require a versioned deployment binding and canary probes for mutable aliases. No unmanaged alias qualifies by name alone.

**FR-MDL-03.** Before sending any data, the BE checks tenant permissions, data classification, permitted region, provider retention terms, endpoint, model and spend ceiling. Credentials stay at the approved gateway. Do not send content from a local-only workflow to a hosted model. Permission to use a solver does not permit teacher access to user data. If an explicit choice is disallowed, unsupported or unavailable, surface the reason without silently substituting a cheaper or stronger model. Retry only the same pinned route within bounds. A different route requires a separately authorized assignment, fresh eligibility and independent counters. Baseline rollback never bypasses route policy.

**FR-MDL-04.** Match required streaming, tool schema, tool-result continuation, modalities, context, output, cancellation and metering against tested capabilities before use. Omit unsupported optional parameters. Never drop a required tool or coerce an unsupported modality to a success. For every route test partial streams, malformed arguments, interrupted tool calls, cancellation, quota, timeout and missing usage. Accept only complete calls once. Keep any required opaque provider continuation state transient and isolated to the active attempt. Never log or learn from reasoning text.

**FR-MDL-05.** Associate every run with the exact solver profile and separate editor and judge identities. Compare a changed harness with its baseline on the same solver, budget and tool ceiling. Keep comparisons between different models descriptive and separate. Evaluate transfer of an approved skill on each destination profile before activation. For hosted models track first token, end-to-end latency, input, output, cache and applicable billable reasoning units, tariff revision and total spend. Prevent double charging overlapping counters. For local models record measured hardware costs and memory where available. Mark inaccessible provider hardware metrics unavailable. Never interpret missing usage as free. A proxy or adapter change requires new conformance evidence.

### 4.2. Disposable Rust execution

**FR-RST-01.** Use a trusted bridge controlling one private Rust child via existing JSONL `run --rpc`. The BE sends the bridge a launch manifest through its authenticated provisioning channel. The bridge validates and stages the package before spawning the child. Only the bridge may write child stdin. Allow prompt, get_state, get_context_breakdown and abort for this profile. Deny arbitrary RPC forwarding, model changes, session loading, trust changes, user slash commands that expand local actions and interactive approval bypasses. Never expose a listening client port.

[R] `wire.rs::Init` rejects unknown fields and its Task enum covers Wiki, Document and Patch. Do not inject ACHL fields into that frame or map five families onto it. SPEC-CWIKI-001-AG FR-AGT-01..03 has a separate restricted batch contract. Integration there requires a future versioned agreement.

**FR-RST-02.** The BE resolves the package by immutable digest, stages it read-only outside writable input and checks it against the authenticated registry record. Recompute the digest before use. Reject unknown schema versions, extra fields, traversal, symlinks, duplicate paths, unresolved references, incompatible profiles, executable entries and undeclared files. Verify a bounded manifest and expanded size against host limits before loading. Never use a mutable latest pointer in a running attempt.

Illustrative manifest content. The external release record binds the package digest and file hashes.

```json
{
  "schema": 1,
  "release": "office-17",
  "family": "office",
  "profile": "model07-q4-template3",
  "image": "rust-build-07",
  "policy": "office-read-write-v2",
  "prompt": "office-contract@2",
  "skill": "workbook@4",
  "lesson": "check-all-sheets@1",
  "active": ["read", "write", "find", "mcp__office__inspect_workbook"],
  "deferred": ["ls"],
  "checks": ["office.open", "office.coverage"],
  "limits": {"turns": 12, "repairs": 1, "delegates": 0}
}
```

**FR-RST-03.** Resolve identifiers only from the approved catalog. Bind the profile under FR-MDL-02..04, including tool protocol, context limit and available tokenizer, chat template, engine and quantization metadata. Resolve required capabilities before dispatch. For example, the office example requires a reviewed MCP helper supplied by its host policy. Its identifier illustrates a proposed integration. If unavailable return unsupported capability before execution. The final capability set is the intersection of approved task tools, current permissions and installed capabilities. Packages may narrow visibility only. Missing mandatory checks cannot be waived by an editor.

**FR-RST-04.** Extend HarnessConfig and prompt section assembly for a trusted, immutable task contract, at most one selected workflow and one compatible lesson initially. Keep required tools visible. Exercise existing `--tools` and `--defer-tools <LIST>` for optional tools with tool_search. Filter dynamic MCP refresh, search results and child tools through the same ceiling. Use a clean agent directory, untrusted workspace, disabled instruction discovery, no ambient hooks or MCP servers, explicit non-bypass permissions and no delegation by default. Load only pinned resources. Do not rely on the WSS-only permission lock for stdio.

**FR-RST-05.** Before each model call reserve response, observation and safety headroom within context. Count system text, declarations, task and history. Prefer model tokenizer counts, else a conservative calibrated estimate. Drop optional experience, examples and unused schemas before compressing older observations. Retain task requirements, safety, unresolved findings, source handles and output constraints. Recheck after compaction. On overflow perform at most one bounded recompaction then return capacity_exceeded. Track total tokens, wall clock, turns, tool calls and retries across all attempts, repairs and children at the BE. Cancel on the first exhausted limit.

**FR-RST-06.** Separate prompt acknowledgement from terminal event. Inspect cancellation, provider failure, length and max-turn status before accepting a snapshot. Never export a raw state snapshot to the learner. The worker owns the verdict. Use the existing follow-up path for a single repair, with the original preserved outside sandbox writes. Disable competing Stop continuations in this profile. Recheck every requirement on a new immutable version. Accept a repair only when it fixes the failure and all mandatory checks pass. Otherwise return incomplete with authorized diagnostics. Never automatically repeat external side effects.

**FR-RST-07.** A missing optional release resolves to a compatible verified baseline. A malformed package is quarantined and reported, never silently downgraded to unrestricted defaults. Fail before dispatch if no safe baseline exists. A learning outage must leave the last authorized release usable while policy and revocation checks remain current.


**FR-RST-08.** Verified means the exact submitted versions passed all mandatory template checks and the applicable artifact release policy. A blocked scan, unavailable checker, missing required output, unknown result or nonterminal execution cannot be verified. Keep local repair diagnostics separate from the fixed code projection. A successful check certifies only the named properties.

**FR-RST-09.** Per D-7 the same Rust binary MUST support explicit standalone adaptation without a supervisor or learning service. A trusted operator selects a family or automatic routing over a local catalog. Support professional, legal, office, web and code. For tied or absent signals use general guidance. Scope workflow, language and model compatible lesson, context reserves and tool visibility to the task. Discovery MUST NOT grant additional privileges. Reject missing mandatory tools before solver dispatch. Leave the default client unchanged when adaptation is disabled.

**FR-RST-10.** In connected mode FR-RUN-05 remains authoritative. Reject inconsistent family, profile or language bindings and reject local catalog overrides. Rust MAY narrow references and lesson selection using exact authenticated assignment signals (adaptiveTriggers). Omission preserves preselected resources. An empty list excludes all conditional resources. Keep the contract, required workflow, mandatory checks and capability ceiling immutable throughout repair.

**FR-RST-11.** Report selection and local check outcomes separately from worker verification. Standalone execution MAY check declared workspace outputs and require a JSON object response. Allow at most one tool-free answer correction within the turn budget. Reject missing, unsafe or unchanged declared outputs without replaying external actions. Never use a local format check to assert independent verification.

| Boundary | Direction and minimal contract | Failure behavior |
|---|---|---|
| Provisioning | BE → existing sandbox launcher. Opaque assignment handle, immutable package reference and digest, contract reference, expiry and expected deployment revision. Resolve within the active grant only. | Reject mismatch or expired handle before spawning. |
| Local prompt | Bridge → child. Serialize one prompt at a time, correlate by request ID, await terminal event and read state. Derive repair ID from assignment and repair index. | On disconnect or missing terminal event, reconcile before retry. Never equate an RPC response with acceptance. |
| Check | BE → checker. Authorized snapshot handles and pinned check catalog. Return one pass, fail or unavailable per required ID, plus local-only diagnostics. | Reject duplicate or unknown check IDs. Conditional repair receives only permitted findings. |
| Activation | Worker → registry. Candidate digest, expected deployment revision, parent, policy version and immutable evaluation ID. | Server recomputes eligibility and rejects stale claims. |

## 5. Learning input and persistence

**FR-DAT-01.** Project measurements in the trusted BE from provider metering, scheduler state and independent checker verdicts. Ignore model self-assessments. Only fixed, server-mapped enumerations and bounded numbers pass. Reject unknown fields, free strings, negative counts, non-finite numbers and totals above the run ceiling. Never log rejected payloads. The application may separately keep authorized user artifacts under [S]. Learning roles MUST lack access to those records, raw agent events and object prefixes.

Example of the entire measurement body. Routing keys stay in BE-controlled columns.

```json
{
  "schema": 1,
  "outcome": "incomplete",
  "code": "OFFICE_COVERAGE",
  "turns": 8,
  "toolCalls": 9,
  "invalidCalls": 1,
  "inputTokens": 7200,
  "outputTokens": 840,
  "durationMs": 18300,
  "repairs": 1
}
```

**FR-DAT-02.** Outcomes are verified, incomplete, failed, cancelled, expired or killed. Map successful runs to OK. For a successful repair preserve the first failure code in a separate bounded first-code counter. For incomplete runs use the first failed mandatory check in catalog order. Other codes include CAPACITY, INVALID_TOOL, TIMEOUT, POLICY_DENIED, PROVIDER_ERROR, CHECK_UNAVAILABLE and UNKNOWN. Only mapped, reproducible quality errors can trigger optimization. Record finite end-to-end timing from the BE. Keep resource samples on the evaluation side unless explicitly allowlisted in a future schema. Missing usage is unknown, never zero. Unknown or incomplete metering blocks cost-based promotion. No raw event export or production replay is permitted.

**FR-DAT-03.** Keep run linkage only inside the BE. Outbox messages carry opaque receipt IDs. A trusted projector reads only numeric projections and updates scoped daily counters in one transaction with the processed marker. Retry on transient failure and rescan pending rows after queue loss. Serialize conflicting updates per bucket. The optimization worker sees only thresholded aggregates and fixture catalog IDs. Execute release monitoring in the trusted BE over its own assignments. Do not expose small cohorts or individual counters to editors. Never send internal routing keys to an editor or judge. Bucket duration and token counts into fixed histograms for aggregate percentiles. Use exact evaluation measurements for paired studies.

| Logical PostgreSQL record | Keys and invariants |
|---|---|
| run receipt extension and outbox | Existing run PK, accepted attempt, cell, release, cohort, outcome and bounded measurements. Unique event per terminal receipt. Keep processed state through replay horizon. |
| learning bucket | Unique cell, release, cohort, UTC day, code and outcome. Counts, known-usage denominators, sums, histograms and revision. |
| study | Unique cell, parent digest, failure code, window end and fixture revision. Lease, status, spend, dataset split and random seed. |
| release | Immutable digest, parent, origin scope, manifest, catalog versions, study and evidence references, risk class and status. |
| evaluation | Unique study, arm, fixture, seed and attempt. Pin input identity, checker, judge, output handle, costs and score status. Mark one accepted attempt. |
| deployment | One row per cell with revision, stable digest, candidate, cohort salt, percentage, previous stable and policy. Require compare-and-swap on revision. |
| decision audit | Append actor or policy version, reason codes, counts, evaluation reference, old/new digests and timestamp. No task content. |

**FR-DAT-04.** PostgreSQL is authoritative. Reuse existing queues for wakeups and S3 for immutable packages and approved evaluation assets. Redis is optional for short-lived caching. Validate deployment revision against authority at dispatch. No semantic index is needed for a closed code catalog. Do not mount shared writable experience stores. Keep the historical deployment and audit schema through rollback. Migrations add nullable links and independent tables before enabling writers. Backfill no historical user data.

**FR-DAT-05.** Pilot retention ceilings are seven days from receipt for individual learning projections and outbox payloads, 30 days for private buckets and 90 days for access-controlled decision audit, always shortened by applicable policy. Never reset [S] FR-RET-01 artifact clocks. Retain an idempotency marker with the authoritative receipt, reject duplicates after projection expiry and mark unprocessed expired contributions as gaps. On a required erasure before linkage expires, invalidate the affected bucket and rebuild only from still-authorized contributions or discard it. If lineage is unavailable invalidate the affected scope and time range conservatively. Revoke dependent studies, lessons, deployments and caches before further resolution. A private bucket triggers a study only. Natural expiry removes that trigger, without invalidating a release independently supported by approved fixture evaluations. Keep its original scope restriction. An explicit erasure or revocation still invalidates dependent private releases as above. Track trigger lineage separately from required release evidence. Keep licensed evaluation verdicts, fixture revisions, policy and decision records for the active lifetime subject to their retention ceilings. Requalify before the earliest required evidence expiry or revert automatically. Enforce license-specific deletion on evaluation assets.

## 6. Automatic learning algorithm

**FR-LRN-01.** For each enabled cell and stable version, aggregate daily over the last seven complete UTC days. Pilot trigger requires at least 100 eligible runs and 10 occurrences of a mapped code affecting at least 5% of eligible runs. Eligible runs reached a comparable checker or terminated with a mapped task-level error. Keep cancellation, infrastructure failure, missing checks and collection gaps visible in separate denominators. Rank by affected run count, then code ID. Admit at most one study per cell at a time. Suppress duplicate studies for the same window and suspend new work while a candidate is in canary.

The production code selects only a catalog study. For instance, OFFICE_COVERAGE selects a generated workbook with one hidden refunds tab and a second fixture where a summary tab must be excluded. A successful workflow covers required source tabs exactly once. Blindly summing every sheet fails the second fixture.

**FR-LRN-02.** Map a thresholded code to a fixed catalog of development fixtures. Production provides a reason to investigate only. Reproduce the error with the pinned baseline in a clean sandbox. If absent, mark unreproduced, retain only permitted counts and defer until new fixture coverage or a changed baseline. Do not ask for production text. Never infer a lesson from frequency alone.

**FR-LRN-03.** Run the cheapest relevant change first. Compare current Rust, a task-specific visible set and the same allowed set with optional schemas deferred. Include a discovery-required fixture. Next test one workflow change and a separately measured repair arm. A candidate with a cheaper sufficient solution need not enter recursive search. A lower token count cannot justify missing a required tool.

**FR-LRN-04.** For recurring unresolved failures run [H] Propose–Probe–Compose offline. Use a synthetic or approved development task, its allowed sources, the base release and development rollout evidence. Produce one general and one domain change per step. Validate the editable tree against a closed catalog, size, trigger and reference checks. Retry an invalid edit once with structural diagnostics. Mark inherited trees unchanged. Probe in independent workspaces and compose using differences in actions and deliverables. Reflect only on demonstrated development effects. Store cue, changed component, observed effect, counterexample, fixture references and compatible profile as a scoped candidate. Never publish the raw editor tree or feed held-out findings back into reflection.

**FR-LRN-05.** Default k=1. One mode schedules k references, 2k probes and k composed runs, plus 3k edit stages before selection and reflection. For k=2 compare parallel breadth with sequential refinement only within approved budget. Use shared references only when the pinned identity matches. Keep [H] finals-only selection in the reference arm. The product arm always retains the baseline and may abstain. If identical candidates add no evidence, stop. Freeze candidates before independent scoring.

**FR-LRN-06.** Reserve study capacity and model cost separately from user quotas. Prioritize production. Require an explicit per-scope daily token, spend, time and concurrent sandbox ceiling before any model-backed study. No configured budget means no paid work. Include retries, editor, judge and teacher. Persist charges and reconcile unknown calls before rescheduling. Use the pinned target solver, local or hosted, for every arm of a paired comparison. Record teacher-assisted experiments separately. Never route private signals or user data to a teacher.

**Worked example.** A hypothetical 120 OFFICE_COVERAGE failures among 1,000 eligible runs select the approved multi-sheet fixture. The baseline misses a refunds tab. Compare enumerating sheets, reviewing exclusions and reconciling totals. An improved result on this fixture qualifies a candidate for independent evaluation only. At the next deployment, a newly created sandbox receives the pinned workflow without any earlier spreadsheet, user identifier or session.

## 7. Verification and benchmark contracts

**FR-EVL-01.** Register each approved fixture with family, revision, related-task group, allowed inputs, expected file layout, check IDs, scoring protocol and usage rights. Split related groups before development. Keep an untouched holdout and rotate it after release decisions under a predeclared reuse limit. Do not tune against a failed holdout. Keep private judge inputs outside solver and improver credentials. Verify a known good fixture and a corrupted one through each adapter before large runs.

| Family | Solver-visible check and example error code | Independent evaluation |
|---|---|---|
| JobBench professional | Verify requested artifacts and source totals. PROF_MISSING_OUTPUT | Upstream weighted rubric per occupation. Record downloaded dataset revision. |
| LAB legal | Resolve quoted spans against permitted page or clause. LEGAL_SOURCE | Partial primary and All-pass guardrail by practice area. Citation matching cannot certify legal reasoning. |
| WorkBuddy office | Reopen, check sheets, recalculate and render when required. OFFICE_COVERAGE | Official office rubric and verifier result per category |
| WorkBuddy web | Build and serve a working app, exercise requested interactions in a browser. WEB_ACTION | Official web judge per category. A successful HTTP fetch is insufficient. |
| WorkBuddy code | Reproduce, run permitted tests and inspect patch boundaries. CODE_REGRESSION | Official rule-based verifier per role against the target repository |

**FR-EVL-02.** Use a writable experiment fork for the Rust binding. Preserve [H] task discovery, workspaces, deliverable extraction, judge and report semantics. Adapt JB and LAB launchers and the WorkBuddy container runner separately. Verify license eligibility before WorkBuddy download. Mark unavailable suites blocked. Maintain a manifest accounting for every task including excluded and unscored cases. Synthetic checks never count as official benchmark results.

**FR-EVL-05.** Apply D-5. Before execution pin the internal qualification suite, external suite applicability, allowed fallback reasons, retry budget, policy revision and exact cell. Internal enterprise qualification is mandatory for every release. For an unavailable external suite, apply the decision table below to each registered suite. Missing or conflicting policy holds the release. The operator cannot weaken a registered requirement after seeing a result.

| External evidence state | Decision when all internal gates pass |
|---|---|
| PASS | Continue to risk review and canary eligibility. Preserve the official result separately. |
| FAIL, including a known adverse result for the same candidate and evaluation scope | Reject. A subsequent outage, skipped job, different label or internal pass cannot erase it. |
| BLOCKED_LICENSE | Never acquire restricted assets. Allow only independently licensed internal qualification for the exact approved cell. |
| BLOCKED_INFRA | Exhaust bounded retries and record a verified platform outage. Then allow internal qualification where registered. An agent crash or bad submission is not an outage. |
| UNSUPPORTED_DOMAIN | Confirm no applicable external suite in the registry. Require a matching internal suite. |
| Missing, incomplete, ungraded, quota or cost skip, unclassified error | Hold a required study. A predeclared internal-only schedule may defer a nonrequired periodic study. Never relabel a skip as blocked. |

**FR-EVL-06.** Evaluate in order. L0 checks integrity, permissions and isolation. L1 uses deterministic tests and private regression cases. L2 requires the independent enterprise holdout under FR-EVL-03..04. L3 records external evidence per FR-EVL-05. L4 is monitored production canary under FR-REL-03..05. Failure on any mandatory test prevents promotion. Resolve multiple results by rejection before hold before eligibility. A non-waivable legal or policy requirement for an official pass always holds when blocked.

**FR-EVL-07.** Separate development and validation tasks from hidden holdout, private regression fixtures and official grading. Only the first two may guide edits. Require an independent evaluator, frozen candidate, disjoint related-task groups, negative controls, fixed revisions, allowed languages, evidence expiry and rotation limits. Use approved synthetic, enterprise or licensed fixtures. Include applicable RAG citation and ACL checks, MCP authorization and sandbox lifecycle regressions alongside the five families. Never learn from production content. Run L0–L1 for each candidate, L2 before canary, L3 when registered and L4 continuously. Requalify affected cells after material model, checker or policy changes.

**FR-EVL-08.** Record suite ID, source, revision, risk, cell, result, blocker proof, retries, gate version, internal verdict and decision independently. Expose internal_only or official_and_internal on the deployment view. Internal-only results cannot contribute to official suite coverage, pass claims or general release eligibility. Retry blocked applicable suites when the constraint clears. A later matched official failure suspends the affected deployment and triggers FR-REL-04.

**FR-EVL-03.** Pre-register the primary endpoint, minimum benefit, coverage, safety, latency, token and memory ceilings, paired sample size and seed set per affected cell. Pin solver, tokenizer, quantization, tool ceiling, provider, data, judge and egress. Compare against the active release and a repeated-base control at equal total compute for recursive claims. Report development, held-out and full-suite results separately. Include all attempted costs, child calls and ungraded counts. Record time to first output, p50/p95 duration, peak RSS, GPU peak where available, invalid tool calls, forced stops and regressions.

**FR-EVL-04.** Average seeds within task, then compute paired candidate minus baseline on jointly graded tasks. Report coverage = graded / assigned for each arm, plus a conservative sensitivity bound assigning missing candidate scores the minimum and missing baseline scores the maximum. Zero is a valid grade. Use a paired bootstrap resampling related-task groups within domains, 10,000 replicates with recorded seed. For m predeclared primary comparisons use two-sided confidence level 1 − 0.05/m. Require the lower bound above the registered benefit, nondecreasing coverage, positive conservative sensitivity, passing guardrails and no isolation failures. Insufficient independent groups, missing limits or uncertain results mean hold. Require separate passing results for all five families before any all-family claim.


## 8. Release automation and operator control

```mermaid
stateDiagram-v2
  [*] --> Candidate
  Candidate --> Evaluating
  Evaluating --> Held
  Evaluating --> Rejected
  Evaluating --> Review
  Evaluating --> Canary
  Review --> Canary
  Review --> Rejected
  Canary --> Stable
  Canary --> Suspended
  Stable --> Suspended
  Stable --> Retired
  Held --> Evaluating
```

**FR-REL-01.** A versioned policy classifies the actual diff. Only reorder or select approved workflow steps with their dependencies intact, activate existing reviewed lesson or prompt fragments, narrow initially visible tools, or adjust budgets within preapproved bounds automatically. Require §7 first. Novel free text, changed business semantics, new code, scripts, plugins, helpers or models require separate review by the responsible domain or platform owner. No executable content in a package. New capabilities ship through the normal reviewed image and catalog process, followed by reevaluation. Reject permission expansion, hidden checker changes and cross-scope data transfer outright. An approval cannot override these denials.

**FR-REL-07.** Classify by the highest-risk effective change, including transitive catalog references. R0 covers in-policy context bounds and visibility reduction. R1 covers already approved prompt fragments, skill selection and dependency-preserving workflow choices. Only R0 and R1 can advance automatically. R2 covers novel text, new skills, model or reasoning changes and requires domain or platform review under FR-REL-01, including explicit acceptance of internal-only evidence. R3 covers sensitive business controls, executables, plugin and authority changes. Require separate human-controlled security and software delivery, then fresh qualification. Never package new code or expanded authority through ACHL. Unknown diffs hold. Approval cannot override a failed gate.

**FR-REL-02.** Use a transaction comparing the parent digest, live policy and deployment revision on each transition. Only one candidate per cell. A conflicting publisher must rebase and reevaluate. Record the complete policy decision and immutable evaluation reference. Held studies may resume on new independent evidence. Rejected digests cannot auto-reenter unchanged. A candidate never selects its own judge or status.

**FR-REL-03.** For fresh runs assign a reproducible bucket from the server-issued run ID and deployment salt. Pin it through retries. Start at 5%, then 20%, 50% and 100%. Before each increase require at least 24 hours and 100 completed runs per arm at that stage, valid collection and independent guardrails. Compare current-stage candidate against contemporaneous stable in the same cell. Require observed verified / assigned at least stable, non-increasing missing-check rate, p95 latency and mean tokens within 110% of stable and absolute policy caps. Treat this as an operational guard, not statistical proof. Check daily. Hold on insufficient data, revert after seven days at one stage. Allow a separately approved low-traffic policy only after offline evaluation. At 100% compare daily with frozen pre-release stable metrics and absolute limits. Require a fresh study if the model or policy changes.

**FR-REL-05.** Commit one assignment per eligible logical run before sandbox dispatch. Count assigned from that ledger, never from received projections. Compare fully elapsed UTC windows by assignment time after all run deadlines and outcome reconciliation. Include launch failures, cancellation, kill, lost lease and missing projection in assigned for operational monitoring, with their own counts. Only independently verified first or repaired outcomes enter the numerator. Do not count interruptions as task-quality failures in §6. Count replacements once under the pinned assignment. Absent receipts or unknown monitoring data prevent expansion. Use the same rules for stable. Reconcile and freeze scoped daily denominators before expiry of the individual projection.

**FR-REL-04.** Immediately suspend on isolation or capability violation, revoke affected grants, fence active attempts and stop new dispatch. For ordinary quality decline over three percentage points or exceeded resource ceilings in a qualified window, revert new runs to the previous compatible verified release. Keep running attempts pinned unless revoked. Missing monitoring freezes expansion and reverts after one full unavailable window. Invalidate caches by deployment revision. If no authorized release remains, use the fixed approved baseline or refuse execution. Require explicit review before reactivating a suspended version.

**UI-01.** Add a scoped deployment view to the existing admin surface. Show cell, baseline and candidate, sample counts, missing grades, quality interval, resource deltas, cohort, last transition, reason for hold and rollback target. Never expose raw user data. Separate view, pause, approve and rollback privileges. Record operator, reason and expected revision. A stale action returns conflict and refreshes the view.

**UI-02.** Show the user verified, incomplete, cancelled or failed with authorized findings, remaining limitations and accessible outputs. Do not present legal validity or business correctness as proved by mechanical checks. Keep this separate from the release dashboard.

**FR-REL-06.** Resolve in this order on every assignment. Reject revoked or incompatible versions first. Within the exact cell use its canary assignment or stable release. Otherwise use the explicitly authorized compatible general release, then the pinned image baseline. Never combine fragments across scopes during resolution. A rollback changes the next assignment atomically and cancels a pending scheduled promotion. Recheck the same revision immediately before granting a lease.

## 9. Non-functional requirements

- **NFR-01.** No synchronous learning, reflection, remote search or judge call on the user path. Benchmark dispatch overhead separately from generation and verification. Pilot target p95 under 100 ms for cached package resolution and current-policy validation within one region.
- **NFR-02.** Bound queues, retry with backoff and isolate worker capacity. Test queue loss, duplicate and out-of-order events, concurrent publishers and process failure between receipt and dispatch. Measure one contribution per accepted run and zero stale writes.
- **NFR-03.** Audit accepted and denied transitions with scoped IDs, reason codes and pinned versions. Monitor projection gaps, orphan sandboxes, quota reconciliation, stuck studies, blocked suites and expired releases. Alert on unauthorized access and missing monitoring. Avoid sensitive metric labels.
- **NFR-04.** An emergency disable stops studies and new adaptive assignments without disabling the approved baseline. Keep old readers compatible while deploying schema extensions. Roll back by disabling the writer and switching deployment revision before retiring any schema or package.

## 10. Reuse map and delivery

| Component | Decision and source | Required change |
|---|---|---|
| Rust executor | REUSE [R] src/agent/turn.rs, src/agent/tools.rs, src/cli.rs and src/wss_stream.rs | Keep loop, permissions and streaming. Restrict bridge commands and enforce immutable launch settings. |
| Context and tools | CHANGE [R] src/harness.rs, src/agent/prompt.rs, src/agent/skills.rs and src/tools/mod.rs | Bind catalog, capability ceiling, mandatory contract, token headroom and discovery metrics. |
| Completion | CHANGE [R] src/agent/hooks.rs and Harness follow_up | Existing Stop cap is three. Enforce one worker-owned repair and immutable result checks. |
| Sandbox management | REUSE [S] placement, authenticated bridge, scanner and grants | Add one-shot profile with separate lease and durable result semantics. |
| Research | CHANGE [H] core and benchmark launch bindings in an experiment fork | Keep adapters and measurement. Separate research selection and product rollback. |
| Control and learning | NEW within BE and worker | Scoped projection, outbox, study scheduling, immutable releases, canary and revocation. |

| Delivery | Exit condition |
|---|---|
| 0. Baseline | Register profiles, limits and dataset rights. Run paired good/bad fixture per family. Record unsupported routes. |
| 1. Disposable Rust | Package pinning, restricted tools, budget enforcement, snapshot checks and one repair pass AC-01..05. |
| 2. Observe only | Validate counters and privacy with learning disabled for promotion. Pass AC-06..08. |
| 3. Offline studies | Reproduce a recurring error, run cheap alternatives then recursive comparison and blind grading. Pass AC-09..11. |
| 4. Scoped release | Exercise review, canary, disable and rollback in staging. Pass AC-12..28 before enabling a production cell. |

## 11. Acceptance tests

| ID | Given | When | Then |
|---|---|---|---|
| AC-01 | Two runs by one user | First finishes and second starts | First lease revoked and deletion confirmed, fresh session, no reused scratch, pinned authorized release only |
| AC-02 | A package with traversal, digest mismatch, stale scope or extra capability | Bridge prepares execution | Reject before prompt, audit and use only an independently validated baseline |
| AC-03 | A small context and a deferred required tool | Budget check and MCP refresh run | Mandatory tool remains visible, no permission expansion, preserve contract or return capacity_exceeded |
| AC-04 | One failing check and a repair breaking a valid file | All checks rerun | Original preserved, one repair charged, incomplete, no false success |
| AC-05 | Cancel, kill or lost generation during upload | Old sandbox submits a late result | Fence rejects it, no late upload or success count, physical slot held until confirmed deletion |
| AC-06 | Unique secrets in prompt, filename, tool output, state error and judge logs | Inspect learning DB, queue, logs, caches and editor input | No marker, raw payload, derived embedding or content hash is present |
| AC-07 | Duplicate terminal messages and worker crash after commit | Redeliver and replay outbox | One outcome and contribution, user response independent of worker recovery |
| AC-08 | Two partitions share model and task family | Query counts and revoke the first scope | No merged private signal, affected studies and releases revoked, second partition unaffected |
| AC-09 | A frequent failure with no matching reproduction | Worker runs approved fixture | Study unreproduced, no user data requested and no promotion |
| AC-10 | A worse composition at k=1 | Compare reference and product | Reference selects sole final, product keeps authorized baseline |
| AC-11 | One valid zero, one missing grade and a hidden criterion marker | Score both arms | Coverage reported separately, no marker in solver or learning inputs, incomplete evidence blocks release |
| AC-12 | A novel script and a safe reorder | Classify both diffs | Script cannot ship in package, safe reorder can reach canary only after passing gates |
| AC-13 | Two candidates with the same parent | Workers promote concurrently | One revision wins, stale decision conflicts and cannot overwrite it |
| AC-14 | Candidate violates isolation or exceeds measured degradation threshold | Rollback executes | New assignments use compatible stable, security breach also fences active attempts and stale caches |
| AC-15 | Paid study budget absent or exhausted, or worker queue unavailable | User submits an authorized task | No unbudgeted inference, baseline execution remains available, missing evidence never promotes |
| AC-16 | A free-text request without a validated workflow and a typed request for an unauthorized remote write | Resolve eligibility | First stays outside automatic scoring, second cannot authorize the write |
| AC-17 | 100 assignments, 90 verified, five cancelled, three failed and two missing projections | Evaluate the cohort | 90/100 operationally verified, incomplete monitoring blocks advancement and cancellations do not train the learner |
| AC-18 | A study triggered by a private bucket and qualified independently | Trigger expires, then required evaluation evidence expires without renewal | First event removes counters only, second forces fallback |
| AC-19 | External licensing blocks one scope, enterprise holdout passes and R1 fallback is registered | Decide eligibility | Only that workflow, language, model and authorized scope enter canary with internal_only. An official-required cell holds. |
| AC-20 | Internal pass and external fail followed by outage, or internal fail and external pass | Try fallback or manual override | Both rejected. A late matched failure suspends a live release and rolls back. |
| AC-21 | Real outage, partial grades, model crash and cost skip | Classify independently | Only verified outage after bounded retries can use the registered infrastructure exception. Incomplete required evidence holds. |
| AC-22 | A shared fixture family in development and holdout, or missing negative controls | Freeze the candidate | Block qualification and rotate affected fixtures before another study. |
| AC-23 | An approved fragment, a new prompt and an executable dependency beneath a known skill ID | Evaluate the effective diff | Only the approved fragment is eligible for automatic rollout. New text requires review and executable content cannot enter the package. |
| AC-24 | A local fixture and GPT, Claude, GLM and DeepSeek route fixtures | Execute each as primary solver through the proxy | Each qualified route completes one streamed tool round trip and final response. Report mocked and live evidence separately. |
| AC-25 | A local-only task, an unauthorized region or a mismatched profile | Attempt hosted dispatch or fallback | No upstream request, credential disclosure or model switch. Return a bounded policy reason. |
| AC-26 | A fragmented call, malformed arguments, quota rejection and a cancelled stream | Replay the transport cases | Execute the complete call once, no partial side effect, no silent rerouting and no reasoning in the projection. |
| AC-27 | A GPT release and a new revision, adapter or GLM destination | Resolve the previous qualification | Deny inherited eligibility. Run a new paired comparison with the destination as solver. |
| AC-28 | A hosted response with overlapping token counters and another without usage | Reconcile cost and evaluate promotion | Count each billable unit once, hold missing usage and mark hidden hardware metrics unavailable. |
| AC-29 | A standalone client with no learner | Run five family prompts, then an ambiguous task | Each request gets its own workflow, ambiguous input gets general guidance and tools remain within operator permissions. |
| AC-30 | An assignment with constrained resources | Change family or supply a local override, then test matching and absent signals | Reject overrides and mismatches before dispatch. Only eligible resources enter the request. |
| AC-31 | A local output contract | Return invalid JSON twice, request a tool during correction or reuse a stale output | Stop incomplete within the original budget. No tool executes during correction and no verified verdict is issued. |

## 12. Risks, decisions and open points

- **D-2.** Prefer reproducible failures over speculative learning. Aggregate-only feedback loses rare cases and can reflect traffic mix. Keep small cells on the verified baseline and log insufficient evidence.
- **D-3.** An editor can overfit public tests or inject behavior. Constrain the automatic diff, isolate credentials, rotate holdouts and bound study spend. Canary rollback cannot undo previous external actions.
- **D-4.** Treat model and checker drift as a new evaluation identity. Deploy lessons per compatible profile. Never claim improvement for any solver from upstream maxima or runtime unit tests.
- **D-5. Enterprise Internal Qualification (owner decision, 2026-12-19).** An approved independent enterprise suite may qualify a release for a scoped canary when an external benchmark is unavailable or inapplicable. Require security, deterministic tests, independent holdout, regression, risk review and monitored rollout. Preserve official failures and label internal results separately. See FR-EVL-05..08 and FR-REL-07.
- **D-6. Primary solver choice (owner decision, 2026-12-19).** Lightweight describes the client footprint. Model selection spans local and frontier services. D-5 governs benchmark evidence only and cannot waive route authorization or capability qualification.
- **D-7. In-process adaptation (owner decision, 2026-12-19).** Integrate selection and local checks into the existing Rust client. A separate local host is unnecessary. Keep centralized learning and offline Harness² recursion outside the production binary. Matching rules, context thresholds and CLI syntax are **(author's call)**.
- **Q-1.** Before paid activation, register approved model routes, device limits, scope budgets, minimum effects and evaluation sample sizes. Without them, allow only preapproved local fixtures and observation where authorized.
- **Q-2.** Confirm licensed datasets, jurisdiction and authorized approvers per deployment. Unresolved rights block use of the affected dataset. Apply D-5 only to independently permitted evidence. No automatic cross-tenant transfer.
- **Left to the builder.** Choose physical table names, compatible queue client, renderer, isolated browser runner and tokenizer library. Preserve the logical keys, evidence restrictions and tests above.

## 13. Reference map

- [S] [SPEC-AGSBX-001 v1.0](../source-code-understanding/2026-12-07-agentic-sandbox-design.en.md) FR-SBX-03..13, FR-BRG-01..06, FR-LLM-02, FR-EVT-04, FR-ART, FR-SCAN and FR-RET. [SPEC-CWIKI-001-AG v1.2](../code-wiki/2026-12-14-code-wiki-agentic-pipeline.en.md) FR-ISO, FR-BRG and FR-AGT supply isolation and fencing precedents.
- [R] [Rust client](../../rust-lightweight-agent/src/) at workspace commit fa77ce75849728dc0d04408957a44635466a08cf8a5a9f3a85e9d698bb75d470. See src/wire.rs, src/harness.rs, tests/hooks.rs, tests/code_tools.rs and tests/harness_e2e.rs. These are integration points, not evidence that ACHL exists.
- [H] [Harness² core](https://github.com/google-research/harness2/tree/6868817518876de8fd170c6a8354daca273b6191/harness2/core) recursion.py, selection.py, schedule.py, library.py and runmark.py. [Benchmark guide](https://github.com/google-research/harness2/blob/6868817518876de8fd170c6a8354daca273b6191/docs/BENCHMARKS.md).
- [SPEC-LAGENT-001-H2 v1.1](2026-12-19-harness2-comparison.en.md) supplies the comparative study and prior Windows test limits. For ACHL, §§1, 5 and 8 supersede any broader production evidence or retention proposals in that study. No live local or frontier model, paid benchmark or deployed sandbox result is claimed.
