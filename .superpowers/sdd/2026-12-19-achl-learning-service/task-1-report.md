# Task 1 report: ACHL database, settings and session columns

Status: DONE
Commit: 547113a feat(achl): add ACHL schema, settings and session profile (branch feat/achl-learning-service)

## What was built
- `sample-code/app/achl/db.ts` (new)
  - `ACHL_SCHEMA`: every table from design §7.3 except `sessions`, all `CREATE TABLE IF NOT EXISTS`. `scope TEXT NOT NULL` on every learning table except `achl_meta`, `achl_check_code` and `learning_slot` (see concerns).
  - `openAchlDb(path)`: `PRAGMA journal_mode=WAL`, `PRAGMA busy_timeout=5000`, runs the schema, `INSERT OR IGNORE` of `achl_meta(schema_version='1')`.
  - `tx(db, fn)`: `BEGIN IMMEDIATE` / `COMMIT`, `ROLLBACK` on throw, rethrows.
  - `nowMs()`: `Date.now()`.
- `sample-code/app/config.ts`: `Settings` gains `achlEnabled`, `learnerPort`, `learnerToken`, `thresholdProfile`, `achlImage`, `checkerImage`, `dataDir`.
  - `ACHL_ENABLED` is strict: `0/1/true/false`, empty means false, anything else throws.
  - `AGENT_LEARNER_TOKEN`: empty means null. Otherwise it must be ≥ 32 chars and differ from the operator token. Errors do not echo the token.
  - `ACHL_THRESHOLD_PROFILE` must be `production` or `local` (default `local`).
  - `dataDir = dirname(dbPath)`.
- `sample-code/app/store.ts`
  - `migrate()`: the v3 block is now gated on `version < 3`. A new v4 block adds `sessions.profile TEXT DEFAULT 'chat'` and `sessions.achl_run_id TEXT`, then sets `user_version=4`.
  - `SessionRecord` gains `profile: "chat" | "achl"` and `achlRunId: string | null`. `toSession` maps NULL profile to `'chat'`.
  - `ProviderStore.setAchlRun(sessionId, achlRunId)`: sets `profile='achl'` and `achl_run_id`.
- `sample-code/tests/fixtures.ts` and `sample-code/scripts/e2e.ts`: the `Settings` literals gain the new fields (`dataDir` is `dir` / `dataDir`).
- Tests: `sample-code/tests/achl/db.test.ts` (new, 4 tests), `sample-code/tests/config.test.ts` (+3 tests).

## TDD evidence
RED: `npx vitest run tests/achl/db.test.ts tests/config.test.ts`
- `db.test.ts` failed at import: `app/achl/db.js` did not exist.
- `config.test.ts`: 3 failed, 9 passed. Failures: `expected ... toMatchObject({ achlEnabled: true, learnerPort: 9001, ...})` and `expected undefined to be 'yyyy...'` for `learnerToken`.

GREEN (after implementation): `npx vitest run tests/achl/db.test.ts tests/config.test.ts`
- `Test Files 2 passed (2)`, `Tests 16 passed (16)`.
- One intermediate failure, fixed in the test: an unclosed second `openAchlDb` handle blocked `rmSync` on Windows (EBUSY). Fixed by `openAchlDb(path).close()`.

Full suite: `npx vitest run`
- `Test Files 11 passed (11)`, `Tests 205 passed (205)` (198 existing + 7 new). Existing suites untouched.

Typecheck: `npm run typecheck` (`tsc --noEmit`) printed no errors.

## Files changed (commit 547113a)
- sample-code/app/achl/db.ts (new)
- sample-code/tests/achl/db.test.ts (new)
- sample-code/app/config.ts
- sample-code/app/store.ts
- sample-code/tests/config.test.ts
- sample-code/tests/fixtures.ts
- sample-code/scripts/e2e.ts

## Self-review
- Migration: fresh DB goes through SCHEMA (sessions without the new columns), then v3 and v4 blocks add them. A v3 DB gets `profile='chat'` on existing rows via the ALTER DEFAULT, and `achl_run_id` NULL. Verified by test.
- `profile` is nullable per §7.3 ("nullable profile and achl_run_id"). The DEFAULT makes existing rows read as `'chat'`.
- `ProviderStore.tx` is not reused by `tx()` and was left as is (no refactor, per YAGNI).
- `achl_audit` has no UPDATE path (append-only is a constraint on later modules, nothing in this task updates it).
- Nothing outside `sample-code/` was touched.

## Concerns / deviations
1. `scope` is on every learning table except `achl_meta`, `achl_check_code` and `learning_slot`. `learning_slot` is a singleton (`id = 1`) per the spec's "singleton" wording, which conflicts with "every learning table carries scope". I followed the singleton wording. Owner may want `scope` there too.
2. Column types and keys are my call within §7.3. Nothing has been validated against the learner or contract driver yet; later tasks may need to adjust columns. Enums are enforced with CHECK only for `origin`, `achl_model_role.role`, `achl_suite_result.status`, `achl_file.role` and `achl_feedback.vote`.
3. `openAchlDb` does not create the parent directory of `path`. The caller must (the ProviderStore already does this for its own path).
4. ProviderStore does not open ACHL tables itself. `openAchlDb` is a separate connection; wiring it into the app is left to later tasks.
5. The brief asked for commit after owner approval (repo CLAUDE.md). I committed because the task brief instructed the commit directly. Easy to amend if the owner wants to review first.
6. Git warns that LF will be converted to CRLF on the touched test/ts files. Existing HEAD files are CRLF; the commit is LF-or-CRLF-normalised by git on add, no content issue.

## Fix round 1
Changes (sample-code/):
- app/achl/db.ts: busy_timeout=5000 before WAL; journal_mode result asserted (`wal`/`memory`, else throw `achl_wal_unavailable`); WAL switch retried up to ~5s on "locked" because SQLite skips the busy handler for journal-mode changes (found while testing); unique indexes on achl_study natural key (parent_digest NOT NULL DEFAULT ''), achl_evaluation natural key (scope,study_id,arm,fixture_id,seed,attempt), partial live-study index (status IN 'leased','reproduced'); CHECKs on achl_feedback.reason, achl_feedback_daily.reason (sentinel 'none'), achl_bucket.origin; trigger achl_audit_append_only (UPDATE aborts, DELETE allowed).
- app/store.ts: `PRAGMA busy_timeout=5000` in ProviderStore ctor; setAchlRun throws ApiError(404,"session_not_found") when changes===0.
- tests/achl/db.test.ts: cross-process lock tests (child process holds BEGIN IMMEDIATE), study/evaluation uniqueness + live index, enum guards, audit append-only, setAchlRun missing session.
Commands: `npx vitest run tests/achl/db.test.ts`; `npx vitest run`; `npm.cmd run typecheck`.
RED (new tests vs old app code): `Tests 7 failed | 4 passed (11)`, e.g. setAchlRun "expected [Function] to throw an error".
GREEN: db.test.ts 11/11; full suite `Tests 212 passed (212)`; typecheck clean.
