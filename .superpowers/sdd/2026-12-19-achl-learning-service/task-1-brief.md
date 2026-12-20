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

