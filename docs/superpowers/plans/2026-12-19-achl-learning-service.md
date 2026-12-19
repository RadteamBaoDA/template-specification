# ACHL Learning Service Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the platform half of SPEC-ACHL-001 inside `sample-code/`. That means a user-facing verified-run mode, a numeric learning signal, a Python learner on unmodified Harness², a release registry, canary and rollback. The real contract driver must pass the Rust ACHL suites with `ACHL_REQUIRE_REAL_DRIVER=1`.

**Architecture:**
- **BE (trusted).** The Node BE owns every authoritative decision: runs, receipts, buckets, triggers, budget, risk class, releases, deployments, canary. It uses new modules under `app/achl/` and a second SQLite connection on the same file.
- **Sandboxes (untrusted).** Agent runs happen in a disposable OpenSandbox. A Python stdlib bridge wraps `rust-lightweight-agent run --rpc --achl-*`. Checks and the output scan run in a second disposable sandbox with no grant.
- **Learner.** A Python learner container drives Harness² `run_domain` through duck-typed adapter, substrate and proposer objects. It talks to the BE only over a loopback internal API.

**Tech Stack:**
- Node 24, Express 5, TypeScript ESM (NodeNext, `.js` import suffixes), `node:sqlite`, Vitest + Supertest, React 19 + Vite + Playwright, OpenSandbox SDK 1.3.1.
- Python 3.12. Bridge, `qualify.py`, `pii_rules.py` and the contract driver half use the stdlib only. The learner adds Harness² `6868817`. The checker image adds `detect-secrets` and `firecrawl-anydoc`.

**Spec:** [SPEC-ACHLSVC-001 v0.3](../specs/2026-12-19-achl-learning-service-design.md), cited below as [D]. It implements [SPEC-ACHL-001 v1.2](../../../specification/lightweight-agent/2026-12-19-automatic-continuous-harness-learning-design.en.md), cited as [A].

## Global Constraints

**Paths, commits and commands**
- All paths are relative to `sample-code/` unless they start with `rust-lightweight-agent/` or `harness2/`. `rust-lightweight-agent/` and `harness2/` are read-only: no edits, no commits.
- Work on branch `feat/achl-learning-service`. Each task ends with a commit step. Commit only after the owner approves (repo CLAUDE.md), with messages `feat(achl): …` / `test(achl): …`.
- Commands are written for PowerShell 7 on Windows, run from `sample-code/` (`npm.cmd` on Windows, `npm` on Linux). Host Python is `py -3.12`.

**Model calls and agent runtime (D-8)**
- The only agent runtime is the Rust client. No OpenCode, Bun, Claude CLI, Codex, gcloud, Vertex or litellm anywhere.
- Every model call goes through `app/proxy.ts`. It uses the endpoint, model and encrypted key of a `providers` row, bound to a grant with a `purpose` of `run`, `eval` or `editor`.

**Privacy and trust**
- [A] AR-1: no prompt, output, path, tool argument, error string or content hash may reach a bucket, the outbox, an `achl_gap` row, feedback counters, the learner, a log line or an editor input. Only numbers, fixed enums and opaque IDs may.
- Trust rules [D] §3: sandboxes and the learner never write releases, catalog items or deployments. The learner never opens SQLite.

**Fixed values from the specs**

| Area | Value |
|---|---|
| Learning triggers (production profile) | 7 complete UTC days (`1 ≤ daysAgo ≤ 7`), ≥ 100 eligible, ≥ 10 failures, `failures*20 ≥ eligible` |
| Learning triggers (`local` profile) | 10 / 3 / 5 %, canary stage minimum 10 minutes and 10 runs per arm |
| Canary stages | 5 → 20 → 50 → 100 %. Each stage needs ≥ 24 h and ≥ 100 completed runs per arm |
| Canary revert and hold | Revert if `stableRate − candidateRate > 0.03`. Hold if `p95Ratio > 1.1`, `tokenRatio > 1.1` or `missingCheckDelta > 0`. Revert at 168 h when a stage is still short |
| Repairs | ≤ 1 per run. Rust launch caps: `delegates = 0`, `maxRepairs ≤ 1` |
| Retention | raw 7 d, aggregate 30 d, decision audit 90 d |
| Bootstrap | ≥ 10 000 replicates, `alpha = 0.05/comparisonsM`, mulberry32 PRNG, ≥ 2 groups per registered domain |
| Rust package limits | Assignment ≤ 256 KiB, manifest ≤ 64 KiB, package ≤ 4 MiB |
| Catalog files | No catalog file with extension exe, bat, cmd, ps1, sh, py, mjs, js, dll, so, dylib, com or vbs. No file starting with `#!` |

**Contract driver**
- Pinned revision: `achlsvc-0.3.0`. It must never start with `mock-`.
- It must answer every case file within the 15 s driver timeout.
- It sees only PATH, Path, SYSTEMROOT, SystemRoot, TEMP, TMP and HOME. Every other path it needs is derived from its own file location.

## Review Focus

1. **Stale run result.** A Rust result from an older generation arrives after the BE retried the run. It must be rejected, never counted twice, and must never replace the newer receipt. Owner: Task 8, test `stale generation after retry`.
2. **Learner holding the slot.** The learner holds the learning slot while a user starts a run. The user must never get 409 because of it. Owner: Task 12, test `user run while editor session holds learning slot`.
3. **Download during scan.** A user downloads an output while its scan is still `pending`, or after it was `secret_blocked`. The download must be refused without leaking the matched value. Owner: Task 10, test `download refused while pending or blocked`.
4. **Racing promotions.** Two admin approvals or two rollout timer ticks race on one deployment. Exactly one compare-and-swap must win and the other must get 409. Owner: Task 13, test `concurrent promote: one wins`.
5. **Hostile attachment.** A user attaches a file whose extension lies (an xlsm renamed `.xlsx`, a zip with `..` entries, a 0-byte file). Upload must refuse it before any sandbox starts. Owner: Task 10, test `hostile uploads refused before dispatch`.

---

## File map

| Area | Files |
|---|---|
| ACHL DB, settings | `app/achl/db.ts`, `app/config.ts` (modify), `app/store.ts` (modify: migration v4) |
| Contracts, seeds | `app/achl/templates.ts`, `app/achl/fixtures.ts`, `achl-seed/<family>/…` |
| Catalog, packages, releases | `app/achl/packages.ts`, `app/achl/releases.ts`, `app/achl/resolve.ts` |
| Model routes and grants | `app/achl/routes-policy.ts`, `app/achl/model-roles.ts`, `app/proxy.ts` (modify) |
| Sandbox side | `deploy/achl-bridge.py`, `deploy/Dockerfile.achl`, `deploy/Dockerfile.checker`, `deploy/checker/*`, `app/sandbox.ts` (modify), `app/achl/bridge-client.ts`, `app/achl/checker.ts` |
| Run path | `app/achl/receipt.ts`, `app/achl/oneshot.ts`, `app/achl/routes.ts`, `app/achl/files.ts`, `app/achl/suggest.ts`, `app/achl/feedback.ts` |
| Learning signal | `app/achl/projector.ts`, `app/achl/triggers.ts`, `app/achl/budget.ts`, `app/achl/retention.ts` |
| Learner boundary | `app/achl/internal-api.ts`, `app/achl/learning-slot.ts` |
| Rollout | `app/achl/rollout.ts`, `app/achl/admin.ts` |
| Learner | `learner/pyproject.toml`, `learner/Dockerfile`, `learner/achl_learner/*.py`, `learner/tests/*` |
| Contract | `scripts/achl-contract-driver.mjs`, `app/achl/contract/*.ts` |
| Web | `web/src/api.ts`, `web/src/Chat.tsx`, `web/src/VerifiedRun.tsx`, `web/src/Admin.tsx`, `web/src/App.tsx`, `web/e2e/achl.spec.ts` |
| Ops | `deploy/docker-compose.yml`, `scripts/achl-sweep.ts`, `scripts/achl-traffic.ts`, `README.md`, `docs/achl-ac-map.md` |

Every `app/achl/*` module that touches data takes `db: DatabaseSync` as its first constructor or function argument. That lets tests and the contract driver run it on `openAchlDb(":memory:")`.

---

### Task 1: ACHL database, settings and session columns

**Files:**
- Create: `app/achl/db.ts`, `tests/achl/db.test.ts`
- Modify: `app/config.ts`, `app/store.ts` (`migrate()` v3 → v4, new `setAchlRun`), `tests/fixtures.ts` (`makeFixture` settings), `tests/config.test.ts`

**Interfaces:**
- Produces:
  - `openAchlDb(path: string): DatabaseSync`. It applies `PRAGMA journal_mode=WAL`, `PRAGMA busy_timeout=5000` and `ACHL_SCHEMA` (every table of [D] §7.3 except `sessions`, all `CREATE TABLE IF NOT EXISTS`), and records `achl_meta(schema_version=1)`.
  - `tx<T>(db: DatabaseSync, fn: () => T): T`, which wraps `BEGIN IMMEDIATE … COMMIT/ROLLBACK`.
  - `nowMs(): number`.
  - `Settings` gains: `achlEnabled: boolean` (`ACHL_ENABLED`, default false), `learnerPort: number` (`AGENT_LEARNER_PORT`, default 8789), `learnerToken: string | null` (`AGENT_LEARNER_TOKEN`, ≥ 32 chars when set, must differ from the operator token), `thresholdProfile: "production" | "local"` (`ACHL_THRESHOLD_PROFILE`, default `local`), `achlImage: string` (`ACHL_SANDBOX_IMAGE`, default `agent-sample-achl:local`), `checkerImage: string` (`ACHL_CHECKER_IMAGE`, default `agent-sample-checker:local`), `dataDir: string` (dirname of `dbPath`).
  - `ProviderStore.setAchlRun(sessionId: string, achlRunId: string): void`. It sets `sessions.profile='achl'` and `achl_run_id`. `SessionRecord` gains `profile: "chat" | "achl"` and `achlRunId: string | null`.

- [ ] **Step 1: Write the failing tests**

```ts
it("creates every ACHL table idempotently", () => {
  const db = openAchlDb(":memory:"); openAchlDb(":memory:");
  const names = db.prepare("SELECT name FROM sqlite_master WHERE type='table'").all().map(r => r.name);
  for (const t of ["achl_template","achl_check_code","achl_fixture","achl_catalog_item","achl_lesson","achl_release",
    "achl_deployment","achl_assignment","achl_run","achl_receipt","achl_outbox","achl_gap","achl_bucket","achl_study",
    "achl_budget","achl_charge","achl_evaluation","achl_suite_result","achl_audit","achl_route","achl_model_role",
    "learning_slot","achl_file","achl_feedback","achl_feedback_daily","achl_meta"]) expect(names).toContain(t);
});
it("rolls back a failed tx", () => { /* insert inside tx that throws → row absent */ });
it("migrates sessions to v4 without touching existing rows", () => { /* v3 db with a session → profile='chat', achl_run_id null */ });
it("rejects a learner token shorter than 32 or equal to the operator token", () => { /* loadSettings throws */ });
```

