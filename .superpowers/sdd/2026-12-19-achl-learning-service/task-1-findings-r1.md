# Task 1 fix round 1 — open findings

1. [Important] Shared-file locking not safe. db.ts:157 sets journal_mode=WAL before busy_timeout, and ProviderStore never sets busy_timeout. Confirmed by probe: openAchlDb throws "database is locked" if another connection holds a write tx at open; once WAL, ProviderStore writes fail immediately while an ACHL tx holds the write lock. Fix: in openAchlDb run `PRAGMA busy_timeout=5000` before `journal_mode=WAL`; add `PRAGMA busy_timeout=5000` in the ProviderStore constructor; assert returned journal_mode is `wal` (or `memory` for ":memory:") and throw otherwise. Add a test with two connections on one file: a ProviderStore write succeeds (waits) while an ACHL tx is held briefly, and openAchlDb succeeds while ProviderStore holds a tx.

Controller ruling — schema items later tasks build on, fix now in the same round:
2. Natural keys: add `CREATE UNIQUE INDEX IF NOT EXISTS` on achl_study(scope, cell, parent_digest, code, window_end, fixture_revision) — make parent_digest NOT NULL DEFAULT '' (or equivalent) so NULL cannot bypass uniqueness — and on achl_evaluation(scope, study, arm, fixture, seed, attempt) (use the actual column names). Add a partial unique index allowing one live study per (scope, cell): `WHERE status IN ('leased','reproduced')` (use the live status values you define; document them in a comment).
3. AR-1 enum guards: CHECK on achl_feedback.reason IN ('wrong_result','missing_part','bad_format','other') (nullable allowed for 👍), and achl_feedback_daily.reason uses sentinel 'none' for no reason; CHECK on achl_bucket.origin IN ('user','eval','sweep','synthetic_traffic').
4. Append-only audit: `CREATE TRIGGER IF NOT EXISTS` blocking UPDATE on achl_audit (RAISE(ABORT,'append-only')). DELETE stays allowed for the 90-day retention job.
5. ProviderStore.setAchlRun throws ApiError(404,"session_not_found") when changes === 0.
Each item gets a test.
