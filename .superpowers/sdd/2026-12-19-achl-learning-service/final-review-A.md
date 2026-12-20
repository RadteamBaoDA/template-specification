# Final whole-branch review — part A (backend)

Branch `feat/achl-learning-service`, base `3beae1f`, head `a44486f`. Scope: `sample-code/app/**`, `sample-code/deploy/**` (minus `docker-compose.yml`), `sample-code/scripts/**`, `sample-code/achl-seed/**`, backend `sample-code/tests/**`, plus the seams `internal-api.ts` (learner) and `routes.ts`/`admin.ts` (web). Read-only; nothing was run beyond the suite results already on record for `a44486f` (vitest 668/668, typecheck clean).

Done in passes: pass 1 covered the end-to-end flow modules (`oneshot`, `receipt`, `projector`, `triggers`, `budget`, `learning-slot`, `internal-api`, `releases`, `rollout`, `resolve`, `retention`, `admin`, `routes`, `files`, `checker`, `main`, `db`, `proxy`/`sandbox` diffs). Pass 2 covered `deploy/checker/*`, the scripts (`achl-sweep`, `achl-traffic`, `achl-lib`, `sweep`, contract driver) and the carried-ledger items. `bridge-client.ts`, `achl-bridge.py`, `fixtures.ts`, `templates.ts`, the rest of `packages.ts`, `e2e.ts`, `live-loop`, `preflight` were skimmed only for the seams they expose.

## Strengths

- Release creation is default-deny: `diffReleases` binds to the DB parent, the package is re-verified, and a sha mismatch against an existing catalog id is refused. Release + decision write in one tx; every deployment move is CAS on `revision`.
- Every re-admission path (approve from review/suspended, reactivate, rollback, revert) checks `servableContent`/`restorable`, so a revoked item cannot come back through the normal paths.
- Receipt intake is properly fenced (ledger generation/epoch/binding plus the DB fence against `achl_run`), replay/expiry handled, projection validated against a closed schema, and commit + inline projection happen in one tx.
- Checker is fail-closed end to end: privilege-separated `run-checks.mjs` → `scan.py` (uid 1001) → `checks-runner.mjs` (uid 1000, own pgid), exactly-one-line stdout acceptance, `parseCheckerStdout` strips detail, `evaluate` treats any anomaly as fail. Egress probe includes the execd loopback and kills in `finally`.
- AR-1 discipline is good: error handlers return codes only, the only runtime log line is the listen banner, cell refs and study keys are HMACs, holdout rollouts strip trajectory, internal API bodies are key-allowlisted.
- Internal API: bearer with `timingSafeEqual`, bound to 127.0.0.1 only when a token is configured, 503 under emergency, every request audited. Proxy policy fails closed for ACHL grants; unknown usage blocks paid work instead of being ignored.
- `SEED_SCOPE = "local"` is used consistently; no second scope leaks in.
- Archive hardening (tar/zip traversal, macro/magic checks, content-addressed blobs) is solid.

## Issues

### Critical

None.

### Important

**I-1. A cancelled, killed or crashed run freezes its canary stage forever.**
`app/achl/oneshot.ts:917` sets `killedBeforeUpload` for every halted run except `expired`; `app/achl/receipt.ts` (killedBeforeUpload branch, ~303-317) then writes nothing. `ledgerFor` (`app/achl/rollout.ts:79-84`) counts a run with no receipt as `absent`, `checkLedger` sets `frozen: l.absent > 0` (`rollout.ts:69`), and the tick adds a missing-check delta (`rollout.ts:379`). `evaluateStage` only reverts on the 168 h timeout when counts are short, and the guardrail hold has no timeout. The same happens for runs orphaned by a restart (`runs.ts` recover marks the session failed, no receipt) and for a `RELEASE_MOVED` retry whose cleanup failed.
Why it matters: one user pressing Cancel on a canary-arm run holds the canary indefinitely; while a canary is live, studies for that cell are suppressed, so the cell's learning stops too. The comment at `rollout.ts:63` says cancelled runs should count, so this is a bug, not a design choice.
Fix: for halted runs commit a terminal receipt (outcome `cancelled`/`killed`, no projection, no outbox, no bucket), or in `ledgerFor` treat an assignment whose `achl_run` is terminal or whose lease has expired as `cancelled`; only runs with a live lease are `absent`. Add one test: cancel a canary-arm run, tick, stage is not frozen.

