### Finding Verdicts (ADDRESSED | NOT ADDRESSED, file:line)

Line numbers refer to the files at 9effa77. The `internal-api.ts` lines are close to the new-side hunk offsets.

1. **I-1 + (A), evaluation binding: ADDRESSED.**
   - **Recording.** `recordRollout` (`internal-api.ts` ~460-470) writes one `achl_evaluation` row per BE-run rollout, from the `runFixture` result only: arm `parent` or `cand:<result.packageDigest>`, fixture, `{parentDigest, packageDigest, split, code}`, the sanitized verdicts, and the BE charge. The row is written only after `runFixture` returns. A failed run writes no row.
   - **What the arm records.** `packageDigest` comes from `pkg.digest` in `oneshot.ts:433`. For a draft, that is `buildPackage(packageInput(parent, ident, draft))`. It is never a learner value.
   - **`/evaluations`.**
     - `holdoutVerdicts` (~473-490) builds the outcomes from the BE's own rows. It needs both the parent and the `cand:<digest>` row for every approved holdout fixture, and returns null when the digest is the parent itself.
     - The learner's `parentDigest` and `verdicts` must match these rows exactly as a multiset. Otherwise the call gets 409 `evaluation_mismatch`.
     - `costs` is validated and then ignored. The stored cost is the sum of the BE charges, and the pin is the study's `parent_digest` together with `packageDigest`.
   - **`/candidates`** (~666-701).
     - The digest is computed by the BE: `buildPackage` over items, manifest and lesson, with the same `packageInput` the rollout uses.
     - It requires an accepted `paired` evaluation with `pin.packageDigest === digest`. Otherwise the reason is `EVALUATION_MISMATCH` or `EVALUATION_MISSING`.
     - It rechecks `holdoutVerdicts(digest)`. Otherwise the reason is `EVIDENCE_INCOMPLETE`.
     - Any of these reasons makes `policyValid` false, and `finalDecision` then holds.
   - **Lesson.** `packageDraft` accepts `lesson` (~509). The test "lesson-bearing package" shows that the release digest equals the digest the holdout ran, and that the same items without the lesson are held.
   - **Key integrity question.**
     - The learner cannot make a digest canary-ready unless the BE ran that exact digest on every holdout fixture, together with the parent, in this study.
     - Verdicts and costs stored as evidence are always the BE's.
     - Residual gap (Minor, see Out-of-Scope 1): `holdoutVerdicts` takes the latest attempt per arm and fixture. A learner could re-run an arm until it gets the outcome it wants, within budget. That selects among BE results; it cannot forge them.
   - **Learner and BE agree.**
     - `adapter.py` adds `lesson` to every candidate `packageDraft` and stores the reply's `packageDigest` (`digest.txt`).
     - `worker.py` sets `adapter.lesson = lesson` before step 8, and sends the digest of the holdout candidate run as `packageDigest`.
     - The learner's verdict is `code == "OK"`, which is the BE's rule (`.code === "OK"`).
     - The baseline runs on `study.parentRelease.digest`, which becomes arm `parent`.
     - The candidate body sends the same items, manifest and lesson, so the digest is the same.
     - `fake_be.py` mirrors the holdout reply shape, and the pytest cases cover the lesson and digest flow.
   - **Code, plugin and unknown blockers** skip the binding (`packaged === false`). Their risk comes from `classifyRisk` over the blockers: `code` and `plugin` give R3, which `finalDecision` rejects. Anything else gives UNKNOWN, which is held. `eligible` is therefore unreachable, and no `achl_release` row is ever written. They cannot reach canary-ready.

2. **I-2: ADDRESSED.** The gates are `["L0","L1","L2"]` (~682-685). Any of them missing, or not PASS/FAIL, adds `EVIDENCE_INCOMPLETE`, which makes `policyValid` false and so a hold. A FAIL still rejects. Tests cover `{}`, a missing L2 and `BLOCKED_INFRA`.

