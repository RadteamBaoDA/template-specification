# Task 10 report: one-shot run, user API, files, suggestion, feedback

Branch `achl/t10` (base 8115b5a), commit `a275fba feat(achl): one-shot verified run, files, suggestion and feedback`.
Status: DONE_WITH_CONCERNS (see Concerns).

## Implemented
- `app/achl/oneshot.ts` (`OneShot`): `startUserRun` (never rejects, resolves when the session is terminal), `runFixture`, `runEditor`, `stop(runId, "cancelled"|"killed")`, `isLive(runId)` (proxy admission for session-less eval/editor runs). One shared core `solve()`: assignment + `achl_run` lease row -> sandbox -> ACHL-bound grant -> `provisionAchl` (package, assignment, `/home/agent/.achl-secret/env.json`, inputs) -> bridge connect/launch -> `<binding>:primary` -> `getState` -> snapshot v1 -> checker -> at most one repair (`<binding>:repair:1`, findings only) -> snapshot v2 + full recheck, accepted only if every mandatory check passes, else v1 `incomplete` -> `commitReceipt` -> result delivery -> grant revoke, destroy and absence confirmation -> `finish`.
- `routes.ts`: `GET /templates`, `POST /suggest`, `POST /files` (raw, `x-file-name`, optional `x-template-id`/`x-conversation-id`), `GET /files/:id` (download), `POST /runs`, `POST /runs/:id/feedback`, `renderUserResult`, `rawUpload()`.
- `files.ts`: `storeUpload`, `storeOutput`, `getFile`, `readFileBytes`, `canDownload`, `sanitizeName`. `suggest.ts`: `suggest`, `loadTemplates`, `loadTemplate`. `feedback.ts`: `recordFeedback`. `tarpack.ts`: host-side tar reader/writer.
- `main.ts`: `/api/achl` router mounted before the `/api` 404; raw 20 MiB parser only on `POST /api/achl/files`, registered before the JSON parser; `startServers` seeds ACHL (`seedAchl`, `seedBaselineReleases`), builds `OneShot`, routes `stopRun` for `profile = 'achl'` sessions to it, extends proxy `isLive` with `oneshot.isLive`, builds a lazy `createCheckerSandbox` with `probeTargets = [mgmt, proxy, ...mgmtProbeExtra]`.
- `db.ts`: additive `achl_file.name` column (schema + `ALTER` for existing DBs); `achl_file` had no place for the display name the result card and download need.
- `runs.ts`: only `export` added to `STARTUP_MS`, `TOTAL_MS`, `CLEANUP_RETRY_MS` (RunLifecycle untouched).

## TDD evidence
RED: the three new test files plus helpers were copied onto a `git archive` of base 8115b5a (scratchpad copy) and run:
`npx vitest run tests/achl/oneshot.test.ts tests/achl/routes.test.ts tests/achl/files.test.ts`
-> `Test Files 3 failed`, `Error: Cannot find module '../../app/achl/files.js'` (and the other new modules). (I explored the interfaces first, so RED was captured against the base after the tests were written, not before the implementation files existed.)
GREEN: same command on the branch -> `Test Files 3 passed (3), Tests 34 passed (34)`.
Full: `npx vitest run` -> `Test Files 25 passed (25), Tests 525 passed (525)`, repeated 4 times green; `npm run typecheck` clean.
One run of ~10 full-suite runs failed `tests/agent.test.ts > denies an unanswered request at the deadline and ignores the late agent echo` (a timing test in an untouched file; passed on every re-run).

## Files changed
New: `app/achl/{oneshot,routes,files,suggest,feedback,tarpack}.ts`, `tests/achl/{oneshot,routes,files}.test.ts`, `tests/achl/scripted-bridge.ts` (ScriptedBridge, FakeChecker, fakeSandbox, bridge-style tar), `tests/achl/zip.ts` (zip writer for hostile-upload tests).
Modified: `app/main.ts`, `app/achl/db.ts`, `app/runs.ts` (exports only).