**I-2. The canary ledger counts non-user origins.**
`ledgerFor` (`rollout.ts:74-90`) filters by cell, digest and time only. `bucketSignals` (`rollout.ts:116-117`) restricts to `origin IN ('user','synthetic_traffic')`. `solve()` in `oneshot.ts` records an assignment for every origin, so sweep runs (origin `sweep`, stable digest, failure-reproducing dev fixtures) and learner eval rollouts (`internal-api.ts` accepts any non-rejected release of the cell, including the canary digest) enter the canary ledger and the stable comparison.
Why it matters: sweep fixtures are chosen to fail, so they drag the stable arm's rates and distort the quality gate; the mismatch between the ledger (all origins) and the bucket signals (two origins) also produces spurious `monitoringMissing` holds (ledger item New-4).
Fix: add `AND a.origin IN ('user','synthetic_traffic')` to the `ledgerFor` query (same origin set as `bucketSignals`); optionally refuse learner rollouts on a digest that is the cell's live canary.

**I-3. The learning loop cannot run without hand-written SQL.**
No production code writes `achl_route` (route qualification), `achl_route_price`, or calls `reconcileUnknown` (grep: only `scripts/e2e.ts` inserts `achl_route`; README step 2 asks the operator to add the row by hand; prices are not mentioned). Without a price, `wireGrantUsage` in `budget.ts` records every study grant charge as unknown → `remaining()` returns null → `guardBudget` answers 402 after the first rollout, and `unreconciledUnknowns` blocks `admitStudy` for the whole scope with no route to reconcile. User runs also need the route row (`oneshot.ts` ~320, `route_not_qualified`).
Why it matters: an operator following the documented flow gets a learning service that stops after one rollout and cannot be unstuck from the admin UI.
Fix: admin routes (configure role, audited, in tx) to qualify a route, set its price, and reconcile an unknown charge; document them in the README step that today says "add the row".

**I-4. User files are never deleted.**
`files.ts` sets `expiresAt = 7 d`, but expiry only hides the file from download (`routes.ts` ~94). Nothing deletes `achl_file` rows or blobs under `data/files/<sha>` (grep: only `admin.ts` release update and `db.ts` schema touch the table; `retention.ts` has no file pass). This includes outputs held as `secret_blocked`/`pii_warn`. Spec §7 gives `files.ts` "deletion at the [S] retention limit".
Why it matters: user content (and blocked secrets) persists on disk indefinitely, contrary to the privacy promise, and disk grows without bound.
Fix: in `retention.enforce`, delete expired `achl_file` rows and then blobs whose sha256 no remaining row references (content-addressed, so refcount by sha). One test: expired file row and blob gone after enforce; shared blob kept.

**I-5. (ledger T9) detect-secrets can report "clean" on a file it never read.**
`deploy/checker/scan.py:59-65` — `_secret_findings` calls `sc.scan_file(path)`; detect-secrets swallows IOError/decoding errors inside `scan_file` and returns no findings. There is no check that any line was scanned. The scan is the download gate for user outputs, so a false clean releases a secret to download.
Why it matters: security false-negative on the shipped user path; the fix is a few lines.
Fix: scan the in-memory text instead (`scan_line`/`_process_line_based_plugins` over `text.splitlines()`), or after `scan_file` fail closed when `text` is non-empty and detect-secrets reports zero scanned lines (e.g. re-read the temp file and compare length, or wrap with a sentinel line that must be found). Add a test with an unreadable temp path → scan returns failure, not clean.

### Minor

**M-1. Emergency switch also 503s downloads, templates and feedback.** `routes.ts:56` — `need()` throws `achl_disabled` for every user route. Spec §11/[A] NFR-04: under the switch "existing receipts stay readable and the pinned baseline package remains usable". 503 on `POST /runs` is plan-sanctioned (plan line 651); 503 on `GET /files/:id` and `GET /templates` is not — users lose access to outputs they already received. Fix: gate only run creation and feedback writes.

**M-2. `revokeItem` and `erase` have no production entry point.** Only tests and `contract/study.ts` call them, so §6.2 operator revocation is unreachable. Also `revokeItem` (`releases.ts:412-429`) suspends releases but does not call `revertDeployments`, leaving the stable pointer on a suspended release (→ `NO_AUTHORIZED_RELEASE` once the baseline is retired). Fix when wiring an admin route: call `revertDeployments` in the same tx.

**M-3. Pause has no resume, and a paused canary never times out.** `admin.ts` pause sets percent 0; there is no resume route; `rollout.ts:364` skips paused deployments before any 168 h check. The cell stays blocked (studies suppressed) until an operator thinks to roll back. Fix: add resume, or let the timeout apply to paused deployments.

**M-4. A persisted emergency does not stop boot-time writers.** `main.ts:177-216` captures `envEnabled` before `applyPersistedEmergency` (`main.ts:180`), so `seedAchl`, `seedBaselineReleases`, the `learning_slot` clear and the projector still start after an emergency was set from the admin UI. Fix: decide `envEnabled` after applying the persisted flag (`const enabled = settings.achlEnabled` after line 180).

**M-5. `close()` leaves OneShot runs running.** `main.ts:257-270` closes the DB without halting in-flight runs: sandboxes leak until TTL and late writes hit "database is not open". Fix: halt OneShot sessions before `achlDb.close()`.

