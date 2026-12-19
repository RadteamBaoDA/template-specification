# ACHL learning service for the agent sample

| Field | Value |
|---|---|
| Document ID | SPEC-ACHLSVC-001 |
| Version | 0.3 |
| Date | 2026-12-19 |
| Audience | Sample BE, learner, evaluation and platform engineers |
| Language | English (normative) |
| Status | Draft for owner review |
| Change note | v0.3 also adds the output secret/PII scan in the checker sandbox: detect-secrets, rule-based PII for English, Vietnamese and Japanese, firecrawl-anydoc local only, all Python, no ML model, measured gates (§7.2, D-12, D-13). |
| Change note | v0.3 adds the owner-approved chat UX: a "verified run" mode in the existing chat, file attachments and downloads, template suggestion, and display-only feedback (§4.4, D-10, D-11). |
| Change note | v0.2 adopts the owner rule that the Rust client in this repo is the only agent runtime and every model call is configured from the database (D-8). Drops official L3 suites. Settles slot sharing, seed catalog, fixture authoring, study mapping, contract-driver placement, route-policy ownership and checker egress. Records the source of each decision. |
| Change note | v0.1 defines the BE one-shot run, numeric projection, learner service on unmodified Harness² `6868817`, release registry, canary and rollback for `sample-code/`. |

## 0. Conventions