- [ ] **Step 2: Run and see them fail.** Run `npx vitest run tests/achl/db.test.ts tests/config.test.ts`. Expected: FAIL, `openAchlDb` not found.
- [ ] **Step 3: Implement.** Columns are the builder's call within [D] §7.3. `achl_audit` and `achl_outbox` are append-only: no `UPDATE` statement in any module touches `achl_audit`. The v4 migration uses the existing `addColumnIfMissing`.
- [ ] **Step 4: Run** `npx vitest run` and `npm.cmd run typecheck`. Expected: all green, including the existing suites.
- [ ] **Step 5: Commit** `feat(achl): add ACHL schema, settings and session profile`.

### Task 2: Templates, check codes, runnable seed fixtures and seed catalog

**Files:**
- Create: `app/achl/templates.ts`, `app/achl/fixtures.ts`, `achl-seed/catalog/<family>/{prompt.md,skill-*.md}`, `achl-seed/templates.json`, `tests/achl/fixtures.test.ts`

**Interfaces:**
- Consumes: `openAchlDb`, `tx` (Task 1).
- Produces:
  - `type Family = "jobbench_professional" | "lab_legal" | "workbuddy_office" | "workbuddy_web" | "workbuddy_code"`.
  - `CHECK_CODES: ReadonlyArray<{checkId: string; code: string; order: number}>`, exactly in this order:
    - `prof.artifacts → PROF_MISSING_OUTPUT`
    - `prof.totals → PROF_TOTAL_MISMATCH`
    - `legal.pinpoint → LEGAL_SOURCE`
    - `office.safety → OFFICE_HOSTILE`
    - `office.coverage → OFFICE_COVERAGE`
    - `web.action → WEB_ACTION`
    - `code.boundary → CODE_REGRESSION`
    - `code.tests → CODE_REGRESSION`
  - `interface Template {id; revision: number; family: Family; language: "en"|"vi"|"ja"; requiredChecks: string[]; permittedSources: string[] /* extensions */; outputContract: string; constraints: string[]; toolCeiling: string[]; keywords: Record<"en"|"vi"|"ja", string[]>}`.
  - `interface FixtureTask {id; revision; family; codes: string[]; group: string; split: "dev"|"holdout"; status: "approved"|"draft"|"revoked"; origin: "seed"|"operator"; prompt: string; inputs: Record<string,string>; checkTemplate: unknown; requiredChecks: string[]; digest: string; seed: number}`.
  - `generateFixtures(family: Family, seeds: number[]): FixtureTask[]`. It is deterministic. Each variant's `checkTemplate` has exactly the shape `checks.mjs runPublicChecks({template})` expects for that family.
  - `seedAchl(db, rootDir: string): void`. It is idempotent and loads templates, check codes, fixtures (status `approved`, origin `seed`) and catalog items (status `approved`).
  - `listFixtures(db, {family?, split?, status?}): FixtureTask[]`.
- Seed catalog per family:
  - `<family>-base@1` (kind `prompt`), plus two skills `<family>-<workflowA>@1` and `<family>-<workflowB>@1`.
  - For office, the skills are `workbook-enumerate@1` and `workbook-reconcile@1`.
  - Fragments must be plain UTF-8 Markdown with no `#!` and no script extension.

- [ ] **Step 1: Write the failing tests**

```ts
it("generates the same fixtures for the same seeds", () => expect(generateFixtures("workbuddy_office",[1,2])).toEqual(generateFixtures("workbuddy_office",[1,2])));
it("never lets a group cross splits", () => { /* for every family, groups of dev ∩ groups of holdout = ∅ */ });
it("each family has ≥ 2 dev groups and ≥ 2 holdout groups", () => {});
it("office seeds include the hidden-refunds workbook and the derived-total counterexample", () => {});
it("a fixture's checkTemplate passes checks.mjs on a correct answer and fails on a wrong one", async () => {
  const { runPublicChecks } = await import("../../../rust-lightweight-agent/benchmarks/achl/checks.mjs");
  // for one fixture per family: write a builder-supplied correct snapshot → all pass; wrong snapshot → expected code
});
it("the T10 calibration set still passes", async () => { /* loadFixtures() + runPublicChecks reproduce every expected verdict */ });
```

- [ ] **Step 2: Run** `npx vitest run tests/achl/fixtures.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - Generators vary sheet sets and amounts (office), clause page (legal), source counts (prof), button IDs (web) and the file under patch (code). All values come from a seeded mulberry32.
  - Each variant also emits a reference-correct snapshot. That snapshot is used only by tests.
  - The `group` of a variant is `<family>:<structural-shape>`. Split assignment is `hash(group) % 3 === 0 → holdout`.
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): seed templates, runnable fixtures and baseline catalog`.

### Task 3: Package and assignment builder that the Rust `load_launch` accepts

**Files:**
- Create: `app/achl/packages.ts`, `tests/achl/packages.test.ts`

**Interfaces:**
- Consumes: catalog rows (Task 2), `Settings.dataDir`.
- Produces:
  - `interface CatalogEntry {id; kind: "prompt"|"skill"|"lesson"|"reference"; path; bytes: number; sha256; profile?; language?; triggers?: string[]}`. JSON keys are exactly these; there is no rename.
  - `interface PackageManifest {schema: 1; release; family; profile; image; policy; prompt; skill; lesson?; active: string[]; deferred: string[]; checks: string[]; limits: {turns; repairs; delegates: 0; toolCalls?}}`.
  - `buildPackage(dataDir, input: {release; family; profile; image; policy; promptId; skillId; lessonId?; active; deferred; checks; limits; items: Array<{id; kind; text; profile?; language?; triggers?}>}): {digest: string; dir: string; entries: CatalogEntry[]}`.
    - The package is written to `data/packages/<digest>/` with `manifest.json` and `items/<sha256>.md`.
    - `digest` is the sha256 hex of the exact `manifest.json` bytes.
    - The function is idempotent, and it rejects forbidden extensions, `#!` and anything over the size limits.
  - `buildAssignment(input: {binding; expiresAt: number /* unix secs */; packageDigest; entries; contract: TaskContract; route: RouteBinding; allowedTools: string[]; limits: {maxTurns; maxRepairs: 0|1; maxDelegates: 0; maxToolCalls?}; family; profile; image; policy}): string`. It returns camelCase JSON with `schema: 1` and `maxPackageBytes: 4194304`, and is ≤ 256 KiB.
  - `TaskContract {templateId; family; language; constraints; outputContract; requiredChecks; sourceHandles}`.
  - `RouteBinding` uses the [R] field names:
    - `profileId`, `provider`, `modelId`, `reportedRevision`, `gatewayDeployment`.
    - `proxyUrl` (the sandbox-reachable proxy `/v1`) and `protocolAdapter: "openai-completions"`.
    - `region`, `language`, `policy`, `contextWindow`, `maxTokens`.
    - `localOnly`, and `scopedGrantEnv: "ACHL_GRANT"`.

- [ ] **Step 1: Write the failing tests**

```ts
it("digest is sha256 of manifest bytes and rebuild is byte-identical", () => {});
it("rejects .py, .mjs and shebang items", () => {});
it("manifest checks ⊇ contract.requiredChecks and active ∩ deferred = ∅", () => {});
const bin = join(repoRoot, "rust-lightweight-agent/target/debug/rust-lightweight-agent" + (process.platform === "win32" ? ".exe" : ""));
it.skipIf(!existsSync(bin))("Rust load_launch accepts the package", async () => {
  // spawn bin ["run","--rpc","--achl-assignment",file,"--achl-package",dir] with env {ACHL_GRANT:"x", PATH}
  // write {"id":"s1","type":"get_state"} then close stdin; expect a get_state response with achlMetrics and exit 0, no launch error code on stderr
});
it.skipIf(!existsSync(bin))("Rust rejects a tampered item", async () => { /* flip one byte → non-zero exit, stderr has a digest error code */ });
```

- [ ] **Step 2: Run** `npx vitest run tests/achl/packages.test.ts`. Expected: FAIL. If the binary is missing, build it with `cargo build` inside `rust-lightweight-agent/`. The build only writes to `target/`, which is gitignored.
- [ ] **Step 3: Implement** with `node:crypto` and `node:fs`. Do not reimplement Rust validation beyond the listed rejects.
- [ ] **Step 4: Run** the tests. Expected: PASS, with the Rust tests not skipped.
- [ ] **Step 5: Commit** `feat(achl): build content-addressed packages and Rust-valid assignments`.

### Task 4: Catalog, releases, risk classes, deployments and resolution

**Files:**
- Create: `app/achl/releases.ts`, `app/achl/resolve.ts`, `tests/achl/releases.test.ts`, `tests/achl/resolve.test.ts`

**Interfaces:**
- Consumes: `buildPackage` (Task 3), seeds (Task 2).
- Produces, all in `releases.ts`:
  - `cellKey(c: {scope; family; templateRevision; language; profile; image; policy}): string`. It is the sha256 of a canonical JSON, truncated to 32 hex characters.
  - `type RiskClass = "R0"|"R1"|"R2"|"R3"|"UNKNOWN"`.
  - `classifyRisk(diff: Array<{kind: string; transitiveExecutable?: boolean; authorityExpansion?: boolean}>): RiskClass`. Rules:
    - An empty diff gives `UNKNOWN`.
    - `transitiveExecutable`, `authorityExpansion`, kind `code` or kind `plugin` gives R3.
    - Kinds `visibility_reduction` and `context_bounds` give R0.
    - Kinds `approved_fragment` and `workflow_choice` give R1.
    - Kinds `novel_text`, `new_prompt` and `model_route` give R2.
    - Any other kind gives `UNKNOWN`. `UNKNOWN` stays unless a later entry is R3.
    - The result is the maximum over all entries.
  - `diffReleases(parent: ReleaseRow, child: ReleaseDraft): DiffEntry[]`. This produces the input to `classifyRisk` from catalog and status.
    - An item that is already approved becomes `approved_fragment`.
    - A new item text becomes `novel_text`, or `new_prompt` when its kind is `prompt`.
    - A skill switch between approved items becomes `workflow_choice`.
    - A narrowed tool list becomes `visibility_reduction`.
    - Tighter limits become `context_bounds`.
  - `EvidenceDecision` is the TS mirror of the Python shape in Task 14. `QualificationReply` is `EvidenceDecision` without `policyValid`, plus `riskClass`, `allowAutoPackage` and `officialCoverageContributed`, with `decision` widened to include `review`.
  - `finalDecision(risk: RiskClass, evidence: EvidenceDecision): QualificationReply`. This is the single combiner (see Task 15). Order:
    1. `evidence.policyValid === false` gives hold.
    2. R3 gives reject, reason `R3_NO_ACHL_PACKAGE`.
    3. `UNKNOWN` gives hold, reason `UNKNOWN_DIFF_HOLD`.
    4. If `evidence.decision !== "eligible"`, return the evidence decision.
    5. R2 gives `review`.
    6. Otherwise `eligible`, with `allowAutoPackage: true` and `officialCoverageContributed = evidenceSource === "official_and_internal"`.
  - `createRelease(db, draft): ReleaseRow`, with status `candidate`.
  - `setReleaseStatus(db, digest, status, actor, reasons)`.
  - `revokeItem(db, itemId)`, which suspends every release that references the item.
  - `casDeployment(db, cell, expectedRevision: number, patch): {ok: true; revision} | {ok: false; conflict: true}`.
  - `audit(db, entry)`.
