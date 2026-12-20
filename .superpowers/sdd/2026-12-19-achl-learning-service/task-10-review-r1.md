# Task 10 review, round 1 (8115b5a..a275fba)

## Spec compliance: ❌ (3 Important items: scope ruling, ruling 4, missing `done` stage)

Read in three passes. Pass 1: files/tarpack/suggest/feedback/routes/main/runs/db. Pass 2: oneshot.ts in full. Pass 3: tests. I made focused checks outside the diff for receipt.ts, projector.ts, model-roles.ts, checker.ts `evaluate`/`sanitizeScan`, deploy/checker/scan.py path form, runs.ts `stop`/`retryCleanup`, and releases.ts seeding idempotence.

What is good:
- The upload gate is solid: magic bytes, OOXML central-directory walk with `[Content_Types].xml` + part dir, `vbaProject.bin`, `..`/absolute/backslash/NUL entry names, entry and uncompressed caps, archive and exec refusal, NUL sniff for text, and content-addressed atomic blobs.
- The tar packer is strict. Only types 0, \0 and 5 are accepted, plus pax and GNU long names. Links and devices refuse the whole tar, and duplicates and unsafe names throw. The output is a clean ustar with no `./` entry.
- `halt()` revokes the grant immediately and aborts the agent. The kill test proves this: no snapshot, no checker call, no output rows, and the sandbox is destroyed.
- The repair prompt is `checkId: errorCode` only (checker.ts:131), so no content goes into it. v2 is accepted only on `verdict === "pass"`, and every check is rerun.
- Download refusals are `{error: code}`. `Content-Disposition` is safe because names are sanitized. The response is octet-stream with nosniff.
- `suggest` handles ties correctly (a tie at the top score gives null). Feedback is enum-validated and moves the counter instead of double-counting.
- Rulings 1, 2, 3, 5, 6, 8, 9, 10 and 11 are verified as implemented. Exception: ruling 10 for fixture and editor runs (see M4).

### Important

**I1. Non-`local` scope: every place in the diff and in the receipt/projector/model-roles path it depends on (new controller ruling: one scope, `local`).**

Writes and reads with `default` in the diff:
- `app/achl/oneshot.ts:263`: `INSERT INTO achl_gap(scope, …) VALUES ('default', …, 'NO_AUTHORIZED_RELEASE', …)`.
- `app/achl/oneshot.ts:671-674`: the assignment mirror `INSERT OR IGNORE INTO achl_assignment … VALUES ('default', …)`, which is the `ponytail` workaround. Delete it.
- `app/achl/oneshot.ts:675`: `INSERT INTO achl_run(scope, …) VALUES ('default', …)`.
- `app/achl/oneshot.ts:716`: `UPDATE achl_run SET sandbox_ids = ? WHERE scope = 'default' …`.
- `app/achl/oneshot.ts:399`: `roleProvider(db, "editor")` uses the `scope = "default"` default, so it reads `achl_model_role` under `default`.

These also read without any scope filter, so they match rows in any scope:
- `app/achl/oneshot.ts:498-501`: `routeOf` reads `achl_route WHERE provider_id = ?`.
- `app/achl/oneshot.ts:506-508`: `chargeOf` reads `achl_route_price WHERE provider_id = ? AND route_revision = ?`.
- The same unscoped `achl_route` read exists before this task at `app/achl/routes-policy.ts:95`.

The call path the diff depends on (outside the diff):
- `app/achl/receipt.ts:6`: `const SCOPE = "default"`. It drives:
  - the DB fence read of `achl_run` (receipt.ts:240);
  - the reads of `achl_receipt` and `achl_projection_expiry` (receipt.ts:247-252);
  - the `achl_receipt` insert (receipt.ts:329) and the `achl_outbox` insert (receipt.ts:342);
  - the gap write `writeGap` (receipt.ts:205).

  `DEFAULT_CELL = "default"` (receipt.ts:7) is a cell, not a scope, but it is the same kind of placeholder.
- `app/achl/projector.ts:54-58, 77, 87, 125-127`: no scope is hard-coded here. The projector inherits `o.scope` from the outbox, so buckets and `PROJECTION_FAILED_GAP` rows land under `default`, and the assignment join needs the mirror. This becomes correct once the outbox is written under `local`.
- `app/achl/model-roles.ts:7, 12`: `setRole` / `roleProvider` default `scope = "default"`.

The scopes that are already correct (`SEED_SCOPE`/`RELEASE_SCOPE` = `local`) are `recordAssignment` (resolve.ts:67), `achl_file`, `achl_feedback`, `achl_feedback_daily`, templates, fixtures, catalog and deployment.

Fix: make `local` the one scope in receipt.ts and model-roles.ts by importing `SEED_SCOPE`. Write `achl_run` and the gap under `local`, delete the mirror, and scope the route and price reads. Then adjust the tests:
- `oneshot.test.ts:102` counts `achl_run` with no scope filter, and `:113` counts buckets with no scope filter;
- add an assertion that no `achl_*` row has `scope <> 'local'` after a run.