## Controller rulings
1. Grant env: nothing is written to `/achl/env.json`; `provisionAchl` receives `/home/agent/.achl-secret/env.json` (`{ACHL_GRANT}`; editor: `OPENAI_BASE_URL/OPENAI_API_KEY/AGENT_MODEL`), package under `/achl/package/**`, `/achl/assignment.json`. Test asserts the path set.
2. `grants.issue(..., {purpose: "run"|"eval"|"editor", studyId?, achl: {routeRevision}})`. Disabled: `POST /runs` 503 `achl_disabled`; `startUserRun`/`runFixture`/`runEditor` refuse before any sandbox call (tests).
3. `achl_assignment` (local scope, via `recordAssignment`) and `achl_run` (attempt 1, gen 1, epoch 1) are written before `sandbox.create`; every ledger event carries policyRev (manifest.policy), deploymentRev, allocation (sandbox id). A test checks the rows exist at provision time.
4. Revision recheck: resolve loop (3 tries) re-reads `achl_deployment.revision` before the lease and re-resolves if moved; a second check runs just before launch and fails the run `release_moved` without launching (test).
5. Snapshots: bridge tar -> `readTar` -> `writeTar`: whole workspace including inputs, regular files only, relative safe names, no `.`/`./` entry, links/devices refuse the whole tar. Test checks the keys the checker received.
6. `createCheckerSandbox({probeTargets: [managementHostPort, proxyProbeHostPort, ...managementProbeExtra]})` from `sandboxClientConfig(settings)`.
7. AR-1: only status, counts, enums and fixed codes reach receipts/buckets/outbox/gap/feedback; scan findings (type, count, ranges, lang; never values) live only in `achl_file` (user-facing); refusal bodies are `{error: code}` (test checks no finding value in the body); no logging added; session prompt is `Verified run: <templateId>`.
8. `route.profileId = manifest.profile`, `route.policy = manifest.policy` (= `ACHL_PROFILE`/`ACHL_POLICY` for seeded releases), `image = settings.achlImage` via the seeded cell identity; test asserts `profileId === ACHL_PROFILE`. `RouteProfile.profileId` of `runFixture` is not used for the route.
9. Bridge argv untouched.
10. Repairs <= 1 (manifest `limits.repairs >= 1`, one repair max); `STARTUP_MS`/`TOTAL_MS` reused through exports; cleanup follows the RunLifecycle pattern (`findByRun` + `destroy` confirmed; pending cleanup keeps the slot and calls `retryCleanup` = `lifecycle.retryCleanup` in `main.ts`; ambiguous create stays pending). RunLifecycle class unchanged.
11. Mounted at `/api/achl` before the 404; raw 20 MiB only on `POST /api/achl/files`; 413 from the parser is mapped to 422 `file_too_large`; chat path unchanged (test: no `achl_*` rows after `POST /api/agent/sessions`).

## Self-review findings
- Fixed during review: unused imports, lazy bridge import hack, `policyRev` taken from manifest rather than a constant.
- Mutating `scan` handling: per-file status is the file's own entry; a file missing from the scan list takes the overall status when it is `secret_blocked`/`scan_failed` (fail closed). A blocked/failed scan downgrades the card status to `incomplete` while the receipt stays `verified` (checks and scan state both shown).
- Eval/editor runs serialize through an in-process promise chain (one at a time); they do not take the `learning_slot` row.

## Concerns
1. Scope mismatch between earlier tasks: `receipt.ts` writes/reads scope `default` (run, receipt, outbox, gap) while releases, assignment (`recordAssignment`), templates and fixtures use `local` (`RELEASE_SCOPE`). The projector joins the assignment on the outbox scope, so a `local` assignment would never project. Workaround in `oneshot.solve`: the assignment is also inserted under scope `default` (commented `ponytail`). Buckets therefore land under scope `default` and `triggers` will group them there. Needs one agreed scope (Task 4/8/11 owner). Feedback counters use `local`.
2. Fixture inputs are uploaded to `/workspace/<name>` (root), not `/workspace/in/`, because the fixture check templates (`source.txt`, entry files, baseline files) expect the inputs at the snapshot root; user uploads go to `/workspace/in/<name>` as briefed.
3. User-run checker `template` is `{templateId, family, outputContract, permittedSources}`: there is no fixture check data for a real user task, so checks that need expected values (totals, pages) report `unavailable` -> `incomplete` (`CHECK_UNAVAILABLE`). Only structural checks can verify a user run until templates carry user-side check config.
4. `RolloutResult.verdicts` is `{checkId, verdict}[]` (shape chosen here; Task 12 consumes it). `runFixture` `profile.provider` must be a `providers.id`.
5. Cleanup retry for fixture/editor runs is a single attempt (no session row to hold); a leaked sandbox relies on the sandbox TTL.
6. `achl_file.name` column added (db.ts) - small schema change outside the brief's file list. Downloads use `application/octet-stream`, attachment, nosniff.
7. Pre-existing timing flake in `tests/agent.test.ts` (see above).
8. Repository CRLF autocrlf warnings on commit are cosmetic.