- Produces, in `resolve.ts`:
  - `cohortBucket(salt: string, runId: string): number`. It is FNV-1a 32-bit over `` `${salt}:${runId}` `` (offset basis 2166136261, prime 16777619, `Math.imul`, `>>> 0`), mod 100.
  - `resolveRelease(db, cell, runId): {digest; arm: "candidate"|"stable"|"general"|"baseline"; revision} | {refused: "NO_AUTHORIZED_RELEASE"}`. Precedence is cell canary (when the bucket is below the percentage) → cell stable → general release → image baseline, skipping anything revoked.
  - `recordAssignment(db, {runId, cell, digest, arm, bucket, origin})`. It is inserted before dispatch.

- [ ] **Step 1: Write the failing tests.**
  - `classifyRisk` table: one row per kind above, plus mixed R1+R3 → R3, and UNKNOWN+R1 → UNKNOWN.
  - `cohortBucket("s","r1")` is stable across calls and is in 0..99.
  - Resolution order skips a revoked canary.
  - `concurrent promote: one wins`: two `casDeployment` calls with the same `expectedRevision` → exactly one `ok`.
  - Revoking an item suspends its releases.
  - `finalDecision` precedence: policy-invalid + R3 → hold, R3 → reject, and R2 + eligible evidence → review.
- [ ] **Step 2: Run** `npx vitest run tests/achl/releases.test.ts tests/achl/resolve.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.** The CAS uses `UPDATE … WHERE cell=? AND revision=?` and checks `changes === 1`.
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): release registry, risk classes, deployment CAS and resolution`.

### Task 5: Model routes, roles, grant purposes and proxy usage meter

**Files:**
- Create: `app/achl/routes-policy.ts`, `app/achl/model-roles.ts`, `tests/achl/routes-policy.test.ts`
- Modify: `app/proxy.ts` (`GrantStore.issue` options, usage meter), `tests/proxy.test.ts`

**Interfaces:**
- Produces, in `proxy.ts`:
  - `GrantStore.issue(runId, sandboxId, providerId, model, expiresAt, opts?: {purpose?: "run"|"eval"|"editor"; studyId?: string})`. The default purpose is `run`.
  - `GrantStore.usage(runId): {input: number; output: number; known: boolean}`.
  - `GrantStore.onUsage?: (g: Grant, u: {input; output; known}) => void`. Budget uses this hook in Task 11.
  - Meter rules:
    - The proxy adds `stream_options: {include_usage: true}` when `stream === true`.
    - It parses `usage.prompt_tokens` and `usage.completion_tokens` from a JSON body, or from the last SSE `data:` chunk that carries `usage`. It still pipes the bytes through unchanged.
    - Missing usage means `known: false` and never counts as zero.
- Produces, in `model-roles.ts`:
  - `setRole(db, role: "editor"|"selector", providerId)` and `roleProvider(db, role): string | null`.
- Produces, in `routes-policy.ts` (single owner of route decisions):
  - `type RouteFault = "route_drift"|"unauthorized_region"|"interrupted_tool_stream"|"quota_error"|"unsupported_format"|"provider_managed_memory"|"usage_overlap"`.
  - `judgeRoute(input: {profile: RouteProfile; fault?: RouteFault; …faultFields}): {status; disposition; reasonCodes: string[]; modelUsed: string; observedCounters: {billedCostUsd: number|null; …}}`. Status, disposition and reason per fault:

    | Fault | Status | Disposition | Reason |
    |---|---|---|---|
    | `route_drift` | failed | rejected | `ROUTE_DRIFT` |
    | `unauthorized_region` | blocked | blocked | `UNAUTHORIZED_REGION` |
    | `interrupted_tool_stream` | failed | failed | `INTERRUPTED_TOOL_STREAM` |
    | `quota_error` | blocked | held | `QUOTA_EXHAUSTED` |
    | `unsupported_format` | blocked | blocked | `UNSUPPORTED_FORMAT` |
    | `provider_managed_memory` | failed | rejected | `PROVIDER_MANAGED_MEMORY` |
    | `usage_overlap` | blocked | held | `MISSING_OR_OVERLAPPING_USAGE` |

    `modelUsed` is always `profile.profileId`. There is never a cross-model fallback.
  - `qualifyCell(profile, workload, probe: RouteProbe): RouteReply`. `RouteProbe.measure()` returns `{ttftMs; p95Ms; availableMemoryMb; tokenBreakdown: {input; output; cached; reasoning}; billedCostUsd; live: boolean}`.
    - `live: false` gives status `mocked`, disposition `mocked_ok` and reason `NO_LIVE_PROBE`.
    - `live: true` with every counter valid gives `live-qualified`.
    - The reply enforces `cached ≤ input` and `cached + reasoning ≤ input`.
  - `enforce(db, grant, requestBody): {ok} | {ok: false; status: 403; code}`. The proxy calls it before forwarding. It checks the model and revision binding, local-only, region, and that the requested format is in `achl_route` capabilities.

- [ ] **Step 1: Write the failing tests.**
  - One `judgeRoute` test per fault (the table above).
  - `usage known from SSE tail`: a scripted provider streams a final chunk with `usage` → `usage(runId)` equals it.
  - `usage unknown when absent`: `known: false`.
  - `editor grant charges editor`: `onUsage` receives `purpose: "editor"`.
  - `qualifyCell refuses cached > input`.
  - All existing proxy tests stay green.