**I2. Ruling 4 not followed: a moved release fails the run instead of being re-resolved, and the failure is charged to the old release** (`oneshot.ts:258-268`, `:723-725`).
- The pre-lease loop is dead code. `resolveRelease` → `revisionOf` → `recordAssignment` → the `achl_run` insert run synchronously with no `await` between them, so the revision cannot move inside the loop.
- The real check is `beforeLaunch`, which throws `RELEASE_MOVED`. `solve` then goes on to `commitReceipt` with `outcome: "failed", code: "RELEASE_MOVED"`. `killedBeforeUpload` is false, so a receipt and an outbox row are written, and the projector buckets a failure against the assignment's old digest. An admin's canary step or revert therefore turns into a user-visible failed run *and* a false failure signal for learning.
- The ruling says re-resolve. Two options:
  - At launch: destroy the sandbox and loop back to resolution, within the startup budget.
  - If failing stays, the controller must accept it. Even then, do not commit a receipt for `RELEASE_MOVED`: skip `commitReceipt`, or route it through the `killedBeforeUpload`-style no-receipt path.
- Test `oneshot.test.ts:235` asserts the fail-the-run behaviour.

**I3. The `achl.stage {stage: "done"}` event is never emitted.** The brief's interface lists `done`, but `plan.stage` is only called with provisioning/agent/checks/repair/recheck (`oneshot.ts:705, 728, 737, 744, 751`). The tests pin the incomplete list (`oneshot.test.ts:141`, `:162`). Emit `done` once the result is delivered, on every path that reaches `deliverUser`, and update the tests.

**I4. ⚠️ (cross-task, needs a controller ruling): user runs cannot verify value checks** (the implementer's concern 3). `checkTemplate` for a user run (`oneshot.ts:283`) carries no expected values. Checks that need them return `unavailable`, which becomes `CHECK_UNAVAILABLE` → `incomplete`.
- In production, most JobBench/WorkBuddy user runs will read `incomplete`.
- Those receipts project into buckets as non-verified outcomes. If `triggers` counts `CHECK_UNAVAILABLE` as a failure, this seeds spurious studies.

This needs a decision now. Either:
- exclude `CHECK_UNAVAILABLE` from failure counting;
- mark value-dependent checks as not required for user runs; or
- give templates a user-side check config.

### Minor

- **M1.** `scanOf` fails open for an unlisted file (`oneshot.ts:895`). When the overall status is `pii_warn` or `clean`, an output file missing from `scan.files` becomes `clean`, so it can be downloaded without PII confirmation. Today `scan.py` lists every file by relative POSIX path, so this is latent. Still, an unlisted file is anomalous: treat it as `scan_failed` whenever a scan exists.
- **M2.** The OOXML check trusts only the central directory (`files.ts:73-118`), and it detects macros only by the part name `vbaProject.bin`. A VBA part can be renamed and referenced through `_rels`. Office keys off the relationship and the content type, not the file name. Also refuse when `[Content_Types].xml` declares `macroEnabled`, `vbaProject` or `ActiveX`, and optionally cross-check local headers against the central directory.
- **M3.** Files are not bound to their conversation.
  - `POST /runs` accepts `fileIds` from any conversation (`routes.ts:128-132`).
  - `GET /files/:id` has no conversation or run check (`routes.ts:89-106`).
  - `x-conversation-id` is stored unvalidated (`routes.ts:84`).

  The sample has a single operator credential, so the risk is low. Still, the spec lists owner and conversation on `achl_file`, so at least require `f.conversationId === conversationId` (or null) at run start.
- **M4.** Fixture and editor runs get a single cleanup attempt with no retry and no slot (`oneshot.ts:387-389, 430-434`), so a leaked sandbox relies on its TTL. This partly departs from ruling 10 ("cleanup retry pattern"). The controller deferred the slot to Task 12. Carry this into Task 12.
- **M5.** `OneShot.stop` does not set the session to `cleaning` immediately (`oneshot.ts:201-208`), unlike `RunLifecycle.stop` (runs.ts:375-386). The UI shows `running` until `solve` reaches line 808.
- **M6.** The three inserts at `oneshot.ts:670-675` (assignment, mirror, `achl_run`) run outside a transaction. A failure between them leaves a partial lease.
- **M7.** `runFixture` deliverables use `bytes.toString("utf8")` (`oneshot.ts:381`), which corrupts binary outputs (xlsx/docx/pdf). Encode them, or limit deliverables to text, before Task 12 consumes this.
- **M8.** Feedback is accepted for runs that have not finished (`feedback.ts:156-159` only checks that the assignment exists).
- **M9.** ⚠️ `commitReceipt` is always called with `deletionConfirmed: false` (`oneshot.ts:793`), because it runs before cleanup. Confirm that Task 8/11 reconciles deletion later. Otherwise `deletionReconciled` is permanently false for every run.
- **M10.** Process and noise. The report shows one intermittent failure of `tests/agent.test.ts > denies an unanswered request at the deadline…`. The file is untouched, but the flake is now on record and should be tracked. RED was also captured against base after the tests were written with the implementation already designed, so it is not true test-first.

## Code quality: Changes required

Fix I1, I2 and I3, and get a controller ruling on I4. M1 and M2 are cheap security hardening and worth doing in the same round. The rest can be carried forward.