## Fix round 1

Method: tests rewritten/added first and run RED (oneshot 11 failed, receipt 6, projector 7, files 1, routes 4+1; e.g. `expected 200 to be 404`, `expected [202,…] to deeply equal [422,…]`, `expected { 'appendix.csv': 'clean' } to deeply equal { …'scan_failed' }`), then fixes; GREEN: `npx vitest run` → 25 files, 535 tests passed; `npm run typecheck` clean.

1. I1 single scope `local`: receipt.ts, model-roles.ts, routes-policy.ts (route read now `scope = ?`) use `SEED_SCOPE`; oneshot.ts gap/achl_run/sandbox_ids update use SEED_SCOPE, assignment mirror deleted, routeOf/chargeOf scoped. `DEFAULT_CELL="default"` in receipt.ts kept only as the placeholder for callers passing no `cell` (receipt unit tests); the one-shot always passes its real cell. Fixtures in receipt/projector/routes-policy tests moved to `local`. Test: sweep of every `achl_*` table with a scope column after verified run, failed run, feedback and upload → 0 rows `scope <> 'local'`.
2. I2: no pre-lease loop. Revision re-read at `beforeLaunch`; on RELEASE_MOVED the first attempt's sandbox is destroyed, its assignment/achl_run rows dropped, and the release re-resolved once (same ctx, same startup budget). Second move → failed run, no receipt/outbox/bucket (receipt skipped whenever code is RELEASE_MOVED). Tests: moved once → verified on the new release (2 sandboxes created and destroyed, 1 receipt, 1 assignment); moved twice → failed `release_moved`, 0 receipt/outbox/bucket.
3. I3: `achl.stage {stage:"done"}` emitted in `finishSession` (every outcome, incl. early failures) before the session finishes. Stage tests updated.
4. I4: user runs drop VALUE_CHECKS (prof.totals, legal.pinpoint, office.coverage, web.action, code.boundary, code.tests) from the mandatory set sent to the checker; each is listed as `NOT_CHECKED:<checkId>` in `achl.result.limitations`. Verified `CHECK_UNAVAILABLE` is already in projector `EXCLUDED_CODES` (never a failure; existing projector test covers it). Test: jobbench run with only prof.artifacts → verified, limitations `["NOT_CHECKED:prof.totals","names_not_checked"]`. Repair tests re-based on prof.artifacts. Concern: lab_legal/workbuddy_web/workbuddy_code have no mandatory check left on user runs → always `incomplete` (CHECK_UNAVAILABLE) until a user-side check config exists.
5. M1: `scanOf` returns `scan_failed` for any file the scanner did not list; listed entries pass through (pii_warn kept). Test.
6. M2: `[Content_Types].xml` is read (stored/deflate, ≤1 MiB) and `macroEnabled|vbaProject|activeX` → `macro_refused`; unreadable → `file_content_mismatch`. Test with three hostile content types + one benign.
7. M3: `CONVERSATION_ID = [\w.-]{1,200}` validated on upload header (422 `invalid_conversationId`) and on POST /runs; `fileIds` must belong to the run's conversation (422 `invalid_fileIds`); GET /files/:id requires the same `x-conversation-id` as the file (404 otherwise, incl. malformed/absent). Existence of the conversation cannot be checked: there is no conversation table in the sample. Tests.
8. M5: `OneShot.stop` sets the session `cleaning` immediately (onSandbox no longer flips it back to running once halted). Asserted in the kill test.
9. M6: assignment + achl_run inserts in one `tx`. No dedicated failing-insert test (no seam to inject a failure).
10. M7: runFixture deliverables keep only strict-UTF-8 files; `omittedDeliverables` (count) added to RolloutResult. Test with a binary blob.
11. M8: feedback → 409 `run_not_finished` unless an `achl_receipt` exists. Test.

Flaky: `tests/achl/releases.test.ts > N-1 …` failed once with Windows `EPERM` on `rename` of a package tmp dir; passed on rerun and in the full run.