3. **I-3: ADDRESSED.**
   - The catalog insert, `createRelease`, the decision audit and the status UPDATE all run in one `tx` (~708-735). `createRelease` and `audit` do not open their own transactions (`releases.ts:274`, `:332`).
   - Every decision is audited: the blocker path, a new release and an existing release. Each audit row carries `policy` (the deployment's `threshold_profile`) and the reasons `DECISION_<X>`, `RISK_<class>` and the codes.
   - The trigger-abort test shows that a failure leaves no release.
   - Nit: `record()` has a dead `status` parameter (`void status;`).

4. **I-4: ADDRESSED.** The boot `UPDATE` is gone (`main.ts:187-189`). `seedBaselineReleases` passes `thresholdProfile` to `casDeployment` only when no deployment row exists (`releases.ts:766`). The test shows an existing `production` row surviving `startServers`, and a fresh seed getting the setting.

5. **I-5: ADDRESSED.** `solverProvider` (~180-187) takes the latest revision of each provider, filters it with the `routes-policy.ts:86` QUALIFIED set, and requires exactly one, otherwise 412 `solver_unpinned`. Tests cover two, none and one. With two providers, no sandbox is created.

6. **(B) budget TOCTOU: ADDRESSED.**
   - `serial(fn, guard)` (`oneshot.ts:497-507`) runs `guard?.()` after `acquire` and before `fn`. In `runFixture` (`oneshot.ts:376`) and `runEditor` (`oneshot.ts:448`), everything paid happens inside `fn`: package build, sandbox, grant. A guard that throws provisions nothing, and the `finally` releases the slot.
   - `failure()` passes the 402 `ApiError` through.
   - `queued` (~446-458) caps each study at 2 requests: the third gets 429 `study_queue_full`, and the counter is decremented in `finally`.
   - The tests show that only one sandbox is created at the budget edge, and that the third request gets 429.

7. **M-3: ADDRESSED.** `liveStudy(id, true)` returns 409 `study_not_reproduced` on `/evaluations` and `/candidates` (~148, ~573, ~642). The test covers it.

8. **M-4: ADDRESSED.**
   - `scoreStatus` must be in `SUITE_STATUSES`.
   - Reason codes must be in `LEARNER_REASONS`, or match `EXTERNAL_[A-Z_]{1,32}` (~76-82, ~625).
   - The `EXTERNAL_` pattern mirrors `qualify.py:224-225` exactly, so it is a fixed family, not free text.
   - Unknown values get 400. The test covers this.

9. **M-5: ADDRESSED.** The check is now `t.cell === GENERAL_CELL` (~342). No RED test was possible: the old check was already covered by `!ident`, and the guard test only proves that no general study gets created. That is acceptable.

10. **M-7: ADDRESSED.** `main.ts:189` clears `learning_slot` before the internal API listens (`:214`). The test covers it.

11. **M-13: ADDRESSED.**
    - A holdout reply is `{code, verdicts, metrics (numbers only), chargeUsd, packageDigest}` (~522-526).
    - `verdicts` is already `{checkId, verdict}`, sanitized by `verdictsOf` (`oneshot.ts:959-965`).
    - `packageDigest` is a needed contract field, not task content.
    - Dev replies are unchanged.
    - On the learner side, `adapter.execute` treats missing `deliverables` and `trajectory` as empty (pytest `test_holdout_reply_without_task_content_is_handled`).

### New Breakage in the Fix Diff (severity + file:line, or None)

None at Critical or Important.

- **Unrequested change in `packages.ts:188-198` (rename retry): correct.**
  - It retries at most 9 times, and only on `EPERM` or `EBUSY`. The total synchronous wait is about 0.9 s, using `Atomics.wait` (allowed on Node's main thread). Any other error, or exhausting the retries, rethrows, and `tmp` is removed in the outer `catch`.
  - `rename` is atomic, so no partial package can become visible.
  - The identical-rebuild no-op and the mismatch-throw both happen before the tmp path, so they are unchanged.
  - Nit: on Windows, a rename onto a directory that already exists (a cross-process race only) now fails after about 0.9 s instead of at once. The result is the same, because it throws in both cases.

### Out-of-Scope Observations (or None)

1. **(Minor, integrity residual of I-1) Latest attempt wins.**
   - `holdoutVerdicts` reads `ORDER BY attempt DESC LIMIT 1` for each arm and fixture.
   - A misbehaving learner can re-run the parent until it fails and the candidate until it passes, then evaluate. The cost is its own budget.
   - Possible fixes: aggregate all attempts (for example, the candidate counts as OK only if every attempt is OK), or pin the first attempt.
   - Non-blocking, for two reasons:
     - Spec l.521 leaves the D-5 decision and the L2 bootstrap to the learner.
     - The BE does not check `eligible` against the server verdicts. A learner can already submit `eligible` over a recorded regression.
   - Controller call: whether the BE should refuse `eligible` when any server pair is baseline-pass and candidate-fail.
2. **(Nit) Misleading comment on `reproduced`.** The comment at `internal-api.ts` ~148 says "the negative control is the BE's record". In fact `reproduced` is still set by the learner's own `PATCH` (`:394`). The M-3 gate is a sequencing check, not BE-verified reproduction.
3. **(Nit) A failed `recordRollout` turns a charged run into a 502.** If `recordRollout` throws after a successful, charged run (for example, a unique-index clash), the learner gets 502 `run_failed` and the record is lost. This is unlikely, because attempts are computed synchronously inside the serialized section.
4. **(Pre-existing, Task 13+) Retention deletes the evidence.** `retention.ts:118/121` deletes `achl_evaluation` rows by fixture or study, and that now includes the BE rollout records that back a release's evidence.

### Verdict — **Fix round:** All findings addressed, no new Critical/Important breakage

All 11 findings are addressed. The only residual is Minor (Out-of-Scope 1: latest-attempt selection), and it needs a controller ruling, not a fix in this round. No tests were re-run; this verdict rests on reading the code and the test diff.
