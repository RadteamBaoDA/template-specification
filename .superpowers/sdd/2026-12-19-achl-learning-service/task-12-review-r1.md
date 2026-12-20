# Task 12 review r1 (a188bc5..c314c01)

Diff read in two passes (internal-api.ts in full from the checkout; learning-slot/oneshot/main/tests from the diff). Focused outside checks: releases.ts (createRelease/diffReleases/finalDecision/setReleaseStatus/casDeployment), triggers.ts admitStudy, budget.ts, tarpack.ts, learner beclient/worker/adapter/convert/proposer, fake_be.py, harness2 recursion.py/selection.py/library.py, spec §4.2/4.3/§DB table, plan Task 13. No tests re-run.

**What is good:** bearer check runs before the body parser; `timingSafeEqual` only on equal-length buffers (length mismatch → 401, no throw). Every body uses an `only()` key allowlist, so the learner cannot send a cell, risk class, parent or status. Risk comes only from `createRelease` → `diffReleases` against the DB parent. Item sha256 is checked against the text, and `verifyPackage` refuses an approved id reused with different text. Tar input reuses the hardened `readTar` (no links, safe names, entry cap). The listener binds to loopback only, under the right condition. `serial` frees the slot in `finally` when the run throws. `wireGrantUsage` is the only `onUsage` setter and oneshot has no direct `charge`, so nothing is charged twice. Shapes match `beclient.py` / `fake_be.py`.

## Spec compliance: ❌

### Important

**I-1: The candidate package is not bound to the evaluation that qualifies it.** `internal-api.ts:498-523`, `:573-589`, `:243-257`, `:445`.
- `achl_evaluation` pins only `{parentDigest}`. At candidate time the BE never compares the candidate digest with anything that was evaluated.
- A lesson can be added only at `/candidates`. `packageDraft` allows `items` and `manifest` only (`:445`), and `parseDraft` is called there without `lessonRaw`. So a candidate with a lesson is by construction a package that never ran on holdout. That breaks spec §5 l.491 ("the candidate … together with the library lessons … is then judged on holdout fixtures").
- Without a lesson, any R0/R1 item set can cite any evaluation of the study and become `candidate` (canary-ready). The verdicts in the evaluation are learner-reported and never compared with the rollouts the BE actually ran. The spec table keys `achl_evaluation` by (study, arm, fixture, seed, attempt) with pinned identities, but the code stores one learner-reported `paired` row with `fixture_id='*'`.
- Fix:
  - Accept `lesson` in `packageDraft`.
  - Record each rollout the BE ran (study, fixture, package digest, code) in `achl_evaluation` rows.
  - At `/candidates`, require BE-recorded rollouts of this exact digest for the study's holdout fixtures. Otherwise add `EVALUATION_MISMATCH` and hold.
  - At minimum: pin the candidate digest in the evaluation and compare it.
- The implementer's concern 4 confirms this. Their rationale ("tied by study and evaluation id") is the gap, not a mitigation. R2 review only covers the lesson case.

**I-2: A missing gate counts as a pass.** `internal-api.ts:582-589`.
- Only `FAIL` changes the decision. `suiteResults: {}` with an `eligible` evidence decision yields `candidate`.
- Spec §4.3: "Evaluating → Canary: R0 or R1, L0–L2 pass". "Held: missing or incomplete evidence".
- Fix: an eligible decision requires `L0`, `L1` and `L2` all `PASS`. A missing gate, or any value other than PASS or FAIL, adds `EVIDENCE_INCOMPLETE` and holds.

**I-3: The eligible decision is neither atomic nor recorded.** `internal-api.ts:548-549`, `:610-649`.
- `createRelease` commits the row as `candidate` in its own tx. Review, held and rejected are applied afterwards by `setReleaseStatus`, which opens its own `BEGIN IMMEDIATE`.
- Eligible writes nothing: no audit row with reasons, risk class or evaluation id. So a release that was decided eligible and one that never got a decision look the same to Task 13's `admitCandidate`.
- If anything throws (or the process dies) between `createRelease` and `setReleaseStatus`, a release decided `hold`/`reject` at R0/R1 is left as `candidate`, which this API defines as canary-ready.
- Mapping eligible to `candidate` is acceptable, since `ReleaseStatus` has no canary-ready value, but only with a durable marker.
- Fix:
  - Insert the release and apply the decision in one tx (inline the status UPDATE and the audit, because `setReleaseStatus` cannot nest).
  - Audit every decision, eligible included, with its reason codes and risk class.
- Spec l.293: "every decision record carries the active profile name". No audit row here carries it.

**I-4: `main.ts:189` silently rewrites deployment rows on every boot.** Nobody asked for this.
- `UPDATE achl_deployment SET threshold_profile = ?` bypasses `casDeployment`, which already supports a `thresholdProfile` patch (`releases.ts:385/396`). It runs with no revision bump, no audit and no scope filter.
- With the default config (`ACHL_THRESHOLD_PROFILE` defaults to `local`, `config.ts:137`), every `production` deployment is flipped to `local` at each start. An operator's per-cell choice is reverted.
- The spec treats the profile as policy: decision records carry it, and local evidence can never make a cell production-eligible.
- Fix: seed only the new row with `settings.thresholdProfile` (the `INSERT OR IGNORE` at `releases.ts:409`, or `seedBaselineReleases`). Leave existing rows to the Task 13 admin through `casDeployment`.

