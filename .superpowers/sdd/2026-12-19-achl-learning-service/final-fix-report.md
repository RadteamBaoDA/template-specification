# Final fix wave report (branch achl/final-fixes, base a44486f)

Commits: 20d4ba1 (backend), a49d5fe (learner + web + compose), 4531c40 (docs). No push, no merge.

RED evidence: all new tests were run against a scratch checkout of a44486f (since removed) with only the new test files copied in: 10 TS tests and 9 learner tests failed there (the 10th learner test, "all refused is skipped", passes on both by design). Every row below says RED = failed on a44486f, GREEN = passes at HEAD.

## Findings

| ID | Status | Files | Test | RED / GREEN |
|---|---|---|---|---|
| A-I1 cancelled/killed run freezes canary | fixed | app/achl/rollout.ts (`ledgerFor`: receipt-less run with a lapsed lease or terminal state = cancelled, live lease = absent; `now` passed from tick), app/achl/receipt.ts (killed branch marks `achl_run.terminal_state='killed'`) | rollout.test.ts "A-I1: ... lapsed or ended counts as cancelled", "A-I1: a cancelled canary-arm run does not freeze the stage" | RED / GREEN |
| A-I2 ledger counts non-user origins | fixed | rollout.ts `ledgerFor` `origin IN ('user','synthetic_traffic')` (also fixes ledger New-4 `monitoringMissing` mismatch) | rollout.test.ts "A-I2: sweep and eval origins stay out of the ledger" | RED / GREEN |
| A-I3 + B-I4 loop needs hand SQL / no route, no price | fixed (once) | app/achl/admin.ts: `GET/PUT /routes/:providerId` (configure role; qualified needs prices; in-place on latest revision, audited), `GET /budget`, `POST /studies/:id/reconcile` (configure), README step 2/3 with curl; single-provider rule unchanged (still enforced as 412 at study start; README says un-qualify first) | final-fixes.test.ts "PUT /routes ..." (viewer 403, 422, 404, policy allows then denies after un-qualify), "a priced route lets a study charge; ... reconcile clears it" | RED / GREEN |
| A-I4 user files never deleted | fixed | app/achl/retention.ts `enforce(db, now, dataDir?)` deletes expired `achl_file` rows, then blobs no row references; main.ts passes dataDir | files.test.ts "A-I4 ... shared blob kept" | RED / GREEN |
| A-I5 detect-secrets clean on unread file | fixed | deploy/checker/scan.py (fail closed if the temp file cannot be read back or is empty for non-empty text). Reviewer's alternative (scan in memory) not used: detect-secrets is not installed here, so the line-plugin API could not be tested; the readability probe is the reviewer's own "re-read the temp file" option | deploy/checker/test_scan.py `test_unreadable_temp_file_fails_closed` | RED (no detect_secrets / no check) / GREEN. The detect-secrets-dependent scan tests stay skipped locally |
| B-I1 LONG_TIMEOUT 900 s | fixed | learner/achl_learner/beclient.py (2400), docs/achl-ac-map.md lease note corrected ("single-threaded" removed) | test_final_fixes.py `test_i1_...` | RED / GREEN |
| B-I2 drafts not held to one prompt + one skill | fixed | learner/achl_learner/adapter.py (`validate_tree` = `validate_paths` + shape; the worker's diff-only `valid` check keeps path-only `validate_paths` because a diff is not a full tree), prompt_surface.py sentence | `test_i2_...` | RED / GREEN |
| B-I3 trigger starvation | fixed | learner/achl_learner/worker.py `run_cycle` tries each trigger until one is not "skipped"; fake_be gained `refuse_keys` | `test_i3_a_refused_first_trigger...`, `test_i3_all_refused_is_skipped` | RED / GREEN (second test passes both sides) |
| B-I4 | merged into A-I3 | see above | | |

### Minors

| ID | Status | Notes |
|---|---|---|
| A-M1 emergency 503s downloads | fixed (downloads only) | routes.ts `need(readable)` for `GET /files/:id`. `GET /templates` stays 503 on purpose: the web chat picker and the Admin probe use that 503 as the "ACHL off" signal. Test routes.test.ts "A-M1 ..." RED/GREEN |
| A-M2 revokeItem no entry point / no revert | fixed | admin `POST /items/:id/revoke` (emergency role) runs `revokeItem` + `revertDeployments` in one tx. Test "POST /items/:id/revoke ..." RED/GREEN |
| A-M3 pause has no resume | fixed | admin `POST /cells/:cell/resume` (restarts at stage 1, fresh clock). Test RED/GREEN |
| A-M4 persisted emergency, boot writers | fixed, adjusted | main.ts: seeds and slot clear skipped when the persisted flag is set; rollout and projector timers get an `active()` gate. The admin router stays keyed to the boot env flag (not the persisted one), otherwise an approver could never re-enable through the API. Test boot-jobs "A-M4 ..." RED/GREEN |
| A-M5 close() leaves runs | fixed | `OneShot.shutdown()` halts live runs and waits up to 5 s; called before `achlDb.close()`. No dedicated test (covered by boot-jobs close path) |
| A-M6 unbounded growth | partly | draft package dirs not named by any release and older than a day are pruned in `enforce` (no dedicated test). **Declined: GrantStore totals pruning**: eval/editor callers read `grants.usage(runId)` after revoke (oneshot.ts:529, 915), so dropping totals at revoke would lose usage. Cost is one small map entry per run |
| B-M1 lesson normalisation | fixed | `worker._lesson`; used for adopted and arm lessons. `test_m1_...` RED/GREEN |
| B-M2 any exception fails study | fixed | 402 patches `done`; 429/503 and OSError/timeouts do not patch (lease lapses, next cycle re-leases). `test_m2_...` RED/GREEN |
| B-M3 substring tool match | fixed | study_arms.py `^\[ACTION\] (\S+)` exact names. `test_m3_...` RED/GREEN |
| B-M4 parent lesson dropped | fixed | adapter init parses the parent's lesson item; the worker keeps it unless the candidate brings a new one. `test_m4_...` RED/GREEN |
| B-M5 selector no-op | fixed | Admin.tsx option removed, README sentence corrected (API still accepts it) |
| B-M6 drift | fixed | stale `getattr` comment/fallback removed, `fcntl_shim.py` deleted, ac-map arrows, `ACHL_THRESHOLD_PROFILE` dropped from the learner service env |
| B-M7 README/compose nits | fixed | OPEN_SANDBOX_API_KEY note, token 32+, HARNESS2_DIR (absolute, at pin), empty token now exits naming `AGENT_LEARNER_TOKEN` (`test_m7_...` RED/GREEN) |
| B-M8 hardening | fixed, unverified live | compose `cap_drop ALL`, `no-new-privileges`, `read_only` + tmpfs `/tmp` and `/home/learner`; Dockerfile `pipefail` shell in the src stage. pytest/tests stay in the image because the README documents running the container tests. No Docker here: not built or run |
| B-M9 learner volume growth | fixed | study dir removed when a study returns. `test_m9_...` RED/GREEN |
| B-M10 Admin digests | fixed | cells table shows stable and candidate digests. Typecheck only (web tests do not render Admin) |
| B-M11 cost lost on error | declined | the BE error body carries no cost, so the learner has nothing to add; BE 402 stays the authority |

### Ledger triage "must fix"

| Item | Status |
|---|---|
| T9 detect-secrets IOError swallow | fixed (A-I5) |
| New-4 `monitoringMissing` origin mismatch | fixed (A-I2) |
| T16 M-4 trigger starvation | fixed (B-I3) |
| T12 M-10 empty confidence | fixed (B-M1) |
| Lease heartbeats "acceptable if I-1 fixed" | I-1 fixed, ac-map corrected |

## OWNER items (code unchanged)

- Learner can claim `reproduced` without BE evidence (A triage, carried).
- Latest-attempt-wins holdout aggregation before auto-canary (A triage, carried; spec §10 assigns holdout gating to the learner).
- T7 `checks.mjs` forged `code.tests` pass and `web.action` vm escape (pinned file, not edited).
- Spec thresholds and p95 bins (I5), cell identity has no pinned solver.
- Owner commit 3beae1f Rust compile break / `pdf_extract` cap (out of scope).

## Test counts

- `npx vitest run`: 34 files, 678 passed (was 668; +10 new). `npm run typecheck`: clean. `web npm test`: 30 passed. Web `tsc --noEmit` clean.
- Learner pytest (host, test_h2_demo excluded): 81 passed (was 71; +10).
- Contract suites (real driver, achlsvc-0.3.0): 20 tests, 20 pass, 0 fail.
- No intermittent failures seen.

## Concerns

- Container-only changes (compose hardening, Dockerfile pipefail, read-only rootfs) are unverified without Docker; if the learner fails to start under `read_only`, drop that line first.
- detect-secrets and anydoc are not installed on the host, so the scan tests that need them stay skipped; A-I5 is verified only for the readability probe.
- `ledgerFor` now treats a receipt-less run with an expired lease as cancelled, so the rate denominator includes it (consistent with the comment at rollout.ts:63).
- Route qualification via the admin API is an operator attestation (`live-qualified`), not a live probe; live qualification stays blocked on Q-1.