MUST, SHOULD and MAY follow RFC 2119. This document implements the platform half of [SPEC-ACHL-001 v1.2](../../../specification/lightweight-agent/2026-12-19-automatic-continuous-harness-learning-design.en.md) (cited as [A]) inside the local sample of [SPEC-ASAMPLE-001](2026-12-19-agent-sample-design.md) (cited as [S]). Its local decisions do not amend [A]. Where they conflict, [A] wins. The Rust client half of [A] (T1–T16 in the [ACHL plan](../../../specification/lightweight-agent/2026-12-19-lightweight-agent-achl-plan.md)) is treated as done and is not changed by this work. Owner decisions are marked **(owner)**. Everything else that goes beyond [A] is **(author's call)** and can be overruled. Paths are repository-relative.

[H] is [Harness²](https://github.com/google-research/harness2/tree/6868817518876de8fd170c6a8354daca273b6191) at `6868817`. [R] is `rust-lightweight-agent/` at the current `main`.

## 1. Intent

The Rust agent can already run a pinned, verified package (`run --rpc --achl-assignment --achl-package`), report numeric metrics and accept one repair. Nothing yet produces those packages, measures the runs or learns from them. The ledger `rust-lightweight-agent/docs/plans/achl-implement-state.md` marks every platform gate (T12–T15) blocked on a "real staging BE/worker". This work builds that BE and worker in `sample-code/`, so the whole loop runs locally: run → check → numeric signal → study with Harness² → qualified release → canary → rollback.

**Goals**

1. A user-facing ACHL run profile in the sample BE: fresh sandbox, pinned release, independent checker, at most one repair, durable receipt.
2. A separate learner service that studies recurring failures with [H] on approved synthetic fixtures, through the BE only.
3. A BE-owned release registry, risk classification, staged canary and automatic rollback, with an admin view.
4. A real contract driver backed by the same modules, so the Rust repo's five Node suites and `achl_lifecycle` pass with `ACHL_REQUIRE_REAL_DRIVER=1`.
5. A rebuilt [H] binding for the Rust solver (the earlier fork `6a489e4` was lost with its worktree).

**Non-goals.** No changes to [R] or the [H] source. No multi-tenant identity beyond the sample's single operator. No PostgreSQL, S3 or Redis: SQLite and a local directory stand in. No official benchmark score from this machine. No model fine-tuning.

**Anti-goals (a failure even if it works).**

- Any user prompt, output, path, tool argument, error string or content hash reaching the learner, a bucket, a log or an editor input ([A] AR-1).
- A sandbox or the learner writing a release, a catalog item or a deployment directly.
- The user path waiting on the learner, or failing when the learner is down ([A] NFR-01, FR-RST-07).
- A mocked or internal-only result counted as an official pass, or a missing grade treated as zero.
- A second copy of a decision engine: each decision has one authoritative implementation (§10).
- Any agent runtime other than [R] (OpenCode, Codex, Claude CLI, Bun, the [H] litellm bridge) or any model route, endpoint or credential that does not come from the sample database (D-8).
- A user receiving 409 because the learner holds the sandbox slot.

## 2. Approaches

| Approach | Shape | Trade-off |
|---|---|---|
| 1. BE monolith, [H] as subprocess | All ACHL logic in the Node app, worker in process | Fewest moving parts. Couples study scheduling to the BE process. |
| **2. Separate learner service (owner)** | BE owns runs, projection, registry and rollout. A Python learner owns studies and qualification, talks to the BE over an internal API | Matches [A] D-1 trust split (learning roles never touch user data) and runs [H] natively on Linux. Costs an internal API, a service token and a second container. |
| 3. Reimplement Propose–Probe–Compose in TypeScript | No Python | Loses [H] compatibility, duplicates research code. Rejected. |

**Harness² placement (author's call, accepted by owner).** No fork. [H] `core/schedule.run_task` and `run_sweep` take duck-typed `adapter=` and `prop=` objects, as [H] `harness2/demo.py` does with `DemoAdapter` and `DemoProposer`. The learner installs [H] pinned at `6868817` unmodified and supplies its own adapter, substrate and proposer. The CLI tuples `BENCHES`, `SUBSTRATES` and `CHANNELS` are bypassed, not edited. [H] is used only as an orchestration library: `BeProposer.call()` replaces the [H] `_opencode` and `_claude_cli` paths, so [H] never starts an agent process. The learner image contains no OpenCode, Bun, Claude CLI, Codex or gcloud, and a learner preflight fails if any is on PATH or if a Vertex or provider credential variable is set (D-8). If a later need truly requires a source change, it goes into a tracked patch file under `sample-code/learner/patches/` applied at image build, never into the read-only `harness2/` clone.

## 3. Architecture

```mermaid
flowchart LR
  subgraph WEB[web · React]
    CH[Chat, existing]
    AD[ACHL admin · UI-01]
    RS[ACHL run result · UI-02]
  end

  subgraph BE[app · Node/Express · trusted]
    API[achl/routes.ts]
    RES[achl/resolve.ts]
    PKG[achl/packages.ts]
    RUN[achl/oneshot.ts]
    BRC[achl/bridge-client.ts]
    CHK[achl/checker.ts]
    RCP[achl/receipt.ts]
    PRJ[achl/projector.ts]
    REL[achl/releases.ts]
    ROL[achl/rollout.ts]
    INT[achl/internal-api.ts]
    PX[proxy.ts, existing]
    SBX[sandbox.ts, existing]
    DB[(SQLite)]
    FS[(data/catalog · data/packages)]
  end

  subgraph SB[disposable agent sandbox · untrusted]
    BR[achl-bridge.py · TLS :8080]
    RA[rust-lightweight-agent run --rpc]
    BR -- stdin/stdout JSONL --> RA
  end

  subgraph CS[disposable checker sandbox · untrusted input]
    CK[checks.mjs · no egress]
  end

  subgraph LN[learner · Python 3.12 · Linux container]
    WK[worker.py]
    H2[[harness2 @6868817, unmodified]]
    AFA[adapter.py]
    RSU[substrate.py]
    BPR[proposer.py]
    CNV[convert.py]
    QF[qualify.py]
    DRV[contract_driver.py]
    WK --> H2 --> AFA & RSU & BPR
    WK --> CNV & QF
  end

  CH & AD & RS --> API
  API --> RUN & REL & ROL
  RUN --> RES --> DB
  RUN --> PKG --> FS
  RUN --> SBX --> SB & CS
  RUN --> BRC -- TLS JSONL --> BR
  RA -- Chat Completions + grant --> PX --> UP[(approved provider)]
  RUN --> CHK --> CK
  RUN --> RCP --> DB
  PRJ & REL & ROL --> DB
  AFA & BPR & WK & QF & CNV -- HTTP + service token --> INT
  INT --> RUN & REL & DB
```

**Trust rules.**

- The agent sandbox sees only its read-only package, assignment file, task inputs, a scoped proxy grant and a writable workspace. No DB, catalog, learner or provider key.
- The checker sandbox sees one output snapshot and the pinned check catalog. No credentials, no egress.
- The learner reaches the BE only through `internal-api`. It never opens SQLite, user artifacts, raw events or session transcripts. It sees thresholded triggers and fixture catalog IDs only ([A] FR-DAT-03).
- The BE owns every authoritative decision: template binding, cell, cohort, budget, risk class, eligibility recheck, deployment compare-and-swap, canary gates, rollback.

## 4. Workflows

### 4.1 A user ACHL run (user path, never waits on learning)

```mermaid
sequenceDiagram
  participant U as Web
  participant B as BE oneshot
  participant R as resolve/releases
  participant S as OpenSandbox
  participant G as bridge + Rust
  participant P as proxy
  participant C as checker sandbox
  participant D as SQLite

  U->>B: POST /api/achl/runs {conversationId, templateId, params, fileIds, providerId}
  B->>R: bind template, cell, cohort, release (FR-RUN-05, FR-REL-06)
  R->>D: INSERT assignment before dispatch (FR-REL-05)
  B->>S: fresh sandbox, upload package (read-only) + assignment + inputs
  B->>G: TLS connect, auth, launch, prompt p1
  G->>P: model turns under a scoped grant and budget
  G-->>B: events with bridge seq (dedupe, contiguous ack)
  G-->>B: agent_end, then get_state (achlMetrics)
  B->>S: fetch output snapshot v1 (digest, kept on host)
  B->>C: snapshot v1 + required check IDs
  C-->>B: pass, fail or unavailable per ID
  opt recoverable fail and budget left
    B->>G: prompt p1-r1 with permitted findings only
    G-->>B: agent_end
    B->>C: snapshot v2, rerun every mandatory check
  end
  B->>D: one tx: receipt + projection + outbox (row lock, fence)
  B->>S: revoke grant, delete sandboxes, retry until absence confirmed
  B-->>U: verified, incomplete, failed or cancelled (UI-02)
```

Rules:

- Repair acceptance follows [A] FR-RST-06 and FR-RST-08: v2 must fix the failure and pass all mandatory checks. Otherwise the user gets v1 marked `incomplete`. v1 stays on the host outside sandbox writes.
- A projection that fails validation never blocks the user result. The BE records a collection gap without the payload ([A] FR-RUN-03).
- Kill, expiry, cancel or a lost fence stops model calls and deletes the sandboxes without waiting for upload ([A] FR-RUN-04). A late result from an old generation is rejected.
- Two slots **(author's call, [A] FR-LRN-06)**. The existing [S] `active_slot` stays the user slot: chat sessions and user ACHL runs. A new `learning_slot` serves eval rollouts, sweeps and editor sessions, one at a time, queued. The learner never holds the user slot, so it never causes a 409 for a user. Each run's checker sandbox is a short extra allocation owned by that run. Emergency disable (§11) frees the learning slot by cancelling its holder.

### 4.2 Learning (asynchronous)

```mermaid
sequenceDiagram
  participant PR as BE projector
  participant D as SQLite
  participant W as learner worker
  participant H as harness2 core
  participant I as BE internal-api
  participant O as BE oneshot (eval)

  PR->>D: outbox → bucket(cell, release, cohort, origin, day, code, outcome) + processed marker, one tx
  W->>I: GET /internal/achl/triggers
  I-->>W: [{studyKey, cellRef, code, fixtureIds}] (thresholded, no user data)
  W->>I: POST /internal/achl/studies (lease; BE checks budget, one study per cell)
  W->>I: reproduce: baseline rollouts on the code's fixtures
  alt not reproduced
    W->>I: PATCH study unreproduced (stop)
  else reproduced
    Note over W: cheap arms first: visible / deferred tools, one workflow, repair (FR-LRN-03)
    W->>H: run_task(adapter=AchlFixtureAdapter, prop=BeProposer, k=1)
    H->>W: adapter.execute(task, harness_dir, run_id)
    W->>I: POST /internal/achl/rollouts {package from tree, fixtureId, profile}
    I->>O: fresh sandbox, eval grant, same pinned solver
    O-->>W: deliverables, bounded trajectory, checker verdicts
    H->>W: prop.call(propose, compose, select, experience)
    W->>I: POST /internal/achl/editor-sessions {context tar}
    I->>O: Rust in plain mode, editor grant, file tools only
    O-->>W: edited tree + reply text
    H-->>W: frozen candidate tree + library entry
    W->>W: convert.py tree → catalog items; qualify.py L1, L2 holdout, L3 states
    W->>I: POST /internal/achl/candidates {items, lesson, evaluationId, verdicts}
    I->>I: BE classifies risk, rechecks gates, creates release
  end
```

### 4.3 Release, canary and rollback (BE)

```mermaid
stateDiagram-v2
  [*] --> Candidate: POST /internal/achl/candidates
  Candidate --> Evaluating
  Evaluating --> Rejected: known failure or external FAIL
  Evaluating --> Held: missing or incomplete evidence
  Evaluating --> Review: R2
  Evaluating --> Canary: R0 or R1, L0–L2 pass, D-5 allows
  Review --> Canary: admin approve (UI-01)
  Review --> Rejected
  Canary --> Stable: 5 → 20 → 50 → 100 %, gates per stage
  Canary --> Suspended: isolation breach, decline > 3 points, missing monitoring
  Stable --> Suspended
  Stable --> Retired
  Held --> Evaluating: new independent evidence
```

### 4.4 User experience in the chat (owner, D-10)

The verified run is a mode of the existing chat screen. Normal chat behaviour stays unchanged ([A] AR-3).

```
┌ Chat ──────────────────────────────────────────────────────────┐
│ User: Tổng hợp doanh thu quý 4 từ file này                     │
│ ⓘ Việc này khớp mẫu "Office · Tổng hợp workbook".              │
│   [Chạy có kiểm chứng]  [Chat thường]                          │
│ ▸ Đang chạy có kiểm chứng · Office · release office-17         │
│   sandbox → agent → kiểm tra (3 mục) → sửa 1 lần → kiểm lại    │
│ ✅ Đã kiểm chứng: mở được file · đủ 4 sheet nguồn · tổng khớp │
│    📎 bao-cao-q4.xlsx  [Tải về]          👍 👎                 │
│ ⚠ Chưa hoàn tất: thiếu sheet "Refunds" (office.coverage)       │
│    📎 bản nháp  [Tải về]   Kiểm tra chỉ chứng minh cấu trúc   │
├────────────────────────────────────────────────────────────────┤
│ [📎 Đính kèm]  Mẫu: [Office · Tổng hợp workbook ▾]   [Gửi]    │
└────────────────────────────────────────────────────────────────┘
```

- **Entry.** The composer has a template picker listing the enabled templates. Picking one and sending starts a verified run. With no template, the message goes to normal chat: unverified and outside learning ([A] FR-RUN-05).
- **Suggestion.** For a free-text message with attachments, `suggest.ts` matches the message and file types against per-template keyword and extension rules. Matching is deterministic and makes no model call **(author's call)**. A match shows the ⓘ prompt. The run starts only on the user's click. Ambiguous or no match: no prompt.
- **Inputs.** Attachments upload first (`POST /api/achl/files`), and the run references file IDs. The BE validates each file against the template's permitted source types before dispatch.
- **Progress.** The run streams stage events into the same conversation: provisioning, agent, checks, repair, recheck. It reuses the existing SSE path.
- **Result (UI-02).** The result card shows verified, incomplete, failed or cancelled, with the authorized findings per check, the release ID and downloadable outputs. Wording never claims business or legal correctness from mechanical checks.
- **Follow-up.** The next message in the same conversation starts a new verified run in a fresh sandbox. The user may attach earlier outputs as new inputs. The agent carries no memory between runs.
- **Feedback (D-11).** 👍 / 👎 with one reason from a fixed list (`wrong_result`, `missing_part`, `bad_format`, `other`). There is no free text. Feedback is stored as a counter per cell and release. It never triggers a study or affects canary gates. Admin flags a cell when 👎 is high while the checker passes, as "checker may be missing a check: add a fixture".

`rollout.ts` runs on a timer, evaluates each canary against the contemporaneous stable of the same cell ([A] FR-REL-03, FR-REL-05), and moves the deployment with a compare-and-swap on `revision`. A revert takes effect on the next assignment. Isolation or capability violations suspend immediately and fence active attempts ([A] FR-REL-04).

## 5. Where learning data comes from

Under approach A **(owner)** the agent never sends task content to learning. Three sources, each with one job.

| Source | Answers | Content kept | Feeds |
|---|---|---|---|
| ① User ACHL runs | Which cell fails, with which code, how often | Numeric projection only | Production buckets |
| ② Fixture catalog rollouts | How to fix it | Full trajectory, deliverables and verdicts (synthetic) | [H] studies, qualification |
| ③ Scheduled baseline sweep **(owner)** | Same as ①, for cold start and low traffic | Numeric projection only | Eval buckets (`origin=eval`), may trigger a study |

### 5.1 The projection ([A] FR-DAT-01..02)

The BE builds it. Model self-assessment is ignored.

| Field | Source |
|---|---|
| `outcome` | Checker verdicts and terminal state: verified, incomplete, failed, cancelled, expired, killed |
| `code` | First failed mandatory check in catalog order, mapped through `achl_check_code` (for example `office.coverage` → `OFFICE_COVERAGE`), or a terminal code: `CAPACITY`, `INVALID_TOOL`, `TIMEOUT`, `POLICY_DENIED`, `PROVIDER_ERROR`, `CHECK_UNAVAILABLE`, `UNKNOWN`. `OK` on success |
| `firstCode` | Failure code before a successful repair |
| `turns`, `toolCalls`, `invalidCalls`, `repairs` | [R] `get_state` → `AchlRunMetrics` |
| `inputTokens`, `outputTokens` | Proxy meter, authoritative. Missing means unknown, never zero |
| `durationMs` | BE clock |

Validation uses a closed schema: unknown fields, strings outside the fixed enumerations, negative, non-finite or over-ceiling numbers are rejected and logged as a gap without the payload. Only quality codes (check-derived) can trigger a study. Infrastructure codes stay in separate denominators.

### 5.2 Fixture catalog

A fixture is a runnable task: prompt, input files, required checks and the private expected properties the checker uses. It is not an output snapshot.

- The T10 entries in `rust-lightweight-agent/benchmarks/achl/fixtures.json` are finished outputs marked positive or negative. They stay as the checker's calibration set: every checker change must still pass on all ten. They are not study tasks.
- The builder writes the initial runnable tasks: per family, a prompt, the input files, required checks and a generator. Office seeds include the hidden-refunds workbook and the derived-total counterexample from T13. Seeds load with status `approved` and origin `seed`, are listed in admin and can be revoked by the operator **(author's call)**. Operator-added fixtures start `draft` and count only after approval in admin.
- Each fixture row carries family, failure codes it reproduces, related-task group, split (`dev` or `holdout`), revision and content digest. Groups never cross splits ([A] FR-EVL-01).
- A deterministic generator per family produces seeded variants (different sheet sets, clause positions, test layouts) so that L2 has enough independent groups. Generator code and seeds are versioned. Generated content is synthetic by construction **(author's call)**.
- New fixtures come from the operator through the admin view. The learner never creates fixtures and never sees production content. A code with no fixture shows "needs fixture" in admin and cannot be learned.

### 5.3 Thresholds

[A] pilot defaults (7 complete UTC days, ≥ 100 eligible, ≥ 10 occurrences, ≥ 5 %) apply to production. A `local` threshold profile (for example 10 / 3 / 5 %, short canary stages) is allowed for the sample **(owner)**. The admin view and every decision record carry the active profile name. Local-profile evidence can never mark a cell production-eligible.

## 6. Where learned improvements live and how the agent gets them

### 6.1 Three tiers

```mermaid
flowchart TB
  subgraph T1[Tier 1 · research scratch · learner volume]
    RUNS[runs/study-id/ · trees, probes, compositions, fixture trajectories]
    LIB[library/cell-ref/ · H INDEX.md and EXPERIENCE.md]
  end
  subgraph T2[Tier 2 · candidate · learner → BE]
    CONV[convert.py: tree c1..c8 → catalog items]
  end
  subgraph T3[Tier 3 · source of truth · BE]
    CAT[(achl_catalog_item)]
    BLOB[(data/catalog/sha256)]
    LES[(achl_lesson)]
    RELS[(achl_release)]
    PKG[(data/packages/digest/)]
    DEP[(achl_deployment)]
  end
  RUNS --> LIB --> CONV
  CONV -- POST /internal/achl/candidates --> CAT & LES
  CAT --> BLOB
  CAT & LES --> RELS --> PKG
  RELS --> DEP
```

Tier 1 is per cell: the [H] `library_root` is `library/<cellRef>/`, so experience never crosses cells. It holds synthetic fixture material only and is never read by an agent. Retention follows [A] FR-DAT-05.

### 6.2 Mapping [H] components to the package

`convert.py` proposes. The BE classifies and decides ([A] FR-REL-01, FR-REL-07).

| [H] component | Package field / catalog kind | Risk class |
|---|---|---|
| `skills/<x>/SKILL.md` | `skill` (kind `skill`) | R1 if an existing approved fragment, R2 if new text |
| Lesson from `EXPERIENCE.md` (cue, lesson, evidence, confidence) | `lesson` (kind `lesson`) with `profile`, `language`, `triggers`; metadata row in `achl_lesson` | R1 / R2 |
| `systemprompt.md` | `prompt` (kind `prompt`) | R1 / R2 |
| `tool_descriptions/tool_guidance.md` | `active` / `deferred` lists, narrowing only | R0 |
| Context, turn and tool limits | `limits` within approved bounds | R0 |
| `guardrails.md` | Not packaged. Host rules stay outside the editable surface | rejected |
| `scripts/`, `plugin/`, `sub_agents/`, any executable | Not packaged | R3, rejected |
| `LongTermMEMORY.md` | Not packaged (no cross-run memory) | rejected |

Unknown diffs hold. Catalog items are immutable: an edit is a new `id@version`. Revoking an item suspends every release that references it.

**Seed catalog and baseline (author's call).** The builder writes, per family, one baseline prompt fragment, two alternative workflow skills (for example office: `workbook-enumerate@1` and `workbook-reconcile@1`), the full and narrowed tool lists and default limits. All load as `approved`. The first stable release of each cell is built from them. A cheap arm that switches to the other approved skill or narrows tools yields R0/R1 and can reach canary automatically. Text written by the editor is new text, so it is R2 and needs admin approval before canary.

### 6.3 How the agent receives them

```mermaid
sequenceDiagram
  participant B as BE resolve.ts
  participant D as SQLite + data/
  participant S as fresh sandbox
  participant R as Rust agent

  B->>D: cell key → deployment → canary (cohort bucket) or stable digest
  B->>D: reject revoked or incompatible, recheck revision
  B->>S: upload data/packages/digest/ → /achl/package (read-only to the agent user)
  B->>S: write /achl/assignment.json: binding, expiry, packageDigest, catalog entries (path, bytes, sha256, profile, language, triggers), contract, route, allowedTools, limits
  S->>R: bridge starts run --rpc --achl-assignment /achl/assignment.json --achl-package /achl/package
  R->>R: load_launch recomputes every digest, rejects any mismatch
  R->>R: trusted_sections: host guardrails → task contract → workflow skill → ≤ 1 matching lesson
  R->>R: tools = active ∩ permissions, deferred via tool_search
  Note over R: no write-back; sandbox destroyed after receipt
```

The Rust side already implements this path ([R] `src/achl.rs::load_launch`, `CatalogEntry`, `src/agent/prompt.rs` trusted sections). The BE's job is to emit a manifest and assignment that pass it. The assignment's catalog list is the trust anchor, never the package.

A lesson is bound to one profile. Reuse on another solver requires a fresh study on that solver ([A] AC-27).

## 7. BE components (`sample-code/app/achl/`)

| Module | Owns |
|---|---|
| `routes.ts` | `POST /api/achl/runs`, `GET /api/achl/runs/:id`, SSE progress (reuses `events.ts`), admin routes under `/api/achl/admin/*` with separate view, pause, approve and rollback privileges (UI-01) |
| `files.ts` | Upload and download: per-template type allowlist checked by magic bytes, size and count limits, archive and macro refusal, sanitized names, content-addressed storage under `data/files/`, owner-only download, deletion at the [S] retention limit. Files never reach the learner. The structural checks protect the checker and BE parsers from hostile content ([A] FR-SCP-03). Output files are downloadable only with scan status `clean`, or `pii_warn` after the user confirms. `secret_blocked` and `scan_failed` need an admin release (§7.2) |
| `suggest.ts` | Deterministic template suggestion (§4.4) |
| `feedback.ts` | Fixed-enum feedback counters per cell and release |
| `templates.ts` | Versioned task templates: family, deliverables, permitted sources, required checks, tool ceiling, output contract. Seeded for five families |
| `resolve.ts` | Cell key, cohort bucket from run ID and deployment salt, release resolution order ([A] FR-REL-06), assignment ledger |
| `packages.ts` | Build manifest and package directory from catalog items, content-addressed storage, assignment file generation |
| `bridge-client.ts` | TLS JSONL client for `achl-bridge.py`; contiguous ack, dedupe by (binding, seq), reconnect within lease |
| `oneshot.ts` | Run state machine: lease, generation, epoch, fence; provision, launch, prompt, terminal, snapshot, check, repair, receipt, teardown. Also serves eval rollouts and editor sessions for the learner |
| `checker.ts` | Provision the checker sandbox, upload snapshot and pinned `checks.mjs`, collect verdicts, map to codes |
| `receipt.ts` | Single transaction for receipt, projection and outbox; idempotency marker; collection gaps |
| `projector.ts` | Outbox consumer, bucket upsert with processed marker in one tx, fixed histograms; rescan of pending rows |
| `triggers.ts` | [A] FR-LRN-01 window, thresholds per profile, ranking, one study per cell, canary suppression |
| `budget.ts` | Per-scope study budgets; charges from proxy meter by grant purpose; no budget means no paid work |
| `releases.ts` | Catalog, lesson metadata, release creation, risk classification (single implementation), eligibility recheck, deployment CAS, audit |
| `rollout.ts` | Canary stage gates, revert, suspend, emergency disable |
| `internal-api.ts` | Separate listener for the learner (§9) |
| `routes-policy.ts` | Model route qualification and policy, used by `proxy.ts`: profile and revision binding, capability match, drift, local-only and region rules, quota and interruption handling, usage reconciliation without double counting ([A] FR-MDL-02..05, AC-24..28). Single owner of `negative_route` decisions |
| `model-roles.ts` | Maps `solver`, `editor` and `selector` to rows of the existing `providers` table (D-8) |
| `retention.ts` | 7 / 30 / 90-day ceilings, erasure invalidation ([A] FR-DAT-05) |

Existing modules reused: `sandbox.ts` (create, upload, delete, reconcile), `proxy.ts` (grants gain a `purpose`: `run`, `eval`, `editor`, plus `studyId`), `events.ts`, `store.ts` (migrations), `config.ts`.

### 7.1 Sandbox bridge (`sample-code/deploy/achl-bridge.py`)

Python 3 standard library only, because the base image has `python3` and no Node, and [R] stays unchanged **(author's call)**. Baked into a new image layer `deploy/Dockerfile.achl` on top of `agent-sample-rust:local` (and the bench image for office and web families).

- Listens on 8080 with the run's TLS material (reuse `generateRunTls`). First frame must carry the per-run token. One connection at a time.
- `launch`: checks `/achl/assignment.json` and `/achl/package` exist, then spawns `rust-lightweight-agent run --rpc --achl-assignment … --achl-package …` with a scrubbed environment (proxy URL and grant only). Mode `editor` spawns plain `run --rpc` with `--tools read,write,edit,ls,find,grep`, explicit non-bypass permissions and the workspace as `--cwd`.
- `rpc`: forwards only `prompt`, `get_state`, `get_context_breakdown`, `abort`. Everything else is refused at the bridge as well as in [R].
- Relays child stdout lines with a bridge sequence number. Never interprets content.
- `snapshot`: returns a tar of the output directory in bounded chunks with sha256. Refuses symlinks and paths outside the workspace.
- On disconnect it keeps the child until the lease expiry so the BE can reattach. On lease expiry it kills the child.

### 7.2 Output scan (SPEC-AGSBX-001 FR-SCAN-01..06, owner D-12)

The scan runs in the same disposable checker sandbox, after the checks, on every output version: the snapshot accepted for the user and any repaired version. No separate scanner service is added. The checker image (`deploy/Dockerfile.checker`) adds:

| Step | Tool | Rule |
|---|---|---|
| Text extraction | `firecrawl-anydoc` (MIT, `anydoc.to_markdown`) for Word, Excel, PowerPoint, OpenDocument, RTF, EPUB, CSV and text PDF. Plain text and code read directly | Local only. Never pass `ocr="hosted"`. `FIRECRAWL_API_KEY` and `FIRECRAWL_API_URL` must be unset (the scan script refuses to start otherwise), and the sandbox has no egress. `NeedsOcr` or any extraction error → `scan_failed`. Extracted text over 50 MiB → `scan_failed` |
| Secrets | `detect-secrets` (Yelp, Apache-2.0, Python). Pattern plugins (AWS, private key, JWT, GitHub, Slack, Stripe, Basic Auth, Azure storage) and the keyword detector run on everything. Custom regex plugins cover `sk-…`, `sk-ant-…` and `AIza…` keys. High-entropy plugins run on raw code and config files only, never on text extracted from documents, where prose, product codes and IDs produce noise. `base64_limit` and `hex_limit` are tuned on the secret corpus and pinned. Default heuristic filters stay on. No Go binary is installed (owner) | Any finding → `secret_blocked` |
| PII | `deploy/checker/pii_rules.py`: plain Python, standard library only, no model and no Presidio (Presidio loads a spaCy model even when it runs only regex recognizers) (owner D-13). Rules: email, URL, credit card (Luhn), IBAN (mod 97), Vietnamese CCCD (12 digits, province prefix 001–096), Vietnamese and Japanese phone formats, Japanese My Number (12 digits, check digit), Japanese postal code (〒 and `NNN-NNNN`). A number-only match counts only when it passes its checksum, or when a context word appears within the same line or the previous line. Context words exist in English, Vietnamese and Japanese, for example "CCCD", "căn cước", "số điện thoại", "マイナンバー", "個人番号", "電話", "phone", "ID number" | Findings → `pii_warn` |
| Language tag | Per paragraph, by script. Hiragana, Katakana or Kanji → `ja`. Vietnamese-specific letters or tone marks → `vi`. Otherwise `en`. The tag is reported with each finding. All rules run on every paragraph | – |

**Deferred (owner D-13): person and place names.** They need an NER model, so v1 does not detect them, and the result card says "names not checked". A later phase may add per-language NER: EN spaCy `en_core_web_lg`, JA GiNZA, VI `undertheseanlp/vietnamese-ner-v1.4.0a2` (license to be confirmed). It will plug in behind the same status values.

**Measured, not assumed.** `deploy/checker/scan-corpus/` holds labelled synthetic text per language. Generators produce ID numbers with valid and invalid checksums, along with surrounding sentences with and without context words. It also holds a secret corpus: planted keys plus hard negatives (UUIDs, hashes, base64 images, spreadsheet IDs). A test in the checker image reports precision and recall per rule and language.

| Gate | Threshold |
|---|---|
| PII rules, recall | ≥ 0.99 per rule and language |
| PII rules, precision on hard negatives (order numbers, dates, prices, invalid checksums) | ≥ 0.95 |
| Secrets, recall | Every planted key found |

The measured numbers are recorded in the README. A false secret costs one admin release, so tuning favours recall.

- Status per output version: `pending` → `clean`, `pii_warn`, `secret_blocked` or `scan_failed`. While `pending`, download is disabled.
- Stored with the file: entity type, count and location ranges only, never the matched values (FR-SCAN-06). Scan results are user-facing data and never enter learning.
- `secret_blocked` allows an owner preview with findings masked. Download needs an admin release in the ACHL admin view, which is audited.
- A scan problem never changes the check verdict. A run can be `verified` and still `secret_blocked` for download. [A] FR-RST-08: a scan that blocks release keeps the run from being reported as a deliverable success to the user. The card shows both states.
- Tool versions are pinned in the image and recorded with each scan result.

### 7.3 Data model (SQLite, additive migrations)

All new tables are independent. Existing `sessions` gains nullable `profile` and `achl_run_id` so ACHL runs reuse the slot, events and SSE ([A] FR-DAT-04).

| Table | Key | Purpose |
|---|---|---|
| `achl_template` | id, revision | Frozen task contracts |
| `achl_check_code` | check_id | Check ID → error code, catalog order |
| `achl_fixture` | id, revision | Family, codes, group, split, digest, generator seed |
| `achl_catalog_item` | id@version | Kind, sha256, bytes, profile, language, triggers, status, origin study |
| `achl_lesson` | catalog item | Cue, changed component, observed effect, counterexample, fixture refs, compatible profile |
| `achl_release` | digest | Parent, cell, manifest, item IDs, risk class, status, study, evaluation |
| `achl_deployment` | cell | Revision, stable, candidate, cohort salt, percent, stage start, previous stable, policy, threshold profile |
| `achl_assignment` | run ID | Cell, release, arm, bucket, origin (`user`, `eval`, `sweep`, `synthetic_traffic`), assigned at |
| `achl_run` | run ID, attempt | Generation, epoch, lease, sandbox IDs, snapshot digests, terminal state |
| `achl_receipt` | run ID | Accepted attempt, outcome, code, first code, projection, idempotency marker |
| `achl_outbox` | id | Receipt ref, processed at |
| `achl_gap` | id | Collection gaps, reason code only |
| `achl_bucket` | cell, release, cohort, origin, day, code, outcome | Counts, usage-known denominators, sums, histograms, revision |
| `achl_study` | cell, parent, code, window end, fixture revision | Lease, status, seed, split, spend |
| `achl_budget`, `achl_charge` | scope / study, kind | Ceilings and charges for solver, editor, judge |
| `achl_evaluation` | study, arm, fixture, seed, attempt | Pinned identities, verdicts, costs, score status, accepted flag |
| `achl_suite_result` | suite, cell, candidate | PASS, FAIL, BLOCKED_LICENSE, BLOCKED_INFRA, UNSUPPORTED_DOMAIN, MISSING, proof, retries |
| `achl_audit` | id | Append-only decisions: actor or policy, reasons, digests, revision |
| `achl_route` | provider ID, route revision | Qualified capabilities, local-only flag, region, conservative token bound, qualification status per family |
| `achl_model_role` | role | `editor` / `selector` → `providers.id`, set in admin. The solver of a user run is the provider the user picks; the solver of a study is the cell's pinned profile |
| `learning_slot` | singleton | Holder of the learning sandbox slot |
| `achl_file` | id | Owner, conversation, role (`input` or `output`), run ID, sha256, size, type, scan status, scan findings (type, count, ranges), scanner versions, released by, created, expires. Learning roles have no access |
| `achl_feedback` | run ID | Vote, reason enum. Aggregated into a daily counter per cell and release |

The cell key is an opaque hash of scope, family, template revision, language, profile, image and policy. Every learning table carries `scope`. The sample UI has one scope (`local`), but buckets, triggers and studies are keyed and isolated by scope, so multi-scope contract cases run against the same code. The profile is the provider ID, model ID and route revision.

**Model calls (D-8, owner).** Every model call in the system, whether solver, editor or selector, goes through `proxy.ts`. The proxy takes the endpoint, model and encrypted key from the `providers` row bound to the grant, and the route rules from `achl_route`. No other component holds a model endpoint or credential. The sandbox gets only the proxy URL and a scoped grant. The learner names a role or a study, never a provider.

## 8. Learner service (`sample-code/learner/`)

```
sample-code/learner/
  pyproject.toml          harness2 @ git+https://github.com/google-research/harness2@6868817…
  Dockerfile              python:3.12-slim, non-root, no Docker socket, no provider keys
  achl_learner/
    worker.py             poll triggers, lease studies, run arms, submit candidates
    adapter.py            AchlFixtureAdapter (BenchmarkAdapter)
    substrate.py          RustAgentSubstrate (Substrate)
    proposer.py           BeProposer (Proposer subclass)
    convert.py            tree → catalog items + lesson metadata
    qualify.py            L0–L3, D-5 decision table, paired cluster bootstrap (stdlib only, no [H] import)
    beclient.py           internal API client
    contract_driver.py    JSONL entry for study and qualification cases
  tests/
```

- **`AchlFixtureAdapter`** implements [H] `BenchmarkAdapter`: `tasks()` lists fixtures by split, `domain_of` returns the family, `task_prompt` and `task_files` come from the catalog, `execute` calls `POST /internal/achl/rollouts`, `score` returns the checker verdict mapped to a number with ungraded kept as `None` ([H] valid-zero semantics). `leak_globs` cover expected outputs. [H] requires `BenchSpec.channels` to name a kind from its fixed list. The learner fills it with a placeholder that `BeProposer` ignores. No OpenCode process is started, and no OpenCode install exists.
- **`RustAgentSubstrate`** implements [H] `Substrate`. `surface()` declares the editable c1..c8 tree limited to the convertible components of §6.2. `materialise()` turns a tree into a package draft (manifest + files) whose fingerprint is the [H] source-tree digest. `execute()` is driven by the adapter. `read_trajectory()` renders the bounded trajectory returned by the BE.
- **`BeProposer`** subclasses [H] `Proposer` and overrides `call()`: it uploads `context_dir`, asks the BE for an editor session, and returns a `Reply` with the harvested workspace, as `DemoProposer` does. Retries and cost come from the BE charge records.
- **Official suites (L3) are out of scope (D-8).** The upstream JobBench, LAB and WorkBuddy adapters depend on OpenCode runners and Vertex or litellm judges. The suite registry lists them as `UNSUPPORTED_DOMAIN` by policy for every sample cell. Each cell therefore registers the internal suite (§5.2), and every release is labelled `internal_only` ([A] FR-EVL-05, FR-EVL-08). No official score or coverage is ever recorded.
- **Study mapping onto [H] (author's call).** A study calls [H] `run_domain` with domain = family. Its tasks are the triggering code's `dev` fixtures, in catalog order. It uses `library_root = library/<cellRef>/`, k = 1 and mode `parallel`. Sequential mode or k = 2 runs only if the study budget covers it ([A] FR-LRN-05). The candidate is the tree adopted on the last task of the domain run, together with the library lessons from that run. If [H] abstains or a tree fails validation, the result is "no candidate". The candidate is then judged on `holdout` fixtures only, never on the fixtures that produced it.
- **Editor sessions (D-6, owner).** Each `BeProposer.call()` runs in one disposable sandbox on the learning slot. The Rust client runs in plain mode with file tools only (`read`, `write`, `edit`, `ls`, `find`, `grep`), no shell and no network except the proxy. It uses an `editor` grant on the `achl_model_role` editor provider. Editor charges go to the study budget. Editor sessions run only after the cheap arms fail to clear the code.
- **Selection.** The reference arm keeps [H] finals-only selection. The product arm always keeps the baseline and may abstain ([A] FR-LRN-05, AC-10).

## 9. Internal API (`internal-api.ts`)

Separate listener on `127.0.0.1:${AGENT_LEARNER_PORT}` (the app and learner both run with `network_mode: host` inside the Docker VM, so loopback is not reachable by sandboxes, which only reach the proxy). Bearer service token from `AGENT_LEARNER_TOKEN`, distinct from the operator token. Every request is audited.

| Method and path | Purpose |
|---|---|
| `GET /internal/achl/triggers` | Thresholded triggers with opaque `cellRef`, code, fixture IDs |
| `POST /internal/achl/studies` | Lease a study; BE enforces budget, one per cell, canary suppression |
| `PATCH /internal/achl/studies/:id` | Heartbeat, status (`reproduced`, `unreproduced`, `failed`, `done`) |
| `POST /internal/achl/rollouts` | Run one fixture with a package draft or a release digest; returns deliverables, bounded trajectory, verdicts, metrics, charge |
| `POST /internal/achl/editor-sessions` | Run one editor session on an uploaded context; returns harvested tree and reply text |
| `GET /internal/achl/fixtures` | Fixture metadata by split (no expected outputs for holdout) |
| `POST /internal/achl/candidates` | Submit catalog items, lesson metadata, evaluation records and suite results; BE classifies and creates the release |
| `POST /internal/achl/evaluations` | Persist an evaluation record with pinned identities |

The learner never receives `cell` internals, scope, run IDs, receipts or user data.

## 10. Decision ownership and the contract driver

Each decision has one implementation:

| Decision | Owner |
|---|---|
| Receipt, fencing, projection validation, buckets, triggers, retention | BE (`receipt.ts`, `projector.ts`, `triggers.ts`, `retention.ts`) |
| Study admission, budget, one study per cell | BE (`triggers.ts`, `budget.ts`) |
| Arm order, reproduction, invalid-edit retry, k breadth/depth | Learner (`worker.py`) |
| D-5 evidence precedence, bootstrap, holdout gates | Learner (`qualify.py`); BE stores the record and rechecks integrity: parent, policy version, evaluation ID, no failed gate |
| Risk class R0–R3 | BE (`releases.ts`) |
| Canary stages, revert, suspend | BE (`rollout.ts`) |

The contract driver is `sample-code/scripts/achl-contract-driver.mjs` (a regular file, so the Rust test library runs it with `node`). It reads [R]'s JSONL protocol (`rust-lightweight-agent/benchmarks/achl/contract-driver-lib.mjs`) and dispatches by operation: `lifecycle_case`, `study_case`, `rollout_case` and `negative_route` to the BE modules over an in-memory SQLite; `qualification_case` and the learner half of `study_case` to `python -m achl_learner.contract_driver`. It reports a pinned `driverRevision` that never starts with `mock-`. Cases carry raw domain inputs, so the driver exercises the real modules rather than echoing expected values.

**Case shapes (author's call).** The driver has a thin adapter per operation that maps case input fields onto module calls. It translates field names only and never reads `expected`. For example, a lifecycle case's `{turns, toolCalls, inputTokens, outputTokens, usageKnown}` feeds the receipt module's metrics argument, and a study case's `tenants[]` become scopes. Any field the modules cannot represent is a design bug to fix in the module, not in the driver.

**Where it runs (author's call).** The Rust contract tests run on the Windows host, with a scrubbed environment and a 15 s timeout. `qualify.py` and the study half of `contract_driver.py` use the Python standard library only and never import [H]. They therefore run on the host's Python 3.12 (`py -3.12` or `python3` on PATH) with no container start. [H] runs only inside the learner container.

## 11. Deployment

`sample-code/deploy/docker-compose.yml` gains:

- `learner` (profile `learn`): built from `learner/Dockerfile`, `network_mode: host`, volume `learner-data`, env `AGENT_LEARNER_URL`, `AGENT_LEARNER_TOKEN`, `ACHL_THRESHOLD_PROFILE`. No Docker socket, no provider keys, no app data volume.
- `agent-achl` build target (profile `build`): `Dockerfile.achl` adding the bridge to the agent and bench images.
- `app`: new env `AGENT_LEARNER_PORT`, `AGENT_LEARNER_TOKEN`, `ACHL_ENABLED` (default off), `ACHL_THRESHOLD_PROFILE`, `ACHL_CHECKER_IMAGE`.

`ACHL_ENABLED=0` is the emergency switch: no adaptive assignments, no studies, no writers; existing receipts stay readable and the pinned baseline package remains usable ([A] NFR-04). A `scripts/achl-sweep.ts` job runs the stable release on the catalog (`origin=eval`). A `scripts/achl-traffic.ts` job submits fixture tasks through the user API for local canary rehearsal (`origin=synthetic_traffic`, labelled in admin).

## 12. Acceptance

| Gate | Evidence |
|---|---|
| Unit and integration | `npm test` in `sample-code/` covers receipt fencing, projection rejection, projector idempotency, triggers, budget, risk classes, CAS races, rollout gates, retention. `pytest` in `learner/` covers adapter, substrate, proposer with a fake BE, convert, qualify |
| Contract | In `rust-lightweight-agent/`: the five Node suites and `cargo test --locked --test achl_lifecycle` pass with `ACHL_CONTRACT_DRIVER=<abs path>/achl-contract-driver.mjs`, `ACHL_REQUIRE_REAL_DRIVER=1`, `ACHL_EXPECTED_DRIVER_REVISION=<pinned>` |
| [H] compatibility | In the learner container: `harness2-demo --output runs/demo --k 2` on unmodified [H] gives 2 tasks and 28 executions; `run_task` with `AchlFixtureAdapter` + a scripted `BeProposer` completes k=1 parallel and sequential on one fixture through a fake BE |
| Live loop (Docker) | With OpenSandbox and one provider configured in the database, one ACHL run per family reaches a receipt. A seeded `OFFICE_COVERAGE` trigger (local profile) produces a study. The study's cheap arm (switch to the other approved workflow) yields an R1 release, which reaches canary automatically and is then rolled back by force. If the cheap arm fails, an editor session yields an R2 candidate that waits in admin review. Every step is visible in admin and audit |
| Single runtime (D-8) | The learner preflight fails when OpenCode, Bun, Claude CLI, Codex or gcloud is present, or when any provider or Vertex credential variable is set. Process audit during a study shows only [R] agent processes in sandboxes. Every model request in the proxy log maps to a `providers` row |
| Privacy (AC-06) | A unique marker is planted in the prompt, an uploaded file name, uploaded file content, tool output and an error. It is absent from the SQLite learning tables, outbox, feedback counters, learner volume, logs and editor inputs |
| Output scan (D-12) | Fixtures produce one output each with a planted fake AWS key, an email plus a CCCD, a scanned-image PDF and a clean file. They yield `secret_blocked`, `pii_warn`, `scan_failed` and `clean`. Stored findings contain no matched value. Download rules hold. Setting `FIRECRAWL_API_KEY` makes the scan refuse to start |
| Chat UX (D-10) | A Playwright test covers: attach a file, accept the suggestion, follow streamed stages, get a verified card with a download. A second message starts a fresh run. A free-text message without a template stays in normal chat and creates no receipt. Feedback changes only the counter |
| Mapping | Every [A] AC-01..28 is listed in the plan with its test or marked out of scope for the sample with a reason |

Reporting keeps mocked, local-profile, internal-only and official results apart. No official score is claimed from this machine.

## 13. Decisions, open points, left to the builder

- **D-1 (owner).** Separate learner service (approach 2). [H] unmodified as a pinned library.
- **D-2 (owner).** Full loop including the user run profile.
- **D-3 (owner).** Scheduled eval sweeps may trigger studies; a `local` threshold profile is allowed and labelled.
- **D-4 (author's call).** The sandbox bridge is written with the Python standard library and Rust stays unchanged. Source: [R] ACHL mode is stdio only and must not open a client port ([A] FR-RST-01). Sandboxes expose only port 8080. The base image has `python3` but no Node. The owner ruled out changes to [R].
- **D-5 (author's call).** The checker runs in a separate disposable sandbox, not in the BE process. That sandbox gets no proxy grant, so the proxy refuses its requests. The existing sandbox firewall blocks everything else. No new network is needed. Source: [A] FR-SCP-03..04 require a clean, isolated checker that treats output as hostile.
- **D-6 (owner, 2026-12-19).** Editor sessions run the [R] client in plain mode with file tools only, in a disposable sandbox on the learning slot (§8). Source: [H] runs its editor through OpenCode or the Claude CLI, and D-8 forbids both.
- **D-7 (author's call).** Each environment profile has one threshold and sample-size configuration, which is stored with every decision. Source: follows from D-3.
- **D-8 (owner, 2026-12-19).** The Rust lightweight client in this repo is the only agent runtime. OpenCode, Codex, Claude CLI and Vertex are not used. Every model call takes its route and credentials from the sample database (`providers`, `achl_route`, `achl_model_role`) through `proxy.ts`. Consequence: official L3 suites are out of scope and all releases are `internal_only`.
- **D-9 (author's call).** There are separate user and learning slots (§4.1). Source: [A] FR-LRN-06 prioritizes production.
- **D-10 (owner, 2026-12-19).** The verified run is a mode in the existing chat. Users pick a template or accept a suggestion, attach files and download outputs (§4.4).
- **D-11 (owner, 2026-12-19).** User feedback is display-only. Correctness comes from the checker. Feedback never triggers learning or gates a release.
- **D-12 (owner, 2026-12-19).** Output secret/PII scan is in the sample. It runs in the checker sandbox with detect-secrets, rule-based PII and firecrawl-anydoc, all Python (detect-secrets replaces gitleaks because no Go binary may be installed; anydoc replaces markitdown, local mode only) (§7.2).
- **D-13 (owner, 2026-12-19).** v1 runs no ML model in the scan. PII detection is rule-based (regex, checksum, context words in English, Vietnamese and Japanese). Person and place names are deferred to a later NER phase.
- **Q-1.** Which providers, editor model and study budget does the owner approve for live studies? Until they are set, only fixtures with a scripted provider run, and the live gates stay blocked.
- **Left to the builder.** Exact table column types, migration naming, histogram bucket edges, admin layout, generator variety per family, bridge chunk size, polling intervals, Python packaging details. Preserve the trust rules (§3), decision ownership (§10) and the anti-goals (§1).

## 14. References

- [A] SPEC-ACHL-001 v1.2, [ACHL plan](../../../specification/lightweight-agent/2026-12-19-lightweight-agent-achl-plan.md), [Harness² comparison](../../../specification/lightweight-agent/2026-12-19-harness2-comparison.en.md), [summary report (VI)](../../../specification/lightweight-agent/2026-12-19-lightweight-agent-summary-report.vi.md).
- [S] SPEC-ASAMPLE-001 and `sample-code/README.md`.
- [R] `src/achl.rs`, `src/agent/prompt.rs`, `src/harness.rs::AchlRunMetrics`, `benchmarks/achl/*`, `docs/plans/achl-implement-state.md`.
- [H] `harness2/core/{schedule,recursion,selection,library,proposer,spec,tree}.py`, `harness2/substrate/base.py`, `harness2/demo.py`.