**I-5 (plan gap, needs a ruling): the solver is the newest `achl_route` row.** `internal-api.ts:169-174`.
- Spec l.460: "the solver of a study is the cell's pinned profile".
- `CellIdentity.profile` is a constant in the sample, and no table maps a profile to a provider. With more than one routed provider, a study runs on whichever provider was routed last, which may not be the solver whose user runs triggered it. Lessons are bound to the solver profile (l.366).
- The implementer flagged it (concern 1).
- Fix: the controller decides the binding, for example a deployment/cell `solver_provider` set at seed or admin. Until then, refuse with 412 when more than one provider is routed, rather than picking one.

### Minor

- **M-1** `:334-336`: re-leasing a lapsed study skips `startable` / the canary check (`dep.candidate`), so a study can be re-leased while the cell is in canary. There is also no lease epoch: the old worker can keep using the same `studyId`. That is harmless with one learner process.
- **M-2** `:374`: `PATCH {status: <current>, heartbeat}` returns before `touch`, so the heartbeat does not extend the lease (ruling 5). The real learner never heartbeats, which keeps the impact low.
- **M-3** `:142-148`: `liveStudy` lets evaluations and candidates through for a study still in `leased` (never `reproduced`). The negative control is then only the learner's claim. Require `reproduced` on `/evaluations` and `/candidates`.
- **M-4** `:508`, `:533`, `:588`, `:644/648`: reason codes and `scoreStatus` sent by the learner are free `[A-Za-z0-9_]{1,64}` text. They are written to `achl_audit` and to the release status reasons. AR-1 allows only fixed enums there. Check them against the known reason-code set.
- **M-5** `:328`: `ident.family === GENERAL_CELL` compares a family with the cell constant `"general"`, so it is a dead check. It should test `t.cell`. `liveStudy` covers the case on later calls.
- **M-6** Audit gaps:
  - Unknown paths (`:659`) and body-parser failures (413 / invalid JSON) write no audit row, although every request must.
  - Every unauthenticated request does write a row (`:110`). That makes the append-only table unbounded; the listener is loopback-only.
- **M-7** `learning-slot.ts`: a crash while the slot is held leaves the row held. After a restart every eval/editor request gets 503 `learning_slot_busy` for up to 30 min. Clear the row in `startServers` (one process owns it).
- **M-8** `oneshot.ts` `confirmCleanup`: when the 20 background retries fail, nothing durable records the pending cleanup. A leaked eval/editor sandbox is never reconciled after a restart, unlike `RunLifecycle`.
- **M-9** `oneshot.ts` constructor: the disposer returned by `onCancel(...)` is discarded, so cancelers pile up in the module-level set, one per OneShot instance (tests).
- **M-10** `:232-237`: Harness² `selection.py:494-499` keeps a `confidence:` key even when its value is empty. `confidence: ""` makes the request 400 `invalid_lesson`, and `worker.py` then fails the whole study. Treat an empty optional field as absent.
- **M-11** `:641`: once a digest is `held` it can never be re-qualified, for example a hold for `EVALUATION_MISSING` followed by a real evaluation. Spec §4.3 has "Held → Evaluating: new independent evidence".
- **M-12** Draft rollouts:
  - `buildPackage` refusals (shebang, size) come back as 502 `run_failed`, not 422 (`failure()` `:414-428`).
  - Every draft rollout leaves a package under `dataDir/packages/` with no GC.
- **M-13** Holdout rollouts return full `deliverables` and `trajectory`, so the holdout task content reaches the learner even though `/fixtures` hides the prompt. The spec only requires hiding expected properties. Consider returning only `code`, `verdicts` and `chargeUsd` for holdout.
- **M-14** Budget race (`:454-456`, `:482-484`): `guardBudget` runs before `queue`. N concurrent rollout/editor requests all pass, then run one after another and each one charges. The real learner sends requests one at a time, so the overspend is bounded. Still, move the check inside the slot (a preflight run after `acquire`).
- **M-15** Process: by the report's own account, the tests were not written first.

### Checked and not a defect
- **Exactly one prompt and one skill → 422.**
  - During recursion, Harness² records a rollout that raises as dead (`recursion.py:282-300`). The tree adopted on the last task has therefore rolled out.
  - A cheap-arm skill switch replaces the one skill dir, so it passes.
  - Parent lesson items are not put back into the learner tree (`adapter._parent_items`), so they never reach `parseDraft`. They show up as `context_bounds` (R0).
  - One cost remains: a tree with several skills fails with no distinguishable reason. That is a contract note for Tasks 15/16.
- **Editor tar:** input and output both go through `readTar`. The output keeps only `harness/` with the prefix stripped, which matches `proposer._untar(…/harness)`.
- **User runs:** they never enter `serial`. The test that expects 202 while the slot is held, followed by `cancelHolder` → 502, is sound.
- **`wireGrantUsage`:** wired once, with no double wiring and no second charge path.

## Code quality: Changes required
I-1 to I-4 must be fixed. I-5 needs a controller ruling and the interim 412 guard. The Minor items can wait until the whole-branch pass, except M-3 and M-7, which are one-liners.