**M-6. Unbounded in-memory/disk growth.** `GrantStore` totals in `proxy.ts` are never pruned; draft packages accumulate under `data/packages` (ledger M-12). Fix: drop totals on grant revoke/expiry; delete draft packages not referenced by a release in the retention pass.

## Ledger triage

| Item | Ruling | Notes |
|---|---|---|
| Learner can claim `reproduced` (`internal-api.ts:437`) | Carry | Holdout evidence and candidate gates still use BE-recorded evaluations; `liveStudy(…, true)` requires the status. Cheap hardening: require a BE-recorded parent-arm evaluation with `code == study.code` before accepting `reproduced`. |
| Latest-attempt-wins holdout (`internal-api.ts` ~520) | Carry | Spec §10 assigns holdout gating to the learner; canary quality gate backstops. Recommend aggregating all attempts and refusing eligibility on any baseline-pass/candidate-fail pair before auto-canary is enabled. |
| `deletionConfirmed` always false at commit (`oneshot.ts:916`) | Carry | Not persisted into learning stores; sandbox deletion is tracked by `sessions.cleanup`. |
| T9 detect-secrets IOError swallow | **Must fix** | I-5. Still present at `scan.py:65`. |
| `revokeItem` on held releases | Carry | Held is inert: no writer moves held→evaluating/canary; approve accepts only review/suspended; reactivate checks `servableContent`. See M-2 for the separate pointer gap. |
| Silent tx nesting guard (`db.ts` `tx()`) | Carry | No current caller nests `commitReceipt`/drain in an outer tx. Recommend throw-on-nest for those two. |
| T7 checks.mjs: `code.tests` forged pass via printed TAP + `process.exit(0)` | Carry (owner open point) | Owner file is read-only. Affects eval runs only; user runs skip `code.tests`/`web.action`. |
| T7 checks.mjs: `web.action` `vm` escape | Carry (owner open point) | `vm` is not a boundary, but it runs inside the uid-1000 subprocess in a no-egress checker sandbox. |
| T7 code-executing checks last | Closed | Code family order is `code.boundary`, `code.tests`. |
| execd loopback | Carry | Probe is fail-closed and includes 127.0.0.1:44772; needs live verification (Q-1). |
| T8 binding optional fields | Carry | `oneshot` always passes them. |
| Single scope ruling | Closed | `SEED_SCOPE` verified everywhere. |
| P-2 sweep origin deviation | Carry, but see I-2 | Origin `sweep` is fine; its runs must stay out of the canary ledger. |
| New-4 `monitoringMissing` origin mismatch | **Must fix** | Folded into I-2. |
| Note→T13 retention deleting evaluations | Closed | `retention.enforce` no longer deletes evaluations. |
| Note→T13 erase deployment revert | Closed | `erase` calls `revertDeployments`. |
| I5 p95 bins | Carry (owner open point) | — |
| T10 flaky tests | Carry | Suite green at head. |
| M-1 re-lease skips canary check | Carry | Minor; lease is re-checked at admit. |
| M-12 draft packages no cleanup | Carry as Minor | M-6. |
| T5/T6/T7/T9 deferred minors | Carry | No user-visible effect found. |
| M-8 admin-released blocked output, T14/T16 learner minors, T17 R1-M1/N1 | Reviewer B | Out of part-A scope. |

## Declined to judge

- `POST /runs` 503 under emergency — plan line 651 sanctions it.
- Single-operator token auth model with header-lowered admin role — sample design choice.
- Sweep spends outside the budget — operator-run job by design.
- `mocked` qualification passes `enforce` — AC-24 design.
- ASCII-only file names in `sanitizeName` — conservative and documented.
- Live OpenSandbox behaviour (egress, TTLs, execd) — blocked on Q-1, cannot verify here.
- Owner commit `3beae1f` Rust compile break and `pdf_extract` size cap — out of scope per brief.
- `rust-lightweight-agent/`, `harness2/` — read-only, out of scope.
- Learner, web, `docker-compose.yml`, README, docs — reviewer B.
- Skimmed-only files (`bridge-client.ts`, `achl-bridge.py`, `fixtures.ts`, `templates.ts`, rest of `packages.ts`, `e2e.ts`, `live-loop`, `preflight`) — no findings, but not read line by line.

## Recommendations

1. Fix I-1 and I-2 together in `rollout.ts`/`oneshot.ts`; they share the ledger and one test file covers both.
2. Fix I-5 with a fail-closed scan of the in-memory text; it is the cheapest security fix on the user path.
3. Add the admin route/price/reconcile endpoints (I-3) before anyone tries the live loop (Q-1), or the first live run will stall on 402.
4. Add the file retention pass (I-4) in the existing hourly `retention.enforce`.
5. Pick up M-1 and M-4 in the same small change to the emergency path.

## Assessment

Ready to merge? **With fixes** — Critical 0, Important 5, Minor 6.