- [ ] **Step 2: Run** `npx vitest run tests/proxy.test.ts tests/achl/routes-policy.test.ts`. Expected: new tests FAIL.
- [ ] **Step 3: Implement.** Meter with a `Transform` that scans complete lines and forwards bytes untouched.
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): route policy, model roles, grant purpose and usage meter`.

### Task 6: Sandbox bridge, ACHL image and bridge client

**Files:**
- Create: `deploy/achl-bridge.py`, `deploy/test_achl_bridge.py`, `deploy/Dockerfile.achl`, `app/achl/bridge-client.ts`, `tests/achl/bridge-client.test.ts`
- Modify: `app/sandbox.ts` (add `provisionAchl`), `scripts/build-image.sh` (`--achl` builds `agent-sample-achl:local` and the bench variant)

**Interfaces:**
- **Bridge wire format.** TLS on `0.0.0.0:8080`, one JSON object per line.
  - BE → bridge:
    - `{"op":"auth","token":"…","resumeAfter":0}`. This must be the first frame. A wrong token closes the connection.
    - `{"op":"launch","mode":"achl"|"editor","leaseExpiresAt":<unix secs>}`.
    - `{"op":"rpc","command":{…}}`. Only `type` ∈ `prompt|get_state|get_context_breakdown|abort` is forwarded. Anything else gets `{"kind":"refused","type":…}`.
    - `{"op":"snapshot","dir":"/workspace/out"}`.
    - `{"op":"kill"}`.
  - Bridge → BE:
    - `{"seq":n,"kind":"stdout","line":"…"}` and `{"seq":n,"kind":"exit","code":c}`. Seq is contiguous from 1, and a buffered replay follows `resumeAfter`.
    - `{"kind":"snapshot_chunk","index":i,"data":"<b64 ≤ 256 KiB>"}`, then `{"kind":"snapshot_end","sha256":"…","bytes":n}`.
    - `{"kind":"error","code":"…"}`.
- **Bridge launch.**
  - `achl` mode: `rust-lightweight-agent run --rpc --achl-assignment /achl/assignment.json --achl-package /achl/package --cwd /workspace`.
  - `editor` mode: `rust-lightweight-agent run --rpc --tools read,write,edit,ls,find,grep --cwd /workspace` plus the existing locked non-bypass permission flags of `sandbox.ts`.
  - The child env is only `PATH`, `HOME`, and either `ACHL_GRANT` (achl) or `OPENAI_BASE_URL`, `OPENAI_API_KEY` and `AGENT_MODEL` (editor), all read from `/achl/env.json`, which the bridge deletes after reading.
  - The snapshot is a tar of `dir` with symlinks and paths outside `/workspace` refused, capped at 50 MiB.
  - The child is kept across a disconnect and killed at `leaseExpiresAt`.
- `SandboxClient.provisionAchl(id, opts: {files: Array<{path: string; data: string | Buffer; mode: number}>; signal}): Promise<RunSandbox>`.
  - It reuses TLS generation, the token, the probe and `waitForWss`.
  - It writes the files with owner `agent`. `/achl/package/**` is mode 444 and owned by root. The bridge is started as `python3 /opt/achl/achl-bridge.py` with `uid: 1000`.
- `class BridgeClient`:
  - `connect(sb: RunSandbox, opts?: {socketFactory?}): Promise<void>`
  - `launch(mode, leaseExpiresAt): Promise<void>`
  - `prompt(id: string, message: string): Promise<void>`. It resolves on the `response` ACK with `success: true` and throws on `success: false`.
  - `getState(): Promise<{achlMetrics?: AchlMetrics; usage: {input; output}}>`
  - `abort(): void`
  - `snapshot(dir): Promise<{tar: Buffer; sha256: string}>`
  - `events(): AsyncGenerator<BridgeEvent>`
  - `ackedSeq: number`
- `BridgeEvent = {kind: "agent_event"; promptId: string | null; event: {type: string; …}} | {kind: "exit"; code}`. The client dedupes by seq, reconnects with `resumeAfter = ackedSeq`, and attributes non-terminal events to the in-flight prompt ID.
- `AchlMetrics = {turns; toolCalls; invalidCalls; retries; repairs; usageKnown}`.

- [ ] **Step 1: Write the failing Python test** `deploy/test_achl_bridge.py` (stdlib `unittest`). It uses self-signed certs from `tests/fixtures/certs/` and a fake child `deploy/testdata/fake_agent.py`, set through `ACHL_BRIDGE_AGENT_CMD`.
  - Cases: wrong token is closed; `shutdown` is refused; seq is contiguous; reconnect with `resumeAfter` replays only the missing lines; a snapshot with a symlink is refused; the env file is deleted after launch; lease expiry kills the child.
- [ ] **Step 2: Run** `py -3.12 -m unittest deploy/test_achl_bridge.py -v`. Expected: FAIL (no bridge).
- [ ] **Step 3: Implement** `achl-bridge.py` with `ssl`, `socketserver`, `subprocess`, `tarfile`, `threading` and `json` only.
- [ ] **Step 4: Write the failing TS tests** `bridge-client.test.ts` against a real bridge on localhost:
  - `duplicate seq after reconnect is ignored`.
  - `agent_end with promptId resolves the turn`.
  - `turn_error before agent_end is reported`.
  - `refused command surfaces as error`.
  - The tests skip when `py -3.12` is absent.
- [ ] **Step 5: Implement** `bridge-client.ts` on `tls.connect` with the run CA and servername. Never log frame contents.
- [ ] **Step 6: Run** both suites. Expected: PASS.
- [ ] **Step 7: Image check.** Run `bash scripts/build-image.sh --achl`, then `docker run --rm agent-sample-achl:local python3 /opt/achl/achl-bridge.py --self-test`. Expected: exit 0. `Dockerfile.achl` is `FROM agent-base` + `COPY deploy/achl-bridge.py /opt/achl/`, root-owned, mode 555.
- [ ] **Step 8: Commit** `feat(achl): sandbox bridge, ACHL image and TLS bridge client`.

### Task 7: Checker sandbox running the pinned checks

**Files:**
- Create: `deploy/Dockerfile.checker`, `deploy/checker/run-checks.mjs`, `app/achl/checker.ts`, `tests/achl/checker.test.ts`
- Modify: `app/sandbox.ts` (add `createCheckerSandbox`)

**Interfaces:**
- `deploy/checker/run-checks.mjs`.
  - Input file `/check/input.json`: `{template, requiredChecks, env: {rendererAvailable?, serviceAvailable?}}`. The snapshot tar is at `/check/snapshot.tar`.
  - It extracts the tar into `/check/out` with no links, then calls `runPublicChecks({template, snapshotDir: "/check/out", requiredCheckIds, env})` from `/opt/checker/checks.mjs`.
  - That file is copied at image build from `rust-lightweight-agent/benchmarks/achl/checks.mjs` and recorded with its sha256 in `/opt/checker/VERSION`.
  - It prints one JSON line: `{schema: 1, checksVersion, results, limitations, scan: ScanResult | null}`. `scan` comes from Task 9.
- `CheckerSandbox.run(input: {snapshotTar: Buffer; template; requiredChecks; env?}, signal): Promise<CheckerOutput>`.
  - It creates the sandbox with image `settings.checkerImage`, no grant, no proxy env and entrypoint `sleep infinity`, then writes the files, runs `node /opt/checker/run-checks.mjs`, and kills the sandbox in `finally`.
  - The total timeout is 120 s.
- `checker.ts`:
  - `evaluate(output: CheckerOutput, requiredChecks: string[]): {verdict: "pass"|"fail"|"unavailable"; code: string; failed: Array<{checkId; errorCode}>; findings: string[]}`.
  - `code` is `OK`, or the first failed mandatory check in `CHECK_CODES` order mapped to its code, or `CHECK_UNAVAILABLE`.
  - `findings` are `checkId: errorCode` strings only. These are the only text a repair prompt may carry.

- [ ] **Step 1: Write the failing tests** with a fake `CheckerSandbox` that runs `run-checks.mjs` locally on a temp dir:
  - `office counterexample → OFFICE_COVERAGE`.
  - `unavailable renderer → CHECK_UNAVAILABLE, never pass`.
  - `first failed in catalog order wins` (prof.artifacts before prof.totals).
  - `findings carry no detail text`.
- [ ] **Step 2: Run** `npx vitest run tests/achl/checker.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.** `Dockerfile.checker` is `FROM node:22-bookworm-slim` + `python3` + `python3-venv`. The venv installs pinned `detect-secrets==1.5.0` and `firecrawl-anydoc==<pin at build, recorded>` for Task 9. The image has no network at run time; the firewall policy is shared with the agent sandboxes.
- [ ] **Step 4: Run** the tests. Expected: PASS. Then build the image: `docker build -f deploy/Dockerfile.checker -t agent-sample-checker:local --build-context achl=../rust-lightweight-agent/benchmarks/achl .`
- [ ] **Step 5: Commit** `feat(achl): disposable checker sandbox with pinned checks`.

### Task 8: Receipt, event ledger, projection and outbox (lifecycle semantics)

**Files:**
- Create: `app/achl/receipt.ts`, `tests/achl/receipt.test.ts`

**Interfaces:**
- Consumes: `tx` (Task 1).
- Produces:
  - `interface Lease {runId; attempt; allocation; generation; epoch; policyRev; deploymentRev; templateId: string | null}`.
  - `interface LedgerEvent {seq; generation; epoch; policyRev?; deploymentRev?; allocation?; digest}`.
  - `class EventLedger(lease)`:
    - `accept(e: LedgerEvent): {ok: true; duplicate: boolean; reordered: boolean} | {ok: false; code: "STALE_GENERATION"|"INVALID_GENERATION"|"STALE_EPOCH"|"INVALID_EPOCH"|"STALE_BINDING"|"INVALID_SEQ"|"CONFLICTING_DUPLICATE"}`.
    - `contiguousAckSeq: number`.
  - `validateProjection(raw: unknown): {ok: true; value: Projection} | {ok: false}`. It accepts only `{schema: 1, turns, toolCalls, inputTokens, outputTokens, usageKnown}` (plus the BE-only fields `outcome`, `code`, `firstCode`, `invalidCalls`, `repairs`, `durationMs` when called from `oneshot`). Integers must be ≥ 0 and ≤ 10⁹. Any extra key fails.
  - `commitReceipt(db, input: {lease; ledger: EventLedger; outcome: Outcome; code; firstCode: string | null; projection: unknown; deletionConfirmed: boolean; killedBeforeUpload?: boolean}): ReceiptResult`.
    - `ReceiptResult = {disposition: "accepted"|"deduplicated"|"rejected"|"unverified"|"incomplete"; receiptAccepted; projectionAccepted; acceptedCount: 0|1; contiguousAckSeq; collectionGapPersisted; reasonCodes: string[]}`.
    - One transaction writes the receipt, the projection and the outbox row. It is idempotent on `(runId)`: a replay returns `deduplicated` and `REPLAY_IDEMPOTENT`, and is never counted twice.
    - An invalid projection keeps the receipt and writes an `achl_gap(reason_code)` with no payload.
    - No `templateId` gives `unverified`, with reason `NO_TEMPLATE_NO_AUTO_VERIFY`.
    - `killedBeforeUpload` gives `incomplete`.
    - The order of checks follows the lifecycle case expectations (`rust-lightweight-agent/tests/fixtures/achl/lifecycle.json`).
  - `expireProjections(db, nowMs)`, `rescanCommitted(db): number` and `sweepOutbox(db): number`. These are the recovery entry points; the latter two report the recovered count.

- [ ] **Step 1: Write the failing tests.** One test per lifecycle scenario, by its case name, building inputs directly:
  - `happy receipt`, `reordered events buffered`, `seq gap 1-3 acks 1`, `duplicate contiguous`, `conflicting duplicate rejected`.
  - `stale generation after retry`: a generation 1 event arrives after the lease moved to generation 2. Expect rejected, `acceptedCount 0`, and the generation 2 receipt intact.
  - `stale epoch`, `replay before expiry deduplicated`, `replay after expiry rejected`, `unprocessed after expiry persists gap`.
  - `no template → unverified`, `invalid projection keeps receipt`, `crash after commit recovered by rescan`, `lost wakeup recovered by sweeper`.
  - `gap row carries no payload`: scan every column of `achl_gap` for the planted marker `ZZ-PRIVATE-7781`.
- [ ] **Step 2: Run** `npx vitest run tests/achl/receipt.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): fenced receipt, event ledger and numeric projection`.

### Task 9: Output secret and PII scan

**Files:**
- Create:
  - `deploy/checker/scan.py`, `deploy/checker/pii_rules.py`, `deploy/checker/secrets_plugins.py`, `deploy/checker/.secrets.baseline-config.json`
  - `deploy/checker/scan-corpus/gen_corpus.py`, `deploy/checker/test_scan.py`
- Modify: `deploy/checker/run-checks.mjs` (call `python3 /opt/checker/scan.py /check/out` and put its JSON in `scan`)

**Interfaces:**
- `scan.py <dir>` prints `ScanResult = {status: "clean"|"pii_warn"|"secret_blocked"|"scan_failed"; files: [{path; status; findings: [{type; count; ranges: [[start,end]], lang}]}]; versions: {detectSecrets; anydoc; rules}}`.
  - Matched values are never printed.
  - It refuses to start (status `scan_failed`, code `HOSTED_OCR_FORBIDDEN`) if `FIRECRAWL_API_KEY` or `FIRECRAWL_API_URL` is set.
  - Extraction uses `anydoc.to_markdown(path)` for docx, xlsx, pptx, od*, rtf, epub, csv and pdf, and never `ocr="hosted"`. Text and code files are read directly. `NeedsOcr`, any extraction error, or text over 50 MiB gives `scan_failed`.
  - Secrets: `detect-secrets` (`SecretsCollection` + `transient_settings`) runs the AWS, PrivateKey, JWT, GitHub, Slack, Stripe, BasicAuth, AzureStorage and Keyword plugins. Custom regex plugins: `OpenAIKey` `sk-[A-Za-z0-9_-]{20,}`, `AnthropicKey` `sk-ant-[A-Za-z0-9_-]{20,}`, `GoogleApiKey` `AIza[0-9A-Za-z_-]{35}`. The entropy plugins run only on raw code and config extensions.
  - Precedence: any secret gives `secret_blocked`, else any PII gives `pii_warn`, else `clean`.
- `pii_rules.py` (stdlib):
  - `find_pii(text: str) -> list[Finding]` with `Finding = (type, start, end, lang)`.
  - Types: `email`, `url`, `credit_card` (Luhn), `iban` (mod 97), `vn_cccd`, `vn_phone`, `jp_phone`, `jp_my_number`, `jp_postal`.
    - `vn_cccd` is 12 digits with a province prefix 001–096.
    - `jp_my_number` is 12 digits with the official check digit: weights 6,5,4,3,2,7,6,5,4,3,2 over the first 11 digits from the left; `r = sum % 11`; `check = 0 if r ≤ 1 else 11 − r`.
    - `jp_postal` is `〒?\d{3}-\d{4}`.
  - A number-only match counts only when its checksum passes, or when a context word is on the same line or the previous line.
  - Context words:
    - en: `ID number`, `phone`, `tel`, `card`, `IBAN`.
    - vi: `CCCD`, `căn cước`, `CMND`, `số điện thoại`, `SĐT`.
    - ja: `マイナンバー`, `個人番号`, `電話`, `郵便番号`.
  - `lang_of(paragraph) -> "ja"|"vi"|"en"`. Hiragana, Katakana or CJK gives `ja`; Vietnamese letters (ăâđêôơư or combining tone marks) give `vi`; otherwise `en`.

- [ ] **Step 1: Write the corpus generator and the failing test** `test_scan.py` (stdlib `unittest`; `detect-secrets` and `anydoc` tests are skipped on the host if the packages are absent).
  - `test_pii_recall_per_rule_and_lang`: ≥ 0.99 on positives, 200 per rule × language, each with a valid checksum or context.
  - `test_pii_precision_hard_negatives`: ≥ 0.95 on order numbers, dates, prices and invalid checksums without context.
  - `test_every_planted_secret_found`: recall 1.0.
  - `test_no_matched_value_in_output`: no planted value appears in the JSON.
  - `test_hosted_ocr_env_refuses`.
  - `test_scanned_pdf_is_scan_failed`.
  - `test_entropy_not_run_on_extracted_docs`: a base64 image in a docx is not a secret.
- [ ] **Step 2: Run** `py -3.12 -m unittest deploy/checker/test_scan.py -v`. Expected: FAIL.
- [ ] **Step 3: Implement.** Tune `base64_limit` and `hex_limit` on the corpus, then pin them in the config file.
- [ ] **Step 4: Run** on the host. Then run the full suite in the image: `docker run --rm --network none agent-sample-checker:local python3 -m unittest /opt/checker/test_scan.py`. Expected: PASS. Record the measured precision and recall per rule and language for the README (Task 18).
- [ ] **Step 5: Commit** `feat(achl): rule-based secret and PII output scan`.

### Task 10: One-shot run, user API, files, suggestion and feedback

**Files:**
- Create: `app/achl/oneshot.ts`, `app/achl/routes.ts`, `app/achl/files.ts`, `app/achl/suggest.ts`, `app/achl/feedback.ts`, `tests/achl/oneshot.test.ts`, `tests/achl/routes.test.ts`, `tests/achl/files.test.ts`, `tests/achl/scripted-bridge.ts`
- Modify: `app/main.ts`. Mount `achlRouter` at `/api/achl` before the `/api` 404 catch-all, and accept a `body` limit of 20 MB only on `POST /api/achl/files` (raw).

**Interfaces:**
- Consumes:
  - Tasks 3–8 (`buildAssignment`, `resolveRelease`, `recordAssignment`, `BridgeClient`, `CheckerSandbox`, `evaluate`, `commitReceipt`, `GrantStore.issue` with purpose).
  - `ProviderStore.reserveSession` / `setAchlRun` / `finish` / `confirmCleanup` and `EventHub.append`.
- Produces, in `oneshot.ts`, `class OneShot(deps: {db; store; hub; grants; sandbox; checker; settings; clock?; bridgeFactory?})`:
  - `startUserRun(input: {sessionId; templateId; params: Record<string,string>; fileIds: string[]; providerId}): Promise<void>`. It never rejects and publishes stage events on the session.
  - `runFixture(input: {fixtureId; packageDigest | packageDraft; profile; origin: "eval"|"sweep"; studyId?}): Promise<RolloutResult>`. It is used by Task 12.
  - `RolloutResult = {verdicts; code; metrics: AchlMetrics | null; usage; deliverables: Record<string,string> /* ≤ 1 MiB total */; trajectory: string /* [ACTION]/[OBSERVATION]/[ERROR], ≤ 50 000 chars */; chargeUsd: number | null}`.
  - `runEditor(input: {studyId; contextTar: Buffer; mission: string}): Promise<{tree: Buffer; text: string; chargeUsd: number | null}>`.
- Run flow:
  1. Bind the template and resolve the release.
  2. Insert the assignment.
  3. Create the sandbox and issue the grant.
  4. Upload `/achl/package/**`, `/achl/assignment.json`, `/achl/env.json` and `/workspace/in/*`.
  5. Launch, then prompt `<binding>:primary`.
  6. On `agent_end`, call `getState`, take snapshot v1, and run the checker.
  7. If it fails with a recoverable code and repairs are left, prompt `<binding>:repair:1` with the findings only, take snapshot v2 and rerun every check. Accept v2 only if all mandatory checks pass; otherwise the user gets v1 as `incomplete`.
  8. Commit the receipt.
  9. Revoke the grant, destroy the sandboxes, and `finish`.
- The outcome is mapped to the session outcome (`verified`/`incomplete` → `completed`).
- Stage events are `achl.stage {stage: "provisioning"|"agent"|"checks"|"repair"|"recheck"|"done"}` and `achl.result {status, checks: [{checkId, verdict}], releaseId, files: [{id, name, scanStatus}], limitations}`.
- Produces, in `routes.ts`:
  - `POST /api/achl/runs {conversationId, templateId, params, fileIds, providerId}` → 202 `{id}`. It returns 409 `slot_busy` only for the user slot, and 503 `achl_disabled` when `!settings.achlEnabled`.
  - `GET /api/achl/templates`, `POST /api/achl/suggest {message, fileTypes}` → `{templateId} | {}`, `POST /api/achl/files` (raw body, `x-file-name` header) → `{id, scanStatus}`, `GET /api/achl/files/:id`, `POST /api/achl/runs/:id/feedback {vote: "up"|"down", reason?: "wrong_result"|"missing_part"|"bad_format"|"other"}`.
- Produces, in `files.ts`, `storeUpload(db, dataDir, {name, bytes, templateId?}): FileRow`.
  - It checks magic bytes against the extension: zip-based OOXML must contain `[Content_Types].xml`, and `vbaProject.bin` or `.xlsm`/`.docm` is refused. Archives are refused, except OOXML.
  - Limits: 0 bytes refused, 20 MiB maximum, 10 files per run.
  - Names are sanitized to `[\w.\- ]{1,120}`, and storage is `data/files/<sha256>`.
  - `canDownload(file, {confirmedPii}) → boolean`: `clean`, or `pii_warn` with confirmation, or an admin release for `secret_blocked`/`scan_failed`. `pending` is never downloadable.
- Produces, in `suggest.ts`, `suggest(templates, message, fileExts): string | null`.
  - It is a deterministic keyword (lowercased, NFC) plus extension match. It returns a single best template only when that template's score is strictly greater than every other; otherwise null.
- Produces, in `routes.ts`, the UI-02 view model `renderUserResult(r: {status; findings: string[]; limitations: string[]}): {userStatus; findingsCount; hasLimitations; claimsLegalValidity: false}`. `userStatus` defaults to `incomplete`.
- Output files: `oneshot` stores each file of the accepted snapshot as an `achl_file` row with role `output`, and takes its scan status and findings (type, count, ranges, versions) from `CheckerOutput.scan`. A `secret_blocked` or `scan_failed` result keeps the card from reporting a deliverable success, even when the checks verified ([A] FR-RST-08). The card shows both states.
- Produces, in `feedback.ts`, `recordFeedback(db, runId, vote, reason)`, which upserts the daily counter by cell, release, vote and reason. It never touches buckets.

- [ ] **Step 1: Write the failing tests** with `scripted-bridge.ts`, a fake `BridgeClient` that plays scripted JSONL, and a fake `CheckerSandbox`:
  - `verified run writes one receipt and releases the slot`.
  - `repair accepted only when v2 passes all checks`.
  - `failed repair returns v1 incomplete`.
  - `kill during agent stops grant and deletes sandbox without upload`.
  - `projection invalid still returns user result`.
  - `ACHL disabled → 503 and no sandbox`.
  - `hostile uploads refused before dispatch`: xlsm renamed `.xlsx`, a zip with a `../` entry, an empty file and 21 MiB. Expect 422 each, and no `sandbox.create` call.
  - `download refused while pending or blocked`: 409 `scan_pending` / 403 `scan_blocked`, and the body has no finding values.
  - `suggest returns null on tie`.
  - `feedback changes only the counter`.
  - `free-text chat creates no receipt`: the existing `POST /api/agent/sessions` writes no `achl_*` rows.
- [ ] **Step 2: Run** `npx vitest run tests/achl/oneshot.test.ts tests/achl/routes.test.ts tests/achl/files.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.** Reuse `RunLifecycle`'s timer constants (90 s startup, 15 min total) and its cleanup retry pattern. Do not modify `RunLifecycle`.
- [ ] **Step 4: Run** the full suite with `npx vitest run`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): one-shot verified run, files, suggestion and feedback`.

### Task 11: Projector, buckets, triggers, budget and retention

**Files:**
- Create: `app/achl/projector.ts`, `app/achl/triggers.ts`, `app/achl/budget.ts`, `app/achl/retention.ts`, `tests/achl/triggers.test.ts`, `tests/achl/projector.test.ts`

**Interfaces:**
- `projector.ts`:
  - `drain(db, limit = 200): number`. In one transaction per outbox row, it upserts `achl_bucket(scope, cell, release, cohort, origin, day, code, outcome)` and marks the row processed. It is idempotent.
  - Histograms use fixed edges, the builder's call.
  - Only quality codes (from `CHECK_CODES`) count as failures. `CAPACITY`, `INVALID_TOOL`, `TIMEOUT`, `POLICY_DENIED`, `PROVIDER_ERROR`, `CHECK_UNAVAILABLE` and `UNKNOWN` go to `excluded`.
- `triggers.ts`:
  - `THRESHOLDS = {production: {days: 7, eligible: 100, failures: 10}, local: {days: 7, eligible: 10, failures: 3}}`. The rate rule is 5 % in both profiles (`failures*20 ≥ eligible`).
  - `findTriggers(db, profile, nowMs): Trigger[]`, with `Trigger = {studyKey; scope; cell; cellRef; parent; code; window; fixtureRev; eligible; failures; excluded}`.
    - Per (scope, cell, code), it sums buckets with `1 ≤ daysAgo ≤ 7`.
    - It qualifies if `eligible ≥ e && failures ≥ f && failures*20 ≥ eligible`.
    - Ranking is by failures descending, then code ascending. Scopes are never pooled.
    - `studyKey = scope:cell:parent:code:window:fixtureRev`.
    - `cellRef` is opaque (an HMAC of the cell with a server secret).
    - Cells with no approved fixture for the code are flagged `needs_fixture` and not returned.
  - `admitStudy(db, t: Trigger, {inCanary, activeStudy}): {admitted: true; studyId} | {admitted: false; disposition: "suppressed"|"denied"|"no_study"; reason}`.
    - Reasons: `CELL_IN_CANARY`, `ACTIVE_STUDY_EXISTS`, `NO_BUDGET_NO_PAID_WORK`, `INVALID_BUDGET_VALUES`, `BUDGET_EXCEEDED`, `BELOW_SCOPED_THRESHOLD`.
    - There is one live study per cell (unique index).
- `budget.ts`:
  - `setBudget(db, scope, limitUsd)`.
  - `charge(db, studyId, kind: "solver"|"editor"|"teacher"|"judge", usd: number | null)`. A null cost is recorded as `unknown`. A study with any unknown charge cannot start new paid work.
  - `remaining(db, studyId): number | null`.
  - `GrantStore.onUsage` is wired to `charge` with prices from `achl_route`.
- `retention.ts`:
  - `RETENTION_DAYS = {raw: 7, aggregate: 30, decisionAudit: 90}`.
  - `enforce(db, nowMs)`.
  - `erase(db, studyId | fixtureId)`. Explicit erasure invalidates lineage: dependent releases are suspended. Normal expiry keeps qualified evidence.

- [ ] **Step 1: Write the failing tests**, one per study scenario:
  - `99 eligible no study`, `100 eligible 9 failures no study`, `4.9 % no study`.
  - `day 0 excluded`, `expired bucket excluded`.
  - `200/10 exactly 5 % admitted`.
  - `ranking by count then code`, `two tenants never pooled`.
  - `canary blocks`, `active study blocks`, `missing budget denied`, `over budget denied`.
  - `retention and erasure`.
  - `projector replay is idempotent`.
  - `infra codes excluded from denominator`.
  - `bucket has no free text`: all TEXT columns match `^[A-Z0-9_:.\-]*$` or are opaque IDs.
- [ ] **Step 2: Run** `npx vitest run tests/achl/triggers.test.ts tests/achl/projector.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.** The projector runs on a 5 s timer, plus an immediate wake after each receipt.
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): projector, scoped triggers, study budget and retention`.

### Task 12: Internal API and learning slot

**Files:**
- Create: `app/achl/internal-api.ts`, `app/achl/learning-slot.ts`, `tests/achl/internal-api.test.ts`
- Modify: `app/main.ts`. `startServers` listens on `127.0.0.1:settings.learnerPort` only when `achlEnabled && learnerToken`.

**Interfaces:**
- Consumes: `OneShot.runFixture` / `runEditor` (Task 10), `findTriggers` / `admitStudy` / `charge` (Task 11), `createRelease` / `diffReleases` / `classifyRisk` / `finalDecision` (Task 4), `buildPackage` (Task 3), `listFixtures` (Task 2).
- `learning-slot.ts`:
  - `acquire(db, holder: string, leaseMs): boolean` and `release(db, holder)`.
  - `queue<T>(fn): Promise<T>` runs one at a time in FIFO order.
  - `cancelHolder()` is called by the emergency switch.
- `createInternalApi(deps): Express`:
  - Every route requires `Authorization: Bearer <learnerToken>`, compared with `timingSafeEqual`.
  - Every request writes `achl_audit(actor: "learner", action, ids)`.
  - The JSON limit is 8 MB.
  - Routes:
    - `GET /internal/achl/triggers` → `[{studyKey, cellRef, code, fixtureIds}]`.
    - `POST /internal/achl/studies {studyKey}` → `{studyId, family, profile, devFixtureIds, holdoutFixtureIds, parentRelease: {digest, items}, budgetUsd}` or 409/402.
    - `PATCH /internal/achl/studies/:id {status: "reproduced"|"unreproduced"|"failed"|"done", heartbeat?}`.
    - `POST /internal/achl/rollouts {studyId, fixtureId, packageDraft?: {items, manifest}, releaseDigest?}` → `RolloutResult`. It runs on the learning slot with an `eval` grant.
    - `POST /internal/achl/editor-sessions {studyId, mission, contextTarB64}` → `{treeTarB64, text, chargeUsd}`. It runs on the learning slot with an `editor` grant on `roleProvider("editor")`. It returns 412 `editor_role_unset` when no editor role is set.
    - `GET /internal/achl/fixtures?split=dev|holdout&family=…` → metadata. Holdout entries have no `checkTemplate` and no reference snapshot.
    - `POST /internal/achl/evaluations {…pinned identities, verdicts, costs, scoreStatus}`.
    - `POST /internal/achl/candidates {studyId, items, lesson?, evaluationId, evidence: EvidenceDecision, suiteResults}`. The BE computes the diff vs the parent, runs `classifyRisk`, rechecks evidence integrity (parent digest live, policy version, evaluation exists, no failed gate) and applies `finalDecision`. It creates a release with status `canary`-ready (R0/R1 eligible), `review` (R2) or `rejected`/`held`, and returns `{digest, status, riskClass}`.
  - Responses never contain scope, run IDs, receipts or user data.

- [ ] **Step 1: Write the failing tests**:
  - `rejects missing or wrong token`.
  - `holdout fixtures hide expected properties`.
  - `candidate with novel text → R2 review`.
  - `candidate switching approved skill → R1 eligible`.
  - `candidate with scripts/ → rejected R3`.
  - `stale parent → held`.
  - `user run while editor session holds learning slot`: the user `POST /api/achl/runs` returns 202 while the learning slot is held.
  - `no response contains scope or runId` (deep key scan).
  - `listener is loopback only`.
- [ ] **Step 2: Run** `npx vitest run tests/achl/internal-api.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): learner internal API and learning slot`.

### Task 13: Canary rollout, rollback, emergency switch and admin API

**Files:**
- Create: `app/achl/rollout.ts`, `app/achl/admin.ts`, `tests/achl/rollout.test.ts`

**Interfaces:**
- `rollout.ts`:
  - `STAGES = [5, 20, 50, 100]`.
  - `STAGE_MIN = {production: {hours: 24, runs: 100}, local: {hours: 1/6, runs: 10}}`.
  - `evaluateStage(live: {hoursAtStage; completedCandidate; completedStable; stableRate; candidateRate; p95Ratio; tokenRatio; missingCheckDelta}, profile): {disposition: "reverted"|"hold"|"stage_advance_eligible"; reason}`. It checks in this order:
    1. `stableRate − candidateRate > 0.03 + 1e-9` → reverted, `QUALITY_DECLINE_GT_3PP`.
    2. `hoursAtStage ≥ 168` with either count short → reverted, `STAGE_HOLD_TIMEOUT_7D`.
    3. Ratios > 1.1 or `missingCheckDelta > 0` → hold, `RESOURCE_OR_MISSING_GUARDRAIL`.
    4. A short stage → hold, `INSUFFICIENT_STAGE_DATA`.
    5. Otherwise advance.
  - `checkLedger(l: {assigned; verified; cancelled; failed; absent}): {ok; observedRate: "v/a"; frozen}`. Cancelled and failed runs stay in the denominator. A sum mismatch is rejected.
  - `applySafety(db, cell, s: {scopeRevoked?; isolationViolation?; emergencyRollbackRequested?; pendingPromotion?}): Disposition`. An isolation violation suspends, reverts and revokes grants, immediately fencing active attempts. Emergency rollback needs no queue and no cache.
  - `tick(db, nowMs)`. Every 60 s it computes the live metrics per canary cell from buckets of the same window vs the contemporaneous stable, then advances, holds or reverts through `casDeployment`. Missing monitoring freezes expansion and reverts after a full window.
  - `admitCandidate(db, digest): boolean`. A rejected digest never re-enters automatically.
- `admin.ts`, mounted at `/api/achl/admin`:
  - `authorize(role, action, expectedRevision, liveRevision): {ok: true} | {ok: false; reason: "RBAC_DENIED" | "STALE_UI_CONFLICT"; conflict: boolean}`.
  - `ROLE_ACTIONS = {view: ["viewer","operator","approver"], pause: ["operator","approver"], approve: ["approver"], rollback: ["operator","approver"]}`. In the sample the operator token maps to role `approver`, and the role header `x-achl-role` can only lower it, for testing.
  - Routes:
    - `GET /cells` → deployment, active profile, stage, rates, flags `needs_fixture` and `feedback_down_high`.
    - `GET /releases/:digest`.
    - `POST /releases/:digest/approve {expectedRevision}`.
    - `POST /cells/:cell/pause|rollback {expectedRevision}`. A stale revision gets 409 `stale_revision`.
    - `GET/POST /fixtures`. An operator-added fixture starts as `draft`; `POST /fixtures/:id/approve|revoke`.
    - `PUT /roles/:role {providerId}`, `PUT /budget {limitUsd}`.
    - `POST /files/:id/release`, audited.
    - `GET /audit?limit=`.
  - `ACHL_ENABLED=0` makes `/api/achl/runs` return 503 and stops studies. It calls `learningSlot.cancelHolder()`, while receipts and audit stay readable.

- [ ] **Step 1: Write the failing tests**:
  - `exactly 3pp no revert`, `over 3pp revert`, `p95 over 110 % holds`, `insufficient stage holds`, `7 d revert`, `stage advance satisfied`.
  - `ledger 90/100 exact denominator`, `isolation violation fences immediately`, `emergency rollback no queue no cache`, `rejected digest no re-entry`.
  - `concurrent promote: one wins`.
  - `rbac viewer cannot approve`, `stale UI revision → 409`.
  - `emergency switch frees learning slot`.
- [ ] **Step 2: Run** `npx vitest run tests/achl/rollout.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): canary gates, rollback, emergency switch and admin API`.

### Task 14: `qualify.py` (D-5 evidence and paired cluster bootstrap)

**Files:**
- Create: `learner/achl_learner/__init__.py` (empty, no imports), `learner/achl_learner/qualify.py`, `learner/tests/test_qualify.py`

**Interfaces:**
- `qualify.py` uses the stdlib only and never imports `harness2`.
- `mulberry32(seed: int) -> Callable[[], float]` is bit-exact with the JS version:

  ```python
  def mulberry32(seed):
      a = seed & 0xFFFFFFFF
      def nxt():
          nonlocal a
          a = (a + 0x6D2B79F5) & 0xFFFFFFFF
          t = _imul(a ^ (a >> 15), 1 | a)
          t = (t + _imul(t ^ (t >> 7), 61 | t)) & 0xFFFFFFFF ^ t
          return ((t ^ (t >> 14)) & 0xFFFFFFFF) / 4294967296
      return nxt
  ```

  `_imul(x, y)` is `(x * y) & 0xFFFFFFFF`, the 32-bit wraparound of `Math.imul`.
- `paired_bootstrap(p: dict) -> dict`.
  - Inputs: `seed`, `replicates` (≥ 10 000), `comparisonsM` (≥ 1), `minBenefit`, `scoreMin` (default 0), `scoreMax` (default 1), `registeredDomains`, and `tasks[{groupId, domain, baselineSeeds, candidateSeeds}]`.
  - Output: `{ok, ciLower, ciUpper, candCoverage, baseCoverage, conservativeSensitivity, reason}`.
  - Algorithm:
    - A task mean is `None` if its seed list is empty or any entry is null or non-finite.
    - Sensitivity uses `(cMean ?? scoreMin) − (bMean ?? scoreMax)`.
    - Paired deltas are grouped by `(domain, groupId)`. Each domain needs ≥ 2 groups, else reason `INSUFFICIENT_GROUPS`.
    - Each replicate resamples groups per domain, in registered order, as `gs[int(rng()*ng)]`.
    - With `alpha = 0.05/M`: `ciLower = boot[floor(alpha/2*R)]` and `ciUpper = boot[min(R−1, floor((1−alpha/2)*R))]`.
    - Pass iff `ciLower > minBenefit and candCoverage >= baseCoverage and conservativeSensitivity > 0`.
- `decide_evidence(inp: dict) -> dict` returns `EvidenceDecision = {decision: "hold"|"reject"|"eligible"; policyValid: bool; evidenceSource: "none"|"official_and_internal"|"internal_only"; reasonCodes: [str]; preservedOriginalVerdict?: "FAIL"; fetchedRestrictedAssets?: False; retryScheduled?: bool; suspendActiveCanary?: bool; fallbackToPreviousRelease?: bool}`.
  - It never sees the risk class.
  - Precedence:
    1. Policy missing, conflicting or without a version → hold, `policyValid: False`.
    2. `devGroups ∩ holdoutGroups` → reject, `GROUP_LEAKAGE_DETECTED`.
    3. Any external FAIL → reject, with `preservedOriginalVerdict: "FAIL"` and the canary flags.
    4. `parentDigest != liveParentDigest` → hold.
    5. Missing negative controls → hold.
    6. Internal L0/L1/L2 FAIL → reject.
    7. Bootstrap not passing → hold.
    8. The latest external status:
       - PASS → `official_and_internal`.
       - BLOCKED_LICENSE: legally mandatory → hold; not in the allowed fallbacks → hold; otherwise `internal_only`.
       - INFRA_ERROR: agent crash → hold; below the retry limit → hold with `retryScheduled`; verified outage with `BLOCKED_INFRA` allowed → `internal_only`; otherwise hold.
       - UNSUPPORTED_DOMAIN: registered before execution → `internal_only`; otherwise hold.
       - None → hold, `MISSING_EXTERNAL_STATE`.
       - Any other status → hold, `EXTERNAL_<status>`.
    9. Otherwise eligible.
  - A `reject` or `hold` result forces `evidenceSource: "none"`.
- `new_evaluation_id() -> str` returns `"eval-" + uuid4().hex`.

- [ ] **Step 1: Write the failing tests**:
  - `test_mulberry32_matches_js`: the first 5 draws for seed 42 equal the values printed by `node -e` with the JS formula. Hardcode them after running it once.
  - `test_bootstrap_example`: reproduces `bootstrapExample` in `rust-lightweight-agent/benchmarks/achl/qualification-cases.json` (same `ciLower`).
  - `test_missing_grade_lowers_coverage_holds`.
  - `test_zero_score_is_valid_not_missing`.
  - One test per external status branch above.
- [ ] **Step 2: Run** `py -3.12 -m unittest discover -s learner/tests -p test_qualify.py -v`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): D-5 evidence decision and paired cluster bootstrap`.

### Task 15: Real contract driver passing the Rust suites

**Files:**
- Create:
  - `scripts/achl-contract-driver.mjs`
  - `app/achl/contract/lifecycle.ts`, `app/achl/contract/study.ts`, `app/achl/contract/qualification.ts`, `app/achl/contract/rollout.ts`, `app/achl/contract/routes.ts`, `app/achl/contract/index.ts`
  - `learner/achl_learner/contract_driver.py`, `learner/achl_learner/study_arms.py`
  - `tests/achl/contract.test.ts`

**Interfaces:**
- `scripts/achl-contract-driver.mjs`:
  - It is a regular file run by `node`. It reads every stdin line, then writes one reply line per request and exits 0.
  - It starts `tsx` through `import { register } from "tsx/esm/api"` and then imports `../app/achl/contract/index.ts`, so no build step is needed.
  - It uses a fresh `openAchlDb(":memory:")` per case.
  - `DRIVER_REVISION = "achlsvc-0.3.0"`.
  - It spawns Python once per batch with `py -3.12` (Windows) or `python3`, `-m achl_learner.contract_driver`, and env `{PATH, SYSTEMROOT, PYTHONPATH: <sample-code>/learner, PYTHONIOENCODING: "utf-8"}`. That process carries every `qualification_case` and every admitted `study_case` that has learner fields.
  - The route registry is `profiles`, `editorVersion` and `judgeVersion` from `../../rust-lightweight-agent/benchmarks/achl/route-cases.json`, resolved from the driver's own path. Only those top-level keys are read, never `cases`.
  - Every reply has `{schema: 1, caseId, driverRevision, reasonCodes: [non-empty], …}`. A malformed line gets `MALFORMED_JSONL`.
- Per-operation adapters. They translate field names and stage scenarios on the real modules; none reads `expected`.
  - `lifecycle_case`:
    - Build a `Lease` and `EventLedger` from `input.lease` and `input.events`.
    - Stage the scenario flags as real module calls:
      - `alreadyCommitted` → commit, then replay.
      - `projectionExpired` → `expireProjections`.
      - `crashAfterCommit && durableReceiptExists` → commit without the wake, then `rescanCommitted`.
      - `wakeupDropped && outboxPending` → `sweepOutbox`.
      - `killBeforeFinalUpload` → `killedBeforeUpload`.
      - `unprocessedAfterExpiry` → expire, then commit.
    - The reply is `ReceiptResult` plus `rescanRecovered`, `sweeperRecovered`, `deletionReconciled` (from `deletionConfirmed`), `grantRevoked: true`, `capacityReservedUntilAbsence: true`, `stateArchived: false`, `userCompletionBlocked: false` and `doubleCount` (receipt count > 1 for the run).
    - The run teardown in `oneshot` guarantees the last four fields. The adapter reads them from a teardown record written by `OneShot.finalizeForContract(lease)`. Add that method in this task as a thin wrapper over the real teardown, with a fake sandbox.
  - `study_case`:
    - `retentionCheck` → `retention.ts`.
    - Otherwise:
      - Seed buckets per tenant as scopes from `tenants[].buckets` (code from the bucket, else `input.code`; cancelled and infraFailed as excluded).
      - Set the budget from `budget` and charges.
      - Mark canary and active study state.
      - Run `findTriggers` + `admitStudy`.
    - If the study is admitted and the case has `reproduction`, `editAttempts` or `workbookCounterexample`, hand off to Python `study_arms.run(input)`:
      - `armOrder = ["visible_vs_deferred","single_workflow","repair_arm","recursive_k1"]`.
      - Reproduction stop: `BASELINE_DID_NOT_REPRODUCE`.
      - Invalid-edit retry: at most 1.
      - The k=2 budget includes `["editor","judge","teacher"]`.
      - The counterexample: a blind-sum candidate passes only if it claims no duplicate or derived sheet, misses no source sheet, and its total equals the sum of the non-derived amounts.
    - Merge the replies.
  - `qualification_case`:
    - Python `decide_evidence` (with `paired_bootstrap` for `internal.L2Bootstrap`), then TS `classifyRisk(effectiveDiff)`, then `finalDecision`.
    - The reply adds `evaluationId` and `policyVersion`.
  - `rollout_case`:
    - Seed a deployment from `liveState`.
    - Apply the present inputs through `admitCandidate`, `applySafety`, `resolveRelease` (from `resolutionContext`), `renderUserResult(userResult)`, `authorize(rbac)`, `casDeployment` per promotion, `cohortBucket` with a recheck of the live revision, monitoring, `checkLedger` and `evaluateStage`, in that order. The first terminal disposition wins.
    - `renderUserResult` is the UI-02 view model exported from `routes.ts`: `{userStatus, findingsCount, hasLimitations, claimsLegalValidity: false}`.
    - `stagesPct: [5,20,50,100]`. `rawUserContentExposed` is always false. `privilegesSeparated` comes from `ROLE_ACTIONS`.
  - `qualify_cell` / `negative_route`:
    - `qualifyCell` with a `StaticProbe` (`live: false`) or `judgeRoute(fault)`.
    - The adapter echoes `solverVersion`, `editorVersion` and `judgeVersion` from the registry.

- [ ] **Step 1: Write the failing test** `tests/achl/contract.test.ts`. It spawns the driver like `contract-driver-lib.mjs` does (scrubbed env, 15 s), feeds every case from the five case files, and asserts the reply count and `driverRevision`.
- [ ] **Step 2: Run** `npx vitest run tests/achl/contract.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement** the adapters and `contract_driver.py` (stdlib; it imports only `qualify` and `study_arms`).
- [ ] **Step 4: Run the Rust contract suites** from `rust-lightweight-agent/`, read-only, with no file changes there:

  ```powershell
  $env:ACHL_CONTRACT_DRIVER = (Resolve-Path ..\sample-code\scripts\achl-contract-driver.mjs)
  $env:ACHL_REQUIRE_REAL_DRIVER = "1"; $env:ACHL_EXPECTED_DRIVER_REVISION = "achlsvc-0.3.0"
  node --test benchmarks/achl/study.test.mjs benchmarks/achl/qualification.test.mjs benchmarks/achl/rollout.test.mjs benchmarks/achl/routes.test.mjs benchmarks/achl/checks.test.mjs
  cargo test --locked --test achl_lifecycle
  ```

  Expected: every Node test passes, and `achl_lifecycle` passes 16 of 16. The route suite reports 0 `live-qualified`, because no live probe exists here. If a case fails, fix the owning module, not the adapter ([D] §10).
- [ ] **Step 5: Record** the counts and the command in `docs/achl-ac-map.md` (created in Task 18; for now, a stub with this section).
- [ ] **Step 6: Commit** `feat(achl): real contract driver backed by BE and learner modules`.

### Task 16: Learner service on unmodified Harness²

**Files:**
- Create:
  - `learner/pyproject.toml`, `learner/Dockerfile`
  - `learner/achl_learner/{beclient,adapter,substrate,proposer,convert,worker,preflight,fcntl_shim}.py`
  - `learner/tests/{fake_be.py,test_convert.py,test_adapter_proposer.py,test_preflight.py,test_h2_demo.py}`

**Interfaces:**
- `pyproject.toml`:
  - `requires-python = ">=3.12,<3.14"`.
  - Dependencies: `harness2 @ git+https://github.com/google-research/harness2@6868817518876de8fd170c6a8354daca273b6191`. No other runtime dependencies. Dev: `pytest`.
  - If the image build has no network, `Dockerfile` installs from the build context `harness2=../../harness2`, after a step that fails unless `git rev-parse HEAD` equals `6868817518876de8fd170c6a8354daca273b6191`.
- `Dockerfile`:
  - `python:3.12-slim`, non-root uid 1001, no docker socket.
  - `ENTRYPOINT ["python","-m","achl_learner.worker"]`.
  - A build-time check fails if `opencode`, `bun`, `claude`, `codex` or `gcloud` is on PATH.
- `preflight.check() -> None` raises `PreflightError` if:
  - any of `opencode`, `bun`, `claude`, `codex` or `gcloud` resolves with `shutil.which`, or
  - any env var matching `^(OPENAI|ANTHROPIC|DEEPSEEK|ZAI|GOOGLE|AZURE_OPENAI)_API_KEY$`, `GOOGLE_APPLICATION_CREDENTIALS`, `VERTEX_*`, `CLOUDSDK_*` or `LITELLM_*` is set.

  It runs first in `worker.main()`.
- `fcntl_shim.install()`: on non-POSIX systems it puts a no-op `fcntl` into `sys.modules` (`LOCK_EX`, `LOCK_UN`, `flock`). It is used only by host-side tests. The container never needs it.
- `beclient.BeClient(base_url, token)` has one method per internal route of Task 12. It uses `urllib.request` with a 900 s timeout for rollouts and editor sessions.
- `adapter.AchlFixtureAdapter(be: BeClient, study: dict, root: Path)` is duck-typed to [H] `BenchmarkAdapter`:
  - `spec`: a `BenchSpec`:
    - `name="achl"`, `runs_root=root/"runs"`, `install_mode="workspace_config"`.
    - `prompts=BenchPrompts(work=<family task phrase with no "benchmark/evaluation/grader/rubric/score">)`.
    - `channels={"proposer": ChannelSpec("opencode","be/editor"), "selector": ChannelSpec("opencode","be/editor")}`. The placeholder kind is required by [H]; `BeProposer` ignores it.
    - `leak_globs=("expected*", "reference*")`.
  - `substrate`: `RustAgentSubstrate()`.
  - `tasks(split)`: fixture IDs. `domain_of`: the family.
  - `task_prompt` and `task_files` (a dir written from the fixture inputs).
  - `base_harness()`: a tree from the parent release items.
  - `execute(task_id, harness_dir, run_id, timeout=None) -> Path`. It is idempotent per `run_id` (if `root/executions/<run_id>/done` exists, return it). It converts `harness_dir` with `convert.tree_to_draft`, calls `be.rollout`, and writes `deliverables/`, `trajectory.md` and `verdicts.json`.
    - The verdict file is named `outcome.json` and holds only the keys `status` and `failedChecks`. No verdict text may contain an [H] grader marker (`pass_rate`, `passed_count`, `deterministic_eval_*` and the like).
  - `delivered`, `trajectory`, `deliverable_text`, `deliverable_files`.
  - `validate_tree(tree)`: raises `ValueError` for any path outside the convertible set of [D] §6.2.
  - `score(run_dir, task_id) -> dict | None`: `{"n_passed": k, "n_criteria": n}`, or `None` when the result is ungraded or unavailable.
- `substrate.RustAgentSubstrate`:
  - `name = "rust"`.
  - `surface()`: a `SurfaceSpec` with `always_on=("systemprompt.md","tool_descriptions/tool_guidance.md")`, `always_on_max=24000`, `skill_dir="skills"`, `skill_name_rule="must_match"`, `autotrigger_file=None`, `subagent_requires_mode=False`, `plugin_dir=None`, `hooks_file=None` and `reject_empty_always_on=False`.
  - `materialise(tree, dest)` writes the draft.
  - `execute` and `read_trajectory` delegate to the adapter.
- `proposer.BeProposer(Proposer)`:
  - Construction: `BeProposer(spec, be=be, study_id=…)`.
  - It overrides `call(self, mission, context_dir, label, *, system="", timeout=None, max_attempts=None, harvest=None) -> Reply`.
  - It tars `context_dir` (rejecting leak globs) and calls `be.editor_session`.
    - For `label.startswith("select.")` or `"experience."`, it returns `Reply(label, text, ok=True, workspace=None)`.
    - For a stage label (`inv1.a1`, `c1.a1` and so on), it untars the returned tree into `Path(context_dir)/"harness"` and returns `Reply(label, text, ok=True, workspace=Path(context_dir)/"harness", cost_usd=charge or 0.0)`.
  - It appends each reply to `self._calls`.
  - A BE 402/412 raises `ProposerError`.
- `convert.py`, stdlib only:
  - `tree_to_draft(tree_dir) -> {"items": [...], "manifest": {...}, "diff": [...]}`. It follows the mapping in [D] §6.2.
    - `skills/<x>/SKILL.md` becomes a skill.
    - `systemprompt.md` becomes a prompt.
    - `tool_guidance.md` lines `active: a,b` and `deferred: c` give the narrowing lists.
    - `scripts/`, `plugin/` and `sub_agents/` give a diff entry `{kind: "code"}`.
    - Unknown paths give `{kind: "unknown"}`.
  - `experience_to_lesson(experience_md) -> dict | None`. It returns `cue`, `lesson`, `evidence` and `confidence` from the [H] `EXPERIENCE.md`.
- `worker.main()` loop, polling every 30 s:
  1. `preflight`.
  2. `triggers`.
  3. Lease the study.
  4. Reproduce with baseline rollouts on dev fixtures. If not reproduced, PATCH `unreproduced`.
  5. Run the cheap arms in `study_arms.ARM_ORDER` as release drafts through `rollouts`.
  6. If unresolved and the budget allows, call [H] `run_domain(family, dev_ids, 1, adapter=…, prop=BeProposer, selector_prop=<same>, runs_root=…, library_root=root/"library"/cellRef, modes=("agg",))`. Mode `seq` or k = 2 runs only if `remaining(budget)` covers it ([A] FR-LRN-05). An [H] abstention or an invalid tree means "no candidate", and the baseline stays.
  7. Take the adopted tree of the last task and the library lessons.
  8. Run holdout rollouts for baseline and candidate.
  9. Call `qualify.decide_evidence` with the external status `UNSUPPORTED_DOMAIN` registered by policy.
  10. POST the evaluation and the candidate.
  11. PATCH `done`.

- [ ] **Step 1: Write the failing tests** (`fake_be.py` is an `http.server` implementing the internal routes with scripted replies):
  - `test_convert_maps_components`, `test_convert_marks_scripts_as_code`.
  - `test_preflight_rejects_tools_and_keys`.
  - `test_execute_idempotent_by_run_id`, `test_no_grader_markers_in_evidence`.
  - `test_beproposer_stage_returns_workspace`.
  - `test_run_task_k1_agg_and_seq_through_fake_be`: [H] `run_task` with the real adapter and a scripted `BeProposer` completes with status `ok` for one fixture.
  - `test_h2_demo_unmodified`: runs `harness2-demo --output <tmp> --k 2` and asserts 2 tasks and 28 executions.
- [ ] **Step 2: Run** `docker compose -f deploy/docker-compose.yml --profile learn run --rm learner python -m pytest -q /app/tests`. Expected: FAIL. The [H] tests need Linux; `test_convert` and `test_preflight` also run on the host with `py -3.12 -m pytest learner/tests/test_convert.py learner/tests/test_preflight.py`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the same commands. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): learner service on unmodified Harness² 6868817`.

### Task 17: Web chat verified-run mode and admin view

**Files:**
- Create: `web/src/VerifiedRun.tsx`, `web/src/Admin.tsx`, `web/src/achl.test.ts`, `web/e2e/achl.spec.ts`
- Modify:
  - `web/src/api.ts`: `listTemplates`, `suggestTemplate`, `uploadFile(file: File): Promise<{id; scanStatus}>` with a raw `fetch` and the `x-file-name` header, `startVerifiedRun`, `sendFeedback`, `fileUrl(id)`, and the admin calls.
  - `web/src/events.ts`: apply `achl.stage` and `achl.result`.
  - `web/src/Chat.tsx`: the composer gains `📎 Attach` and the template picker; the ⓘ suggestion appears for free text with attachments.
  - `web/src/App.tsx`: `View` gains `"achl-admin"`.

**Interfaces:**
- Consumes the routes of Tasks 10 and 13.
- Text and states, per [D] §4.4:
  - Result statuses `verified | incomplete | failed | cancelled`.
  - Scan badge `clean | pii_warn | secret_blocked | scan_failed | pending`. The download button is disabled unless `canDownload`, and `pii_warn` asks for confirmation.
  - The card always shows "Checks prove structure, not business or legal correctness" and "Names not checked".
  - Feedback is 👍 / 👎 plus a reason select from the fixed enum, with no free text.
- Admin view:
  - A cells table with profile, stage, rates and flags.
  - Release detail with approve, pause and rollback (sends `expectedRevision`).
  - Fixtures with approve and revoke.
  - Roles and budget.
  - File release and audit list.
  - A `local` profile badge on every decision.

- [ ] **Step 1: Write the failing unit tests** in `web/src/achl.test.ts`: `applyEvent` folds stages in order, the result card text never contains "correct" or "legally", and download is disabled while pending.
- [ ] **Step 2: Write the failing Playwright test** `web/e2e/achl.spec.ts`, run through `npm.cmd run e2e` with a scripted bridge and checker (`E2E_ACHL_SCRIPTED=1` swaps `bridgeFactory` and `checker` in `scripts/e2e.ts`). The scenario:
  1. Attach `q4.xlsx`.
  2. The suggestion appears; accept it.
  3. The stages stream.
  4. The verified card shows a download.
  5. A second message starts a new run ID.
  6. A free-text message with no template goes to normal chat with no card.
  7. 👎 + `missing_part` changes only the admin counter.
- [ ] **Step 3: Run** `npm.cmd --prefix web test` and `npm.cmd run e2e`. Expected: FAIL.
- [ ] **Step 4: Implement.** Reuse the existing `Chat` reducer and SSE. Do not add a router.
- [ ] **Step 5: Run** the same commands. Expected: PASS.
- [ ] **Step 6: Commit** `feat(achl): verified-run chat mode and ACHL admin view`.

### Task 18: Compose wiring, sweep and traffic jobs, live loop and acceptance map

**Files:**
- Create: `scripts/achl-sweep.ts`, `scripts/achl-traffic.ts`, `scripts/achl-live-loop.ts`, `docs/achl-ac-map.md`, `tests/achl/privacy.test.ts`
- Modify: `deploy/docker-compose.yml`, `.env.example`, `README.md`, `package.json` (scripts `achl:sweep`, `achl:traffic`, `achl:live`)

**Interfaces:**
- Compose:
  - Service `learner` (profile `learn`): build `../learner`, `network_mode: host`, volume `learner-data:/data`, env `AGENT_LEARNER_URL=http://127.0.0.1:${AGENT_LEARNER_PORT}`, `AGENT_LEARNER_TOKEN` and `ACHL_THRESHOLD_PROFILE`. No app data volume, no docker socket, no provider keys.
  - Build targets `agent-achl` and `checker` (profile `build`).
  - The `app` service gets env `ACHL_ENABLED`, `AGENT_LEARNER_PORT`, `AGENT_LEARNER_TOKEN`, `ACHL_THRESHOLD_PROFILE`, `ACHL_SANDBOX_IMAGE` and `ACHL_CHECKER_IMAGE`.
- `achl-sweep.ts`: runs the stable release on every approved dev fixture through `OneShot.runFixture` with `origin=sweep`, on the learning slot.
- `achl-traffic.ts`: posts fixture tasks through `POST /api/achl/runs` with `origin=synthetic_traffic`, labelled in admin.
- `achl-live-loop.ts`: the live gate of [D] §12. It prints a pass/fail line per step and exits non-zero on the first failure. The steps:
  1. One run per family reaches a receipt.
  2. A seeded `OFFICE_COVERAGE` trigger under the `local` profile.
  3. A study is leased.
  4. The cheap arm produces an R1 release.
  5. The canary starts automatically.
  6. A forced rollback.
  7. If the cheap arm fails, an editor R2 candidate waits in review.
  8. The audit shows every step.
  9. The proxy log maps every model request to a `providers` row.

- [ ] **Step 1: Write the failing test** `tests/achl/privacy.test.ts` (AC-06).
  - Setup: run a scripted user run in which the marker `ZZ-PRIVATE-7781` appears in the prompt, an upload name, upload content, tool output and an error string. Then drain the projector, run triggers, and run one scripted study through the internal API with a fake learner.
  - Assert: the marker is absent from every `achl_*` table except `achl_file` (the user's own file row) and `sessions/events` (the user's own transcript). It is also absent from the outbox, gaps, buckets, feedback counters, the internal API responses and captured log lines.
- [ ] **Step 2: Run** `npx vitest run tests/achl/privacy.test.ts`. Expected: FAIL until wired, then PASS after Steps 3–4.
- [ ] **Step 3: Implement** the compose changes, the scripts and the `.env.example` keys. In the README, cover:
  - building the images (`scripts/build-image.sh --achl`, the checker build);
  - enabling ACHL;
  - setting the editor role and budget (Q-1);
  - the threshold profiles;
  - the emergency switch;
  - the measured scan precision and recall from Task 9;
  - the statement that every release is `internal_only` and no official score is claimed.
- [ ] **Step 4: Write `docs/achl-ac-map.md`.**
  - List every [A] AC-01..28 with the test that proves it, or "out of scope for the sample" plus the reason. For example, official L3 coverage maps to D-8.
  - Keep the results of the five Rust suites and `achl_lifecycle` from Task 15.
  - Keep mocked, local-profile and internal-only evidence in separate columns.
- [ ] **Step 5: Verify.**

  ```powershell
  npm.cmd run typecheck; npx vitest run; npm.cmd --prefix web test; npm.cmd run e2e
  py -3.12 -m unittest deploy/test_achl_bridge.py deploy/checker/test_scan.py
  docker compose -f deploy/docker-compose.yml --profile learn run --rm learner python -m pytest -q /app/tests
  ```

  Expected: all green. The live loop `npm.cmd run achl:live` needs OpenSandbox, a configured provider, an editor role and a budget (Q-1). Run it only when those are set, and record its output in `docs/achl-ac-map.md`. Until then, mark it blocked on Q-1 and do not claim it passed.
- [ ] **Step 6: Commit** `feat(achl): compose wiring, sweep and traffic jobs, AC map`.
